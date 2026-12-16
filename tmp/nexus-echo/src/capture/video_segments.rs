//! Explicit controlled-window experiment, not the recording protocol.
use std::{error::Error, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicI64, Ordering}, mpsc}, time::{Duration, Instant}};
use windows_capture::{capture::{Context, GraphicsCaptureApiHandler}, encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType}, frame::Frame, graphics_capture_api::InternalCaptureControl, settings::{ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings}, window::Window};
type E = Box<dyn Error + Send + Sync>;
struct Part { dir: PathBuf, encoder: Option<VideoEncoder>, first: i64, last: i64, seq: u64, stop: Arc<AtomicBool>, origin: Arc<AtomicI64>, last_close: Arc<Mutex<Instant>>, last_frame: Arc<Mutex<Instant>>, tx: mpsc::SyncSender<(PathBuf,i64,i64)> }
impl Part {
    fn path(&self) -> PathBuf { self.dir.join(format!("video-{:08}.mp4", self.seq)) }
    fn close(&mut self) -> Result<(), E> {
        if let Some(encoder) = self.encoder.take() {
            encoder.finish()?;
            self.tx.try_send((self.path(), self.first, self.last))?;
            self.seq += 1;
            *self.last_close.lock().map_err(|_| "Error de reloj de captura")? = Instant::now();
        }
        Ok(())
    }
}
impl GraphicsCaptureApiHandler for Part {
    type Flags = (PathBuf, Arc<AtomicBool>, Arc<AtomicI64>, Arc<Mutex<Instant>>, Arc<Mutex<Instant>>, mpsc::SyncSender<(PathBuf,i64,i64)>);
    type Error = E;
    fn new(ctx: Context<Self::Flags>) -> Result<Self,E> { let (dir,stop,origin,last_close,last_frame,tx) = ctx.flags; Ok(Self { dir, encoder:None, first:0,last:0,seq:0,stop,origin,last_close,last_frame,tx }) }
    fn on_frame_arrived(&mut self, frame: &mut Frame, ctl: InternalCaptureControl) -> Result<(),E> {
        *self.last_frame.lock().map_err(|_| "Error de reloj de fotogramas")? = Instant::now();
        let t=frame.timestamp().Duration;
        let _ = self.origin.compare_exchange(0, t, Ordering::SeqCst, Ordering::SeqCst);
        if self.encoder.is_some() && (t >= self.origin.load(Ordering::SeqCst).saturating_add((self.seq as i64 + 1).saturating_mul(20_000_000)) || self.stop.load(Ordering::Acquire)) { self.close()?; }
        if self.stop.load(Ordering::Acquire) { ctl.stop(); return Ok(()); }
        if self.encoder.is_none() {
            self.first=t;
            let path=self.path();
            if path.exists() { return Err("El archivo de segmento ya existe".into()); }
            self.encoder=Some(VideoEncoder::new(VideoSettingsBuilder::new(frame.width(),frame.height()).sub_type(VideoSettingsSubType::H264).frame_rate(15),AudioSettingsBuilder::default().disabled(true),ContainerSettingsBuilder::default(),path)?);
        }
        self.last=t;
        self.encoder.as_mut().ok_or("Encoder cerrado")?.send_frame(frame)?;
        Ok(())
    }
}
/// Stops from an external timer; final close uses callback mutex, not arrival of a new frame.
pub fn run(title: &str, dir: &Path, duration: Duration) -> Result<(),E> {
    let origin = Arc::new(AtomicI64::new(0));
    let (tx,rx)=mpsc::sync_channel(16);
    run_with(title, dir, duration, origin, tx)?;
    for (path, first, last) in rx.try_iter() { eprintln!("segment {} first_qpc_100ns={} last_qpc_100ns={}", path.display(), first, last); }
    Ok(())
}
pub fn run_with(title: &str, dir: &Path, duration: Duration, origin: Arc<AtomicI64>, tx: mpsc::SyncSender<(PathBuf,i64,i64)>) -> Result<(),E> {
    run_with_stop(title, dir, duration, origin, tx, Arc::new(AtomicBool::new(false)))
}
pub fn run_with_stop(title: &str, dir: &Path, duration: Duration, origin: Arc<AtomicI64>, tx: mpsc::SyncSender<(PathBuf,i64,i64)>, stop: Arc<AtomicBool>) -> Result<(),E> {
    std::fs::create_dir_all(dir)?;
    use windows_capture::settings::TryIntoCaptureItemWithType;
    let item=Window::from_name(title)?.try_into_capture_item()?.0;
    run_item(item, dir, duration, origin, tx, stop)
}
pub fn run_item(item: windows::Graphics::Capture::GraphicsCaptureItem, dir: &Path, duration: Duration, origin: Arc<AtomicI64>, tx: mpsc::SyncSender<(PathBuf,i64,i64)>, stop: Arc<AtomicBool>) -> Result<(),E> {
    std::fs::create_dir_all(dir)?;
    let initial_size=item.Size()?;
    let last_close=Arc::new(Mutex::new(Instant::now()));
    let last_frame=Arc::new(Mutex::new(Instant::now()));
    let settings=Settings::new(super::picker::PickedItem(item.clone()),CursorCaptureSettings::Default,DrawBorderSettings::Default,SecondaryWindowSettings::Default,MinimumUpdateIntervalSettings::Default,DirtyRegionSettings::Default,ColorFormat::Bgra8,(dir.to_owned(),stop.clone(),origin,last_close.clone(),last_frame.clone(),tx));
    let control=Part::start_free_threaded(settings)?;
    let deadline=std::time::Instant::now()+duration;
    let mut failure=None;
    while Instant::now()<deadline && !stop.load(Ordering::Acquire) {
        if control.is_finished() { failure=Some("La captura de ventana terminó inesperadamente"); break; }
        let size=match item.Size() { Ok(size)=>size, Err(_)=>{ failure=Some("No se pudo consultar el tamaño de la ventana"); break; } };
        if size.Width!=initial_size.Width || size.Height!=initial_size.Height { failure=Some("Cambió el tamaño de la ventana"); break; }
        if last_frame.lock().map_err(|_| "Error de reloj de fotogramas")?.elapsed() >= Duration::from_secs(1) {
            failure=Some("La ventana dejó de entregar fotogramas durante 1 segundo"); break;
        }
        if last_close.lock().map_err(|_| "Error de reloj de captura")?.elapsed() >= Duration::from_millis(2400) {
            failure=Some("La ventana no entregó fotogramas suficientes para cerrar un fragmento a tiempo"); break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true,Ordering::Release);
    { let callback=control.callback(); callback.lock().close()?; }
    control.stop()?;
    if let Some(message)=failure { return Err(message.into()); }
    Ok(())
}








