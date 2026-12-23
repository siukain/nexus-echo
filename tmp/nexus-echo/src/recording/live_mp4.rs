//! Strict reader for the non-fragmented, two-track MP4s emitted by our
//! live segmenter. Other inputs, recovery and export always use FFprobe.
use super::{Value, err, io, json, verify_duration};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

fn get(data: &[u8], offset: usize, n: usize) -> io::Result<&[u8]> {
    data.get(offset..offset + n)
        .ok_or_else(|| err("truncated MP4"))
}
fn word(data: &[u8], offset: usize) -> io::Result<u32> {
    Ok(u32::from_be_bytes(
        get(data, offset, 4)?.try_into().unwrap(),
    ))
}
fn wide(data: &[u8], offset: usize) -> io::Result<u64> {
    Ok(u64::from_be_bytes(
        get(data, offset, 8)?.try_into().unwrap(),
    ))
}
fn table_len(data: &[u8], stride: usize, limit: usize) -> io::Result<usize> {
    if word(data, 0)? != 0 {
        return Err(err("unsupported sample table version"));
    }
    let count = word(data, 4)? as usize;
    if count == 0 || count > limit || data.len() != 8 + count * stride {
        return Err(err("invalid sample table length"));
    }
    Ok(count)
}
fn boxes<'a>(mut data: &'a [u8], tag: &[u8; 4]) -> io::Result<Vec<&'a [u8]>> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let n = word(data, 0)? as usize;
        if n < 8 || n > data.len() {
            return Err(err("invalid MP4 box"));
        }
        if &data[4..8] == tag {
            found.push(&data[8..n]);
        }
        data = &data[n..];
    }
    Ok(found)
}
fn one<'a>(data: &'a [u8], tag: &[u8; 4]) -> io::Result<&'a [u8]> {
    let found = boxes(data, tag)?;
    if found.len() != 1 {
        return Err(err(format!("missing or repeated MP4 box {:?}", tag)));
    }
    Ok(found[0])
}
fn track_info(
    trak: &[u8],
    movie_scale: u32,
    bytes: &mut u64,
    ranges: &mut Vec<(u64, u64)>,
) -> io::Result<(Value, Value, Option<(u64, u64, usize)>)> {
    let media = one(trak, b"mdia")?;
    let header = one(media, b"mdhd")?;
    let scale = word(header, 12)?;
    if header[0] != 0 || scale == 0 {
        return Err(err("unsupported media clock"));
    }
    let duration = word(header, 16)? as f64 / scale as f64;
    let edits = one(one(trak, b"edts")?, b"elst")?;
    let count = word(edits, 4)?;
    if edits[0] != 0 || !(1..=2).contains(&count) {
        return Err(err("unsupported edit list"));
    }
    let start = if count == 2 {
        if word(edits, 12)? != u32::MAX {
            return Err(err("invalid MP4 start"));
        }
        word(edits, 8)? as f64 / movie_scale as f64
    } else {
        0.0
    };
    let edit = 8 + 12 * (count as usize - 1);
    let played = word(edits, edit)? as f64 / movie_scale as f64;
    let skipped = word(edits, edit + 4)? as f64 / scale as f64;
    let trimmed = duration - skipped - played;
    let table = one(one(media, b"minf")?, b"stbl")?;
    let sizes = one(table, b"stsz")?;
    let size = word(sizes, 4)?;
    let n = word(sizes, 8)?;
    if !(1..=128).contains(&n) {
        return Err(err("invalid sample count"));
    }
    if sizes.len() != 12 + if size == 0 { n as usize * 4 } else { 0 } {
        return Err(err("invalid sample sizes"));
    }
    let mut sample_sizes = Vec::with_capacity(n as usize);
    for i in 0..n {
        let len = if size == 0 {
            word(sizes, 12 + i as usize * 4)?
        } else {
            size
        };
        if len == 0 {
            return Err(err("empty sample"));
        }
        *bytes += len as u64;
        sample_sizes.push(len as u64);
    }
    let timing = one(table, b"stts")?;
    let timing_count = table_len(timing, 8, n as usize)?;
    let (mut samples, mut ticks) = (0u64, 0u64);
    for i in 0..timing_count {
        let count = word(timing, 8 + i * 8)? as u64;
        let step = word(timing, 12 + i * 8)? as u64;
        if count == 0 || step == 0 {
            return Err(err("invalid sample timing"));
        }
        samples += count;
        ticks += count * step;
    }
    if samples != n as u64 || ticks != word(header, 16)? as u64 {
        return Err(err("inconsistent sample timing"));
    }
    let offsets32 = boxes(table, b"stco")?;
    let offsets64 = boxes(table, b"co64")?;
    if offsets32.len() + offsets64.len() != 1 {
        return Err(err("missing or repeated chunk offsets"));
    }
    let (offsets, stride) = if offsets32.len() == 1 {
        (offsets32[0], 4)
    } else {
        (offsets64[0], 8)
    };
    let chunks = table_len(offsets, stride, n as usize)?;
    let mapping = one(table, b"stsc")?;
    let entries = table_len(mapping, 12, chunks)?;
    let mut maps = Vec::with_capacity(entries);
    for i in 0..entries {
        let chunk = word(mapping, 8 + i * 12)? as usize;
        let count = word(mapping, 12 + i * 12)? as usize;
        let description = word(mapping, 16 + i * 12)?;
        if chunk == 0
            || chunk > chunks
            || count == 0
            || description != 1
            || (i == 0 && chunk != 1)
            || maps.last().is_some_and(|(prev, _)| chunk <= *prev)
        {
            return Err(err("invalid sample-to-chunk mapping"));
        }
        maps.push((chunk, count));
    }
    let mut current = 0;
    let mut sample = 0;
    let mut first = None;
    for i in 0..chunks {
        let chunk = i + 1;
        if current + 1 < maps.len() && maps[current + 1].0 == chunk {
            current += 1
        }
        let mut offset = if stride == 4 {
            word(offsets, 8 + i * stride)? as u64
        } else {
            wide(offsets, 8 + i * stride)?
        };
        for _ in 0..maps[current].1 {
            let len = *sample_sizes
                .get(sample)
                .ok_or_else(|| err("too many chunk samples"))?;
            let end = offset
                .checked_add(len)
                .ok_or_else(|| err("chunk offset overflow"))?;
            if sample == 0 {
                first = Some((offset, end));
            }
            ranges.push((offset, end));
            sample += 1;
            offset = end;
        }
    }
    if sample != n as usize {
        return Err(err("missing chunk samples"));
    }
    let desc = one(table, b"stsd")?;
    if word(desc, 4)? != 1 {
        return Err(err("invalid sample description"));
    }
    let mut first_video = None;
    let (kind, format) = match get(desc, 12, 4)? {
        b"avc1" => {
            let entry = one(&desc[8..], b"avc1")?;
            let dim = word(entry, 24)?;
            let config = one(
                entry.get(78..).ok_or_else(|| err("truncated avc1"))?,
                b"avcC",
            )?;
            if config.len() < 7 || config[0] != 1 || dim >> 16 == 0 || dim & 65535 == 0 || n > 30 {
                return Err(err("invalid AVC"));
            }
            let sync = boxes(table, b"stss")?;
            if sync.len() > 1 {
                return Err(err("repeated sync sample table"));
            }
            if let Some(table) = sync.first() {
                let count = table_len(table, 4, n as usize)?;
                let mut prev = 0;
                for i in 0..count {
                    let index = word(table, 8 + i * 4)?;
                    if index <= prev || index > n || (i == 0 && index != 1) {
                        return Err(err("invalid sync samples"));
                    }
                    prev = index;
                }
            }
            let nal_size = (config[4] as usize & 3) + 1;
            if nal_size == 3 {
                return Err(err("unsupported AVC length size"));
            }
            let (start, end) = first.ok_or_else(|| err("missing video sample"))?;
            first_video = Some((start, end, nal_size));
            ("video", json!(["avc1", scale, dim, config]))
        }
        b"mp4a" => {
            let entry = one(&desc[8..], b"mp4a")?;
            let esds = one(
                entry.get(28..).ok_or_else(|| err("truncated mp4a"))?,
                b"esds",
            )?;
            // DecoderSpecificInfo: AAC-LC, 48 kHz, mono. Exclude the
            // variable bitrate fields of the enclosing ES descriptor.
            let at = esds
                .windows(5)
                .position(|b| b == [5, 128, 128, 128, 5])
                .ok_or_else(|| err("missing AAC configuration"))?;
            let config = get(esds, at + 5, 5)?;
            if scale != 48000 || config[..2] != [0x11, 0x88] {
                return Err(err("invalid AAC format"));
            }
            ("audio", json!(["mp4a", scale, config]))
        }
        _ => return Err(err("unexpected live codec")),
    };
    // An AAC edit may discard the padding of the final 1024-sample access
    // unit. The sample table must still match the full encoded media clock.
    let padding = if kind == "audio" { 1024.0 / scale as f64 } else { 0.0 };
    if trimmed < -0.002 || trimmed > padding + 0.002 {
        return Err(err(format!("inconsistent {kind} track duration: played={played}, skipped={skipped}, duration={duration}")));
    }
    Ok((
        format,
        json!({"codec_type":kind,"start_time":start.to_string(),"duration":played.to_string()}),
        first_video,
    ))
}
pub(super) fn inspect(path: &Path, expected: Option<u64>) -> io::Result<Value> {
    let mut file = File::open(path)?;
    let total = file.metadata()?.len();
    let mut movie = None;
    let mut payload = 0;
    let mut payload_start = 0;
    while file.stream_position()? < total {
        let mut head = [0; 8];
        file.read_exact(&mut head)?;
        let size = word(&head, 0)? as u64;
        if size < 8 || file.stream_position()? + size - 8 > total {
            return Err(err("invalid MP4 size"));
        }
        let len = size - 8;
        match &head[4..] {
            b"moov" if movie.is_none() && len <= 256 * 1024 => {
                let mut data = vec![0; len as usize];
                file.read_exact(&mut data)?;
                movie = Some(data);
                continue;
            }
            b"mdat" if payload == 0 => {
                payload = len;
                payload_start = file.stream_position()?;
            }
            b"ftyp" | b"free" => (),
            _ => return Err(err("unexpected MP4 layout")),
        }
        file.seek(SeekFrom::Current(len as i64))?;
    }
    let movie = movie.ok_or_else(|| err("missing movie"))?;
    let scale = word(one(&movie, b"mvhd")?, 12)?;
    let tracks = boxes(&movie, b"trak")?;
    if scale == 0 || tracks.len() != 2 {
        return Err(err("invalid live tracks"));
    }
    let mut used = 0;
    let mut ranges = Vec::new();
    let (v, vt, first) = track_info(tracks[0], scale, &mut used, &mut ranges)?;
    let (a, at, _) = track_info(tracks[1], scale, &mut used, &mut ranges)?;
    if used != payload || vt["codec_type"] != "video" || at["codec_type"] != "audio" {
        return Err(err("inconsistent MP4 payload"));
    }
    ranges.sort_unstable();
    let mut end = payload_start;
    for (start, next) in ranges {
        if start != end || next <= start {
            return Err(err("invalid or overlapping sample offsets"));
        }
        end = next;
    }
    if end != payload_start + payload {
        return Err(err("incomplete sample payload"));
    }
    let (mut pos, limit, length_bytes) = first.ok_or_else(|| err("missing first video sample"))?;
    let mut idr = false;
    while pos < limit {
        if limit - pos < length_bytes as u64 {
            return Err(err("truncated AVC NAL length"));
        }
        file.seek(SeekFrom::Start(pos))?;
        let mut prefix = [0u8; 4];
        file.read_exact(&mut prefix[4 - length_bytes..])?;
        let len = u32::from_be_bytes(prefix) as u64;
        pos += length_bytes as u64;
        if len == 0 || len > limit - pos {
            return Err(err("invalid AVC NAL length"));
        }
        let mut header = [0u8; 1];
        file.read_exact(&mut header)?;
        if header[0] & 0x1f == 5 {
            idr = true;
        }
        pos += len;
    }
    if !idr {
        return Err(err("first video sample is not an IDR"));
    }
    if let Some(ms) = expected {
        verify_duration(&[vt, at], ms)?;
    }
    Ok(json!([v, a]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn live_tracks_match_across_aac_boundaries_and_reject_corruption() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let status = Command::new("ffmpeg")
            .current_dir(dir)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "color=s=64x64:r=15",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "2.5",
                "-c:v",
                "libx264",
                "-g",
                "15",
                "-bf",
                "0",
                "-c:a",
                "aac",
                "-f",
                "segment",
                "-avoid_negative_ts",
                "disabled",
                "-segment_time",
                "1",
                "-reset_timestamps",
                "1",
                "live-%08d.mp4",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let path = dir.join("live-00000000.mp4");
        let second = dir.join("live-00000001.mp4");
        let profile = inspect(&path, Some(1000)).unwrap();
        assert_eq!(profile, inspect(&second, Some(1000)).unwrap());
        assert!(inspect(&path, Some(700)).is_err());
        assert_eq!(
            profile,
            inspect(&dir.join("live-00000002.mp4"), Some(533)).unwrap()
        );
        assert_eq!(
            super::super::probe(&path).unwrap(),
            super::super::probe(&second).unwrap()
        );
        let original = fs::read(&path).unwrap();
        for kind in [b"avcC", b"mp4a", b"mdat", b"stsz"] {
            let mut data = original.clone();
            let at = data.windows(4).rposition(|x| x == kind).unwrap();
            data[at..at + 4].copy_from_slice(b"????");
            fs::write(&path, data).unwrap();
            assert!(inspect(&path, Some(1000)).is_err());
        }
        // Keep each box present and mutate its contents. This catches broken
        // sample indexes even when the mdat size and codec headers are intact.
        for (kind, at_offset) in [(b"stts", 16), (b"stsc", 20), (b"stco", 12), (b"stss", 12)] {
            let mut data = original.clone();
            let at = data.windows(4).rposition(|x| x == kind).unwrap() + at_offset;
            data[at..at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
            fs::write(&path, data).unwrap();
            assert!(inspect(&path, Some(1000)).is_err(), "{:?}", kind);
        }
        fs::write(&path, &original[..original.len() - 1]).unwrap();
        assert!(inspect(&path, None).is_err());
    }
}
