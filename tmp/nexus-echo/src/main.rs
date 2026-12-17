#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod theme;
#[cfg(target_os = "macos")]
#[path = "platform/macos/dock_icon.rs"]
mod dock_icon;
mod i18n;
mod supervisor;
mod verified_export;
mod compact_ui;
mod tray;
mod advice_queue;
mod global_hotkeys;
mod session_titles;
mod session_activity;
mod session_ui;
mod notice_playback_ui;
use session_activity::{NoticeGroup, read_codex_notices};
use session_ui::SessionUi;
mod capture_ui;
mod diagnostic;
mod meeting_agenda;
mod client_memory;
mod meeting_ui;
mod live_transcription_ui;
use live_transcription_ui::LiveTranscription;
use meeting_ui::MeetingUi;
mod transcription_languages;
mod voice_settings;
mod voice_style;
use capture_ui::{button, choice, CaptureUi, ScrollButtons};
use gpui::{App, Bounds, Context, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size};
use gpui_platform::application;
use serde_json::{Value, json};
use std::{io::{Read, Write}, net::{Ipv4Addr, SocketAddrV4, TcpStream}, time::Duration};

// This client is intentionally limited to a local, isolated test server.
fn request(port: u16, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let mut stream = TcpStream::connect_timeout(&address.into(), Duration::from_secs(2)).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(if path == "/meeting-review/current/coach" { 60 } else if path == "/transcribe-chunk" { 18 } else if path == "/speak-advice" { 65 } else if path == "/native-transcription/start" { 21 } else if path == "/brain" || path.starts_with("/settings/catalog") { 12 } else { 3 }))).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(Duration::from_secs(3))).map_err(|e| e.to_string())?;
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let header = format!("{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len());
    stream.write_all(header.as_bytes()).and_then(|_| stream.write_all(payload.as_bytes())).map_err(|e| e.to_string())?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).map_err(|e| e.to_string())?;
    let split = response.windows(4).position(|w| w == b"\r\n\r\n").ok_or(crate::i18n::text("Respuesta HTTP inválida"))?;
    let headers = String::from_utf8_lossy(&response[..split]);
    let status = headers.lines().next().unwrap_or("");
    if !status.starts_with("HTTP/1.1 2") { return Err(format!("{status}: {}", String::from_utf8_lossy(&response[split+4..]))); }
    if status.starts_with("HTTP/1.1 204") { return Ok(Value::Null); }
    if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") { return Err("Respuesta fragmentada no admitida en este experimento".into()); }
    serde_json::from_slice(&response[split+4..]).map_err(|e| e.to_string())
}

fn test_flow(port: u16) -> Result<String, String> {
    let context = "Prueba aislada: revisar avances y próximos pasos.";
    request(port, "POST", "/context", Some(json!({"text":context})))?;
    request(port, "POST", "/mode", Some(json!({"mode":"cuenta"})))?;
    let state = request(port, "GET", "/state", None)?;
    if state["context"] != context { return Err("El contexto recuperado no coincide".into()); }
    let mode = request(port, "GET", "/mode", None)?;
    if mode["current"] != "cuenta" { return Err("El modo recuperado no coincide".into()); }
    request(port, "POST", "/meeting-review/current/transcript-import", Some(json!({"text":"Participante: Revisamos los avances. Próximo paso: preparar una propuesta.","coverage":"Transcripción ficticia importada para prueba."})))?;
    verify_flow(port)
}

fn verify_flow(port: u16) -> Result<String, String> {
    let state = request(port, "GET", "/state", None)?;
    if state["context"] != "Prueba aislada: revisar avances y próximos pasos." { return Err("El contexto recuperado no coincide".into()); }
    let review = request(port, "GET", "/meeting-review/current", None)?;
    let count = review["segments"].as_array().map_or(0, Vec::len);
    if count == 0 { return Err("La transcripción importada no se recuperó".into()); }
    if !review["segments"].to_string().contains("Revisamos los avances") { return Err("No se recuperó el texto de prueba".into()); }
    Ok(crate::ui_format!("Servidor conectado · contexto y modo guardados · {count} segmento(s) recuperado(s)","Server connected · context and mode saved · {count} segment(s) recovered"))
}

