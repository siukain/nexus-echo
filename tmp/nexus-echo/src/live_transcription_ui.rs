use super::{
    Demo,
    capture_ui::{ScrollButtons, choice},
    request,
};
use gpui::{Context, FontWeight, Role, div, prelude::*, rgb};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

fn isolated_transcription_opt_in(profile: Option<&std::ffi::OsStr>, flag: Option<&std::ffi::OsStr>) -> bool {
    profile.is_some_and(|value| !value.is_empty()) && flag == Some(std::ffi::OsStr::new("1"))
}

fn capture_bridge_ready() -> bool {
    cfg!(windows)
        && isolated_transcription_opt_in(
            std::env::var_os("GPUI_EVAL_PROFILE").as_deref(),
            std::env::var_os("GPUI_EVAL_NATIVE_TRANSCRIPTION").as_deref(),
        )
}

#[cfg(all(test, windows))]
#[path = "live_transcription_fixture.rs"]
mod fixture;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ApplicationSource {
    pid: u32,
    started: u64,
    name: String,
}

fn read_sources(payload: &Value) -> Vec<ApplicationSource> {
    payload["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let pid = u32::try_from(item["pid"].as_u64()?)
                .ok()
                .filter(|pid| *pid != 0)?;
            Some(ApplicationSource {
                pid,
                started: item["started"].as_u64()?,
                name: item["name"].as_str()?.to_owned(),
            })
        })
        .collect()
}

#[derive(Debug)]
struct Sessions {
    port: u16,
    call: String,
    mic: String,
    participants: Option<(ApplicationSource, String)>,
}

impl Sessions {
    fn open(
        port: u16,
        call: String,
        source: Option<ApplicationSource>,
        cancelled: &AtomicBool,
    ) -> Result<Self, String> {
        let open = |channel| {
            let reply = request(
                port,
                "POST",
                "/native-transcription/start",
                Some(json!({
                    "callId": call, "channel": channel, "consent": true, "provider": "openai"
                })),
            )?;
            reply["token"]
                .as_str()
                .filter(|token| !token.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| crate::i18n::text("El servidor no devolvió una sesión de audio.").into())
        };
        if cancelled.load(Ordering::Acquire) {
            return Err(crate::i18n::text("Inicio cancelado.").into());
        }
        let mic = open("yo")?;
        let mut sessions = Sessions {
            port,
            call: call.clone(),
            mic,
            participants: None,
        };
        if let Some(source) = source {
            if cancelled.load(Ordering::Acquire) {
                sessions.close();
                return Err(crate::i18n::text("Inicio cancelado.").into());
            }
            match open("cliente") {
                Ok(token) => sessions.participants = Some((source, token)),
                Err(error) => {
                    sessions.close();
                    return Err(error);
                }
            }
        }
        Ok(sessions)
    }

    fn command(&self, microphone_id: Option<&str>) -> String {
        let mut command = json!({
            "command": "start_transcription", "port": self.port, "callId": self.call, "tokenYo": self.mic, "microphone_id": microphone_id,
        });
        if let Some((source, token)) = &self.participants {
            command["participant"] =
                json!({"pid": source.pid, "started": source.started, "tokenCliente": token});
        }
        command.to_string()
    }

