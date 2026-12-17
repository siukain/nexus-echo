use crate::theme;
use crate::{Demo, button};
use gpui::{
    Bounds, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, WindowBounds, WindowOptions, div, point, prelude::FluentBuilder, px, rgb, size,
};

fn position_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    return Some(crate::pilot_profile().join("compact-position.json"));
    #[cfg(not(target_os = "macos"))]
    std::env::var_os("LOCALAPPDATA").map(|p| {
        std::path::PathBuf::from(p)
            .join("NexusEcho")
            .join("compact-position.json")
    })
}
fn restored_bounds(area: Bounds<gpui::Pixels>) -> Option<Bounds<gpui::Pixels>> {
    let bytes = std::fs::read(position_path()?).ok()?;
    let a: [f32; 4] = serde_json::from_slice(&bytes).ok()?;
    fit_bounds(area,a)
}
fn fit_bounds(area:Bounds<gpui::Pixels>,a:[f32;4])->Option<Bounds<gpui::Pixels>>{
    if a.iter().any(|v| !v.is_finite()) || a[2] < 1. || a[3] < 1. {
        return None;
    }
    let w = px(a[2])
        .max(px(300.).min(area.size.width))
        .min(area.size.width);
    let h = px(a[3])
        .max(px(300.).min(area.size.height))
        .min(area.size.height);
    Some(Bounds::new(
        point(
            px(a[0]).max(area.left()).min(area.right() - w),
            px(a[1]).max(area.top()).min(area.bottom() - h),
        ),
        size(w, h),
    ))
}
fn save_bounds(window: &Window) {
    if cfg!(test) {
        return;
    }
    let Some(path) = position_path() else {
        return;
    };
    let bounds = match window.window_bounds() {
        WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b,
    };
    let values = [
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    ];
    std::thread::spawn(move || {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(data) = serde_json::to_vec(&values) {
            let _ = std::fs::write(path, data);
        }
    });
}
#[cfg(target_os = "windows")]
fn set_pinned(window: &Window, pin: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        },
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe {
        SetWindowPos(
            hwnd,
            Some(if pin { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}
#[cfg(target_os = "macos")]
pub(super) fn native_panel(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
        return None;
    };
    // GPUI owns the view for the duration of this main-thread callback.
    unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() }.window()
}

#[cfg(target_os = "macos")]
fn set_pinned(window: &Window, pin: bool) -> bool {
    use objc2_app_kit::{
        NSFloatingWindowLevel, NSNormalWindowLevel, NSWindowCollectionBehavior as Behavior,
    };
    let Some(panel) = native_panel(window) else { return false };
    // GPUI omits resizing when the native title bar is replaced.
    use objc2_app_kit::{NSWindowButton, NSWindowStyleMask};
    let mask = panel.styleMask();
    if !mask.contains(NSWindowStyleMask::Resizable) {
        panel.setStyleMask(mask | NSWindowStyleMask::Resizable);
    }
    for kind in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = panel.standardWindowButton(kind) {
            button.setHidden(true);
        }
    }
    panel.setCollectionBehavior(if pin {
        Behavior::CanJoinAllSpaces | Behavior::FullScreenAuxiliary
    } else {
        Behavior::empty()
    });
    panel.setHidesOnDeactivate(false);
    let level = if pin {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    };
    panel.setLevel(level);
    panel.level() == level
}

