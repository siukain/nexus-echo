use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Write}, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc::{self, Receiver}, thread};
use std::time::{Duration, Instant};

#[cfg(windows)] mod job;
pub struct Supervisor { child: Child, input: ChildStdin, events: Receiver<Value>, #[cfg(windows)] _job: job::Job }
impl Supervisor {
    pub fn launch() -> Result<Self, String> {
        Self::launch_mode(false)
    }
    fn launch_mode(transcription: bool) -> Result<Self, String> {
        let mut path = std::env::current_exe().map_err(|e| e.to_string())?;
        path.set_file_name(if cfg!(windows) { "capture-worker.exe" } else { "capture-worker" });
        Self::launch_at(&path, transcription)
    }
    fn launch_at(path: &std::path::Path, transcription: bool) -> Result<Self, String> {
        let mut command = Command::new(path);
        if transcription { command.arg("--transcription"); }
        Self::launch_command(command)
    }
    fn launch_command(mut command: Command) -> Result<Self, String> {
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let job = match job::Job::attach(&child) { Ok(job) => job, Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e); } };
        let input = child.stdin.take().ok_or("stdin no disponible")?;
        let output = child.stdout.take().ok_or("stdout no disponible")?;
        // Only background threads send reliable events. Preserve order under backpressure.
        let (tx, events) = mpsc::sync_channel(256);
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                match line { Ok(line) => if let Ok(event) = serde_json::from_str(&line) { if tx.send(event).is_err() { break; } }, Err(_) => break }
            }
            let _ = tx.send(json!({"version":1,"event":"disconnected","sequence":0,"message":"El proceso de captura se desconectó"}));
        });
        Ok(Self { child, input, events, #[cfg(windows)] _job: job })
    }
    pub fn send(&mut self, command: Value) -> Result<(), String> {
        serde_json::to_writer(&mut self.input, &command).map_err(|e| e.to_string())?;
        self.input.write_all(b"\n").and_then(|_| self.input.flush()).map_err(|e| e.to_string())
    }
    pub fn poll(&self) -> Option<Value> { self.events.try_recv().ok() }
}
impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.send(json!({"version":1,"command":"shutdown","request_id":"shutdown","recording_id":"pilot-1"}));
        // Give the worker time to flush and exit before the fallback termination.
        let grace = if cfg!(target_os = "macos") { 8 } else { 2 };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(grace);
        while std::time::Instant::now() < deadline {
            // Keep the reader draining stdout while the worker flushes its manifest.
            for _ in self.events.try_iter().take(256) {}
            if matches!(self.child.try_wait(), Ok(Some(_))) { return; }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}


mod order;
pub mod server;

