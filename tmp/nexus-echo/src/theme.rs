//! Nexus Echo desktop palette. Colors are sRGB, shared by every GPUI window.
use gpui::{Div, FontWeight, div, prelude::*, px, rgb};
pub const CANVAS: u32 = 0x101116;
pub const RAIL: u32 = 0x15161d;
pub const SURFACE: u32 = 0x1c1d27;
pub const CONTROL: u32 = 0x262735;
pub const EDGE: u32 = 0x2c2d3a;
pub const HOVER: u32 = 0x353748;
pub const ACCENT: u32 = 0x8585ff;
pub const ACCENT_HOVER: u32 = 0xa2a2ff;
pub const SELECTED: u32 = 0x30305c;
pub const TEXT: u32 = 0xf2f2f7;
pub const MUTED: u32 = 0xa1a1b5;
pub const HINT: u32 = 0xb1b2ff;
pub const OK: u32 = 0x45c9ad;
pub const DANGER: u32 = 0xff626e;
pub const DANGER_BG: u32 = 0x421f2c;
pub const WARNING: u32 = 0xf0bf80;
pub const VIOLET: u32 = 0xad91ff;
pub const THUMB: u32 = 0x63647d;

pub fn font(cx: &gpui::App) -> &'static str {
    static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        let available = cx.text_system().all_font_names();
        ["Inter", "Geist", "Segoe UI Variable Text", "Segoe UI"]
            .into_iter()
            .find(|candidate| available.iter().any(|name| name == candidate))
            .unwrap_or("Segoe UI")
    })
}

// Use the Windows system icon font. Other platforms keep the text labels.
pub fn icon(glyph: &'static str) -> Div {
    div().when(cfg!(windows), |d| {
        d.flex_shrink_0()
            .text_size(px(16.))
            .font_family("Segoe MDL2 Assets")
            .child(glyph)
    })
}

pub fn brand() -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .py_3()
        .px_1()
        .mb_3()
        .child(
            div().flex().items_center().gap(px(3.)).children(
                [9., 19., 27., 16., 8.]
                    .into_iter()
                    .enumerate()
                    .map(|(i, h)| {
                        div().rounded_full().w(px(4.)).h(px(h)).bg(rgb(if i < 3 {
                            ACCENT
                        } else {
                            VIOLET
                        }))
                    }),
            ),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(19.))
                .child("Nexus Echo"),
        )
}
pub fn meter(value: f32) -> Div {
    let lit = (value.clamp(0., 1.) * 24.).ceil() as usize;
    div()
        .flex()
        .gap(px(2.))
        .items_center()
        .h(px(20.))
        .children((0..24).map(move |i| {
            div()
                .rounded_full()
                .w(px(4.))
                .h(px([6., 10., 14., 10., 18., 12., 8., 16.][i % 8]))
                .bg(rgb(if i >= lit {
                    HOVER
                } else if i < 14 {
                    ACCENT
                } else {
                    VIOLET
                }))
        }))
}
pub fn progress(done: usize, total: usize) -> Div {
    let percent = done.min(total) as f32 / total.max(1) as f32;
    div()
        .h(px(5.))
        .w_full()
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(HOVER))
        .child(
            div()
                .rounded_full()
                .h_full()
                .w(gpui::relative(percent))
                .bg(rgb(ACCENT)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: u32) -> f64 {
        let channel = |v: u32| {
            let n = (v & 255) as f64 / 255.;
            if n <= 0.04045 {
                n / 12.92
            } else {
                ((n + 0.055) / 1.055).powf(2.4)
            }
        };
        channel(c >> 16) * 0.2126 + channel(c >> 8) * 0.7152 + channel(c) * 0.0722
    }
    #[test]
    fn readable_controls() {
        for (fg, bg) in [
            (TEXT, CANVAS),
            (TEXT, SELECTED),
            (MUTED, SURFACE),
            (MUTED, CONTROL),
            (HINT, SELECTED),
            (ACCENT, CANVAS),
            (DANGER, DANGER_BG),
            (OK, SURFACE),
        ] {
            assert!(
                (luminance(fg) + 0.05) / (luminance(bg) + 0.05) >= 4.5,
                "{fg:x} on {bg:x}"
            );
        }
    }
}
