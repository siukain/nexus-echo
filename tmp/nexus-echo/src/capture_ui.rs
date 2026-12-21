use crate::theme;
use super::{
    Demo,
    supervisor::{CapturePhase, CaptureUpdate, RecordingFiles},
};
#[path = "scrollbar.rs"]
mod scrollbar;
use gpui::{
    Context, Div, ElementId, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*,
    px, rgb,
};
use scrollbar::Scrollbar;
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, time::Instant};

pub(super) fn button(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    button_style(div(), id)
}

fn button_style(base: Div, id: impl Into<ElementId>) -> Stateful<Div> {
    base.id(id)
        .role(Role::Button)
        .focusable()
        .tab_stop(true)
        .min_h(px(32.))
        .px_3().py_1().text_sm()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::HOVER))
        .active(|s| s.bg(rgb(theme::SELECTED)).text_color(rgb(theme::TEXT)))
        .bg(rgb(theme::CONTROL))
        .cursor_pointer()
        .whitespace_normal()
        .focus_visible(|style| style.border_color(rgb(theme::ACCENT_HOVER)))
}

#[derive(Default)]
pub(super) struct ScrollButtons {
    pub scroll: ScrollHandle,
    bar: Scrollbar,
    focus: RefCell<HashMap<ElementId, FocusHandle>>,
}

fn select_field(control: Stateful<Div>, value: &str, open: bool) -> Stateful<Div> {
    control
        .aria_expanded(open)
        .bg(rgb(theme::SURFACE))
        .border_color(rgb(theme::EDGE))
        .hover(|style| style.bg(rgb(theme::HOVER)))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(div().min_w_0().truncate().child(value.to_owned()))
        .child(
            div()
                .flex_shrink_0()
                .text_color(rgb(theme::MUTED))
                .child(if open { "▴" } else { "▾" }),
        )
}

