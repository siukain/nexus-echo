use axum::{
    Json,
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{settings::active_live_model, speech::setting, web};

const HOME: &str = include_str!("../pages/home.html");
const WORKFLOW: &str = include_str!("../pages/workflow.html");
const SETTINGS: &str = include_str!("../pages/settings.html");
const HTML: &str = "text/html; charset=utf-8";

fn theme(wasm: bool) -> &'static str {
    if wasm {
        include_str!("../pages/theme-wasm.js")
    } else {
        include_str!("../pages/theme-legacy.js")
    }
}

pub fn chunk_ms() -> u64 {
    let Some(raw) = setting("COPILOT_CHUNK_MS") else {
        return 2500;
    };
    let raw = raw.trim_start();
    let (digits, negative) = if let Some(rest) = raw.strip_prefix('-') {
        (rest, true)
    } else {
        (raw.strip_prefix('+').unwrap_or(raw), false)
    };
    let length = digits.bytes().take_while(u8::is_ascii_digit).count();
    let parsed = digits[..length].parse::<u64>().unwrap_or(2500);
    if negative { 1500 } else { parsed.max(1500) }
}

fn render_home(wasm: bool, interval: u64) -> String {
    let (realtime, microphone, recorder) = if wasm {
        (
            include_str!("../pages/realtime-wasm.js"),
            "",
            include_str!("../pages/recorder-wasm.html"),
        )
    } else {
        (
            include_str!("../pages/realtime-legacy.js"),
            include_str!("../pages/microphone.js"),
            include_str!("../pages/recorder-legacy.html"),
        )
    };
    let workflow = WORKFLOW
        .replace("@@THEME@@", theme(wasm))
        .replace("@@MICROPHONE@@", microphone);
    let page=HOME.replace("@@CHUNK_MS@@", &interval.to_string())
        .replace("@@REALTIME@@", realtime)
        .replace("@@WORKFLOW@@", &workflow)
        .replace("@@RECORDER@@", recorder);
    if wasm && cfg!(windows) {
        let bridge=include_str!("../pages/application-audio.js");
        page.replace("</body>",&format!("<script>{bridge}</script>\n</body>"))
    } else {page}
}

pub async fn home() -> Response {
    (
        [(header::CONTENT_TYPE, HTML)],
        render_home(web::enabled(), chunk_ms()).replace("</body>", concat!(include_str!("../pages/codex-notices.html"), "</body>")),
    )
        .into_response()
}

fn audio_port(key: &str, fallback: u16) -> u16 {
    setting(key)
        .and_then(|value| reqwest::Url::parse(&value).ok())
        .map(|url| {
            url.port()
                .unwrap_or_else(|| if url.scheme() == "https" { 443 } else { 80 })
        })
        .unwrap_or(fallback)
}

fn origin_allowed(host: &str, scheme: &str, method: &Method, headers: &HeaderMap) -> bool {
    if headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        != Some(host)
    {
        return false;
    }
    let origin = headers.get(header::ORIGIN);
    if *method == Method::GET && origin.is_none_or(|value| value.is_empty()) {
        return true;
    }
    origin.and_then(|value| value.to_str().ok()) == Some(&format!("{scheme}://{host}"))
}

pub fn settings(host: &str, scheme: &str, method: &Method, headers: &HeaderMap) -> Response {
    let error_headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_TYPE, "application/json; charset=utf-8"),
    ];
    if !origin_allowed(host, scheme, method, headers) {
        return (
            StatusCode::FORBIDDEN,
            error_headers,
            Json(json!({"error":"Solo localhost y mismo origen."})),
        )
            .into_response();
    }
    if *method != Method::GET {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            error_headers,
            Json(json!({"error":"Método o contenido inválido"})),
        )
            .into_response();
    }
    let wasm = web::enabled();
    let policy = if wasm {
        "default-src 'none'; script-src 'unsafe-inline' 'self' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'"
    } else {
        "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'"
    };
    let body = SETTINGS
        .replace(
            "@@DIARIZE_PORT@@",
            &audio_port("DIARIZE_URL", 15003).to_string(),
        )
        .replace("@@TTS_PORT@@", &audio_port("TTS_URL", 15002).to_string())
        .replace("@@THEME@@", theme(wasm));
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::CONTENT_TYPE, HTML),
        ],
        body,
    )
        .into_response()
}

pub fn live_lab(host: &str, scheme: &str, method: &Method, headers: &HeaderMap) -> Response {
    let cache = [(header::CACHE_CONTROL, "no-store")];
    if !origin_allowed(host, scheme, method, headers) {
        return (StatusCode::FORBIDDEN, cache, Json(json!({"error":"Laboratorio disponible solo en localhost y desde su misma página."}))).into_response();
    }
    if *method != Method::GET {
        return (
            StatusCode::NOT_FOUND,
            cache,
            Json(json!({"error":"Ruta desconocida"})),
        )
            .into_response();
    }
    let wasm = web::enabled();
    let page = if wasm {
        include_str!("../pages/live-wasm.html")
    } else {
        include_str!("../pages/live-legacy.html")
    };
    let body = page
        .replace("@@THEME@@", theme(wasm))
        .replace("gpt-live-1.1", active_live_model());
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CONTENT_TYPE, HTML),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_home_matches_rust_anything_recording() {
        let mut page = render_home(false, 2500);
        assert!(page.contains("Probar grabación local"));
        let start = page.find("// A local diagnostic uses the same recorder").unwrap();
        let end = page[start..].find("setInterval(()=>{const ms=").unwrap() + start;
        page.replace_range(start..end, "");
        let guards = "if(testStarting||testStreams.length)throw Error('Detén primero la prueba de grabación.');if(health&&(!health.brainReady||!(health.transcriptionReady??(health.diarize==='up'))))throw Error('El asistente o la transcripción no están disponibles. Inicia los servicios y pulsa Comprobar servicios.');";
        assert!(page.contains(guards));
        page = page.replacen(guards, "", 1);
        page = page.replacen("</script>\n\n<section id=\"screen-recording-panel\"", "</script>\n<section id=\"screen-recording-panel\"", 1);
        let expected = include_str!("../../app-cases/http/input-001-get-root.body");
        let mismatch = page.bytes().zip(expected.bytes()).position(|(a,b)| a != b).unwrap_or(page.len().min(expected.len()));
        assert!(page == expected, "legacy mismatch at byte {mismatch}");
    }

    #[test]
    fn wasm_home_includes_current_consumers() {
        let page = render_home(true, 4210);
        for marker in [
            "@@CHUNK_MS@@",
            "@@WORKFLOW@@",
            "@@THEME@@",
            "@@REALTIME@@",
            "@@RECORDER@@",
            "@@MICROPHONE@@",
        ] {
            assert!(!page.contains(marker), "{marker}");
        }
        assert!(page.contains("let captureChunkMs = 4210;"));
        assert!(page.contains("class RealtimeCapture"));
        assert!(page.contains("copilot_web_bg.wasm"));
        assert!(page.contains("screen-recording-panel"));
    }
}
