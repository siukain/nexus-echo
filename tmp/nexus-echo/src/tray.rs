//! The tray is owned by the same UI entity as both windows. It never starts
//! capture, creates a second meeting, or sends a transcript to a provider.
use super::*;
use preferences::t;
use supervisor::CapturePhase as Phase;
#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg(not(any(windows, target_os = "macos")))]
mod native {
    use super::*;
    pub struct Native;
    impl Native {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn startup(&self) -> bool {
            false
        }
        pub fn set_startup(&self, _: bool) -> bool {
            false
        }
        pub fn set_shortcut(&mut self, _: bool) -> bool {
            false
        }
        pub fn actions(&self) -> Vec<Action> {
            vec![]
        }
        pub fn refresh(&mut self, _: Snapshot) {}
        pub fn anchor(&self) -> Option<(f32, f32)> {
            None
        }
    }
    pub fn visible(_: &Window, _: bool) -> bool {
        false
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Status,
    IconDown,
    IconUp,
    Panel,
    ClosePanel,
    Main,
    Prepare,
    Upcoming,
    Clients,
    History,
    PauseTips,
    Next,
    Privacy,
    Pause,
    Stop,
    Accounts,
    Settings,
    Quit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Indicator {
    Idle,
    Active,
    Recording,
    Paused,
    Advice,
    Attention,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Snapshot {
    panel_open: bool,
    recording: bool,
    paused: bool,
    live: bool,
    busy: bool,
    selection: bool,
    can_stop: bool,
    can_pause: bool,
    advice: bool,
    guide_paused: bool,
    private: bool,
    soon: bool,
    upcoming: bool,
    problem: bool,
    english: bool,
}
impl Snapshot {
    fn indicator(self) -> Indicator {
        if self.recording {
            Indicator::Recording
        } else if self.paused {
            Indicator::Paused
        } else if self.problem || self.soon {
            Indicator::Attention
        } else if self.advice && !self.private && !self.guide_paused {
            Indicator::Advice
        } else if self.live {
            Indicator::Active
        } else {
            Indicator::Idle
        }
    }
    fn status(self) -> &'static str {
        match self.indicator() {
            Indicator::Recording => t("Captura en curso", "Capture active"),
            Indicator::Paused => t("Grabación en pausa", "Recording paused"),
            Indicator::Attention if self.soon => {
                t("Reunión en menos de 5 min", "Meeting within 5 min")
            }
            Indicator::Attention => t("Revisar conexión", "Check connection"),
            Indicator::Advice => t("Sugerencia disponible", "Tip available"),
            Indicator::Active => t("En reunión", "In meeting"),
            Indicator::Idle if self.busy => t("Procesando…", "Working…"),
            Indicator::Idle => t("Disponible", "Ready"),
        }
    }
    fn entry(self, action: Action) -> (&'static str, bool) {
        use Action::*;
        match action {
            Status => (self.status(), false),
            IconDown | IconUp => ("", true),
            Panel => (t("Mostrar copiloto", "Show coach"), true),
            ClosePanel => (t("Cerrar copiloto", "Close coach"), self.panel_open),
            Main => (t("Abrir Nexus Echo", "Open Nexus Echo"), true),
            Prepare => (
                if self.live {
                    t("Volver a la reunión", "Return to meeting")
                } else {
                    t("Preparar reunión", "Prepare meeting")
                },
                true,
            ),
            Upcoming => (
                t("Preparar próxima reunión", "Prepare next meeting"),
                self.upcoming && !self.live && !self.busy,
            ),
            Clients => (t("Clientes", "Clients"), true),
            History => (t("Buscar en el historial", "Search history"), true),
            PauseTips => (
                if self.guide_paused {
                    t("Reanudar sugerencias", "Resume tips")
                } else {
                    t("Pausar sugerencias", "Pause tips")
                },
                true,
            ),
            Next => (
                t("Siguiente sugerencia", "Next tip"),
                self.advice && !self.private && !self.guide_paused,
            ),
            Privacy => (
                if self.private {
                    t("Mostrar contenido del panel", "Reveal panel content")
                } else {
                    t("Ocultar contenido del panel", "Hide panel content")
                },
                true,
            ),
            Pause => (
                if self.paused {
                    t("Reanudar grabación", "Resume recording")
                } else {
                    t("Pausar grabación", "Pause recording")
                },
                self.can_pause,
            ),
            Stop if self.selection => (t("Cancelar selección", "Cancel selection"), true),
            Stop => (t("Detener captura", "Stop capture"), self.can_stop),
            Accounts => (t("Cuentas de IA", "AI accounts"), true),
            Settings => (t("Configuración", "Settings"), true),
            Quit => (t("Salir de Nexus Echo", "Quit Nexus Echo"), !self.busy),
        }
    }
}
#[derive(Default)]
pub(crate) struct Tray {
    native: Option<native::Native>,
    icon_intent: Option<Action>,
    restore_pinned: bool,
    pub(super) blur_pending: bool,
    main: Option<gpui::AnyWindowHandle>,
    background: bool,
    shortcut: bool,
    startup: bool,
    reminders: bool,
    alerted: Option<u64>,
    check: Option<std::time::Instant>,
    next: Option<Value>,
    message: String,
    scale: f32,
}
fn path() -> std::path::PathBuf {
    pilot_profile().join("tray.json")
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn due(when: Option<u64>, now: u64) -> bool {
    when.is_some_and(|ms| ms > now && ms - now <= 300_000)
}
pub(crate) fn start_hidden() -> bool {
    !cfg!(test)
        && std::env::var_os("GPUI_EVAL_PROFILE").is_none()
        && std::env::args().any(|s| s == "--in-tray")
}
impl Tray {
    pub(super) fn available(&self) -> bool {
        self.native.is_some()
    }
    #[cfg(target_os = "macos")]
    pub(super) fn check_icon(&mut self) {
        self.native = Some(native::Native::new().expect("tray icon"));
    }

    pub(crate) fn install(window: &mut Window, cx: &mut Context<Demo>) -> Self {
        let mut tray = Self {
            main: Some(window.window_handle()),
            scale: window.scale_factor(),
            ..Default::default()
        };
        if cfg!(test) || std::env::var_os("GPUI_EVAL_PROFILE").is_some() {
            return tray;
        }
        let prefs = std::fs::read(path())
            .ok()
            .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
            .unwrap_or_default();
        if let Some(mut native) = native::Native::new() {
            tray.background = prefs["background"] != false;
            tray.reminders = prefs["reminders"] != false;
            tray.startup = native.startup();
            tray.shortcut = prefs["shortcut"] == true && native.set_shortcut(true);
            tray.native = Some(native);
        } else if start_hidden() {
            // Never strand a user without a way to open the app.
            cx.defer_in(window, |_, window, cx| {
                cx.activate(true);
                window.activate_window();
            });
        }
        let owner = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            owner
                .update(cx, |this, cx| {
                    let active = this.capture_ui.busy() || this.live_transcription.busy();
                    if this.tray.native.is_some() && (this.tray.background || active) {
                        this.clear_account_input();
                        native::visible(window, false);
                        cx.notify();
                        return false;
                    }
                    if !active
                        && (!this.compact_windows.is_empty() || this.floating.parked.is_some())
                    {
                        cx.defer(|cx| cx.quit());
                        return false;
                    }
                    !active
                })
                .unwrap_or(true)
        });
        tray
    }
    fn save(&mut self) {
        let data = json!({"background":self.background,"shortcut":self.shortcut,"reminders":self.reminders});
        if std::fs::create_dir_all(pilot_profile())
            .and_then(|_| std::fs::write(path(), data.to_string()))
            .is_err()
        {
            self.message = t(
                "No se pudieron guardar las preferencias.",
                "Could not save preferences.",
            )
            .into()
        }
    }
    pub(crate) fn anchor(&self) -> Option<(f32, f32)> {
        let (x, y) = self.native.as_ref()?.anchor()?;
        let scale = self.scale.max(1.);
        Some((x / scale, y / scale))
    }
}
impl Demo {
    fn tray_snapshot(&self) -> Snapshot {
        let phase = self.capture_ui.phase;
        let speech = self.live_transcription.busy();
        let busy = self.capture_ui.busy() || speech;
        let live =
            self.capture_ui.in_call() || speech || self.meeting_ui.stage == meeting_ui::Stage::Live;
        let soon = self.tray.reminders
            && due(
                self.tray.next.as_ref().and_then(|v| v["time"].as_u64()),
                now(),
            );
        Snapshot {
            panel_open: !self.compact_windows.is_empty(),
            recording: matches!(
                phase,
                Phase::Recording | Phase::Starting | Phase::Stopping | Phase::Pausing
            ) || speech,
            paused: phase == Phase::Paused,
            busy,
            live,
            soon,
            #[cfg(target_os = "macos")]
            selection: phase == Phase::Selected,
            #[cfg(not(target_os = "macos"))]
            selection: false,
            can_stop: matches!(phase, Phase::Starting | Phase::Recording | Phase::Paused) || speech,
            can_pause: cfg!(windows)
                && !self.capture_ui.experimental
                && matches!(phase, Phase::Recording | Phase::Paused),
            advice: self
                .advice_queue
                .current
                .as_ref()
                .is_some_and(|tip| Some(tip.session.as_str()) == self.meeting_ui.call.as_deref()),
            guide_paused: self.advice_queue.paused,
            private: self.floating.hidden,
            upcoming: self.tray.next.is_some(),
            problem: !self.server_online || self.capture_ui.delayed(),
            english: i18n::english(),
        }
    }
    pub(crate) fn tray_tick(&mut self, cx: &mut Context<Self>) {
        self.expand_for_meeting(cx);
        if self.tray.native.is_none() {
            self.finish_panel_blur(cx);
            return;
        }
        if self
            .tray
            .check
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            self.tray.check = Some(std::time::Instant::now());
            let next = self.next_calendar_event(now());
            if next != self.tray.next {
                self.tray.next = next;
                cx.notify()
            }
            let when = self.tray.next.as_ref().and_then(|v| v["time"].as_u64());
            if self.tray.reminders && due(when, now()) && when != self.tray.alerted {
                self.tray.alerted = when;
                if let Some(handle) = self.tray.main {
                    let _ = handle.update(cx, |_, window, _| window.request_attention());
                }
                cx.notify()
            }
        }
        let state = self.tray_snapshot();
        let native = self.tray.native.as_mut().unwrap();
        native.refresh(state);
        for action in native.actions() {
            self.tray_action(action, cx)
        }
        self.finish_panel_blur(cx);
    }

