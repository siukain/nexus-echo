//! Six-second controlled test, committing completed fragments during capture.
use std::{collections::VecDeque, io, path::{Path,PathBuf}, sync::{Arc, atomic::{AtomicBool,AtomicI64,Ordering},mpsc}, thread, time::{Duration,Instant}};
use super::{audio,splitter,segments,video_segments};
#[path="benchmark_audio.rs"] mod benchmark_audio;
use super::CaptureError;
type VideoPart=(PathBuf,i64,i64);
fn pair(dir:&Path, time_base:Option<u64>, first_start:&mut Option<u64>, videos:&mut VecDeque<VideoPart>, audios:&mut VecDeque<splitter::ClosedAudio>, tx:&mpsc::SyncSender<segments::Segment>, count:&mut usize, origin:u64) -> io::Result<()> {
    while !videos.is_empty() && !audios.is_empty() {
        let (path,first,_)=videos.pop_front().unwrap(); let a=audios.pop_front().unwrap();
        let (mut start,mut end)=sample_interval(origin,a.first_qpc_100ns,a.sample_count)?;
        if let Some(base)=time_base {
            let first=*first_start.get_or_insert(start);
            (start,end)=resume_interval(base,first,start,end)?;
        }
        let segment=segments::Segment {directory:dir.to_owned(),video:path,pcm:a.path,video_qpc_100ns:u64::try_from(first).map_err(io::Error::other)?,audio_qpc_100ns:a.first_qpc_100ns,start_ms:start,end_ms:end,discontinuities:a.discontinuities};
        tx.try_send(segment).map_err(|_|io::Error::other("Cola del finalizador llena o cerrada"))?; *count+=1;
    } Ok(())
}
fn resume_interval(base:u64, first:u64, start:u64, end:u64) -> io::Result<(u64,u64)> {
    let shift=|value:u64| base.checked_add(value.checked_sub(first).ok_or_else(||io::Error::other("Tiempo de reanudación inválido"))?).ok_or_else(||io::Error::other("Tiempo fuera de rango"));
    if end<=start { return Err(io::Error::other("Intervalo inválido")); }
    Ok((shift(start)?,shift(end)?))
}
#[cfg(test)] mod resume_tests {
    use super::*;
    #[test] fn resume_keeps_segments_contiguous_and_rejects_invalid_times() {
        assert_eq!(resume_interval(8351, 12, 12, 2012).unwrap(),(8351,10351));
        assert_eq!(resume_interval(8351, 12, 2012, 2300).unwrap(),(10351,10639));
        assert!(resume_interval(100,12,11,20).is_err());
        assert!(resume_interval(u64::MAX,0,1,2).is_err());
    }
}
fn collect(rx:&mpsc::Receiver<Result<segments::Finalized,String>>, completed:&mut usize, start:Instant, events:&Option<mpsc::Sender<serde_json::Value>>) -> io::Result<()> {
    for result in rx.try_iter() { let s=result.map_err(io::Error::other)?; *completed+=1; if let Some(tx)=events { let _=tx.send(serde_json::json!({"event":"fragment_committed","fragment_sequence":s.sequence,"start_ms":s.start_ms,"end_ms":s.end_ms})); } eprintln!("committed {} {}..{} ms elapsed={:.3}s",s.sequence,s.start_ms,s.end_ms,start.elapsed().as_secs_f64()); } Ok(())
}
pub fn run(title:&str, dir:&Path, stop_from_stdin:bool, max_seconds:u64) -> Result<(),CaptureError> {
    run_inner(title, None, dir, stop_from_stdin, max_seconds, Arc::new(AtomicBool::new(false)), None, false,None,None,None)
}
pub fn run_cpu(title:&str, dir:&Path, max_seconds:u64) -> Result<(),CaptureError> {
    run_inner(title, None, dir, false, max_seconds, Arc::new(AtomicBool::new(false)), None, true,None,None,None)
}
pub fn run_cpu_stop(title:&str, dir:&Path, max_seconds:u64) -> Result<(),CaptureError> {
    run_inner(title, None, dir, true, max_seconds, Arc::new(AtomicBool::new(false)), None, true,None,None,None)
}
pub fn run_selected(item:windows::Graphics::Capture::GraphicsCaptureItem, dir:&Path, stop:Arc<AtomicBool>, events:mpsc::Sender<serde_json::Value>) -> Result<(),CaptureError> {
    run_inner("", Some(item), dir, false, 600, stop, Some(events), false,None,None,None)
}
pub fn run_selected_with_transcription(item:windows::Graphics::Capture::GraphicsCaptureItem,dir:&Path,stop:Arc<AtomicBool>,events:mpsc::Sender<serde_json::Value>,fanout:super::transcription_fanout::Sender)->Result<(),CaptureError> {
    run_inner("",Some(item),dir,false,600,stop,Some(events),false,Some(fanout),None,None)
}
pub fn run_selected_cpu_experimental(item:windows::Graphics::Capture::GraphicsCaptureItem, dir:&Path, stop:Arc<AtomicBool>, events:mpsc::Sender<serde_json::Value>) -> Result<(),CaptureError> {
    run_inner("", Some(item), dir, false, 600, stop, Some(events), true,None,None,None)
}
pub fn start_selected(item:windows::Graphics::Capture::GraphicsCaptureItem, dir:&Path, stop:Arc<AtomicBool>, events:mpsc::Sender<serde_json::Value>, microphone_id:String, cpu:bool) -> Result<(),CaptureError> {
    run_inner("",Some(item),dir,false,600,stop,Some(events),cpu,None,None,Some(microphone_id))
}
pub fn resume_selected(item:windows::Graphics::Capture::GraphicsCaptureItem, dir:&Path, stop:Arc<AtomicBool>, events:mpsc::Sender<serde_json::Value>, microphone_id:String, cpu:bool) -> Result<(),CaptureError> {
    let base=crate::recording::resume_position(dir)?;
    run_inner("",Some(item),dir,false,600,stop,Some(events),cpu,None,Some(base),Some(microphone_id))
}
fn run_inner(title:&str, selected:Option<windows::Graphics::Capture::GraphicsCaptureItem>, dir:&Path, stop_from_stdin:bool, max_seconds:u64, video_stop:Arc<AtomicBool>, events:Option<mpsc::Sender<serde_json::Value>>, cpu:bool,fanout:Option<super::transcription_fanout::Sender>,time_base:Option<u64>,microphone_id:Option<String>) -> Result<(),CaptureError> {
    std::fs::create_dir_all(dir)?;
    let work_dir = if time_base.is_some() {
        for entry in std::fs::read_dir(dir)? {
            let entry=entry?;
            if entry.file_name().to_string_lossy().starts_with("resume-work-") {
                // Solo se retiran directorios vacíos; nunca se eliminan archivos recuperables.
                std::fs::remove_dir(entry.path()).map_err(|_| "La reanudación anterior requiere recuperación")?;
            }
        }
        let mut chosen=None;
        for index in 0..10000 {
            let candidate=dir.join(format!("resume-work-{index:04}"));
            match std::fs::create_dir(&candidate) { Ok(()) => { chosen=Some(candidate); break; }, Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue, Err(e)=>return Err(e.into()) }
        }
        chosen.ok_or("No se pudo reservar espacio temporal")?
    } else {
        if std::fs::read_dir(dir)?.next().is_some() { return Err("Directorio de prueba debe estar vacío".into()); }
        dir.to_owned()
    };
    let started=Instant::now();
    let stop=Arc::new(AtomicBool::new(false)); let audio_stop=stop.clone();
    // Absorb one segment of typical 10 ms packets while the previous PCM file
    // is flushed. 200 * 480 mono f32 samples = 375 KiB, still bounded.
    let (atx,arx)=mpsc::sync_channel(200); let (rtx,rrx)=mpsc::sync_channel(1);
    // A reserved random benchmark title always uses the synthetic source.
    let benchmark = selected.is_none() && title.starts_with("MC-Synthetic-");
    let mic=thread::spawn(move || if benchmark { benchmark_audio::run(audio_stop,atx,rtx) }
        else { audio::run_selected(audio_stop,atx,rtx,fanout,microphone_id) });
    let ready=rrx.recv().map_err(|e|e.to_string()).and_then(|v|v);
    if let Err(e)=ready { stop.store(true,Ordering::Release); let _=mic.join(); return Err(e.into()); }
    let video_stop_for_error=video_stop.clone();
    let mut first_start=None;
    if stop_from_stdin { let signal=video_stop.clone(); thread::spawn(move || { let mut line=String::new(); if std::io::stdin().read_line(&mut line).unwrap_or(0)>0 && line.trim()=="stop" { signal.store(true,Ordering::Release); } }); }
    let origin=Arc::new(AtomicI64::new(0)); let vid_origin=origin.clone();
    let (vtx,vrx)=mpsc::sync_channel(16); let title=title.to_owned(); let vdir=work_dir.clone();
    let persistent=cpu && std::env::var("MC_EXPERIMENTAL_ENCODER").as_deref()==Ok("pipe");
    let (mut pcm_tx,pcm_rx)=if persistent {let (tx,rx)=mpsc::sync_channel(256);(Some(tx),Some(rx))} else {(None,None)};
    let video=thread::spawn(move || if cpu { match selected {
        Some(item) => super::cpu_probe::run_durable_item(item,&vdir,Duration::from_secs(max_seconds),vid_origin,vtx,video_stop,pcm_rx),
        None => super::cpu_probe::run_durable(&title,&vdir,Duration::from_secs(max_seconds),vid_origin,vtx,video_stop,pcm_rx),
    }} else { match selected {
        Some(item) => video_segments::run_item(item,&vdir,Duration::from_secs(max_seconds),vid_origin,vtx,video_stop),
        None => video_segments::run_with_stop(&title,&vdir,Duration::from_secs(max_seconds),vid_origin,vtx,video_stop),
    }}.map_err(|e|e.to_string()));
    let (ftx,frx,finalizer)=segments::worker(persistent);
    let mut split:Option<splitter::Splitter>=None; let mut pending=Vec::new();
    let mut audio_parts=VecDeque::new(); let mut videos=VecDeque::new(); let mut last_video=None;
    let mut submitted=0; let mut completed=0; let mut capture_error=None; let mut recording_reported=false;
    while !video.is_finished() {
        match receive_audio(&arx) {
            Ok(Some(packet)) => pending.push(packet), Ok(None) => (),
            Err(error) => { video_stop_for_error.store(true,Ordering::Release); capture_error=Some(error); break; }
        }
        let step=(|| -> io::Result<()> {
            let t=origin.load(Ordering::SeqCst);
            if t>0 && !recording_reported { if let Some(tx)=&events { let _=tx.send(serde_json::json!({"event":"recording"})); } recording_reported=true; }
            if t>0 && split.is_none() { let mut audio=splitter::Splitter::new(&work_dir,t as u64)?;audio.stream=pcm_tx.take();split=Some(audio); }
            if let Some(ref mut s)=split { for packet in pending.drain(..) { if packet.discontinuity { if let Some(tx)=&events { let _=tx.send(serde_json::json!({"event":"discontinuity","device_index":packet.device_index,"timestamp_100ns":packet.timestamp_100ns})); } } audio_parts.extend(s.push(packet)?); } }
            if pending.len()>512 { return Err(io::Error::other("Cola inicial de audio llena")); }
            for v in vrx.try_iter() { last_video=Some(v.2); videos.push_back(v); }
            collect(&frx,&mut completed,started,&events)?; pair(dir,time_base,&mut first_start,&mut videos,&mut audio_parts,&ftx,&mut submitted,u64::try_from(origin.load(Ordering::SeqCst)).map_err(io::Error::other)?)?;
            Ok(())
        })();
        if let Err(e)=step { video_stop_for_error.store(true,Ordering::Release); capture_error=Some(e); break; }
    }
    stop.store(true,Ordering::Release);
    let video_result=video.join().map_err(|_|"Hilo video interrumpido")?;
    let mic_result=mic.join().map_err(|_|"Hilo audio interrumpido")?;
    // Even when a device fails, submitted segments belong to the finalizer.
    // Drain its bounded result channel before joining: otherwise it can block
    // forever once the channel fills, or a successful commit can go unreported.
    // A disconnected receiver is a symptom. Keep the producer's actual cause.
    let failure = match capture_error {
        Some(e) if e.kind() == io::ErrorKind::BrokenPipe => Some(mic_result.err().map(io::Error::other).unwrap_or(e)),
        other => other.or_else(|| video_result.err().map(io::Error::other))
            .or_else(|| mic_result.err().map(io::Error::other)),
    };
    if let Some(error)=failure {
        drop(ftx);
        let drain = drain_finalizer(&frx, &mut completed, submitted, &events);
        let joined = finalizer.join().map_err(|_| io::Error::other("Finalizador interrumpido"));
        drain?;
        joined?;
        return Err(error.into());
    }
    if let Some(ref mut s)=split { for packet in arx.try_iter() { if packet.discontinuity { if let Some(tx)=&events { let _=tx.send(serde_json::json!({"event":"discontinuity","device_index":packet.device_index,"timestamp_100ns":packet.timestamp_100ns})); } } audio_parts.extend(s.push(packet)?); } if let Some(part)=s.close()? { audio_parts.push_back(part); } }
    for v in vrx.try_iter() { last_video=Some(v.2); videos.push_back(v); }
    let video_end=u64::try_from(last_video.ok_or("No se capturó video")?)?.saturating_add(666_667);
    while audio_parts.len()>videos.len() {
        let extra=audio_parts.back().unwrap();
        if extra.first_qpc_100ns.saturating_add(1_500_000)<video_end { return Err("Audio extra supera tolerancia de cierre".into()); }
        let discarded=audio_parts.pop_back().unwrap(); if !persistent {std::fs::remove_file(discarded.path)?;}
    }
    if videos.len()!=audio_parts.len() { return Err(format!("No coinciden fragmentos pendientes: {} video, {} audio",videos.len(),audio_parts.len()).into()); }
    if let Some(last)=audio_parts.back_mut() {
        let allowed=video_end.saturating_sub(last.first_qpc_100ns).saturating_mul(48_000)/10_000_000;
        if allowed<last.sample_count {
            if !persistent {
                let file=std::fs::OpenOptions::new().write(true).open(&last.path)?;
                file.set_len(allowed*4)?;
                file.sync_all()?;
            }
            if !persistent || last.sample_count<48_000 {last.sample_count=allowed;}
        }
    }
    collect(&frx,&mut completed,started,&events)?; pair(dir,time_base,&mut first_start,&mut videos,&mut audio_parts,&ftx,&mut submitted,u64::try_from(origin.load(Ordering::SeqCst)).map_err(io::Error::other)?)?;
    drop(ftx);
    drain_finalizer(&frx, &mut completed, submitted, &events)?;
    finalizer.join().map_err(|_|"Finalizador interrumpido")?;
    if time_base.is_some() { std::fs::remove_dir(&work_dir)?; }
    Ok(())
}

