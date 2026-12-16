use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use pilot::live_payload::live_session_payload;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{
    Server,
    audio_health::same_origin,
    settings::{active_live_model, active_openai_key},
};

static ACTIVE: Mutex<Option<Instant>> = Mutex::const_new(None);
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(20))
        .build()
        .expect("HTTP client")
});

fn respond(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

pub fn error(status: StatusCode, message: &str) -> Response {
    respond(status, json!({"error":message}))
}

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req)
        || !same_origin(
            server.public_host(),
            server.scheme,
            req.method(),
            req.headers(),
        )
    {
        return error(
            StatusCode::FORBIDDEN,
            "Laboratorio disponible solo en localhost y desde su misma página.",
        );
    }
    if req.method() != Method::POST {
        return error(StatusCode::NOT_FOUND, "Ruta desconocida");
    }
    let busy = || {
        error(
            StatusCode::TOO_MANY_REQUESTS,
            "Espera a terminar la prueba anterior (máximo 120 s) antes de iniciar otra.",
        )
    };
    let Ok(mut active) = ACTIVE.try_lock() else {
        return busy();
    };
    if active.is_some_and(|end| end > Instant::now()) {
        return busy();
    }
    let Ok(bytes) = to_bytes(req.into_body(), 70_000).await else {
        return error(StatusCode::BAD_REQUEST, "Entrada demasiado grande");
    };
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return error(StatusCode::BAD_REQUEST, "JSON inválido");
    };
    let Some(sdp) = body["sdp"]
        .as_str()
        .filter(|sdp| sdp.starts_with("v=0") && sdp.encode_utf16().count() <= 64_000)
    else {
        return error(StatusCode::BAD_REQUEST, "Oferta SDP inválida");
    };
    let text = body["text"]
        .as_str()
        .filter(|value| value.encode_utf16().count() <= 4000);
    let (Some(text), Some(include_agenda)) = (text, body["includeAgenda"].as_bool()) else {
        return error(StatusCode::BAD_REQUEST, "Configuración inválida");
    };
    let Some(key) = active_openai_key() else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Falta OPENAI_API_KEY en el servidor.",
        );
    };
    let fail = || {
        error(
            StatusCode::BAD_REQUEST,
            "No se pudo crear la sesión Live. No se usó otro proveedor.",
        )
    };
    let context = if include_agenda {
        server.calls.context()
    } else {
        String::new()
    };
    let units = |value: &str| value.encode_utf16().collect();
    let Ok(mut payload) = live_session_payload(units(sdp), units(&context), units(text)) else {
        return fail();
    };
    payload["session"]["model"] = active_live_model().into();
    let response = CLIENT
        .post("https://api.openai.com/v1/live/sessions")
        .bearer_auth(key)
        .json(&payload)
        .send()
        .await;
    let Ok(response) = response else {
        return fail();
    };
    let status = response.status();
    if !status.is_success() {
        let mapped = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::BAD_GATEWAY,
        };
        return respond(
            mapped,
            json!({"error":"OpenAI Live rechazó la sesión","upstreamStatus":status.as_u16()}),
        );
    }
    let Ok(body) = response.json::<Value>().await else {
        return fail();
    };
    let (Some(id), Some(sdp)) = (
        body["session"]["id"].as_str(),
        body["transport"]["sdp"].as_str(),
    ) else {
        return fail();
    };
    *active = Some(Instant::now() + Duration::from_secs(120));
    respond(
        StatusCode::CREATED,
        json!({"session":{"id":id},"transport":{"type":"webrtc","sdp":sdp}}),
    )
}