pub(super) fn choice(control: Stateful<Div>, label: &str, selected: bool) -> Stateful<Div> {
    control
        .role(Role::RadioButton)
        .aria_label(label.to_owned())
        .aria_toggled(if selected {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .bg(rgb(if selected { theme::SELECTED } else { theme::SURFACE }))
        .border_color(rgb(if selected { theme::ACCENT } else { theme::EDGE }))
        .hover(|style| style.bg(rgb(theme::HOVER)))
        .flex()
        .items_center()
        .gap_2()
        .flex_shrink_0()
        .child(
            div()
                .size(px(16.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(rgb(theme::ACCENT))
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |indicator| {
                    indicator.child(div().size(px(8.)).rounded_full().bg(rgb(theme::ACCENT)))
                }),
        )
}

impl ScrollButtons {
    pub fn scrollbar(&self, label: &'static str) -> impl IntoElement {
        self.bar.vertical(label, &self.scroll)
    }

    pub(super) fn button_with_focus(&self, id: ElementId, focus: FocusHandle) -> Stateful<Div> {
        let scroll = self.scroll.clone();
        let tracked = focus.clone();
        let base = div().on_children_prepainted(move |children, window, _| {
            if !tracked.is_focused(window) || !window.last_input_was_keyboard() {
                return;
            }
            let Some(first) = children.first() else {
                return;
            };
            let top = first.top() - px(10.);
            let bottom = children.last().unwrap_or(first).bottom() + px(10.);
            let viewport = scroll.bounds();
            if viewport.size.height <= px(0.) {
                return;
            }
            let shift = if top < viewport.top() {
                viewport.top() - top
            } else if bottom > viewport.bottom() {
                viewport.bottom() - bottom
            } else {
                return;
            };
            let target = scroll.offset().y + shift;
            let scroll = scroll.clone();
            window.on_next_frame(move |window, _| {
                let mut offset = scroll.offset();
                offset.y = target.clamp(-scroll.max_offset().y, px(0.));
                if offset != scroll.offset() {
                    scroll.set_offset(offset);
                    window.refresh();
                }
            });
        });
        button_style(base, id).track_focus(&focus)
    }

    fn focus_for(&self, id: ElementId, cx: &Context<Demo>) -> FocusHandle {
        self.focus
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    pub fn button(&self, id: impl Into<ElementId>, cx: &Context<Demo>) -> Stateful<Div> {
        let id = id.into();
        let focus = self.focus_for(id.clone(), cx);
        self.button_with_focus(id, focus)
    }

    pub fn focus_button(&self, id: ElementId, window: &mut Window, cx: &mut Context<Demo>) {
        self.focus_for(id, cx).focus(window, cx);
    }

    fn radio_keys(
        &self,
        group: &'static str,
        count: usize,
        cx: &Context<Demo>,
    ) -> impl Fn(&gpui::KeyDownEvent, &mut Window, &mut gpui::App) + 'static {
        let stops: Vec<_> = (0..count)
            .map(|index| self.focus_for((group, index).into(), cx))
            .collect();
        move |event, window, cx| {
            let Some(index) = stops.iter().position(|focus| focus.is_focused(window)) else {
                return;
            };
            let target = match event.keystroke.key.as_str() {
                "up" | "left" => (index + stops.len() - 1) % stops.len(),
                "down" | "right" => (index + 1) % stops.len(),
                "home" => 0,
                "end" => stops.len() - 1,
                _ => return,
            };
            stops[target].focus(window, cx);
            cx.stop_propagation();
        }
    }
}

pub(super) fn window_label(source: &Value) -> String {
    let title = source["title"].as_str().unwrap_or(crate::i18n::text("Ventana sin título"));
    match source["application"].as_str() {
        Some(app) => format!("{title} · {app}"),
        None => title.into(),
    }
}

fn level_view(levels:&Value)->Div {
    let en=crate::i18n::english();
    let usage=&levels["usage"];
    div().flex().flex_col().gap_1().text_sm()
        .children([("mic","Mic"),("app","App")].into_iter().filter_map(|(channel,label)|{
            let sample=&levels[channel];
            let raw=sample["peak"].as_u64()?.min(32768);
            let db=20.*(raw.max(1) as f32/32768.).log10();
            let quiet=sample["quiet"].as_u64().unwrap_or(0);
            let status=if quiet>=10 {if en {"Check silence"}else{"Revisar silencio"}}else if raw>=32760 {if en {"Clipping"}else{"Saturación"}}else{""};
            let seconds=sample["activeMs"].as_u64().unwrap_or(0)/1000;
            Some(div().flex().flex_wrap().items_center().gap_2()
                .child(label).child(theme::meter(((db+60.)/60.).clamp(0.,1.)))
                .child(if raw==0 {"−∞ dBFS".to_owned()}else{format!("{db:.0} dBFS")})
                .child(format!("{} {seconds} s",if en {"Signal"}else{"Señal"}))
                .child(div().text_color(rgb(theme::WARNING)).child(status)))
        }))
        .child(div().text_color(rgb(theme::MUTED)).child(format!("{} · CPU {}% · {} {} MiB",if en {"Capture"}else{"Captura"},usage["cpu"],if en {"Peak RAM"}else{"RAM máx."},usage["peakMiB"])))
}

pub(super) struct CaptureUi {
    diagnostic: super::diagnostic::Diagnostic,
    diagnostic_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    diagnostic_message: String,
    levels: Value,
    pub local_whisper:bool,
    pub speech_status:String,
    speech_tick:Option<Instant>,
    pub interruption:String,
    pub phase: CapturePhase,
    pub latest: Option<RecordingFiles>,
    history: Vec<Value>,
    history_busy: bool,
    pub selector_focus: FocusHandle,
    pub cancel_focus: FocusHandle,
    pub stop_focus: FocusHandle,
    pub start_focus: FocusHandle,
    pub technical: bool,
    pub windows_loading: bool,
    pub buttons: ScrollButtons,
    window_choices: ScrollButtons,
    microphone_choices: ScrollButtons,
    microphone_focus: FocusHandle,
    microphones_loading: bool,
    microphones_open: bool,
    pub(crate) experimental: bool,
    legacy_encoder: bool,
    source: String,
    microphone: String,
    started: Option<Instant>,
    cancel_export_requested: bool,
    #[cfg(target_os = "macos")]
    focus_native_confirmation: bool,
    #[cfg(target_os = "macos")]
    system_audio: bool,
}

impl CaptureUi {
    pub fn new(cx: &Context<Demo>) -> Self {
        Self {
            diagnostic: Default::default(),
            diagnostic_cancel: None,
            diagnostic_message: String::new(),
            levels: Value::Null,local_whisper:false,speech_tick:None,speech_status:String::new(),interruption:String::new(),
            phase: CapturePhase::Idle,
            latest: None,
            history: vec![],
            history_busy: false,
            selector_focus: cx.focus_handle().tab_stop(true),
            cancel_focus: cx.focus_handle().tab_stop(true),
            stop_focus: cx.focus_handle().tab_stop(true),
            start_focus: cx.focus_handle().tab_stop(true),
            technical: false,
            windows_loading: false,
            source: String::new(),
            microphone: String::new(),
            buttons: ScrollButtons::default(),
            microphones_loading: false,
            window_choices: ScrollButtons::default(),
            microphone_choices: ScrollButtons::default(),
            microphone_focus: cx.focus_handle().tab_stop(true),
            microphones_open: false,
            experimental: false,
            legacy_encoder: false,
            started: None,
            cancel_export_requested: false,
            #[cfg(target_os = "macos")]
            focus_native_confirmation: false,
            #[cfg(target_os = "macos")]
            system_audio: false,
        }
    }

    pub fn delayed(&self)->bool{
        self.local_whisper && self.phase==CapturePhase::Recording && self.speech_tick.or(self.started).is_some_and(|t|t.elapsed().as_secs()>18)
    }
    pub fn in_call(&self) -> bool {
        matches!(
            self.phase,
            CapturePhase::Starting | CapturePhase::Recording | CapturePhase::Pausing | CapturePhase::Paused | CapturePhase::Stopping
        )
    }

    pub fn busy(&self) -> bool {
        self.phase != CapturePhase::Idle
    }
}

impl Demo {
    fn toggle_microphone_diagnostic(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.capture_ui.diagnostic_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            self.capture_ui.diagnostic.cancel();
            self.capture_ui.diagnostic_message = crate::i18n::text("Diagnóstico cancelado").into();
            cx.notify(); return;
        }
        let Some(generation) = self.capture_ui.diagnostic.begin() else { return };
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.capture_ui.diagnostic_cancel = Some(cancel.clone());
        self.capture_ui.diagnostic_message = crate::ui_format!("Probando {} durante ocho segundos…","Testing {} for eight seconds…", self.label_microphone());
        let microphone_id = self.microphone_id.clone();
        let provider = self.preflight_provider();
        let directory = super::pilot_profile().join("recordings");
        let task = cx.background_executor().spawn(async move {
            let storage = super::diagnostic::storage(&directory);
            let microphone = super::diagnostic::microphone(cancel, microphone_id);
            (microphone, storage)
        });
        cx.spawn(async move |this, cx| {
            let (result, storage) = task.await;
            let _ = this.update(cx, |this, cx| {
                if !this.capture_ui.diagnostic.finish(generation, result.is_ok() && storage.is_ok()) { return; }
                this.capture_ui.diagnostic_cancel = None;
                this.capture_ui.diagnostic_message = match result {
                    Ok(peak) if peak < 0.001 => crate::i18n::text("Sin señal todavía. Habla y vuelve a probar.").into(),
                    Ok(peak) => crate::ui_format!("Micrófono · nivel máximo {:.1} dBFS","Microphone · peak {:.1} dBFS",20.0*peak.log10()),
                    Err(error) => error,
                };
                let disk = match storage {
                    Ok(bytes) => crate::ui_format!("Escritura confirmada · {:.1} GiB libres; el consumo por hora aún no está medido.","Write confirmed · {:.1} GiB free. Hourly usage has not been measured.",bytes as f64 / 1_073_741_824.0),
                    Err(error) => error,
                };
                this.capture_ui.diagnostic_message = format!("{} · {} · {}", this.capture_ui.diagnostic_message, disk, provider);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    fn invalidate_microphone_diagnostic(&mut self) {
        if let Some(cancel) = self.capture_ui.diagnostic_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        self.capture_ui.diagnostic.cancel();
        self.capture_ui.diagnostic_message.clear();
    }
    pub(super) fn label_microphone(&self) -> &str {
        self.microphone_id
            .as_deref()
            .and_then(|id| {
                self.microphones
                    .iter()
                    .find(|mic| mic["id"].as_str() == Some(id))
                    .and_then(|mic| mic["name"].as_str())
            })
            .unwrap_or(if self.microphone_id.is_some() {
                crate::i18n::text("Micrófono seleccionado")
            } else {
                crate::i18n::text("Predeterminado del sistema")
            })
    }

    pub(super) fn update_capture(&mut self, event: CaptureUpdate, cx: &mut Context<Self>) {
        match event {
            CaptureUpdate::Levels(levels)=>if self.capture_ui.phase==CapturePhase::Recording { self.capture_ui.levels=levels; },
            CaptureUpdate::LocalSpeech(call,message)=>if self.meeting_ui.call.as_ref()==Some(&call){self.capture_ui.speech_tick=Some(Instant::now());self.capture_ui.speech_status=message;},
            CaptureUpdate::Interrupted(id,error)=>{
                self.update_capture(CaptureUpdate::Phase(CapturePhase::Idle,error.clone()),cx);
                self.capture_ui.interruption=format!("Captura interrumpida · {error}");
                self.show_meeting_stage(super::meeting_ui::Stage::Review);
                if self.capture.send_for_recording("recover",&id).is_ok(){
                    self.capture_ui.phase=CapturePhase::Recovering;
                    self.capture_status="Verificando segmentos guardados…".into();
                }
            }
            CaptureUpdate::Transcription(event) => self.on_live_transcription_event(event, cx),
            CaptureUpdate::Windows(windows) if self.selection.open => {
                self.capture_ui.windows_loading = false;
                self.selection.set_windows(windows);
                self.capture_status = if self.selection.windows.is_empty() {
                    crate::i18n::text("No se encontraron ventanas disponibles.").into()
                } else {
                    crate::ui_format!("{} ventanas disponibles","{} windows available", self.selection.windows.len())
                };
            }
            CaptureUpdate::Windows(_) => {}
            CaptureUpdate::Microphones(mics) => {
                self.capture_ui.microphones_loading = false;
                self.microphones = mics;
                self.capture_status = crate::ui_format!("{} micrófonos disponibles","{} microphones available", self.microphones.len());
            }
            CaptureUpdate::Latest(files) => self.capture_ui.latest = files,
            CaptureUpdate::Phase(phase, message) => {
                let previous = self.capture_ui.phase;
                self.capture_ui.phase = phase;
                self.capture_status = message;
                #[cfg(target_os = "macos")]
                if phase == CapturePhase::Selected {
                    self.capture_ui.source = crate::i18n::text("Ventana elegida en macOS").into();
                    self.capture_ui.focus_native_confirmation = previous != CapturePhase::Selected;
                }
                if phase == CapturePhase::Recording && self.capture_ui.started.is_none() {
                    self.capture_ui.levels=Value::Null;
                    self.capture_ui.interruption.clear();
                    self.capture_ui.speech_status.clear();
                    self.capture_ui.speech_tick=None;
                    self.capture_ui.started = Some(Instant::now());
                    self.show_meeting_stage(super::meeting_ui::Stage::Live);
                } else if phase == CapturePhase::Idle {
                    #[cfg(target_os = "macos")]
                    { self.capture_ui.system_audio=false; self.capture_ui.local_whisper=false; }
                    if self.capture_ui.started.take().is_some() {
                        self.capture_ui
                            .buttons
                            .scroll
                            .set_offset(Default::default());
                        self.meeting_ui
                            .capture_ended(previous == CapturePhase::Stopping);
                    }
                    self.capture_ui.cancel_export_requested = false;
                    self.capture_ui.windows_loading = false;
                    self.capture_ui.microphones_loading = false;
                }
            }
            CaptureUpdate::Status(message) => self.capture_status = message,
        }
    }

    pub(super) fn cancel_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.cancel();
        self.capture_ui.windows_loading = false;
        self.capture_status = crate::i18n::text("Selección cancelada").into();
        self.capture_ui.selector_focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_capture_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        #[cfg(target_os = "macos")]
        if self.capture_ui.phase == CapturePhase::Selected {
            self.capture_command("stop", CapturePhase::Stopping, crate::i18n::text("Cancelando selección…"), cx);
            return true;
        }
        if self.selection.open {
            self.cancel_window(window, cx);
            return true;
        }
        if self.capture_ui.microphones_open {
            self.capture_ui.microphones_open = false;
            self.capture_ui.microphone_focus.focus(window, cx);
            cx.notify();
            return true;
        }
        false
    }

    #[cfg(target_os = "macos")]
    pub(super) fn focus_native_capture_confirmation(&mut self, window: &mut Window) {
        if std::mem::take(&mut self.capture_ui.focus_native_confirmation)
            && self.capture_ui.phase == CapturePhase::Selected
        {
            let focus = self.capture_ui.start_focus.clone();
            window.on_next_frame(move |window, cx| focus.focus(window, cx));
        }
    }

    #[cfg(target_os = "macos")]
    fn check_storage(&mut self, cx: &mut Context<Self>) {
        let Some(generation)=self.capture_ui.diagnostic.begin() else {return};
        self.capture_ui.diagnostic_message = if crate::i18n::english() {"Checking…"} else {"Comprobando…"}.into();
        let task = cx.background_executor().spawn(async {
            super::diagnostic::storage(&crate::pilot_profile().join("recordings"))
        });
        cx.spawn(async move |this,cx| {
            let result = task.await;
            let _ = this.update(cx, |this,cx| {
                if !this.capture_ui.diagnostic.finish(generation,result.is_ok()) {return}
                this.capture_ui.diagnostic_message=match result {
                    Ok(bytes)=>crate::ui_format!("Escritura verificada · {:.1} GiB libres","Write verified · {:.1} GiB free", bytes as f64/1073741824.),
                    Err(e)=>e,
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn select_native_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture_ui.busy() {
            return;
        }
        match self.capture.select_native_window() {
            Ok(()) => {
                self.capture_ui.phase = CapturePhase::Starting;
                self.capture_ui.source = crate::i18n::text("Selector de macOS").into();
                self.capture_ui.microphone = if self.capture_ui.system_audio {
                    if crate::i18n::english() { "Default + app audio" } else { "Predeterminado + audio de la app" }
                } else { crate::i18n::text("Predeterminado del sistema") }.into();
                self.capture_status = crate::i18n::text("Elige una ventana en el selector de macOS.").into();
                self.capture_ui.stop_focus.focus(window, cx);
            }
            Err(error) => self.capture_status = error,
        }
        cx.notify();
    }

    #[cfg(target_os = "macos")]
    fn start_native_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture_ui.phase != CapturePhase::Selected {
            return;
        }
        let call=if self.capture_ui.local_whisper {
            if self.models["transcriptionMode"]["active"]=="realtime" {
                self.capture_status="Selecciona Whisper local en Configuración y reinicia la app.".into();cx.notify();return;
            }
            if !self.server_online || self.meeting_ui.call.is_none() {
                self.capture_status="Espera al servidor local antes de iniciar Whisper.".into();cx.notify();return;
            }
            self.meeting_ui.call.as_deref()
        } else {None};
        match self.capture.start_native_window(self.capture_ui.system_audio,call,self.port) {
            Ok(()) => {
                self.capture_ui.phase = CapturePhase::Starting;
                self.capture_status = crate::i18n::text("Preparando grabación…").into();
                self.capture_ui.stop_focus.focus(window, cx);
            }
            Err(error) => self.capture_status = error,
        }
        cx.notify();
    }

    fn start_capture(&mut self, experimental: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture_ui.busy() || self.capture_ui.microphones_loading {
            return;
        }
        self.invalidate_microphone_diagnostic();
        let Ok(source) = self.selection.selected() else {
            return;
        };
        let result = if experimental {
            self.capture
                .start_openscreen(source, self.microphone_id.as_deref())
        } else {
            self.capture.start_window(source, self.microphone_id.as_deref(), self.capture_ui.legacy_encoder)
        };
        match result {
            Ok(()) => {
                self.capture_ui.source = window_label(source);
                self.capture_ui.microphone = self.label_microphone().into();
                self.selection.cancel();
                self.capture_ui.microphones_open = false;
                self.capture_ui.phase = CapturePhase::Starting;
                self.capture_status = crate::i18n::text("Preparando captura…").into();
                self.capture_ui.stop_focus.focus(window, cx);
            }
            Err(error) => self.capture_status = error,
        }
        cx.notify();
    }

    fn capture_command(
        &mut self,
        command: &'static str,
        phase: CapturePhase,
        message: &str,
        cx: &mut Context<Self>,
    ) {
        let result = if matches!(command, "recover" | "export" | "export_partial") {
            let Some(latest) = &self.capture_ui.latest else {
                return;
            };
            self.capture.send_for_recording(command, &latest.id)
        } else {
            self.capture.send(command)
        };
        match result {
            Ok(()) => {
                self.capture_ui.phase = phase;
                self.capture_status = message.into();
                self.capture_ui.cancel_export_requested = command == "cancel_export";
            }
            Err(error) => self.capture_status = error,
        }
        cx.notify();
    }

    pub(crate) fn stop_from_panel(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if self.capture_ui.phase == CapturePhase::Selected {
            self.capture_command(
                "stop",
                CapturePhase::Stopping,
                crate::i18n::text("Cancelando selección…"),
                cx,
            );
            return;
        }
        if matches!(
            self.capture_ui.phase,
            CapturePhase::Starting | CapturePhase::Recording | CapturePhase::Paused
        ) {
            self.stop_live_transcription(cx);
            self.capture_command(
                "stop",
                CapturePhase::Stopping,
                crate::i18n::text("Deteniendo captura…"),
                cx,
            );
        } else if self.live_transcription.busy() {
            self.stop_live_transcription(cx)
        }
    }
    pub(super) fn toggle_capture_pause(&mut self, cx: &mut Context<Self>) {
        if self.capture_ui.experimental { return; }
        if self.capture_ui.phase == CapturePhase::Paused {
            self.capture_command("resume", CapturePhase::Starting, crate::i18n::text("Revalidando fuentes…"), cx);
        } else if self.capture_ui.phase == CapturePhase::Recording {
            self.stop_live_transcription(cx);
            self.capture_command("pause", CapturePhase::Pausing, crate::i18n::text("Confirmando segmento…"), cx);
        }
    }

    pub(super) fn capture_bar(&self, cx: &Context<Self>) -> Stateful<Div> {
        self.capture_status_bar(false, cx)
    }

    pub(super) fn capture_status_bar(&self, hide_source: bool, cx: &Context<Self>) -> Stateful<Div> {
        let phase = self.capture_ui.phase;
        let elapsed = self
            .capture_ui
            .started
            .map(|start| start.elapsed().as_secs())
            .unwrap_or(0);
        let title = match phase {
            CapturePhase::Starting => crate::i18n::text("Preparando captura").into(),
            #[cfg(target_os = "macos")]
            CapturePhase::Selected => crate::i18n::text("Ventana seleccionada").into(),
            CapturePhase::Recording => {
                crate::ui_format!("Grabando · {:02}:{:02}","Recording · {:02}:{:02}", elapsed / 60, elapsed % 60)
            }
            CapturePhase::Pausing => crate::i18n::text("Confirmando pausa").into(),
            CapturePhase::Paused => crate::i18n::text("Grabación pausada").into(),
            CapturePhase::Stopping => crate::i18n::text("Deteniendo captura").into(),
            CapturePhase::Recovering => crate::i18n::text("Recuperando grabación").into(),
            CapturePhase::Exporting => crate::i18n::text("Exportando grabación").into(),
            CapturePhase::Idle if self.capture_status == "Grabación detenida" => {
                crate::i18n::text("Captura detenida").into()
            }
            CapturePhase::Idle => crate::i18n::text("Captura inactiva").into(),
        };
        let active_source = matches!(
            phase,
            CapturePhase::Starting | CapturePhase::Recording | CapturePhase::Pausing | CapturePhase::Paused | CapturePhase::Stopping
        );
        #[cfg(target_os = "macos")]
        let selected = phase == CapturePhase::Selected;
        #[cfg(not(target_os = "macos"))]
        let selected = false;
        let stop_label = if selected {
            crate::i18n::text("Cancelar selección")
        } else if phase == CapturePhase::Starting {
            crate::i18n::text("Cancelar inicio")
        } else {
            crate::i18n::text("Detener")
        };
        div()
            .id("capture-bar")
            .flex_shrink_0()
            .p_2()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .flex()
            .when(selected, |bar| bar.flex_wrap())
            .items_start()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("capture-state").flex().items_center().gap_2().text_sm()
                            .child(div().size(px(8.)).rounded_full().bg(rgb(match phase {CapturePhase::Recording=>theme::DANGER,CapturePhase::Paused=>theme::WARNING,_=>theme::MUTED})))
                            .role(Role::Status)
                            .aria_label(title.clone())
                            .child(title),
                    )
                    .when(phase==CapturePhase::Recording && self.capture_ui.levels.is_object(),|v|v.child(level_view(&self.capture_ui.levels)))
                    .when(!hide_source && active_source && !self.capture_ui.levels.is_object(), |view| {
                        view.child(
                            div()
                                .text_sm()
                                .truncate()
                                .child(self.capture_ui.source.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .truncate()
                                .child(crate::ui_format!("Micrófono: {}","Microphone: {}", self.capture_ui.microphone)),
                        )
                    }),
            )
            .when(selected, |bar| {
                #[cfg(target_os = "macos")]
                let bar =
                    bar.child(
                        button("native-capture-start")
                            .debug_selector(|| "native-capture-start".into())
                            .track_focus(&self.capture_ui.start_focus)
                            .aria_label(crate::i18n::text("Grabar ventana seleccionada"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_native_capture(window, cx)
                            }))
                            .child(crate::i18n::text("Grabar")),
                    );
                bar
            })
            .when(cfg!(windows) && !self.capture_ui.experimental && matches!(phase, CapturePhase::Recording | CapturePhase::Paused), |bar| {
                bar.child(button("capture-pause")
                    .aria_label(if phase == CapturePhase::Paused { crate::i18n::text("Reanudar grabación") } else { crate::i18n::text("Pausar grabación") })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_capture_pause(cx);
                    }))
                    .child(if phase == CapturePhase::Paused { crate::i18n::text("Reanudar") } else { crate::i18n::text("Pausar") }))
            })
            .when(
                selected || matches!(phase, CapturePhase::Starting | CapturePhase::Recording | CapturePhase::Paused),
                |bar| {
                    bar.child(
                        button("stop")
                            .debug_selector(|| "stop".into())
                            .track_focus(&self.capture_ui.stop_focus)
                            .aria_label(stop_label)
                            .flex_shrink_0()
                            .bg(rgb(theme::DANGER_BG)).text_color(rgb(theme::DANGER)).border_color(rgb(theme::DANGER))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stop_from_panel(cx);
                            }))
                            .child(stop_label),
                    )
                },
            )
            .when(
                phase == CapturePhase::Exporting && !self.capture_ui.cancel_export_requested,
                |bar| {
                    bar.child(
                        button("cancel-export")
                            .aria_label(crate::i18n::text("Cancelar exportación"))
                            .flex_shrink_0()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.capture_command(
                                    "cancel_export",
                                    CapturePhase::Exporting,
                                    crate::i18n::text("Cancelando exportación…"),
                                    cx,
                                );
                            }))
                            .child(crate::i18n::text("Cancelar exportación")),
                    )
                },
            )
    }

    #[cfg(target_os = "macos")]
    pub(super) fn capture_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let helper_installed = super::supervisor::CaptureClient::native_window_helper_installed();
        let en = crate::i18n::english();

        let idle = matches!(self.capture_status.as_str(), "" | "Captura inactiva" | "Capture idle");
        div().p_4().rounded_lg().bg(rgb(theme::SURFACE)).flex().flex_col().gap_2()
            .border_1().border_color(rgb(theme::EDGE))
            .child(theme::section("\u{e8a7}",if en {"Recording"} else {"Grabación"}))
            .child(div().text_sm().text_color(rgb(theme::MUTED)).whitespace_normal().child(if en {
                "Choose a window first. Recording starts only after you confirm."
            } else { "Elige una ventana. La grabación empieza cuando confirmes." }))
            .child(self.audio_inputs(cx))
            .when(!self.capture_ui.busy(), |v| {
                let active=self.capture_ui.local_whisper;
                let label=if en {"Transcribe on this Mac · Spanish (Chile)"} else {"Transcribir en este Mac · Español (Chile)"};
                v.child(button("whisper-local").role(Role::Switch).aria_label(label)
                    .aria_toggled(if active {gpui::Toggled::True}else{gpui::Toggled::False})
                    .when(active,|v|v.border_color(rgb(theme::ACCENT)).bg(rgb(theme::SELECTED)))
                    .child(format!("{}  {label}",if active {"●"}else{"○"}))
                    .on_click(cx.listener(move |this,_,_,cx|{if !this.capture_ui.busy(){this.capture_ui.local_whisper=!active;cx.notify();}})))
                    .when(active,|v|v.child(div().text_sm().whitespace_normal().text_color(rgb(theme::WARNING))
                        .child(if en {"Ask for consent first. Audio is transcribed on this Mac and the text is saved with the meeting."}else{"Pide permiso antes de grabar. El audio se transcribe en este Mac y el texto se guarda con la reunión."})))
            })
            .child(self.storage_button(cx))
            .when(!idle, |v| v.child(div().id("macos-capture-status").role(Role::Status)
                .text_sm().whitespace_normal().child(crate::i18n::status(&self.capture_status))))
            .when(!helper_installed, |view| {
                view.child(crate::i18n::text("El asistente de captura de macOS no está instalado en esta versión."))
            })
            .when(helper_installed && !self.capture_ui.busy(), |view| {
                view.child(
                    button("native-capture-select").bg(rgb(theme::ACCENT)).text_color(rgb(theme::CANVAS))
                        .mt_1().py_2().flex().gap_2().items_center().justify_center().font_weight(gpui::FontWeight::SEMIBOLD)
                        .hover(|s|s.bg(rgb(theme::ACCENT_HOVER))).child(theme::icon("\u{e8a7}").text_color(rgb(theme::CANVAS)))
                        .track_focus(&self.capture_ui.selector_focus)
                        .aria_label(crate::i18n::text("Elegir ventana con el selector de macOS"))
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.select_native_capture(window, cx)
                            }),
                        )
                        .child(crate::i18n::text("Elegir ventana")),
                )
            })
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn capture_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let selector = &self.selection;
        let buttons = &self.capture_ui.buttons;
        let window_value = selector
            .selected
            .as_ref()
            .map(window_label)
            .unwrap_or_else(|| crate::i18n::text("Selecciona una ventana…").into());
        div()
            .flex_shrink_0()
            .p_4().border_1().border_color(rgb(theme::EDGE))
            .bg(rgb(theme::SURFACE))
            .rounded_lg()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).flex().items_center().gap_2().child(theme::icon("\u{e7f4}").text_color(rgb(theme::HINT))).child(crate::i18n::text("Fuentes de grabación")))
            .when(!self.capture_ui.busy(), |panel| panel
                .child(div().text_sm().text_color(rgb(theme::MUTED)).child(crate::i18n::text("Prueba local del micrófono predeterminado: no guarda ni transmite audio.")))
                .child(button("diagnostic-microphone").on_click(cx.listener(|this, _, _, cx| this.toggle_microphone_diagnostic(cx)))
                    .child(if self.capture_ui.diagnostic_cancel.is_some() { crate::i18n::text("Cancelar prueba") } else { crate::i18n::text("Probar micrófono · 8 segundos") }))
                .when(!self.capture_ui.diagnostic_message.is_empty(),|v|v.child(div().id("diagnostic-status").role(Role::Status).text_sm().child(crate::i18n::status(&self.capture_ui.diagnostic_message)))))
            .when(
                !matches!(self.capture_status.as_str(), "Captura inactiva" | "Capture idle") && !self.capture_status.is_empty(),
                |panel| {
                    panel.child(
                        div()
                            .id("capture-feedback")
                            .role(Role::Status)
                            .text_sm()
                            .whitespace_normal()
                            .aria_label(crate::i18n::status(&self.capture_status))
                            .child(crate::i18n::status(&self.capture_status)),
                    )
                },
            )
            .when(!self.capture_ui.busy(), |panel| {
                panel
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::i18n::text("Ventana")),
                    )
                    .child(select_field(
                        buttons
                            .button_with_focus(
                                "list-windows".into(),
                                self.capture_ui.selector_focus.clone(),
                            )
                            .debug_selector(|| "list-windows".into())
                            .aria_label(crate::ui_format!("Ventana: {window_value}","Window: {window_value}"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.selection.open {
                                    this.cancel_window(window, cx);
                                    return;
                                }
                                if this.capture_ui.windows_loading
                                    || this.capture_ui.microphones_loading
                                {
                                    return;
                                }
                                this.capture_ui.microphones_open = false;
                                this.selection.refresh();
                                this.capture_ui
                                    .window_choices
                                    .scroll
                                    .set_offset(Default::default());
                                this.capture_ui.windows_loading = true;
                                this.capture_status = crate::i18n::text("Buscando ventanas…").into();
                                if let Err(error) = this.capture.send("list_windows") {
                                    this.capture_ui.windows_loading = false;
                                    this.capture_status = error;
                                }
                                this.capture_ui.cancel_focus.focus(window, cx);
                                cx.notify();
                            })),
                        &window_value,
                        selector.open,
                    ).when(selector.selected.is_none(),|button|button.bg(rgb(theme::SELECTED)).border_color(rgb(theme::ACCENT)).text_color(rgb(theme::TEXT))))
                    .when(selector.open, |panel| panel.child(self.window_picker(cx)))
                    .when(selector.selected.is_some(), |panel| {
                        panel
                            .child(
                                div()
                                    .mt_1()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(crate::i18n::text("Motor de captura")),
                            )
                            .child(
                                div()
                                    .id("capture-engine")
                                    .role(Role::RadioGroup)
                                    .aria_label(crate::i18n::text("Motor de captura"))
                                    .on_key_down(buttons.radio_keys("capture-engine-option", 3, cx))
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(
                                        [(false, false, crate::i18n::text("Estándar")), (false, true, crate::i18n::text("Motor anterior")), (true, false, "OpenScreen · experimental")]
                                            .into_iter()
                                            .enumerate()
                                            .map(|(index, (experimental, legacy, label))| {
                                                choice(
                                                    buttons.button(
                                                        ("capture-engine-option", index),
                                                        cx,
                                                    ),
                                                    label,
                                                    self.capture_ui.experimental == experimental && self.capture_ui.legacy_encoder == legacy,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.capture_ui.experimental = experimental;
                                                    this.capture_ui.legacy_encoder = legacy;
                                                    this.capture_ui.microphones_open = false;
                                                    cx.notify();
                                                }))
                                                .child(label)
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(crate::i18n::text("Micrófono")),
                            )
                            .child(self.microphone_picker(cx))
                            .child(
                                buttons
                                    .button_with_focus(
                                        "start".into(),
                                        self.capture_ui.start_focus.clone(),
                                    )
                                    .aria_label(crate::i18n::text("Empezar reunión"))
                                    .debug_selector(|| "start".into())
                                    .flex().justify_center().items_center().gap_2().py_2().font_weight(gpui::FontWeight::SEMIBOLD).child(theme::icon("\u{e768}").text_color(rgb(theme::CANVAS)))
                                    .bg(rgb(theme::ACCENT))
                                    .border_color(rgb(theme::ACCENT))
                                    .text_color(rgb(theme::CANVAS))
                                    .hover(|style| style.bg(rgb(theme::ACCENT_HOVER)))
                                    .focus_visible(|style| style.border_color(rgb(theme::ACCENT_HOVER)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.start_capture(this.capture_ui.experimental, window, cx)
                                    }))
                                    .child(crate::i18n::text("Empezar reunión")),
                            )
                    })
            })
    }

    fn open_history(&mut self, cx: &mut Context<Self>) {
        if self.capture_ui.busy() || self.capture_ui.history_busy {return;}
        if !self.capture_ui.history.is_empty() {
            self.capture_ui.history.clear(); cx.notify(); return;
        }
        self.capture_ui.history_busy=true;
        let task=cx.background_executor().spawn(async { crate::client_memory::integration("history",None) });
        cx.spawn(async move |this,cx| {
            let result=task.await;
            let _=this.update(cx, |this,cx| {
                this.capture_ui.history_busy=false;
                if this.capture_ui.busy() {return;}
                match result {
                    Ok(value)=> {
                        this.capture_ui.history=value["rows"].as_array().cloned().unwrap_or_default();
                        this.capture_status=crate::ui_format!("Grabaciones recientes · {}","Recent recordings · {}",this.capture_ui.history.len());
                    }
                    Err(e)=>this.capture_status=e,
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn recording_actions(&self, cx: &Context<Self>) -> impl IntoElement {
        let buttons = &self.capture_ui.buttons;
        div()
            .min_w_0()
            .flex_shrink_0()
            .p_3()
            .rounded_lg()
            .bg(rgb(theme::SURFACE))
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().child(crate::i18n::text("Grabación local")))
            .when(!self.capture_ui.busy(), |v| v.child(buttons.button("recording-history",cx)
                .on_click(cx.listener(|this,_,_,cx| this.open_history(cx)))
                .child(match (self.capture_ui.history.is_empty(),crate::i18n::english()) {
                    (true,false)=>"Ver historial", (false,false)=>"Cerrar historial",
                    (true,true)=>"View history", (false,true)=>"Close history",
                }))
                .children(self.capture_ui.history.iter().enumerate().filter_map(|(i,item)| {
                    let id=item["id"].as_str()?.to_owned();
                    let partial=item["partial"]==true;
                    let label=item["name"].as_str()?.to_owned();
                    Some(buttons.button(("history",i),cx).child(label)
                        .on_click(cx.listener(move |this,_,_,cx| {
                            if this.capture_ui.busy() {return;}
                            this.capture_ui.latest=Some(RecordingFiles{id:id.clone(),partial});
                            this.capture_ui.history.clear();
                            this.capture_status=crate::i18n::text("Captura inactiva").into();
                            cx.notify();
                        })))
                })))
            .when(self.capture_ui.latest.is_none(), |view| {
                view.child(crate::i18n::text("No hay grabaciones locales disponibles."))
            })
            .when(
                !matches!(self.capture_status.as_str(), "Captura inactiva" | "Capture idle") && !self.capture_status.is_empty(),
                |view| {
                    view.child(
                        div()
                            .text_sm()
                            .whitespace_normal()
                            .child(crate::i18n::status(&self.capture_status)),
                    )
                },
            )
            .when_some(
                self.capture_ui
                    .latest
                    .as_ref()
                    .filter(|_| !self.capture_ui.busy()),
                |panel, latest| {
                    let partial = latest.partial;
                    panel
                        .child(
                            div()
                                .mt_2()
                                .child(crate::ui_format!("Grabación seleccionada · {}","Selected recording · {}", latest.id)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .when(!partial, |row| {
                                    row.child(
                                        buttons
                                            .button("recover", cx)
                                            .aria_label(crate::i18n::text("Recuperar grabación"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.capture_command(
                                                    "recover",
                                                    CapturePhase::Recovering,
                                                    crate::i18n::text("Recuperando…"),
                                                    cx,
                                                );
                                            }))
                                            .child(crate::i18n::text("Recuperar")),
                                    )
                                })
                                .child(
                                    buttons
                                        .button("export", cx)
                                        .aria_label(if partial {
                                            crate::i18n::text("Exportar archivo parcial")
                                        } else {
                                            crate::i18n::text("Exportar MP4")
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.capture_command(
                                                if partial { "export_partial" } else { "export" },
                                                CapturePhase::Exporting,
                                                crate::i18n::text("Exportando…"),
                                                cx,
                                            );
                                        }))
                                        .child(if partial {
                                            crate::i18n::text("Exportar archivo parcial")
                                        } else {
                                            crate::i18n::text("Exportar MP4")
                                        }),
                                ),
                        )
                },
            )
    }

    fn window_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        let state = &self.capture_ui;
        let choices = &state.window_choices;
        let windows = &self.selection.windows;
        div()
            .bg(rgb(theme::RAIL))
            .border_1()
            .border_color(rgb(theme::EDGE))
            .rounded_md()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::i18n::text("Ventanas disponibles")),
                    )
                    .child(
                        state
                            .buttons
                            .button_with_focus("cancel-window".into(), state.cancel_focus.clone())
                            .debug_selector(|| "cancel-window".into())
                            .aria_label(crate::i18n::text("Cancelar selección"))
                            .bg(rgb(theme::SURFACE))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.cancel_window(window, cx)),
                            )
                            .child(crate::i18n::text("Cancelar")),
                    ),
            )
            .when(!windows.is_empty(), |menu| {
                menu.child(
                    state
                        .buttons
                        .button("capture-details", cx)
                        .aria_expanded(state.technical)
                        .aria_label(crate::i18n::text("Detalles técnicos de las ventanas"))
                        .bg(rgb(theme::SURFACE))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.capture_ui.technical = !this.capture_ui.technical;
                            cx.notify();
                        }))
                        .child(if state.technical {
                            crate::i18n::text("Ocultar detalles técnicos")
                        } else {
                            crate::i18n::text("Mostrar detalles técnicos")
                        }),
                )
                .child(
                    div()
                        .flex()
                        .h(px(
                            (windows.len().min(4) * if state.technical { 69 } else { 56 }) as f32,
                        ))
                        .child(
                            div()
                                .id("window-options")
                                .role(Role::RadioGroup)
                                .aria_label(crate::i18n::text("Elige una ventana"))
                                .on_key_down(choices.radio_keys("window-choice", windows.len(), cx))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .overflow_y_scroll()
                                .track_scroll(&choices.scroll)
                                .flex()
                                .flex_col()
                                .gap_1()
                                .pr_1()
                                .children(windows.iter().enumerate().map(|(index, source)| {
                                    let title =
                                        source["title"].as_str().unwrap_or(crate::i18n::text("Ventana sin título"));
                                    let app = source["application"]
                                        .as_str()
                                        .unwrap_or(crate::i18n::text("Aplicación sin identificar"));
                                    choice(
                                        choices
                                            .button(("window-choice", index), cx)
                                            .debug_selector(|| "window-choice".into()),
                                        &window_label(source),
                                        self.selection.selected.as_ref() == Some(source),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selection.choose(index);
                                        this.selection.open = false;
                                        this.capture_ui
                                            .buttons
                                            .scroll
                                            .set_offset(Default::default());
                                        this.capture_status = crate::i18n::text("Ventana seleccionada").into();
                                        this.capture_ui.start_focus.focus(window, cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .child(div().truncate().child(title.to_owned()))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(theme::MUTED))
                                                    .truncate()
                                                    .child(app.to_owned()),
                                            )
                                            .when(state.technical, |info| {
                                                info.child(div().text_xs().truncate().child(
                                                    format!(
                                                        "PID {} · {} · HWND {}",
                                                        source["pid"],
                                                        source["class"].as_str().unwrap_or(""),
                                                        source["hwnd"]
                                                    ),
                                                ))
                                            }),
                                    )
                                })),
                        )
                        .child(choices.scrollbar(crate::i18n::text("Desplazar ventanas"))),
                )
            })
    }

    fn microphone_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        let state = &self.capture_ui;
        let choices = &state.microphone_choices;
        let current = self.label_microphone();
        let default = crate::i18n::text("Predeterminado del sistema");
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(select_field(
                state
                    .buttons
                    .button_with_focus("list-microphones".into(), state.microphone_focus.clone())
                    .aria_label(crate::ui_format!("Micrófono: {current}","Microphone: {current}"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.capture_ui.microphones_open = !this.capture_ui.microphones_open;
                        if this.capture_ui.microphones_open && !this.capture_ui.microphones_loading
                        {
                            this.capture_ui
                                .microphone_choices
                                .scroll
                                .set_offset(Default::default());
                            match this.capture.send("list_microphones") {
                                Ok(()) => this.capture_ui.microphones_loading = true,
                                Err(error) => this.capture_status = error,
                            }
                        }
                        cx.notify();
                    })),
                current,
                state.microphones_open,
            ))
            .when(state.microphones_open, |panel| {
                panel
                    .when(state.microphones_loading, |panel| {
                        panel.child(crate::i18n::text("Buscando micrófonos…"))
                    })
                    .child(
                        div()
                            .flex()
                            .h(px(((1 + self.microphones.len()).min(4) * 45) as f32))
                            .child(
                                div()
                                    .id("microphone-options")
                                    .role(Role::RadioGroup)
                                    .aria_label(crate::i18n::text("Elige un micrófono"))
                                    .on_key_down(choices.radio_keys(
                                        "microphone-choice",
                                        self.microphones.len() + 1,
                                        cx,
                                    ))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&choices.scroll)
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .pr_1()
                                    .child(
                                        choice(
                                            choices.button(("microphone-choice", 0usize), cx),
                                            default,
                                            self.microphone_id.is_none(),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.invalidate_microphone_diagnostic();
                                            this.microphone_id = None;
                                            this.capture_ui.microphones_open = false;
                                            this.capture_ui.microphone_focus.focus(window, cx);
                                            cx.notify();
                                        }))
                                        .child(default),
                                    )
                                    .children(self.microphones.iter().enumerate().map(
                                        |(index, mic)| {
                                            let id =
                                                mic["id"].as_str().unwrap_or_default().to_owned();
                                            let name = mic["name"].as_str().unwrap_or(crate::i18n::text("Micrófono"));
                                            choice(
                                                choices
                                                    .button(("microphone-choice", index + 1), cx),
                                                name,
                                                self.microphone_id.as_deref() == Some(&id),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if id.is_empty() {
                                                    return;
                                                }
                                                this.invalidate_microphone_diagnostic();
                                                this.microphone_id = Some(id.clone());
                                                this.capture_ui.microphones_open = false;
                                                this.capture_ui.microphone_focus.focus(window, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div().min_w_0().truncate().child(name.to_owned()),
                                            )
                                        },
                                    )),
                            )
                            .child(choices.scrollbar(crate::i18n::text("Desplazar micrófonos"))),
                    )
            })
    }
}






