use std::{sync::LazyLock, time::Duration};

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{Server, speech::service_url};

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(2500))
        .build()
        .expect("HTTP client")
});

async fn ready(variable: &str, default: &str) -> bool {
    let base = service_url(variable, default);
    let url = format!("{}/health", base.trim_end_matches('/'));
    let Ok(answer) = CLIENT
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
    else {
        return false;
    };
    if answer.status().is_redirection() {
        return false;
    }
    answer
        .json::<Value>()
        .await
        .is_ok_and(|value| value["status"] == "ok")
}

pub(crate) fn respond(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(body),
    )
        .into_response()
}

pub(crate) fn same_origin(
    host: String,
    scheme: &str,
    method: &Method,
    headers: &HeaderMap,
) -> bool {
    let origin = format!("{scheme}://{host}");
    let host_matches = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        == Some(&host);
    let provided_origin = headers.get(header::ORIGIN);
    let origin_matches = provided_origin.and_then(|value| value.to_str().ok()) == Some(&origin);
    let absent_origin = provided_origin.is_none_or(|value| value.is_empty());
    host_matches && (origin_matches || method == Method::GET && absent_origin)
}

pub(crate) fn denied() -> Response {
    respond(
        StatusCode::FORBIDDEN,
        json!({"error":"Solo localhost y mismo origen."}),
    )
}

pub async fn audio_health(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req)
        || !same_origin(
            server.public_host(),
            server.scheme,
            req.method(),
            req.headers(),
        )
    {
        return denied();
    }
    if req.method() != Method::GET {
        return respond(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({"error":"Método inválido"}),
        );
    }
    let (whisper, kokoro) = tokio::join!(
        ready("DIARIZE_URL", "http://localhost:15003"),
        ready("TTS_URL", "http://localhost:15002")
    );
    respond(
        StatusCode::OK,
        json!({"whisper": whisper, "kokoro": kokoro}),
    )
}