/// Owns the process started by this app; the worker enforces one watcher per queue.
pub struct NoticeWorker { child: Child, #[cfg(windows)] _job: job::Job }
impl NoticeWorker {
    pub fn launch(executable:&std::path::Path, queue:&std::path::Path)->Result<Self,String> {
        let mut command=Command::new(executable);
        crate::desktop_environment(&mut command,&crate::pilot_profile());
        command.arg("watch").arg(queue).arg("--new-only").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child=command.spawn().map_err(|e|format!("No se pudo iniciar avisos: {e}"))?;
        #[cfg(windows)] let job=match job::Job::attach(&child) {Ok(job)=>job,Err(e)=>{let _=child.kill();let _=child.wait();return Err(e)}};
        std::thread::sleep(std::time::Duration::from_millis(300));
        if let Some(status)=child.try_wait().map_err(|e|e.to_string())? {return Err(format!("Procesador no disponible o ya iniciado ({status})"));}
        Ok(Self {child, #[cfg(windows)] _job:job})
    }
    pub fn running(&mut self)->bool {matches!(self.child.try_wait(),Ok(None))}
}
impl Drop for NoticeWorker {fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}

fn latest_recording(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(root).ok()?.filter_map(Result::ok)
        .map(|e| e.path()).filter(|p| p.is_dir() && std::fs::read_dir(p).ok().is_some_and(|mut entries| entries.next().is_some())).collect();
    paths.sort(); paths.pop()
}
fn reserve_recording(root: &std::path::Path) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis();
    for suffix in 0..1000 {
        let path = root.join(format!("{timestamp:020}-{suffix:03}"));
        match std::fs::create_dir(&path) { Ok(()) => return Ok(path), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue, Err(e) => return Err(e.to_string()) }
    }
    Err("No fue posible reservar un identificador de grabación".into())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePhase {
    Idle, Starting, Recording, Pausing, Paused, Stopping, Recovering, Exporting,
    #[cfg(target_os = "macos")]
    Selected,
}

// Keep speech inference off the capture/ack path. A full queue is reported as
// missing coverage, never allowed to hold up a recording.
fn local_speech(port:u16,call:String,tx:mpsc::SyncSender<CaptureUpdate>)->mpsc::SyncSender<Value>{
    let (send,recv)=mpsc::sync_channel::<Value>(4);
    thread::spawn(move||{
        let mut gaps=0;
        for mut row in recv {
            let id=format!("native:mac-{}-{}-{}",row["recording_id"].as_str().unwrap_or(""),row["speaker"].as_str().unwrap_or(""),row["chunkStartMs"]);
            row["callId"]=json!(call);
            row["id"]=json!(id);
            row["localCapture"]=json!(true);
            let mut ok=false;
            for _ in 0..2 {
                if crate::request(port,"POST","/transcribe-chunk",Some(row.clone())).is_ok(){ok=true;break;}
            }
            if !ok {
                gaps+=1;
                let start=row["chunkStartMs"].as_u64().unwrap_or(0);
                let _=crate::request(port,"POST","/capture-gap",Some(json!({
                    "callId":call,"id":id,"channel":row["speaker"],"startMs":start,
                    "endMs":start.saturating_add(row["durationMs"].as_u64().unwrap_or(0)),
                    "reason":"Whisper local no confirmó el bloque"
                })));
            }
            let message=if gaps==0 { "Whisper local · conectado".into() } else { format!("Whisper local · {gaps} bloques sin confirmar. Revisa el servicio local.") };
            if tx.send(CaptureUpdate::LocalSpeech(call.clone(),message)).is_err(){break;}
        }
    });
    send
}

pub struct RecordingFiles {
    pub id: String,
    pub partial: bool,
}

pub enum CaptureUpdate {
    Status(String),
    Phase(CapturePhase, String),
    Windows(Vec<Value>),
    Microphones(Vec<Value>),
    Latest(Option<RecordingFiles>),
    Transcription(Value),
    Levels(Value),
    Interrupted(String,String),
    LocalSpeech(String,String),
}

struct TranscriptionChild {
    worker: Supervisor,
    deadline: Option<Instant>,
    channels: usize,
    ready: [bool; 2],
}

impl TranscriptionChild {
    fn start(mut payload: Value, launch: impl FnOnce() -> Result<Supervisor, String>) -> Result<Self, String> {
        let channels = if payload["participant"].is_null() { 1 } else { 2 };
        payload["version"] = json!(1);
        payload["request_id"] = json!("transcription-start");
        let mut worker = launch()?;
        worker.send(payload)?;
        Ok(Self { worker, deadline: Some(Instant::now() + Duration::from_secs(8)), channels, ready: [false; 2] })
    }

    fn stop(&mut self) -> Result<(), String> {
        self.worker.send(json!({"version":1,"command":"stop_transcription","request_id":"transcription-stop"}))?;
        self.deadline = Some(Instant::now() + Duration::from_secs(3));
        self.channels = 0;
        Ok(())
    }

    fn poll(&mut self, tx: &mpsc::SyncSender<CaptureUpdate>) -> bool {
        while let Some(event) = self.worker.poll() {
            let tag = event["event"].as_str().unwrap_or_default();
            if tag == "disconnected" {
                report_transcription_end(tx, "El proceso de transcripción se desconectó");
                return true;
            }
            let channel = event["channel"].as_str();
            if self.channels != 0 && matches!(tag, "transcription_started" | "transcription_stopped") {
                match channel {
                    Some("yo") => self.ready[0] = true,
                    Some("cliente") => self.ready[1] = true,
                    _ => {}
                }
                if self.ready[..self.channels].iter().all(|ready| *ready) { self.deadline = None; }
            }
            let finished = tag == "transcription_stopped" && channel.is_none();
            let _ = tx.send(CaptureUpdate::Transcription(event));
            if finished { return true; }
        }
        if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            self.deadline = None;
            report_transcription_end(tx, if self.channels == 0 {
                "El proceso de transcripción no confirmó el cierre"
            } else {
                "El proceso de transcripción no confirmó el inicio de todos los canales"
            });
            return true;
        }
        false
    }
}

fn report_transcription_end(tx: &mpsc::SyncSender<CaptureUpdate>, message: &str) {
    let _ = tx.send(CaptureUpdate::Transcription(json!({"event":"transcription_stopped","message":message})));
}

fn report_latest(tx: &mpsc::SyncSender<CaptureUpdate>, root: &std::path::Path) {
    let latest = latest_recording(root).map(|path| RecordingFiles {
        id: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        partial: path.join("openscreen.partial.mp4").is_file(),
    });
    let _ = tx.send(CaptureUpdate::Latest(latest));
}

/// A dedicated thread owns the worker and performs all process I/O.
pub struct CaptureClient { commands: std::sync::mpsc::Sender<String>, pub events: Receiver<CaptureUpdate> }
impl CaptureClient {
    pub fn new(directory: std::path::PathBuf) -> Self {
        Self::with_transcription_launcher(directory, || Supervisor::launch_mode(true))
    }

