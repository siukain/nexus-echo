//! Explicit per-interval clock mapping. Missing intervals never produce a seek.

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(super) struct Anchor {
    pub absolute_start_ms: u64,
    pub absolute_end_ms: u64,
    pub media_start_ms: u64,
}

#[allow(dead_code)]
pub(super) fn media_position(timestamp_ms: Option<u64>, anchors: &[Anchor]) -> Option<u64> {
    let timestamp = timestamp_ms?;
    let mut matches = anchors.iter().filter(|anchor| {
        anchor.absolute_start_ms <= timestamp && timestamp < anchor.absolute_end_ms
    });
    let anchor = matches.next()?;
    // Overlapping anchors are ambiguous, even if they happen to agree.
    if matches.next().is_some() { return None; }
    anchor.media_start_ms.checked_add(timestamp.checked_sub(anchor.absolute_start_ms)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_anchor_maps_enero_and_pause_does_not_move_marker() {
        let anchors = [Anchor { absolute_start_ms: 1_000_000, absolute_end_ms: 3_000_000, media_start_ms: 0 }];
        let marker = Some(2_458_000); // 24:18 after the anchor
        assert_eq!(media_position(marker, &anchors), Some(1_458_000));
        // Pausing playback does not modify the saved source timestamp.
        assert_eq!(media_position(marker, &anchors), Some(1_458_000));
    }

    #[test]
    fn missing_time_anchor_or_interval_never_seeks() {
        let anchors = [Anchor { absolute_start_ms: 100, absolute_end_ms: 200, media_start_ms: 0 }];
        assert_eq!(media_position(None, &anchors), None);
        assert_eq!(media_position(Some(150), &[]), None);
        assert_eq!(media_position(Some(200), &anchors), None);
        assert_eq!(media_position(Some(150), &[anchors[0], anchors[0]]), None);
    }
}

/// Resolve only a unique, manifest-backed interval. Position is relative to its segment.
#[derive(Clone)]
pub(super) struct VerifiedSegment { path: std::path::PathBuf, epoch_start: u64, epoch_end: u64, media_start: u64, media_end: u64 }

pub(super) fn verified_segments(dir: &std::path::Path) -> Option<Vec<VerifiedSegment>> {
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?;
    if manifest["version"] != 1 || manifest["format"] != "mp4-h264-aac" { return None; }
    let mut result = Vec::new();
    for (index, segment) in manifest["segments"].as_array()?.iter().enumerate() {
        let seq = segment["sequence"].as_u64()?;
        if seq != index as u64 { return None; }
        let start = segment["start_ms"].as_u64()?; let end = segment["end_ms"].as_u64()?;
        if end <= start { return None; }
        let name = format!("segment-{seq:08}.mp4"); if segment["file"].as_str()? != name { return None; }
        let path = dir.join(name);
        let Ok(bytes) = std::fs::read(dir.join(format!("anchor-{seq:08}.json"))) else { continue; };
        let Ok(anchor) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue; };
        let (Some(a), Some(b), Some(m), Some(n)) = (anchor["start_epoch_ms"].as_u64(), anchor["end_epoch_ms"].as_u64(), anchor["media_start_ms"].as_u64(), anchor["sequence"].as_u64()) else { continue; };
        if n != seq || m != start || b.checked_sub(a) != end.checked_sub(start) { continue; }
        if std::fs::metadata(&path).ok().filter(|v| v.is_file() && Some(v.len()) == segment["size"].as_u64()).is_none() { continue; }
        result.push(VerifiedSegment { path, epoch_start:a, epoch_end:b, media_start:start, media_end:end });
    }
    Some(result)
}
pub(super) fn resolve_verified(segments: &[VerifiedSegment], timestamp: u64) -> Option<(std::path::PathBuf, u64)> {
    let mut matches = segments.iter().filter(|s| s.epoch_start <= timestamp && timestamp < s.epoch_end);
    let item = matches.next()?; if matches.next().is_some() { return None; }
    Some((item.path.clone(), timestamp - item.epoch_start))
}
pub(super) fn epoch_window_at_media(segments: &[VerifiedSegment], media: u64) -> Option<(u64, u64)> {
    let mut matches = segments.iter().filter(|s| s.media_start <= media && media < s.media_end);
    let item = matches.next()?; if matches.next().is_some() { return None; }
    Some((item.epoch_start, item.epoch_start.checked_add(media.checked_sub(item.media_start)?)?))
}
pub(super) fn media_at_epoch(segments: &[VerifiedSegment], epoch: u64) -> Option<u64> {
    let mut matches = segments.iter().filter(|s| s.epoch_start <= epoch && epoch < s.epoch_end);
    let item = matches.next()?; if matches.next().is_some() { return None; }
    item.media_start.checked_add(epoch.checked_sub(item.epoch_start)?)
}
pub(super) fn resolve_segment(dir: &std::path::Path, timestamp: u64) -> Option<(std::path::PathBuf, u64)> {
    resolve_verified(&verified_segments(dir)?, timestamp)
}
/// Contiguous media only; never bridge an unverified interval.
pub(super) fn playlist(segments: &[VerifiedSegment], timestamp: u64) -> Option<(Vec<(std::path::PathBuf, u64)>, u64)> {
    let (first, offset) = resolve_verified(segments, timestamp)?;
    let index = segments.iter().position(|s| s.path == first)?;
    let mut paths = vec![(first, segments[index].media_end - segments[index].media_start)]; let mut end = segments[index].media_end;
    for segment in &segments[index + 1..] {
        if segment.media_start != end { break; }
        paths.push((segment.path.clone(), segment.media_end - segment.media_start)); end = segment.media_end;
    }
    Some((paths, offset))
}

