use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use pilot::transport_policy::{final_transcript_valid, make_transcription_session};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{Server, calls::millis, providers, settings};

const MAX_DURATION_MS: u64 = 55 * 60_000;
const INVALID: &str =
    "No se pudo completar transcripción realtime; audio conservado, sin fallback automático.";

#[derive(Clone)]
struct Lease {
    call: String,
    channel: String,
    expires: Instant,
}

#[derive(Default)]
struct Sessions {
    leases: HashMap<String, Lease>,
    creating: HashSet<(String, String)>,
    issued: VecDeque<Instant>,
}

impl Sessions {
    fn expire_leases(&mut self, now: Instant) {
        self.leases.retain(|_, lease| lease.expires > now);
    }
}

#[derive(Default)]
pub struct Realtime {
    state: Mutex<Sessions>,
}

struct Reservation<'a> {
    state: &'a Mutex<Sessions>,
    key: (String, String),
}

impl Reservation<'_> {
    fn activate(&self, now: Instant) -> String {
        let lease = Uuid::new_v4().to_string();
        self.state.lock().unwrap().leases.insert(
            lease.clone(),
            Lease {
                call: self.key.0.clone(),
                channel: self.key.1.clone(),
                expires: now + Duration::from_millis(MAX_DURATION_MS),
            },
        );
        lease
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.state.lock().unwrap().creating.remove(&self.key);
    }
}

enum Rejected {
    Connected,
    RateLimited,
    MissingKey,
}

impl Realtime {
    pub fn active(&self, id: &str) -> bool {
        let state = self.state.lock().unwrap();
        let now = Instant::now();
        !state.creating.is_empty()
            || state
                .leases
                .values()
                .any(|lease| lease.call == id && lease.expires > now)
    }

    fn reserve(
        &self,
        call: &str,
        channel: &str,
        key_available: bool,
        now: Instant,
    ) -> Result<Reservation<'_>, Rejected> {
        let mut state = self.state.lock().unwrap();
        state.expire_leases(now);
        let key = (call.into(), channel.into());
        if state.creating.contains(&key)
            || state
                .leases
                .values()
                .any(|lease| lease.call == call && lease.channel == channel)
        {
            return Err(Rejected::Connected);
        }
        while state
            .issued
            .front()
            .is_some_and(|issued| now.duration_since(*issued) >= Duration::from_secs(60))
        {
            state.issued.pop_front();
        }
        if state.issued.len() >= 4 {
            return Err(Rejected::RateLimited);
        }
        if !key_available {
            return Err(Rejected::MissingKey);
        }
        state.creating.insert(key.clone());
        state.issued.push_back(now);
        Ok(Reservation {
            state: &self.state,
            key,
        })
    }

    fn lease(&self, call: &str, token: &str, release: bool) -> Option<Lease> {
        let mut state = self.state.lock().unwrap();
        state.expire_leases(Instant::now());
        let lease = state.leases.get(token).filter(|lease| lease.call == call)?;
        if release {
            state.leases.remove(token)
        } else {
            Some(lease.clone())
        }
    }
}