    #[cfg(all(test, windows))]
    pub fn with_transcription_fixture(directory: std::path::PathBuf, executable: std::path::PathBuf) -> Self {
        Self::with_transcription_launcher(directory, move || {
            let mut command = Command::new(&executable);
            command.args(["--exact", "capture::transcription_session::tests::synthetic_worker_process", "--ignored", "--nocapture"])
                .env("GPUI_SYNTHETIC_WORKER", "1");
            Supervisor::launch_command(command)
        })
    }

    fn with_transcription_launcher(
        directory: std::path::PathBuf,
        launch_transcription: impl Fn() -> Result<Supervisor, String> + Send + 'static,
    ) -> Self {
        let (commands, rx) = mpsc::channel::<String>();
        // Only background threads send reliable events. Preserve order under backpressure.
        let (tx, events) = mpsc::sync_channel(256);
        thread::spawn(move || {
            let mut worker: Option<Supervisor> = None;
            let mut order=order::EventOrder::default();
            let mut transcription: Option<TranscriptionChild> = None;
            let mut speech=None;
            let mut serial = 0u64;
            let mut active = false;
            let mut pending = false;
            let mut selecting = false;
            #[cfg(target_os = "macos")]
            let mut native_selected = false;
            let mut stopping = false;
            let mut stopped = false;
            let mut paused = false;
            let mut pausing = false;
            let mut capture_paused = false;
            let mut resuming = false;
            let mut resume_payload: Option<Value> = None;
            let mut exporting = false;
            let mut selected = latest_recording(&directory);
            report_latest(&tx, &directory);
            loop {
                if transcription.as_mut().is_some_and(|child| child.poll(&tx)) {
                    transcription = None;
                }
                if pausing && capture_paused && transcription.is_none() {
                    pausing=false; paused=true; capture_paused=false;
                    let _=tx.send(CaptureUpdate::Phase(CapturePhase::Paused,"Grabación pausada; segmento confirmado. La transcripción debe iniciarse de nuevo al reanudar.".into()));
                }
                match rx.recv_timeout(std::time::Duration::from_millis(50)) {
                    Ok(raw_command) => {
                        let payload: Value = serde_json::from_str(&raw_command).unwrap_or(Value::Null);
                        let command = payload["command"].as_str().unwrap_or(&raw_command);
                        #[cfg(target_os = "macos")]
                        if command == "start_native" && !native_selected {
                            let _ = tx.send(CaptureUpdate::Status("Seleccione una ventana antes de grabar".into()));
                            continue;
                        }
                        if command == "start_transcription" && (pausing || paused) { report_transcription_end(&tx, "La grabación está pausada"); continue; }
                        if command == "start_transcription" {
                            if transcription.is_none() {
                                match TranscriptionChild::start(payload, &launch_transcription) {
                                    Ok(child) => transcription = Some(child),
                                    Err(error) => report_transcription_end(&tx, &format!("No se pudo iniciar transcripción: {error}")),
                                }
                            }
                            continue;
                        }
                        if command == "stop_transcription" {
                            match transcription.as_mut().map(TranscriptionChild::stop) {
                                Some(Ok(())) => {}
                                Some(Err(error)) => {
                                    transcription = None;
                                    report_transcription_end(&tx, &format!("No se pudo detener transcripción: {error}"));
                                }
                                None => report_transcription_end(&tx, "Transcripción detenida"),
                            }
                            continue;
                        }
                        if command == "pause" {
                            if !active || pausing || resume_payload.is_none() { let _=tx.send(CaptureUpdate::Status("La captura actual no admite pausa".into())); continue; }
                            if let Some(child)=transcription.as_mut() { if child.stop().is_err() { transcription=None; report_transcription_end(&tx,"No se pudo detener transcripción"); } }
                            if let Some(w)=worker.as_mut() {
                                serial+=1;
                                let id=selected.as_ref().and_then(|p|p.file_name()).unwrap_or_default().to_string_lossy();
                                if let Err(e)=w.send(json!({"version":1,"command":"stop","request_id":format!("pause-{serial}"),"recording_id":id})) { let _=tx.send(CaptureUpdate::Status(format!("No se pudo pausar: {e}"))); continue; }
                                pausing=true; stopping=true; pending=true;
                                let _=tx.send(CaptureUpdate::Phase(CapturePhase::Pausing,"Cerrando segmento y deteniendo transcripción…".into()));
                            }
                            continue;
                        }
                        if command == "stop" && paused {
                            paused=false; resume_payload=None; stopped=true;
                            report_latest(&tx,&directory);
                            let _=tx.send(CaptureUpdate::Phase(CapturePhase::Idle,"Grabación detenida".into())); continue;
                        }
                        if paused && !matches!(command, "resume" | "stop" | "stop_transcription") { let _=tx.send(CaptureUpdate::Phase(CapturePhase::Paused,"Reanuda o finaliza la grabación pausada".into())); continue; }
                        if command == "resume" && !paused { let _=tx.send(CaptureUpdate::Status("No hay grabación pausada".into())); continue; }
                        if command == "start" && !valid_window(&payload["window"]) {
                            let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, "Seleccione una ventana válida antes de grabar".into()));
                            continue;
                        }
                        #[cfg(target_os = "macos")]
                        let has_native_selection = native_selected;
                        #[cfg(not(target_os = "macos"))]
                        let has_native_selection = false;
                        if command == "stop" && stopping {
                            let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Stopping, "Finalización en curso".into()));
                            continue;
                        }
                        if command == "stop" && stopped && !active && !selecting {
                            let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, "Grabación detenida".into()));
                            continue;
                        }
                        let can_stop = command == "stop" && (active || selecting || has_native_selection) && !stopping;
                        let can_cancel = command == "cancel_export" && exporting;
                        if (pending && !can_stop && !can_cancel) || (active && command != "stop") || (command == "stop" && !can_stop) || (command == "cancel_export" && !can_cancel)
                            || (has_native_selection && !matches!(command, "start_native" | "stop"))
                        {
                            #[cfg(target_os = "macos")]
                            if native_selected && !stopping {
                                let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Selected, "Confirme o cancele la selección actual".into()));
                                continue;
                            }
                            let phase = if stopping { CapturePhase::Stopping } else if active { CapturePhase::Recording } else if selecting { CapturePhase::Starting } else if exporting { CapturePhase::Exporting } else { CapturePhase::Idle };
                            let _ = tx.send(CaptureUpdate::Phase(phase, "Operación no disponible en el estado actual".into())); continue;
                        }
                        if command == "start" {
                            resume_payload = if payload["experimental_openscreen"] == true { None } else { Some(payload.clone()) };
                            paused=false;
                        }
                        if command == "start" || (cfg!(target_os = "macos") && command == "select_native") {
                            match reserve_recording(&directory) {
                                Ok(path) => { selected = Some(path); stopped = false; },
                                Err(e) => { let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, format!("No se pudo crear grabación: {e}"))); continue; }
                            }
                        } else if !active && !selecting && !exporting && matches!(command, "recover" | "export" | "export_partial") {
                            selected = match payload["recording_id"].as_str() {
                                Some(id) => std::fs::read_dir(&directory).ok().and_then(|entries| {
                                    entries.filter_map(Result::ok).find(|entry| entry.file_name() == id && entry.path().is_dir()).map(|entry| entry.path())
                                }),
                                None => latest_recording(&directory),
                            };
                        }
                        let list_path = directory.join("window-list");
                        let recording = if matches!(command,"list_windows" | "list_microphones") { &list_path } else if let Some(ref path) = selected { path } else { let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, "No hay grabaciones con archivos para recuperar o exportar".into())); continue; };
                        if worker.is_none() {
                            match Supervisor::launch() {
                                Ok(mut w) => { if let Err(e) = w.send(json!({"version":1,"command":"hello"})) { let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, format!("Error: {e}"))); continue; } order=order::EventOrder::default(); worker = Some(w); }
                                Err(e) => { let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, format!("No se pudo iniciar captura: {e}"))); continue; }
                            }
                        }
                        serial += 1;
                        let destination = recording.with_extension("mp4");
                        let recording_id = recording.file_name().unwrap_or_default().to_string_lossy();
                        let mut message = json!({"version":1,"command":command,"request_id":format!("ui-{serial}"),"recording_id":recording_id,"directory":recording,"destination":destination});
                        if command == "start_native" {
                            message["system_audio"] = json!(payload["system_audio"] == true);
                            speech=payload["call"].as_str().filter(|s| !s.is_empty()).zip(payload["port"].as_u64().and_then(|v|u16::try_from(v).ok()).filter(|p|*p>0))
                                .map(|(call,port)|local_speech(port,call.to_owned(),tx.clone()));
                            message["local_whisper"]=json!(speech.is_some());
                        }
                        if command == "start" && payload["window"].is_object() { message["window"] = payload["window"].clone(); message["legacy_encoder"] = payload["legacy_encoder"].clone(); if payload["microphone_id"].is_string() {message["microphone_id"]=payload["microphone_id"].clone();} if payload["experimental_openscreen"] == true { message["experimental_openscreen"] = json!(true); } }
                        if command == "resume" { if let Some(saved)=&resume_payload { message["window"]=saved["window"].clone(); message["microphone_id"]=saved["microphone_id"].clone(); message["legacy_encoder"]=saved["legacy_encoder"].clone(); } }
                        if let Err(e) = worker.as_mut().unwrap().send(message) {
                            let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Idle, format!("Error al enviar comando: {e}")));
                            worker = None; pending = false; active = false; selecting = false; stopping = false; exporting = false;
                            #[cfg(target_os = "macos")]
                            { native_selected = false; }
                            report_latest(&tx, &directory);
                        } else {
                            pending = true;
                            if matches!(command,"start"|"resume") { selecting = true; if command=="resume" { paused=false; resuming=true; } }
                            if command == "stop" { stopping = true; }
                            #[cfg(target_os = "macos")]
                            if matches!(command, "select_native" | "start_native") {
                                native_selected = false;
                                selecting = true;
                                let message = if command == "select_native" { "Elija una ventana en el selector de macOS" } else { "Preparando captura" };
                                let _ = tx.send(CaptureUpdate::Phase(CapturePhase::Starting, message.into()));
                            }
                        }
                        if matches!(command, "export" | "export_partial") && worker.is_some() { exporting = true; }
                        if command == "cancel_export" { let _ = tx.send(CaptureUpdate::Status("Cancelación de exportación solicitada…".into())); }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {},
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let mut finished = false;
                if let Some(w) = worker.as_ref() {
                    while let Some(event) = w.poll() {
                        if !order.accept(&event) {continue;}
                        let name = event["event"].as_str().unwrap_or("");
                        #[cfg(target_os = "macos")]
                        if matches!(name, "stopped" | "selection_cancelled" | "error" | "disconnected") {
                            native_selected = false;
                        }
                        if matches!(name, "recording" | "stopped" | "recovered" | "exported" | "exported_partial" | "export_cancelled" | "windows" | "microphones" | "error" | "disconnected") && !stopping { pending = false; }
                        if matches!(name, "stopped" | "selection_cancelled" | "error" | "disconnected") { pending = false; selecting = false; stopping = false; }
                        if matches!(name, "stopped" | "selection_cancelled" | "recovered" | "exported" | "exported_partial" | "export_cancelled" | "windows" | "microphones" | "error" | "disconnected") { finished = true; exporting = false; }
                        let update = match name {
                            "ready" => continue,
                            "windows" => CaptureUpdate::Windows(event["windows"].as_array().cloned().unwrap_or_default()),
                            "microphones" => CaptureUpdate::Microphones(event["microphones"].as_array().cloned().unwrap_or_default()),
                            "selecting" => { selecting = true; continue; }
                            #[cfg(target_os = "macos")]
                            "selected" => {
                                if stopping { continue; }
                                pending = false;
                                selecting = false;
                                native_selected = true;
                                CaptureUpdate::Phase(CapturePhase::Selected, "Ventana seleccionada".into())
                            }
                            "selection_cancelled" => CaptureUpdate::Phase(CapturePhase::Idle, "Selección cancelada".into()),
                            "source_confirmed" => { if let Some(saved)=resume_payload.as_mut() { saved["microphone_id"]=event["microphone_id"].clone(); } continue; }
                            "recording" => { selecting = false; active = true; resuming=false; if stopping { continue; } CaptureUpdate::Phase(CapturePhase::Recording, "Grabación confirmada".into()) }
                            "discontinuity" => CaptureUpdate::Status(format!("Discontinuidad de audio: dispositivo {}", event["device_index"])),
                            "levels" if active && !stopping => {let _=tx.try_send(CaptureUpdate::Levels(event)); continue;}
                            "local_pcm" if active => {
                                if let Some(queue)=&speech {
                                    if queue.try_send(event).is_err(){let _=tx.send(CaptureUpdate::Status("Whisper saturado · transcripción incompleta".into()));}
                                }
                                continue;
                            }
                            "fragment_committed" => continue,
                            "stopped" if pausing => { active=false; capture_paused=true; continue; }
                            "stopped" => { active = false; stopped = true; CaptureUpdate::Phase(CapturePhase::Idle, "Grabación detenida".into()) }
                            "recovered" => CaptureUpdate::Phase(CapturePhase::Idle, format!("Recuperación: {}", recovery_summary(&event["recovery"]))),
                            "exported" => CaptureUpdate::Phase(CapturePhase::Idle, format!("Exportación terminada: {} · {}", selected.as_ref().unwrap().with_extension("mp4").display(), recovery_summary(&event["recovery"]))),
                            "exported_partial" => CaptureUpdate::Phase(CapturePhase::Idle, format!("Archivo parcial exportado: {}", selected.as_ref().unwrap().with_extension("mp4").display())),
                            "export_cancelled" => CaptureUpdate::Phase(CapturePhase::Idle, "Exportación cancelada".into()),
                            "cancel_requested" => continue,
                            "cancel_ignored" => continue,
                            "error" | "disconnected" if cfg!(target_os="macos") && active && selected.as_ref().is_some_and(|p|p.join("manifest.json").is_file()) => {
                                active=false;
                                let id=selected.as_ref().unwrap().file_name().unwrap().to_string_lossy().into_owned();
                                CaptureUpdate::Interrupted(id,event["message"].as_str().unwrap_or("Captura interrumpida").into())
                            }
                            "error" | "disconnected" => { active = false; pausing=false; capture_paused=false;
                                if resuming { resuming=false; paused=true; CaptureUpdate::Phase(CapturePhase::Paused, format!("No se pudo reanudar: {}. El prefijo confirmado está conservado.",event["message"].as_str().unwrap_or("error desconocido"))) }
                                else { paused=false; CaptureUpdate::Phase(CapturePhase::Idle, format!("Captura: {}", event["message"].as_str().unwrap_or("error desconocido"))) }
                            }
                            _ => continue,
                        };
                        if matches!(update, CaptureUpdate::Phase(CapturePhase::Idle, _)) {
                            report_latest(&tx, &directory);
                        }
                        let _ = tx.send(update);
                        if finished && !active { break; }
                    }
                }
                if finished && !active { worker = None; speech=None; }
            }
        });
        Self { commands, events }
    }
    pub fn send(&self, command: &str) -> Result<(), String> { self.commands.send(command.to_string()).map_err(|e| e.to_string()) }
    pub fn send_for_recording(&self, command: &str, id: &str) -> Result<(), String> {
        self.send(&json!({"command": command, "recording_id": id}).to_string())
    }
    pub fn start_openscreen(&self, window: &Value, microphone_id: Option<&str>) -> Result<(), String> { self.commands.send(json!({"command":"start","window":window,"microphone_id":microphone_id,"experimental_openscreen":true}).to_string()).map_err(|e| e.to_string()) }
    pub fn start_window(&self, window: &Value, microphone_id: Option<&str>, legacy_encoder:bool) -> Result<(), String> { self.commands.send(json!({"command":"start","window":window,"microphone_id":microphone_id,"legacy_encoder":legacy_encoder}).to_string()).map_err(|e| e.to_string()) }
    #[cfg(target_os = "macos")]
    pub fn native_window_helper_installed() -> bool {
        std::env::current_exe().is_ok_and(|path| path.with_file_name("meeting-capture-macos").is_file())
    }
    #[cfg(target_os = "macos")]
    pub fn select_native_window(&self) -> Result<(), String> { self.send("select_native") }
    #[cfg(target_os = "macos")]
    pub fn start_native_window(&self, system_audio: bool, call:Option<&str>,port:u16) -> Result<(), String> {
        self.send(&json!({"command":"start_native", "system_audio":system_audio,"call":call,"port":port}).to_string())
    }
}

