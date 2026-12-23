//! Experimental CPU duplication path; memory and capture behavior require measurement.
use std::{fs::{self,File},io::{self,Write},path::Path,process::Command,sync::{Arc,Mutex,atomic::{AtomicBool,Ordering},mpsc},thread,time::{Duration,Instant}};
use windows_capture::{capture::{Context,GraphicsCaptureApiHandler},encoder::{AudioSettingsBuilder,ContainerSettingsBuilder,VideoEncoder,VideoSettingsBuilder,VideoSettingsSubType},frame::Frame,graphics_capture_api::InternalCaptureControl,settings::{ColorFormat,CursorCaptureSettings,DirtyRegionSettings,DrawBorderSettings,MinimumUpdateIntervalSettings,SecondaryWindowSettings,Settings},window::Window};
use super::{audio,CaptureError};
#[path="pipe_encoder.rs"] mod pipe_encoder;
#[link(name="kernel32")] unsafe extern "system" {fn QueryPerformanceCounter(value:*mut i64)->i32; fn QueryPerformanceFrequency(value:*mut i64)->i32;}
pub(super) fn qpc() -> Result<i64,CaptureError> {let(mut count,mut freq)=(0i64,0i64); if unsafe{QueryPerformanceCounter(&mut count)}==0 || unsafe{QueryPerformanceFrequency(&mut freq)}==0 || freq<=0 {return Err("QPC no disponible".into());} Ok(((count as i128*10_000_000)/freq as i128) as i64)}
#[path="persistent.rs"] mod persistent;
struct Latest { pixels:Arc<Vec<u8>>, timestamp:i64 }
struct Source { latest:Arc<Mutex<Option<Latest>>>, source:(u32,u32), output:(u32,u32) }

// Keep encoder dimensions even without rejecting a large source window.
fn output_size(width:u32,height:u32)->Result<(u32,u32),CaptureError> {
 if width<2 || height<2 {return Err("Tamaño de ventana demasiado pequeño para H.264".into());}
 let scale=(1280.0/width as f64).min(720.0/height as f64).min(1.0);
 Ok(((((width as f64*scale) as u32)&!1).max(2),(((height as f64*scale) as u32)&!1).max(2)))
}
#[cfg(test)] mod dimensions_tests {
 use super::output_size;
 #[test] fn scales_4k_and_preserves_small_sources() {
  assert_eq!(output_size(3840,2160).unwrap(),(1280,720));
  assert_eq!(output_size(640,360).unwrap(),(640,360));
  assert_eq!(output_size(2160,3840).unwrap(),(404,720));
  assert!(output_size(1,720).is_err());
 }
}

