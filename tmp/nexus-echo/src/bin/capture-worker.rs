#[cfg(windows)] #[path = "../capture/mod.rs"] mod capture;
#[path = "../recording/mod.rs"] mod recording;
#[path = "../verified_export.rs"] mod verified_export;
#[cfg(windows)] #[path = "../../openscreen-eval/worker/adapter.rs"] mod openscreen_adapter;
#[cfg(any(target_os = "macos", test))]
#[path = "../capture/macos_bridge.rs"] mod macos_bridge;
use serde_json::{Value, json};
use std::{io::{self, BufRead, Write}, path::Path};
#[cfg(windows)]
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--durable-resume-probe") {
        if args.len()!=5 || !args[2].starts_with("MC-Synthetic-") { return Err(io::Error::other("Se requiere ventana sintética y duración")); }
        let seconds:u64=args[4].parse().map_err(io::Error::other)?;
        if !(1..=600).contains(&seconds){return Err(io::Error::other("Duración inválida"));}
        return capture::durable_probe::resume_test(&args[2],Path::new(&args[3]),seconds).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--transcription") {
        return capture::transcription_session::protocol();
    }
    if args.get(1).is_some_and(|s| s == "--durable-cpu-probe" || s == "--durable-cpu-probe-stop") {
        if !(4..=5).contains(&args.len()) { return Err(io::Error::other("usage: --durable-cpu-probe TITLE EMPTY_DIRECTORY [MAX_SECONDS]")); }
        let seconds: u64 = args.get(4).map(|v| v.parse()).transpose().map_err(io::Error::other)?.unwrap_or(6);
        if !(1..=600).contains(&seconds) { return Err(io::Error::other("MAX_SECONDS debe estar entre 1 y 600")); }
        return if args[1] == "--durable-cpu-probe-stop" { capture::durable_probe::run_cpu_stop(&args[2],Path::new(&args[3]),seconds) } else { capture::durable_probe::run_cpu(&args[2],Path::new(&args[3]),seconds) }.map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--cpu-segments-probe") {
        if args.len()!=4 { return Err(io::Error::other("usage: --cpu-segments-probe TITLE EMPTY_DIRECTORY")); }
        return capture::cpu_probe::run_segments(&args[2],std::path::Path::new(&args[3])).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--cpu-static-probe") {
        if args.len()!=4 { return Err(io::Error::other("usage: --cpu-static-probe TITLE OUTPUT")); }
        return capture::cpu_probe::run(&args[2],std::path::Path::new(&args[3])).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--durable-probe" || s == "--durable-probe-stop") {
        if !(4..=5).contains(&args.len()) { return Err(io::Error::other("usage: capture-worker --durable-probe TITLE EMPTY_DIRECTORY [MAX_SECONDS]")); }
        let seconds: u64 = args.get(4).map(|v| v.parse()).transpose().map_err(io::Error::other)?.unwrap_or(6);
        if !(1..=600).contains(&seconds) { return Err(io::Error::other("MAX_SECONDS debe estar entre 1 y 600")); }
        return capture::durable_probe::run(&args[2], std::path::Path::new(&args[3]), args[1] == "--durable-probe-stop", seconds).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--video-segments-probe") {
        if args.len() != 4 { return Err(io::Error::other("usage: capture-worker --video-segments-probe TITLE DIRECTORY")); }
        return capture::video_segments::run(&args[2], std::path::Path::new(&args[3]), std::time::Duration::from_secs(6)).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--application-audio-probe") {
        if args.len()!=4 { return Err(io::Error::other("Se requiere aplicación explícita")); }
        let pid=args[2].parse().map_err(io::Error::other)?; let started=args[3].parse().map_err(io::Error::other)?;
        let peak=capture::application_loopback::probe(pid,started).map_err(io::Error::other)?;
        println!("{peak}"); return Ok(());
    }
    if args.get(1).is_some_and(|s| s == "--audio-probe") {
        let (bytes, peak) = capture::audio::probe(args.get(2).cloned()).map_err(|error| {
            println!("{}", capture::audio::probe_failure(&error));
            io::Error::other(error)
        })?;
        println!("{peak}"); eprintln!("Microphone: {bytes} bytes PCM received");
        return Ok(());
    }
    if args.get(1).is_some_and(|s| s == "--av-probe") {
        if !(3..=4).contains(&args.len()) { return Err(io::Error::other("usage: capture-worker --av-probe OUTPUT [TEST_WINDOW_TITLE]")); }
        return capture::av_probe::run(&args[2], args.get(3).map(String::as_str)).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--picker-video-test") {
        if args.len() != 3 { return Err(io::Error::other("usage: capture-worker --picker-video-test OUTPUT")); }
        return capture::run_picker(args[2].clone()).map_err(io::Error::other);
    }
    if args.get(1).is_some_and(|s| s == "--controlled-video-test") {
        if args.len() != 6 { return Err(io::Error::other("usage: capture-worker --controlled-video-test TITLE OUTPUT WIDTH HEIGHT")); }
        let width = args[4].parse().map_err(io::Error::other)?;
        let height = args[5].parse().map_err(io::Error::other)?;
        return capture::run(&args[2], args[3].clone(), width, height).map_err(io::Error::other);
    }
    protocol()
}
#[cfg(not(windows))]
fn main() -> io::Result<()> {
    if std::env::args().nth(1).is_some() {
        return Err(io::Error::other("Modo de captura no disponible en esta plataforma"));
    }
    protocol()
}

