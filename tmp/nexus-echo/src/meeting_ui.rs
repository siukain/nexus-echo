use crate::theme;
use super::{
    Demo, Page,
    capture_ui::{button, choice},
    request,
};
use gpui::{Context, ElementId, FocusHandle, FontWeight, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};

mod timeline;
mod connections;
mod web_calendar;
mod clients;
mod workspace;
mod sales;
pub(crate) use sales::signal_title;
mod coach;
mod followup;
mod drafts;
mod readiness;
use workspace::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Stage {
    #[default]
    Prepare,
    Live,
    Review,
}

impl Stage {
    const ALL: [(Self, &str, &str); 3] = [
        (Self::Prepare, "prepare-meeting", "Preparar"),
        (Self::Live, "live-meeting", "En reunión"),
        (Self::Review, "review-meeting", "Revisar"),
    ];

    fn from_snapshot(snapshot: &Value) -> Self {
        match snapshot["workflow"]["phase"].as_str() {
            Some("live") => Self::Live,
            Some("review") => Self::Review,
            _ => Self::Prepare,
        }
    }
}

pub(super) struct MeetingUi {
    web:web_calendar::Web,
    readiness:readiness::Readiness,
    coach:coach::Coach,
    followup:followup::FollowUp,
    draft_focus:FocusHandle,
    workspace: workspace::Workspace,
    pub stage: Stage,
    pub review_focus: FocusHandle,
    pub call: Option<String>,
    focus_after_stop: bool,
    progress_open: Option<String>,
    transcript_count: usize,
    transcript_draft: Option<String>,
    transcript_query: String,
    transcript_bookmark: Option<String>,
    bookmark_open: bool,
    playback_link: Option<String>,
    playback_candidate: Option<String>,
    playback_child: Option<std::process::Child>,
    playback_playlist: Option<tempfile::NamedTempFile>,
    playback_generation: u64,
    playback_follow: bool,
    playback_current: Option<String>,
    review_message: String,
    review_confirmation: Option<String>,
    checking_review_provider: bool,
    review_pending: bool,
    importing: bool,
    pub progress_pending: bool,
    pub evaluation_guard: crate::meeting_agenda::EvaluationGuard,
    pub fetch_error: Option<String>,
    evidence_open: Option<String>,
    sources: connections::Sources,
    memory_clients: Vec<Value>,
    memory_facts: Vec<Value>,
    memory_message: String,
    memory_busy: bool,
    memory_linked: bool,
    memory_loaded: bool,
    client_name: Option<String>,
    memory_unlink_confirmation: bool,
    memory_name_draft: Option<String>,
    name_focus:FocusHandle,
    memory_evidence_draft: Option<(String, String)>,
}

impl Drop for MeetingUi {
    fn drop(&mut self) {
        if let Some(mut child) = self.playback_child.take() { let _ = child.kill(); let _ = child.wait(); }
    }
}

impl MeetingUi {
    pub fn new(cx: &Context<Demo>) -> Self {
        Self {
            web:Default::default(),
            readiness:Default::default(),
            coach:Default::default(),
            followup:Default::default(),
            draft_focus:cx.focus_handle().tab_stop(true),
            workspace: workspace::Workspace::new(cx),
            stage: Stage::Prepare,
            review_focus: cx.focus_handle().tab_stop(true),
            call: None,
            focus_after_stop: false,
            progress_open: None,
            transcript_count: 2,
            transcript_draft: None,
            transcript_query: String::new(),
            transcript_bookmark: None,
            bookmark_open: false,
            playback_link: None,
            playback_candidate: None,
            playback_child: None,
            playback_playlist: None,
            playback_generation: 0,
            playback_follow: true,
            playback_current: None,
            review_message: String::new(),
            review_confirmation: None,
            checking_review_provider: false,
            review_pending: false,
            importing: false,
            progress_pending: false,
            evaluation_guard: Default::default(),
            fetch_error: None,
            evidence_open: None,
            sources: Default::default(),
            memory_clients: Vec::new(),
            memory_facts: Vec::new(),
            memory_message: String::new(),
            memory_busy: false,
            memory_linked: false,
            memory_loaded: false,
            client_name: None,
            memory_unlink_confirmation: false,
            memory_name_draft: None,
            name_focus:cx.focus_handle().tab_stop(true),
            memory_evidence_draft: None,
        }
    }

    pub fn set_stage(&mut self, stage: Stage) {
        if self.stage != stage {
            self.stage = stage;
            if stage != Stage::Review {
                self.review_confirmation = None;
            }
            self.progress_open = None;
            self.transcript_count = if stage == Stage::Review { 12 } else { 2 };
        }
    }

    pub fn capture_ended(&mut self, review_focus: bool) {
        self.set_stage(Stage::Review);
        self.focus_after_stop = review_focus;
    }

    pub fn observe(&mut self, snapshot: &Value, capturing: bool) {
        let Some(id) = snapshot["callId"].as_str() else {
            return;
        };
        if self.call.as_deref() == Some(id) {
            return;
        }
        self.call = Some(id.to_owned());
        self.coach=Default::default();
        self.sources = Default::default();
        self.transcript_draft = None;
        self.transcript_query.clear();
        self.transcript_bookmark = None;
        self.bookmark_open = false;
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.playback_current = None;
        self.playback_link = None;
        self.playback_candidate = None;
        if let Some(mut child) = self.playback_child.take() { let _ = child.kill(); let _ = child.wait(); }
        self.review_message.clear();
        self.review_confirmation = None;
        self.checking_review_provider = false;
        self.review_pending = false;
        self.importing = false;
        self.progress_pending = false;
        self.evaluation_guard = Default::default();
        self.evidence_open = None;
        self.memory_clients.clear();
        self.memory_facts.clear();
        self.memory_message.clear();
        self.memory_busy = false;
        self.memory_linked = false;
        self.memory_loaded = false;
        self.client_name = None;
        self.memory_unlink_confirmation = false;
        self.memory_name_draft = None;
        self.memory_evidence_draft = None;
        if !capturing {
            self.set_stage(Stage::from_snapshot(snapshot));
        }
    }
}

fn timestamp_ms(value: &Value) -> Option<u64> {
    if let Some(integer) = value.as_u64() { return Some(integer); }
    let number = value.as_f64()?;
    if number.is_finite() && number >= 0.0 && number <= 9_007_199_254_740_991.0 && number.fract() == 0.0 { Some(number as u64) } else { None }
}

fn entries(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn order_transcript(segments: &mut Value) {
    if let Some(segments) = segments.as_array_mut() {
        segments.sort_by(|a, b| match (a["ts"].as_f64(), b["ts"].as_f64()) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
    }
}

#[cfg(test)]
mod transcript_order_tests {
    use super::*;

    #[test]
    fn groups_imports_in_original_order_and_compares_audio_capture_times() {
        let mut segments = json!([
            {"text":"imported first"},
            {"text":"mic later", "ts":20},
            {"text":"imported second"},
            {"text":"remote earlier", "ts":10},
        ]);
        order_transcript(&mut segments);
        let lines = entries(&segments)
            .iter()
            .map(|segment| segment["text"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            lines,
            [
                "imported first",
                "imported second",
                "remote earlier",
                "mic later"
            ]
        );
    }
}

fn text<'a>(value: &'a Value, fallback: &'a str) -> &'a str {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(fallback)
}

fn heading(title: &str) -> gpui::Div {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.to_owned())
}

fn secondary(value: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_sm()
        .text_color(rgb(theme::MUTED))
        .whitespace_normal()
        .child(value.into())
}

fn panel() -> gpui::Div { theme::card() }

fn progress_label(progress: &str) -> &'static str {
    match progress {
        "done" => crate::i18n::text("Tratado por mí"),
        "partial" => crate::i18n::text("En conversación"),
        _ => crate::i18n::text("Por cubrir"),
    }
}

fn review_label(status: &Value) -> &'static str {
    match status.as_str() {
        Some("cumplido") => crate::i18n::text("Cumplido"),
        Some("parcial") => crate::i18n::text("Parcial"),
        Some("no_observado") => crate::i18n::text("No observado"),
        Some("no_evaluable") => crate::i18n::text("No evaluable"),
        _ => crate::i18n::text("Sin evaluación"),
    }
}

fn provider_label(id: &str) -> &str {
    match id {
        "codex" => "Codex",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "cli" => "Claude",
        "ollama" => "Ollama",
        _ => id,
    }
}

fn current_report(snapshot: &Value) -> Option<&Value> {
    entries(&snapshot["reviews"])
        .iter()
        .rev()
        .find(|review| {
            review["status"] == "completed"
                && review["stale"] == false
                && review["report"].is_object()
        })
        .map(|review| &review["report"])
}

// Show only literal statements with an explicit decision cue. Keep the speaker
// and the full quote visible so the reader can check the interpretation.
fn decision_quote(segment:&Value)->Option<Value> {
    let quote=segment["text"].as_str()?.trim();
    let phrase=quote.to_lowercase();
    if phrase.contains(['?', '¿']) || !["decidimos ","acordamos ","se acordó ","se decidió ","we decided ","we agreed "]
        .iter().any(|cue|phrase.starts_with(cue)) {return None;}
    Some(json!({"quote":quote,"speaker":segment["speaker"],"segmentId":segment["id"]}))
}

fn review_markdown(report: &Value) -> String {
    let mut out = crate::ui_format!("# Revisión\n\n{}\n\n## Propuestas por validar\n\n","# Review\n\n{}\n\n## Proposals to verify\n\n", text(&report["summary"], crate::i18n::text("Sin resumen")));
    for item in entries(&report["commitments"]) {
        out.push_str(&crate::ui_format!("- {} — {} — Por validar\n","- {} — {} — To verify\n", text(&item["action"], crate::i18n::text("Propuesta")), workspace::owner_date(item)));
        for source in entries(&item["evidence"]) {
            out.push_str(&crate::ui_format!("  - Fuente: {} · {} · segmento {}\n","  - Source: {} · {} · segment {}\n", text(&source["speaker"], crate::i18n::text("Hablante desconocido")), text(&source["quote"], ""), text(&source["segmentId"], crate::i18n::text("sin identificador"))));
        }
    }
    out.push_str(crate::i18n::text("\n## Pendientes\n\n"));
    for pending in entries(&report["unknowns"]).iter().filter_map(Value::as_str) { out.push_str(&format!("- {pending}\n")); }
    out
}