#[derive(Default)]
struct WindowSelection { windows: Vec<Value>, selected: Option<Value>, open: bool }
impl WindowSelection {
    fn refresh(&mut self) { self.windows.clear(); self.selected = None; self.open = true; }
    fn cancel(&mut self) { self.windows.clear(); self.selected = None; self.open = false; }
    fn set_windows(&mut self, windows: Vec<Value>) { if self.open { self.selected = None; self.windows = windows; } }
    fn choose(&mut self, index: usize) { self.selected = self.windows.get(index).cloned(); }
    fn selected(&self) -> Result<&Value, &str> { self.selected.as_ref().ok_or(crate::i18n::text("Elija una ventana antes de grabar")) }
}
#[derive(Clone, Copy, PartialEq)]
enum Page { Home, Clients, Search, Meetings, Codex, Settings }
fn play_notice(port:u16,root:&std::path::Path,path:&std::path::Path,cancel:&std::sync::atomic::AtomicBool,title:Option<String>,started:impl FnOnce(notice_playback_ui::PlayingNotice),mute:&std::sync::atomic::AtomicBool,muted:impl FnMut(bool))->Result<String,String> {
    use base64::Engine as _;
    let raw=std::fs::read(path).map_err(|e|e.to_string())?;
    if raw.len()>128_000 {return Err(crate::i18n::text("Aviso demasiado grande").into())}
    let value:Value=serde_json::from_slice(&raw).map_err(|_|crate::i18n::text("Aviso inválido"))?;
    let full_summary=value["summary"].as_str().filter(|v|!v.trim().is_empty()).ok_or(crate::i18n::text("El aviso no contiene un resumen"))?;
    let summary:String=full_summary.chars().scan(0usize,|n,c|{*n+=c.len_utf16();if *n<=500 {Some(c)} else {None}}).collect();
    let session=value["event"]["session_id"].as_str().unwrap_or_default().to_owned();
    let title=title.unwrap_or_else(|| {
        if session.is_empty() {return crate::i18n::text("Aviso sin sesión identificada").into()}
        session_titles::codex_index().and_then(|index| session_titles::read_titles(&index, &std::collections::HashSet::from([session.clone()])).remove(&session)).unwrap_or_else(|| crate::ui_format!("Sesión {session}","Session {session}"))
    });
    let announce=|| started(notice_playback_ui::PlayingNotice {session,title,summary:full_summary.to_owned(), permission:value["event"]["event"]=="PermissionRequest"});
    let saved_audio=path.with_extension("wav");
    let config_path=root.join("voice.json");
    let realtime=std::fs::read(config_path).ok().and_then(|v|serde_json::from_slice::<Value>(&v).ok()).is_some_and(|v|v["mode"]=="realtime");
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {return Ok(crate::i18n::text("Voz detenida").into())}
    if value["provider"]=="realtime" && saved_audio.is_file() {return notice_playback_ui::play_controlled_notice(&saved_audio,cancel,mute,announce,muted)}
    let response=match request(port,"POST","/speak-advice",Some(json!({"text":summary}))) { Ok(value)=>value, Err(e) if realtime=>return Err(crate::ui_format!("Realtime no disponible: {e}","Realtime unavailable: {e}")), Err(_)=>return Err(crate::i18n::text("Kokoro no está disponible. Inicia el servicio local de voz.").into()) };
    let encoded=response["audio"].as_str().ok_or(crate::i18n::text("La voz no devolvió audio"))?;
    let audio=base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_|crate::i18n::text("Audio de voz inválido"))?;
    if audio.len()>20_000_000 {return Err(crate::i18n::text("El audio excede el límite permitido").into())}
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {return Ok(crate::i18n::text("Voz detenida").into())}
    let mut file=tempfile::NamedTempFile::new().map_err(|e|e.to_string())?;
    file.write_all(&audio).map_err(|e|e.to_string())?;
    notice_playback_ui::play_controlled_notice(file.path(),cancel,mute,announce,muted)
}
fn play_wav_file(path:&std::path::Path,cancel:&std::sync::atomic::AtomicBool)->Result<String,String> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {return Ok(crate::i18n::text("Voz detenida").into())}
    wait_for_audio(launch_audio_player(path,0.0,false)?,cancel)
}
fn launch_audio_player(path:&std::path::Path,offset:f64,muted:bool)->Result<std::process::Child,String> {
    let mut command=std::process::Command::new("ffplay");command.args(["-nodisp","-autoexit","-loglevel","error"]);
    if offset > 0.0 {command.args(["-ss", &format!("{offset:.3}")]);}
    if muted {command.args(["-volume","0"]);}
    command.arg("-i").arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    command.spawn().map_err(|e|crate::ui_format!("No se pudo iniciar ffplay: {e}","Could not start ffplay: {e}"))
}
fn wait_for_audio(mut child:std::process::Child,cancel:&std::sync::atomic::AtomicBool)->Result<String,String> {
    loop { if cancel.load(std::sync::atomic::Ordering::Relaxed) {let _=child.kill();let _=child.wait();return Ok(crate::i18n::text("Voz detenida").into())} if let Some(status)=child.try_wait().map_err(|e|e.to_string())? {return if status.success(){Ok(crate::i18n::text("Lectura terminada").into())}else{Err(crate::i18n::text("No se pudo reproducir el audio").into())}} std::thread::sleep(Duration::from_millis(50)); }
}
fn preview_voice(port:u16,language:&str,local:Option<Value>,cancel:&std::sync::atomic::AtomicBool)->Result<String,String> {
    use base64::Engine as _;
    let text=match language {"en"=>"Hello, this is a voice test for your meetings and Codex sessions.","pt"=>"Olá, este é um teste de voz para suas reuniões e sessões do Codex.","fr"=>"Bonjour, ceci est un test vocal pour vos réunions et sessions Codex.","de"=>"Hallo, dies ist ein Sprachtest für Ihre Besprechungen und Codex-Sitzungen.",_=>"Hola, esta es una prueba de voz para tus reuniones y sesiones de Codex."};
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {return Ok(crate::i18n::text("Voz detenida").into())}
    let response=request(port,"POST","/speak-advice",Some(json!({"text":text,"localPreview":local})))?;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {return Ok(crate::i18n::text("Voz detenida").into())}
    let audio=base64::engine::general_purpose::STANDARD.decode(response["audio"].as_str().ok_or(crate::i18n::text("No se recibió audio"))?).map_err(|_|crate::i18n::text("Audio inválido"))?;
    if audio.len()>20_000_000{return Err(crate::i18n::text("Audio demasiado grande").into())}
    let mut file=tempfile::NamedTempFile::new().map_err(|e|e.to_string())?;
    file.write_all(&audio).map_err(|e|e.to_string())?;
    play_wav_file(file.path(),cancel)
}
fn completed_voice_notices(root:&std::path::Path)->(bool,Vec<std::path::PathBuf>) {
    let enabled=std::fs::read(root.join("voice.json")).ok().and_then(|v|serde_json::from_slice::<Value>(&v).ok()).is_some_and(|v|v["mode"]=="realtime");
    let mut files=std::fs::read_dir(root.join("notices")).into_iter().flatten().flatten().filter_map(|e|{let p=e.path();if p.extension().and_then(|v|v.to_str())!=Some("json") {return None}let metadata=e.metadata().ok()?;if metadata.len()>128_000{return None}let data=std::fs::read(&p).ok()?;let value=serde_json::from_slice::<Value>(&data).ok()?;if value["summary"].as_str().is_none_or(|v|v.trim().is_empty()) {return None}if value["provider"]=="realtime"&&!p.with_extension("wav").is_file(){return None}Some((metadata.modified().ok()?,p))}).collect::<Vec<_>>();
    files.sort_by_key(|v|v.0);(enabled,files.into_iter().map(|v|v.1).collect())
}
mod preferences;
fn desktop_environment(cmd:&mut std::process::Command,root:&std::path::Path){
    if package_dir().is_some() && std::env::var_os("GPUI_EVAL_PROFILE").is_none(){
        cmd.env("NEXUS_DESKTOP_PROFILE",root);
        for k in ["HOME","USERPROFILE","PATH","LOCALAPPDATA","APPDATA","TMPDIR","SystemRoot","WINDIR","TEMP","TMP"] {
            if let Some(v)=std::env::var_os(k){cmd.env(k,v);}
        }
    }
}
struct Demo { tray:tray::Tray, prefs: preferences::Preferences, hotkeys: Option<global_hotkeys::Hotkeys>, hotkeys_status: String, reminder_call: Option<String>, reminder_token: u64, reminder_message: String, shortcut_alt: bool, auto_report: bool, auto_applied_report: Option<String>, floating: compact_ui::Floating, compact_pinned: bool, advice_queue: advice_queue::AdviceQueue, compact_windows: std::collections::HashSet<gpui::WindowId>, capture_ui: CaptureUi, meeting_ui: MeetingUi, live_transcription: LiveTranscription, meeting_support: Value, session_ui: SessionUi, settings_scroll: ScrollButtons, models_scroll: ScrollButtons, notice_detail_open: bool, notice_back_focus: gpui::FocusHandle, notice_anchor_focus: gpui::FocusHandle, page: Page, notices: Vec<NoticeGroup>, selected_session: Option<String>, notices_status: String, notice_worker_status: String, notice_worker: Option<supervisor::NoticeWorker>, voice_status: String, voice_busy: bool, notice_playback: notice_playback_ui::NoticePlaybackUi, voice_cancel:std::sync::Arc<std::sync::atomic::AtomicBool>, voice_paused:bool, notices_paused:bool, notice_starting:bool, voice_realtime:bool, voice_choice:String, voice_language:String, voice_speed:f64, voice_personality:String, meeting_review:Value, agenda_choices:Vec<meeting_agenda::AgendaChoice>, agenda_message:String, agenda_draft:Option<Value>,  credential_key:String, voice_seen:Option<std::collections::HashSet<std::path::PathBuf>>, voice_queue:std::collections::VecDeque<std::path::PathBuf>, microphones: Vec<Value>, microphone_id: Option<String>, model_status: String, models: Value, notice_provider: String, notice_catalog: Vec<String>, settings_message: String, port: u16, server_online: bool, sse_port: std::sync::Arc<std::sync::atomic::AtomicU16>, sse_events: supervisor::events::Receiver, sse_status: String, state_snapshot: String, status: String, capture_status: String, server: Option<supervisor::server::Server>, capture: supervisor::CaptureClient, selection: WindowSelection }
impl Demo {
    fn stop_voice(&mut self,cx:&mut Context<Self>) {
        self.voice_cancel.store(true,std::sync::atomic::Ordering::Relaxed);
        self.voice_queue.clear();self.voice_paused=true;self.dismiss_notice_popup(cx);
        self.voice_status=crate::i18n::text("Voz detenida · reproducción automática pausada").into();
        self.settings_message=crate::i18n::text("Voz detenida · reproducción automática pausada").into();cx.notify();
    }
    fn toggle_notice_worker(&mut self,cx:&mut Context<Self>) {
        if self.notice_starting {return}
        if !self.notices_paused {
            self.notices_paused=true;self.notice_worker.take();self.stop_voice(cx);
            self.notice_worker_status=crate::i18n::text("Resúmenes pausados · avisos nuevos en espera").into();cx.notify();return;
        }
        self.notice_starting=true;self.notice_worker_status=crate::i18n::text("Reanudando resúmenes…").into();cx.notify();
        let task=cx.background_executor().spawn(async move {let root=notice_root();std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                    let exe=package_dir().unwrap_or_else(||root.join("bin")).join(if cfg!(windows){"codex-notices.exe"}else{"codex-notices"});supervisor::NoticeWorker::launch(&exe,&root)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{this.notice_starting=false;match result {Ok(worker)=>{this.notice_worker=Some(worker);this.notices_paused=false;this.notice_worker_status=crate::i18n::text("Procesador activo · solo avisos nuevos").into()},Err(e)=>this.notice_worker_status=e};cx.notify();});}).detach();
    }
    fn load_agendas(&mut self,cx:&mut Context<Self>) {
        if !self.server_online {self.agenda_message=crate::i18n::text("Servidor local no disponible").into();cx.notify();return}
        let port=self.port;self.agenda_message=crate::i18n::text("Buscando pautas…").into();cx.notify();
        let task=cx.background_executor().spawn(async move {meeting_agenda::catalog(port)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{match result {Ok(v)=>{this.agenda_message=if v.is_empty(){crate::i18n::text("No hay pautas en el perfil de la app. Puedes pegar una pauta JSON.")}else{crate::i18n::text("Elige una pauta para cargarla en esta reunión.")}.into();this.agenda_choices=v;},Err(e)=>this.agenda_message=crate::ui_format!("No se pudieron cargar pautas: {e}","Could not load agendas: {e}")};cx.notify();});}).detach();
    }
    fn select_agenda(&mut self,id:String,cx:&mut Context<Self>) {
        let port=self.port;self.agenda_message=crate::i18n::text("Cargando pauta…").into();cx.notify();
        let task=cx.background_executor().spawn(async move {meeting_agenda::select(port,&id)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{match result {Ok(v)=>{this.accept_meeting_snapshot(v);this.agenda_choices.clear();this.agenda_message=crate::i18n::text("Pauta cargada.").into()},Err(e)=>this.agenda_message=crate::ui_format!("No se pudo cargar la pauta: {e}","Could not load agenda: {e}")};cx.notify();});}).detach();
    }
    fn save_agenda_draft(&mut self,cx:&mut Context<Self>) {
        let Some(draft)=self.agenda_draft.clone() else {self.agenda_message=crate::i18n::text("Pega primero una pauta JSON válida.").into();cx.notify();return};
        let port=self.port;self.agenda_message=crate::i18n::text("Guardando pauta…").into();cx.notify();
        let task=cx.background_executor().spawn(async move {meeting_agenda::save(port,draft)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{match result {Ok(v)=>{this.accept_meeting_snapshot(v);this.agenda_draft=None;this.agenda_message=crate::i18n::text("Pauta guardada.").into()},Err(e)=>this.agenda_message=crate::ui_format!("No se pudo guardar la pauta: {e}","Could not save agenda: {e}")};cx.notify();});}).detach();
    }
    fn update_agenda_progress(&mut self, id: String, status: &'static str, cx: &mut Context<Self>) {
        if self.meeting_ui.progress_pending { return; }
        let Some(call) = self.meeting_ui.call.clone() else { return; };
        let port = self.port;
        self.meeting_ui.evaluation_guard.manual(&id);
        self.meeting_ui.progress_pending = true;
        self.agenda_message = crate::i18n::text("Guardando avance…").into();
        cx.notify();
        let target = call.clone();
        let task = cx.background_executor().spawn(async move { meeting_agenda::set_progress(port, &target, &id, status) });
        cx.spawn(async move |this, cx| {
            let reply = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.meeting_ui.call.as_deref() != Some(&call) { return; }
                this.meeting_ui.progress_pending = false;
                match reply {
                    Ok(snapshot) => {
                        this.meeting_review["workflow"] = snapshot["workflow"].clone();
                        this.agenda_message = crate::i18n::text("Avance manual guardado.").into();
                    }
                    Err(error) => this.agenda_message = crate::ui_format!("No se pudo guardar el avance. {error}","Could not save progress. {error}"),
                }
                cx.notify();
            });
        }).detach();
    }
    fn show_compact(&mut self, cx:&mut Context<Self>) {
        if let Some(handle)=cx.windows().into_iter().find(|w| self.compact_windows.contains(&w.window_id())) {
            let _=handle.update(cx, |_,window,_| window.activate_window());
        } else { self.compact_windows.clear(); self.open_compact(cx); }
    }
    fn toggle_global_hotkeys(&mut self,cx:&mut Context<Self>) {
        let enabled=self.hotkeys.is_none();
        self.hotkeys=None;
        if enabled { self.hotkeys=Some(global_hotkeys::Hotkeys::start(self.shortcut_alt)); }
        global_hotkeys::save(enabled,self.shortcut_alt);
        self.hotkeys_status=if enabled { crate::i18n::text("Registrando atajos globales…") } else { crate::i18n::text("Atajos globales desactivados.") }.into();
        cx.notify();
    }
    fn poll_global_hotkeys(&mut self,cx:&mut Context<Self>) {
        let events:Vec<_>=self.hotkeys.as_ref().map(|h|h.events.try_iter().collect()).unwrap_or_default();
        for event in events { match event {
            global_hotkeys::Event::Show => self.show_compact(cx),
            global_hotkeys::Event::Next => { self.advice_queue.next(); cx.notify(); },
            global_hotkeys::Event::Mark => { if self.meeting_review["callId"].as_str()!=self.meeting_ui.call.as_deref() { continue; } if let Some(id)=self.meeting_review["segments"].as_array().and_then(|s|s.last()).and_then(|s|s["id"].as_str()).map(str::to_owned) { self.bookmark_action(Some(id),cx); } else { self.hotkeys_status=crate::i18n::text("Aún no hay intervención para marcar.").into(); cx.notify(); } },
            global_hotkeys::Event::Ready => { self.hotkeys_status=crate::i18n::text("Atajos globales activos.").into(); cx.notify(); },
            global_hotkeys::Event::Failed => { self.hotkeys=None; global_hotkeys::save(false,self.shortcut_alt); self.hotkeys_status=crate::i18n::text("No se pudieron registrar; usa los controles locales.").into(); cx.notify(); },
        } }
    }    fn schedule_closing_reminder(&mut self, minutes: u64, cx: &mut Context<Self>) {
        let Some(call)=self.meeting_ui.call.clone() else { self.agenda_message=crate::i18n::text("Selecciona una reunión primero.").into(); cx.notify(); return; };
        self.reminder_call=Some(call.clone());
        self.reminder_token=self.reminder_token.wrapping_add(1);
        let token=self.reminder_token;
        self.reminder_message=crate::ui_format!("Cierre previsto en {minutes} minutos.","Meeting ends in {minutes} minutes.");
        cx.notify();
        cx.spawn(async move |this,cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(minutes.saturating_sub(5)*60)).await;
            let _=this.update(cx, |this,cx| {
                if this.reminder_token!=token || this.meeting_ui.call.as_deref()!=Some(&call) { return; }
                this.reminder_message=meeting_agenda::closing_message(&this.meeting_review);
                cx.notify();
            });
        }).detach();
    }    fn maybe_apply_agenda_report(&mut self, cx: &mut Context<Self>) {
        if !self.auto_report || self.meeting_ui.progress_pending { return; }
        let Some(call)=self.meeting_ui.call.as_deref() else { return; };
        let report=self.meeting_review["reviews"].as_array().and_then(|r|r.iter().rev().find(|r|
            r["status"]=="completed" && r["agendaVersion"]==self.meeting_review["agendaVersion"] && r["transcriptVersion"]==self.meeting_review["transcriptVersion"]));
        let Some(id)=report.and_then(|r|r["id"].as_str()).map(str::to_owned) else { return; };
        let key=format!("{call}\0{id}");
        if self.auto_applied_report.as_deref()==Some(&key) { return; }
        self.auto_applied_report=Some(key);
        self.apply_agenda_report(id,cx);
    }    fn apply_agenda_report(&mut self, report_id: String, cx: &mut Context<Self>) {
        if self.meeting_ui.progress_pending { return; }
        let Some(call)=self.meeting_ui.call.clone() else { return; };
        self.meeting_ui.progress_pending=true;
        let port=self.port; let target=call.clone();
        let task=cx.background_executor().spawn(async move {
            request(port,"POST",&format!("/meeting-review/{target}/apply-report-progress"),Some(json!({"reportId":report_id})))
        });
        cx.spawn(async move |this,cx| { let result=task.await; let _=this.update(cx,|this,cx| {
            if this.meeting_ui.call.as_deref()!=Some(&call) { return; }
            this.meeting_ui.progress_pending=false;
            match result { Ok(snapshot)=> { this.meeting_review["workflow"]=snapshot["workflow"].clone(); this.agenda_message=crate::i18n::text("Avance actualizado con evidencia del informe.").into(); }, Err(e)=>this.agenda_message=crate::ui_format!("No se pudo aplicar el informe: {e}","Could not apply report: {e}") }
            cx.notify();
        }); }).detach();
    }
    fn reactivate_agenda_progress(&mut self, id: String, cx: &mut Context<Self>) {
        if self.meeting_ui.progress_pending { return; }
        let Some(call) = self.meeting_ui.call.clone() else { return; };
        self.meeting_ui.progress_pending = true;
        self.agenda_message = crate::i18n::text("Reactivando evaluación…").into();
        let port=self.port; let target=call.clone(); let goal=id.clone();
        let task=cx.background_executor().spawn(async move { meeting_agenda::reactivate(port,&target,&goal) });
        cx.spawn(async move |this,cx| {
            let result=task.await;
            let _=this.update(cx,|this,cx| {
                if this.meeting_ui.call.as_deref()!=Some(&call) { return; }
                this.meeting_ui.progress_pending=false;
                match result {
                    Ok(snapshot)=> { this.meeting_ui.evaluation_guard.reactivate(&id); this.meeting_review["workflow"]=snapshot["workflow"].clone(); this.agenda_message=crate::i18n::text("Evaluación reactivada.").into(); }
                    Err(e)=>this.agenda_message=crate::ui_format!("No se pudo reactivar: {e}","Could not resume: {e}"),
                }
                cx.notify();
            });
        }).detach();
    }
    fn set_voice_language(&mut self,language:&'static str,cx:&mut Context<Self>) {
        self.update_voice(json!({"language":language}),cx);
    }
    fn update_voice(&mut self,changes:Value,cx:&mut Context<Self>) {
        self.settings_message=crate::i18n::text("Guardando voz…").into();cx.notify();
        let task=cx.background_executor().spawn(async move {voice_settings::update(&notice_root(),changes)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{this.settings_message=match result {Ok(v)=>{this.voice_realtime=v["mode"]=="realtime";this.voice_choice=v["voice"].as_str().unwrap_or("marin").into();this.voice_language=v["language"].as_str().unwrap_or("es").into();this.voice_speed=v["speed"].as_f64().unwrap_or(1.0);this.voice_personality=v["personality"].as_str().unwrap_or("").into();crate::i18n::text("Preferencias de voz guardadas para nuevas lecturas.").into()},Err(e)=>crate::ui_format!("No se pudo guardar voz: {e}","Could not save voice: {e}")};cx.notify();});}).detach();
    }
    fn pump_voice(&mut self, cx: &mut Context<Self>) {
        if self.voice_paused || self.voice_busy || !self.server_online { return; }
        if let Some(path) = self.voice_queue.pop_front() { self.start_notice_playback(path, cx); }
    }
    fn set_voice_mode(&mut self,mode:&'static str,voice:&'static str,cx:&mut Context<Self>) {
        if mode=="local" {self.voice_queue.clear();}
        self.update_voice(json!({"mode":mode,"voice":voice}),cx);
    }
    fn select_notice_provider(&mut self, provider:&'static str, cx:&mut Context<Self>) {
        self.notice_provider=provider.into();self.notice_catalog.clear();
        if provider=="codex" {self.notice_catalog=vec!["gpt-6-luna".into(),"gpt-6.1-terra".into()];self.settings_message=crate::i18n::text("Elige un modelo; su disponibilidad depende de tu cuenta.").into();cx.notify();return;}
        if !self.server_online {self.settings_message=crate::i18n::text("Servidor no disponible").into();cx.notify();return;}
        self.settings_message=crate::i18n::text("Consultando catálogo…").into();cx.notify();let port=self.port;
        let task=cx.background_executor().spawn(async move {request(port,"GET",&format!("/settings/catalog?provider={provider}"),None)});
        cx.spawn(async move |this,cx|{let result=task.await;let _=this.update(cx,|this,cx|{if this.notice_provider!=provider {return} match result {Ok(v)=>{this.notice_catalog=v["models"].as_array().map(|a|a.iter().filter_map(|v|v.as_str().map(str::to_owned)).take(100).collect()).unwrap_or_default();this.settings_message=if this.notice_catalog.is_empty(){crate::i18n::text("No hay modelos disponibles en el catálogo.").into()}else{crate::i18n::text("Elige el modelo para los avisos.").into()};},Err(e)=>this.settings_message=crate::ui_format!("No se pudo consultar el catálogo: {e}","Could not fetch catalog: {e}")};cx.notify();});}).detach();
    }
    fn select_notice_model(&mut self, provider:String, model:String, cx:&mut Context<Self>) {
        let saved_provider=provider.clone();
        let task=cx.background_executor().spawn(async move {
            let root=notice_root();
            std::fs::create_dir_all(&root).map_err(|e|e.to_string())?;
            let mut tmp=tempfile::NamedTempFile::new_in(&root).map_err(|e|e.to_string())?;
            serde_json::to_writer(tmp.as_file_mut(),&json!({"provider":saved_provider,"model":model})).map_err(|e|e.to_string())?;
            tmp.as_file().sync_all().map_err(|e|e.to_string())?;
            tmp.persist(root.join("config.json")).map_err(|e|e.to_string())?;
            Ok::<_,String>(model)
        });
        cx.spawn(async move |this,cx|{let r=task.await;let _=this.update(cx,|this,cx|{this.settings_message=match r {Ok(model)=>crate::ui_format!("Avisos: {provider} / {model}. Requiere actualizar y reiniciar el procesador de avisos.","Notifications: {provider} / {model}. Update and restart the notification processor."),Err(e)=>crate::ui_format!("No se pudo guardar: {e}","Could not save: {e}")};cx.notify();});}).detach();
    }
    fn save_setting(&mut self, field: &'static str, value: &'static str, cx: &mut Context<Self>) {
        if !self.server_online { self.settings_message=crate::i18n::text("Servidor no disponible").into(); cx.notify(); return; }
        let port=self.port; self.settings_message=crate::i18n::text("Guardando…").into(); cx.notify();
        let task=cx.background_executor().spawn(async move {request(port,"POST","/settings/models",Some(json!({"field":field,"value":value}))) });
        cx.spawn(async move |this,cx| { let result=task.await; let _=this.update(cx,|this,cx| {this.settings_message=match result {Ok(_)=>{this.models[field]["saved"]=json!(value);preferences::t("Cambios guardados. Reinicia para aplicarlos.","Changes saved. Restart to apply.").into()},Err(e)=>crate::ui_format!("No se pudo guardar: {e}","Could not save: {e}")};cx.notify();}); }).detach();
    }

    fn model_option(&self, field: &'static str, value: &'static str, label: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let setting = &self.models[field];
        let selected = setting["saved"].as_str().or_else(|| setting["active"].as_str()) == Some(value);
        choice(self.settings_scroll.button(label, cx), label, selected)
            .on_click(cx.listener(move |this, _, _, cx| this.save_setting(field, value, cx)))
            .child(label)
    }
}
impl Render for Demo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.floating.parked == Some(window.window_handle()) { return div().into_any_element(); }
        if self.compact_windows.contains(&window.window_handle().window_id()) { return self.compact_panel(window, cx); }
        #[cfg(target_os = "macos")]
        self.focus_native_capture_confirmation(window);
        let compact = window.viewport_size().width < px(820.);
        div().relative().size_full().bg(rgb(theme::CANVAS)).text_color(rgb(theme::TEXT)).font_family(theme::font(cx)).text_size(px(14.)).flex()
            .when(compact, |view| view.flex_col())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if (key.modifiers.platform || key.modifiers.control) && key.key=="k" {
                    this.navigate(Page::Search,window,cx);
                    cx.stop_propagation();
                    return;
                }
                match key.key.as_str() {
                    "tab" if !key.modifiers.control && !key.modifiers.alt && !key.modifiers.platform => {
                        if key.modifiers.shift { window.focus_prev(cx); } else { window.focus_next(cx); }
                        cx.stop_propagation();
                    }
                    "escape" if this.page == Page::Meetings && this.close_capture_picker(window, cx) => {
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(div().flex().flex_shrink_0().gap_1().bg(rgb(theme::RAIL)).border_color(rgb(theme::EDGE))
                .when(!compact,|d|d.border_r_1().child(theme::brand()))
                .child(button("open-compact").flex().items_center().gap_2().when(!compact, |d|d.mb_4().py_2()).hover(|s|s.bg(rgb(theme::HOVER))).child(theme::icon("\u{e8a7}")).aria_label(crate::i18n::text("Abrir copiloto flotante")).on_click(cx.listener(|this, _, _, cx| this.show_compact(cx))).child(crate::i18n::text("Copiloto flotante")))
                .when(compact, |nav| nav.flex_wrap().p_2())
                .when(!compact, |nav| nav.w(px(205.)).h_full().flex_col().p_3())
                .children([
                    ("nav-home", if i18n::english() {"Home"} else {"Inicio"}, Page::Home),
                    ("nav-search", if i18n::english() {"Search"} else {"Buscar"}, Page::Search),
                    ("nav-clients", if i18n::english() {"Clients"} else {"Clientes"}, Page::Clients),
                    ("nav-meetings", crate::i18n::text("Reuniones"), Page::Meetings),
                    ("nav-codex", crate::i18n::text("Sesiones de Codex"), Page::Codex),
                    ("nav-settings", crate::i18n::text("Configuración"), Page::Settings),
                ].into_iter().map(|(id, label, page)| {
                    let selected = self.page == page;
                    button(id).when(page == Page::Codex, |button| button.track_focus(&self.notice_anchor_focus)).aria_label(label).aria_selected(selected)
                        .flex().items_center().gap_2().when(!compact,|b|b.px_3().py_2()).when(compact,|b|b.px_2().py_1())
                        .bg(rgb(if selected {theme::SELECTED} else {theme::RAIL}))
                        .border_color(rgb(if selected {theme::SELECTED} else {theme::RAIL}))
                        .text_color(rgb(if selected {theme::TEXT} else {theme::MUTED}))
                        .hover(|style|style.bg(rgb(theme::CONTROL)))
                        .child(theme::icon(match page { Page::Home=>"home",Page::Search=>"search",Page::Clients=>"clients",Page::Meetings=>"\u{e787}",Page::Codex=>"\u{e8bd}",Page::Settings=>"\u{e713}" }).when(selected, |d|d.text_color(rgb(theme::HINT))))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(page,window,cx);
                            this.notice_detail_open = false;
                            cx.notify();
                        })).child(label)
                }))
                .when(!compact,|nav|nav.child(div().flex_1())
                    .child(div().flex().items_center().gap_2().px_3().py_2().text_sm().text_color(rgb(theme::MUTED))
                        .child(div().size(px(7.)).rounded_full().bg(rgb(if self.server_online {theme::OK} else {theme::WARNING})))
                        .child(match (self.server_online,i18n::english()) {
                            (true,false)=>"Servidor local activo",(true,true)=>"Local server online",
                            (false,false)=>"Sin conexión local",(false,true)=>"Local server offline",
                        })))
                .child(div().flex().items_center().gap_1().when(!compact,|d|d.mt_2().border_t_1().border_color(rgb(theme::EDGE)).pt_3().child(theme::icon("\u{e774}").mr_2().text_color(rgb(theme::MUTED)))).children([("ui-en","EN",true),("ui-es","ES",false)].into_iter().map(|(id,label,en)| {
                    let selected = i18n::english() == en;
                    button(id).debug_selector(move || id.into()).aria_label(if en {"English"} else {"Español"}).aria_selected(selected).px_3().bg(rgb(if selected {theme::SELECTED}else{theme::RAIL})).text_color(rgb(if selected{theme::TEXT}else{theme::MUTED})).border_color(rgb(if selected{theme::ACCENT}else{theme::EDGE}))
                        .on_click(cx.listener(move |this,_,_,cx| {
                            if let Err(e) = i18n::select(en) {
                                this.settings_message = format!("{}: {e}", if en {"Could not save language"} else {"No se pudo guardar el idioma"});
                                this.page = Page::Settings;
                            }
                            cx.notify();
                            cx.refresh_windows();
                        })).child(label)
                }))))
            .child(div().flex_1().min_w_0().min_h_0().p_2().when(!compact,|v|v.p_6()).flex().flex_col().gap_2()
            .when(self.page != Page::Meetings && self.capture_ui.busy(), |view| view.child(self.capture_bar(cx)))
            .when(self.page != Page::Meetings && self.live_transcription.busy(), |view| view.child(self.live_transcription_bar(cx)))
            .when(self.voice_busy && self.notice_playback.active.is_none(),|view|view.child(button("stop-current-voice").aria_label(crate::i18n::text("Detener voz actual")).on_click(cx.listener(|this,_,_,cx|this.stop_voice(cx))).child(crate::i18n::text("■ Detener voz actual"))))
            .when(matches!(self.page,Page::Home|Page::Search|Page::Clients), |view|view.child(self.workspace_view(window,cx)))
            .when(self.page==Page::Codex, |view| view.child(self.session_workspace(compact, cx)))
            .when(self.page==Page::Settings, |view| view.child(self.preferences_view(window,cx)))
            .when(self.page == Page::Meetings, |view| view.child(self.meeting_workspace(window, cx))))
            .when(!cfg!(windows) && self.notice_playback.visible(), |root| root.child(self.notice_playback_popup(compact, window.viewport_size().height, cx))).into_any_element()
    }
}
fn package_dir() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    #[cfg(target_os = "macos")]
    if dir.join("../Resources/bundle.json").is_file() { return Some(dir); }
    dir.join("bundle.json").is_file().then_some(dir)
}
fn pilot_profile() -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    if std::env::var_os("GPUI_EVAL_PROFILE").is_none() {
        return std::env::home_dir().expect("macOS home directory unavailable")
            .join("Library/Application Support/Nexus Echo/v2");
    }
    std::env::var_os("GPUI_EVAL_PROFILE").map(std::path::PathBuf::from)
        .or_else(|| package_dir().map(|dir| std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or(dir).join("NexusEcho").join("v2")))
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("pilot-profile"))
}

