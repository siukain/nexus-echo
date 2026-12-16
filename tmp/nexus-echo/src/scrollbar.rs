use crate::theme;
use gpui::{
    Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollHandle,
    canvas, div, fill, point, prelude::*, px, rgb, size,
};
use std::{cell::Cell, rc::Rc};

fn thumb(bounds: Bounds<Pixels>, scroll: &ScrollHandle) -> Option<Bounds<Pixels>> {
    let max = scroll.max_offset().y;
    let height = bounds.size.height;
    if max <= px(0.) || height <= px(0.) {
        return None;
    }
    let thumb_height = (height * (height / (height + max))).clamp(px(26.).min(height), height);
    let travel = height - thumb_height;
    let ratio = (-scroll.offset().y / max).clamp(0., 1.);
    Some(Bounds::new(
        point(bounds.origin.x, bounds.origin.y + travel * ratio),
        size(bounds.size.width, thumb_height),
    ))
}

fn move_to(scroll: &ScrollHandle, y: Pixels) {
    let mut offset = scroll.offset();
    offset.y = y.clamp(-scroll.max_offset().y, px(0.));
    scroll.set_offset(offset);
}

#[derive(Default)]
pub(super) struct Scrollbar {
    drag: Rc<Cell<Option<Pixels>>>,
}

impl Scrollbar {
    /// Draw after the viewport has laid out, so the thumb uses the same frame as wheel scrolling.
    pub fn vertical(&self, label: &'static str, scroll: &ScrollHandle) -> impl IntoElement {
        let key_scroll = scroll.clone();
        let wheel_scroll = scroll.clone();
        let paint_scroll = scroll.clone();
        let drag = self.drag.clone();
        div()
            .id(label)
            .role(Role::ScrollBar)
            .aria_label(label)
            .aria_orientation(gpui::Orientation::Vertical)
            .focusable()
            .tab_stop(true)
            .w(px(14.))
            .h_full()
            .flex_shrink_0()
            .border_1()
            .border_color(rgb(theme::SURFACE))
            .rounded_md()
            .focus_visible(|style| style.border_color(rgb(theme::ACCENT_HOVER)))
            .on_key_down(move |event, window, cx| {
                let offset = key_scroll.offset().y;
                let page = key_scroll.bounds().size.height * 0.9;
                let target = match event.keystroke.key.as_str() {
                    "up" => offset + px(36.),
                    "down" => offset - px(36.),
                    "pageup" => offset + page,
                    "pagedown" => offset - page,
                    "home" => px(0.),
                    "end" => -key_scroll.max_offset().y,
                    _ => return,
                };
                move_to(&key_scroll, target);
                window.refresh();
                cx.stop_propagation();
            })
            .on_scroll(move |event, window, cx| {
                let old_offset = wheel_scroll.offset();
                move_to(
                    &wheel_scroll,
                    old_offset.y + event.delta.pixel_delta(px(36.)).y,
                );
                if old_offset != wheel_scroll.offset() {
                    window.refresh();
                    cx.stop_propagation();
                }
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let Some(thumb_bounds) = thumb(bounds, &paint_scroll) else {
                            return;
                        };
                        window.paint_quad(fill(bounds, rgb(theme::RAIL)));
                        window.paint_quad(fill(thumb_bounds, rgb(theme::THUMB)));
                        let drag_start = drag.clone();
                        let down_scroll = paint_scroll.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                            if !phase.bubble()
                                || event.button != MouseButton::Left
                                || !bounds.contains(&event.position)
                            {
                                return;
                            }
                            if thumb_bounds.contains(&event.position) {
                                drag_start.set(Some(event.position.y - thumb_bounds.origin.y));
                            } else {
                                let page = down_scroll.bounds().size.height * 0.9;
                                let direction = if event.position.y < thumb_bounds.origin.y {
                                    page
                                } else {
                                    -page
                                };
                                move_to(&down_scroll, down_scroll.offset().y + direction);
                                window.refresh();
                            }
                        });
                        let drag_move = drag.clone();
                        let move_scroll = paint_scroll.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                            if !phase.bubble() || event.pressed_button != Some(MouseButton::Left) {
                                return;
                            }
                            let Some(grab) = drag_move.get() else {
                                return;
                            };
                            let travel = bounds.size.height - thumb_bounds.size.height;
                            if travel <= px(0.) {
                                return;
                            }
                            let ratio = ((event.position.y - bounds.origin.y - grab) / travel)
                                .clamp(0., 1.);
                            move_to(&move_scroll, -move_scroll.max_offset().y * ratio);
                            window.refresh();
                        });
                        let drag_end = drag.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| drag_end.set(None));
                    },
                )
                .size_full(),
            )
    }
}
