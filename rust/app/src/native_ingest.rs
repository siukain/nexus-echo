//! Explicitly started native Realtime transcription with one session per input channel.
use crate::{Server, audio_health::same_origin, providers, settings};
use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use pilot::native_transcription::{MAX_PCM_BYTES, MIN_PCM_BYTES, Session};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Mutex as AsyncMutex, Notify, watch};

#[derive(Default)]
pub struct NativeIngest {
    active: Mutex<HashMap<&'static str, Active>>,
    cancelled_starts: Mutex<HashMap<(String, String, String), u64>>,
}
struct Active {
    token: String,
    start_request: Option<String>,
    id: String,
    call: String,
    session: Option<Arc<AsyncMutex<Session>>>,
    cancel: Arc<Cancel>,
    generation: watch::Receiver<()>,
    next: u64,
}
#[derive(Default)]
struct Cancel {
    set: AtomicBool,
    notify: Notify,
}
impl Cancel {
    async fn cancelled(&self) {
        let notified = self.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.set.load(Ordering::Acquire) {
            notified.await;
        }
    }

    fn signal(&self) {
        self.set.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

// Dropping a disconnected HTTP handler also drops its reservation or partial turn.
struct Attempt<'a> {
    ingest: &'a NativeIngest,
    call: &'a str,
    token: &'a str,
    completed: bool,
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if !self.completed {
            remove_session(
                &mut self.ingest.active.lock().unwrap(),
                self.call,
                self.token,
            );
        }
    }
}

const PROVIDER: &str = "openai";

fn remove_session(active: &mut HashMap<&'static str, Active>, call: &str, token: &str) -> bool {
    let channel = active
        .iter()
        .find(|(_, session)| session.call == call && session.token == token)
        .map(|(channel, _)| *channel);
    if let Some(channel) = channel
        && let Some(session) = active.remove(channel)
    {
        session.cancel.signal();
        return true;
    }
    false
}
fn reply(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(body),
    )
        .into_response()
}
fn err(status: StatusCode, message: &str) -> Response {
    reply(status, json!({"error":message}))
}
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    route_with_provider(
        server,
        req,
        settings::active_openai_key,
        |key,session| async move { Session::connect_openai(&key,session).await },
    )
    .await
}

