use crate::theme;
use crate::{Demo, button};
use gpui::{
    prelude::FluentBuilder, Bounds, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, WindowBounds, WindowOptions, div, point, px, rgb, size,
};


fn position_path() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("NexusEcho").join("compact-position.json"))
}
fn restored_bounds(area: Bounds<gpui::Pixels>) -> Option<Bounds<gpui::Pixels>> {
    let bytes = std::fs::read(position_path()?).ok()?;
    let a: [f32; 4] = serde_json::from_slice(&bytes).ok()?;
    if a.iter().any(|v| !v.is_finite()) || a[2] < 1. || a[3] < 1. { return None; }
    let w = px(a[2]).max(px(300.).min(area.size.width)).min(area.size.width);
    let h = px(a[3]).max(px(300.).min(area.size.height)).min(area.size.height);
    Some(Bounds::new(point(px(a[0]).max(area.left()).min(area.right()-w), px(a[1]).max(area.top()).min(area.bottom()-h)), size(w,h)))
}
fn save_bounds(window: &Window) {
    if cfg!(test) { return; }
    let Some(path) = position_path() else { return; };
    let bounds = match window.window_bounds() { WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b };
    let values = [f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height)];
    std::thread::spawn(move || { if let Some(dir)=path.parent() { let _=std::fs::create_dir_all(dir); } if let Ok(data)=serde_json::to_vec(&values) { let _=std::fs::write(path,data); } });
}
#[cfg(target_os="windows")]
fn set_pinned(window: &Window, pin: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, HWND_NOTOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_NOACTIVATE}};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return false; };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return false; };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe { SetWindowPos(hwnd, Some(if pin { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).is_ok() }
}
#[cfg(not(target_os="windows"))]
fn set_pinned(_: &Window, _: bool) -> bool { false }
impl Demo {
    pub(super) fn open_compact(&mut self, cx: &mut Context<Self>) {
        let Some(display) = cx.primary_display() else {
            return;
        };
        let area = display.visible_bounds();
        let width = px(360.).min(area.size.width);
        let height = px(540.).min(area.size.height);
        let bounds = restored_bounds(area).unwrap_or_else(|| Bounds::new(point(area.right() - width, area.top()), size(width, height)));
        let owner = cx.entity();
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(300.), px(300.))),
                display_id: Some(display.id()),
                is_resizable: true,
                focus: false,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(crate::i18n::text("Panel compacto · Nexus Echo"));
                let closing_owner = owner.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    save_bounds(window);
                    closing_owner.update(cx, |demo, cx| {
                        demo.compact_pinned = false;
                        demo.compact_windows.remove(&window.window_handle().window_id());
                        cx.notify();
                    });
                    true
                });
                owner.update(cx, |demo, _| {
                    demo.compact_windows
                        .insert(window.window_handle().window_id());
                });
                owner
            },
        );
        cx.spawn(async move |_this, _cx| {
            let _ = opening.await;
        })
        .detach();
    }

    pub(super) fn compact_panel(
        &self,
        _window: &mut Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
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
            .id("compact-details")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        if !goals.is_empty() {
            details = details.child(
                div()
                    .text_color(rgb(theme::HINT))
                    .child(crate::ui_format!("Pauta · {covered} de {}","Agenda · {covered} of {}", goals.len())),
            );
            details=details.child(theme::progress(covered,goals.len()));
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
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if ((this.shortcut_alt && event.keystroke.modifiers.alt && !event.keystroke.modifiers.control) || (!this.shortcut_alt && event.keystroke.modifiers.control && !event.keystroke.modifiers.alt)) && event.keystroke.key == "n" { this.advice_queue.next(); cx.notify(); cx.stop_propagation(); return; }
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift { window.focus_prev(cx); } else { window.focus_next(cx); }
                    cx.stop_propagation();
                }
            }))
            .child(div().flex().gap_2().child(div().text_lg().child(crate::i18n::text("Reunión en vivo"))).child(button("compact-pin").on_click(cx.listener(|this, _, window, cx| { let pin = !this.compact_pinned; if set_pinned(window, pin) { this.compact_pinned = pin; cx.notify(); } })).child(if self.compact_pinned { crate::i18n::text("Desfijar") } else { crate::i18n::text("Fijar encima") })))
            .child(div().flex_shrink_0().text_color(rgb(theme::TEXT)).child(self.capture_bar(cx)))
            .child(button("compact-close").debug_selector(|| "compact-close".into()).aria_label(crate::i18n::text("Cerrar panel compacto y volver a la ventana principal")).on_click(cx.listener(|this, _, window, _| { save_bounds(window); this.compact_pinned = false; this.compact_windows.remove(&window.window_handle().window_id()); window.remove_window(); })).child(crate::i18n::text("Volver")))
            .child(details
            .child(div().p_3().rounded_lg().border_l_2().border_color(rgb(theme::ACCENT)).bg(rgb(theme::SELECTED)).text_color(rgb(theme::TEXT)).text_lg().font_weight(gpui::FontWeight::SEMIBOLD).whitespace_normal().child(self.advice_queue.current.as_ref().map(|a| a.text.clone()).unwrap_or_else(|| crate::i18n::text("Esperando evidencia para sugerir").into())))
            .when(self.advice_queue.current.is_some(),|d|d.child(div().text_sm().text_color(rgb(theme::MUTED)).whitespace_normal().child(self.advice_queue.current.as_ref().and_then(|a| self.meeting_review["segments"].as_array()?.iter().find(|s|s["id"].as_str()==Some(a.source.as_str()))?.get("text")?.as_str()).map(|s|crate::ui_format!("Fuente · {}","Source · {}",s.chars().take(180).collect::<String>())).unwrap_or_default())))
            .child(div().text_sm().child(crate::ui_format!("{} consejos pendientes","{} tips queued", self.advice_queue.pending_len())))
            .child(div().flex().flex_wrap().gap_1().flex_shrink_0()
            .child(button("advice-next").bg(rgb(theme::ACCENT)).hover(|s|s.bg(rgb(theme::ACCENT_HOVER))).text_color(rgb(theme::CANVAS)).on_click(cx.listener(|this, _, _, cx| { this.advice_queue.next(); cx.notify(); })).child(crate::i18n::text("Siguiente")))
            .child(button("advice-resolved").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.resolve(); cx.notify(); })).child(crate::i18n::text("Ya resuelto")))
            .child(button("advice-useful").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.feedback("útil"); cx.notify(); })).child(crate::i18n::text("Útil")))
            .child(button("advice-irrelevant").on_click(cx.listener(|this, _, _, cx| { this.advice_queue.feedback("irrelevante"); cx.notify(); })).child(crate::i18n::text("Irrelevante"))))
            .when_some((self.meeting_review["callId"].as_str()==self.meeting_ui.call.as_deref()).then(||self.meeting_review["segments"].as_array()).flatten().and_then(|items|items.last()).and_then(|item|item["id"].as_str()).map(str::to_owned), |d,id| d.child(button("mark-latest").on_click(cx.listener(move |this,_,_,cx| { this.bookmark_action(Some(id.clone()),cx); })).child(crate::i18n::text("Marcar última intervención"))))
            .when(self.meeting_review["callId"].as_str()!=self.meeting_ui.call.as_deref() || self.meeting_review["segments"].as_array().is_none_or(|items|items.is_empty()), |d|d.child(div().text_sm().child(crate::i18n::text("Marcar: disponible al recibir una intervención."))))
            .child(button("panel-options")
                .aria_expanded(self.compact_options)
                .aria_label(if crate::i18n::english() {"Panel options"} else {"Opciones del panel"})
                .on_click(cx.listener(|this,_,_,cx| {this.compact_options = !this.compact_options;cx.notify();}))
                .flex().items_center().gap_2().child(theme::icon("\u{e713}"))
                .child(if crate::i18n::english() {"Panel options"} else {"Opciones del panel"})
                .child(if self.compact_options {"−"} else {"+"}))
            .when(self.compact_options,|d|d.child(button("global-shortcuts").on_click(cx.listener(|this,_,_,cx| this.toggle_global_hotkeys(cx))).child(if self.hotkeys.is_some() { crate::i18n::text("Desactivar atajos globales") } else { crate::i18n::text("Activar atajos globales") }))
            .when(!self.hotkeys_status.is_empty(), |d|d.child(div().text_sm().child(crate::i18n::status(&self.hotkeys_status))))
            .when(self.hotkeys.is_some(),|d|d.child(div().text_sm().child(if self.shortcut_alt { crate::i18n::text("Ctrl+Mayús+V/N/M: mostrar / siguiente / marcar") } else { crate::i18n::text("Ctrl+Alt+V/N/M: mostrar / siguiente / marcar") })))            .child(button("shortcut-choice").on_click(cx.listener(|this,_,_,cx| { if this.hotkeys.is_some() { this.hotkeys_status=crate::i18n::text("Desactiva los atajos globales antes de cambiar la combinación.").into(); } else { this.shortcut_alt=!this.shortcut_alt; crate::global_hotkeys::save(false,this.shortcut_alt); } cx.notify(); })).child(if self.shortcut_alt { crate::i18n::text("Siguiente: Alt+N (cambiar)") } else { crate::i18n::text("Siguiente: Ctrl+N (cambiar)") }))
            .child(button("auto-progress").on_click(cx.listener(|this,_,_,cx| { this.auto_report=!this.auto_report; if this.auto_report { this.maybe_apply_agenda_report(cx); } cx.notify(); })).child(if self.auto_report { crate::i18n::text("Aplicación automática de informes: activada") } else { crate::i18n::text("Aplicación automática de informes: desactivada") }))
            .child(div().text_sm().child(crate::i18n::text("Cierre estimado:")))
            .child(div().flex().gap_1().child(button("close-15").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(15,cx))).child("15 min"))
                .child(button("close-30").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(30,cx))).child("30 min"))
                .child(button("close-60").on_click(cx.listener(|this,_,_,cx| this.schedule_closing_reminder(60,cx))).child("60 min"))))
            .when(self.reminder_call.as_deref() == self.meeting_ui.call.as_deref() && !self.reminder_message.is_empty(), |d| d.child(div().text_sm().whitespace_normal().child(crate::i18n::status(&self.reminder_message))))
            .child(div().mt_2().text_xs().text_color(rgb(theme::MUTED)).whitespace_normal().child(crate::i18n::text("Al compartir el escritorio completo, otras personas podrían ver este panel.")))
            .child(div().text_xs().text_color(rgb(theme::MUTED)).whitespace_normal().child(crate::i18n::text("Usa el atajo indicado o Siguiente para avanzar; marca hitos en la ventana principal."))))
            .into_any_element()
    }
}


