fn drain_finalizer(rx:&mpsc::Receiver<Result<segments::Finalized,String>>, completed:&mut usize, submitted:usize, events:&Option<mpsc::Sender<serde_json::Value>>) -> io::Result<()> {
    while *completed < submitted {
        let segment=rx.recv().map_err(|_|io::Error::other("Finalizador terminó antes de responder"))?.map_err(io::Error::other)?;
        *completed+=1;
        if let Some(tx)=events { let _=tx.send(serde_json::json!({"event":"fragment_committed","fragment_sequence":segment.sequence,"start_ms":segment.start_ms,"end_ms":segment.end_ms})); }
    }
    Ok(())
}
#[cfg(test)] mod finalizer_tests {
    use super::*;
    #[test] fn drains_pending_commits_and_reports_them() {
        let (tx,rx)=mpsc::channel(); let (event_tx,event_rx)=mpsc::channel();
        tx.send(Ok(segments::Finalized{sequence:4,start_ms:8,end_ms:10})).unwrap();
        drop(tx);
        let mut completed=0;
        drain_finalizer(&rx,&mut completed,1,&Some(event_tx)).unwrap();
        assert_eq!(completed,1);
        assert_eq!(event_rx.recv().unwrap()["fragment_sequence"],4);
    }
    #[test] fn reports_finalizer_exit_without_result() {
        let (tx,rx)=mpsc::channel(); drop(tx);
        assert!(drain_finalizer(&rx,&mut 0,1,&None).is_err());
    }
}