fn reply(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn error(status: StatusCode, message: &str) -> Response {
    reply(status, json!({"error":message}))
}

fn invalid() -> Response {
    error(StatusCode::BAD_REQUEST, INVALID)
}

pub(crate) fn session_request(model: String, languages: &str) -> Result<Value, String> {
    let mut session = make_transcription_session()?;
    if !model.is_empty() {
        session["audio"]["input"]["transcription"]["model"] = model.into();
    }
    if languages != "auto" {
        if !matches!(languages,"es"|"en"|"pt"|"fr"|"de"|"es,en") {return Err("Idioma de transcripción inválido".into())}
        let transcription=&mut session["audio"]["input"]["transcription"];
        let model=transcription["model"].as_str().unwrap_or("");
        if model.starts_with("gpt-live-transcribe") || model == "gpt-transcribe" {
            transcription["languages"]=json!(languages.split(',').collect::<Vec<_>>());
        } else if languages.contains(',') {
            return Err("El modelo elegido no admite varios idiomas de entrada".into());
        } else {
            transcription["language"]=json!(languages);
        }
    }
    Ok(json!({"expires_after":{"anchor":"created_at","seconds":60},"session":session}))
}

async fn create_secret(server: &Server, call: &str, body: &Value) -> Response {
    let Some(channel @ ("yo" | "cliente")) = body["channel"].as_str() else {
        return invalid();
    };
    let key = settings::active_openai_key();
    let ticket = match server
        .realtime
        .reserve(call, channel, key.is_some(), Instant::now())
    {
        Ok(ticket) => ticket,
        Err(Rejected::Connected) => {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "Canal ya conectado; pausa antes de reconectar.",
            );
        }
        Err(Rejected::RateLimited) => {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "Máximo cuatro conexiones nuevas por minuto; revisa la conexión antes de reintentar.",
            );
        }
        Err(Rejected::MissingKey) => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Falta API key; elige Whisper local explícitamente.",
            );
        }
    };
    let Some(key) = key else { return invalid() };
    let payload = session_request(providers::config("COPILOT_REALTIME_MODEL", ""), &providers::config("COPILOT_REALTIME_LANGUAGES", "auto"));
    let payload = match payload { Ok(value)=>value, Err(message)=>return error(StatusCode::BAD_REQUEST,&message) };
    let safety_id = format!("{:x}", Sha256::digest(b"copilot-local"));
    let upstream = providers::HTTP
        .post("https://api.openai.com/v1/realtime/client_secrets")
        .bearer_auth(key)
        .header("OpenAI-Safety-Identifier", safety_id)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await;
    let Ok(upstream) = upstream else {
        return invalid();
    };
    if !upstream.status().is_success() {
        return reply(
            StatusCode::BAD_GATEWAY,
            json!({
                "error":"Transcripción API no disponible; no se activó Whisper automáticamente.",
                "upstreamStatus":upstream.status().as_u16()
            }),
        );
    }
    let Ok(result) = upstream.json::<Value>().await else {
        return invalid();
    };
    let token = result["value"].as_str();
    let valid_expiration = result["expires_at"]
        .as_f64()
        .is_some_and(|expiry| expiry > millis() as f64 / 1000.0);
    let Some(token) = token.filter(|_| valid_expiration) else {
        return invalid();
    };
    if server.calls.id() != call {
        return error(
            StatusCode::CONFLICT,
            "La llamada cambió durante la conexión",
        );
    }
    let lease_id = ticket.activate(Instant::now());
    reply(
        StatusCode::CREATED,
        json!({
            "value":token,"expires_at":result["expires_at"],"leaseId":lease_id,"maxDurationMs":MAX_DURATION_MS
        }),
    )
}

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    if req.method() != Method::POST
        || !crate::local_peer(&req)
        || origin != Some(&server.origin())
        || host != Some(&server.public_host())
    {
        return error(StatusCode::FORBIDDEN, "Solo localhost y mismo origen.");
    }
    let path = req.uri().path().to_owned();
    let Ok(bytes) = to_bytes(req.into_body(), 25_000).await else {
        return invalid();
    };
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return invalid();
    };
    if body.is_null() {
        return invalid();
    }
    let call = server.calls.id();
    if body["callId"].as_str() != Some(call.as_str()) {
        return error(StatusCode::CONFLICT, "La llamada cambió");
    }
    if path.ends_with("/secret") {
        return create_secret(&server, &call, &body).await;
    }
    let Some(token) = body["leaseId"].as_str() else {
        return invalid();
    };
    let release = path.ends_with("/release");
    let Some(lease) = server.realtime.lease(&call, token, release) else {
        return invalid();
    };
    if release {
        return reply(StatusCode::OK, json!({"ok":true}));
    }
    let item = &body["itemId"];
    let transcript = &body["text"];
    let (Some(item_id), Some(text), Some(start)) = (
        item.as_str(),
        transcript.as_str(),
        body["captureStart"].as_f64(),
    ) else {
        return invalid();
    };
    if !body["captureEnd"].is_number()
        || !body["transcriptAvailable"].is_number()
        || !final_transcript_valid(
            path.into(),
            item.clone(),
            transcript.clone(),
            body["captureStart"].clone(),
            body["captureEnd"].clone(),
            body["transcriptAvailable"].clone(),
        )
        .unwrap_or(false)
    {
        return invalid();
    }
    let chunk = format!("realtime:{token}:{item_id}");
    let visible = text
        .chars()
        .any(|c| !(c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')));
    let segments = if visible {
        vec![json!({"speaker":null,"text":text,"start":0,"end":0})]
    } else {
        Vec::new()
    };
    let timing = json!({
        "captureEnd":body["captureEnd"],"transcriptAvailable":body["transcriptAvailable"]
    });
    match server.calls.capture(
        &call,
        &chunk,
        &lease.channel,
        start,
        &segments,
        Some(timing),
    ) {
        Ok(Some(added)) => {
            if added {
                server.calls.schedule();
            }
            reply(StatusCode::OK, json!({"ok":true}))
        }
        Ok(None) => error(StatusCode::CONFLICT, "La llamada cambió"),
        Err(_) => invalid(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leases_are_per_channel_and_cancelled_creation_releases_reservation() {
        let now = Instant::now();
        let api = Realtime::default();
        let reserve = api.reserve("call", "yo", true, now).ok().unwrap();
        assert!(matches!(
            api.reserve("call", "yo", true, now),
            Err(Rejected::Connected)
        ));
        assert!(api.active("call"));
        drop(reserve);
        assert!(!api.active("call"));
        let yo = api
            .reserve("call", "yo", true, now)
            .ok()
            .unwrap()
            .activate(now);
        let cliente = api
            .reserve("call", "cliente", true, now)
            .ok()
            .unwrap()
            .activate(now);
        assert!(api.active("call"));
        assert!(!api.active("other"));
        assert_eq!(api.lease("call", &yo, true).unwrap().channel, "yo");
        assert!(api.lease("call", &yo, false).is_none());
        assert!(api.lease("other", &cliente, false).is_none());
        assert_eq!(
            api.lease("call", &cliente, false).unwrap().channel,
            "cliente"
        );
    }

    #[test]
    fn no_api_key_does_not_spend_rate_limit_and_old_entries_expire() {
        let now = Instant::now();
        let api = Realtime::default();
        for _ in 0..5 {
            assert!(matches!(
                api.reserve("call", "yo", false, now),
                Err(Rejected::MissingKey)
            ));
        }
        for _ in 0..4 {
            assert!(api.reserve("call", "yo", true, now).is_ok());
        }
        assert!(matches!(
            api.reserve("call", "yo", true, now),
            Err(Rejected::RateLimited)
        ));
        assert!(
            api.reserve("call", "yo", true, now + Duration::from_secs(60))
                .is_ok()
        );
    }

    #[test]
    fn payload_keeps_transcription_only_contract() -> Result<(), String> {
        let payload = session_request(String::new(), "auto")?;
        assert_eq!(payload["expires_after"]["seconds"], 60);
        assert_eq!(payload["session"], make_transcription_session()?);
        let custom = session_request("custom".into(), "auto")?;
        assert_eq!(
            custom["session"]["audio"]["input"]["transcription"]["model"],
            "custom"
        );
        assert!(custom["session"]["audio"]["input"]["turn_detection"].is_null());
        let bilingual=session_request("gpt-live-transcribe".into(),"es,en")?;
        assert_eq!(bilingual["session"]["audio"]["input"]["transcription"]["languages"],json!(["es","en"]));
        assert!(bilingual["session"]["audio"]["input"]["transcription"].get("language").is_none());
        assert!(session_request("whisper-1".into(),"es,en").is_err());
        assert_eq!(session_request("whisper-1".into(),"es")?["session"]["audio"]["input"]["transcription"]["language"],"es");
        Ok(())
    }
}