    fn close(self) {
        let close = |token| {
            let _ = request(
                self.port,
                "POST",
                "/native-transcription/stop",
                Some(json!({
                    "callId": self.call, "token": token,
                })),
            );
        };
        close(self.mic);
        if let Some((_, token)) = self.participants {
            close(token);
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Connecting,
    StartingCapture,
    Active,
    Stopping,
}

#[derive(Default)]
struct Channel {
    running: bool,
    turns: u64,
    gaps: bool,
    error: Option<String>,
}

impl Channel {
    fn label(&self) -> String {
        if let Some(error) = &self.error {
            error.clone()
        } else if self.turns == 0 {
            if self.running {
                crate::i18n::text("Escuchando · esperando la primera intervención")
            } else {
                crate::i18n::text("Inactivo")
            }
            .into()
        } else {
            let count = if self.turns == 1 {
                crate::i18n::text("1 intervención transcrita").into()
            } else {
                crate::ui_format!("{} intervenciones transcritas","{} turns transcribed", self.turns)
            };
            if self.running {
                count
            } else {
                crate::ui_format!("Detenido · {count}","Stopped · {count}")
            }
        }
    }

    fn update(&mut self, event: &Value) {
        match event["event"].as_str() {
            Some("transcription_started") => self.running = true,
            Some("transcription_chunk") if event["hasText"] == true => {
                self.turns = self.turns.saturating_add(1)
            }
            Some("transcription_gap") => self.gaps = true,
            Some("transcription_error") => {
                self.gaps = true;
                self.error = Some(
                    event["message"]
                        .as_str()
                        .unwrap_or(crate::i18n::text("No se pudo transcribir este canal."))
                        .to_owned(),
                );
            }
            Some("transcription_stopped") => self.running = false,
            _ => {}
        }
    }
}

pub(super) struct LiveTranscription {
    consent: bool,
    action_focus: gpui::FocusHandle,
    connecting: Option<Arc<AtomicBool>>,
    available: bool,
    mode_realtime: bool,
    key_available: bool,
    generation: u64,
    phase: Phase,
    sessions: Option<Sessions>,
    worker_call: Option<String>,
    sources: Vec<ApplicationSource>,
    source: Option<ApplicationSource>,
    app_diagnostic: super::diagnostic::Diagnostic,
    app_diagnostic_cancel: Option<Arc<AtomicBool>>,
    app_diagnostic_peak: Option<f32>,
    app_diagnostic_message: String,
    sources_open: bool,
    sources_pending: bool,
    mic: Channel,
    participants: Channel,
    message: String,
    refreshing: bool,
    refresh_pending: bool,
}

impl LiveTranscription {
    pub fn new(cx: &Context<Demo>) -> Self {
        Self {
            consent: false,
            action_focus: cx.focus_handle().tab_stop(true),
            connecting: None,
            available: false,
            mode_realtime: false,
            key_available: false,
            generation: 0,
            phase: Phase::Idle,
            sessions: None,
            worker_call: None,
            sources: Vec::new(),
            source: None,
            app_diagnostic: Default::default(),
            app_diagnostic_cancel: None,
            app_diagnostic_peak: None,
            app_diagnostic_message: String::new(),
            sources_open: false,
            sources_pending: false,
            mic: Channel::default(),
            participants: Channel::default(),
            message: String::new(),
            refreshing: false,
            refresh_pending: false,
        }
    }

    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn update_readiness(&mut self, status: Option<Value>) {
        let status = status.unwrap_or(Value::Null);
        self.available =
            capture_bridge_ready() && status["available"] == true && status["provider"] == "openai";
        self.mode_realtime = status["mode"] == "realtime";
        self.key_available = status["hasOpenAiKey"] == true;
    }

    fn reset(&mut self, message: &str) {
        self.generation = self.generation.wrapping_add(1);
        self.connecting = None;
        self.worker_call = None;
        self.phase = Phase::Idle;
        self.mic.running = false;
        self.participants.running = false;
        self.message = message.to_owned();
    }
}

impl Demo {
    pub(super) fn preflight_provider(&self) -> &'static str {
        if !self.server_online || !self.live_transcription.available { "Proveedor: puente no disponible; puedes grabar localmente." }
        else if !self.live_transcription.key_available { "Proveedor: falta clave; puedes grabar localmente." }
        else { crate::i18n::text("Proveedor: clave y puente configurados; conexión remota aún sin verificar.") }
    }
    fn cancel_app_diagnostic(&mut self) {
        let view=&mut self.live_transcription;
        if let Some(cancel)=view.app_diagnostic_cancel.take() { cancel.store(true,Ordering::Release); }
        view.app_diagnostic.cancel(); view.app_diagnostic_peak=None; view.app_diagnostic_message.clear();
    }
    fn toggle_app_diagnostic(&mut self, cx:&mut Context<Self>) {
        if self.live_transcription.app_diagnostic_cancel.is_some() { self.cancel_app_diagnostic(); self.live_transcription.app_diagnostic_message=crate::i18n::text("Prueba cancelada").into(); cx.notify(); return; }
        let Some(source)=self.live_transcription.source.clone() else { return; };
        if !self.live_transcription.sources.contains(&source) || self.live_transcription.busy() { return; }
        let Some(generation)=self.live_transcription.app_diagnostic.begin() else { return; };
        let cancel=Arc::new(AtomicBool::new(false)); self.live_transcription.app_diagnostic_cancel=Some(cancel.clone());
        self.live_transcription.app_diagnostic_peak=None;
        self.live_transcription.app_diagnostic_message=crate::ui_format!("Probando {} localmente durante ocho segundos…","Testing {} locally for eight seconds…",source.name);
        let task=cx.background_executor().spawn(async move { super::diagnostic::application(cancel,source.pid,source.started) });
        cx.spawn(async move |this,cx| { let result=task.await; let _=this.update(cx,|this,cx| {
            let view=&mut this.live_transcription;
            if !view.app_diagnostic.finish(generation,result.is_ok()) { return; }
            view.app_diagnostic_cancel=None;
            view.app_diagnostic_message=match result {
                Ok(peak) => { view.app_diagnostic_peak=Some(peak); if peak<0.001 { crate::i18n::text("Sin señal todavía. Reproduce audio en la aplicación y vuelve a probar.").into() } else { crate::ui_format!("Nivel máximo: {:.1} dBFS · muestra local descartada","Peak: {:.1} dBFS · local sample discarded",20.0*peak.log10()) } },
                Err(error)=>error,
            }; cx.notify();
        }); }).detach(); cx.notify();
    }
    fn list_transcription_sources(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.live_transcription;
        view.sources_open = !view.sources_open;
        cx.notify();
        if !view.sources_open || view.sources_pending {
            return;
        }
        view.sources_pending = true;
        let port = self.port;
        let task = cx
            .background_executor()
            .spawn(async move { request(port, "GET", "/application-audio", None) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let view = &mut this.live_transcription;
                view.sources_pending = false;
                match result {
                    Ok(payload) => {
                        view.sources = read_sources(&payload);
                        if view
                            .source
                            .as_ref()
                            .is_some_and(|selected| !view.sources.contains(selected))
                        {
                            view.message =
                                crate::i18n::text("La aplicación elegida se cerró o cambió. Selecciónala de nuevo.")
                                    .into();
                        } else {
                            view.message.clear();
                        }
                    }
                    Err(error) => {
                        view.message = crate::ui_format!("No se pudieron cargar las aplicaciones. {error}","Could not load apps. {error}")
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_live_transcription(&mut self, cx: &mut Context<Self>) {
        if !self.live_transcription.consent { return; }
        self.live_transcription.consent = false;
        if self.live_transcription.busy()
            || self.live_transcription.sources_pending
            || !self.server_online
            || !self.live_transcription.available
            || !self.live_transcription.mode_realtime
            || !self.live_transcription.key_available
        {
            return;
        }
        let Some(call) = self.meeting_ui.call.clone() else {
            return;
        };
        self.cancel_app_diagnostic();
        let view = &mut self.live_transcription;
        let source = view.source.clone();
        if source
            .as_ref()
            .is_some_and(|selected| !view.sources.contains(selected))
        {
            view.message = crate::i18n::text("Elige otra vez la aplicación de los participantes.").into();
            cx.notify();
            return;
        }
        view.generation = view.generation.wrapping_add(1);
        let generation = view.generation;
        let cancelled = Arc::new(AtomicBool::new(false));
        view.connecting = Some(cancelled.clone());
        view.phase = Phase::Connecting;
        view.sources_open = false;
        view.mic = Channel::default();
        view.participants = Channel::default();
        view.message = crate::i18n::text("Conectando con OpenAI Realtime…").into();
        let port = self.port;
        let target = call.clone();
        let connection_cancel = cancelled.clone();
        let task = cx
            .background_executor()
            .spawn(async move { Sessions::open(port, target, source, &connection_cancel) });
        cx.spawn(async move |this, cx| {
            let mut result = Some(task.await);
            let _ = this.update(cx, |this, cx| {
                let view = &mut this.live_transcription;
                if view.generation != generation
                    || view.phase != Phase::Connecting
                    || this.meeting_ui.call.as_deref() != Some(&call)
                {
                    return;
                }
                view.connecting = None;
                let Some(result) = result.take() else {
                    return;
                };
                match result {
                    Ok(sessions) => {
                        if let Err(error) = this.capture.send(&sessions.command(this.microphone_id.as_deref())) {
                            send_close(sessions, cx);
                            view.reset(&crate::ui_format!("No se pudo iniciar el audio. {error}","Could not start audio. {error}"));
                        } else {
                            view.worker_call = Some(call.clone());
                            view.sessions = Some(sessions);
                            view.phase = Phase::StartingCapture;
                            view.message = crate::i18n::text("Abriendo las fuentes de audio…").into();
                            this.watch_live_transcription(generation, Phase::StartingCapture, cx);
                        }
                    }
                    Err(error) => {
                        view.reset(&crate::ui_format!("No se pudo iniciar la transcripción. {error}","Could not start transcription. {error}"))
                    }
                }
                cx.notify();
            });
            if let Some(result) = result {
                if let Ok(sessions) = result {
                    cx.background_executor()
                        .spawn(async move {
                            sessions.close();
                        })
                        .await;
                }
                let _ = this.update(cx, |this, cx| {
                    let view = &mut this.live_transcription;
                    if view.generation == generation
                        && view.phase == Phase::Stopping
                        && cancelled.load(Ordering::Acquire)
                    {
                        view.reset(crate::i18n::text("Inicio de transcripción cancelado."));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn stop_live_transcription(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.live_transcription;
        match view.phase {
            Phase::Idle | Phase::Stopping => return,
            Phase::Connecting => {
                if let Some(cancelled) = &view.connecting {
                    cancelled.store(true, Ordering::Release);
                }
                view.phase = Phase::Stopping;
                view.message =
                    crate::i18n::text("Cancelando la conexión. El micrófono y la aplicación aún no están abiertos.")
                        .into();
            }
            _ => {
                let stopped = self.capture.send("stop_transcription");
                if let Some(sessions) = view.sessions.take() {
                    send_close(sessions, cx);
                }
                if stopped.is_ok() {
                    view.phase = Phase::Stopping;
                    view.message = crate::i18n::text("Deteniendo la transcripción…").into();
                    let generation = view.generation;
                    self.watch_live_transcription(generation, Phase::Stopping, cx);
                } else {
                    view.reset(crate::i18n::text("La transcripción terminó. El proceso de audio se desconectó."));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn on_live_transcription_event(&mut self, event: Value, cx: &mut Context<Self>) {
        let view = &mut self.live_transcription;
        if view.phase == Phase::Idle || view.phase == Phase::Connecting {
            return;
        }
        if event["callId"]
            .as_str()
            .is_some_and(|call| view.worker_call.as_deref() != Some(call))
        {
            return;
        }
        let tag = event["event"].as_str().unwrap_or_default();
        let channel = event["channel"].as_str();
        if channel.is_none() && matches!(tag, "transcription_stopped" | "transcription_error") {
            if let Some(sessions) = view.sessions.take() {
                send_close(sessions, cx);
            }
            view.reset(
                event["message"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .unwrap_or(crate::i18n::text("Transcripción detenida.")),
            );
        } else if view.phase != Phase::Stopping {
            match channel {
                Some("yo") => view.mic.update(&event),
                Some("cliente") => view.participants.update(&event),
                _ => {}
            }
            if tag == "transcription_retry" {
                view.message = crate::ui_format!("Transcripción interrumpida · reintento en {} s","Transcription interrupted · retrying in {} s", event["after_seconds"].as_u64().unwrap_or(0));
            } else if event["reason"] == "provider_reconnect" {
                view.message = crate::i18n::text("Transcripción reconectada · intervalo faltante marcado").into();
            }
            if tag == "transcription_started" {
                view.phase = Phase::Active;
                view.message = crate::i18n::text("Transcripción en vivo · OpenAI Realtime").into();
            }
        }
        if tag == "transcription_chunk" && event["hasText"] == true && view.phase == Phase::Active {
            self.refresh_live_transcript(cx);
        }
        cx.notify();
    }

    fn watch_live_transcription(&self, generation: u64, phase: Phase, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(12)).await;
            let _ = this.update(cx, |this, cx| {
                let view = &mut this.live_transcription;
                if view.generation != generation || view.phase != phase { return; }
                let _ = this.capture.send("stop_transcription");
                if let Some(sessions) = view.sessions.take() {
                    send_close(sessions, cx);
                }
                view.reset(if phase == Phase::StartingCapture {
                    crate::i18n::text("El proceso de audio no confirmó el inicio. Vuelve a elegir la fuente e inténtalo de nuevo.")
                } else {
                    crate::i18n::text("El proceso de audio no confirmó el cierre de la transcripción.")
                });
                cx.notify();
            });
        }).detach();
    }

    fn refresh_live_transcript(&mut self, cx: &mut Context<Self>) {
        if self.live_transcription.refreshing {
            self.live_transcription.refresh_pending = true;
            return;
        }
        let Some(call) = self.meeting_ui.call.clone() else {
            return;
        };
        let path = format!("/meeting-review/{call}");
        let port = self.port;
        self.live_transcription.refreshing = true;
        let task = cx
            .background_executor()
            .spawn(async move { request(port, "GET", &path, None) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.live_transcription.refreshing = false;
                if this.meeting_ui.call.as_deref() == Some(&call)
                    && let Ok(mut snapshot) = result
                    && snapshot["transcriptVersion"].as_u64()
                        > this.meeting_review["transcriptVersion"].as_u64()
                {
                    super::meeting_ui::order_transcript(&mut snapshot["segments"]);
                    for key in [
                        "segments",
                        "coverage",
                        "transcriptVersion",
                        "captureGaps",
                        "reviews",
                    ] {
                        this.meeting_review[key] = snapshot[key].clone();
                    }
                    cx.notify();
                }
                if std::mem::take(&mut this.live_transcription.refresh_pending) {
                    this.refresh_live_transcript(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn live_transcription_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let view = &self.live_transcription;
        let starting = matches!(view.phase, Phase::Connecting | Phase::StartingCapture);
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .rounded_lg()
            .bg(rgb(0xeaf2fb))
            .child(
                div()
                    .id("live-transcription-status")
                    .flex_1()
                    .min_w_0()
                    .role(Role::Status)
                    .aria_label(view.message.clone())
                    .text_sm()
                    .whitespace_normal()
                    .child(view.message.clone()),
            )
            .when(starting || view.phase == Phase::Active, |bar| {
                bar.child(
                    super::capture_ui::button("transcription-stop")
                        .debug_selector(|| "transcription-stop".into())
                        .flex_shrink_0()
                        .track_focus(&view.action_focus)
                        .aria_label(if starting {
                            crate::i18n::text("Cancelar inicio de transcripción")
                        } else {
                            crate::i18n::text("Detener transcripción")
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.stop_live_transcription(cx)))
                        .child(if starting {
                            crate::i18n::text("Cancelar inicio")
                        } else {
                            crate::i18n::text("Detener transcripción")
                        }),
                )
            })
    }

    pub(super) fn live_transcription_controls(
        &self,
        controls: &ScrollButtons,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = &self.live_transcription;
        let allow_sources = self.server_online && view.phase == Phase::Idle;
        let missing_source = view
            .source
            .as_ref()
            .is_some_and(|source| !view.sources.contains(source));
        let can_start = allow_sources
            && view.consent
            && view.available
            && view.mode_realtime
            && view.key_available
            && !view.sources_pending
            && !missing_source
            && self.meeting_ui.call.is_some();
        let route = view
            .source
            .as_ref()
            .map(|s| crate::ui_format!("{} · proceso {}","{} · process {}", s.name, s.pid))
            .unwrap_or_else(|| crate::i18n::text("Solo mi micrófono").into());
        div().rounded_lg().border_1().border_color(rgb(0xdbe5ef)).bg(rgb(0xffffff))
            .p_3().flex().flex_col().gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::text("Transcripción en vivo")))
            .when(!view.busy(), |box_| box_.child(div().text_sm().whitespace_normal()
                .child(crate::i18n::text("OpenAI Realtime recibe el micrófono y, si eliges una aplicación, todo el audio que reproduce esa aplicación. Puede generar costos. Actívalo con permiso de las personas presentes."))))
            .child(div().text_sm().whitespace_normal().child(crate::ui_format!("Fuente · {route}","Source · {route}")))
            .child(div().text_sm().whitespace_normal().child(crate::ui_format!("Micrófono · {}","Microphone · {}",self.label_microphone())))
            .when(!view.busy(), |box_| {
                let detail = if !self.server_online || !view.available { Some(crate::i18n::text("El puente de transcripción no está disponible en esta instancia.")) }
                    else if !view.key_available { Some(crate::i18n::text("Configura la clave de OpenAI en Configuración.")) }
                    else if !view.mode_realtime { Some(crate::i18n::text("Selecciona Realtime en Configuración y reinicia para aplicarlo.")) }
                    else { None };
                box_.when_some(detail, |box_, detail| box_.child(div().text_sm().whitespace_normal().child(detail)))
            })
            .when(allow_sources, |box_| box_.child(choice(controls.button("transcription-consent", cx).debug_selector(|| "transcription-consent".into()), crate::i18n::text("Autorizo enviar audio a OpenAI"), view.consent)
                .on_click(cx.listener(|this, _, _, cx| { this.live_transcription.consent = !this.live_transcription.consent; cx.notify(); }))
                .child(if view.consent { crate::i18n::text("✓ Autorizado · enviar audio a OpenAI") } else { crate::i18n::text("Autorizo enviar audio a OpenAI") })))
            .when(allow_sources, |box_| box_.child(controls.button("transcription-select-app", cx)
                .debug_selector(|| "transcription-select-app".into())
                .aria_expanded(view.sources_open).aria_label(crate::i18n::text("Elegir aplicación para audio de participantes"))
                .on_click(cx.listener(|this, _, _, cx| this.list_transcription_sources(cx)))
                .child(if view.sources_open { crate::i18n::text("Cerrar aplicaciones ▴") } else { crate::i18n::text("Elegir aplicación ▾") })))
            .when(allow_sources && view.source.is_some() && !missing_source, |box_| box_
                .child(controls.button("app-audio-probe",cx)
                    .on_click(cx.listener(|this,_,_,cx|this.toggle_app_diagnostic(cx)))
                    .child(if view.app_diagnostic_cancel.is_some() { crate::i18n::text("Cancelar prueba de aplicación") } else { crate::i18n::text("Probar audio de aplicación · 8 segundos") }))
                .child(div().id("app-audio-probe-status").role(Role::Status).text_sm().whitespace_normal().child(view.app_diagnostic_message.clone()))
                .when_some(view.app_diagnostic_peak, |box_,peak| box_.child(div().h(gpui::px(6.)).w(gpui::px(160.)).bg(rgb(0xe1e8f0))
                    .child(div().h_full().w(gpui::px(160. * peak.clamp(0.0,1.0))).bg(rgb(0x2865a5))))))
            .when(view.sources_open && allow_sources, |box_| box_
                .child(choice(controls.button("transcription-no-remote", cx), crate::i18n::text("Solo mi micrófono"), view.source.is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_app_diagnostic();
                        this.live_transcription.source = None;
                        this.live_transcription.sources_open = false;
                        this.capture_ui.buttons.focus_button("transcription-select-app".into(), window, cx);
                        cx.notify();
                    })).child(crate::i18n::text("Solo mi micrófono")))
                .when(view.sources_pending, |box_| box_.child(crate::i18n::text("Buscando aplicaciones compatibles…")))
                .when(!view.sources_pending && view.sources.is_empty(), |box_| box_.child(crate::i18n::text("Abre Discord o Zoom para seleccionar su audio.")))
                .children(view.sources.iter().enumerate().map(|(index, source)| {
                    let label = crate::ui_format!("{} · proceso {}","{} · process {}", source.name, source.pid);
                    let select = source.clone();
                    choice(controls.button(("transcription-app", index), cx), &label, view.source.as_ref() == Some(source))
                        .debug_selector(|| "transcription-app".into())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.cancel_app_diagnostic();
                            this.live_transcription.source = Some(select.clone());
                            this.live_transcription.sources_open = false;
                            this.capture_ui.buttons.focus_button("transcription-select-app".into(), window, cx);
                            cx.notify();
                        })).child(label)
                })))
            .when(can_start, |box_| box_.child(controls.button_with_focus("transcription-start".into(), view.action_focus.clone())
                .debug_selector(|| "transcription-start".into())
                .aria_label(crate::i18n::text("Iniciar transcripción con OpenAI"))
                .on_click(cx.listener(|this, _, _, cx| this.start_live_transcription(cx))).child(crate::i18n::text("Iniciar transcripción con OpenAI"))))
            .when(view.phase == Phase::Active || view.mic.turns != 0 || view.mic.error.is_some() || view.mic.gaps, |box_| {
                box_.child(channel_line(crate::i18n::text("Mi micrófono"), &view.mic))
            })
            .when(view.source.is_some() && (view.phase == Phase::Active || view.participants.turns != 0 || view.participants.error.is_some() || view.participants.gaps), |box_| {
                box_.child(channel_line(crate::i18n::text("Participantes"), &view.participants))
            })
            .when(!view.busy() && !view.message.is_empty(), |box_| box_.child(div().id("transcription-status").role(Role::Status)
                .aria_label(view.message.clone()).text_sm().whitespace_normal().child(view.message.clone())))
    }
}

fn channel_line(name: &str, channel: &Channel) -> gpui::Div {
    let coverage = if channel.gaps {
        crate::i18n::text(" · cobertura parcial")
    } else {
        ""
    };
    div()
        .whitespace_normal()
        .text_sm()
        .child(format!("{name} · {}{coverage}", channel.label()))
}

fn send_close(sessions: Sessions, cx: &Context<Demo>) {
    cx.background_executor()
        .spawn(async move {
            sessions.close();
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_transcription_requires_a_profile_and_explicit_opt_in() {
        let profile = std::ffi::OsStr::new("isolated-test-profile");
        let enabled = std::ffi::OsStr::new("1");
        assert!(!isolated_transcription_opt_in(None, None));
        assert!(!isolated_transcription_opt_in(Some(profile), None));
        assert!(!isolated_transcription_opt_in(None, Some(enabled)));
        assert!(!isolated_transcription_opt_in(Some(std::ffi::OsStr::new("")), Some(enabled)));
        assert!(!isolated_transcription_opt_in(Some(profile), Some(std::ffi::OsStr::new("true"))));
        assert!(isolated_transcription_opt_in(Some(profile), Some(enabled)));
    }
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    #[test]
    fn command_includes_only_selected_participant_source() {
        let mut sessions = Sessions {
            port: 3456,
            call: "meeting".into(),
            mic: "local".into(),
            participants: None,
        };
        let payload: Value = serde_json::from_str(&sessions.command(None)).unwrap();
        assert_eq!(payload["tokenYo"], "local");
        assert!(payload.get("participant").is_none());
        sessions.participants = Some((
            ApplicationSource {
                pid: 42,
                started: 43,
                name: "Discord".into(),
            },
            "remote".into(),
        ));
        let payload: Value = serde_json::from_str(&sessions.command(Some("selected-mic"))).unwrap();
        assert_eq!(payload["microphone_id"], "selected-mic");
        assert_eq!(
            payload["participant"],
            json!({"pid":42,"started":43,"tokenCliente":"remote"})
        );
    }
    #[test]
    fn silence_and_gaps_are_not_counted_as_transcribed_interventions() {
        let mut channel = Channel::default();
        channel.update(&json!({"event":"transcription_started"}));
        channel.update(&json!({"event":"transcription_chunk","hasText":false}));
        channel.update(&json!({"event":"transcription_gap"}));
        assert_eq!(channel.turns, 0);
        assert!(channel.gaps);
        channel.update(&json!({"event":"transcription_chunk","hasText":true}));
        assert_eq!(channel.turns, 1);
    }

    #[test]
    fn worker_events_update_the_live_meeting_in_normal_and_compact_windows() {
        use super::super::{
            gpui_interaction_tests::fixture_demo, meeting_ui::Stage, supervisor::CaptureUpdate,
        };
        use gpui::{TestAppContext, px, size};

        let (events, snapshot): (Vec<Value>, Value) = if let Some(dir) =
            std::env::var_os("GPUI_NATIVE_TRANSCRIPTION_FIXTURE")
        {
            let dir = std::path::PathBuf::from(dir);
            let events = std::fs::read_to_string(dir.join("events.ndjson")).unwrap();
            let snapshot = std::fs::read(dir.join("meeting-review.json")).unwrap();
            (
                events
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect(),
                serde_json::from_slice(&snapshot).unwrap(),
            )
        } else {
            let event =
                |tag, channel| json!({"event":tag,"channel":channel,"callId":"fixture-call"});
            let chunk = |channel| json!({"event":"transcription_chunk","channel":channel,"callId":"fixture-call","hasText":true});
            let events = vec![
                event("transcription_started", "yo"),
                event("transcription_started", "cliente"),
                chunk("yo"),
                chunk("cliente"),
                event("transcription_gap", "yo"),
                chunk("yo"),
                chunk("cliente"),
                event("transcription_stopped", "yo"),
                event("transcription_stopped", "cliente"),
                json!({"event":"transcription_stopped","callId":"fixture-call"}),
            ];
            let snapshot = json!({"transcriptVersion":4,"segments":[
                {"id":"second","speaker":crate::i18n::text("Participantes (identidad no verificada)"),"ts":200,"text":"Revisemos la entrega"},
                {"id":"first","speaker":"yo","ts":100,"text":"Confirmemos el siguiente hito"},
                {"id":"third","speaker":"yo","ts":300,"text":"Lo anoto en la pauta"},
                {"id":"fourth","speaker":crate::i18n::text("Participantes (identidad no verificada)"),"ts":400,"text":"Confirmado"}
            ]});
            (events, snapshot)
        };
        let call = events
            .iter()
            .find_map(|event| event["callId"].as_str())
            .unwrap();
        let mut expected_segments = snapshot["segments"].clone();
        super::super::meeting_ui::order_transcript(&mut expected_segments);
        assert!(
            expected_segments
                .as_array()
                .unwrap()
                .iter()
                .any(|segment| segment["speaker"] == "yo")
        );
        assert!(
            expected_segments
                .as_array()
                .unwrap()
                .iter()
                .any(|segment| segment["speaker"] == "Participantes (identidad no verificada)")
        );

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let path = format!("GET /meeting-review/{call} HTTP/1.1\r\n");
        let first_snapshot = json!({"transcriptVersion":1, "segments":[expected_segments[0]]});
        let server = std::thread::spawn(move || {
            use std::io::BufRead;
            for (index, snapshot) in [first_snapshot, snapshot].into_iter().enumerate() {
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                let stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(err)
                            if err.kind() == std::io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(err) => panic!("missing transcript request {}: {err}", index + 1),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(stream);
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                assert_eq!(request_line, path);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                }
                let reply = snapshot.to_string();
                write!(
                    reader.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });

        let mut app = TestAppContext::single();
        let progress = json!({"next":"active"});
        let (view, cx) = app.add_window_view(|_, cx| {
            let mut demo = fixture_demo(cx);
            demo.port = port;
            demo.server_online = true;
            demo.meeting_ui.call = Some(call.into());
            demo.meeting_ui.set_stage(Stage::Live);
            demo.meeting_review = json!({"transcriptVersion":0,
                "workflow":{"phase":"live","progress":progress},
                "agenda":{"objectives":[{"id":"next","text":"Confirmar la entrega"}]}
            });
            demo.live_transcription.update_readiness(Some(
                json!({"available":true,"provider":"openai","mode":"realtime","hasOpenAiKey":true}),
            ));
            demo
        });
        assert!(
            cx.debug_bounds("transcription-start").is_none(),
            "the regular build must stay gated"
        );
        let initial = events
            .iter()
            .position(|event| event["event"] == "transcription_started")
            .unwrap();
        cx.update(|_, app| view.update(app, |demo, cx| {
            // The test enters the worker state directly. No live launch, device or provider is used.
            demo.live_transcription.phase = Phase::StartingCapture;
            demo.live_transcription.worker_call = Some(call.into());
            demo.live_transcription.source = Some(ApplicationSource { pid: 42, started: 1, name: "Fuente sintética".into() });
            demo.update_capture(CaptureUpdate::Transcription(json!({"event":"transcription_chunk","callId":"old-call","channel":"yo","hasText":true})), cx);
            assert_eq!(demo.live_transcription.mic.turns, 0);
            demo.update_capture(CaptureUpdate::Transcription(events[initial].clone()), cx);
        }));
        for (width, height) in [(960., 720.), (420., 400.)] {
            cx.simulate_resize(size(px(width), px(height)));
            let stop = cx
                .debug_bounds("transcription-stop")
                .expect("stop button is visible while transcribing");
            assert!(stop.right() <= px(width) && stop.bottom() <= px(height));
        }
        cx.update(|_, app| {
            view.update(app, |demo, cx| {
                for event in &events[initial + 1..] {
                    if event["event"]
                        .as_str()
                        .is_some_and(|tag| tag.starts_with("transcription_"))
                    {
                        demo.update_capture(CaptureUpdate::Transcription(event.clone()), cx);
                    }
                }
                assert_eq!(demo.live_transcription.mic.turns, 2);
                assert!(demo.live_transcription.mic.gaps);
                assert_eq!(demo.live_transcription.participants.turns, 2);
                assert_eq!(
                    demo.live_transcription.mic.label(),
                    "Detenido · 2 intervenciones transcritas"
                );
                assert!(!demo.live_transcription.busy());
            })
        });
        cx.run_until_parked();
        server.join().unwrap();
        cx.run_until_parked();
        cx.update(|_, app| {
            let demo = view.read(app);
            assert_eq!(demo.meeting_review["segments"], expected_segments);
            assert_eq!(demo.meeting_review["workflow"]["progress"], progress);
        });
        assert!(cx.debug_bounds("transcription-stop").is_none());
        assert!(cx.debug_bounds("transcription-start").is_none());
    }

    #[test]
    fn participant_session_failure_closes_microphone_before_capture_starts() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for (path, field, expected, status, reply) in [
                (
                    "/native-transcription/start",
                    "channel",
                    "yo",
                    "200 OK",
                    r#"{"token":"fixture-mic"}"#,
                ),
                (
                    "/native-transcription/start",
                    "channel",
                    "cliente",
                    "503 Unavailable",
                    r#"{"error":"fixture failure"}"#,
                ),
                (
                    "/native-transcription/stop",
                    "token",
                    "fixture-mic",
                    "200 OK",
                    r#"{"stopped":true}"#,
                ),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut headers = Vec::new();
                while !headers.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    headers.push(byte[0]);
                }
                let headers = std::str::from_utf8(&headers).unwrap();
                assert!(headers.starts_with(&format!("POST {path} HTTP/1.1")));
                let length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["callId"], "meeting");
                assert_eq!(body[field], expected);
                if field == "channel" {
                    assert_eq!(body["consent"], true);
                    assert_eq!(body["provider"], "openai");
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });
        let source = ApplicationSource {
            pid: 42,
            started: 43,
            name: "Discord".into(),
        };
        let result = Sessions::open(
            port,
            "meeting".into(),
            Some(source),
            &AtomicBool::new(false),
        );
        assert!(result.is_err());
        server.join().unwrap();
    }
}


