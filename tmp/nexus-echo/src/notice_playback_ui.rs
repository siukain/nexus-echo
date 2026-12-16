use crate::theme;
use super::{
    Demo, Page,
    capture_ui::{ScrollButtons, button},
    notice_root, play_notice,
};
use gpui::{Context, FontWeight, IntoElement, Role, div, prelude::*, px, rgb};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) struct PlayingNotice {
    pub session: String,
    pub title: String,
    pub summary: String,
    pub permission: bool,
}

enum PlaybackEvent {
    Started(PlayingNotice),
    Muted(bool),
    Finished(Result<String, String>),
}

fn codex_thread_url(session: &str) -> Option<String> {
    let groups: Vec<_> = session.split('-').collect();
    (groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(part, len)| {
            part.len() == len && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        }))
    .then(|| format!("codex://threads/{session}"))
}

#[derive(Default)]
pub(super) struct NoticePlaybackUi {
    pub active: Option<PlayingNotice>,
    expanded: bool,
    muted: bool,
    mute_request: Arc<AtomicBool>,
    error: Option<String>,
    summary_scroll: ScrollButtons,
    #[cfg(windows)]
    window: Option<gpui::WindowHandle<NoticeWindow>>,
    #[cfg(windows)]
    opening_window: bool,
}

#[cfg(windows)]
struct NoticeWindow(gpui::WeakEntity<Demo>);

#[cfg(windows)]
impl gpui::Render for NoticeWindow {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.0.update(cx, |owner, cx| {
            let height = px(if owner.notice_playback.expanded {
                360.
            } else {
                215.
            });
            (
                height,
                owner
                    .notice_playback_popup(true, height, cx)
                    .into_any_element(),
            )
        });
        match content {
            Ok((height, element)) => {
                let viewport = window.viewport_size();
                if viewport.height != height {
                    window.on_next_frame(move |window, _| {
                        window.resize(gpui::size(viewport.width, height))
                    });
                }
                element
            }
            Err(_) => {
                window.on_next_frame(|window, _| window.remove_window());
                div().into_any_element()
            }
        }
    }
}

impl NoticePlaybackUi {
    pub fn dismiss(&mut self) {
        self.active = None;
        self.expanded = false;
        self.muted = false;
        self.mute_request = Default::default();
        self.error = None;
        self.summary_scroll.scroll.set_offset(Default::default());
    }

    pub fn visible(&self) -> bool {
        self.active.is_some() || self.error.is_some()
    }
}