#[derive(Default)]
pub(super) struct Floating {
    opening: bool,
    pub(super) parked: Option<gpui::AnyWindowHandle>,
    pub(crate) hidden: bool,
    popup:bool,
    compact_height: bool,
    panel_focus:Option<gpui::FocusHandle>,
    tab: usize,
}
fn tr(es: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::english() { en } else { es }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn set_pinned(_: &Window, _: bool) -> bool {
    false
}
impl Demo {
    pub(super) fn open_compact(&mut self,cx:&mut Context<Self>){self.open_panel(false,cx)}
    pub(super) fn open_tray_panel(&mut self,cx:&mut Context<Self>){self.open_panel(true,cx)}
    fn open_panel(&mut self,popup:bool, cx: &mut Context<Self>) {
        if self.floating.opening || !self.compact_windows.is_empty() {
            return;
        }
        let anchor=if popup{self.tray.anchor().map(|(x,y)|point(px(x),px(y)))}else{None};
        let Some(display) = anchor.and_then(|p|cx.displays().into_iter().find(|d|d.bounds().contains(&p))).or_else(||cx.primary_display()) else {
            return;
        };
        let area = display.visible_bounds();
        let width = px(360.).min(area.size.width);
        let compact_height = self.panel_idle();
        let height = px(if compact_height { 226. } else { 440. }).min(area.size.height);
        let bounds = if popup{
            let pos=anchor.unwrap_or_else(||point(area.right(),if cfg!(windows){area.bottom()}else{area.top()}));
            let left=(pos.x-width/2.).max(area.left()).min(area.right()-width);
            let top=if pos.y>area.center().y{area.bottom()-height-px(6.)}else{area.top()+px(6.)};
            Bounds::new(point(left,top),size(width,height))
        }else{restored_bounds(area).unwrap_or_else(|| {
            Bounds::new(point(area.right() - width, area.top()), size(width, height))
        })};
        #[cfg(target_os = "macos")]
        if let Some(handle) = self.floating.parked.take() {
            let focus = cx.focus_handle();
            let restored = handle.update(cx, |_, window, app| {
                let Some(panel) = native_panel(window) else { return false };
                // GPUI uses a top-left origin, AppKit a bottom-left origin.
                let mut frame = panel.frame();
                frame.origin.x = f32::from(bounds.left()) as f64;
                frame.origin.y += f32::from(window.bounds().bottom() - bounds.bottom()) as f64;
                frame.size.width = f32::from(bounds.size.width) as f64;
                frame.size.height = f32::from(bounds.size.height) as f64;
                panel.setFrame_display(frame, false);
                self.compact_pinned = set_pinned(window, !popup) && !popup;
                self.compact_windows.insert(handle.window_id());
                self.floating.popup = popup;
                self.floating.compact_height = compact_height;
                self.floating.tab = 0;
                focus.focus(window, app);
                self.floating.panel_focus = Some(focus);
                window.activate_window();
                true
            });
            if restored.unwrap_or(false) {
                cx.notify();
                return;
            }
        }
        let owner = cx.entity();
        self.floating.opening = true;
        let opening = cx.open_window(
            WindowOptions {
                #[cfg(target_os = "macos")]
                kind: gpui::WindowKind::Floating,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                app_owns_titlebar_drag: true,
                window_min_size: Some(size(px(300.), px(226.))),
                display_id: Some(display.id()),
                is_resizable: true,
                focus: popup,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(crate::i18n::text("Copiloto flotante · Nexus Echo"));
                let closing_owner = owner.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    closing_owner.update(cx, |demo, cx| !demo.hide_compact(window, cx))
                });
                let pinned = set_pinned(window, !popup) && !popup;
                owner.update(cx, |demo, cx| {
                    demo.floating.popup=popup;
                    demo.floating.compact_height=compact_height;
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    demo.floating.panel_focus = Some(focus);
                    cx.observe_window_activation(window, |demo,window,_|{
                        demo.tray.blur_pending = demo.floating.popup && !window.is_window_active();
                    }).detach();
                    demo.compact_pinned = pinned;
                    demo.floating.tab = 0;
                    demo.compact_windows
                        .insert(window.window_handle().window_id());
                });
                owner
            },
        );
        cx.spawn(async move |this, cx| {
            let success = opening.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.floating.opening = false;
                if !success {
                    this.status = tr("No se pudo abrir el copiloto", "Could not open coach").into();
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Keep a single NSPanel alive. Destroying the GPUI content view while
    // AppKit still observes nextResponder can abort the process on macOS 27.
    fn hide_compact(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let handle = window.window_handle();
        if !self.compact_windows.remove(&handle.window_id()) {
            return true;
        }
        if !self.floating.popup {
            save_bounds(window);
        }
        self.tray.blur_pending = false;
        self.floating.popup = false;
        self.floating.panel_focus = None;
        self.compact_pinned = false;
        cx.notify();
        #[cfg(target_os = "macos")]
        if let Some(panel) = native_panel(window) {
            self.floating.parked = Some(handle);
            panel.orderOut(None);
            return true;
        }
        false
    }

    fn close_compact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hide_compact(window, cx) {
            window.remove_window();
        }
    }

    pub(crate) fn dismiss_compact(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = cx.windows().into_iter()
            .find(|w| self.compact_windows.contains(&w.window_id())) {
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, app| {
                    let _ = owner.update(app, |demo, cx| demo.close_compact(window, cx));
                });
            });
        }
    }
    pub(crate) fn expand_for_meeting(&mut self, cx: &mut Context<Self>) {
        if !self.floating.compact_height || self.compact_windows.is_empty() || self.panel_idle() {
            return;
        }
        self.floating.compact_height = false;
        for handle in cx.windows().into_iter().filter(|h| self.compact_windows.contains(&h.window_id())) {
            let _ = handle.update(cx, |_, window, _| {
                let bounds = window.bounds();
                if bounds.size.height < px(300.) {
                    window.resize(size(bounds.size.width, px(440.)));
                }
            });
        }
    }
    fn panel_header(&self,cx:&Context<Self>)->gpui::Div {
        let private=self.floating.hidden;
        let pinned=self.compact_pinned;
        let tool=|id:&'static str,icon:&'static str,label:&'static str,active:bool|{
            button(id).debug_selector(move||id.into()).aria_label(label)
                .size(px(32.)).p_0().flex().items_center().justify_center()
                .bg(rgb(theme::CANVAS)).border_color(rgb(theme::CANVAS))
                .when(active,|v|v.bg(rgb(theme::SELECTED)))
                .hover(|v|v.bg(rgb(theme::CONTROL)))
                .child(theme::icon(icon).text_color(rgb(if active{theme::HINT}else{theme::MUTED})))
        };
        div().flex().items_center().flex_shrink_0().gap_1().pb_2().border_b_1().border_color(rgb(theme::EDGE))
            .child(button("panel-main").px_1().flex().items_center().gap_2()
                .aria_label(tr("Abrir Nexus Echo","Open Nexus Echo")).bg(rgb(theme::CANVAS)).border_color(rgb(theme::CANVAS))
                .hover(|v|v.bg(rgb(theme::SURFACE)))
                .child(div().flex().items_center().gap(px(2.)).children([7.,14.,21.,14.,7.].into_iter().map(|h|
                    div().w(px(3.)).h(px(h)).rounded_full().bg(rgb(theme::ACCENT)))))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Nexus Echo"))
                .on_click(cx.listener(|this,_,_,cx|this.tray_action(crate::tray::Action::Main,cx))))
            .child(div().flex_1().h(px(32.)).on_mouse_down(gpui::MouseButton::Left,|_,window,_|window.start_window_move()))
            .child(tool("compact-pin","pin",if pinned{tr("Desfijar","Unpin")}else{tr("Fijar encima","Pin on top")},pinned)
                .on_click(cx.listener(|this,_,window,cx|{
                    let pin=!this.compact_pinned;
                    if set_pinned(window,pin){this.tray.blur_pending=false;this.floating.popup=false;this.compact_pinned=pin;cx.notify()}
                })))
            .child(tool("compact-hide",if private{"eye-off"}else{"eye"},if private{tr("Mostrar contenido","Show content")}else{tr("Ocultar contenido","Hide content")},private)
                .on_click(cx.listener(|this,_,_,cx|{this.floating.hidden=!this.floating.hidden;cx.notify()})))
            .when(!self.tray.available(), |header| header.child(
                tool("compact-close","close",tr("Cerrar copiloto","Close coach"),false)
                    .on_click(cx.listener(|this,_,window,cx|this.close_compact(window,cx)))))
    }
    pub(super) fn compact_panel(
        &self,
        _window: &mut Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let private = self.floating.hidden;
        let idle = self.panel_idle();
        let tab = self.floating.tab;
        let paused=self.advice_queue.paused;
        let status=if paused{tr("Sugerencias en pausa","Tips paused")}
            else if self.capture_ui.delayed(){tr("Whisper sin respuesta reciente","Whisper response delayed")}
            else if self.capture_ui.speech_status.contains("sin confirmar"){tr("Transcripción incompleta","Transcript incomplete")}
            else if self.capture_ui.local_whisper && self.capture_ui.in_call(){
                if self.capture_ui.speech_status.is_empty(){tr("Esperando a Whisper","Waiting for Whisper")}else{tr("Escucha activa","Listening")}
            }else if self.meeting_review["segments"].as_array().is_some_and(|s|!s.is_empty()){tr("Transcripción disponible","Transcript available")}
            else{tr("Sin transcripción","No transcript")};
        let tip = self
            .advice_queue
            .current
            .as_ref()
            .filter(|tip| Some(tip.session.as_str()) == self.meeting_ui.call.as_deref());
        let goals = self.meeting_review["agenda"]["objectives"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let progress = &self.meeting_review["workflow"]["progress"];
        let covered = goals
            .iter()
            .filter(|g| g["id"].as_str().is_some_and(|id| progress[id] == "done"))
            .count();
        let mut details = div()
            .id(("compact-details", tab))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        if !private && tab == 1 {
            if goals.is_empty() {
                details = details.child(tr(
                    "Agrega objetivos en Preparar.",
                    "Add objectives in Prepare.",
                ));
            }
            details = details.child(div().text_color(rgb(theme::HINT)).child(crate::ui_format!(
                "Pauta · {covered} de {}",
                "Agenda · {covered} of {}",
                goals.len()
            )));
            details = details.child(theme::progress(covered, goals.len()));
            for goal in goals {
                let status = goal["id"].as_str().and_then(|id| progress[id].as_str());
                let icon = match status {
                    Some("done") => "✓",
                    Some("partial") => "◐",
                    _ => "○",
                };
                if let Some(text) = goal["text"].as_str() {
                    details = details.child(
                        div()
                            .flex_shrink_0()
                            .whitespace_normal()
                            .child(format!("{icon}  {text}")),
                    );
                }
            }
        }
        div().size_full().bg(rgb(theme::CANVAS)).text_color(rgb(theme::TEXT)).font_family(theme::font(cx)).text_size(px(14.))
            .p_3().flex().flex_col().gap_2()
            .when_some(self.floating.panel_focus.as_ref(), |v,focus|v.track_focus(focus))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let close_modifier = if cfg!(target_os = "macos") { key.modifiers.platform } else { key.modifiers.control };
                if key.key == "escape" || (key.key == "w" && close_modifier) {
                    this.close_compact(window, cx);
                    cx.stop_propagation();
                    return;
                }
                if !private && ((this.shortcut_alt && event.keystroke.modifiers.alt && !event.keystroke.modifiers.control) || (!this.shortcut_alt && event.keystroke.modifiers.control && !event.keystroke.modifiers.alt)) && event.keystroke.key == "n" { this.advice_queue.next(); cx.notify(); cx.stop_propagation(); return; }
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift { window.focus_prev(cx); } else { window.focus_next(cx); }
                    cx.stop_propagation();
                }
            }))
            .child(self.panel_header(cx))
            .when(idle && !private, |v|v.child(self.tray_summary(cx)))
            .when(self.capture_ui.busy(),|v|v.child(self.capture_status_bar(private,cx)))
            .when(private,|v|v.child(div().id("masked").debug_selector(||"masked".into()).flex_1().flex().flex_col().items_center().justify_center().gap_2()
                .child(theme::signal()).child(tr("Contenido oculto","Content hidden"))))
            .when(!private && !idle,|v|v.child(div().flex().flex_wrap().gap_1().flex_shrink_0()
                .children([tr("Guía","Tips"),tr("Pauta","Agenda"),tr("IA","AI"),tr("Ajustes","Options")].into_iter().enumerate().map(|(i,label)|
                    button(("float-tab",i)).aria_label(label).aria_selected(tab==i).debug_selector(move||format!("float-tab-{i}")).flex_1().flex().justify_center().items_center().px_1().text_size(px(13.)).text_color(rgb(theme::MUTED)).bg(rgb(theme::CANVAS)).border_color(rgb(theme::CANVAS)).hover(|v|v.bg(rgb(theme::SURFACE))).child(label)
                    .when(tab==i,|b|b.bg(rgb(theme::SELECTED)).border_color(rgb(theme::SELECTED)).text_color(rgb(theme::HINT)))
                    .on_click(cx.listener(move|this,_,_,cx|{this.floating.tab=i;cx.notify()})))))
            .child(details

                        .when(self.reminder_call.as_deref() == self.meeting_ui.call.as_deref() && !self.reminder_message.is_empty(), |d| d.child(div().text_sm().whitespace_normal().child(crate::i18n::status(&self.reminder_message))))

            .when(tab==0,|d|d
            .child(div().flex().items_center().gap_1().flex_wrap()
              .child(div().text_xs().text_color(rgb(theme::HINT)).child(status))
              .child(button("pause-tips").debug_selector(||"pause-tips".into()).px_2().child(if paused{tr("Reanudar","Resume")}else{tr("Pausar guía","Pause tips")}).on_click(cx.listener(|this,_,_,cx|{this.advice_queue.toggle_pause();cx.notify()})))
              .when(self.advice_queue.can_undo(),|v|v.child(button("recover-tip").child(tr("Deshacer","Undo")).on_click(cx.listener(|this,_,_,cx|{this.advice_queue.undo();cx.notify()})))))
            .child(div().id("float-tip").role(gpui::Role::Status).debug_selector(||"float-tip".into()).flex_shrink_0().p_3().rounded_xl().border_l_2().border_color(rgb(theme::ACCENT)).bg(rgb(theme::SELECTED)).flex().flex_col().gap_2()
                .child(div().text_xs().text_color(rgb(theme::HINT)).child(tip.map(|t|crate::meeting_ui::signal_title(&t.topic)).unwrap_or(tr("Próximo paso","Next step"))))
                .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).whitespace_normal().child(tip.map(|t|t.text.clone()).or_else(||paused.then(||tr("Reanuda la guía para ver sugerencias.","Resume tips to see suggestions.").to_owned())).or_else(||goals.iter().find(|g|g["id"].as_str().is_some_and(|id|progress[id]!="done")).and_then(|g|g["text"].as_str()).map(str::to_owned)).unwrap_or_else(||crate::i18n::text("Esperando evidencia para sugerir").into()))))
                        .when(tip.is_some(),|d|d.child(div().text_sm().text_color(rgb(theme::MUTED)).whitespace_normal().child(tip.and_then(|a| self.meeting_review["segments"].as_array()?.iter().find(|s|s["id"].as_str()==Some(a.source.as_str()))?.get("text")?.as_str()).map(|s|crate::ui_format!("Fuente · {}","Source · {}",s.chars().take(180).collect::<String>())).unwrap_or_default())))
            .when(tip.is_some(),|d|d.child(div().text_sm().child(crate::ui_format!("{} consejos pendientes","{} tips queued", self.advice_queue.pending_len())))
            .child(div().flex().flex_wrap().gap_1().flex_shrink_0()
            .child(button("advice-next").bg(rgb(theme::ACCENT)).hover(|s|s.bg(rgb(theme::ACCENT_HOVER))).text_color(rgb(theme::CANVAS)).on_click(cx.listener(|this, _, _, cx| { this.advice_queue.next(); cx.notify(); })).child(crate::i18n::text("Siguiente")))
            .child(button("advice-resolved").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.resolve(); cx.notify(); })).child(crate::i18n::text("Ya resuelto")))
            .child(button("advice-useful").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.feedback("útil"); cx.notify(); })).child(crate::i18n::text("Útil")))
            .child(button("advice-irrelevant").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.feedback("irrelevante"); cx.notify(); })).child(crate::i18n::text("Irrelevante")))))
            .when_some((self.meeting_review["callId"].as_str()==self.meeting_ui.call.as_deref()).then(||self.meeting_review["segments"].as_array()).flatten().and_then(|items|items.last()).and_then(|item|item["id"].as_str()).map(str::to_owned), |d,id| d.child(button("mark-latest").on_click(cx.listener(move |this,_,_,cx| { this.bookmark_action(Some(id.clone()),cx); })).child(crate::i18n::text("Marcar última intervención"))))
)
            .when(tab==2,|d|d.child(self.coach_panel(cx)))
            .when(tab==3,|d|d.when(cfg!(windows),|d|d.child(button("global-shortcuts").on_click(cx.listener(|this,_,_,cx| this.toggle_global_hotkeys(cx))).child(if self.hotkeys.is_some() { crate::i18n::text("Desactivar atajos globales") } else { crate::i18n::text("Activar atajos globales") })))
            .when(!self.hotkeys_status.is_empty(), |d|d.child(div().text_sm().child(crate::i18n::status(&self.hotkeys_status))))
            .when(self.hotkeys.is_some(),|d|d.child(div().text_sm().child(if self.shortcut_alt { crate::i18n::text("Ctrl+Mayús+V/N/M: mostrar / siguiente / marcar") } else { crate::i18n::text("Ctrl+Alt+V/N/M: mostrar / siguiente / marcar") })))            .child(button("shortcut-choice").on_click(cx.listener(|this,_,_,cx| { if this.hotkeys.is_some() { this.hotkeys_status=crate::i18n::text("Desactiva los atajos globales antes de cambiar la combinación.").into(); } else { this.shortcut_alt=!this.shortcut_alt; crate::global_hotkeys::save(false,this.shortcut_alt); } cx.notify(); })).child(if self.shortcut_alt { crate::i18n::text("Siguiente: Alt+N (cambiar)") } else { crate::i18n::text("Siguiente: Ctrl+N (cambiar)") }))
            .child(button("auto-progress").on_click(cx.listener(|this,_,_,cx| { this.auto_report=!this.auto_report; if this.auto_report { this.maybe_apply_agenda_report(cx); } cx.notify(); })).child(if self.auto_report { crate::i18n::text("Aplicación automática de informes: activada") } else { crate::i18n::text("Aplicación automática de informes: desactivada") }))
            .child(div().text_sm().child(crate::i18n::text("Cierre estimado:")))
            .child(div().flex().gap_1().child(button("close-15").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(15,cx))).child("15 min"))
                .child(button("close-30").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(30,cx))).child("30 min"))
                .child(button("close-60").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(60,cx))).child("60 min")))))
            .child(div().flex_shrink_0().text_xs().whitespace_normal().text_color(rgb(theme::MUTED)).child(tr("Si compartes el escritorio, el panel puede verse.","Desktop sharing may show this panel."))))
            .into_any_element()
    }
}