#[cfg(test)]
mod s09_tests {
    use super::*;
    #[test]
    fn decision_cues_keep_quotes_and_skip_questions() {
        assert!(decision_quote(&json!({"text":"¿Acordamos esto?"})).is_none());
        assert!(decision_quote(&json!({"text":"No se decidió nada"})).is_none());
        assert_eq!(decision_quote(&json!({"text":"Acordamos el viernes","speaker":"Ana"})).unwrap()["speaker"],"Ana");
    }
    #[test]
    fn timestamp_requires_a_real_integral_clock() {
        assert_eq!(timestamp_ms(&json!(1797356070304.0)), Some(1797356070304));
        assert_eq!(timestamp_ms(&json!("1797356070304")), None);
        assert_eq!(timestamp_ms(&json!(1.5)), None);
        assert_eq!(timestamp_ms(&Value::Null), None);
    }
    #[test]
    fn proposal_retains_evidence_without_inventing_acceptance() {
        let report = json!({"commitments":[{"action":"Entregar antes de enero", "owner":null,"date":null,"evidence":[{"speaker":"Cliente","quote":"Necesitamos entregar antes de enero","segmentId":"s1"}]}]});
        let markdown = review_markdown(&report);
        assert!(markdown.contains("Por validar"));
        assert!(markdown.contains("Necesitamos entregar antes de enero"));
        assert!(markdown.contains("segmento s1"));
        assert!(!markdown.contains("confirmado"));
    }
}

fn citation(value: &Value) -> gpui::Div {
    div()
        .border_l_2()
        .border_color(rgb(theme::EDGE))
        .pl_2()
        .whitespace_normal()
        .child(format!("«{}»", text(&value["quote"], "")))
        .child(secondary(text(&value["speaker"], crate::i18n::text("Hablante desconocido"))))
}

