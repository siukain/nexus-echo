//! Segment finalization primitive. Inputs must be closed, same-interval captures.
use std::{fs, io, path::PathBuf, process::Command, sync::mpsc::{self, Receiver, SyncSender}, thread::{self, JoinHandle}};
use crate::recording;
// The initial WGC encoder remains native-sized; this limits published fragments.
const VIDEO_FILTER: &str = "tpad=stop_mode=clone:stop_duration=0.150,scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2";

pub struct Segment {
    pub directory: PathBuf,
    pub video: PathBuf,
    pub pcm: PathBuf,
    pub video_qpc_100ns: u64,
    pub audio_qpc_100ns: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub discontinuities: Vec<(u64,u64)>,
}
pub struct Finalized { pub sequence: u64, pub start_ms: u64, pub end_ms: u64 }
// A pair of FFmpeg closes can arrive together while another mux is in flight.
// Queue paths to closed files only, never uncompressed frames or audio.
const PENDING_SEGMENTS: usize = 4;
pub fn worker() -> (SyncSender<Segment>, Receiver<Result<Finalized, String>>, JoinHandle<()>) {
    let (tx, rx) = mpsc::sync_channel::<Segment>(PENDING_SEGMENTS);
    let (result_tx, result_rx) = mpsc::sync_channel(PENDING_SEGMENTS + 1);
    let handle = thread::spawn(move || {
        let mut reference = recording::StreamReference::default();
        for segment in rx {
            let result = finalize(segment, &mut reference).map_err(|e| e.to_string());
            let failed = result.is_err();
            if result_tx.send(result).is_err() || failed { break; }
        }
    });
    (tx, result_rx, handle)
}
// Only publish an anchor for a committed segment. A failed mapping cannot
// invalidate a recording. Consumers must cross-check sequence and manifest.
fn publish_anchor(s:&Segment, sequence:u64) -> io::Result<()> {
    let before=super::cpu_probe::qpc().map_err(|e|io::Error::other(e.to_string()))?;
    let epoch=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(io::Error::other)?.as_millis() as u64;
    let after=super::cpu_probe::qpc().map_err(|e|io::Error::other(e.to_string()))?;
    if after<before || after-before>50_000 {return Err(io::Error::other("Muestra de reloj inestable"));}
    let age=((before+(after-before)/2) as u64).checked_sub(s.video_qpc_100ns).ok_or_else(||io::Error::other("QPC inválido"))?;
    let start=epoch.checked_sub(age/10_000).ok_or_else(||io::Error::other("Tiempo inválido"))?;
    let anchor=serde_json::json!({"sequence":sequence,"media_start_ms":s.start_ms,"start_epoch_ms":start,"end_epoch_ms":start+(s.end_ms-s.start_ms)});
    let target=s.directory.join(format!("anchor-{sequence:08}.json"));
    let mut temp=tempfile::NamedTempFile::new_in(&s.directory)?;
    serde_json::to_writer(&mut temp,&anchor)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(target).map_err(|e|e.error)?;
    Ok(())
}
fn finalize(s: Segment, reference: &mut recording::StreamReference) -> io::Result<Finalized> {
    let muxed = s.directory.join(format!("segment-{}-{}.tmp", s.start_ms, s.end_ms));
    if muxed.exists() { return Err(io::Error::other("Ya existe un temporal de segmento")); }
    let expected_ms = s.end_ms.checked_sub(s.start_ms).filter(|v| *v > 0).ok_or_else(|| io::Error::other("Intervalo inválido"))?;
    let offset = checked_offset(s.audio_qpc_100ns, s.video_qpc_100ns)?;
    let result = (|| {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("ffmpeg");
        cmd.creation_flags(0x08000000);
        cmd.args(["-v", "error", "-nostdin", "-i"]).arg(&s.video);
        if offset >= 0.0 { cmd.args(["-itsoffset", &format!("{offset:.7}")]); }
        else { cmd.args(["-ss", &format!("{:.7}", -offset)]); }
        cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "1", "-i"]).arg(&s.pcm)
            .args(["-map", "0:v:0", "-map", "1:a:0"]);
        let encoder=std::env::var("MC_EXPERIMENTAL_ENCODER").unwrap_or_default();
        if matches!(encoder.as_str(),"pipe"|"pipe-nvenc") && s.video.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("video-")) {
            cmd.args(["-c:v","copy"]);
        } else if encoder=="nvenc" {
            cmd.args(["-vf",VIDEO_FILTER]);
            cmd.args(["-c:v","h264_nvenc","-preset","p1","-tune","ll","-bf","0","-b:v","1500k"]);
        } else {cmd.args(["-vf",VIDEO_FILTER,"-c:v","libx264","-preset","ultrafast"]);}
        let output=cmd.args(["-c:a", "aac", "-t", &format!("{:.3}", expected_ms as f64/1000.0), "-f", "mp4", "-n"]).arg(&muxed).output()?;
        if !output.status.success() { return Err(io::Error::other(format!("FFmpeg: {}", String::from_utf8_lossy(&output.stderr)))); }
        let sequence = reference.commit_timed(&s.directory, &muxed, s.start_ms, s.end_ms)?;
        // The previous prefix remained durable until the manifest was replaced.
        // Sample immediately, before writing the separate playback anchor.
        if std::env::var_os("MC_TRACE_COMMITS").is_some() {
            if let Ok(now) = super::cpu_probe::qpc() {
                let tail = (now as u64).saturating_sub(s.audio_qpc_100ns);
                eprintln!("published={sequence} tail_ms={}", tail.div_ceil(10_000));
            }
        }
        if let Err(e)=publish_anchor(&s,sequence){ eprintln!("Ancla no disponible: {e}"); }
        recording::record_discontinuities(&s.directory, &s.discontinuities)?;
        Ok(Finalized { sequence, start_ms: s.start_ms, end_ms: s.end_ms })
    })();
    if result.is_ok() { let _ = fs::remove_file(&s.video); let _ = fs::remove_file(&s.pcm); }
    // Keep source inputs on failure for diagnosis; remove only the failed mux output.
    if result.is_err() { let _ = fs::remove_file(&muxed); }
    result
}

fn checked_offset(audio:u64, video:u64) -> io::Result<f64> {
    let delta=audio as i128-video as i128;
    if delta.abs()>1_500_000 { return Err(io::Error::other("Desfase inicial de audio y video supera 150 ms")); }
    Ok(delta as f64/10_000_000.0)
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn rejects_initial_offset_beyond_tolerance() {
        assert!(checked_offset(10_000_000,11_500_000).is_ok());
        assert!(checked_offset(10_000_000,11_500_001).is_err());
        assert!(checked_offset(11_500_001,10_000_000).is_err());
    }
}
#[cfg(test)] mod scale_tests {
    use super::*;
    #[test] fn large_source_scales_to_720p_with_even_dimensions() {
        let file=std::env::temp_dir().join(format!("copilot-scale-{}.mp4",std::process::id()));
        let output=Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=1920x1080:rate=1","-frames:v","1","-vf",VIDEO_FILTER,"-c:v","libx264","-y"]).arg(&file).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let info=Command::new("ffprobe").args(["-v","error","-select_streams","v:0","-show_entries","stream=width,height","-of","json"]).arg(&file).output().unwrap();
        let _=fs::remove_file(file); assert!(info.status.success());
        let data:serde_json::Value=serde_json::from_slice(&info.stdout).unwrap();
        assert_eq!(data["streams"][0]["width"],1280); assert_eq!(data["streams"][0]["height"],720);
    }
}