#[cfg(any(target_os = "macos", test))]
struct NativeRecording {
    request: String,
    id: String,
    capture: macos_bridge::Capture,
}

enum Message { Input(String), Eof, Event(Value), Done(Result<(),String>), ExportDone(io::Result<recording::Recovery>), SalvageDone(io::Result<()>) }
fn protocol() -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let native_helper = Some((std::env::current_exe()?.with_file_name("meeting-capture-macos"), &[][..]));
    #[cfg(all(test, not(target_os = "macos")))]
    let native_helper = None;
    protocol_run(#[cfg(any(target_os = "macos", test))] native_helper)
}

fn protocol_run(#[cfg(any(target_os = "macos", test))] native_helper: Option<(std::path::PathBuf, &[&str])>) -> io::Result<()> {
    use std::sync::{Arc, atomic::{AtomicBool,Ordering}, mpsc};
    let (tx,rx)=mpsc::channel::<Message>(); let input_tx=tx.clone();
    std::thread::spawn(move || { for line in io::stdin().lock().lines() { match line { Ok(line)=>if input_tx.send(Message::Input(line)).is_err(){return}, Err(_)=>break } } let _=input_tx.send(Message::Eof); });
    let mut stdout=io::stdout().lock(); let mut sequence=0u64;
    let started_at=std::time::Instant::now();
    let generation=format!("{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    let mut active:Option<(String,String,Arc<AtomicBool>)>=None; let mut exporting:Option<(String,String,Arc<AtomicBool>)>=None; let mut stop_requests:Vec<String>=Vec::new(); let mut completed_stop:Option<(String, Option<String>)>=None; let mut exiting=false;
    #[cfg(any(target_os = "macos", test))]
    let mut native: Option<NativeRecording> = None;
    let emit=|stdout:&mut std::io::StdoutLock<'_>, seq:&mut u64, mut value:Value| -> io::Result<()> { *seq+=1; value["version"]=json!(1); value["sequence"]=json!(*seq); value["generation"]=json!(generation); value["elapsed_ms"]=json!(started_at.elapsed().as_millis() as u64); writeln!(stdout,"{}",value)?; stdout.flush() };
    loop {
        #[cfg(any(target_os = "macos", test))]
        if let Some(recording) = &mut native {
            let mut finished = false;
            let result = recording.capture.poll(|event| {
                use macos_bridge::Event;
                let mut value = match event {
                    Event::Telemetry(value) => value,
                    Event::Selected => json!({"event":"selected"}),
                    Event::Recording => json!({"event":"recording"}),
                    Event::Committed {index, start_ms, end_ms} => json!({"event":"fragment_committed","fragment_sequence":index,"start_ms":start_ms,"end_ms":end_ms}),
                    Event::Cancelled => { finished = true; json!({"event":"selection_cancelled"}) }
                    Event::Stopped => { finished = true; json!({"event":"stopped"}) }
                };
                value["request_id"] = json!(recording.request);
                value["recording_id"] = json!(recording.id);
                emit(&mut stdout, &mut sequence, value)
            });
            if let Err(error) = result {
                finished = true;
                let response = json!({"event":"error","message":error.to_string(),"request_id":recording.request,"recording_id":recording.id});
                emit(&mut stdout, &mut sequence, response)?;
            }
            if finished {
                native = None;
                if exiting { break; }
            }
        }
        #[cfg(any(target_os = "macos", test))]
        let native_active = native.is_some();
        #[cfg(not(any(target_os = "macos", test)))]
        let native_active = false;
        let msg = if native_active {
            match rx.recv_timeout(std::time::Duration::from_millis(20)) {
                Ok(message) => message,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() { Ok(message) => message, Err(_) => break }
        };
        match msg {
            Message::Eof => {
                #[cfg(any(target_os = "macos", test))]
                if let Some(recording) = &mut native {
                    if recording.capture.stop().is_err() { break; }
                    exiting = true;
                    continue;
                }
                if let Some((_,_,stop))=active.as_ref().or(exporting.as_ref()) { stop.store(true,Ordering::Release); exiting=true; } else { break; }
            }
            Message::ExportDone(result) => { if let Some((request,id,_))=exporting.take() { let response=match result { Ok(r)=>json!({"event":"exported","request_id":request,"recording_id":id,"recovery":recovery_json(r)}), Err(e) if e.kind()==io::ErrorKind::Interrupted=>json!({"event":"export_cancelled","request_id":request,"recording_id":id}), Err(e)=>json!({"event":"error","request_id":request,"recording_id":id,"message":e.to_string()}) }; emit(&mut stdout,&mut sequence,response)?; } if exiting {break;} }
            Message::SalvageDone(result) => { if let Some((request,id,_))=exporting.take() { let response=match result { Ok(())=>json!({"event":"exported_partial","request_id":request,"recording_id":id,"experimental":true}), Err(e) if e.kind()==io::ErrorKind::Interrupted=>json!({"event":"export_cancelled","request_id":request,"recording_id":id}), Err(e)=>json!({"event":"error","request_id":request,"recording_id":id,"message":e.to_string()}) }; emit(&mut stdout,&mut sequence,response)?; } if exiting {break;} }
            Message::Event(mut event) => { if let Some((request,id,_))=&active { event["request_id"]=json!(request); event["recording_id"]=json!(id); emit(&mut stdout,&mut sequence,event)?; } }
            Message::Done(result) => {
                if let Some((request,id,_))=active.take() {
                    let error = result.err();
                    completed_stop = Some((id.clone(), error.clone()));
                    if stop_requests.is_empty() { stop_requests.push(request); }
                    for request in stop_requests.drain(..) {
                        let response=match &error { None=>json!({"event":"stopped","request_id":request,"recording_id":id}), Some(e)=>json!({"event":"error","message":e,"request_id":request,"recording_id":id}) };
                        emit(&mut stdout,&mut sequence,response)?;
                    }
                }
                if exiting { break; }
            }
            Message::Input(line) => {
                let input:Value=serde_json::from_str(&line).unwrap_or(Value::Null);
                let command=input["command"].as_str().unwrap_or("");
                let request=input["request_id"].as_str().filter(|s|!s.is_empty()); let id=input["recording_id"].as_str().filter(|s|!s.is_empty());
                let mut response=json!({}); if let Some(v)=request {response["request_id"]=json!(v)} if let Some(v)=id {response["recording_id"]=json!(v)}
                let err=if input["version"].as_u64()!=Some(1) { Some("Versión inválida; se requiere version 1".to_owned()) } else if command!="hello" && (request.is_none() || id.is_none()) { Some("Se requieren request_id y recording_id".to_owned()) } else { None };
                if let Some(e)=err {response["event"]=json!("error");response["message"]=json!(e);emit(&mut stdout,&mut sequence,response)?;continue;}
                match command {
                    "hello"=>{response["event"]=json!("ready");emit(&mut stdout,&mut sequence,response)?;}
                    #[cfg(windows)]
                    "list_windows"=>{
                        match capture::window_choice::list() { Ok(windows)=>{response["event"]=json!("windows");response["windows"]=json!(windows)}, Err(e)=>{response["event"]=json!("error");response["message"]=json!(e)} }
                        emit(&mut stdout,&mut sequence,response)?;
                    }
                    #[cfg(windows)]
                    "list_microphones"=>{
                        match capture::audio::list_microphones() { Ok(devices)=>{response["event"]=json!("microphones");response["microphones"]=json!(devices)}, Err(e)=>{response["event"]=json!("error");response["message"]=json!(e)} }
                        emit(&mut stdout,&mut sequence,response)?;
                    }
                    #[cfg(any(target_os = "macos", test))]
                    "select_native" => {
                        let result = (|| -> io::Result<_> {
                            if native_active || active.is_some() || exporting.is_some() {
                                return Err(io::Error::other("Ya hay una operación activa"));
                            }
                            let (helper, args) = native_helper.as_ref().ok_or_else(|| io::Error::other("El selector nativo macOS no está disponible"))?;
                            let directory = input["directory"].as_str().filter(|value| !value.is_empty())
                                .ok_or_else(|| io::Error::other("Se requiere directory"))?;
                            macos_bridge::Capture::launch(helper, Path::new(directory), args)
                        })();
                        match result {
                            Ok(capture) => {
                                native = Some(NativeRecording {request:request.unwrap().into(), id:id.unwrap().into(), capture});
                                response["event"] = json!("selecting");
                            }
                            Err(error) => {
                                response["event"] = json!("error");
                                response["message"] = json!(error.to_string());
                            }
                        }
                        emit(&mut stdout, &mut sequence, response)?;
                    }
                    #[cfg(any(target_os = "macos", test))]
                    "start_native" => {
                        let Some(recording) = native.as_mut().filter(|recording| Some(recording.id.as_str()) == id && recording.capture.selected()) else {
                            response["event"] = json!("error");
                            response["message"] = json!("No hay una ventana seleccionada para esta grabación");
                            emit(&mut stdout, &mut sequence, response)?;
                            continue;
                        };
                        if let Err(error) = recording.capture.start(input["system_audio"] == true,input["local_whisper"]==true) {
                            native = None;
                            response["event"] = json!("error");
                            response["message"] = json!(error.to_string());
                            emit(&mut stdout, &mut sequence, response)?;
                        } else {
                            recording.request = request.unwrap().into();
                        }
                    }
                    #[cfg(windows)]
                    "start"|"resume"=>{
                        let resuming=command=="resume";
                        let cpu_pipeline=input["legacy_encoder"] != true;
                        if native_active || active.is_some() || exporting.is_some() {response["event"]=json!("error");response["message"]=json!("Ya hay una operación activa");emit(&mut stdout,&mut sequence,response)?;continue;}
                        let Some(directory)=input["directory"].as_str().filter(|s|!s.is_empty()).map(str::to_owned) else {response["event"]=json!("error");response["message"]=json!("Se requiere directory");emit(&mut stdout,&mut sequence,response)?;continue;};
                        let selected=input.get("window").cloned();
                        // Opt-in only: this fixed-size CPU path is an experiment,
                        // not an accepted low-memory encoder implementation.
                        let experimental_cpu=experimental_cpu_static(&input);
                        let experimental_openscreen=input["experimental_openscreen"].as_bool()==Some(true);
                        if resuming && (experimental_openscreen || experimental_cpu || input["window"].is_null()) { response["event"]=json!("error"); response["message"]=json!("Esta ruta no admite reanudación"); emit(&mut stdout,&mut sequence,response)?; continue; }
                        let microphone_id=input["microphone_id"].as_str().filter(|s|!s.is_empty()).map(str::to_owned);
                        let stop=Arc::new(AtomicBool::new(false)); active=Some((request.unwrap().to_owned(),id.unwrap().to_owned(),stop.clone()));
                        response["event"]=json!("selecting"); emit(&mut stdout,&mut sequence,response)?;
                        let done_tx=tx.clone(); let (event_tx,event_rx)=mpsc::channel(); let forwarding=tx.clone();
                        let forward_handle=std::thread::spawn(move || {for event in event_rx {if forwarding.send(Message::Event(event)).is_err(){break}}});
                        std::thread::spawn(move || {
                            let result=(|| -> Result<(),String> {
                                if let Some(selected)=selected {
                                    use windows::Win32::System::WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED};
                                    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e|e.to_string())?;
                                    struct Apartment; impl Drop for Apartment {fn drop(&mut self){unsafe{RoUninitialize()}}}
                                    let _apartment=Apartment;
                                    let item=capture::window_choice::create(&selected)?;
                                    if stop.load(Ordering::Acquire) { return Err("Selección detenida por solicitud".into()); }
                                    if experimental_openscreen {
                                        if let Some(id)=&microphone_id { if !capture::audio::list_microphones()?.iter().any(|d|d["id"].as_str()==Some(id.as_str())) {return Err("El micrófono elegido ya no está disponible".into());} }
                                        let hwnd=selected["hwnd"].as_u64().ok_or("Falta HWND seleccionado")?;
                                        let directory=Path::new(&directory);
                                        std::fs::create_dir_all(directory).map_err(|e|e.to_string())?;
                                        let partial=directory.join("openscreen.partial.mp4");
                                        // Reserve a new destination so an earlier recovery is never overwritten.
                                        std::fs::OpenOptions::new().write(true).create_new(true).open(&partial).map_err(|e|e.to_string())?;
                                        let mut helper=std::env::current_exe().map_err(|e|e.to_string())?;
                                        helper.set_file_name("openscreen-wgc-experimental.exe");
                                        let mut capture=openscreen_adapter::Capture::launch_with_microphone(&helper,&partial,hwnd,true,microphone_id.as_deref()).map_err(|e|e.to_string())?;
                                        capture.wait_started(std::time::Duration::from_secs(20)).map_err(|e|e.to_string())?;
                                        // Revalidate after helper startup, narrowing the HWND reuse race.
                                        let _=capture::window_choice::create(&selected)?;
                                        event_tx.send(json!({"event":"recording","experimental":true,"recovery":"fragmented_mp4_uncommitted"})).map_err(|e|e.to_string())?;
                                        while !stop.load(Ordering::Acquire) {
                                            if let Some(status)=capture.try_wait().map_err(|e|e.to_string())? { return Err(format!("Helper terminó antes de detener: {status}")); }
                                            std::thread::sleep(std::time::Duration::from_millis(50));
                                        }
                                        capture.stop(std::time::Duration::from_secs(30)).map_err(|e|e.to_string())?;
                                        return Ok(());
                                    }
                                    if experimental_cpu { return capture::durable_probe::run_selected_cpu_experimental(item,Path::new(&directory),stop.clone(),event_tx).map_err(|e|e.to_string()); }
                                    let mic=match microphone_id { Some(id)=>id, None if !resuming=>capture::audio::default_microphone_id()?, None=>return Err("Falta el micrófono confirmado".into()) };
                                    event_tx.send(json!({"event":"source_confirmed","microphone_id":mic})).map_err(|e|e.to_string())?;
                                    return if resuming { capture::durable_probe::resume_selected(item,Path::new(&directory),stop.clone(),event_tx,mic,cpu_pipeline) } else { capture::durable_probe::start_selected(item,Path::new(&directory),stop.clone(),event_tx,mic,cpu_pipeline) }.map_err(|e|e.to_string());
                                }
                                if experimental_openscreen { return Err("OpenScreen experimental requiere ventana explícita".into()); }
                                capture::picker::with_selection(Some(&stop), |item| {
                                    if stop.load(Ordering::Acquire) { return Err("Selección detenida por solicitud".into()); }
                                    if experimental_cpu { capture::durable_probe::run_selected_cpu_experimental(item,Path::new(&directory),stop.clone(),event_tx) } else { capture::durable_probe::run_selected(item,Path::new(&directory),stop.clone(),event_tx) }
                                }).map_err(|e|e.to_string())?.ok_or_else(||selection_empty_message(stop.load(Ordering::Acquire)).to_owned())
                            })(); let _=forward_handle.join(); let _=done_tx.send(Message::Done(result));
                        });
                    }
                    "stop"|"shutdown"=>{
                        #[cfg(any(target_os = "macos", test))]
                        if let Some(recording) = &mut native {
                            if command == "shutdown" || Some(recording.id.as_str()) == id {
                                if let Err(error) = recording.capture.stop() {
                                    native = None;
                                    response["event"] = json!("error");
                                    response["message"] = json!(error.to_string());
                                    emit(&mut stdout,&mut sequence,response)?;
                                    if command == "shutdown" { break; }
                                } else {
                                    recording.request = request.unwrap().into();
                                    exiting = command == "shutdown";
                                }
                            } else {
                                response["event"] = json!("error");
                                response["message"] = json!("La grabación nativa no está activa");
                                emit(&mut stdout,&mut sequence,response)?;
                            }
                            continue;
                        }
                        if command=="shutdown" { if let Some((_,_,cancel))=&exporting { cancel.store(true,Ordering::Release); exiting=true; continue; } }
                        if let Some((_,recording,stop))=&active {
                            if command=="stop" && Some(recording.as_str())!=id {response["event"]=json!("error");response["message"]=json!("La grabación no está activa");emit(&mut stdout,&mut sequence,response)?;continue;}
                            stop.store(true,Ordering::Release);stop_requests.push(request.unwrap().to_owned());if command=="shutdown" {exiting=true;}
                        } else if command=="shutdown" {response["event"]=json!("stopped");emit(&mut stdout,&mut sequence,response)?;break;}
                        else if let Some((completed_id, error)) = &completed_stop {
                            if Some(completed_id.as_str()) == id {
                                response["event"] = json!(if error.is_some() { "error" } else { "stopped" });
                                if let Some(error) = error { response["message"] = json!(error); }
                            } else { response["event"]=json!("error"); response["message"]=json!("No hay grabación activa"); }
                            emit(&mut stdout,&mut sequence,response)?;
                        } else {response["event"]=json!("error");response["message"]=json!("No hay grabación activa");emit(&mut stdout,&mut sequence,response)?;}
                    }
                    "cancel_export"=>{ if let Some((_,recording,cancel))=&exporting { if Some(recording.as_str())==id { cancel.store(true,Ordering::Release); response["event"]=json!("cancel_requested"); } else { response["event"]=json!("error"); response["message"]=json!("La exportación no corresponde a la grabación"); } } else { response["event"]=json!("cancel_ignored"); response["message"]=json!("La exportación ya terminó o no está activa"); } emit(&mut stdout,&mut sequence,response)?; }
                    "export_partial"=>{ if native_active || active.is_some() || exporting.is_some() { response["event"]=json!("error");response["message"]=json!("Hay una operación activa");emit(&mut stdout,&mut sequence,response)?;continue; } let (Some(d),Some(dest))=(input["directory"].as_str().filter(|s|!s.is_empty()),input["destination"].as_str().filter(|s|!s.is_empty())) else {response["event"]=json!("error");response["message"]=json!("Se requiere directory y destination");emit(&mut stdout,&mut sequence,response)?;continue;}; let source=Path::new(d).join("openscreen.partial.mp4");let dest=std::path::PathBuf::from(dest);let flag=Arc::new(AtomicBool::new(false));exporting=Some((request.unwrap().to_owned(),id.unwrap().to_owned(),flag.clone()));let done=tx.clone();std::thread::spawn(move || {let result=recording::salvage_fragmented_mp4_cancelable(&source,&dest,&flag);let _=done.send(Message::SalvageDone(result));}); }
                    "export"=>{ if native_active || active.is_some() || exporting.is_some() { response["event"]=json!("error"); response["message"]=json!("Hay una operación activa"); emit(&mut stdout,&mut sequence,response)?; continue; } let (Some(d),Some(dest))=(input["directory"].as_str().filter(|s|!s.is_empty()),input["destination"].as_str().filter(|s|!s.is_empty())) else { response["event"]=json!("error"); response["message"]=json!("Se requiere directory y destination"); emit(&mut stdout,&mut sequence,response)?; continue; }; let (d,dest)=(d.to_owned(),dest.to_owned()); let flag=Arc::new(AtomicBool::new(false)); exporting=Some((request.unwrap().to_owned(),id.unwrap().to_owned(),flag.clone())); let done=tx.clone(); std::thread::spawn(move || { let result=recording::export_cancelable(Path::new(&d),Path::new(&dest),&flag); let _=done.send(Message::ExportDone(result)); }); }
                    "recover"=>{
                        let result=if native_active || active.is_some() || exporting.is_some() {Err("Hay una operación activa".to_owned())} else {
                            match (input["directory"].as_str().filter(|s|!s.is_empty()),input["destination"].as_str().filter(|s|!s.is_empty()),command) {
                                (Some(d),_,"recover")=>recording::recover(Path::new(d)).map(|r|("recovered",recovery_json(r))).map_err(|e|e.to_string()),
                                (Some(d),Some(dest),"export")=>recording::export(Path::new(d),Path::new(dest)).map(|r|("exported",recovery_json(r))).map_err(|e|e.to_string()),
                                _=>Err("Se requiere directory y, para exportar, destination".into()),
                            }
                        };
                        match result {Ok((event,data))=>{response["event"]=json!(event);response["recovery"]=data},Err(e)=>{response["event"]=json!("error");response["message"]=json!(e)}} emit(&mut stdout,&mut sequence,response)?;
                    }
                    _=>{response["event"]=json!("error");response["message"]=json!("Comando desconocido");emit(&mut stdout,&mut sequence,response)?;}
                }
            }
        }
    }
    Ok(())
}
fn recovery_json(r: recording::Recovery) -> Value { json!({"prefix":r.prefix,"cut":r.cut,"orphans":r.orphans,"incomplete":r.incomplete,"gaps":r.gaps}) }
#[cfg(any(windows, test))]
fn experimental_cpu_static(input:&Value)->bool { input["experimental_cpu_static"].as_bool()==Some(true) }