fn notice_root() -> std::path::PathBuf {
    if package_dir().is_some() || std::env::var_os("GPUI_EVAL_PROFILE").is_some() { pilot_profile().join("data").join("codex-notices") }
    else { std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/codex-notices") }
}

#[cfg(any(test, target_os="macos"))]
    fn fixture_demo(cx: &mut Context<Demo>) -> Demo {
        let (_, sse_events) = supervisor::events::channel();
        Demo {
            tray:Default::default(), prefs:Default::default(), hotkeys: None, hotkeys_status: String::new(), reminder_call: None, reminder_token: 0, reminder_message: String::new(), shortcut_alt: global_hotkeys::load_alternate(), auto_report: false, auto_applied_report: None, floating: Default::default(), compact_pinned: false, advice_queue: Default::default(), compact_windows: Default::default(), capture_ui: CaptureUi::new(cx), meeting_ui: MeetingUi::new(cx), live_transcription: LiveTranscription::new(cx), meeting_support: Value::Null, session_ui: SessionUi::default(), settings_scroll: ScrollButtons::default(), models_scroll: ScrollButtons::default(), notice_detail_open: false, notice_back_focus: cx.focus_handle().tab_stop(true), notice_anchor_focus: cx.focus_handle().tab_stop(true),
            page: Page::Meetings, notices: Vec::new(), selected_session: None, notices_status: String::new(), notice_worker_status:String::new(), notice_worker:None, voice_status: String::new(), voice_busy: false, notice_playback: Default::default(), voice_cancel:Default::default(), voice_paused:false, notices_paused:false, notice_starting:false, voice_realtime:false, voice_choice:"marin".into(), voice_language:"es".into(), voice_speed:1.0, voice_personality:String::new(), meeting_review:Value::Null, agenda_choices:Vec::new(), agenda_message:String::new(), agenda_draft:None,  credential_key:String::new(), voice_seen:None, voice_queue:Default::default(), microphones: Vec::new(), microphone_id: None, model_status: String::new(), models: Value::Null, notice_provider:String::new(), notice_catalog:Vec::new(), settings_message: String::new(), port: 0, server_online: false, sse_port: std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0)), sse_events,
            sse_status: String::new(), state_snapshot: String::new(), status: String::new(), capture_status: String::new(), server: None,
            capture: supervisor::CaptureClient::new(std::env::temp_dir().join("gpui-interaction-test")),
            selection: WindowSelection { windows: Vec::new(), selected: None, open: false },
        }
    }