fn sample_interval(origin:u64, first:u64, count:u64) -> io::Result<(u64,u64)> {
    let relative=first.checked_sub(origin).ok_or_else(||io::Error::other("Audio anterior al reloj de video"))?;
    let sample=((relative as u128*48_000+5_000_000)/10_000_000) as u64;
    Ok((sample*1000/48_000,(sample+count)*1000/48_000))
}
#[cfg(test)] mod interval_tests {
    use super::*;
    #[test] fn late_first_sample_ends_on_real_boundary() {
        let origin=100_000_000;
        assert_eq!(sample_interval(origin,origin+208,95_999).unwrap(),(0,2000));
        assert_eq!(sample_interval(origin,origin+20_000_000,96_000).unwrap(),(2000,4000));
    }
}

fn receive_audio(rx:&mpsc::Receiver<audio::AudioPacket>) -> io::Result<Option<audio::AudioPacket>> {
    match rx.recv_timeout(Duration::from_millis(50)) {
        Ok(packet) => Ok(Some(packet)),
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::new(io::ErrorKind::BrokenPipe,"El micrófono dejó de estar disponible")),
    }
}
#[cfg(test)] mod disconnect_tests {
    use super::*;
    #[test] fn closed_microphone_channel_reports_error() {
        let (tx,rx)=mpsc::channel(); drop(tx);
        assert!(receive_audio(&rx).err().unwrap().to_string().contains("micrófono"));
    }
}


/// Reopen an isolated benchmark after a confirmed stop using the production timeline.
pub fn resume_test(title:&str, dir:&Path, seconds:u64) -> Result<(),CaptureError> {
    if !title.starts_with("MC-Synthetic-") { return Err("Se requiere fuente sintética".into()); }
    let base=crate::recording::resume_position(dir)?;
    run_inner(title,None,dir,false,seconds,Arc::new(AtomicBool::new(false)),None,true,None,Some(base),None)
}