impl Demo {
    pub(super) fn dismiss_notice_popup(&mut self, cx: &mut Context<Self>) {
        self.notice_playback.dismiss();
        #[cfg(windows)]
        if let Some(handle) = self.notice_playback.window.take() {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        cx.notify();
    }

    #[cfg(windows)]
    fn show_notice_popup(&mut self, cx: &mut Context<Self>) {
        use gpui::{Bounds, WindowBounds, WindowKind, WindowOptions, point, size};
        if self.notice_playback.window.is_some() || self.notice_playback.opening_window {
            return;
        }
        let Some(display) = cx.primary_display() else {
            return;
        };
        let area = display.visible_bounds();
        let width = px(420.).min(area.size.width);
        let bounds = Bounds::new(
            point(area.right() - width - px(16.), area.top() + px(24.)),
            size(width, px(215.)),
        );
        self.notice_playback.opening_window = true;
        let owner = cx.entity();
        let listener = owner.downgrade();
        let popup = cx.open_window(
            WindowOptions {
                kind: WindowKind::PopUp,
                focus: false,
                titlebar: None,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                display_id: Some(display.id()),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(crate::i18n::text("Aviso de Codex · Nexus Echo"));
                cx.new(|cx: &mut Context<NoticeWindow>| {
                    cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                    NoticeWindow(listener)
                })
            },
        );
        cx.spawn(async move |this, cx| {
            let mut popup = popup.await.ok();
            let _ = this.update(cx, |this, _| {
                this.notice_playback.opening_window = false;
                if this.notice_playback.visible() {
                    this.notice_playback.window = popup.take();
                }
            });
            if let Some(handle) = popup {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    pub(super) fn start_notice_playback(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.voice_busy {
            return;
        }
        if !self.server_online && !path.with_extension("wav").is_file() {
            self.notice_playback.error = Some(crate::i18n::text("Servidor de voz no disponible").into());
            #[cfg(windows)]
            self.show_notice_popup(cx);
            cx.notify();
            return;
        }
        let title = self
            .notices
            .iter()
            .find(|group| {
                group
                    .items
                    .iter()
                    .any(|notice| notice.summary_file.as_ref() == Some(&path))
            })
            .map(|group| group.title.clone());
        self.dismiss_notice_popup(cx);
        self.voice_busy = true;
        self.voice_cancel = Default::default();
        self.voice_status = crate::i18n::text("Preparando audio…").into();
        let cancel = self.voice_cancel.clone();
        let port = self.port;
        let (sender, events) = std::sync::mpsc::channel();
        let worker_cancel = cancel.clone();
        let mute_request = self.notice_playback.mute_request.clone();
        let worker = std::thread::Builder::new()
            .name("codex-notice-audio".into())
            .spawn(move || {
                let result = play_notice(
                    port,
                    &notice_root(),
                    &path,
                    &worker_cancel,
                    title,
                    |notice| {
                        let _ = sender.send(PlaybackEvent::Started(notice));
                    },
                    &mute_request,
                    |muted| {
                        let _ = sender.send(PlaybackEvent::Muted(muted));
                    },
                );
                let _ = sender.send(PlaybackEvent::Finished(result));
            });
        if let Err(error) = worker {
            self.voice_busy = false;
            self.notice_playback.error =
                Some(crate::ui_format!("No se pudo iniciar el reproductor. {error}","Could not start player. {error}"));
            #[cfg(windows)]
            self.show_notice_popup(cx);
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = loop {
                match events.try_recv() {
                    Ok(PlaybackEvent::Started(notice)) => {
                        if this
                            .update(cx, |this, cx| {
                                if !cancel.load(Ordering::Acquire) {
                                    this.notice_playback.active = Some(notice);
                                    this.voice_status = crate::i18n::text("Leyendo resumen…").into();
                                    #[cfg(windows)]
                                    this.show_notice_popup(cx);
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            cancel.store(true, Ordering::Release);
                            return;
                        }
                    }
                    Ok(PlaybackEvent::Muted(muted)) => {
                        let _ = this.update(cx, |this, cx| {
                            if this.notice_playback.active.is_some() {
                                this.notice_playback.muted = muted;
                                cx.notify();
                            }
                        });
                    }
                    Ok(PlaybackEvent::Finished(result)) => break result,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        break Err(crate::i18n::text("El reproductor se desconectó").into());
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.voice_busy = false;
                this.dismiss_notice_popup(cx);
                if !cancel.load(Ordering::Acquire) {
                    match result {
                        Ok(message) => this.voice_status = message,
                        Err(error) => {
                            this.voice_status = crate::ui_format!("No se pudo leer el aviso. {error}","Could not read notification. {error}");
                            this.notice_playback.error = Some(this.voice_status.clone());
                            #[cfg(windows)]
                            this.show_notice_popup(cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn notice_playback_popup(
        &self,
        compact: bool,
        window_height: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = &self.notice_playback;
        div()
            .id("notice-playback-popup")
            .debug_selector(|| "notice-playback-popup".into())
            .occlude()
            .when(cfg!(windows), |card| card.size_full())
            .when(!cfg!(windows), |card| card.absolute().bottom_3().right_3())
            .min_w_0()
            .when(!cfg!(windows) && compact, |card| card.left_3())
            .when(!cfg!(windows) && !compact, |card| card.w(px(420.)))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_xl()
            .shadow_lg()
            .bg(rgb(theme::SURFACE)).text_color(rgb(theme::TEXT))
            .border_1()
            .border_color(rgb(theme::EDGE))
            .when_some(state.active.as_ref(), |card, notice| {
                let session = notice.session.clone();
                let can_open = self.notices.iter().any(|group| group.session == session);
                let permission_url = notice
                    .permission
                    .then(|| codex_thread_url(&session))
                    .flatten();
                let playback_label = if state.muted {
                    crate::i18n::text("Codex · audio silenciado")
                } else {
                    crate::i18n::text("Codex · leyendo resumen")
                };
                let expand_label = if state.expanded {
                    crate::i18n::text("Contraer resumen")
                } else {
                    crate::i18n::text("Ver resumen")
                };
                let mute_label = if state.muted {
                    crate::i18n::text("Restaurar audio")
                } else {
                    crate::i18n::text("Silenciar")
                };
                card.child(
                    div()
                        .id("notice-popup-header")
                        .when(cfg!(windows), |header| {
                            header.window_control_area(gpui::WindowControlArea::Drag)
                        })
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .id("notice-playing-status")
                                .role(Role::Status)
                                .aria_label(playback_label)
                                .text_sm()
                                .text_color(rgb(theme::HINT))
                                .child(playback_label),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(notice.title.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            button("notice-expand")
                                .debug_selector(|| "notice-expand".into())
                                .aria_label(expand_label)
                                .aria_expanded(state.expanded)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.notice_playback.expanded = !this.notice_playback.expanded;
                                    cx.notify();
                                }))
                                .child(if state.expanded {
                                    crate::i18n::text("Contraer")
                                } else {
                                    crate::i18n::text("Ver resumen")
                                }),
                        )
                        .child(
                            button("notice-mute")
                                .debug_selector(|| "notice-mute".into())
                                .aria_label(mute_label)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_notice_mute(cx)))
                                .child(mute_label),
                        )
                        .child(
                            button("notice-stop")
                                .debug_selector(|| "notice-stop".into())
                                .aria_label(crate::i18n::text("Detener lectura"))
                                .bg(rgb(theme::DANGER_BG))
                                .border_color(rgb(theme::DANGER_BG))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.voice_cancel.store(true, Ordering::Release);
                                    this.voice_status = crate::i18n::text("Lectura detenida").into();
                                    this.dismiss_notice_popup(cx);
                                    cx.notify();
                                }))
                                .child(crate::i18n::text("Detener")),
                        ),
                )
                .when_some(permission_url, |card, url| {
                    card.child(
                        button("notice-review-permission")
                            .aria_label(crate::i18n::text("Revisar permiso en Codex"))
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(crate::i18n::text("Revisar permiso en Codex")),
                    )
                })
                .when_some(state.error.as_ref(), |card, error| {
                    card.child(div().text_sm().child(error.clone()))
                })
                .when(state.expanded, |card| {
                    card.child(
                        div()
                            .flex()
                            .gap_1()
                            .max_h(window_height * 0.3)
                            .child(
                                div()
                                    .id("notice-full-summary")
                                    .debug_selector(|| "notice-full-summary".into())
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&state.summary_scroll.scroll)
                                    .p_2()
                                    .rounded_lg()
                                    .bg(rgb(theme::RAIL))
                                    .whitespace_normal()
                                    .child(notice.summary.clone()),
                            )
                            .child(state.summary_scroll.scrollbar(crate::i18n::text("Desplazar resumen completo"))),
                    )
                    .when(notice.permission, |card| {
                        card.child(
                            div()
                                .text_sm()
                                .child(crate::i18n::text("Revisa la solicitud de permiso en Codex.")),
                        )
                    })
                    .when(can_open, |card| {
                        card.child(
                            button("notice-open-session")
                                .aria_label(crate::i18n::text("Ver avisos de la sesión"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.page = Page::Codex;
                                    this.selected_session = Some(session.clone());
                                    this.notice_detail_open = true;
                                    cx.notify();
                                }))
                                .child(crate::i18n::text("Ver avisos de la sesión")),
                        )
                    })
                })
            })
            .when(state.active.is_none(), |card| {
                card.when_some(state.error.as_ref(), |card, error| {
                    card.child(
                        div()
                            .id("notice-playback-error")
                            .role(Role::Alert)
                            .text_sm()
                            .child(error.clone()),
                    )
                    .child(
                        button("notice-audio-dismiss")
                            .aria_label(crate::i18n::text("Cerrar aviso de audio"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dismiss_notice_popup(cx);
                                cx.notify();
                            }))
                            .child(crate::i18n::text("Cerrar")),
                    )
                })
            })
    }

    fn toggle_notice_mute(&mut self, cx: &mut Context<Self>) {
        if self.notice_playback.active.is_some() {
            self.notice_playback
                .mute_request
                .fetch_xor(true, Ordering::AcqRel);
            cx.notify();
        }
    }
}

pub(super) fn play_controlled_notice(
    path: &Path,
    cancel: &AtomicBool,
    mute_request: &AtomicBool,
    started: impl FnOnce(),
    mut mute_changed: impl FnMut(bool),
) -> Result<String, String> {
    if cancel.load(Ordering::Acquire) {
        return Ok(crate::i18n::text("Voz detenida").into());
    }
    let mut muted = false;
    let mut offset = 0.0;
    let mut player = super::launch_audio_player(path, offset, muted)?;
    let mut segment_start = Instant::now();
    if !cancel.load(Ordering::Acquire) {
        started();
    }
    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = player.kill();
            let _ = player.wait();
            return Ok(crate::i18n::text("Voz detenida").into());
        }
        match player.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(crate::i18n::text("Lectura terminada").into()),
            Ok(Some(_)) => return Err(crate::i18n::text("No se pudo reproducir el audio").into()),
            Err(error) => {
                let _ = player.kill();
                let _ = player.wait();
                return Err(error.to_string());
            }
            Ok(None) => {}
        }
        let desired_mute = mute_request.load(Ordering::Acquire);
        if desired_mute != muted {
            // ffplay only accepts volume at startup; keep the same clip and its last seek position.
            offset += segment_start.elapsed().as_secs_f64();
            let _ = player.kill();
            let _ = player.wait();
            if cancel.load(Ordering::Acquire) {
                return Ok(crate::i18n::text("Voz detenida").into());
            }
            player = super::launch_audio_player(path, offset, desired_mute)?;
            segment_start = Instant::now();
            muted = desired_mute;
            mute_changed(muted);
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui_interaction_tests::fixture_demo;
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
    use serde_json::json;

    #[test]
    fn links_only_to_the_exact_codex_thread_id() {
        let id = "00000000-0000-0000-0000-000000000001";
        assert_eq!(codex_thread_url(id), Some(format!("codex://threads/{id}")));
        assert_eq!(codex_thread_url(&format!("{id}?action=allow")), None);
        assert_eq!(codex_thread_url("sin-id"), None);
    }

    fn wait_for(cx: &mut VisualTestContext, view: &Entity<Demo>, done: impl Fn(&Demo) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        loop {
            cx.executor().advance_clock(Duration::from_millis(30));
            cx.run_until_parked();
            let (ready, status) = cx.update(|_, app| {
                let demo = view.read(app);
                (done(demo), demo.voice_status.clone())
            });
            if ready {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "unexpected playback state: {status}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn notice_controls(cx: &mut VisualTestContext, _view: &Entity<Demo>) -> VisualTestContext {
        #[cfg(windows)]
        {
            wait_for(cx, _view, |demo| demo.notice_playback.window.is_some());
            let handle = cx.update(|_, app| _view.read(app).notice_playback.window.unwrap());
            assert!(cx.debug_bounds("notice-expand").is_none());
            VisualTestContext::from_window(handle.into(), &cx.cx)
        }
        #[cfg(not(windows))]
        {
            cx.clone()
        }
    }

    fn silent_notice(dir: &std::path::Path, name: &str, summary: &str, seconds: u32) -> PathBuf {
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, json!({"provider":"realtime","summary":summary,"event":{"session_id":name,"event":"Stop"}}).to_string()).unwrap();
        let bytes = 16_000 * seconds;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        std::fs::write(path.with_extension("wav"), wav).unwrap();
        path
    }

    #[test]
    #[ignore = "requires ffplay configured with SDL dummy audio"]
    fn popup_follows_owned_player_start_finish_stop_and_error() {
        assert_eq!(std::env::var("SDL_AUDIODRIVER").as_deref(), Ok("dummy"));
        let dir = tempfile::tempdir().unwrap();
        let full_summary = "Resumen ficticio de la sesión. ".repeat(45);
        let first = silent_notice(dir.path(), "first", &full_summary, 2);
        let second = silent_notice(dir.path(), "second", "Segundo resumen ficticio", 4);
        let broken = dir.path().join("broken.json");
        std::fs::write(&broken, "{").unwrap();
        std::fs::write(broken.with_extension("wav"), b"unused").unwrap();
        let mut app = TestAppContext::single();
        let (view, cx) = app.add_window_view(|_, cx| fixture_demo(cx));
        cx.simulate_resize(size(px(420.), px(400.)));
        cx.update(|_, app| view.update(app, |demo, cx| demo.start_notice_playback(first, cx)));
        wait_for(cx, &view, |demo| demo.notice_playback.active.is_some());
        cx.update(|_, app| {
            view.update(app, |demo, cx| {
                demo.start_notice_playback(second.clone(), cx);
                let popup = demo.notice_playback.active.as_ref().unwrap();
                assert_eq!(popup.session, "first");
                assert_eq!(popup.summary, full_summary);
            })
        });
        let mut controls = notice_controls(cx, &view);
        let expand = controls.debug_bounds("notice-expand").unwrap();
        controls.simulate_click(expand.center(), Modifiers::none());
        let popup = controls.debug_bounds("notice-playback-popup").unwrap();
        assert!(popup.top() >= px(0.) && popup.bottom() <= px(400.));
        assert!(controls.debug_bounds("notice-full-summary").is_some());
        wait_for(cx, &view, |demo| !demo.voice_busy);
        cx.update(|_, app| {
            let demo = view.read(app);
            assert_eq!(demo.voice_status, crate::i18n::text("Lectura terminada"));
            assert!(!demo.notice_playback.visible());
        });
        cx.update(|_, app| view.update(app, |demo, cx| demo.start_notice_playback(second, cx)));
        wait_for(cx, &view, |demo| {
            demo.notice_playback
                .active
                .as_ref()
                .is_some_and(|notice| notice.session == "second")
        });
        let mut controls = notice_controls(cx, &view);
        let mute = controls.debug_bounds("notice-mute").unwrap();
        controls.simulate_click(mute.center(), Modifiers::none());
        wait_for(cx, &view, |demo| demo.notice_playback.muted);
        cx.update(|_, app| {
            assert_eq!(
                view.read(app)
                    .notice_playback
                    .active
                    .as_ref()
                    .unwrap()
                    .session,
                "second"
            )
        });
        let unmute = controls.debug_bounds("notice-mute").unwrap();
        controls.simulate_click(unmute.center(), Modifiers::none());
        wait_for(cx, &view, |demo| !demo.notice_playback.muted);
        let stop = controls.debug_bounds("notice-stop").unwrap();
        controls.simulate_click(stop.center(), Modifiers::none());
        wait_for(cx, &view, |demo| !demo.voice_busy);
        cx.update(|_, app| {
            let demo = view.read(app);
            assert_eq!(demo.voice_status, crate::i18n::text("Lectura detenida"));
            assert!(!demo.notice_playback.visible());
            assert!(!demo.voice_paused);
        });
        cx.update(|_, app| view.update(app, |demo, cx| demo.start_notice_playback(broken, cx)));
        wait_for(cx, &view, |demo| !demo.voice_busy);
        cx.update(|_, app| {
            let demo = view.read(app);
            assert!(demo.notice_playback.active.is_none());
            assert!(
                demo.notice_playback
                    .error
                    .as_ref()
                    .unwrap()
                    .contains("Aviso inválido")
            );
        });
    }
}