#[cfg(test)]
#[test]
fn unplugged_monitor(){
    let screen=Bounds::new(point(px(0.),px(24.)),size(px(1280.),px(800.)));
    let b=fit_bounds(screen,[3400.,-500.,360.,540.]).unwrap();
    assert!(b.right()<=screen.right() && b.top()>=screen.top());
    assert!(fit_bounds(screen,[0.,0.,f32::NAN,1.]).is_none());
}

#[cfg(test)]
#[test]
fn escape_closes_persistent_panel_without_stopping_capture() {
    let mut app = gpui::TestAppContext::single();
    let (view, main) = app.add_window_view(|_, cx| crate::gpui_interaction_tests::fixture_demo(cx));
    main.update(|_, app| view.update(app, |demo, cx| {
        demo.capture_ui.phase = crate::supervisor::CapturePhase::Recording;
        demo.open_compact(cx);
    }));
    main.run_until_parked();
    let handle = main.update(|_, app| app.windows().into_iter()
        .find(|w| view.read(app).compact_windows.contains(&w.window_id())).unwrap());
    let mut panel = gpui::VisualTestContext::from_window(handle, &main.cx);
    panel.update(|window, app| window.draw(app).clear(app));
    panel.simulate_keystrokes("escape");
    main.run_until_parked();
    main.update(|_, app| {
        assert!(view.read(app).compact_windows.is_empty());
        assert_eq!(app.windows().len(), 1);
        assert!(view.read(app).capture_ui.in_call());
    });
}