fn valid_window(window: &Value) -> bool {
    ["hwnd", "pid", "thread_id"].iter().all(|k| window[*k].as_u64().is_some_and(|v| v != 0))
        && window["process_created"].as_str().and_then(|v| v.parse::<u64>().ok()).is_some_and(|v| v != 0)
        && ["class", "title"].iter().all(|k| window[*k].as_str().is_some_and(|v| !v.is_empty()))
}

fn recovery_summary(recovery: &Value) -> String {
    let count = |key: &str| recovery[key].as_array().map_or(0, Vec::len);
    format!("{} fragmentos · {} huérfanos · {} incompletos · {} huecos · corte: {}",
        count("prefix"), count("orphans"), count("incomplete"), count("gaps"),
        if recovery["cut"].is_null() { "ninguno".to_string() } else { recovery["cut"].to_string() })
}





#[cfg(all(test, windows))]
mod tests {
    use super::{Supervisor, CaptureClient, CaptureUpdate, valid_window, reserve_recording, latest_recording};
    use serde_json::json;
    use std::{time::{Duration, Instant}, thread};
    use windows::Win32::{Foundation::{CloseHandle, WAIT_OBJECT_0}, System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE}};
    #[test]
    fn start_requires_complete_explicit_window() {
        let window = json!({"hwnd":42,"pid":7,"thread_id":8,"process_created":"123","class":"Example","title":"Test"});
        assert!(valid_window(&window));
        for key in ["hwnd", "pid", "thread_id", "process_created", "class", "title"] {
            let mut incomplete = window.clone(); incomplete.as_object_mut().unwrap().remove(key);
            assert!(!valid_window(&incomplete));
        }
        let root = std::env::temp_dir().join(format!("gpui-no-selection-{}", std::process::id()));
        let client = CaptureClient::new(root.clone());
        client.send("start").unwrap();
        assert!(matches!(client.events.recv_timeout(Duration::from_secs(2)).unwrap(), CaptureUpdate::Latest(None)));
        assert!(matches!(client.events.recv_timeout(Duration::from_secs(2)).unwrap(), CaptureUpdate::Phase(_, message) if message.contains("Seleccione una ventana")));
        assert!(!root.exists(), "unselected start must not reserve a recording");
    }
    #[test]
    fn new_recordings_are_distinct_and_latest_confirmed_survives_restart() {
        let root = std::env::temp_dir().join(format!("gpui-recordings-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let first = reserve_recording(&root).unwrap();
        std::fs::write(first.join("manifest.json"), "{}").unwrap();
        let second = reserve_recording(&root).unwrap();
        assert_ne!(first, second);
        assert_eq!(latest_recording(&root), Some(first.clone()));
        std::fs::write(second.join("manifest.json"), "{}").unwrap();
        assert_eq!(latest_recording(&root), Some(second));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn worker_responds_and_exits_on_drop() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/capture-worker.exe");
        let mut worker = Supervisor::launch_at(&path, false).expect("build capture-worker before this test");
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, worker.child.id()).unwrap() };
        worker.send(json!({"version":1,"command":"hello"})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Some(event) = worker.poll() { if event["event"] == "ready" { ready = true; break; } }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready, "worker did not respond to hello");
        drop(worker);
        unsafe { let result = WaitForSingleObject(process, 5000); let _ = CloseHandle(process); assert_eq!(result, WAIT_OBJECT_0); }
    }
}







pub mod events;


