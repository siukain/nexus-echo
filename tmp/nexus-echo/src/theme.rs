//! Nexus Echo desktop palette. Colors are sRGB, shared by every GPUI window.
use gpui::{Div, FontWeight, div, prelude::*, px, rgb};
pub const CANVAS: u32 = 0x0e1219;
pub const RAIL: u32 = 0x121822;
pub const SURFACE: u32 = 0x171e29;
pub const CONTROL: u32 = 0x222e3d;
pub const EDGE: u32 = 0x293546;
pub const HOVER: u32 = 0x35465a;
pub const ACCENT: u32 = 0x65e4c5;
pub const ACCENT_HOVER: u32 = 0x92efd8;
pub const SELECTED: u32 = 0x173e3b;
pub const TEXT: u32 = 0xf2f6fb;
pub const MUTED: u32 = 0xa8b6c9;
pub const HINT: u32 = 0x87e6d1;
pub const OK: u32 = 0x59d7ac;
pub const DANGER: u32 = 0xff626e;
pub const DANGER_BG: u32 = 0x421f2c;
pub const WARNING: u32 = 0xf0bf80;
pub const VIOLET: u32 = 0x8bbafa;
pub const THUMB: u32 = 0x51647b;

#[cfg(target_os = "macos")]
pub fn font(_: &gpui::App) -> &'static str {
    ".SystemUIFont"
}

#[cfg(not(target_os = "macos"))]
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

// Inline strokes keep control icons independent of the OS icon fonts.
pub fn icon(glyph: &'static str) -> gpui::Svg {
    let path = match glyph {
        "calendar" | "\u{e787}" => "M5 5h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V7q0-2 2-2ZM7 3v4m10-4v4M3 10h18M7 15h4m3 0h3",
        "\u{e8bd}" => "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM7 9l3 3-3 3m6 0h4",
        "\u{e713}" => "M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zM13 15h4v4h-4z",
        "\u{e8a7}" | "\u{e7f4}" => "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM12 11h6v6h-6z",
        "\u{e774}" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M3 12h18M12 3q-8 9 0 18 8-9 0-18Z",
        "\u{e9d5}" => "M4 6l1.5 1.5L8 4.5M11 6h9M4 12l1.5 1.5L8 10.5M11 12h9M4 18l1.5 1.5L8 16.5M11 18h9",
        "\u{e768}" => "M7 4l12 8-12 8Z",
        "spark" => "M10 4l2.3 6.7L19 13l-6.7 2.3L10 22l-2.3-6.7L1 13l6.7-2.3ZM19 2v6m-3-3h6",
        "lock" => "M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3",
        "keys" => "M2 5h20v14H2zM6 9h1m3 0h1m3 0h1m3 0h.1M7 15h10",
        "pin" => "M15 3l6 6-3 1-4 5-1 5-9-9 5-1 5-4ZM8.5 15.5 3 21",
        "eye" => "M2 12Q12-3 22 12Q12 27 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
        "eye-off" => "M3 3l18 18M9 5q7-2 13 7l-3 4M5 7l-3 5q6 9 14 6M9 9a4 4 0 0 0 6 6",
        "close" => "M6 6l12 12M6 18 18 6",
        "history" => "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l3 2",
        "home" => "M3 11L12 3l9 8v10h-6v-7H9v7H3Z",
        "clients" => "M13 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M2 20a7 6 0 0 1 14 0M17 5a4 4 0 0 1 0 7m1 3q4 1 4 5",
        "mic" => "M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0ZM5 11a7 7 0 0 0 14 0M12 18v3M9 21h6",
        "sound" => "M3 9h4l5-4v14l-5-4H3ZM16 9q3 3 0 6m3-9q6 6 0 12",
        "disk" => "M3 14l3-9h12l3 9v5H3ZM3 14h18m-4 2.5h.5",
        "arrow" => "M9 6l6 6-6 6",
        "down" => "M6 9l6 6 6-6",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6",
        "paste" => "M8 5H5v16h14V5h-3M9 3h6v4H9ZM9 12h6m-6 4h4",
        "target" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
        "repeat" => "M20 10a8 8 0 0 0-14-3L3 10m0-6v6h6m-5 4a8 8 0 0 0 14 3l3-3m0 6v-6h-6",
        "check" => "M4 12l5 5L20 6",
        "link" => "M10 13a4 4 0 0 0 6 0l4-4a4 4 0 0 0-6-6l-2 2m2 6a4 4 0 0 0-6 0l-4 4a4 4 0 0 0 6 6l2-2",
        _ => return gpui::svg(),
    };
    let data = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#);
    gpui::svg().data(data.as_bytes()).size(px(17.)).flex_shrink_0().text_color(rgb(MUTED))
}

pub fn section(icon_name: &'static str, title: &'static str) -> Div {
    div().flex().items_center().gap_2().mb_1()
        .child(icon(icon_name).text_color(rgb(HINT)))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
}

// Decorative brand mark. It does not read the input device.
pub fn signal() -> Div {
    div().flex().items_center().gap(px(4.)).h(px(50.)).children(
        [4.,6.,10.,18.,9.,14.,27.,40.,22.,12.,24.,33.,18.,10.,14.,25.,43.,30.,17.,9.,16.,12.,6.,4.]
            .into_iter().enumerate().map(|(i,h)| {
                div().w(px(3.)).h(px(h)).rounded_full()
                    .bg(rgb(if i<13 {ACCENT} else {VIOLET})).opacity(0.32+h/72.)
            }))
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

pub fn card()->Div {
    div().min_w_0().flex_shrink_0().p_4().flex().flex_col().gap_2()
        .bg(rgb(SURFACE)).rounded_xl().border_1().border_color(rgb(EDGE))
}