#[cfg(target_os="macos")]
mod panel_check;
fn main() {
    #[cfg(target_os="macos")]
    if std::env::args().any(|v|v=="--check-panel") {
        assert!(std::env::var_os("GPUI_EVAL_PROFILE").is_some());
        panel_check::run();
        return;
    }

    #[cfg(target_os = "macos")]
    if std::env::args().any(|arg| arg == "--check-memory") {
        if std::env::var_os("GPUI_EVAL_PROFILE").is_none() { std::process::exit(1); }
        match client_memory::run("clients",None,None) {
            Ok(v) if v.is_array() => println!("NEXUS_MEMORY_READY"),
            _ => { eprintln!("Node 24 / SQLite unavailable"); std::process::exit(1) }
        }
        return;
    }
    #[cfg(target_os = "macos")]
    if std::env::args().any(|arg| arg == "--check-text") {
        application().run(|cx| {
            if !dock_icon::install(true) {
                eprintln!("macOS no pudo aplicar el icono de Nexus Echo.");
                std::process::exit(1);
            }
            println!("NEXUS_DOCK_ICON_READY");
            if !tray::check(){std::process::exit(1)}
            println!("NEXUS_TRAY_READY");
            let text = cx.text_system();
            // GPUI's NoopTextSystem still computes layout, but has no installed fonts.
            let id = text.resolve_font(&gpui::font(theme::font(cx)));
            if text.all_font_names().is_empty() || "Nexus áñ¿".chars().any(|ch| {
                !text.advance(id, px(14.), ch).is_ok_and(|size| size.width > px(0.))
            }) {
                eprintln!("No se pudo cargar la tipografía de macOS. Comprueba font-kit.");
                std::process::exit(1);
            }
            println!("NEXUS_TEXT_READY");
            cx.quit();
        });
        return;
    }
    i18n::load();
    let port = std::env::var("GPUI_EVAL_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);

    if std::env::args().any(|v| v == "--self-test") {
        match test_flow(port) { Ok(s) => { println!("{s}"); return; }, Err(e) => { eprintln!("{e}"); std::process::exit(1); } }
    }
    if std::env::args().any(|v| v == "--verify") {
        match verify_flow(port) { Ok(s) => { println!("{s}"); return; }, Err(e) => { eprintln!("{e}"); std::process::exit(1); } }
    }
    let status = if port == 0 { crate::i18n::text("Iniciando servidor aislado…").into() } else { crate::i18n::text("Servidor externo configurado para prueba").into() };
    let application=application();
    application.on_reopen(tray::reopen);
    application.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        if !dock_icon::install(false) {
            eprintln!("No se pudo aplicar el icono del Dock. Se usará el icono del paquete.");
        }
        cx.on_window_closed(|cx, _| { if cx.windows().iter().all(|window| window.downcast::<Demo>().is_none()) { cx.quit(); } }).detach();
        let bounds = Bounds::centered(None, size(px(1120.), px(760.)), cx);
        let start_hidden = tray::start_hidden();
        cx.open_window(WindowOptions { show: !start_hidden, focus: !start_hidden, window_bounds: Some(WindowBounds::Windowed(bounds)), window_min_size: Some(size(px(420.), px(400.))),
            titlebar: Some(gpui::TitlebarOptions { title: Some("Nexus Echo".into()), ..Default::default() }), ..Default::default() },
                        move |window, cx| cx.new(|cx| {
                #[cfg(target_os="macos")]
                cx.spawn(async move|this,cx|{
                    loop {
                        if this.update(cx,|this:&mut Demo,cx|this.sync_web_if_needed(cx)).is_err(){break}
                        cx.background_executor().timer(Duration::from_secs(900)).await;
                    }
                }).detach();
                let notice_task=cx.background_executor().spawn(async move {
                    let root=notice_root();
                    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                    let exe=package_dir().unwrap_or_else(||root.join("bin")).join(if cfg!(windows) {"codex-notices.exe"} else {"codex-notices"});
                    supervisor::NoticeWorker::launch(&exe,&root)
                });
                cx.spawn(async move |this,cx|{let result=notice_task.await;let _=this.update(cx,|this:&mut Demo,cx|{this.notice_starting=false;match result {Ok(worker)=>{this.notice_worker=Some(worker);this.notice_worker_status=crate::i18n::text("Procesador activo · solo avisos nuevos").into()},Err(e)=>{this.notices_paused=true;this.notice_worker_status=e}};cx.notify();});}).detach();
                if port == 0 {
                    let task = cx.background_executor().spawn(async move {
                        let base = package_dir().unwrap_or_else(||std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")));
                        let exe = if cfg!(target_os = "macos") && package_dir().is_some() {
                            base.join("pilot")
                        } else {
                            base.join("server-bin").join(if cfg!(windows) { "pilot.exe" } else { "pilot" })
                        };
                        let root = pilot_profile();
                        let server = supervisor::server::Server::launch(&exe, &root)?;
                        request(server.port, "GET", "/state", None)?;
                        Ok::<_, String>(server)
                    });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        let _ = this.update(cx, |this: &mut Demo, cx| {
                            match result {
                                Ok(server) => { this.port = server.port; this.server_online = true; this.server = Some(server); this.refresh_workspace(cx); this.status = crate::i18n::text("Servidor aislado conectado").into(); }
                                Err(e) => this.status = crate::ui_format!("Servidor no disponible: {e}","Server unavailable: {e}"),
                            }
                            cx.notify();
                        });
                    }).detach();
                }
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                        if this.update(cx, |this, cx| { this.sse_port.store(this.port, std::sync::atomic::Ordering::Relaxed); while let Ok(event) = this.sse_events.try_recv() { match event { supervisor::events::Update::Online(online) => this.sse_status = if online { crate::i18n::text("Eventos conectados").into() } else { crate::i18n::text("Eventos desconectados; intentando reconectar").into() }, supervisor::events::Update::Snapshot(state) => { this.state_snapshot = crate::ui_format!("Contexto actual: {}","Current context: {}", state["context"].as_str().unwrap_or("")); if state["callId"].as_str() == this.meeting_ui.call.as_deref() { this.meeting_support = state["support"].clone(); } }, } cx.notify(); } while let Ok(event) = this.capture.events.try_recv() { this.update_capture(event, cx); cx.notify(); } if this.capture_ui.phase == supervisor::CapturePhase::Recording { cx.notify(); } this.maybe_apply_agenda_report(cx); this.poll_global_hotkeys(cx); this.tray_tick(cx); }).is_err() { break; }
                    }
                }).detach();
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        let port = match this.update(cx, |this, _| this.port) { Ok(port) => port, Err(_) => break };
                        if port == 0 { continue; }
                        let check = cx.background_executor().spawn(async move { request(port, "GET", "/state", None).is_ok() });
                        let online = check.await;
                        if this.update(cx, |this, cx| {
                            if this.server_online != online {
                                this.server_online = online;
                                if online { this.refresh_workspace(cx); }
                                this.status = if online { crate::i18n::text("Servidor reconectado; estado actualizado").into() } else { crate::i18n::text("Servidor desconectado; funciones de reunión no disponibles").into() };
                                cx.notify();
                            }
                        }).is_err() { break; }
                    }
                }).detach();
                cx.spawn(async move |this, cx| {
                    loop {
                        let port = match this.update(cx, |this, _| this.port) { Ok(p) => p, Err(_) => break };
                        let job = cx.background_executor().spawn(async move {
                            let root = notice_root();
                            let notices = read_codex_notices(&root);
                            let audio = completed_voice_notices(&root);
                            let review = if port == 0 {None} else {Some(request(port,"GET","/meeting-review/current",None))};
                            let voice = std::fs::read(root.join("voice.json")).ok().and_then(|v|serde_json::from_slice::<Value>(&v).ok()).and_then(|v|v["voice"].as_str().map(str::to_owned)).unwrap_or_else(||"marin".into());
                            let prefs=std::fs::read(root.join("voice.json")).ok().and_then(|v|serde_json::from_slice::<Value>(&v).ok()).unwrap_or(Value::Null);
                            let language=prefs["language"].as_str().unwrap_or("es").to_owned(); let speed=prefs["speed"].as_f64().unwrap_or(1.0); let personality=prefs["personality"].as_str().unwrap_or("").to_owned();
                            let models = if port == 0 { Err(crate::i18n::text("Servidor no disponible").to_owned()) } else { request(port,"GET","/settings/models",None) };
                            (notices, models, audio, voice, language, speed, personality, review, if port==0 { None } else { request(port, "GET", "/native-transcription/status", None).ok() })
                        });
                        let (notices, models, (voice_enabled, audio), voice, language, speed, personality, review, native_status)=job.await;
                        if this.update(cx, |this,cx| {
                            this.voice_realtime=voice_enabled; this.voice_choice=voice; this.voice_language=language;this.voice_speed=speed;this.voice_personality=personality;
                            this.live_transcription.update_readiness(native_status);
                            match review {
                                Some(Ok(snapshot)) => {
                                    this.meeting_ui.fetch_error = None;
                                    if this.meeting_ui.call.as_deref().is_some_and(|call| snapshot["callId"].as_str() != Some(call)) {
                                        this.stop_live_transcription(cx);
                                        this.meeting_support = Value::Null;
                                    }
                                    if !this.meeting_ui.progress_pending { this.accept_meeting_snapshot(snapshot); this.restore_client(cx); }
                                }
                                Some(Err(_)) => this.meeting_ui.fetch_error = Some(crate::i18n::text("No se pudo actualizar la reunión. Reintentando…").into()),
                                None => {}
                            }
                            if let Some(seen)=&mut this.voice_seen {for path in &audio {if seen.insert(path.clone()) && !this.voice_paused && this.voice_queue.len()<30 {this.voice_queue.push_back(path.clone());}}} else {this.voice_seen=Some(audio.into_iter().collect());}
                            this.pump_voice(cx);
                            if this.notice_worker.as_mut().is_some_and(|w|!w.running()) {this.notice_worker=None;this.notices_paused=true;this.notice_worker_status=crate::i18n::text("El procesador de avisos se detuvo").into();}
                            match notices { Ok(items) => { this.notices_status = if items.is_empty() { crate::i18n::text("No hay avisos en la cola local.").into() } else { crate::ui_format!("{} grupos de avisos locales","{} local notification groups",items.len()) }; if this.selected_session.as_ref().is_none_or(|id|!items.iter().any(|g|&g.session==id)) {this.selected_session=items.first().map(|g|g.session.clone());} this.notices=items; }, Err(e) => {this.notices.clear(); this.notices_status=crate::ui_format!("No se pudieron leer los avisos: {e}","Could not read notifications: {e}");} }
                            this.model_status = match models { Ok(v) => { this.models=v; String::new() }, Err(_) => preferences::t("No se pudieron cargar los ajustes.", "Could not load settings.").into() };
                            cx.notify();
                        }).is_err() {break;}
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                    }
                }).detach();
                let directory = pilot_profile().join("recordings");
                let sse_port = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(port));
                let (sse_tx, sse_events) = supervisor::events::channel();
                supervisor::events::watch(sse_port.clone(), sse_tx);
                Demo { tray:tray::Tray::install(window,cx), prefs:Default::default(), hotkeys: global_hotkeys::load(), hotkeys_status: String::new(), reminder_call: None, reminder_token: 0, reminder_message: String::new(), shortcut_alt: global_hotkeys::load_alternate(), auto_report: false, auto_applied_report: None, floating: Default::default(), compact_pinned: false, advice_queue: Default::default(), compact_windows: Default::default(), capture_ui: CaptureUi::new(cx), meeting_ui: MeetingUi::new(cx), live_transcription: LiveTranscription::new(cx), meeting_support: Value::Null, session_ui: SessionUi::default(), settings_scroll: ScrollButtons::default(), models_scroll: ScrollButtons::default(), notice_detail_open: false, notice_back_focus: cx.focus_handle().tab_stop(true), notice_anchor_focus: cx.focus_handle().tab_stop(true), page: Page::Home, notices: Vec::new(), selected_session: None, notices_status: crate::i18n::text("Cargando avisos…").into(), notice_worker_status:crate::i18n::text("Iniciando procesador…").into(), notice_worker:None, voice_status: String::new(), voice_busy: false, notice_playback: Default::default(), voice_cancel:Default::default(), voice_paused:false, notices_paused:false, notice_starting:true, voice_realtime:false, voice_choice:"marin".into(), voice_language:"es".into(), voice_speed:1.0, voice_personality:String::new(), meeting_review:Value::Null, agenda_choices:Vec::new(), agenda_message:String::new(), agenda_draft:None,  credential_key:String::new(), voice_seen:None, voice_queue:Default::default(), microphones: Vec::new(), microphone_id: None, model_status: crate::i18n::text("Cargando configuración…").into(), models: Value::Null, notice_provider:String::new(), notice_catalog:Vec::new(), settings_message: String::new(), port, server_online: false, sse_port, sse_events, sse_status: crate::i18n::text("Conectando eventos…").into(), state_snapshot: crate::i18n::text("Esperando estado…").into(), status, capture_status: crate::i18n::text("Captura inactiva").into(), server: None, capture: supervisor::CaptureClient::new(directory), selection: WindowSelection::default() }
            }))
            .detach_and_log_err(cx);
        if !start_hidden { cx.activate(true); }
    });
}










