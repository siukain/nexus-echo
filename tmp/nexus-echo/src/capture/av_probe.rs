//! Isolated end-to-end audio/video probe. Not a durable segmented recording.
use std::{fs::{self, File}, io::{self, Write}, path::Path, process::Command, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}, mpsc}, thread, time::{Duration, Instant}};
use windows_capture::{capture::{Context, GraphicsCaptureApiHandler}, encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType}, frame::Frame, graphics_capture_api::InternalCaptureControl, settings::{ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings}};
use super::{audio, picker, CaptureError};
struct Video { encoder: Option<VideoEncoder>, started: Instant, first_timestamp: Arc<AtomicU64> }
impl GraphicsCaptureApiHandler for Video {
    type Flags = (String, u32, u32, Arc<AtomicU64>);
    type Error = CaptureError;
    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (path, width, height, first_timestamp) = ctx.flags;
        let encoder = VideoEncoder::new(VideoSettingsBuilder::new(width, height).sub_type(VideoSettingsSubType::H264).frame_rate(15), AudioSettingsBuilder::default().disabled(true), ContainerSettingsBuilder::default(), path)?;
        Ok(Self { encoder: Some(encoder), started: Instant::now(), first_timestamp })
    }
    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let timestamp = u64::try_from(frame.timestamp().Duration)?;
        let _ = self.first_timestamp.compare_exchange(0, timestamp, Ordering::SeqCst, Ordering::SeqCst);
        self.encoder.as_mut().ok_or("encoder cerrado")?.send_frame(frame)?;
        if self.started.elapsed() >= Duration::from_secs(3) { self.encoder.take().ok_or("encoder cerrado")?.finish()?; control.stop(); }
        Ok(())
    }
}
/// Records an explicit short probe to a new output. Requires ffmpeg in PATH.
pub fn run(output: &str, test_title: Option<&str>) -> Result<(), CaptureError> {
    let target = Path::new(output);
    if target.exists() { return Err("El archivo de destino ya existe".into()); }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let video = parent.join(format!(".av-probe-{nonce}-video.mp4"));
    let pcm = parent.join(format!(".av-probe-{nonce}-audio.f32"));
    let muxed = parent.join(format!(".av-probe-{nonce}-muxed.mp4"));
    let result = (|| -> Result<(), CaptureError> {
        let capture = |item: windows::Graphics::Capture::GraphicsCaptureItem| -> Result<(), CaptureError> {
        let dimensions = item.Size()?;
        if dimensions.Width <= 0 || dimensions.Height <= 0 { return Err("Tamaño inválido".into()); }
        let (packets_tx, packets_rx) = mpsc::sync_channel::<audio::AudioPacket>(64);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let audio_stop = stop.clone();
        let audio_thread = thread::spawn(move || audio::run(audio_stop, packets_tx, ready_tx));
        let pcm_path = pcm.clone();
        let collector = thread::spawn(move || -> io::Result<Option<u64>> {
            let mut file = File::create(pcm_path)?; let mut first = None;
            for packet in packets_rx { if first.is_none() { first = Some(packet.timestamp_100ns); } file.write_all(&packet.bytes)?; }
            file.sync_all()?; Ok(first)
        });
        let ready = ready_rx.recv().map_err(|e| e.to_string()).and_then(|r| r);
        let first_video = Arc::new(AtomicU64::new(0));
        let capture_result = if let Err(e) = ready { Err(e) } else {
            let settings = Settings::new(picker::PickedItem(item), CursorCaptureSettings::Default, DrawBorderSettings::Default, SecondaryWindowSettings::Default, MinimumUpdateIntervalSettings::Default, DirtyRegionSettings::Default, ColorFormat::Bgra8, (video.to_string_lossy().into_owned(), dimensions.Width as u32, dimensions.Height as u32, first_video.clone()));
            Video::start(settings).map_err(|e| e.to_string())
        };
        stop.store(true, Ordering::Release);
        let audio_result = audio_thread.join().map_err(|_| "El hilo de micrófono terminó inesperadamente")?;
        let first_audio = collector.join().map_err(|_| "El escritor de audio terminó inesperadamente")??;
        capture_result.map_err(io::Error::other)?; audio_result.map_err(io::Error::other)?;
        let first_audio = first_audio.ok_or("No se recibieron muestras de micrófono")?;
        let video_time = first_video.load(Ordering::SeqCst);
        if video_time == 0 { return Err("No se recibieron fotogramas".into()); }
        let delta = (first_audio as i128 - video_time as i128) as f64 / 10_000_000.0;
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-i"]).arg(&video);
        if delta >= 0.0 { cmd.args(["-itsoffset", &format!("{delta:.7}")]); }
        else { cmd.args(["-ss", &format!("{:.7}", -delta)]); }
        let result = cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "1", "-i"]).arg(&pcm).args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-shortest", "-n"]).arg(&muxed).output()?;
        if !result.status.success() { return Err(format!("FFmpeg: {}", String::from_utf8_lossy(&result.stderr)).into()); }
        fs::rename(&muxed, target)?;
        Ok(())
        };
        if let Some(title) = test_title {
            use windows_capture::settings::TryIntoCaptureItemWithType;
            capture(windows_capture::window::Window::from_name(title)?.try_into_capture_item()?.0)
        } else {
            picker::with_selection(None, capture)?.ok_or_else(|| "Windows no devolvió una selección".into())
        }
    })();
    let _ = fs::remove_file(video); let _ = fs::remove_file(pcm); let _ = fs::remove_file(muxed); result
}



