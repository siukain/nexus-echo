use std::{path::Path, sync::LazyLock};

use axum::{
    body::Bytes,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));
const CRATE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web-client");
const FILES: [(&str, &str); 4] = [
    (
        "target/browser/copilot_web.js",
        "text/javascript; charset=utf-8",
    ),
    ("target/browser/copilot_web_bg.wasm", "application/wasm"),
    ("host/copilot-audio-worklet.js", "application/javascript"),
    ("target/browser/copilot_pcm.wasm", "application/wasm"),
];
static ASSETS: LazyLock<Option<[Bytes; 4]>> = LazyLock::new(|| {
    let setting = std::env::var("COPILOT_WASM_UI");
    if setting.as_deref() == Ok("0") {
        return None;
    }
    if let Some(bundle) = BUNDLED {
        return Some(bundle.map(Bytes::from_static));
    }
    if setting.is_err()
        && !FILES
            .iter()
            .all(|(file, _)| Path::new(CRATE).join(file).is_file())
    {
        return None;
    }
    let read = |index: usize| {
        let path = Path::new(CRATE).join(FILES[index].0);
        Bytes::from(std::fs::read(&path).unwrap_or_else(|error| {
            panic!(
                "No se pudo cargar {}: {error}. Ejecuta build-browser.",
                path.display()
            )
        }))
    };
    Some([read(0), read(1), read(2), read(3)])
});

pub fn enabled() -> bool {
    ASSETS.is_some()
}

fn asset(index: usize) -> Response {
    match &*ASSETS {
        Some(assets) => (
            [
                (header::CONTENT_TYPE, FILES[index].1),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            assets[index].clone(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn javascript() -> Response {
    asset(0)
}
pub async fn wasm() -> Response {
    asset(1)
}
pub async fn worklet() -> Response {
    if enabled() {
        asset(2)
    } else {
        (
            [
                (header::CONTENT_TYPE, "application/javascript"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            include_str!("../../../src/voice/copilot-audio-worklet.js"),
        )
            .into_response()
    }
}
pub async fn pcm() -> Response {
    asset(3)
}