#[cfg(test)]
mod selection_tests {
    use super::{WindowSelection, read_codex_notices};
    use serde_json::json;
    #[test]
    fn selection_requires_fresh_explicit_choice_and_preserves_identity() {
        let a = json!({"hwnd":42,"pid":7,"thread_id":8,"process_created":"123","class":"Test","title":"Ventana"});
        let mut state = WindowSelection::default();
        assert!(state.selected().is_err());
        state.refresh(); state.set_windows(vec![a.clone()]);
        assert!(state.selected().is_err());
        state.choose(0);
        assert_eq!(state.selected().unwrap(), &a);
        state.refresh();
        assert!(state.selected().is_err());
        state.set_windows(vec![a]);
        assert!(state.selected().is_err());
        state.choose(99);
        assert!(state.selected().is_err());
    }
    #[test]
    fn local_notices_show_summary_and_unconfirmed_permission() {
        let root=std::env::temp_dir().join(format!("gpui-notice-test-{}",std::process::id()));
        std::fs::create_dir_all(root.join("notices")).unwrap();
        std::fs::create_dir_all(root.join("pending")).unwrap();
        std::fs::write(root.join("notices/one.json"),r#"{"event":{"event":"Stop","session_id":"sesion-1"},"summary":"Resumen de prueba"}"#).unwrap();
        std::fs::write(root.join("pending/two.json"),r#"{"event":"PermissionRequest","session_id":"sesion-2","description":"Revisar acceso"}"#).unwrap();
        let notices=read_codex_notices(&root).unwrap();
        assert!(notices.iter().any(|s|s.session=="sesion-1" && s.items.iter().any(|v|v.body.contains("Resumen de prueba"))));
        assert!(notices.iter().any(|s|s.session=="sesion-2" && s.items.iter().any(|v|v.kind.contains("estado no confirmado") && v.body.contains("Revisar acceso"))));
        std::fs::remove_file(root.join("notices/one.json")).unwrap();
        std::fs::remove_file(root.join("pending/two.json")).unwrap();
        std::fs::remove_dir(root.join("notices")).unwrap();
        std::fs::remove_dir(root.join("pending")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn settings_request_posts_expected_json_to_loopback() {
        use std::io::{Read,Write};
        let listener=std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST,0)).unwrap();
        let port=listener.local_addr().unwrap().port();
        let thread=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
            let mut bytes=Vec::new(); let mut buf=[0u8;1024];
            loop { let n=stream.read(&mut buf).unwrap(); if n==0 {break} bytes.extend_from_slice(&buf[..n]); if bytes.ends_with(b"\"codex\"}") {break} }
            let text=String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("POST /settings/models HTTP/1.1"));
            assert!(text.contains("\"field\":\"brain\"")); assert!(text.contains("\"value\":\"codex\""));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}").unwrap();
        });
        assert_eq!(super::request(port,"POST","/settings/models",Some(json!({"field":"brain","value":"codex"}))).unwrap()["ok"],true);
        thread.join().unwrap();
    }
}



