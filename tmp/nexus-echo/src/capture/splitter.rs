//! Split 48 kHz mono float packets on a shared QPC time base without synthesizing samples.
use std::{fs::{self, File}, io::{self, Write}, path::{Path, PathBuf}};
use super::audio::AudioPacket;
const HNS_PER_SECOND: u64 = 10_000_000;
const SAMPLE_RATE: u64 = 48_000;
const SEGMENT_SAMPLES: u64 = SAMPLE_RATE * 2;
pub struct ClosedAudio { pub path: PathBuf, pub sequence: u64, pub first_qpc_100ns: u64, pub sample_count: u64, pub discontinuities: Vec<(u64,u64)> }
pub struct Splitter { dir: PathBuf, origin: u64, next: Option<u64>, next_index: Option<u64>, anchor: Option<(u64,u64)>, file: Option<File>, sequence: u64, first: u64, count: u64, discontinuities: Vec<(u64,u64)> }
impl Splitter {
    pub fn new(dir: &Path, origin_qpc_100ns: u64) -> io::Result<Self> {
        if origin_qpc_100ns == 0 { return Err(io::Error::other("Reloj de video inválido")); }
        fs::create_dir_all(dir)?;
        Ok(Self { dir:dir.to_owned(), origin:origin_qpc_100ns, next:None, next_index:None, anchor:None, file:None, sequence:0, first:0, count:0, discontinuities:Vec::new() })
    }
    pub fn push(&mut self, p: AudioPacket) -> io::Result<Vec<ClosedAudio>> {
        if p.bytes.len() % 4 != 0 { return Err(io::Error::other("Paquete PCM incompleto")); }
        let packet_frames = (p.bytes.len() / 4) as u64;
        let packet_start = p.timestamp_100ns as i128 - self.origin as i128;
        let start_sample = (packet_start * SAMPLE_RATE as i128).div_euclid(HNS_PER_SECOND as i128);
        let skipped = (-start_sample).max(0).min(packet_frames as i128) as u64;
        if skipped == packet_frames { return Ok(vec![]); }
        let actual_start = (start_sample + skipped as i128) as u64;
        if p.discontinuity { eprintln!("WASAPI: discontinuidad informada en índice {}", p.device_index); }
        if let Some(expected) = self.next_index { if p.device_index != expected { return Err(io::Error::other(format!("Hueco o solapamiento de muestras PCM: índice {} esperado {}", p.device_index, expected))); } }
        let (anchor_index, anchor_time) = *self.anchor.get_or_insert((p.device_index, p.timestamp_100ns));
        let device_elapsed = p.device_index.checked_sub(anchor_index).ok_or_else(|| io::Error::other("Índice PCM retrocedió"))? as i128 * HNS_PER_SECOND as i128 / SAMPLE_RATE as i128;
        let clock_elapsed = p.timestamp_100ns as i128 - anchor_time as i128;
        if (clock_elapsed-device_elapsed).abs() > 1_500_000 { return Err(io::Error::other("Desfase del reloj de audio supera 150 ms")); }
        self.next_index = Some(p.device_index.checked_add(packet_frames).ok_or_else(|| io::Error::other("Índice PCM fuera de rango"))?);
        if p.discontinuity { self.discontinuities.push((p.timestamp_100ns,p.device_index)); }
        let mut position = self.next.unwrap_or(actual_start);
        let mut offset = skipped;
        let mut closed = vec![];
        while offset < packet_frames {
            let seq = position / SEGMENT_SAMPLES;
            if self.file.is_none() {
                self.sequence = seq; self.first = self.origin + position * HNS_PER_SECOND / SAMPLE_RATE; self.count=0;
                let path = self.path();
                self.file = Some(File::options().write(true).create_new(true).open(path)?);
            }
            if seq != self.sequence { return Err(io::Error::other("Segmentación PCM inconsistente")); }
            let take = (packet_frames-offset).min(SEGMENT_SAMPLES - position % SEGMENT_SAMPLES);
            self.file.as_mut().unwrap().write_all(&p.bytes[offset as usize * 4..(offset+take) as usize * 4])?;
            self.count += take; offset += take; position += take;
            if position % SEGMENT_SAMPLES == 0 { closed.push(self.close()?.unwrap()); }
        }
        self.next = Some(position);
        Ok(closed)
    }
    pub fn close(&mut self) -> io::Result<Option<ClosedAudio>> {
        let Some(file) = self.file.take() else { return Ok(None); };
        file.sync_all()?; Ok(Some(ClosedAudio { path:self.path(), sequence:self.sequence, first_qpc_100ns:self.first, sample_count:self.count, discontinuities:std::mem::take(&mut self.discontinuities) }))
    }
    fn path(&self) -> PathBuf { self.dir.join(format!("audio-{:08}.tmp", self.sequence)) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_on_sample_boundary_and_rejects_gap() {
        let dir = std::env::temp_dir().join(format!("copilot-split-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let origin = 100_000_000;
        let mut s = Splitter::new(&dir, origin).unwrap();
        let a = AudioPacket { bytes: vec![0; 96_001 * 4], timestamp_100ns: origin, device_index: 0, discontinuity: false };
        let closed = s.push(a).unwrap();
        assert_eq!(closed.len(), 1); assert_eq!(closed[0].sample_count, 96_000);
        let gap = AudioPacket { bytes: vec![0; 4], timestamp_100ns: origin + 3 * HNS_PER_SECOND, device_index: 144_000, discontinuity: true };
        assert!(s.push(gap).is_err());
        drop(s); fs::remove_dir_all(dir).unwrap();
    }
}