#[cfg(any(windows, test))]
fn selection_empty_message(stopped: bool) -> &'static str {
    if stopped { "Selección detenida por solicitud" } else { "Windows no devolvió una selección. Puedes intentarlo de nuevo." }
}
#[cfg(test)]
mod selection_tests {
    use super::{selection_empty_message,experimental_cpu_static};
    #[test]
    fn cpu_static_requires_explicit_boolean_opt_in() {
        assert!(!experimental_cpu_static(&serde_json::json!({})));
        assert!(!experimental_cpu_static(&serde_json::json!({"experimental_cpu_static":"true"})));
        assert!(!experimental_cpu_static(&serde_json::json!({"experimental_cpu_static":false})));
        assert!(experimental_cpu_static(&serde_json::json!({"experimental_cpu_static":true})));
    }
    #[test]
    fn empty_selection_does_not_claim_user_cancelled() {
        let message = selection_empty_message(false);
        assert!(message.contains("Windows no devolvió"));
        assert!(!message.contains("canceló"));
        assert!(selection_empty_message(true).contains("detenida"));
    }
}

#[cfg(test)]
mod protocol_export_tests {
    use super::*;
    use std::{process::{Command,Stdio}, io::{BufReader,BufRead,Write}};
    #[test]
    fn protocol_child() {
        if std::env::var_os("COPILOT_TEST_PROTOCOL_CHILD").is_some() { protocol().unwrap(); }
    }
    fn read_event(reader:&mut impl BufRead)->Value {
        loop {
            let mut line=String::new();
            assert!(reader.read_line(&mut line).unwrap()>0, "El proceso de prueba terminó antes de responder");
            // The Rust test harness may print its test name before the first event.
            if let Some(start)=line.find('{') { if let Ok(event)=serde_json::from_str(&line[start..]) { return event; } }
        }
    }
    #[test]
    fn partial_export_reports_error_without_claiming_recovery() {
        let d=std::env::temp_dir().join(format!("protocol-missing-partial-{}",std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","protocol_export_tests::protocol_child","--nocapture"]).env("COPILOT_TEST_PROTOCOL_CHILD","1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut stdin=child.stdin.take().unwrap();let mut stdout=BufReader::new(child.stdout.take().unwrap());
        writeln!(stdin,"{}",json!({"version":1,"command":"export_partial","request_id":"e","recording_id":"r","directory":d,"destination":d.join("out.mp4")})).unwrap();stdin.flush().unwrap();
        let event=read_event(&mut stdout);assert_eq!(event["event"],"error");assert_eq!(event["request_id"],"e");
        drop(stdin);assert!(child.wait().unwrap().success());std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn partial_export_emits_explicit_result() {
        let d=std::env::temp_dir().join(format!("protocol-partial-success-{}",std::process::id()));std::fs::create_dir_all(&d).unwrap();
        let source=d.join("openscreen.partial.mp4");let dest=d.join("out.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","2","-c:v","libx264","-pix_fmt","yuv420p","-g","15","-c:a","aac","-movflags","frag_keyframe+empty_moov","-y"]).arg(&source).status().unwrap().success());
        let before=std::fs::read(&source).unwrap();let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","protocol_export_tests::protocol_child","--nocapture"]).env("COPILOT_TEST_PROTOCOL_CHILD","1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut stdin=child.stdin.take().unwrap();let mut stdout=BufReader::new(child.stdout.take().unwrap());
        writeln!(stdin,"{}",json!({"version":1,"command":"export_partial","request_id":"e","recording_id":"r","directory":d,"destination":dest})).unwrap();stdin.flush().unwrap();
        let event=read_event(&mut stdout);assert_eq!(event["event"],"exported_partial");assert_eq!(event["experimental"],true);assert_eq!(std::fs::read(&source).unwrap(),before);assert!(dest.is_file());
        drop(stdin);assert!(child.wait().unwrap().success());std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn export_cancel_protocol_preserves_previous_destination() {
        let d=std::env::temp_dir().join(format!("protocol-export-{}",std::process::id())); let _=std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); let input=d.join("input.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=320x240:rate=15","-f","lavfi","-i","sine=frequency=440","-t","5","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&input).status().unwrap().success()); recording::commit(&d,&input,0,5000).unwrap(); let dest=d.with_extension("mp4"); std::fs::write(&dest,b"previous").unwrap();
        let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","protocol_export_tests::protocol_child","--nocapture"]).env("COPILOT_TEST_PROTOCOL_CHILD","1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap(); let mut stdin=child.stdin.take().unwrap(); let mut stdout=BufReader::new(child.stdout.take().unwrap());
        for msg in [json!({"version":1,"command":"export","request_id":"e","recording_id":"r","directory":d,"destination":dest}),json!({"version":1,"command":"cancel_export","request_id":"c","recording_id":"r"})] { writeln!(stdin,"{msg}").unwrap(); } stdin.flush().unwrap();
        let events=[read_event(&mut stdout),read_event(&mut stdout)]; assert_eq!(events[0]["event"],"cancel_requested"); assert_eq!(events[1]["event"],"export_cancelled"); assert_eq!(std::fs::read(&dest).unwrap(),b"previous"); assert_eq!(recording::recover(&d).unwrap().prefix.len(),1);
        writeln!(stdin,"{}",json!({"version":1,"command":"cancel_export","request_id":"late","recording_id":"r"})).unwrap(); stdin.flush().unwrap(); assert_eq!(read_event(&mut stdout)["event"],"cancel_ignored"); drop(stdin); assert!(child.wait().unwrap().success()); std::fs::remove_file(dest).unwrap(); std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[path = "../capture/macos_bridge_fixture.rs"]
mod macos_bridge_fixture;