#[cfg(test)]
mod gpui_interaction_tests {
    use super::*;
    use gpui::TestAppContext;
    #[test]
    fn cancelled_audio_does_not_start_player() {
        let cancel=std::sync::atomic::AtomicBool::new(true);
        assert_eq!(super::play_wav_file(std::path::Path::new("not-present.wav"),&cancel).unwrap(),"Voz detenida");
    }
    #[cfg(windows)]
    #[test]
    fn cancellation_terminates_an_owned_audio_process() {
        use std::os::windows::process::CommandExt;
        let child=std::process::Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","Start-Sleep -Seconds 10"]).creation_flags(0x08000000).spawn().unwrap();
        let cancelled=std::sync::atomic::AtomicBool::new(true);
        let start=std::time::Instant::now();
        assert_eq!(super::wait_for_audio(child,&cancelled).unwrap(),"Voz detenida");
        assert!(start.elapsed()<std::time::Duration::from_secs(3));
    }
    pub(super) use super::fixture_demo;
    #[test]
    fn home_opens_preparation_on_compact_and_desktop_layouts() {
        for width in [420.,1120.] {
            let mut app=TestAppContext::single();
            let (view,cx)=app.add_window_view(|_,cx| {
                let mut demo=fixture_demo(cx);
                demo.page=Page::Home;
                demo
            });
            cx.simulate_resize(size(px(width),px(760.)));
            cx.update(|window,app|window.draw(app).clear(app));
            let button=cx.debug_bounds("start-prep").unwrap();
            assert!(button.right()<=px(width) && button.bottom()<=px(760.));
            cx.simulate_click(button.center(),gpui::Modifiers::none());
            cx.update(|_,app|assert!(view.read(app).page==Page::Meetings));
        }
    }