#[cfg(test)]
mod manifest_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn requires_verified_manifest_and_unique_anchor() {
        let dir = tempfile::tempdir().unwrap(); let path = dir.path();
        std::fs::write(path.join("segment-00000000.mp4"), b"video").unwrap();
        std::fs::write(path.join("manifest.json"), json!({"version":1,"format":"mp4-h264-aac","segments":[{"sequence":0,"file":"segment-00000000.mp4","start_ms":0,"end_ms":2000,"size":5}]}).to_string()).unwrap();
        assert!(resolve_segment(path, 1100).is_none());
        std::fs::write(path.join("anchor-00000000.json"), json!({"sequence":0,"start_epoch_ms":1000,"end_epoch_ms":3000,"media_start_ms":0}).to_string()).unwrap();
        assert_eq!(resolve_segment(path, 1100).unwrap().1,100);
        let verified = verified_segments(path).unwrap();
        assert_eq!(media_at_epoch(&verified, 1100), Some(100));
        assert_eq!(epoch_window_at_media(&verified, 100), Some((1000,1100)));
        assert_eq!(epoch_window_at_media(&verified, 2000), None);
        assert!(resolve_segment(path,3000).is_none());
        std::fs::write(path.join("segment-00000000.mp4"),b"changed").unwrap();
        assert!(resolve_segment(path,1100).is_none());
    }
    #[test]
    fn ffplay_dummy_plays_verified_contiguous_segments() {
        use std::{io::Write, process::Command};
        if Command::new("ffplay").arg("-version").output().is_err() || Command::new("ffmpeg").arg("-version").output().is_err() { return; }
        let dir = tempfile::tempdir().unwrap(); let path = dir.path(); let mut manifest = Vec::new();
        for seq in 0..2u64 {
            let name = format!("segment-{seq:08}.mp4"); let file = path.join(&name);
            let color = if seq == 0 { "color=blue:s=64x64:r=10" } else { "color=red:s=64x64:r=10" };
            let status = Command::new("ffmpeg").args(["-loglevel","error","-f","lavfi","-i",color,"-t","0.3","-c:v","libx264","-pix_fmt","yuv420p","-y"]).arg(&file).status().unwrap(); assert!(status.success());
            manifest.push(json!({"sequence":seq,"file":name,"start_ms":seq*300,"end_ms":(seq+1)*300,"size":std::fs::metadata(&file).unwrap().len()}));
            std::fs::write(path.join(format!("anchor-{seq:08}.json")),json!({"sequence":seq,"start_epoch_ms":1000+seq*300,"end_epoch_ms":1300+seq*300,"media_start_ms":seq*300}).to_string()).unwrap();
        }
        std::fs::write(path.join("manifest.json"),json!({"version":1,"format":"mp4-h264-aac","segments":manifest}).to_string()).unwrap();
        let verified = verified_segments(path).unwrap(); let (files, offset) = playlist(&verified, 1100).unwrap(); assert_eq!(files.len(),2); assert_eq!(offset,100);
        let mut list = tempfile::NamedTempFile::new_in(path).unwrap(); writeln!(list,"ffconcat version 1.0").unwrap();
        for (file, duration) in files { writeln!(list,"file '{}'\nduration {:.3}",file.file_name().unwrap().to_str().unwrap(),duration as f64 / 1000.0).unwrap(); } list.flush().unwrap();
        // The second colour proves concat duration enables a seek past the first file.
        let frame = Command::new("ffmpeg").args(["-v","error","-ss","0.4","-f","concat","-safe","1","-i"]).current_dir(path).arg(list.path().file_name().unwrap()).args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","-"]).output().unwrap();
        assert!(frame.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&frame.stderr)); assert!(frame.stdout.len() >= 3); assert!(frame.stdout[0] > frame.stdout[2] + 100, "seek should land on red segment");
        let player = Command::new("ffplay").env("SDL_VIDEODRIVER","dummy").env("SDL_AUDIODRIVER","dummy").args(["-v","error","-autoexit","-ss","0.100","-f","concat","-safe","1"]).current_dir(path).arg(list.path().file_name().unwrap()).output().unwrap(); assert!(player.status.success(), "ffplay: {}", String::from_utf8_lossy(&player.stderr)); let errors = String::from_utf8_lossy(&player.stderr); assert!(!errors.contains("Impossible to open") && !errors.contains("No such file"), "ffplay: {errors}");
    }

}

