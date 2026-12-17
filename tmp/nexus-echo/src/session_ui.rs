use crate::theme;
use super::{
    Demo,
    capture_ui::{ScrollButtons, button},
};
use gpui::{Context, FontWeight, IntoElement, Role, div, prelude::*, px, rgb};

#[derive(Default)]
pub(super) struct SessionUi {
    list: ScrollButtons,
    detail: ScrollButtons,
}

impl Demo {
    pub(super) fn session_workspace(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let group = self
            .notices
            .iter()
            .find(|group| self.selected_session.as_deref() == Some(&group.session));
        let show_detail = compact && self.notice_detail_open && group.is_some();
        let list = &self.session_ui.list;
        let detail = &self.session_ui.detail;
        div().flex_1().min_h_0().flex().flex_col().gap_2()
            .child(div().flex().items_center().justify_between().flex_wrap().gap_1()
                .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::text("Sesiones de Codex")))
                .child(div().text_sm().text_color(rgb(theme::MUTED)).child(crate::i18n::status(&self.notice_worker_status))))
            .child(div().flex().flex_wrap().gap_1()
                .child(button("toggle-voice").aria_label(if self.voice_paused {crate::i18n::text("Reanudar voz automática")} else {crate::i18n::text("Detener voz y pausar reproducción automática")})
                    .on_click(cx.listener(|this,_,_,cx|{if this.voice_paused {this.voice_paused=false;this.voice_status=crate::i18n::text("Voz automática activada para avisos nuevos").into();cx.notify();}else{this.stop_voice(cx);}}))
                    .child(if self.voice_paused {crate::i18n::text("Reanudar voz automática")} else {crate::i18n::text("Detener voz")}))
                .child(button("toggle-summaries").aria_label(if self.notices_paused {crate::i18n::text("Reanudar resúmenes")} else {crate::i18n::text("Pausar resúmenes")})
                    .on_click(cx.listener(|this,_,_,cx|this.toggle_notice_worker(cx)))
                    .child(if self.notices_paused {crate::i18n::text("Reanudar resúmenes")} else {crate::i18n::text("Pausar resúmenes")})))
            .child(div().text_sm().text_color(rgb(theme::MUTED)).child(crate::i18n::text("Actividad local · hasta 30 avisos recientes · las pausas duran hasta cerrar la app")))
            .child(div().flex_1().min_h_0().flex().gap_2()
                .when(!show_detail, |row| row
                    .child(div().when(compact, |list| list.flex_1()).when(!compact, |list| list.w(px(250.)).flex_shrink_0())
                        .min_w_0().min_h_0().flex().gap_1().p_3().bg(rgb(theme::SURFACE)).rounded_xl().border_1().border_color(rgb(theme::EDGE))
                        .child(div().id("notice-list").flex_1().min_w_0().min_h_0().overflow_y_scroll()
                            .track_scroll(&list.scroll).flex().flex_col().gap_1()
                            .child(div().flex_shrink_0().pl_2().font_weight(FontWeight::SEMIBOLD).child(crate::i18n::text("Sesiones con avisos")))
                            .when(self.notices.is_empty(), |panel| panel.child(div().p_2().child(crate::i18n::status(&self.notices_status))))
                            .children(self.notices.iter().enumerate().map(|(index, group)| {
                                let session = group.session.clone();
                                let title = group.title.clone();
                                let selected = self.selected_session.as_deref() == Some(&session);
                                list.button(("notice-session", index), cx).aria_label(title.clone()).aria_selected(selected)
                                    .flex_shrink_0().min_w_0().bg(rgb(if selected {theme::SELECTED} else {theme::CANVAS}))
                                    .border_color(rgb(if selected {theme::ACCENT} else {theme::EDGE}))
                                    .hover(|style| style.bg(rgb(theme::HOVER)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected_session = Some(session.clone());
                                        this.notice_detail_open = true;
                                        this.session_ui.detail.scroll.set_offset(Default::default());
                                        this.voice_status.clear();
                                        if compact { this.notice_back_focus.focus(window, cx); }
                                        cx.notify();
                                    }))
                                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                                    .child(div().text_xs().text_color(rgb(theme::MUTED))
                                        .child(format!("{} {}", group.items.len(), if group.items.len() == 1 { "aviso" } else { "avisos" })))
                            })))
                        .child(list.scrollbar(crate::i18n::text("Desplazar sesiones")))))
                .when(!compact || show_detail, |row| row
                    .child(div().flex_1().min_w_0().min_h_0().flex().flex_col().gap_2().p_3().bg(rgb(theme::SURFACE)).rounded_xl().border_1().border_color(rgb(theme::EDGE))
                        .when(show_detail, |panel| panel.child(button("notice-back").aria_label(crate::i18n::text("Volver a sesiones"))
                            .track_focus(&self.notice_back_focus).flex_shrink_0()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.notice_detail_open = false;
                                this.notice_anchor_focus.focus(window, cx);
                                cx.notify();
                            })).child(crate::i18n::text("‹ Volver a sesiones"))))
                        .when(group.is_none(), |panel| panel.child(div().p_2().child(crate::i18n::text("Selecciona una sesión para ver sus avisos."))))
                        .when_some(group, |panel, group| panel
                            .child(div().flex_shrink_0().px_2().font_weight(FontWeight::SEMIBOLD)
                                .whitespace_normal().child(group.title.clone()))
                            .child(div().flex_shrink_0().px_2().text_sm().text_color(rgb(theme::MUTED))
                                .child(crate::i18n::text("Del aviso más reciente al más antiguo")))
                            .when(!self.voice_status.is_empty(), |panel| panel.child(div().id("notice-audio-status")
                                .role(Role::Status).aria_label(crate::i18n::status(&self.voice_status)).text_sm().child(crate::i18n::status(&self.voice_status))))
                            .child(div().flex_1().min_h_0().flex().gap_1()
                                .child(div().id("notice-detail").flex_1().min_w_0().min_h_0().overflow_y_scroll()
                                    .track_scroll(&detail.scroll).flex().flex_col().gap_2().pr_1()
                                    .children(group.items.iter().enumerate().map(|(index, item)| {
                                        div().id(("notice-card", index)).flex_shrink_0().min_w_0().p_3().rounded_lg()
                                            .bg(rgb(if index == 0 {theme::SELECTED} else {theme::RAIL}))
                                            .border_1().border_color(rgb(if index == 0 {theme::EDGE} else {theme::EDGE}))
                                            .flex().flex_col().gap_1()
                                            .child(div().flex().flex_wrap().gap_2().items_center()
                                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                                                    .child(if index == 0 { crate::i18n::text("Aviso más reciente") } else { crate::i18n::text("Aviso anterior") }))
                                                .child(div().text_xs().text_color(rgb(theme::MUTED)).child(item.when())))
                                            .child(div().font_weight(FontWeight::SEMIBOLD).child(item.kind))
                                            .child(div().text_xs().text_color(rgb(theme::MUTED)).child(item.source))
                                            .when_some(item.summary_file.clone(), |card, path| card.child(
                                                detail.button(("listen-notice", index), cx)
                                                    .aria_label(if index == 0 { crate::i18n::text("Escuchar el aviso más reciente de esta sesión") } else { crate::i18n::text("Escuchar este aviso anterior") })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.start_notice_playback(path.clone(), cx);
                                                    })).child(crate::i18n::text("Escuchar este aviso"))))
                                            .child(div().min_w_0().whitespace_normal().child(item.body.clone()))
                                    })))
                                .child(detail.scrollbar(crate::i18n::text("Desplazar avisos de la sesión"))))))))
    }
}