    #[test]
    fn preparation_templates_preview_and_discard_without_saving() {
        let mut app=TestAppContext::single();
        let (view, cx)=app.add_window_view(|_,cx| fixture_demo(cx));
        for (i,purpose) in ["descubrimiento","seguimiento","propuesta"].into_iter().enumerate() {
            let width=if i==1 {420.} else {1120.};
            cx.simulate_resize(size(px(width),px(760.)));
            cx.update(|window,app| window.draw(app).clear(app));
            let row=cx.debug_bounds(["template-0","template-1","template-2"][i]).expect("template visible");
            assert!(row.right() <= px(width));
            cx.simulate_click(row.center(),gpui::Modifiers::none());
            cx.update(|window,app| {
                let demo=view.read(app);
                let draft=demo.agenda_draft.as_ref().expect("preview");
                assert_eq!(draft["purpose"],purpose);
                assert_ne!(draft["context"],draft["client"]);
                assert_eq!(draft["objectives"].as_array().unwrap().len(),3);
                assert!(demo.meeting_review.is_null());
                window.draw(app).clear(app);
            });
            let cancel=cx.debug_bounds("discard-draft").expect("discard visible");
            cx.simulate_click(cancel.center(),gpui::Modifiers::none());
            cx.update(|_,app| assert!(view.read(app).agenda_draft.is_none()));
        }
    }