impl Demo {
    fn export_review_markdown(&mut self, cx: &mut Context<Self>) {
        let Some(report) = current_report(&self.meeting_review) else { return; };
        self.export_document(review_markdown(report), "revision.md", cx);
    }
    fn export_document(&mut self, content: String, name: &'static str, cx: &mut Context<Self>) {
        let directory = std::env::current_dir().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&directory, Some(name));
        cx.spawn(async move |this, cx| {
            let selected = picker.await;
            let outcome = match selected {
                Ok(Ok(Some(path))) => {
                    use std::io::Write;
                    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                        Ok(mut file) => match file.write_all(content.as_bytes()).and_then(|_| file.sync_all()) {
                            Ok(()) => crate::ui_format!("Resumen exportado: {}","Summary exported: {}", path.display()),
                            Err(error) => { drop(file); let _ = std::fs::remove_file(&path); crate::ui_format!("No se pudo exportar: {error}","Could not export: {error}") }
                        },
                        Err(error) => crate::ui_format!("No se pudo crear el archivo (elige un nombre nuevo): {error}","Could not create file. Choose a new name: {error}")
                    }
                },
                Ok(Ok(None)) => crate::i18n::text("Exportación cancelada; no se modificó ningún archivo.").into(),
                Ok(Err(error)) => crate::ui_format!("No se pudo elegir destino: {error}","Could not select destination: {error}"),
                Err(error) => crate::ui_format!("No se pudo abrir el selector: {error}","Could not open picker: {error}"),
            };
            let _ = this.update(cx, |this, cx| { this.meeting_ui.review_message = outcome; cx.notify(); });
        }).detach();
    }
    fn save_memory_evidence(&mut self, cx: &mut Context<Self>) {
        if self.meeting_ui.memory_busy { return; }
        let (Some(call), Some((id, text))) = (self.meeting_ui.call.clone(), self.meeting_ui.memory_evidence_draft.take()) else { return; };
        if !entries(&self.meeting_review["segments"]).iter().any(|s| s["id"].as_str()==Some(id.as_str()) && s["text"].as_str()==Some(text.as_str())) { self.meeting_ui.review_message = crate::i18n::text("La intervención cambió; vuelve a elegirla.").into(); cx.notify(); return; }
        self.meeting_ui.memory_busy = true;
        let target = call.clone();
        let task = cx.background_executor().spawn(async move { crate::client_memory::save(&target, &id, &text) });
        cx.spawn(async move |this, cx| { let result = task.await; let _ = this.update(cx, |this, cx| {
            if this.meeting_ui.call.as_deref() != Some(call.as_str()) { return; }
            this.meeting_ui.memory_busy = false;
            this.meeting_ui.review_message = match result { Ok(_) => crate::i18n::text("Antecedente validado guardado localmente.").into(), Err(e) => crate::ui_format!("No se guardó el antecedente: {e}","Could not save note: {e}") }; cx.notify();
        }); }).detach(); cx.notify();
    }
    fn play_transcript_segment(&mut self, timestamp: u64, cx: &mut Context<Self>) {
        let Some(id) = self.meeting_ui.playback_link.clone() else { return; };
        if self.capture_ui.latest.as_ref().map(|item| item.id.as_str()) != Some(id.as_str()) { self.meeting_ui.review_message = crate::i18n::text("La grabación cambió; vuelve a vincularla.").into(); cx.notify(); return; }
        let dir = crate::pilot_profile().join("recordings").join(&id);
        let mp4 = dir.with_extension("mp4");
        let script = crate::package_dir().unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))).join("review-player.ps1");
        let target = dir.clone(); let video = mp4.clone(); let script_check = script.clone();
        let call = self.meeting_ui.call.clone();
        self.meeting_ui.playback_generation = self.meeting_ui.playback_generation.wrapping_add(1);
        let generation = self.meeting_ui.playback_generation;
        let task = cx.background_executor().spawn(async move { script_check.is_file() && crate::verified_export::verify(&target, &video) });
        cx.spawn(async move |this, cx| { let valid = task.await; let _ = this.update(cx, |this, cx| {
            if this.meeting_ui.playback_generation != generation || this.meeting_ui.call != call || this.meeting_ui.playback_link.as_deref() != Some(id.as_str()) { return; }
            if valid && this.start_review_wpf(&dir, &mp4, &script, timestamp, generation, cx) { return; }
            this.play_segment_fallback(&dir, timestamp, cx);
        }); }).detach();
    }
    fn start_review_wpf(&mut self, dir: &std::path::Path, mp4: &std::path::Path, script: &std::path::Path, timestamp: u64, generation: u64, cx: &mut Context<Self>) -> bool {
        use std::io::{BufRead, BufReader};
        let Some(anchors) = timeline::verified_segments(dir) else { return false; };
        let Some(offset) = timeline::media_at_epoch(&anchors, timestamp) else { return false; };
        let mut command = std::process::Command::new("powershell.exe");
        command.args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"]).arg(script).arg("-VideoPath").arg(mp4).arg("-Language").arg(if crate::i18n::english() {"en"} else {"es"}).arg("-StartMs").arg(offset.to_string()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
        let Ok(mut child) = command.spawn() else { return false; };
        let Some(stdout) = child.stdout.take() else { let _ = child.kill(); return false; };
        if let Some(mut previous) = self.meeting_ui.playback_child.take() { let _ = previous.kill(); let _ = previous.wait(); }
        self.meeting_ui.playback_child = Some(child);
        self.meeting_ui.playback_follow = true;
        let (tx, rx) = std::sync::mpsc::channel::<Result<u64, ()>>();
        let fallback_dir = dir.to_path_buf();
        std::thread::spawn(move || { for line in BufReader::new(stdout).lines().map_while(Result::ok) { if line.trim() == "ERROR" { let _ = tx.send(Err(())); break; } else if let Ok(ms) = line.trim().parse() { if tx.send(Ok(ms)).is_err() { break; } } } });
        cx.spawn(async move |this, cx| {
            let mut saw_clock = false;
            let mut attempts = 0u32;
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let mut latest = None; let mut disconnected = false; let mut failed = false; loop { match rx.try_recv() { Ok(Ok(value)) => latest = Some(value), Ok(Err(())) => failed = true, Err(std::sync::mpsc::TryRecvError::Empty) => break, Err(std::sync::mpsc::TryRecvError::Disconnected) => { disconnected = true; break; } } }
                if latest.is_some() { saw_clock = true; } else if !saw_clock { attempts += 1; }
                let result = this.update(cx, |this, cx| {
                    if this.meeting_ui.playback_generation != generation { return false; }
                    if failed || (!saw_clock && (disconnected || attempts >= 48)) { this.play_segment_fallback(&fallback_dir, timestamp, cx); return false; }
                    if let Some(ms) = latest {
                        let epoch = timeline::epoch_window_at_media(&anchors, ms);
                        let current = epoch.and_then(|(start, epoch)| entries(&this.meeting_review["segments"]).iter().filter_map(|segment| Some((timestamp_ms(&segment["ts"] )?, segment["id"].as_str()?))).filter(|(ts,_)| *ts >= start && *ts <= epoch).max_by_key(|(ts,_)| *ts).map(|(_, id)| id.to_owned()));
                        this.meeting_ui.playback_current = current; cx.notify();
                    }
                    !disconnected
                });
                if !matches!(result, Ok(true)) { break; }
            }
        }).detach();
        self.meeting_ui.review_message = crate::i18n::text("Reproductor sincronizado abierto. Usa sus controles para pausar y buscar.").into(); cx.notify(); true
    }
    fn play_segment_fallback(&mut self, dir: &std::path::Path, timestamp: u64, cx: &mut Context<Self>) {
        let Some((paths, offset)) = timeline::verified_segments(dir).and_then(|segments| timeline::playlist(&segments, timestamp)) else { self.meeting_ui.review_message = crate::i18n::text("No hay un ancla verificable para esta intervención.").into(); cx.notify(); return; };
        if let Some(mut child) = self.meeting_ui.playback_child.take() { let _ = child.kill(); let _ = child.wait(); }
        use std::io::Write;
        let playlist = (|| -> std::io::Result<tempfile::NamedTempFile> {
            let mut file = tempfile::NamedTempFile::new_in(&dir)?;
            writeln!(file, "ffconcat version 1.0")?;
            for (path, duration) in paths { let name = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| std::io::Error::other(crate::i18n::text("Nombre de segmento inválido")))?; writeln!(file, "file '{name}'\nduration {:.3}", duration as f64 / 1000.0)?; }
            file.flush()?; Ok(file)
        })();
        let playlist = match playlist { Ok(file) => file, Err(error) => { self.meeting_ui.review_message = crate::ui_format!("No se pudo preparar la reproducción: {error}","Could not prepare playback: {error}"); cx.notify(); return; } };
        let mut command = std::process::Command::new("ffplay");
        command.arg("-autoexit").arg("-ss").arg(format!("{:.3}", offset as f64 / 1000.0)).args(["-f", "concat", "-safe", "1"]).current_dir(&dir).arg(playlist.path().file_name().unwrap_or_default());
        #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
        match command.spawn() { Ok(child) => { self.meeting_ui.playback_child = Some(child); self.meeting_ui.playback_playlist = Some(playlist); self.meeting_ui.review_message = crate::i18n::text("Reproduciendo desde el segmento verificado. Usa espacio en el reproductor para pausar o reanudar.").into(); }, Err(error) => self.meeting_ui.review_message = crate::ui_format!("No se pudo abrir ffplay: {error}","Could not open ffplay: {error}") }
        cx.notify();
    }
    pub(super) fn bookmark_action(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(call) = self.meeting_ui.call.clone() else { return; };
        let target = call.clone(); let saving = id.is_some();
        let task = cx.background_executor().spawn(async move { crate::client_memory::edit(if saving { "bookmarkSet" } else { "bookmarkGet" }, &target, id.as_deref(), None) });
        cx.spawn(async move |this, cx| { let result = task.await; let _ = this.update(cx, |this, cx| {
            if this.meeting_ui.call.as_deref() != Some(call.as_str()) { return; }
            match result {
                Ok(value) if !saving => { this.meeting_ui.transcript_bookmark = value["segment_id"].as_str().map(str::to_owned); this.meeting_ui.bookmark_open = true; this.meeting_ui.review_message = if this.meeting_ui.transcript_bookmark.is_some() {crate::i18n::text("Marcador recuperado; se mostrará si la intervención sigue disponible.")} else {crate::i18n::text("No hay marcador guardado para esta reunión.")}.into(); },
                Ok(_) => this.meeting_ui.review_message = crate::i18n::text("Marcador guardado localmente.").into(),
                Err(error) => this.meeting_ui.review_message = crate::ui_format!("No se pudo acceder al marcador: {error}","Could not access bookmark: {error}"),
            }
            cx.notify();
        }); }).detach();
    }
    fn edit_memory(&mut self, action: &'static str, id: Option<String>, value: Option<String>, cx: &mut Context<Self>) {
        if self.meeting_ui.memory_busy { return; }
        let Some(call) = self.meeting_ui.call.clone() else { return; };
        self.meeting_ui.memory_busy = true;
        let target = call.clone();
        let task = cx.background_executor().spawn(async move { crate::client_memory::edit(action, &target, id.as_deref(), value.as_deref()) });
        cx.spawn(async move |this, cx| { let result = task.await; let _ = this.update(cx, |this, cx| {
            if this.meeting_ui.call.as_deref() != Some(call.as_str()) { return; }
            this.meeting_ui.memory_busy = false;
            match result { Ok(value) => { if action == "unlink" { this.meeting_ui.memory_linked=false; this.meeting_ui.client_name=None; } this.meeting_ui.memory_facts = value.as_array().cloned().unwrap_or_default(); this.meeting_ui.memory_message = crate::i18n::text("Memoria actualizada localmente.").into(); }, Err(_) => this.meeting_ui.memory_message = tr("No se pudo actualizar la ficha. Vuelve a intentarlo.","Could not update the client. Try again.").into() }
            cx.notify();
        }); }).detach(); cx.notify();
    }
    pub(super) fn restore_client(&mut self, cx: &mut Context<Self>) {
        let Some(call) = self.meeting_ui.call.clone() else { return };
        if self.meeting_ui.memory_loaded || self.meeting_ui.memory_busy { return; }
        self.meeting_ui.memory_loaded = true;
        self.meeting_ui.memory_busy = true;
        let target = call.clone();
        let task = cx.background_executor().spawn(async move {
            crate::client_memory::run("linked",Some(&target),None)
        });
        cx.spawn(async move |this,cx| {
            let result=task.await;
            let _=this.update(cx, |this,cx| {
                if this.meeting_ui.call.as_ref() != Some(&call) { return; }
                let state=&mut this.meeting_ui;
                state.memory_busy=false;
                match result {
                    Ok(v) => {
                        state.client_name=v["client"]["name"].as_str().map(str::to_owned);
                        state.memory_linked=state.client_name.is_some();
                        state.memory_facts=entries(&v["facts"]).to_vec();
                    }
                    Err(_) => state.memory_message=tr("No pudimos abrir tus clientes. Reintenta en unos segundos.","Could not open clients. Try again shortly.").into(),
                }
                cx.notify();
            });
        }).detach();
    }

    fn memory_action(&mut self, client: Option<String>, cx: &mut Context<Self>) {
        if self.meeting_ui.memory_busy { return; }
        let Some(call) = self.meeting_ui.call.clone() else { self.meeting_ui.memory_message = crate::i18n::text("Abre una reunión antes de elegir cliente.").into(); cx.notify(); return; };
        self.meeting_ui.memory_busy = true;
        self.meeting_ui.memory_evidence_draft = None;
        self.meeting_ui.memory_message = crate::i18n::text("Consultando memoria local…").into();
        let selected = client.is_some();
        let name = self.meeting_ui.memory_clients.iter()
            .find(|v|v["id"].as_str()==client.as_deref())
            .and_then(|v|v["name"].as_str()).map(str::to_owned);
        let target = call.clone();
        let task = cx.background_executor().spawn(async move {
            crate::client_memory::run(if selected {"prepare"} else {"clients"}, Some(&target), client.as_deref())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.meeting_ui.call.as_deref() != Some(call.as_str()) { return; }
                this.meeting_ui.memory_busy = false;
                match result {
                    Ok(value) if selected => {
                        this.meeting_ui.memory_linked = true;
                        this.meeting_ui.client_name = name;
                        this.meeting_ui.memory_unlink_confirmation = false;
                        this.meeting_ui.memory_facts = value.as_array().cloned().unwrap_or_default();
                        this.meeting_ui.memory_clients.clear();
                        this.meeting_ui.memory_message = tr("Cliente vinculado a esta reunión.","Client linked to this meeting.").into();
                    }
                    Ok(value) => {
                        this.meeting_ui.memory_clients = value.as_array().cloned().unwrap_or_default();
                        this.meeting_ui.memory_message = if this.meeting_ui.memory_clients.is_empty() {tr("Aún no hay clientes. Crea el primero con Nuevo cliente.","No clients yet. Choose New client to add one.")} else {tr("Elige el cliente de esta reunión.","Choose a client for this meeting.")}.into();
                    }
                    Err(_) => this.meeting_ui.memory_message = tr("No se pudieron cargar los clientes. Vuelve a intentarlo.","Could not load clients. Try again.").into(),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    pub(super) fn show_meeting_stage(&mut self, stage: Stage) {
        if self.meeting_ui.stage != stage {
            self.capture_ui
                .buttons
                .scroll
                .set_offset(Default::default());
            self.meeting_ui.set_stage(stage);
        }
    }

    pub(super) fn accept_meeting_snapshot(&mut self, mut snapshot: Value) {
        if snapshot["callId"] == self.meeting_review["callId"]
            && snapshot["transcriptVersion"].as_u64()
                < self.meeting_review["transcriptVersion"].as_u64()
        {
            for key in [
                "segments",
                "coverage",
                "transcriptVersion",
                "captureGaps",
                "reviews",
            ] {
                snapshot[key] = self.meeting_review[key].clone();
            }
        } else if snapshot["callId"] == self.meeting_review["callId"]
            && snapshot["transcriptVersion"] == self.meeting_review["transcriptVersion"]
            && self.meeting_review["segments"].is_array()
        {
            snapshot["segments"] = self.meeting_review["segments"].take();
        } else {
            order_transcript(&mut snapshot["segments"]);
        }
        if snapshot["callId"] != self.meeting_review["callId"] {
            self.capture_ui.speech_status.clear();
            self.capture_ui.interruption.clear();
            self.meeting_ui.workspace.focus_live=false;
        }
        let previous = self.meeting_ui.stage;
        self.meeting_ui
            .observe(&snapshot, self.capture_ui.in_call());
        if previous != self.meeting_ui.stage {
            self.capture_ui
                .buttons
                .scroll
                .set_offset(Default::default());
        }
        if ["callId","agendaVersion","transcriptVersion"].iter().any(|key|snapshot[*key]!=self.meeting_review[*key])
            || drafts::revision(&snapshot)!=drafts::revision(&self.meeting_review)
            || current_report(&snapshot)!=current_report(&self.meeting_review) {
            self.meeting_ui.review_confirmation=None;
            self.meeting_ui.followup.reset();
            if !cfg!(test) {
                let f=&mut self.meeting_ui.followup;
                f.edits=f.store.load(&crate::pilot_profile(),&snapshot);
            }
        }
        self.meeting_review = snapshot;
        self.advice_queue.sync_review(self.meeting_ui.call.as_deref(), &self.meeting_review);
    }

    fn prepare_review_consent(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.meeting_review["providerId"]
            .as_str()
            .filter(|id| !id.is_empty())
        {
            self.meeting_ui.review_confirmation = Some(id.to_owned());
            cx.notify();
            return;
        }
        let Some(call) = self.meeting_ui.call.clone() else {
            return;
        };
        if self.meeting_ui.checking_review_provider {
            return;
        }
        self.meeting_ui.checking_review_provider = true;
        let port = self.port;
        let task = cx
            .background_executor()
            .spawn(async move { request(port, "GET", "/brain", None) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.meeting_ui.call.as_deref() != Some(&call) {
                    return;
                }
                this.meeting_ui.checking_review_provider = false;
                if this.meeting_ui.stage == Stage::Review {
                    match result.ok().and_then(|value| {
                        value["current"]
                            .as_str()
                            .filter(|id| !id.is_empty())
                            .map(str::to_owned)
                    }) {
                        Some(id) => this.meeting_ui.review_confirmation = Some(id),
                        None => {
                            this.meeting_ui.review_message =
                                crate::i18n::text("No se pudo identificar el proveedor de revisión.").into()
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn request_meeting_review(&mut self, cx: &mut Context<Self>) {
        if self.meeting_ui.review_pending
            || self.meeting_ui.importing
            || self.capture_ui.in_call()
            || self.live_transcription.busy()
        {
            return;
        }
        let Some(call) = self.meeting_ui.call.clone() else {
            return;
        };
        let Some(provider) = self.meeting_ui.review_confirmation.take() else {
            return;
        };
        if self.meeting_review["providerId"]
            .as_str()
            .is_some_and(|id| id != provider)
        {
            self.meeting_ui.review_message =
                crate::i18n::text("El proveedor cambió. Confirma nuevamente la revisión.").into();
            cx.notify();
            return;
        }
        self.meeting_ui.review_pending = true;
        self.meeting_ui.review_message = crate::i18n::text("Solicitando revisión…").into();
        let port = self.port;
        let endpoint = format!("/meeting-review/{call}/reviews");
        let consent = json!({"callId":call,"consent":true,"provider":provider,
            "agendaVersion":self.meeting_review["agendaVersion"],"transcriptVersion":self.meeting_review["transcriptVersion"]});
        let task = cx
            .background_executor()
            .spawn(async move { request(port, "POST", &endpoint, Some(consent)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.meeting_ui.call.as_deref() != Some(&call) {
                    return;
                }
                this.meeting_ui.review_pending = false;
                match result {
                    Ok(review) => {
                        this.meeting_ui.review_message.clear();
                        if let Some(reviews) = this.meeting_review["reviews"].as_array_mut()
                            && !reviews.iter().any(|row| row["id"] == review["id"])
                        {
                            reviews.push(review);
                        }
                    }
                    Err(error) => {
                        this.meeting_ui.review_message =
                            crate::ui_format!("No se pudo solicitar la revisión. {error}","Could not request review. {error}")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn import_meeting_transcript(&mut self, cx: &mut Context<Self>) {
        if self.meeting_ui.importing || self.capture_ui.in_call() || self.live_transcription.busy()
        {
            return;
        }
        let (Some(call), Some(draft)) = (
            self.meeting_ui.call.clone(),
            self.meeting_ui.transcript_draft.clone(),
        ) else {
            return;
        };
        self.meeting_ui.importing = true;
        let port = self.port;
        let endpoint = format!("/meeting-review/{call}/transcript-import");
        let task = cx.background_executor().spawn(async move {
            request(port, "POST", &endpoint, Some(json!({"text": draft, "coverage": crate::i18n::text("Transcripción importada · cobertura no confirmada.")})))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.meeting_ui.call.as_deref() != Some(&call) {
                    return;
                }
                this.meeting_ui.importing = false;
                match result {
                    Ok(snapshot) => {
                        this.meeting_ui.transcript_draft = None;
                        this.meeting_ui.review_message = crate::i18n::text("Transcripción importada.").into();
                        this.accept_meeting_snapshot(snapshot);
                    }
                    Err(error) => {
                        this.meeting_ui.review_message =
                            crate::ui_format!("No se pudo importar la transcripción. {error}","Could not import transcript. {error}")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn meeting_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let stage = self.meeting_ui.stage;
        if std::mem::take(&mut self.meeting_ui.focus_after_stop) && self.page == Page::Meetings {
            let focus = self.meeting_ui.review_focus.clone();
            window.on_next_frame(move |window, cx| focus.focus(window, cx));
        }
        let wide = window.viewport_size().width >= px(960.);
        let agenda = &self.meeting_review["agenda"];
        let client = if self.meeting_review.is_null() {
            crate::i18n::text("Reunión actual")
        } else {
            text(&agenda["client"], match (stage,crate::i18n::english()) {
                (Stage::Prepare,true) => "Prepare meeting", (Stage::Prepare,false) => "Preparar reunión",
                (Stage::Live,true) => "Live meeting", (Stage::Live,false) => "Reunión en vivo",
                (Stage::Review,true) => "Meeting review", (Stage::Review,false) => "Revisión de reunión",
            })
        };
        let purpose = match agenda["purpose"].as_str() {
            Some("seguimiento") => crate::i18n::text("Seguimiento"),
            Some("propuesta") => crate::i18n::text("Propuesta"),
            Some("descubrimiento") => crate::i18n::text("Descubrimiento"),
            _ => crate::i18n::text("Reuniones"),
        };
        let client=if client.eq_ignore_ascii_case(purpose) || matches!(client,"Descubrimiento"|"Seguimiento"|"Propuesta"|"Discovery"|"Follow-up"|"Proposal"){
            self.meeting_ui.client_name.as_deref().unwrap_or(tr("Reunión actual","Current meeting"))
        }else{client};
        let capture_bar = self.capture_bar(cx);
        let scroll = &self.capture_ui.buttons;
        let painter = match stage {
            Stage::Prepare => self.prepare_stage(wide, cx).into_any_element(),
            Stage::Live => self.live_stage(wide, cx).into_any_element(),
            Stage::Review => self.review_stage(wide, self.meeting_ui.draft_focus.is_focused(window), cx).into_any_element(),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex_shrink_0()
                    .px_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().items_center().justify_between().gap_3()
                        .child(div().flex_1().min_w_0().flex().flex_col().gap_1()
                            .child(secondary(purpose).text_sm().text_color(rgb(theme::HINT)))
                            .child(div().text_size(px(if wide {29.} else {23.})).font_weight(FontWeight::SEMIBOLD)
                                .truncate().child(client.to_owned())))
                        .when(wide && stage==Stage::Prepare, |d| d.child(theme::signal()))
                        .when(window.viewport_size().width < px(820.), |d| d.child(secondary(
                            match (self.server_online,crate::i18n::english()) {
                                (true,false)=>"Conectado", (true,true)=>"Online",
                                (false,false)=>"Sin conexión", (false,true)=>"Offline",
                            }).text_color(rgb(if self.server_online {theme::OK} else {theme::WARNING})))))
                    .when_some(
                        agenda["context"]
                            .as_str()
                            .filter(|context| !context.trim().is_empty()),
                        |view, context| view.child(secondary(context).truncate()),
                    ),
            )
            .child(div().flex_shrink_0().flex().flex_wrap().gap_1().mb_2()
                .border_b_1().border_color(rgb(theme::EDGE)).children(
                Stage::ALL.into_iter().enumerate().map(|(step, (target, id, label))| {
                    let label=crate::i18n::text(label);
                    button(id)
                        .aria_label(label)
                        .flex().items_center().gap_2()
                        .child(div().size(px(19.)).rounded_full().flex().items_center().justify_center().text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(rgb(if stage==target {theme::ACCENT} else {theme::CONTROL}))
                            .text_color(rgb(if stage==target {theme::CANVAS}else{theme::MUTED})).child((step+1).to_string()))
                        .aria_selected(stage == target).px_3().text_color(rgb(if stage==target {theme::TEXT}else{theme::MUTED}))
                        .when(target == Stage::Review, |button| {
                            button.track_focus(&self.meeting_ui.review_focus)
                        })
                        .rounded_none().py_2().bg(rgb(theme::CANVAS)).border_0().border_b_2()
                        .border_color(rgb(if target == stage { theme::ACCENT } else { theme::CANVAS }))
                        .hover(|style|style.bg(rgb(theme::RAIL)).text_color(rgb(theme::TEXT)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_meeting_stage(target);
                            cx.notify();
                        }))
                        .child(label)
                }),
            ))
            .when(self.capture_ui.busy() || !matches!(self.capture_ui.phase,crate::supervisor::CapturePhase::Idle),|view|view.child(capture_bar))
            .when(self.live_transcription.busy(), |view| {
                view.child(self.live_transcription_bar(cx))
            })
            .when(!self.capture_ui.speech_status.is_empty(),|v|v.child(secondary(self.capture_ui.speech_status.clone())))
            .when(!self.capture_ui.interruption.is_empty(),|v|v.child(secondary(format!("{} · {}",self.capture_ui.interruption,self.capture_status)).text_color(rgb(theme::WARNING))))
            .when_some(self.meeting_ui.fetch_error.as_ref(), |view, error| {
                view.child(
                    div()
                        .id("meeting-load-error")
                        .role(Role::Status)
                        .aria_label(error.clone())
                        .child(secondary(error.clone())),
                )
            })
            .when(
                self.meeting_ui.fetch_error.is_none() && self.meeting_review.is_null(),
                |view| {
                    view.child(secondary(if self.server_online {
                        crate::i18n::text("Cargando la reunión…").into()
                    } else {
                        self.status.clone()
                    }))
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_1()
                    .child(
                        div()
                            .id("meeting-panel")
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&scroll.scroll)
                            .child({use gpui::AnimationExt as _;div().child(painter).with_animation(
                                match stage {Stage::Prepare=>"enter-prepare",Stage::Live=>"enter-live",Stage::Review=>"enter-review"},
                                gpui::Animation::new(std::time::Duration::from_millis(165)),
                                |v,t|v.opacity(0.7+0.3*t))}),
                    )
                    .child(scroll.scrollbar(crate::i18n::text("Desplazar reuniones"))),
            )
    }

    fn template_picker(&self, cx: &Context<Self>) -> gpui::Div {
        let en=crate::i18n::english();
        let options = [
            ("target",theme::HINT, if en {"Discovery"} else {"Descubrimiento"}),
            ("repeat",theme::VIOLET, if en {"Follow-up"} else {"Seguimiento"}),
            ("check",theme::WARNING, if en {"Proposal"} else {"Propuesta"}),
        ];
        div().flex().flex_col().my_1().gap_1().children(options.into_iter().enumerate().map(|(i,(icon,color,label))| {
            self.capture_ui.buttons.button(("template",i),cx)
                .debug_selector(move || format!("template-{i}").into()).aria_label(label)
                .flex().items_center().gap_3().py_2().border_color(rgb(theme::EDGE))
                .hover(|s|s.bg(rgb(theme::HOVER)))
                .child(theme::icon(icon).text_color(rgb(color)))
                .child(div().flex_1().child(label))
                .child(theme::icon("arrow").text_color(rgb(theme::MUTED)))
                .on_click(cx.listener(move |this,_,_,cx| {
                    let goals=match (i,en) {
                        (0,false)=>["Entender el problema actual","Medir su impacto","Definir el siguiente paso"],
                        (0,true)=>["Understand the current problem","Measure its impact","Define the next step"],
                        (1,false)=>["Revisar acuerdos anteriores","Identificar bloqueos","Asignar responsables y fechas"],
                        (1,true)=>["Review previous agreements","Identify blockers","Set owners and dates"],
                        (_,false)=>["Validar las necesidades","Presentar opciones y costes","Acordar cómo se tomará la decisión"],
                        (_,true)=>["Validate the requirements","Present options and costs","Agree on the decision process"],
                    };
                    let objectives=goals.iter().enumerate().map(|(n,goal)|json!({"id":format!("O{}",n+1),"text":goal,"priority":1})).collect::<Vec<_>>();
                    let name=this.meeting_ui.client_name.as_deref().unwrap_or(label);
                    this.agenda_draft=Some(json!({"client":name,"purpose":(["descubrimiento","seguimiento","propuesta"][i]),
                        "context":if name == label { "" } else { label },"objectives":objectives}));
                    this.agenda_choices.clear();
                    this.agenda_message=crate::i18n::text("Revisa la pauta antes de guardarla.").into();
                    cx.notify();
                }))
        }))
    }

    fn prepare_stage(&self, wide: bool, cx: &Context<Self>) -> impl IntoElement {
        let agenda = &self.meeting_review["agenda"];
        let controls = &self.capture_ui.buttons;
        let objectives = entries(&agenda["objectives"]);
        let left =
            panel()
                .child(theme::section("\u{e9d5}",crate::i18n::text("Pauta de la reunión")))
                .when(objectives.is_empty() && self.agenda_draft.is_none(), |view| {
                    view.child(secondary(if crate::i18n::english() {"Start with a template or use your own agenda."}
                        else {"Empieza con una plantilla o usa tu propia pauta."}))
                        .child(self.template_picker(cx))
                })
                .children(objectives.iter().map(|objective| {
                    div()
                        .border_t_1()
                        .border_color(rgb(theme::EDGE))
                        .pt_2()
                        .whitespace_normal()
                        .child(text(&objective["text"], crate::i18n::text("Objetivo")).to_owned())
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            controls
                                .button("agenda-catalog", cx).flex().items_center().gap_2().child(theme::icon("search"))
                                .aria_label(crate::i18n::text("Buscar pautas guardadas"))
                                .on_click(cx.listener(|this, _, _, cx| this.load_agendas(cx)))
                                .child(crate::i18n::text("Buscar pautas")),
                        )
                        .child(
                            controls
                                .button("agenda-paste", cx).flex().items_center().gap_2().child(theme::icon("paste"))
                                .aria_label(crate::i18n::text("Pegar pauta"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let clipboard = cx
                                        .read_from_clipboard()
                                        .and_then(|item| item.text())
                                        .unwrap_or_default();
                                    match super::meeting_agenda::parse_agenda(&clipboard) {
                                        Ok(draft) => {
                                            this.agenda_draft = Some(draft);
                                            this.agenda_message =
                                                crate::i18n::text("Revisa la pauta antes de guardarla.").into();
                                        }
                                        Err(error) => {
                                            this.agenda_draft = None;
                                            this.agenda_message = if clipboard.trim().is_empty() || !clipboard.trim_start().starts_with('{'){tr("Copia el nombre del cliente en la primera línea y un objetivo por línea debajo.","Copy the client name on the first line and a goal per line below.").into()}else{error};
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(crate::i18n::text("Pegar pauta")),
                        ),
                )
                .when_some(self.agenda_draft.as_ref(), |view, draft| {
                    view.child(div().text_color(rgb(theme::HINT)).font_weight(FontWeight::SEMIBOLD)
                            .child(text(&draft["client"], crate::i18n::text("Pauta preparada")).to_owned()))
                        .when_some(draft["context"].as_str().filter(|s|!s.is_empty()),|v,s| v.child(secondary(s)))
                        .children(
                            entries(&draft["objectives"])
                                .iter()
                                .map(|objective| secondary(text(&objective["text"], crate::i18n::text("Objetivo")))),
                        )
                        .child(
                            controls
                                .button("agenda-save", cx).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS)).hover(|d|d.bg(rgb(theme::ACCENT_HOVER)))
                                .aria_label(crate::i18n::text("Guardar pauta preparada"))
                                .on_click(cx.listener(|this, _, _, cx| this.save_agenda_draft(cx)))
                                .child(crate::i18n::text("Guardar pauta preparada")),
                        )
                        .child(controls.button("discard-draft",cx).debug_selector(||"discard-draft".into())
                            .aria_label(if crate::i18n::english() {"Discard draft"} else {"Descartar borrador"})
                            .on_click(cx.listener(|this,_,_,cx| {
                                this.agenda_draft=None;
                                this.agenda_message.clear();
                                cx.notify();
                            }))
                            .child(if crate::i18n::english() {"Discard draft"} else {"Descartar borrador"}))
                })
                .children(
                    self.agenda_choices
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| {
                            let id = entry.id.clone();
                            controls
                                .button(("agenda-choice", index), cx)
                                .aria_label(entry.label.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_agenda(id.clone(), cx)
                                }))
                                .child(entry.label.clone())
                        }),
                )
                .when(!self.agenda_message.is_empty(), |view| {
                    view.child(secondary(crate::i18n::status(&self.agenda_message)))
                });
        let clients = panel()
                .child(theme::section("clients",if crate::i18n::english() {"Client context"} else {"Contexto del cliente"}))
                .when_some(self.meeting_ui.client_name.clone(), |v,name| v.child(div().text_color(rgb(theme::OK)).child(name)))
                .when(!self.meeting_ui.memory_linked,|v|v.child(secondary(tr("Crea un cliente o elige uno para consultar sus reuniones anteriores.","Create or choose a client to see previous meetings."))))
                .child(self.client_form(true,cx))
                .children(self.meeting_ui.memory_clients.iter().enumerate().filter_map(|(index, client)| {
                    let id = client["id"].as_str()?.to_owned();
                    let name=text(&client["name"],crate::i18n::text("Cliente"));
                    let label=if self.meeting_ui.memory_clients.iter().filter(|v|v["name"]==client["name"]).count()>1{format!("{} · {}",name,id.chars().take(8).collect::<String>())}else{name.to_owned()};
                    Some(controls.button(("memory-client", index), cx).aria_label(label.clone()).on_click(cx.listener(move |this, _, _, cx| this.memory_action(Some(id.clone()), cx))).child(label))
                }))
                .when(self.meeting_ui.memory_linked, |view| view.child(controls.button("memory-unlink", cx).aria_label(crate::i18n::text("Desvincular esta reunión")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.memory_unlink_confirmation = true; cx.notify(); })).child(crate::i18n::text("Desvincular reunión"))))
                .when(self.meeting_ui.memory_unlink_confirmation, |view| view.child(secondary(crate::i18n::text("Se quitará el vínculo con el cliente. La grabación y los antecedentes se conservan.")))
                    .child(controls.button("memory-unlink-confirm", cx).aria_label(crate::i18n::text("Confirmar desvinculación")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.memory_unlink_confirmation = false; this.edit_memory("unlink", None, None, cx); })).child(crate::i18n::text("Confirmar desvinculación")))
                    .child(controls.button("memory-unlink-cancel", cx).aria_label(crate::i18n::text("Cancelar desvinculación")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.memory_unlink_confirmation = false; cx.notify(); })).child(crate::i18n::text("Cancelar"))))
                .when(self.meeting_ui.memory_linked, |view| view.child(controls.button("memory-list", cx).aria_label(crate::i18n::text("Revisar todos los antecedentes")).on_click(cx.listener(|this, _, _, cx| this.edit_memory("list", None, None, cx))).child(crate::i18n::text("Revisar todos los antecedentes"))))
                .children(self.meeting_ui.memory_facts.iter().enumerate().filter_map(|(index, fact)| {
                    let id = fact["id"].as_str()?.to_owned();
                    let excluded = fact["excluded"].as_i64() == Some(1);
                    let toggle_id = id.clone(); let correct_id = id.clone(); let delete_id = id.clone();
                    Some(div().child(secondary(crate::ui_format!("{} · sesión {} · evidencia {}{}","{} · session {} · evidence {}{}", text(&fact["text"], crate::i18n::text("Antecedente")), text(&fact["session_id"], crate::i18n::text("sin origen")), text(&fact["evidence"], crate::i18n::text("sin evidencia")), if excluded { crate::i18n::text(" · excluido") } else { "" })))
                        .child(controls.button(("memory-toggle", index), cx).aria_label(if excluded {crate::i18n::text("Incluir antecedente")} else {crate::i18n::text("Excluir antecedente")}).on_click(cx.listener(move |this, _, _, cx| this.edit_memory(if excluded {"include"} else {"exclude"}, Some(toggle_id.clone()), None, cx))).child(if excluded {crate::i18n::text("Incluir")} else {crate::i18n::text("Excluir")}))
                        .child(controls.button(("memory-correct", index), cx).aria_label(crate::i18n::text("Corregir con texto del portapapeles")).on_click(cx.listener(move |this, _, _, cx| { let value = cx.read_from_clipboard().and_then(|v| v.text()).unwrap_or_default(); this.edit_memory("correct", Some(correct_id.clone()), Some(value), cx); })).child(crate::i18n::text("Corregir con texto copiado")))
                        .child(controls.button(("memory-delete", index), cx).aria_label(crate::i18n::text("Eliminar antecedente")).on_click(cx.listener(move |this, _, _, cx| this.edit_memory("remove", Some(delete_id.clone()), None, cx))).child(crate::i18n::text("Eliminar"))))
                }));
        self.stage_grid(wide)
            .child(div().min_w_0().flex().flex_col().gap_4().when(wide, |v| v.flex_1()).child(left).child(clients))
            .child(div().min_w_0().flex().flex_col().gap_4().when(wide, |v| v.flex_1())
                .child(self.readiness_panel(cx)).child(self.capture_controls(cx)).child(self.source_panel(cx)))
    }

    fn stage_grid(&self, wide: bool) -> gpui::Div {
        div()
            .flex()
            .gap_4()
            .items_start()
            .when(!wide, |row| row.flex_col().items_stretch())
    }

    fn live_stage(&self, wide: bool, cx: &Context<Self>) -> impl IntoElement {
        let agenda = &self.meeting_review["agenda"];
        let objectives = entries(&agenda["objectives"]);
        let progress = &self.meeting_review["workflow"]["progress"];
        let done = objectives
            .iter()
            .filter(|item| progress[text(&item["id"], "")] == "done")
            .count();
        let controls = &self.capture_ui.buttons;
        let hitos = panel()
            .when_some(sales::participation(entries(&self.meeting_review["segments"])),|v,line|v.child(secondary(line)))
            .when_some(sales::budget_change(&self.meeting_review,&self.meeting_ui),|v,line|v.child(secondary(line).text_color(rgb(theme::WARNING))))
            .when_some(self.advice_queue.current.as_ref().filter(|a|Some(a.session.as_str())==self.meeting_ui.call.as_deref()),|v,tip| {
                v.child(div().rounded_lg().p_3().flex().flex_col().gap_2().bg(rgb(theme::SELECTED))
                    .child(theme::section("target",sales::signal_title(&tip.topic)))
                    .when_some(entries(&self.meeting_review["segments"]).iter().rev().find(|s|s["id"]==tip.source),|v,row|v.child(secondary(format!("«{}»",text(&row["text"],"")))))
                    .when_some(sales::related(&tip.topic,&self.meeting_ui),|v,note|v.child(secondary(note).text_color(rgb(theme::HINT))))
                    .child(div().whitespace_normal().child(tip.text.clone()))
                    .child(div().flex().gap_2()
                        .child(button("tip-next").aria_label(tr("Siguiente","Next")).on_click(cx.listener(|this,_,_,cx|{this.advice_queue.next(); cx.notify();})).child(tr("Siguiente","Next")))
                        .child(button("tip-done").aria_label(tr("Resuelto","Resolved")).on_click(cx.listener(|this,_,_,cx|{this.advice_queue.resolve(); cx.notify();})).child(tr("Resuelto","Resolved")))))
            })
            .child(self.coach_panel(cx))
            .flex_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_1()
                    .child(heading(crate::i18n::text("Hitos de la pauta")))
                    .when(!objectives.is_empty(), |view| view.child(secondary(crate::ui_format!("{done} de {} tratados","{done} of {} covered", objectives.len())))),
            )
            .when_some(self.meeting_ui.client_name.as_ref(), |v,name| {
                v.child(secondary(crate::ui_format!("Cliente vinculado · {name}", "Linked client · {name}")))
            })
            .when(!objectives.is_empty(), |view| {
                view.child(theme::progress(done,objectives.len())).child(secondary(crate::i18n::text("El avance se marca manualmente.")))
            })
            .when(objectives.is_empty(), |view| {
                view.child(secondary(
                    crate::i18n::text("Carga una pauta en Preparar para seguir sus hitos."),
                ))
            })
            .children(objectives.iter().map(|item| {
                let id = text(&item["id"], "").to_owned();
                let title = text(&item["text"], crate::i18n::text("Objetivo")).to_owned();
                let active = text(&progress[&id], "pending");
                let open = self.meeting_ui.progress_open.as_deref() == Some(&id);
                let group: gpui::SharedString = format!("meeting-progress-{id}").into();
                let target = id.clone();
                let reactivate_id = id.clone();
                let locked = self.meeting_review["workflow"]["manualLocks"][&id] == true;
                let toggle_id = ElementId::Name(group.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(theme::EDGE))
                    .pt_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(title.clone()),
                    )
                    .child(
                        controls
                            .button(toggle_id.clone(), cx)
                            .debug_selector(|| "meeting-progress-control".into())
                            .aria_label(format!("{}: {title}", progress_label(active)))
                            .aria_expanded(open)
                            .bg(rgb(theme::RAIL))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.meeting_ui.progress_open =
                                    if open { None } else { Some(target.clone()) };
                                cx.notify();
                            }))
                            .child(format!(
                                "{}  {}",
                                progress_label(active),
                                if open { "▴" } else { "▾" }
                            )),
                    )
                    .when(locked, |row| row.child(controls.button(format!("reactivate-progress-{id}"), cx).aria_label(crate::i18n::text("Reactivar evaluación automática del objetivo")).on_click(cx.listener(move |this, _, _, cx| this.reactivate_agenda_progress(reactivate_id.clone(), cx))).child(crate::i18n::text("Reactivar evaluación automática"))))
                    .when(open, |row| {
                        row.child(div().flex().flex_wrap().gap_1().children(
                            ["pending", "partial", "done"].into_iter().enumerate().map(
                                |(index, status)| {
                                    let id = id.clone();
                                    let id_button = toggle_id.clone();
                                    choice(
                                        controls.button((group.clone(), index), cx),
                                        progress_label(status),
                                        active == status,
                                    )
                                    .debug_selector(move || format!("meeting-progress-{status}").into())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.meeting_ui.progress_open = None;
                                        this.capture_ui.buttons.focus_button(
                                            id_button.clone(),
                                            window,
                                            cx,
                                        );
                                        this.update_agenda_progress(id.clone(), status, cx);
                                    }))
                                    .child(progress_label(status))
                                },
                            ),
                        ))
                    })
            }))
            .when(!self.agenda_message.is_empty(), |view| {
                view.child(secondary(crate::i18n::status(&self.agenda_message)))
            });
        if self.meeting_ui.workspace.focus_live {
            return div().flex().flex_col().gap_3()
                .child(button("live-expand").aria_label(tr("Mostrar transcripción y controles","Show transcript and controls")).on_click(cx.listener(|this,_,_,cx|{this.meeting_ui.workspace.focus_live=false;cx.notify();})).child(tr("Mostrar transcripción y controles","Show transcript and controls")))
                .child(hitos.flex_none());
        }
        let hitos=hitos.child(button("live-float").child(tr("Copiloto flotante","Floating coach")).on_click(cx.listener(|this,_,_,cx|this.show_compact(cx)))).child(button("live-focus").aria_label(tr("Modo enfoque","Focus mode")).on_click(cx.listener(|this,_,_,cx|{this.meeting_ui.workspace.focus_live=true;cx.notify();})).child(tr("Modo enfoque","Focus mode")));
        #[cfg(target_os="macos")]
        let transcription=panel().child(theme::section("mic",tr("Transcripción local","Local transcription")))
            .child(secondary(if self.capture_ui.local_whisper {
                tr("Whisper · micrófono y audio habilitado por canal","Whisper · microphone and enabled audio by channel")
            }else{tr("Activa Whisper en Preparar antes de grabar. Requiere el servicio local.","Enable Whisper in Prepare before recording. Requires the local service.")})).into_any_element();
        #[cfg(not(target_os="macos"))]
        let transcription = self
            .live_transcription_controls(controls, cx)
            .into_any_element();
        let conversation = self.transcript_panel(false, cx);
        if wide {
            self.stage_grid(true).child(hitos).child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(transcription)
                    .child(conversation),
            )
        } else {
            self.stage_grid(false)
                .child(transcription)
                .child(hitos)
                .child(conversation)
        }
    }

    fn transcript_panel(&self, review: bool, cx: &Context<Self>) -> impl IntoElement {
        let segments = entries(&self.meeting_review["segments"]);
        let verified = self.meeting_ui.playback_link.as_ref().and_then(|recording| timeline::verified_segments(&crate::pilot_profile().join("recordings").join(recording))).unwrap_or_default();
        let query = self.meeting_ui.transcript_query.to_lowercase();
        let bookmark = self.meeting_ui.transcript_bookmark.as_deref()
            .and_then(|id| segments.iter().find(|item| item["id"].as_str() == Some(id)));
        let count = self.meeting_ui.transcript_count;
        let initial = if review { 12 } else { 2 };
        let controls = &self.capture_ui.buttons;
        let questions = current_report(&self.meeting_review)
            .into_iter()
            .flat_map(|report| entries(&report["objectiveResults"]));
        let reviewed_question = questions
            .filter_map(|item| item["nextQuestion"].as_str())
            .find(|value| !value.trim().is_empty());
        let progress = &self.meeting_review["workflow"]["progress"];
        let active_objective = entries(&self.meeting_review["agenda"]["objectives"])
            .iter()
            .find(|item| progress[text(&item["id"], "")] == "partial");
        let question = self.meeting_support["question"]
            .as_str()
            .filter(|question| !question.trim().is_empty())
            .map(|question| (crate::i18n::text("Pregunta del asistente"), question.to_owned()))
            .or_else(|| {
                reviewed_question
                    .map(|question| (crate::i18n::text("Pregunta sugerida en la revisión"), question.to_owned()))
            })
            .or_else(|| {
                active_objective.map(|item| {
                    (
                        crate::i18n::text("Pregunta de seguimiento · pauta"),
                        crate::ui_format!("¿Qué nos falta para avanzar en «{}»?","What do we need to move forward on “{}”?",
                            text(&item["text"], crate::i18n::text("este hito"))
                        ),
                    )
                })
            });
        panel()
            .id("meeting-transcript-panel")
            .on_scroll(cx.listener(|this, _, _, cx| { if this.meeting_ui.playback_follow { this.meeting_ui.playback_follow = false; cx.notify(); } }))
            .flex_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(heading(if review {
                        crate::i18n::text("Transcripción")
                    } else {
                        crate::i18n::text("Conversación")
                    }))
                    .child(secondary(crate::ui_format!("{} intervenciones","{} turns", segments.len()))),
            )
            .when(review, |view| view.child(controls.button("search-transcript", cx)
                .aria_label(crate::i18n::text("Buscar texto copiado en la transcripción"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.meeting_ui.playback_follow = false;
                    this.meeting_ui.transcript_query = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default().trim().to_owned();
                    cx.notify();
                })).child(if query.is_empty() { crate::i18n::text("Buscar texto copiado").to_owned() } else { crate::ui_format!("Buscar: {} (copia texto vacío para limpiar)","Search: {} (copy empty text to clear)", self.meeting_ui.transcript_query) })))
            .when(review, |view| view.child(controls.button("load-transcript-bookmark", cx).aria_label(crate::i18n::text("Recuperar marcador guardado")).on_click(cx.listener(|this, _, _, cx| this.bookmark_action(None, cx))).child(crate::i18n::text("Recuperar marcador guardado"))))
            .when(review && self.meeting_ui.playback_current.is_some(), |view| view.child(controls.button("follow-playback", cx).aria_label(crate::i18n::text("Seguir reproducción")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.playback_follow = true; cx.notify(); })).child(crate::i18n::text("Seguir reproducción"))))
            .when_some(self.meeting_ui.playback_current.as_ref().filter(|_| review && self.meeting_ui.playback_follow).and_then(|id| segments.iter().find(|item| item["id"].as_str() == Some(id.as_str()))), |view, item| view.child(div().border_l_2().border_color(rgb(theme::OK)).pl_2().child(secondary(crate::i18n::text("Última intervención anterior a la posición") )).child(text(&item["text"], "").to_owned())))
            .when(review && bookmark.is_some(), |view| view.child(controls.button("return-transcript-bookmark", cx)
                .aria_label(crate::i18n::text("Volver al marcador de transcripción"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.meeting_ui.bookmark_open = true;
                    cx.notify();
                })).child(crate::i18n::text("Volver al marcador"))))
            .when_some(bookmark.filter(|_| review && self.meeting_ui.bookmark_open), |view, item| view.child(
                div().border_l_2().border_color(rgb(theme::ACCENT)).pl_2()
                    .child(secondary(crate::i18n::text("Marcador · evidencia textual")))
                    .child(secondary(text(&item["speaker"], crate::i18n::text("Hablante desconocido"))))
                    .child(div().whitespace_normal().child(text(&item["text"], "").to_owned()))))
            .when(review, |view| {
                let latest = self.capture_ui.latest.as_ref().map(|item| item.id.clone());
                let view = view.child(secondary(match self.meeting_ui.playback_link.as_deref() { Some(_) => crate::i18n::text("Grabación vinculada para esta revisión. Los saltos solo aparecen con anclas verificables."), None => crate::i18n::text("Selecciona y confirma la grabación antes de reproducir una intervención.") }));
                let view = if let Some(id) = latest { let label = crate::ui_format!("Seleccionar grabación {id}","Select recording {id}"); view.child(controls.button("choose-review-recording", cx).aria_label(label.clone()).on_click(cx.listener(move |this, _, _, cx| { this.meeting_ui.playback_candidate = Some(id.clone()); cx.notify(); })).child(label)) } else { view.child(secondary(crate::i18n::text("No hay grabación local disponible."))) };
                view.when_some(self.meeting_ui.playback_candidate.as_ref(), |view, id| view.child(secondary(crate::ui_format!("¿Vincular la grabación {id} a esta reunión para navegar su evidencia?","Link recording {id} to this meeting to review the evidence?")))
                    .child(controls.button("confirm-review-recording", cx).aria_label(crate::i18n::text("Confirmar vínculo de grabación")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.playback_link = this.meeting_ui.playback_candidate.take(); cx.notify(); })).child(crate::i18n::text("Confirmar vínculo")))
                    .child(controls.button("cancel-review-recording", cx).aria_label(crate::i18n::text("Cancelar vínculo de grabación")).on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.playback_candidate = None; cx.notify(); })).child(crate::i18n::text("Cancelar"))))
            })
            .children(entries(&self.meeting_review["captureGaps"]).iter().map(|gap| {
                let label = crate::ui_format!("Intervalo sin transcripción · canal {} · inicio {} ms · fin {} ms · {}","Transcript gap · channel {} · start {} ms · end {} ms · {}", text(&gap["channel"], crate::i18n::text("desconocido")), gap["startMs"], gap["endMs"], text(&gap["reason"], crate::i18n::text("motivo no disponible")));
                div().border_l_2().border_color(rgb(theme::WARNING)).pl_2().child(label)
            }))
            .when(segments.is_empty(), |view| {
                view.child(secondary(
                    crate::i18n::text("Todavía no hay transcripción. Puedes importarla en Revisar."),
                ))
            })
            .when(!segments.is_empty(), |view| {
                view.child(secondary(text(
                    &self.meeting_review["coverage"],
                    crate::i18n::text("Cobertura sin confirmar"),
                )))
            })
            .when(count < segments.len(), |view| {
                view.child(
                    controls
                        .button("meeting-older", cx)
                        .aria_label(crate::i18n::text("Ver intervenciones anteriores"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.meeting_ui.playback_follow = false;
                            this.meeting_ui.transcript_count += 12;
                            if this.meeting_ui.transcript_count
                                >= entries(&this.meeting_review["segments"]).len()
                            {
                                this.capture_ui.buttons.focus_button(
                                    "meeting-recent".into(),
                                    window,
                                    cx,
                                );
                            }
                            cx.notify();
                        }))
                        .child(crate::i18n::text("Ver intervenciones anteriores")),
                )
            })
            .when(count > initial, |view| {
                view.child(
                    controls
                        .button("meeting-recent", cx)
                        .aria_label(crate::i18n::text("Ver últimas intervenciones"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.meeting_ui.playback_follow = false;
                            this.meeting_ui.transcript_count = initial;
                            this.capture_ui.buttons.focus_button(
                                "meeting-older".into(),
                                window,
                                cx,
                            );
                            cx.notify();
                        }))
                        .child(crate::i18n::text("Ver últimas intervenciones")),
                )
            })
            .children(
                segments
                    .iter()
                    .skip(if review && !query.is_empty() { 0 } else { segments.len().saturating_sub(count) })
                    .filter(|item| query.is_empty() || text(&item["text"], "").to_lowercase().contains(&query))
                    .enumerate().map(|(segment_index, item)| {
                        let id = item["id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
                        let memory_id = id.clone();
                        let seek = timestamp_ms(&item["ts"]).and_then(|ts| timeline::resolve_verified(&verified, ts).map(|_| ts));
                        let memory_text = text(&item["text"], "").to_owned();
                        div()
                            .border_t_1()
                            .border_color(rgb(theme::EDGE))
                            .pt_2()
                            .child(secondary(text(&item["speaker"], crate::i18n::text("Hablante desconocido"))))
                            .child(
                                div()
                                    .whitespace_normal()
                                    .child(text(&item["text"], "").to_owned()),
                            )
                            .when_some(seek.filter(|_| review), |row, ts| row.child(controls.button(("play-transcript", segment_index), cx).aria_label(crate::i18n::text("Reproducir desde esta intervención")).on_click(cx.listener(move |this, _, _, cx| this.play_transcript_segment(ts, cx))).child(crate::i18n::text("Reproducir intervención"))))
                            .when_some(id.filter(|_| review), |row, id| {
                                row.child(controls.button(format!("bookmark-transcript-{id}"), cx)
                                    .aria_label(crate::i18n::text("Marcar esta intervención"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.meeting_ui.playback_follow = false;
                                        this.meeting_ui.transcript_bookmark = Some(id.clone());
                                        this.meeting_ui.bookmark_open = false;
                                        this.bookmark_action(Some(id.clone()), cx);
                                        cx.notify();
                                    })).child(crate::i18n::text("Marcar")))
                            })
                            .when_some(memory_id.filter(|_| review && !memory_text.trim().is_empty()), |row, id| row.child(controls.button(format!("memory-evidence-{id}"), cx).aria_label(crate::i18n::text("Preparar antecedente de esta intervención")).on_click(cx.listener(move |this, _, _, cx| {this.meeting_ui.memory_evidence_draft=Some((id.clone(),memory_text.clone())); cx.notify();})).child(crate::i18n::text("Validar como antecedente"))))
                    }),
            )
            .when_some(question.filter(|_| !review), |view, (label, question)| {
                view.child(
                    div()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(theme::SELECTED))
                        .child(secondary(label))
                        .child(div().whitespace_normal().child(question)),
                )
            })
    }

    fn review_stage(&self, wide: bool, focused:bool, cx: &Context<Self>) -> impl IntoElement {
        let report = current_report(&self.meeting_review);
        let reviews = entries(&self.meeting_review["reviews"]);
        let segments = entries(&self.meeting_review["segments"]);
        let latest = reviews.iter().rev().find(|item| item["stale"] == false);
        let completed_report_id = reviews.iter().rev().find(|item| item["status"] == "completed" && item["stale"] == false && item["report"].is_object()).and_then(|item| item["id"].as_str()).map(str::to_owned);
        let running = self.meeting_ui.review_pending
            || latest.is_some_and(|item| item["status"] == "running");
        let controls = &self.capture_ui.buttons;
        let draft = &self.meeting_ui.transcript_draft;
        let objectives = entries(&self.meeting_review["agenda"]["objectives"]);
        let decisions=segments.iter().filter_map(decision_quote).collect::<Vec<_>>();
        let summary = panel()
            .child(heading(crate::i18n::text("Acuerdos y pendientes")))
            .when_some(sales::participation(segments),|v,line|v.child(secondary(line)))
            .when(!decisions.is_empty(),|v|v.child(theme::section("check",tr("Posibles decisiones · citas textuales","Possible decisions · direct quotes")))
                .children(decisions.iter().map(citation)))
            .when(report.is_none(), |view| view.child(secondary(if reviews.iter().any(|review| review["stale"] == true) {
                crate::i18n::text("Cambió la pauta o la transcripción. Genera otra revisión para actualizar los acuerdos.")
            } else {
                crate::i18n::text("Aún no hay un informe para esta transcripción.")
            })))
            .when_some(report, |view, report| {
                view.child(div().whitespace_normal().text_lg().child(text(&report["summary"], crate::i18n::text("Sin resumen")).to_owned()))
                    .when_some(report["coverage"].as_str(), |view, coverage| view.child(secondary(coverage)))
                    .when(!entries(&report["improvements"]).is_empty(),|v|v.child(theme::section("target",tr("Oportunidades de mejora","Opportunities to improve")))
                        .children(entries(&report["improvements"]).iter().map(|item|div().flex().flex_col().gap_1()
                            .child(div().whitespace_normal().child(text(&item["observation"],"").to_owned()))
                            .child(secondary(text(&item["alternative"],"")))
                            .children(entries(&item["evidence"]).iter().map(citation)))))
                    .when_some(completed_report_id, |view, id| view.child(controls.button("apply-review-progress", cx).aria_label(crate::i18n::text("Aplicar evaluación respaldada a la pauta")).on_click(cx.listener(move |this, _, _, cx| this.apply_agenda_report(id.clone(), cx))).child(crate::i18n::text("Aplicar evaluación a pauta"))))
                .child(controls.button("copy-review-markdown", cx).aria_label(crate::i18n::text("Copiar resumen Markdown"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(report) = current_report(&this.meeting_review) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(review_markdown(report)));
                            this.meeting_ui.review_message = crate::i18n::text("Resumen Markdown copiado.").into();
                            cx.notify();
                        }
                    })).child(crate::i18n::text("Copiar resumen Markdown")))
                .child(self.delivery_buttons(report,cx))
                .child(controls.button("export-review-markdown", cx).aria_label(crate::i18n::text("Exportar resumen Markdown a un archivo nuevo")).on_click(cx.listener(|this, _, _, cx| this.export_review_markdown(cx))).child(crate::i18n::text("Exportar Markdown")))
                .when(!entries(&report["commitments"]).is_empty(), |v| v.child(theme::section("check",tr("Acuerdos por validar","Agreements to verify"))))
                    .children(entries(&report["commitments"]).iter().map(|item| div()
                        .border_t_1().border_color(rgb(theme::EDGE)).pt_2()
                        .child(div().whitespace_normal().child(text(&item["action"], crate::i18n::text("Compromiso")).to_owned()))
                        .child(secondary(workspace::owner_date(item)))
                        .children(entries(&item["evidence"]).iter().map(citation))))
                    .children(entries(&report["unknowns"]).iter().filter_map(Value::as_str).map(|pending| secondary(crate::ui_format!("Pendiente · {pending}","Open item · {pending}"))))
            })
            .when(running, |view| view.child(div().id("meeting-review-running").role(Role::Status)
                .aria_label(crate::i18n::text("Revisión en curso")).child(crate::i18n::text("Revisión en curso…"))))
            .when_some(latest.filter(|item| item["status"] == "failed" || item["status"] == "cancelled"), |view, item| {
                view.child(secondary(text(&item["error"], crate::i18n::text("La revisión no pudo completarse."))))
            })
            .when(
                !running && self.server_online && !segments.is_empty() && !self.capture_ui.in_call()
                    && !self.live_transcription.busy() && report.is_none(),
            |view| {
                if self.meeting_ui.checking_review_provider {
                    view.child(secondary(crate::i18n::text("Comprobando el proveedor de revisión…")))
                } else if let Some(confirm) = self.meeting_ui.review_confirmation.as_deref() {
                    let provider = provider_label(confirm);
                    let warning = if confirm == "ollama" {
                        crate::i18n::text("Se enviarán la pauta y la transcripción a Ollama para generar la revisión.").to_owned()
                    } else {
                        crate::ui_format!("Se enviarán la pauta y la transcripción a {provider}. El proveedor puede aplicar cargos o límites.","The agenda and transcript will be sent to {provider}. Charges or usage limits may apply.")
                    };
                    view.child(secondary(warning))
                        .child(div().flex().flex_wrap().gap_2()
                            .child(controls.button("confirm-meeting-review", cx).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS)).hover(|d|d.bg(rgb(theme::ACCENT_HOVER))).aria_label(crate::ui_format!("Enviar y generar con {provider}","Send and generate with {provider}"))
                                .on_click(cx.listener(|this, _, _, cx| this.request_meeting_review(cx)))
                                .child(crate::ui_format!("Enviar a {provider}","Send to {provider}")))
                            .child(controls.button("cancel-meeting-review-confirmation", cx).aria_label(crate::i18n::text("Cancelar envío de revisión"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.meeting_ui.review_confirmation = None;
                                    cx.notify();
                                })).child(crate::i18n::text("Cancelar"))))
                } else {
                    view.child(controls.button("generate-meeting-review", cx).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS)).hover(|d|d.bg(rgb(theme::ACCENT_HOVER))).aria_label(crate::i18n::text("Generar revisión"))
                        .on_click(cx.listener(|this, _, _, cx| this.prepare_review_consent(cx))).child(crate::i18n::text("Generar revisión")))
                }
            });
        let evidence = panel()
            .child(heading(crate::i18n::text("Hitos y respaldo")))
            .when(objectives.is_empty(), |view| {
                view.child(secondary(crate::i18n::text("Esta reunión aún no tiene hitos.")))
            })
            .children(objectives.iter().map(|objective| {
                let id = text(&objective["id"], "");
                let name = text(&objective["text"], crate::i18n::text("Objetivo"));
                let result = report
                    .into_iter()
                    .flat_map(|report| entries(&report["objectiveResults"]))
                    .find(|row| row["objectiveId"].as_str() == Some(id));
                let open = self.meeting_ui.evidence_open.as_deref() == Some(id);
                let key = id.to_owned();
                let actual_progress = &self.meeting_review["workflow"]["progress"][id];
                let anchor = gpui::ScrollAnchor::for_handle(controls.scroll.clone());
                div()
                    .id(ElementId::Name(format!("evidence-row-{id}").into()))
                    .anchor_scroll(Some(anchor.clone()))
                    .border_t_1()
                    .border_color(rgb(theme::EDGE))
                    .pt_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(name.to_owned()),
                    )
                    .child(secondary(crate::ui_format!("Avance manual · {}","Manual progress · {}",
                        progress_label(text(actual_progress, "pending"))
                    )))
                    .when_some(result, |view, result| {
                        view.child(
                            controls
                                .button(ElementId::Name(format!("evidence-{id}").into()), cx)
                                .aria_expanded(open)
                                .aria_label(crate::ui_format!("{}: {name}. Ver respaldo.","{}: {name}. Show evidence.",
                                    review_label(&result["status"])
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.meeting_ui.evidence_open =
                                        if open { None } else { Some(key.clone()) };
                                    if !open {
                                        anchor.scroll_to(window, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(format!(
                                    "{} · {}",
                                    review_label(&result["status"]),
                                    if open {
                                        crate::i18n::text("Ocultar respaldo")
                                    } else {
                                        crate::i18n::text("Ver respaldo")
                                    }
                                )),
                        )
                        .when(open, |view| {
                            view.child(secondary(text(
                                &result["rationale"],
                                crate::i18n::text("Sin explicación disponible"),
                            )))
                            .children(entries(&result["evidence"]).iter().map(citation))
                        })
                    })
            }));
        let import = panel().child(heading(crate::i18n::text("Importar transcripción")))
            .when(self.capture_ui.in_call() || self.live_transcription.busy(), |view| view.child(secondary(crate::i18n::text("Detén la captura y la transcripción antes de importar."))))
            .when(!self.capture_ui.in_call() && !self.live_transcription.busy() && self.server_online && !running && !self.meeting_ui.importing, |view| {
                view.child(controls.button("paste-meeting-transcript", cx).bg(rgb(theme::SELECTED)).text_color(rgb(theme::HINT)).border_color(rgb(theme::ACCENT)).aria_label(crate::i18n::text("Pegar transcripción"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let input = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                        if input.trim().is_empty() || input.encode_utf16().take(2_000_001).count() > 2_000_000 {
                            this.meeting_ui.transcript_draft = None;
                            this.meeting_ui.review_message = crate::i18n::text("Copia una transcripción de hasta dos millones de caracteres.").into();
                        } else {
                            this.meeting_ui.transcript_draft = Some(input);
                            this.meeting_ui.review_message.clear();
                        }
                        cx.notify();
                    })).child(crate::i18n::text("Pegar transcripción")))
                    .when_some(draft.as_ref(), |view, draft| view
                        .child(secondary(crate::ui_format!("{} intervenciones preparadas.","{} turns ready.", draft.lines().filter(|line| !line.trim().is_empty()).count())))
                        .child(div().whitespace_normal().child(draft.chars().take(240).collect::<String>()))
                        .child(div().flex().flex_wrap().gap_2()
                            .child(controls.button("import-meeting-transcript", cx).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS)).hover(|d|d.bg(rgb(theme::ACCENT_HOVER)))
                                .aria_label(if segments.is_empty() { crate::i18n::text("Importar transcripción") } else { crate::i18n::text("Reemplazar transcripción") })
                                .on_click(cx.listener(|this, _, _, cx| this.import_meeting_transcript(cx)))
                                .child(if segments.is_empty() { crate::i18n::text("Importar transcripción") } else { crate::i18n::text("Reemplazar transcripción") }))
                            .child(controls.button("discard-meeting-transcript", cx).aria_label(crate::i18n::text("Descartar borrador de transcripción"))
                                .on_click(cx.listener(|this, _, _, cx| { this.meeting_ui.transcript_draft = None; cx.notify(); }))
                                .child(crate::i18n::text("Cancelar")))))
            });
        self.stage_grid(wide)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(report, |v,r| v.child(self.followup_panel(focused,r,cx)))
                    .child(summary)
                    .child(evidence),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(!self.meeting_ui.review_message.is_empty(), |column| {
                        column.child(
                            div()
                                .id("meeting-review-message")
                                .role(Role::Status)
                                .aria_label(crate::i18n::status(&self.meeting_ui.review_message))
                                .child(secondary(crate::i18n::status(&self.meeting_ui.review_message))),
                        )
                    })
                    .child(self.transcript_panel(true, cx))
                    .when_some(self.meeting_ui.memory_evidence_draft.as_ref(), |column, (_, text)| column.child(panel().child(heading(crate::i18n::text("Confirmar antecedente validado"))) .child(secondary(crate::i18n::text("Se guardará localmente para el cliente vinculado a esta reunión."))) .child(div().whitespace_normal().child(text.clone())) .child(controls.button("memory-evidence-confirm", cx).bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS)).hover(|d|d.bg(rgb(theme::ACCENT_HOVER))).aria_label(crate::i18n::text("Confirmar antecedente")).on_click(cx.listener(|this, _, _, cx| this.save_memory_evidence(cx))).child(crate::i18n::text("Confirmar antecedente"))) .child(controls.button("memory-evidence-cancel", cx).aria_label(crate::i18n::text("Cancelar antecedente")).on_click(cx.listener(|this, _, _, cx| {this.meeting_ui.memory_evidence_draft=None;cx.notify();})).child(crate::i18n::text("Cancelar")))))
                    .child(import)
                    .child(self.recording_actions(cx)),
            )
    }
}