#[cfg(target_os="macos")]
impl Demo {
    pub(crate) fn audio_inputs(&self,cx:&Context<Self>)->Div {
        let enabled=self.capture_ui.system_audio;
        let en=crate::i18n::english();
        div().flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2().py_2().text_sm()
                .child(theme::icon("mic").text_color(rgb(theme::MUTED)))
                .child(if en {"Microphone"} else {"Micrófono"})
                .child(div().flex_1())
                .child(div().text_color(rgb(theme::MUTED)).child(if en {"System default"} else {"Predeterminado"})))
            .when(!self.capture_ui.busy(), |v| {
                let label = if en {"App audio"} else {"Audio de la app"};
                v.child(button("mac-audio").debug_selector(|| "mac-audio".into())
                    .role(Role::Switch).aria_label(label)
                    .aria_toggled(if enabled {gpui::Toggled::True} else {gpui::Toggled::False})
                    .bg(rgb(theme::SURFACE)).border_color(rgb(theme::SURFACE)).px_0().flex().items_center().gap_2()
                    .hover(|d|d.text_color(rgb(theme::HINT)))
                    .child(theme::icon("sound").text_color(rgb(theme::MUTED))).child(label)
                    .child(div().flex_1())
                    .child(div().w(px(34.)).h(px(20.)).rounded_full().p(px(3.)).flex().items_center()
                        .bg(rgb(if enabled {theme::ACCENT} else {theme::THUMB}))
                        .when(enabled,|d|d.justify_end())
                        .child(div().size(px(14.)).rounded_full().bg(rgb(if enabled {theme::CANVAS} else {theme::TEXT}))))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.capture_ui.busy() { this.capture_ui.system_audio = !this.capture_ui.system_audio; cx.notify(); }
                    })))
            })
            .when(enabled, |v| v.child(div().text_sm().text_color(rgb(theme::WARNING)).whitespace_normal()
                .child(if en { "Experimental. May include other windows of the same app. Use headphones." }
                       else { "Experimental. Puede incluir otras ventanas de la misma app. Usa auriculares." })))
    }
    pub(crate) fn storage_button(&self,cx:&Context<Self>)->Div {
        let en=crate::i18n::english();
        div().flex().flex_col().gap_2()
            .when(!self.capture_ui.busy(), |v| v.child(button("mac-storage")
                .aria_label(if en {"Check storage"} else {"Comprobar almacenamiento"})
                .px_0().flex().items_center().gap_2().bg(rgb(theme::SURFACE)).border_color(rgb(theme::SURFACE))
                .hover(|d|d.text_color(rgb(theme::HINT)))
                .child(theme::icon("disk").text_color(rgb(theme::MUTED)))
                .child(if en {"Check storage"} else {"Comprobar almacenamiento"})
                .child(div().flex_1()).child(theme::icon("arrow").text_color(rgb(theme::MUTED)))
                .on_click(cx.listener(|this,_,_,cx| this.check_storage(cx)))))
            .when(!self.capture_ui.diagnostic_message.is_empty(), |v| v.child(div().text_sm()
                .child(self.capture_ui.diagnostic_message.clone())))
    }
}