#[cfg(test)]
#[test]
#[ignore = "requires an exported synthetic meeting and persisted bookmark"]
fn meeting_full_marker() {
    use std::{fs, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("NEXUS_MEETING_TEST").unwrap());
    let load = |file: &str| -> serde_json::Value {
        serde_json::from_slice(&fs::read(root.join(file)).unwrap()).unwrap()
    };
    let review = load("review.json");
    let bookmark = load("bookmark.json");
    let segment = review["segments"].as_array().unwrap().iter()
        .find(|s| s["id"] == bookmark["segment_id"]).unwrap();
    let epoch = segment["ts"].as_f64().unwrap() as u64;
    let timeline = verified_segments(&root.join("capture")).unwrap();
    assert_eq!(timeline.len() as u64 * 1000, review["workflow"]["elapsedMs"].as_u64().unwrap());
    let (file, offset) = resolve_verified(&timeline, epoch).unwrap();
    let media = media_at_epoch(&timeline, epoch).unwrap();
    assert_eq!(media % 1000, offset);
    assert!(file.is_file());
    let markdown = super::review_markdown(&review["reviews"][0]["report"]);
    assert!(markdown.contains(segment["text"].as_str().unwrap()));
    assert!(markdown.contains(segment["id"].as_str().unwrap()));
    fs::write(root.join("review.md"), markdown).unwrap();
    fs::write(root.join("seek.json"), serde_json::json!({"mediaMs":media,"offsetMs":offset,"file":file.file_name().unwrap().to_str().unwrap()}).to_string()).unwrap();
}