/// Experimental bounded-output video producer for the durable pipeline. It sends only
/// finalized segments and keeps at most one encoder finalization outstanding.
pub fn run_durable(title:&str, directory:&Path, duration:Duration, origin:Arc<std::sync::atomic::AtomicI64>, tx:mpsc::SyncSender<(std::path::PathBuf,i64,i64)>, stop:Arc<AtomicBool>,pcm:Option<mpsc::Receiver<Vec<u8>>>) -> Result<(),CaptureError> {
 use windows_capture::settings::TryIntoCaptureItemWithType;
 let item=Window::from_name(title)?.try_into_capture_item()?.0;
 run_durable_item(item,directory,duration,origin,tx,stop,pcm)
}
/// Experimental selected-window variant; memory overhead is not yet characterized.
pub fn run_durable_item(item:windows::Graphics::Capture::GraphicsCaptureItem, directory:&Path, duration:Duration, origin:Arc<std::sync::atomic::AtomicI64>, tx:mpsc::SyncSender<(std::path::PathBuf,i64,i64)>, stop:Arc<AtomicBool>,pcm:Option<mpsc::Receiver<Vec<u8>>>) -> Result<(),CaptureError> {
 let size=item.Size()?;
 let source=(u32::try_from(size.Width)?,u32::try_from(size.Height)?);
 let output=output_size(source.0,source.1)?;
 let latest=Arc::new(Mutex::new(None));
 let settings=Settings::new(super::picker::PickedItem(item.clone()),CursorCaptureSettings::Default,DrawBorderSettings::Default,SecondaryWindowSettings::Default,MinimumUpdateIntervalSettings::Default,DirtyRegionSettings::Default,ColorFormat::Bgra8,(latest.clone(),source,output));
 let control=Source::start_free_threaded(settings)?;
 let result=(|| -> Result<(),CaptureError> {
  let deadline=Instant::now()+Duration::from_secs(3);
  while latest.lock().map_err(|_|"Copia inaccesible")?.is_none() {
   if stop.load(Ordering::Acquire) {return Err("Captura detenida antes del primer fotograma".into());}
   if control.is_finished() || Instant::now()>=deadline {return Err("No llegó primer fotograma".into());}
   thread::sleep(Duration::from_millis(10));
  }
  if let Some(pcm)=pcm {
   return persistent::run(directory,output,duration,origin,tx,pcm,&latest,stop.clone(),||{
    if control.is_finished(){return Err("La ventana se cerró".into());}
    let current=item.Size()?;
    if current.Width!=size.Width || current.Height!=size.Height{return Err("Cambió el tamaño de la ventana".into());}
    Ok(())
   });
  }
  fn make(path:std::path::PathBuf, output:(u32,u32))->Result<pipe_encoder::Encoder,String>{
   let backend=std::env::var("MC_EXPERIMENTAL_ENCODER").unwrap_or_default();
   if matches!(backend.as_str(),"pipe"|"pipe-nvenc"){return pipe_encoder::Encoder::pipe(path,output,backend=="pipe-nvenc").map_err(|e|e.to_string());}
   wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;
   let r=VideoEncoder::new(VideoSettingsBuilder::new(output.0,output.1).sub_type(VideoSettingsSubType::H264).frame_rate(15),AudioSettingsBuilder::default().disabled(true),ContainerSettingsBuilder::default(),path).map_err(|e|e.to_string());
   unsafe{wasapi::deinitialize();} r.map(pipe_encoder::Encoder::Media)
  }
  let path=|n:u64|directory.join(format!("video-{n:08}.mp4"));
  let mut encoder=make(path(0),output).map_err(io::Error::other)?;
  // Start FFmpeg only in the last half-second, after the preceding mux.
  // Media Foundation keeps its original full-segment warm-up.
  let warm_tick=if matches!(encoder,pipe_encoder::Encoder::Pipe(_)){22}else{0};
  let mut prewarm:Option<thread::JoinHandle<Result<pipe_encoder::Encoder,String>>>=None;
  // FFmpeg may finish out of order under load. Only publish the FIFO head.
  // Media Foundation still has a single outstanding encoder close.
  let close_limit=if matches!(encoder,pipe_encoder::Encoder::Pipe(_)){2}else{1};
  type Close = thread::JoinHandle<Result<(std::path::PathBuf,i64,i64),String>>;
  let mut closing=std::collections::VecDeque::<Close>::new();
  let publish=|h:Close| -> Result<(),CaptureError> {
   let part=h.join().map_err(|_|"Cierre interrumpido")?.map_err(io::Error::other)?;
   tx.try_send(part)?;
   Ok(())
  };
  let mut first=0; let mut last=0; let mut seq=0u64; let mut tick=0u64; let begin=Instant::now();
  while begin.elapsed()<duration && !stop.load(Ordering::Acquire) {
   if control.is_finished(){return Err("La ventana se cerró".into());}
   let current=item.Size()?; if current.Width!=size.Width || current.Height!=size.Height{return Err("Cambió el tamaño de la ventana".into());}
   while closing.front().is_some_and(|h|h.is_finished()) {
    publish(closing.pop_front().unwrap())?;
   }
   if tick>0 && tick%30==0 {
    if closing.len()>=close_limit{return Err("Cola de cierre ocupada".into());}
    let h=prewarm.take().ok_or("Falta encoder precalentado")?; if !h.is_finished(){return Err("Encoder siguiente no está listo".into());}
    let next=h.join().map_err(|_|"Precalentamiento interrumpido")?.map_err(io::Error::other)?;
    let old=std::mem::replace(&mut encoder,next); let oldpath=path(seq); let (a,b)=(first,last);
    closing.push_back(thread::spawn(move||{
     let media=matches!(old,pipe_encoder::Encoder::Media(_));
     if media {wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;}
     let result=old.finish().map_err(|e|e.to_string());
     if media {unsafe{wasapi::deinitialize();}}
     result.map(|_|(oldpath,a,b))
    }));
    seq+=1;first=0;
   }
   if tick%30==warm_tick && Duration::from_secs((seq+1)*2)<duration {
    let p=path(seq+1);
    prewarm=Some(thread::spawn(move||make(p,output)));
   }
   let target=begin+Duration::from_nanos(tick.saturating_mul(1_000_000_000)/15);
   if Instant::now().saturating_duration_since(target)>Duration::from_millis(150){return Err("Retraso del encoder supera 150 ms".into());}
   let guard=latest.lock().map_err(|_|"Copia inaccesible")?;let frame=guard.as_ref().ok_or("Falta fotograma")?;let now=qpc()?;
   let now=presentation_time(now,frame.timestamp)?; if first==0{first=now;if origin.compare_exchange(0,now,Ordering::SeqCst,Ordering::SeqCst).is_ok(){eprintln!("cpu_origin_qpc_100ns={now}");}eprintln!("cpu_segment={seq} first_qpc_100ns={now}");}last=now;
   encoder.send_frame_buffer(&frame.pixels,now)?; drop(guard);tick+=1;
   let next=begin+Duration::from_nanos(tick.saturating_mul(1_000_000_000)/15); if let Some(delay)=next.checked_duration_since(Instant::now()){thread::sleep(delay);}
  }
  for h in closing {publish(h)?;}
  encoder.finish()?;tx.try_send((path(seq),first,last))?;
  if let Some(h)=prewarm.take(){let unused=h.join().map_err(|_|"Precalentamiento interrumpido")?.map_err(io::Error::other)?;drop(unused);let _=fs::remove_file(path(seq+1));}
  Ok(())
 })();
 stop.store(true,Ordering::Release);let stopped=control.stop();result?;stopped?;Ok(())
}
impl GraphicsCaptureApiHandler for Source {
 fn use_warp() -> bool { std::env::var("MC_EXPERIMENTAL_ENCODER").as_deref() == Ok("pipe") }
 type Flags=(Arc<Mutex<Option<Latest>>>,(u32,u32),(u32,u32)); type Error=CaptureError;
 fn new(ctx:Context<Self::Flags>)->Result<Self,Self::Error>{let (latest,source,output)=ctx.flags;Ok(Self{latest,source,output})}
 fn on_frame_arrived(&mut self,frame:&mut Frame,_:InternalCaptureControl)->Result<(),Self::Error>{
  if (frame.width(),frame.height())!=self.source {return Err("Cambió el tamaño de la ventana".into());}
  let timestamp=frame.timestamp().Duration; let mut mapped=frame.buffer()?; let bytes=mapped.as_nopadding_buffer()?;
  let (sw,sh)=(self.source.0 as usize,self.source.1 as usize); let (ow,oh)=(self.output.0 as usize,self.output.1 as usize);
  let required=sw.checked_mul(sh).and_then(|n|n.checked_mul(4)).ok_or("Tamaño BGRA desbordado")?; if bytes.len()!=required {return Err("Tamaño BGRA inesperado".into());}
  let mut latest=self.latest.lock().map_err(|_|"Copia de fotograma inaccesible")?;
  let latest=latest.get_or_insert_with(||Latest{pixels:Arc::new(vec![0u8;ow*oh*4]),timestamp});
  if Arc::strong_count(&latest.pixels)>1{latest.pixels=Arc::new(vec![0u8;ow*oh*4]);}
  let pixels=Arc::make_mut(&mut latest.pixels);
  for y in 0..oh { let sy=sh-1-y*sh/oh; for x in 0..ow {let sx=x*sw/ow;let from=(sy*sw+sx)*4;let to=(y*ow+x)*4;pixels[to..to+4].copy_from_slice(&bytes[from..from+4]);} }
  latest.timestamp=timestamp; Ok(())
 }
}
pub fn run(title:&str,output:&Path)->Result<(),CaptureError>{
 if output.exists(){return Err("El destino ya existe".into());}
 let parent=output.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
 let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
 let video=parent.join(format!(".cpu-probe-{nonce}.mp4"));let pcm=parent.join(format!(".cpu-probe-{nonce}.f32"));let mux=parent.join(format!(".cpu-probe-{nonce}-mux.mp4"));
 let result=(|| -> Result<(),CaptureError>{
  let stop=Arc::new(AtomicBool::new(false));let astop=stop.clone();let(atx,arx)=mpsc::sync_channel::<audio::AudioPacket>(64);let(rtx,rrx)=mpsc::sync_channel(1);
  let mic=thread::spawn(move||audio::run(astop,atx,rtx));let pcmfile=pcm.clone();
  let writer=thread::spawn(move||->io::Result<Option<u64>>{let mut f=File::create(pcmfile)?;let mut first=None;for p in arx {if first.is_none(){first=Some(p.timestamp_100ns);}f.write_all(&p.bytes)?;}f.sync_all()?;Ok(first)});
  let capture=(||->Result<i64,CaptureError>{
   rrx.recv().map_err(|e|e.to_string())?.map_err(io::Error::other)?;
   let latest=Arc::new(Mutex::new(None));let item=Window::from_name(title)?;
   let settings=Settings::new(item,CursorCaptureSettings::Default,DrawBorderSettings::Default,SecondaryWindowSettings::Default,MinimumUpdateIntervalSettings::Default,DirtyRegionSettings::Default,ColorFormat::Bgra8,(latest.clone(),(640,360),(640,360)));
   let control=Source::start_free_threaded(settings)?;let deadline=Instant::now()+Duration::from_secs(2);
   while latest.lock().map_err(|_|"Copia inaccesible")?.is_none(){if control.is_finished(){control.wait()?;return Err("Captura terminó antes del primer frame".into());}if Instant::now()>=deadline{control.stop()?;return Err("No llegó primer frame".into());}thread::sleep(Duration::from_millis(10));}
   let mut encoder=VideoEncoder::new(VideoSettingsBuilder::new(640,360).sub_type(VideoSettingsSubType::H264).frame_rate(15),AudioSettingsBuilder::default().disabled(true),ContainerSettingsBuilder::default(),&video)?;
   let begin=Instant::now();let mut first=0;let mut ticks=0u64;
   while begin.elapsed()<Duration::from_secs(6){
    if control.is_finished(){control.wait()?;return Err("La ventana se cerró".into());}
    let guard=latest.lock().map_err(|_|"Copia inaccesible")?;let frame=guard.as_ref().ok_or("Falta fotograma")?;let now=qpc()?;
    let now=presentation_time(now,frame.timestamp)?;if first==0{first=now;}encoder.send_frame_buffer(&frame.pixels,now)?;drop(guard);ticks+=1;
    let next=begin+Duration::from_nanos(ticks*1_000_000_000/15); if let Some(delay)=next.checked_duration_since(Instant::now()){thread::sleep(delay);}
   }
   encoder.finish()?;control.stop()?;Ok(first)
  })();
  stop.store(true,Ordering::Release);let mic_result=mic.join().map_err(|_|"Hilo micrófono interrumpido")?;let first_audio=writer.join().map_err(|_|"Hilo audio interrumpido")??;
  let video_start=capture?;mic_result.map_err(io::Error::other)?;let audio_start=first_audio.ok_or("Sin audio")?;
  let delta=(audio_start as i128-video_start as i128) as f64/10_000_000.0;
  let mut cmd=Command::new("ffmpeg");cmd.args(["-v","error","-nostdin","-i"]).arg(&video);
  if delta>=0.0{cmd.args(["-itsoffset",&format!("{delta:.7}")]);}else{cmd.args(["-ss",&format!("{:.7}",-delta)]);}
  let out=cmd.args(["-f","f32le","-ar","48000","-ac","1","-i"]).arg(&pcm).args(["-map","0:v","-map","1:a","-c:v","copy","-c:a","aac","-shortest","-n"]).arg(&mux).output()?;
  if !out.status.success(){return Err(format!("FFmpeg: {}",String::from_utf8_lossy(&out.stderr)).into());}fs::rename(&mux,output)?;Ok(())
 })();let _=fs::remove_file(video);let _=fs::remove_file(pcm);let _=fs::remove_file(mux);result
}
/// Video-only segmentation experiment; does not create durable recordings or touch NDJSON.
pub fn run_segments(title:&str, directory:&Path) -> Result<(),CaptureError> {
 fs::create_dir_all(directory)?;
 if fs::read_dir(directory)?.next().is_some(){return Err("Directorio de prueba debe estar vacío".into());}
 let latest=Arc::new(Mutex::new(None));let item=Window::from_name(title)?;
 let settings=Settings::new(item,CursorCaptureSettings::Default,DrawBorderSettings::Default,SecondaryWindowSettings::Default,MinimumUpdateIntervalSettings::Default,DirtyRegionSettings::Default,ColorFormat::Bgra8,(latest.clone(),(640,360),(640,360)));
 let control=Source::start_free_threaded(settings)?;
 let outcome=(|| -> Result<(),CaptureError>{
  let deadline=Instant::now()+Duration::from_secs(2);
  while latest.lock().map_err(|_|"Copia inaccesible")?.is_none(){if control.is_finished(){return Err("Captura terminó antes del primer frame".into());}if Instant::now()>=deadline{return Err("No llegó primer frame".into());}thread::sleep(Duration::from_millis(10));}
  fn make(path:std::path::PathBuf)->Result<VideoEncoder,String>{
   wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;
   let encoder=VideoEncoder::new(VideoSettingsBuilder::new(640,360).sub_type(VideoSettingsSubType::H264).frame_rate(15),AudioSettingsBuilder::default().disabled(true),ContainerSettingsBuilder::default(),path).map_err(|e|e.to_string());
   unsafe {wasapi::deinitialize();} encoder
  }
  let path0=directory.join("cpu-video-0000.mp4");
  let mut encoder=make(path0).map_err(io::Error::other)?;
  let next_path=directory.join("cpu-video-0001.mp4");
  let mut prewarm=Some(thread::spawn(move||make(next_path)));
  let mut finalizing:Option<thread::JoinHandle<Result<(),String>>>=None;
  let mut next_tick=Instant::now();let mut first=0;let mut last=0;let mut segment=0u32;
  for tick in 0..90u64 {
   if control.is_finished(){return Err("La ventana se cerró o cambió de tamaño".into());}
   if tick>0 && tick%30==0 {
    if let Some(h)=finalizing.take(){if !h.is_finished(){return Err("Cola de cierre de encoder ocupada".into());} h.join().map_err(|_|"Cierre de encoder interrumpido")?.map_err(io::Error::other)?;}
    let h=prewarm.take().ok_or("Falta encoder precalentado")?;
    if !h.is_finished(){return Err("Encoder siguiente no está listo a tiempo".into());}
    let next=h.join().map_err(|_|"Precalentamiento interrumpido")?.map_err(io::Error::other)?;
    let old=std::mem::replace(&mut encoder,next);
    finalizing=Some(thread::spawn(move||{wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;let r=old.finish().map_err(|e|e.to_string());unsafe{wasapi::deinitialize();}r}));
    eprintln!("segment={} first_qpc={} last_qpc={}",segment,first,last);segment+=1;first=0;
    if segment<2 {let next_path=directory.join(format!("cpu-video-{:04}.mp4",segment+1));prewarm=Some(thread::spawn(move||make(next_path)));}
   }
   if Instant::now().saturating_duration_since(next_tick)>Duration::from_millis(150){return Err("Retraso del encoder supera 150 ms".into());}
   let guard=latest.lock().map_err(|_|"Copia inaccesible")?;let frame=guard.as_ref().ok_or("Falta fotograma")?;let now=qpc()?;
   let now=presentation_time(now,frame.timestamp)?;if first==0{first=now;} last=now;
   encoder.send_frame_buffer(&frame.pixels,now)?;drop(guard);
   next_tick+=Duration::from_nanos(1_000_000_000/15);
   if let Some(delay)=next_tick.checked_duration_since(Instant::now()){thread::sleep(delay);}
  }
  encoder.finish()?;eprintln!("segment={} first_qpc={} last_qpc={}",segment,first,last);
  if let Some(h)=finalizing.take(){h.join().map_err(|_|"Cierre de encoder interrumpido")?.map_err(io::Error::other)?;}  Ok(())
 })();
 let stop_result=control.stop(); outcome?;stop_result?;Ok(())
}



// WGC may report the upcoming display time. Accept at most one 15 Hz tick.
// Never backdate that frame or hide a discontinuity outside that window.
fn presentation_time(now:i64, frame:i64)->Result<i64,CaptureError> {
    if frame.saturating_sub(now)>666_667 {
        return Err(format!("QPC anterior al fotograma por {} unidades de 100 ns",frame.saturating_sub(now)).into());
    }
    Ok(now.max(frame))
}

#[test]
fn bounded_future_presentation() {
    assert_eq!(presentation_time(1_000_000, 900_000).unwrap(),1_000_000);
    assert_eq!(presentation_time(1_000_000, 1_100_000).unwrap(),1_100_000);
    assert!(presentation_time(1_000_000, 2_000_000).is_err());
}

