use axum::Router;
use axum::{
    extract::{Request, State},
    http::Method,
    response::Response,
    routing::{any, get},
};

use crate::Server;

async fn transcription(state: State<Server>, req: Request) -> Response {
    let mut response = crate::calls::route(state, req).await;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

pub fn router() -> Router<Server> {
    let router = Router::new()
        .route("/desktop-metrics",get(crate::desktop_metrics::route))
        .route("/codex-notices", get(crate::codex_notices::route).post(crate::codex_notices::route))
        .route("/application-audio",any(crate::application_audio::route))
        .route("/native-transcription/{*path}",any(crate::native_ingest::route))
        .route("/", any(home))
        .route("/settings", any(settings))
        .route("/live-lab", any(live))
        .route("/transcription-mode", any(transcription))
        .route("/realtime-transcription", any(crate::realtime::route))
        .route(
            "/realtime-transcription/{*path}",
            any(crate::realtime::route),
        )
        .route("/copilot-audio-worklet.js", get(crate::web::worklet))
        .route("/speak-advice", any(crate::speech::route))
        .route(
            "/settings/audio-health",
            any(crate::audio_health::audio_health),
        )
        .route("/settings/models", any(crate::settings::files))
        .route("/settings/credentials", any(crate::settings::files))
        .route("/settings/catalog", any(crate::settings::catalog))
        .route("/live-lab/session", any(crate::live_lab::route))
        .fallback(crate::calls::route);
    if !crate::web::enabled() {
        return router;
    }
    router
        .route("/copilot_web.js", get(crate::web::javascript))
        .route("/copilot_web_bg.wasm", get(crate::web::wasm))
        .route("/copilot_pcm.wasm", get(crate::web::pcm))
}

async fn home(state: State<Server>, req: Request) -> Response {
    if req.method() == Method::GET {
        crate::pages::home().await
    } else {
        crate::calls::route(state, req).await
    }
}
async fn settings(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req) {
        return crate::audio_health::denied();
    }
    if req.method() == Method::POST {
        return crate::settings::files(State(server), req).await;
    }
    crate::pages::settings(
        &server.public_host(),
        server.scheme,
        req.method(),
        req.headers(),
    )
}
async fn live(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req) {
        return crate::live_lab::error(
            axum::http::StatusCode::FORBIDDEN,
            "Laboratorio disponible solo en localhost y desde su misma página.",
        );
    }
    crate::pages::live_lab(
        &server.public_host(),
        server.scheme,
        req.method(),
        req.headers(),
    )
}