    // A click on the status item can deactivate the panel before the tray
    // event arrives. Consume the press first, even for a long click.
    pub(super) fn finish_panel_blur(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.tray.blur_pending) {
            self.dismiss_compact(cx);
        }
    }
    pub(crate) fn tray_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if !self.tray_snapshot().entry(action).1 {
            return;
        }
        use Action::*;
        match action {
            IconDown => {
                self.tray.icon_intent = Some(if self.compact_windows.is_empty() {
                    Panel
                } else {
                    ClosePanel
                });
            }
            IconUp => {
                if let Some(intent) = self.tray.icon_intent.take() {
                    if intent == ClosePanel {
                        self.tray.restore_pinned = self.compact_pinned;
                    }
                    self.tray_action(intent, cx);
                }
            }
            Panel => {
                self.tray.blur_pending = false;
                cx.activate(true);
                if self.compact_windows.is_empty() {
                    if std::mem::take(&mut self.tray.restore_pinned) {
                        self.open_compact(cx)
                    } else {
                        self.open_tray_panel(cx)
                    }
                } else {
                    self.show_compact(cx)
                }
            }
            ClosePanel => {
                self.tray.blur_pending = false;
                self.dismiss_compact(cx);
            }
            Privacy => self.floating.hidden = !self.floating.hidden,
            Next => self.advice_queue.next(),
            PauseTips => self.advice_queue.toggle_pause(),
            Pause => self.toggle_capture_pause(cx),
            Stop => self.stop_from_panel(cx),
            Quit => {
                self.tray.native = None;
                cx.quit()
            }
            Status => {}
            _ => {
                let Some(handle) = self.tray.main else { return };
                let owner = cx.weak_entity();
                cx.defer(move |cx| {
                    cx.activate(true);
                    let _ = handle.update(cx, |_, window, cx| {
                        native::visible(window, true);
                        let _ = owner.update(cx, |this, cx| {
                            match action {
                                Prepare | Upcoming => {
                                    let live = this.tray_snapshot().live;
                                    if action == Upcoming && !live && !this.tray_snapshot().busy {
                                        if let Some(event) = this.next_calendar_event(now()) {
                                            this.event_draft(
                                                event["name"].as_str().unwrap_or_default().into(),
                                                event["start"].as_str().unwrap_or_default().into(),
                                            );
                                        }
                                    }
                                    this.navigate(Page::Meetings, window, cx);
                                    this.show_meeting_stage(if live {
                                        meeting_ui::Stage::Live
                                    } else {
                                        meeting_ui::Stage::Prepare
                                    });
                                }
                                Clients => this.navigate(Page::Clients, window, cx),
                                History => this.navigate(Page::Search, window, cx),
                                Accounts | Settings => {
                                    this.navigate(Page::Settings, window, cx);
                                    this.open_pref(if action == Accounts { 9 } else { 0 }, cx)
                                }
                                _ => {}
                            }
                            cx.notify()
                        });
                    });
                });
            }
        }
        cx.notify()
    }
    pub(crate) fn tray_settings(&self, cx: &Context<Self>) -> gpui::Div {
        let name = if cfg!(windows) {
            t("Bandeja del sistema", "System tray")
        } else {
            t("Barra de menús", "Menu bar")
        };
        let mut body = theme::card().child(theme::section("sound", name));
        if self.tray.native.is_none() {
            return body.child(t(
                "El acceso de la barra no está disponible.",
                "Tray access is unavailable.",
            ));
        }
        body=body.child(div().text_color(rgb(theme::MUTED)).whitespace_normal().child(t("Haz clic en el icono para mostrar u ocultar el copiloto. Usa el clic derecho para ver las acciones y salir.","Click the icon to show or hide the coach. Right-click for actions and Quit.")));
        for (id, label, on) in [
            (
                "resident",
                t(
                    "Seguir en segundo plano al cerrar la ventana",
                    "Keep running when closing the window",
                ),
                self.tray.background,
            ),
            (
                "startup",
                t(
                    "Iniciar en segundo plano al iniciar sesión",
                    "Start in background at sign-in",
                ),
                self.tray.startup,
            ),
            (
                "reminders",
                t(
                    "Avisarme cinco minutos antes de la reunión",
                    "Remind me five minutes before meetings",
                ),
                self.tray.reminders,
            ),
            (
                "shortcut",
                if cfg!(windows) {
                    t(
                        "Abrir copiloto con Ctrl + Mayús + Espacio",
                        "Show coach with Ctrl + Shift + Space",
                    )
                } else {
                    t(
                        "Abrir copiloto con ⌘ ⇧ Espacio",
                        "Show coach with ⌘ ⇧ Space",
                    )
                },
                self.tray.shortcut,
            ),
        ] {
            body = body.child(
                self.settings_scroll
                    .button(id, cx)
                    .role(gpui::Role::Switch)
                    .aria_label(label)
                    .aria_toggled(if on {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_2()
                    .border_color(rgb(theme::SURFACE))
                    .bg(rgb(theme::SURFACE))
                    .child(div().flex_1().min_w_0().whitespace_normal().child(label))
                    .child(
                        div()
                            .w(px(34.))
                            .h(px(20.))
                            .p(px(3.))
                            .rounded_full()
                            .bg(rgb(if on { theme::ACCENT } else { theme::THUMB }))
                            .flex()
                            .when(on, |v| v.justify_end())
                            .child(div().size(px(14.)).rounded_full().bg(rgb(if on {
                                theme::CANVAS
                            } else {
                                theme::TEXT
                            }))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let tray = &mut this.tray;
                        let Some(native) = tray.native.as_mut() else {
                            return;
                        };
                        tray.message.clear();
                        match id {
                            "resident" => tray.background = !on,
                            "reminders" => tray.reminders = !on,
                            "startup" => {
                                if native.set_startup(!on) {
                                    tray.startup = !on
                                } else {
                                    tray.message = t(
                                        "No se pudo cambiar el inicio automático.",
                                        "Unable to change auto-start.",
                                    )
                                    .into()
                                }
                            }
                            "shortcut" => {
                                if native.set_shortcut(!on) {
                                    tray.shortcut = !on
                                } else {
                                    tray.message =
                                        t("El atajo no está disponible.", "Shortcut unavailable.")
                                            .into()
                                }
                            }
                            _ => {}
                        }
                        tray.save();
                        cx.notify()
                    })),
            )
        }
        body.when(!self.tray.message.is_empty(), |v| {
            v.child(
                div()
                    .text_color(rgb(theme::WARNING))
                    .child(self.tray.message.clone()),
            )
        })
    }
    pub(crate) fn panel_idle(&self) -> bool {
        let state = self.tray_snapshot();
        !state.live && !state.busy
    }
    pub(crate) fn tray_summary(&self, cx: &Context<Self>) -> gpui::Div {
        let (id, action, title, subtitle) = match &self.tray.next {
            Some(event) => (
                "panel-upcoming",
                Action::Upcoming,
                event["name"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .unwrap_or(t("Próxima reunión", "Next meeting")),
                event["start"].as_str().unwrap_or(""),
            ),
            None => (
                "panel-prepare",
                Action::Prepare,
                t("Nueva reunión", "New meeting"),
                t(
                    "Elige un cliente y define la pauta.",
                    "Choose a client and set the agenda.",
                ),
            ),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(40.))
                            .rounded_lg()
                            .bg(rgb(theme::SELECTED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(
                                theme::icon("calendar")
                                    .size(px(21.))
                                    .text_color(rgb(theme::HINT)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title.to_owned()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(rgb(theme::MUTED))
                                    .child(subtitle.to_owned()),
                            ),
                    ),
            )
            .child(
                button(id)
                    .debug_selector(move || id.into())
                    .h(px(40.))
                    .rounded_lg()
                    .bg(rgb(theme::ACCENT))
                    .border_color(rgb(theme::ACCENT))
                    .hover(|v| v.bg(rgb(theme::ACCENT_HOVER)))
                    .text_color(rgb(theme::CANVAS))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(t("Preparar reunión", "Prepare meeting"))
                    .child(
                        theme::icon("arrow")
                            .size(px(15.))
                            .text_color(rgb(theme::CANVAS)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.tray_action(action, cx))),
            )
            .child(
                div().mt_2().flex().items_center().gap_1().children(
                    [
                        ("clients", t("Clientes", "Clients"), Action::Clients),
                        ("history", t("Historial", "History"), Action::History),
                    ]
                    .into_iter()
                    .map(|(icon, label, action)| {
                        button(icon)
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .bg(rgb(theme::CANVAS))
                            .border_color(rgb(theme::CANVAS))
                            .hover(|v| v.bg(rgb(theme::CONTROL)))
                            .text_color(rgb(theme::MUTED))
                            .text_size(px(13.))
                            .child(theme::icon(icon).size(px(15.)))
                            .child(label)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.tray_action(action, cx)),
                            )
                    }),
                ),
            )
    }
}
pub(crate) fn reopen(cx: &mut App) {
    for handle in cx.windows() {
        let Some(w) = handle.downcast::<Demo>() else {
            continue;
        };
        if w.read(cx).is_ok_and(|d| d.tray.main == Some(handle)) {
            let _ = w.update(cx, |_, window, cx| {
                native::visible(window, true);
                cx.notify()
            });
            break;
        }
    }
}
pub(crate) fn check() -> bool {
    let Some(mut tray) = native::Native::new() else {
        return false;
    };
    for state in [
        Snapshot {
            recording: true,
            busy: true,
            can_stop: true,
            ..Default::default()
        },
        Snapshot {
            paused: true,
            ..Default::default()
        },
        Snapshot::default(),
    ] {
        tray.refresh(state)
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reminder_window_excludes_started_and_past_events() {
        assert!(!due(None, 100));
        assert!(!due(Some(99), 100));
        assert!(!due(Some(100), 100));
        assert!(due(Some(101), 100));
        assert!(due(Some(300100), 100));
        assert!(!due(Some(300101), 100));
    }
    #[test]
    fn recording_has_priority_over_reminders_and_advice() {
        let mut state = Snapshot {
            recording: true,
            busy: true,
            can_stop: true,
            soon: true,
            upcoming: true,
            advice: true,
            ..Default::default()
        };
        assert_eq!(state.indicator(), Indicator::Recording);
        assert!(state.entry(Action::Stop).1);
        assert!(!state.entry(Action::Quit).1);
        assert!(!state.entry(Action::Upcoming).1);
        state.recording = false;
        state.paused = true;
        assert_eq!(state.indicator(), Indicator::Paused);
        assert!(state.entry(Action::Stop).1);
        assert!(!state.entry(Action::Quit).1);
    }
    #[test]
    fn private_and_paused_panels_do_not_signal_tips() {
        let state = Snapshot {
            advice: true,
            ..Default::default()
        };
        assert_eq!(state.indicator(), Indicator::Advice);
        for hidden in [
            Snapshot {
                private: true,
                ..state
            },
            Snapshot {
                guide_paused: true,
                ..state
            },
        ] {
            assert_eq!(hidden.indicator(), Indicator::Idle);
            assert!(!hidden.entry(Action::Next).1);
        }
    }
    #[test]
    fn tray_controls_share_the_floating_panel_state() {
        let mut app = gpui::TestAppContext::single();
        let (view, main) = app.add_window_view(|_, cx| gpui_interaction_tests::fixture_demo(cx));
        main.update(|_, app| {
            view.update(app, |demo, cx| {
                let before = demo.tray_snapshot();
                demo.tray_action(Action::Privacy, cx);
                demo.tray_action(Action::PauseTips, cx);
                assert_ne!(demo.floating.hidden, before.private);
                assert_ne!(demo.advice_queue.paused, before.guide_paused);
                demo.tray_action(Action::Privacy, cx);
                demo.tray_action(Action::PauseTips, cx);
                assert_eq!(demo.tray_snapshot(), before);
            })
        });
    }

    #[test]
    fn tray_popup_shows_the_upcoming_meeting_and_esc_closes_only_the_popup() {
        let mut app = gpui::TestAppContext::single();
        let (view, main) = app.add_window_view(|_, cx| gpui_interaction_tests::fixture_demo(cx));
        main.update(|window, app| {
            view.update(app, |demo, cx| {
                demo.tray.main = Some(window.window_handle());
                demo.tray.next = Some(json!({"name":"Demo", "time":now()+60000,"start":"10:00"}));
                demo.tray_action(Action::Panel, cx);
            })
        });
        main.run_until_parked();
        let handle = main.update(|_, app| {
            app.windows()
                .into_iter()
                .find(|w| view.read(app).compact_windows.contains(&w.window_id()))
                .expect("popup")
        });
        let mut panel = gpui::VisualTestContext::from_window(handle, &main.cx);
        panel.update(|window, app| window.draw(app).clear(app));
        assert!(panel.debug_bounds("panel-upcoming").is_some());
        assert!(panel.debug_bounds("float-tip").is_none());
        assert!(panel.debug_bounds("pause-tips").is_none());
        main.update(|_, app| {
            view.update(app, |demo, cx| {
                demo.tray.next = None;
                cx.notify();
            })
        });
        panel.simulate_resize(size(px(300.), px(226.)));
        panel.update(|window, app| window.draw(app).clear(app));
        let prepare = panel
            .debug_bounds("panel-prepare")
            .expect("idle primary action");
        assert!(prepare.right() <= px(300.) && prepare.bottom() <= px(226.));
        assert!(panel.debug_bounds("float-tab-0").is_none());
        assert!(panel.debug_bounds("float-tip").is_none());
        panel.simulate_keystrokes("escape");
        main.run_until_parked();
        main.update(|_, app| {
            assert!(view.read(app).compact_windows.is_empty());
            assert_eq!(app.windows().len(), 1);
        });
    }

    #[test]
    fn menu_closes_only_the_panel_and_allows_reopen() {
        let mut app = gpui::TestAppContext::single();
        let (view, main) = app.add_window_view(|_, cx| gpui_interaction_tests::fixture_demo(cx));
        main.update(|_, app| {
            view.update(app, |demo, cx| {
                demo.capture_ui.phase = Phase::Recording;
                demo.open_compact(cx);
            })
        });
        for attempt in 0..2 {
            main.run_until_parked();
            main.update(|_, app| {
                view.update(app, |demo, cx| {
                    assert!(demo.tray_snapshot().entry(Action::ClosePanel).1);
                    demo.tray_action(Action::ClosePanel, cx);
                    demo.tray_action(Action::ClosePanel, cx);
                })
            });
            main.run_until_parked();
            main.update(|_, app| {
                assert_eq!(app.windows().len(), 1);
                view.update(app, |demo, cx| {
                    assert!(!demo.tray_snapshot().entry(Action::ClosePanel).1);
                    assert_eq!(demo.capture_ui.phase, Phase::Recording);
                    if attempt == 0 {
                        demo.tray_action(Action::Panel, cx);
                    }
                });
            });
        }
    }

    #[test]
    fn icon_toggle_handles_blur_before_release_and_keeps_recording() {
        let mut app = gpui::TestAppContext::single();
        let (view, main) = app.add_window_view(|_, cx| gpui_interaction_tests::fixture_demo(cx));
        for long_press in [true, false] {
            main.update(|_, app| {
                view.update(app, |demo, cx| {
                    demo.capture_ui.phase = Phase::Recording;
                    demo.tray_action(Action::IconDown, cx);
                    demo.tray_action(Action::IconUp, cx);
                })
            });
            main.run_until_parked();
            main.update(|_, app| {
                view.update(app, |demo, cx| {
                    assert_eq!(demo.compact_windows.len(), 1);
                    demo.tray.blur_pending = true;
                    demo.tray_action(Action::IconDown, cx);
                    if long_press {
                        demo.finish_panel_blur(cx);
                    }
                })
            });
            main.run_until_parked();
            main.update(|_, app| {
                view.update(app, |demo, cx| {
                    demo.tray_action(Action::IconUp, cx);
                    demo.finish_panel_blur(cx);
                })
            });
            main.run_until_parked();
            main.update(|_, app| {
                assert_eq!(app.windows().len(), 1);
                assert!(view.read(app).compact_windows.is_empty());
                assert_eq!(view.read(app).capture_ui.phase, Phase::Recording);
            });
        }
    }
}