    #[test]
    fn compact_window_opens_navigates_and_closes_without_stopping_capture() {
        let mut app=TestAppContext::single();
        let (view, main)=app.add_window_view(|_,cx| fixture_demo(cx));
        main.update(|_,app| view.update(app,|state,cx| {
            state.update_capture(supervisor::CaptureUpdate::Phase(supervisor::CapturePhase::Recording,"Grabación confirmada".into()),cx);
            state.open_compact(cx);
            state.show_compact(cx);
        }));
        main.run_until_parked();
        let compact=main.update(|_,app| app.windows().into_iter().find(|w|view.read(app).compact_windows.contains(&w.window_id())).expect("compact window opened"));
        let mut panel=gpui::VisualTestContext::from_window(compact,&main.cx);
        main.update(|_,app| view.update(app,|state,cx| state.show_compact(cx)));
        main.run_until_parked();
        main.update(|_,app| assert_eq!(view.read(app).compact_windows.len(),1));
        panel.simulate_resize(size(px(360.),px(300.)));
        panel.update(|window,app| {window.draw(app).clear(app);});
        let stop=panel.debug_bounds("stop").expect("stop is visible");
        assert!(stop.bottom()<=px(300.) && stop.right()<=px(360.));
        panel.update(|window,app| { view.read(app).capture_ui.stop_focus.clone().focus(window,app); window.draw(app).clear(app); });
        panel.simulate_keystrokes("tab");
        panel.update(|window,app| { assert!(window.focused(app).is_some()); assert!(!view.read(app).capture_ui.stop_focus.is_focused(window)); window.draw(app).clear(app); });
        assert!(panel.debug_bounds("float-tip").is_some());
        for selector in ["compact-hide","compact-hide","float-tab-1","float-tab-2","float-tab-3","float-tab-0"] {
            let masked=panel.debug_bounds("masked").is_some();
            if masked {
                main.update(|_,app| view.update(app,|state,cx|{
                    state.accept_meeting_snapshot(json!({"callId":"private","transcriptVersion":1,"segments":[{"id":"turn","speaker":"Cliente","text":"Está muy caro."}],"agenda":{"objectives":[{"id":"long","text":"Objetivo ".repeat(100)}]}}));
                    cx.notify();
                }));
                panel.update(|window,app|window.draw(app).clear(app));
                assert!(panel.debug_bounds("float-tip").is_none());
            }
            let target=panel.debug_bounds(selector).expect("visible floating control");
            assert!(target.right()<=px(360.) && target.bottom()<=px(300.));
            panel.simulate_click(target.center(),gpui::Modifiers::none());
            panel.run_until_parked();
            panel.update(|window,app|window.draw(app).clear(app));
            assert!(panel.debug_bounds("stop").is_some());
            if selector=="compact-hide" {
                assert_eq!(panel.debug_bounds("masked").is_some(),!masked);
                assert_eq!(panel.debug_bounds("float-tip").is_some(),masked);
            } else {
                assert_eq!(panel.debug_bounds("float-tip").is_some(),selector=="float-tab-0");
            }
        }
        for (w,h) in [(300.,300.),(360.,540.),(900.,750.)] {
            panel.simulate_resize(size(px(w),px(h)));
            panel.update(|window,app|window.draw(app).clear(app));
            for id in ["compact-hide","compact-close","stop","float-tab-0","pause-tips"]{
                let b=panel.debug_bounds(id).expect(id);
                assert!(b.right()<=px(w)&&b.bottom()<=px(h),"{id} {w} {b:?}");
            }
        }
        let close=panel.debug_bounds("compact-close").expect("close is visible");
        assert!(close.bottom()<=px(300.));
        panel.simulate_click(close.center(),gpui::Modifiers::none());
        main.run_until_parked();
        main.update(|_,app| {
            let state=view.read(app);
            assert!(state.compact_windows.is_empty());
            assert!(matches!(state.capture_ui.phase,supervisor::CapturePhase::Recording));
            assert!(matches!(state.meeting_ui.stage,meeting_ui::Stage::Live));
        });
    }
    #[test]
    fn compact_capture_supports_keyboard_selection_and_keeps_stop_visible() {
        let mut app = TestAppContext::single();
        #[cfg(not(target_os = "macos"))]
        let (view, cx) = {
            let window = json!({"hwnd":42,"pid":7,"thread_id":8,"process_created":"123","class":"Test","title":"Fuente controlada"});
            let (view, cx) = app.add_window_view(|_, cx| {
                let mut state = fixture_demo(cx);
                state.selection.refresh();
                state.selection.set_windows(vec![window.clone()]);
                state
            });
            cx.simulate_resize(size(px(420.), px(400.)));
            assert!(cx.debug_bounds("start").is_none());
            cx.update(|native, app| { view.read(app).capture_ui.cancel_focus.clone().focus(native, app); });
            cx.update(|native, app| { native.draw(app).clear(app); });
            cx.simulate_keystrokes("escape");
            cx.update(|native, app| { let state = view.read(app); assert!(state.selection.selected().is_err()); assert!(state.selection.windows.is_empty()); assert_eq!(state.capture_status, "Selección cancelada"); assert!(state.capture_ui.selector_focus.is_focused(native)); });
            cx.update(|_, app| view.update(app, |state, cx| { state.selection.refresh(); state.selection.set_windows(vec![window.clone()]); cx.notify(); }));
            cx.update(|native, app| { view.read(app).capture_ui.cancel_focus.clone().focus(native, app); });
            for key in ["tab", "tab", "space"] {
                cx.update(|native, app| { native.draw(app).clear(app); });
                cx.simulate_keystrokes(key);
            }
            cx.update(|native, app| {
                let keystroke = gpui::Keystroke::parse_with_os("space", app.platform_info().os).unwrap();
                native.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), app);
            });
            cx.update(|_, app| assert_eq!(view.read(app).selection.selected().unwrap(), &window));
            assert!(cx.debug_bounds("start").is_some());
            cx.update(|native, app| assert!(view.read(app).capture_ui.start_focus.is_focused(native)));
            (view, cx)
        };
        #[cfg(target_os = "macos")]
        let (view, cx) = {
            let (view, cx) = app.add_window_view(|_, cx| fixture_demo(cx));
            cx.simulate_resize(size(px(420.), px(400.)));
            assert!(cx.debug_bounds("native-capture-start").is_none());
            cx.update(|_, app| view.update(app, |state, cx| {
                state.update_capture(supervisor::CaptureUpdate::Phase(
                    supervisor::CapturePhase::Selected, "Ventana elegida".into()), cx);
                cx.notify();
            }));
            cx.update(|window, app| window.draw(app).clear(app));
            cx.update(|window, app| window.simulate_next_frame(app));
            cx.run_until_parked();
            let start = cx.debug_bounds("native-capture-start").expect("confirmación visible");
            assert!(start.right() <= px(420.) && start.bottom() <= px(400.));
            cx.update(|window, app| assert!(view.read(app).capture_ui.start_focus.is_focused(window)));
            (view, cx)
        };
        cx.update(|_, app| view.update(app, |state, cx| {
            state.page = Page::Settings;
            state.update_capture(supervisor::CaptureUpdate::Phase(supervisor::CapturePhase::Recording, "Grabación confirmada".into()), cx);
            assert_eq!(state.meeting_ui.stage, meeting_ui::Stage::Live);
            cx.notify();
        }));
        let stop = cx.debug_bounds("stop").expect("stop remains visible in Settings");
        assert!(stop.right() <= px(420.) && stop.bottom() <= px(400.));
        cx.update(|_, app| view.update(app, |state, cx| {
            state.update_capture(supervisor::CaptureUpdate::Phase(supervisor::CapturePhase::Idle, "Grabación detenida".into()), cx);
            assert_eq!(state.meeting_ui.stage, meeting_ui::Stage::Review);
            cx.notify();
        }));
        assert!(cx.debug_bounds("stop").is_none());
    }
}





#[test]
#[ignore = "requires a release server and isolated GPUI_EVAL_PROFILE"]
fn isolated_server_restart() {
    assert!(std::env::var_os("GPUI_EVAL_PROFILE").is_some());
    let profile = tempfile::tempdir().unwrap();
    let exe = std::env::var_os("NEXUS_TEST_SERVER").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rust/app/target/release").join(if cfg!(windows) { "pilot.exe" } else { "pilot" }));
    {
        let server = supervisor::server::Server::launch(&exe, profile.path()).unwrap();
        test_flow(server.port).unwrap();
    }
    let server = supervisor::server::Server::launch(&exe, profile.path()).unwrap();
    verify_flow(server.port).unwrap();
    let result=request(server.port,"POST","/meeting-review/workspace",Some(json!({"query":"avances"}))).unwrap();
    assert!(result[0]["matches"][0]["text"].as_str().unwrap().contains("avances"));
}





















#[cfg(test)]
mod language_switch_tests {
    use super::*;
    #[test]
    fn switches_live_and_keeps_meeting_data() {
        // Run the global preference in a dedicated process with a disposable profile.
        if std::env::var_os("MC_LANGUAGE_TEST_CHILD").is_none() {
            let dir=tempfile::tempdir().unwrap();
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .env("MC_LANGUAGE_TEST_CHILD","1").env("GPUI_EVAL_PROFILE",dir.path())
                .args(["--exact","language_switch_tests::switches_live_and_keeps_meeting_data","--nocapture"])
                .status().unwrap();
            assert!(result.success()); return;
        }
        let mut app=gpui::TestAppContext::single();
        let (view,main)=app.add_window_view(|_,cx| gpui_interaction_tests::fixture_demo(cx));
        main.update(|_,app|view.update(app,|state,_| state.meeting_review=json!({"callId":"Reuniones"})));
        for (id,expected) in [("ui-en","Meetings"),("ui-es","Reuniones")] {
            main.update(|window,app| { window.draw(app).clear(app); });
            let rect=main.debug_bounds(id).expect("language button");
            main.simulate_click(rect.center(),gpui::Modifiers::none());
            main.run_until_parked();
            assert_eq!(i18n::text("Reuniones"),expected);
            i18n::load();
            assert_eq!(i18n::text("Reuniones"),expected);
            main.update(|_,app| assert_eq!(view.read(app).meeting_review["callId"],"Reuniones"));
        }
    }
}