async fn route_with_provider<F, Fut>(
    server: Server,
    req: Request,
    api_key: impl FnOnce() -> Option<String>,
    connect: F,
) -> Response
where
    F: FnOnce(String, Value) -> Fut,
    Fut: Future<Output = Result<Session, String>>,
{
    if !crate::local_peer(&req)
        || !same_origin(
            server.public_host(),
            server.scheme,
            req.method(),
            req.headers(),
        )
    {
        return err(
            StatusCode::FORBIDDEN,
            "Solo el copiloto local puede transcribir audio",
        );
    }
    let path = req.uri().path().to_owned();
    if req.method() == Method::GET && path == "/native-transcription/status" {
        return reply(
            StatusCode::OK,
            json!({
                "available":cfg!(windows),"provider":PROVIDER,
                "mode":server.calls.transcription(),
                "hasOpenAiKey":api_key().is_some(),
            }),
        );
    }
    if req.method() != Method::POST {
        return err(StatusCode::METHOD_NOT_ALLOWED, "Método inválido");
    }
    if !matches!(
        path.as_str(),
        "/native-transcription/start"
            | "/native-transcription/cancel-start"
            | "/native-transcription/chunk"
            | "/native-transcription/stop"
    ) {
        return err(StatusCode::NOT_FOUND, "Ruta inválida");
    }
    let Ok(body) = to_bytes(req.into_body(), 700_000).await else {
        return err(StatusCode::BAD_REQUEST, "Solicitud demasiado grande");
    };
    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return err(StatusCode::BAD_REQUEST, "Solicitud inválida");
    };
    let Some(requested_call) = body["callId"].as_str() else {
        return err(StatusCode::BAD_REQUEST, "Falta la reunión");
    };
    let call = server.calls.id();
    if path != "/native-transcription/stop" && path != "/native-transcription/cancel-start" && requested_call != call {
        return err(StatusCode::CONFLICT, "La reunión cambió");
    }
    if path == "/native-transcription/cancel-start" {
        let channel = match body["channel"].as_str() { Some("yo")=>"yo", Some("cliente")=>"cliente", _=>return err(StatusCode::BAD_REQUEST,"Canal inválido") };
        let Some(request_id)=body["requestId"].as_str().filter(|id| uuid::Uuid::parse_str(id).is_ok()) else { return err(StatusCode::BAD_REQUEST,"Identificador inválido"); };
        let key=(requested_call.to_owned(),channel.to_owned(),request_id.to_owned());
        let mut cancelled=server.native_ingest.cancelled_starts.lock().unwrap();
        let now=now_ms(); cancelled.retain(|_,at|now.saturating_sub(*at)<3_600_000);
        if cancelled.len()>=1024 && !cancelled.contains_key(&key) { return err(StatusCode::SERVICE_UNAVAILABLE,"Demasiadas cancelaciones pendientes"); }
        cancelled.insert(key,now);
        let mut active=server.native_ingest.active.lock().unwrap();
        if let Some(token)=active.get(channel).filter(|a|a.call==requested_call && a.start_request.as_deref()==Some(request_id)).map(|a|a.token.clone()) { remove_session(&mut active,requested_call,&token); }
        return reply(StatusCode::OK,json!({"cancelled":true}));
    }
    if path == "/native-transcription/start" {
        let channel = match body["channel"].as_str() {
            Some("yo") => "yo",
            Some("cliente") => "cliente",
            _ => return err(StatusCode::BAD_REQUEST, "Canal inválido"),
        };
        if body["consent"] != true || body["provider"] != PROVIDER {
            return err(
                StatusCode::BAD_REQUEST,
                "Debes activar explícitamente la transcripción remota",
            );
        }
        let Some(mut generation) = server.calls.native_transcription_generation(&call) else {
            return err(
                StatusCode::CONFLICT,
                "La reunión cambió o Realtime no está seleccionado",
            );
        };
        let Some(key) = api_key() else {
            return err(StatusCode::SERVICE_UNAVAILABLE, "Falta la clave OpenAI");
        };
        let start_request = match body["requestId"].as_str() { None=>None, Some(id) if uuid::Uuid::parse_str(id).is_ok()=>Some(id.to_owned()), _=>return err(StatusCode::BAD_REQUEST,"Identificador inválido") };
        let token = uuid::Uuid::new_v4().to_string();
        let cancel = Arc::new(Cancel::default());
        {
            let cancelled=server.native_ingest.cancelled_starts.lock().unwrap();
            if start_request.as_ref().is_some_and(|id|cancelled.contains_key(&(call.clone(),channel.to_owned(),id.clone()))) { return err(StatusCode::CONFLICT,"Inicio cancelado"); }
            let mut active = server.native_ingest.active.lock().unwrap();
            active.retain(|_, session| {
                let current =
                    session.call == call && !session.generation.has_changed().unwrap_or(true);
                if !current {
                    session.cancel.signal();
                }
                current
            });
            if active.contains_key(channel) {
                return err(
                    StatusCode::CONFLICT,
                    "Este canal ya tiene una transcripción nativa activa",
                );
            }
            active.insert(
                channel,
                Active {
                    token: token.clone(),
                    start_request: start_request.clone(),
                    id: uuid::Uuid::new_v4().to_string(),
                    call: call.clone(),
                    session: None,
                    cancel: cancel.clone(),
                    generation: generation.clone(),
                    next: 0,
                },
            );
        }
        let mut attempt = Attempt {
            ingest: &server.native_ingest,
            call: &call,
            token: &token,
            completed: false,
        };
        let payload = match crate::realtime::session_request(
            providers::config("COPILOT_REALTIME_MODEL", ""),
            &providers::config("COPILOT_REALTIME_LANGUAGES", "auto"),
        ) {
            Ok(payload) => payload,
            Err(error) => return err(StatusCode::BAD_REQUEST, &error),
        };
        let result = tokio::select! {
            biased;
            _=generation.changed()=>return err(StatusCode::CONFLICT,"La reunión o el modo cambiaron"),
            _=cancel.cancelled()=>return err(StatusCode::CONFLICT,"Transcripción detenida"),
            result=connect(key,payload["session"].clone())=>result,
        };
        let mut active = server.native_ingest.active.lock().unwrap();
        if generation.has_changed().unwrap_or(true) {
            remove_session(&mut active, &call, &token);
            return err(StatusCode::CONFLICT, "La reunión cambió");
        }
        let session = match result {
            Ok(session) => session,
            Err(error) => {
                remove_session(&mut active, &call, &token);
                return err(StatusCode::BAD_GATEWAY, &error);
            }
        };
        let Some(entry) = active.get_mut(channel).filter(|entry| entry.token == token) else {
            return err(StatusCode::CONFLICT, "Transcripción detenida");
        };
        entry.session = Some(Arc::new(AsyncMutex::new(session)));
        attempt.completed = true;
        let ingest = Arc::downgrade(&server.native_ingest);
        let cleanup_call = call.clone();
        let cleanup_token = token.clone();
        tokio::spawn(async move {
            tokio::select! {
                _=cancel.cancelled()=>{},
                _=generation.changed()=>{
                    if let Some(ingest)=ingest.upgrade() {
                        remove_session(&mut ingest.active.lock().unwrap(), &cleanup_call, &cleanup_token);
                    }
                }
            }
        });
        return reply(StatusCode::OK, json!({"token":token,"channel":channel}));
    }
    let Some(token) = body["token"].as_str() else {
        return err(StatusCode::BAD_REQUEST, "Falta la sesión de transcripción");
    };
    if path == "/native-transcription/stop" {
        let mut active = server.native_ingest.active.lock().unwrap();
        if !remove_session(&mut active, requested_call, token) {
            return err(StatusCode::CONFLICT, "La sesión de transcripción cambió");
        }
        return reply(StatusCode::OK, json!({"stopped":true}));
    }
    let Some(sequence) = body["sequence"].as_u64() else {
        return err(StatusCode::BAD_REQUEST, "Secuencia inválida");
    };
    let (Some(start), Some(end)) = (body["captureStart"].as_u64(), body["captureEnd"].as_u64())
    else {
        return err(StatusCode::BAD_REQUEST, "Tiempo de captura inválido");
    };
    if end <= start || end - start > 10_000 {
        return err(StatusCode::BAD_REQUEST, "Duración de captura inválida");
    }
    let Some(encoded) = body["audio"].as_str() else {
        return err(StatusCode::BAD_REQUEST, "Falta audio");
    };
    let Ok(pcm) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return err(StatusCode::BAD_REQUEST, "Audio inválido");
    };
    if pcm.len() < MIN_PCM_BYTES || pcm.len() % 2 != 0 || pcm.len() > MAX_PCM_BYTES {
        return err(StatusCode::BAD_REQUEST, "Audio fuera de límites");
    }
    let duration_ms = pcm.len() as u64 * 1000 / 48_000;
    if (end - start).abs_diff(duration_ms) > 25 {
        return err(
            StatusCode::BAD_REQUEST,
            "La duración no coincide con el audio",
        );
    }
    let (session, cancel, mut generation, channel) = {
        let active = server.native_ingest.active.lock().unwrap();
        let Some((channel, a)) = active
            .iter()
            .find(|(_, a)| a.token == token && a.call == call)
        else {
            return err(StatusCode::CONFLICT, "Transcripción no activa");
        };
        if a.generation.has_changed().unwrap_or(true) {
            return err(StatusCode::CONFLICT, "La reunión o el modo cambiaron");
        }
        if sequence < a.next {
            return reply(StatusCode::OK, json!({"duplicate":true}));
        }
        if sequence != a.next {
            return err(StatusCode::CONFLICT, "Secuencia de audio fuera de orden");
        }
        let Some(session) = a.session.as_ref() else {
            return err(StatusCode::CONFLICT, "Transcripción aún conectando");
        };
        if Arc::strong_count(session) > 1 {
            return err(StatusCode::CONFLICT, "Hay un turno de audio en proceso");
        }
        (
            session.clone(),
            a.cancel.clone(),
            a.generation.clone(),
            *channel,
        )
    };
    let mut attempt = Attempt {
        ingest: &server.native_ingest,
        call: &call,
        token,
        completed: false,
    };
    let result = tokio::select! {
        biased;
        _=generation.changed()=>return err(StatusCode::CONFLICT,"La reunión o el modo cambiaron"),
        _=cancel.cancelled()=>return err(StatusCode::CONFLICT,"Transcripción detenida"),
        result=async {session.lock().await.transcribe(&pcm).await}=>result,
    };
    let text = match result {
        Ok(v) => v,
        // Attempt drops the socket so a late provider event cannot affect a later turn.
        Err(e) => return err(StatusCode::BAD_GATEWAY, &e),
    };
    let mut active = server.native_ingest.active.lock().unwrap();
    let Some(a) = active
        .get_mut(channel)
        .filter(|a| a.token == token && a.call == call && !a.cancel.set.load(Ordering::Acquire))
    else {
        return err(StatusCode::CONFLICT, "Transcripción detenida");
    };
    let chunk = format!("native:{}:{sequence}", a.id);
    let speaker = if channel == "cliente" {
        "Participantes (identidad no verificada)"
    } else {
        "yo"
    };
    let segments = if text.trim().is_empty() {
        vec![]
    } else {
        vec![json!({"speaker":speaker,"text":text,"start":0,"end":0})]
    };
    let timing = json!({"captureEnd":end,"transcriptAvailable":now_ms()});
    match server.calls.capture_native(
        &call,
        &chunk,
        channel,
        start as f64,
        &segments,
        timing,
        &generation,
    ) {
        Ok(Some(_)) => {
            a.next += 1;
            attempt.completed = true;
            reply(
                StatusCode::OK,
                json!({"accepted":true,"hasText":!segments.is_empty()}),
            )
        }
        Ok(None) => err(StatusCode::CONFLICT, "La reunión cambió"),
        Err(_) => err(
            StatusCode::BAD_GATEWAY,
            "No se pudo guardar la transcripción",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn aborted_attempt_cancels_all_waiters_and_releases_only_its_channel() {
        let ingest = NativeIngest::default();
        let (_generation, rx) = watch::channel(());
        let entry = |token: &str| Active {
            token: token.into(),
            start_request: None,
            id: token.into(),
            call: "meeting".into(),
            session: None,
            cancel: Arc::default(),
            generation: rx.clone(),
            next: 0,
        };
        let mic = entry("mic");
        let cancel = mic.cancel.clone();
        *ingest.active.lock().unwrap() = HashMap::from([("yo", mic), ("cliente", entry("other"))]);
        let mut pending = Box::pin(cancel.cancelled());
        assert!(futures_util::poll!(&mut pending).is_pending());
        drop(Attempt {
            ingest: &ingest,
            call: "meeting",
            token: "mic",
            completed: false,
        });
        assert!(futures_util::poll!(pending).is_ready());
        assert!(futures_util::poll!(Box::pin(cancel.cancelled())).is_ready());
        let active = ingest.active.lock().unwrap();
        assert!(!active.contains_key("yo"));
        assert!(active.contains_key("cliente"));
    }

    #[test]
    fn closing_one_channel_preserves_the_other_and_rejects_the_wrong_call() {
        let entry = |token: &str| Active {
            token: token.into(),
            start_request: None,
            id: token.into(),
            call: "meeting".into(),
            session: None,
            cancel: Arc::default(),
            generation: watch::channel(()).1,
            next: 0,
        };
        let mut active = HashMap::from([("yo", entry("mic")), ("cliente", entry("participants"))]);
        let cancelled = active["yo"].cancel.clone();
        assert!(!remove_session(&mut active, "old", "mic"));
        assert!(remove_session(&mut active, "meeting", "mic"));
        assert!(cancelled.set.load(Ordering::Acquire));
        assert!(!active["cliente"].cancel.set.load(Ordering::Acquire));
        assert!(remove_session(&mut active, "meeting", "participants"));
    }
}

#[cfg(test)]
mod mock_flow;
