use crate::{
    providers::{self, BRAINS, HTTP, config},
    speech::service_url,
};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use pilot::{
    advice_policy, agenda_context, companion,
    reviews::{ReviewApi, ReviewCallbacks, ReviewStore},
    store::{CopilotStore, new_call},
};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{broadcast, watch};

#[path="context_coach.rs"]
mod context_coach;

const MODES: [(&str, &str, &str); 3] = [
    ("cierre", "Cierre de venta", "copilot.prompt.md"),
    (
        "cuenta",
        "Cuenta activa (retención)",
        "copilot-cuenta.prompt.md",
    ),
    (
        "entrenamiento",
        "Entrenamiento / práctica",
        "copilot-entrenamiento.prompt.md",
    ),
];

pub fn millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn timestamp(entry: &Value) -> f64 {
    entry["ts"].as_f64().unwrap_or_default()
}
fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
fn number(key: &str, default: u64) -> u64 {
    config(key, "").parse().unwrap_or(default)
}
fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text(status: u16, value: &str) -> Response {
    (code(status), Body::from(value.to_owned())).into_response()
}
fn code(status: u16) -> StatusCode {
    StatusCode::from_u16(status).unwrap()
}
fn json_reply(status: u16, value: Value) -> Response {
    (code(status), Json(value)).into_response()
}
fn error(status: u16, value: &str) -> Response {
    json_reply(status, json!({"error":value}))
}

struct Call {
    data: Value,
    brain: String,
    mode: String,
    transcription: String,
    native_generation: watch::Sender<()>,
    audio: &'static str,
    auto_advice: bool,
    auto_memory: bool,
    inference: Value,
    timing: Value,
    epoch: u64,
    version: u64,
    last_version: Option<u64>,
    last_capture: i64,
    last_advice: i64,
    last_deep: f64,
    warning: String,
    spoken: i64,
    debounce: u64,
    pending: bool,
    advice: Option<Arc<AtomicBool>>,
    deep: Option<Arc<AtomicBool>>,
}

impl Call {
    fn id(&self) -> &str {
        string(&self.data["id"])
    }
    fn invalidate(&mut self) {
        self.epoch += 1;
        self.native_generation.send_replace(());
        self.debounce += 1;
        self.version = 0;
        self.last_version = None;
        self.last_deep = 0.0;
        self.last_capture = 0;
        self.last_advice = 0;
        self.warning.clear();
        self.spoken = 0;
        self.pending = false;
        self.timing = Value::Null;
        self.audio = "off";
        for job in [self.advice.take(), self.deep.take()].into_iter().flatten() {
            job.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Calls {
    current: Mutex<Call>,
    store: CopilotStore,
    pub reviews: ReviewApi,
    events: broadcast::Sender<Value>,
    history: PathBuf,
}

impl Calls {
    pub fn new() -> Result<Arc<Self>, String> {
        let root = crate::app_root();
        let data = crate::speech::setting("COPILOT_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("data"));
        Self::from_paths(&root, data, &config("COPILOT_TRANSCRIPTION", "whisper"))
    }

    pub(crate) fn from_paths(
        root: &std::path::Path,
        data: PathBuf,
        transcription: &str,
    ) -> Result<Arc<Self>, String> {
        let store = CopilotStore::new(data.join("copilot-calls"));
        let reviews = ReviewApi::new(ReviewStore::new(
            data.join("meeting-reviews"),
            root.join("Pautas"),
        )?)?;
        let mut snapshot = store.load();
        let review = reviews.store.load(string(&snapshot["id"]))?;
        snapshot["context"] = agenda_context::agenda_call_context(
            Some(review["agenda"].clone()),
            snapshot["context"].clone(),
        )?;
        let (events, _) = broadcast::channel(256);
        let result = Arc::new(Self {
            current: Mutex::new(Call {
                data: snapshot,
                brain: config("COPILOT_BRAIN", "codex"),
                mode: config("COPILOT_MODE", "cierre"),
                transcription: if transcription == "realtime" {
                    "realtime".into()
                } else {
                    "whisper".into()
                },
                native_generation: watch::channel(()).0,
                audio: "off",
                auto_advice: true,
                auto_memory: true,
                inference: Value::Null,
                timing: Value::Null,
                epoch: 0,
                version: 0,
                last_version: None,
                last_capture: 0,
                last_advice: 0,
                last_deep: 0.0,
                warning: String::new(),
                spoken: 0,
                debounce: 0,
                pending: false,
                advice: None,
                deep: None,
            }),
            store,
            reviews,
            events,
            history: data.join("copilot-history.jsonl"),
        });
        let retention = config("COPILOT_RETENTION_DAYS", "0")
            .parse()
            .unwrap_or_default();
        for id in result.store.expired_call_ids(retention)? {
            result.reviews.cancel(&id);
            result.delete(&id, None)?;
            result.reviews.store.delete(&id)?;
        }
        let weak = Arc::downgrade(&result);
        tokio::spawn(async move {
            let interval = Duration::from_millis(number("COPILOT_DEEP_INTERVAL_MS", 60000).max(1));
            loop {
                tokio::time::sleep(interval).await;
                let Some(app) = weak.upgrade() else {
                    break;
                };
                let _ = app.start_advice(true, None, String::new());
            }
        });
        Ok(result)
    }

    fn emit(&self, payload: Value) {
        let _ = self.events.send(payload);
    }
    fn save(&self, call: &Call) {
        if self.store.save(&call.data).is_err() {
            self.emit(json!({"error":"No se pudo guardar la memoria local"}));
        }
    }
    fn log(&self, call: &str, mut entry: Value) {
        entry["ts"] = chrono::Utc::now()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .into();
        entry["callId"] = call.into();
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.history)
        {
            let _ = writeln!(file, "{entry}");
        }
    }
    pub fn id(&self) -> String {
        self.current.lock().unwrap().id().into()
    }
    pub fn context(&self) -> String {
        string(&self.current.lock().unwrap().data["context"]).into()
    }
    pub fn transcription(&self) -> String {
        self.current.lock().unwrap().transcription.clone()
    }
    pub fn native_transcription_generation(&self, id: &str) -> Option<watch::Receiver<()>> {
        let call = self.current.lock().unwrap();
        (call.id() == id && call.transcription == "realtime")
            .then(|| call.native_generation.subscribe())
    }

    fn review(&self, call: &Call) -> Value {
        self.reviews.store.load(call.id()).unwrap_or_default()
    }
    fn agenda_changed(&self, id: &str) -> Result<(), String> {
        let mut current = self.current.lock().unwrap();
        if current.id() != id {
            return Ok(());
        }
        let agenda = self.reviews.store.load(id)?["agenda"].clone();
        current.data["context"] = agenda_context::agenda_call_context(
            Some(agenda.clone()),
            current.data["context"].clone(),
        )?;
        self.save(&current);
        self.emit(json!({"callId":id,"context":current.data["context"],"contextFromAgenda":!agenda.is_null()}));
        Ok(())
    }
    fn delete(&self, id: &str, clear: Option<&str>) -> Result<Value, String> {
        let mut call = self.current.lock().unwrap();
        self.store.delete_call(id, clear)?;
        let mut unknown = 0;
        match fs::read_to_string(&self.history) {
            Ok(history) => {
                let mut kept = String::new();
                for line in history.lines().filter(|line| !line.trim().is_empty()) {
                    let value = serde_json::from_str::<Value>(line).unwrap_or_default();
                    if value["callId"].as_str().unwrap_or_default().is_empty() {
                        unknown += 1;
                    }
                    if value["callId"] != id {
                        kept.push_str(line);
                        kept.push('\n');
                    }
                }
                let mut file = tempfile::NamedTempFile::new_in(self.history.parent().unwrap())
                    .map_err(|e| e.to_string())?;
                file.write_all(kept.as_bytes()).map_err(|e| e.to_string())?;
                file.persist(&self.history)
                    .map_err(|e| e.error.to_string())?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        if call.id() == id {
            call.invalidate();
            call.data = new_call();
            self.save(&call);
            self.emit(
                json!({"reset":true,"callId":call.id(),"context":"","contextFromAgenda":false}),
            );
        }
        Ok(
            json!({"sharedAgenda":"La pauta de Pautas se conserva como artefacto compartido.",
            "sharedMemory": if clear.is_some() {"Memoria comercial del cliente eliminado explícitamente"} else {"Memoria comercial compartida conservada; usa clearClientMemory con clave exacta si deseas eliminarla."},
            "unidentifiedHistoryEntries":unknown}),
        )
    }
    fn public_state(&self, call: &Call) -> Value {
        json!({"callId":call.id(),"chunkMs":number("COPILOT_CHUNK_MS",2500).max(1500),
            "transcriptionMode":call.transcription,"memory":call.data["memory"],"support":call.data["support"],
            "context":call.data["context"],"contextFromAgenda":!self.review(call)["agenda"].is_null(),
            "audioPolicy":call.audio,"clientKey":call.data["clientKey"],"previousMemory":call.data["previousMemory"]})
    }
    fn event_state(&self) -> Value {
        let call = self.current.lock().unwrap();
        let mut value = self.public_state(&call);
        value.as_object_mut().unwrap().remove("transcriptionMode");
        value["state"] = true.into();
        let turns = array(&call.data["transcript"]);
        value["transcriptSegments"] = json!(&turns[turns.len().saturating_sub(100)..]);
        value["inference"] = call.inference.clone();
        value
    }
    pub fn schedule(self: &Arc<Self>) {
        let (ticket, delay) = {
            let mut call = self.current.lock().unwrap();
            call.debounce += 1;
            let min = number("COPILOT_AUTO_MIN_INTERVAL_MS", 20000).max(1000) as i64;
            (
                call.debounce,
                (min - (millis() - call.last_advice))
                    .max(number("COPILOT_DEBOUNCE_MS", 1500) as i64) as u64,
            )
        };
        let app = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if app.current.lock().unwrap().debounce == ticket {
                let _ = app.start_advice(false, None, String::new());
            }
        });
    }
    fn start_advice(
        self: &Arc<Self>,
        deep: bool,
        request: Option<&Value>,
        question: String,
    ) -> Result<bool, ()> {
        let mut call = self.current.lock().unwrap();
        let manual = request.is_some();
        let protected = std::env::var_os("NEXUS_EXPLICIT_AI").is_some() || inherited_context(&call.data)
            || !self
                .reviews
                .store
                .load(call.id())
                .is_ok_and(|review| automatic_inference_allowed(&review));
        if protected {
            let Some(request) = request else {
                return Ok(true);
            };
            if !provider_consent(request, call.id(), &call.brain) {
                return Err(());
            }
        }
        if if deep {
            call.deep.is_some()
        } else {
            call.advice.is_some()
        } {
            if !deep && !manual {
                call.pending = true;
            }
            return Ok(false);
        }
        if deep
            && !manual
            && (!call.auto_memory
                || call.last_capture == 0
                || millis() - call.last_capture > 180000)
        {
            return Ok(true);
        }
        if !deep && !manual && (!call.auto_advice || call.last_version == Some(call.version)) {
            return Ok(true);
        }
        let entries = array(&call.data["transcript"]);
        let newest = entries.last().map(timestamp).unwrap_or_default();
        if deep
            && !manual
            && (newest <= call.last_deep
                || entries
                    .iter()
                    .filter(|e| timestamp(e) > call.last_deep)
                    .map(|e| string(&e["text"]).encode_utf16().count())
                    .sum::<usize>()
                    < number("COPILOT_DEEP_MIN_NEW_CHARS", 400).max(1) as usize)
        {
            return Ok(true);
        }
        let cutoff = (millis() - number("COPILOT_CONTEXT_WINDOW_MS", 90000) as i64) as f64;
        let transcript = entries
            .iter()
            .filter(|e| deep || timestamp(e) >= cutoff || timestamp(e) > call.last_deep)
            .map(|e| {
                let speaker = string(&e["speaker"]);
                let text = string(&e["text"]);
                if speaker.is_empty() || speaker == "mezcla" {
                    text.to_owned()
                } else {
                    format!("{}: {text}", speaker.to_uppercase())
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if transcript.trim().is_empty()
            && (deep
                || (string(&call.data["memory"]["summary"]).is_empty()
                    && string(&call.data["context"]).trim().is_empty()))
        {
            return Ok(true);
        }
        let units = |text: &str| text.encode_utf16().collect();
        let prefix = advice_policy::advice_context_prefix(
            units(string(&call.data["context"])),
            units(string(&self.review(&call)["coverage"])),
            units(&call.data["previousMemory"].to_string()),
            array(&call.data["previousTranscript"])
                .iter()
                .map(|x| units(string(x)))
                .collect(),
            units(&call.data["memory"].to_string()),
            units(&call.data["support"].to_string()),
        )
        .unwrap_or_default();
        let prompt = if deep {
            let prefix = String::from_utf16_lossy(&prefix);
            if manual {
                format!(
                    "{prefix}[PREGUNTA DIRECTA DE USUARIO] Dame tu lectura de fondo de la llamada hasta ahora.\n\nTranscripción completa:\n{transcript}"
                )
            } else {
                format!(
                    "{prefix}Transcripción completa de la llamada hasta ahora:\n{transcript}\n\nSi hay un patrón o lectura de fondo que valga la pena, dámela. Si no hay nada nuevo desde la última vez, responde solo con \"—\"."
                )
            }
        } else {
            String::from_utf16_lossy(
                &advice_policy::advice_prompt(prefix, units(&transcript), units(&question), manual)
                    .unwrap_or_default(),
            )
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if manual && !deep {
            call.debounce += 1;
        }
        if deep {
            call.deep = Some(cancel.clone());
        } else {
            call.advice = Some(cancel.clone());
            if !manual {
                call.last_advice = millis();
            }
        }
        let job = AdviceJob {
            deep,
            manual,
            protected,
            epoch: call.epoch,
            version: call.version,
            newest,
            brain: call.brain.clone(),
            mode: call.mode.clone(),
            timing: call.timing.clone(),
            prompt,
            cancel,
        };
        drop(call);
        let app = self.clone();
        tokio::spawn(async move {
            app.finish_advice(job).await;
        });
        Ok(true)
    }
    async fn finish_advice(self: Arc<Self>, job: AdviceJob) {
        let started = millis();
        if !job.deep {
            self.emit(
                json!({"performance":{"requestStarted":started,"transcriptVersion":job.version}}),
            );
        }
        let instructions = instructions(&job.mode, job.deep);
        let first = self.clone();
        let epoch = job.epoch;
        let result = providers::run(
            &job.brain,
            &job.prompt,
            &instructions,
            job.deep,
            &job.cancel,
            move || {
                if first.current.lock().unwrap().epoch == epoch {
                    first.emit(
                        json!({"performance":{"firstToken":millis(),"requestStarted":started}}),
                    );
                }
            },
        )
        .await;
        let (retry, say) = {
            let mut call = self.current.lock().unwrap();
            if call.epoch != job.epoch {
                return;
            }
            if job.deep {
                call.deep = None;
            } else {
                call.advice = None;
            }
            let mut say = None;
            match result {
                Err(message) => self.emit(json!({"error":if job.deep {format!("No se pudo actualizar la memoria: {message}")} else {message}})),
                Ok((text,inference)) => {
                    call.inference=inference;
                    self.emit(json!({"inference":call.inference}));
                    if job.deep {
                        if let Ok(Some(analysis))=companion::parse_analysis(text.encode_utf16().collect()) {
                            call.last_deep=job.newest;call.data["memory"]=analysis["memory"].clone();
                            self.save(&call);
                            self.log(call.id(),json!({"type":"memory","manual":job.manual,"memory":analysis["memory"],"insight":analysis["insight"]}));
                            self.emit(json!({"memory":analysis["memory"],"deepInsight":analysis["insight"]}));
                        } else {self.emit(json!({"error":"No se pudo actualizar la memoria: El análisis no devolvió una memoria válida; se conserva la anterior"}));}
                    } else if !job.manual&&job.version!=call.version&&millis()-started<3000 {
                        call.pending=true;
                    } else {
                        call.last_version=Some(job.version);
                        if let Ok(Some(support))=companion::parse_support(text.encode_utf16().collect())
                            && (job.manual||support!=call.data["support"]) {
                            call.data["support"]=support.clone();
                            self.save(&call);
                            self.log(call.id(),json!({"type":"support","manual":job.manual,"support":support}));
                            let advice=["focus","question","warning","objection"].iter().map(|k|string(&support[*k])).find(|s|!s.is_empty()).unwrap_or_default();
                            let mut timing=job.timing.as_object().cloned().unwrap_or_default();
                            timing.extend(json!({"requestStarted":started,"adviceComplete":millis(),"transcriptVersion":job.version}).as_object().unwrap().clone());
                            self.emit(json!({"advice":advice,"support":support,"manual":job.manual,"responseMs":millis()-started,"adviceAt":millis(),"performance":timing,
                                "contextAgeMs":array(&call.data["transcript"]).last().map(|e|millis() as f64-timestamp(e)),"inference":call.inference}));
                            let warning=string(&support["warning"]);
                            if !job.protected && call.audio=="critical" && support["critical"]==true && !string(&support["say"]).is_empty()
                                && warning!=call.warning && millis()-call.spoken>30000 {
                                call.warning=warning.into();call.spoken=millis();
                                say=Some((string(&support["say"]).to_owned(),warning.to_owned()));
                            }
                        }
                    }
                }
            }
            let retry = !job.deep && std::mem::take(&mut call.pending);
            (retry, say)
        };
        if retry {
            self.schedule();
        }
        if let Some((say, warning)) = say
            && let Some(audio) = crate::speech::synthesize(&say).await
        {
            let call = self.current.lock().unwrap();
            if call.epoch == job.epoch
                && call.audio == "critical"
                && call.data["support"]["warning"] == warning
            {
                self.emit(json!({"audio":audio,"critical":true}));
            }
        }
    }
}

const INFERENCE_CONSENT: &str =
    "Confirma el envío del contenido de esta reunión al proveedor de análisis seleccionado.";

fn provider_consent(body: &Value, id: &str, provider: &str) -> bool {
    body["consent"] == true && body["callId"] == id && body["provider"] == provider
}

fn inherited_context(data: &Value) -> bool {
    !array(&data["previousTranscript"]).is_empty()
        || data["previousMemory"].as_object().is_some_and(|memory| {
            memory.values().any(|value| match value {
                Value::String(text) => !text.trim().is_empty(),
                Value::Array(items) => !items.is_empty(),
                Value::Null => false,
                _ => true,
            })
        })
}

fn manual_reply(result: Result<bool, ()>, busy: &str) -> Response {
    match result {
        Ok(true) => text(202, ""),
        Ok(false) => error(429, busy),
        Err(()) => error(403, INFERENCE_CONSENT),
    }
}

fn automatic_inference_allowed(review: &Value) -> bool {
    review["processedChunks"].as_array().is_some_and(|chunks| {
        chunks
            .iter()
            .all(|chunk| chunk.as_str().is_some_and(|id| !id.starts_with("native:")))
    })
}

#[cfg(test)]
mod native_privacy_tests {
    use super::*;
    async fn request(server: &crate::Server, path: &str, body: Value) -> Response {
        let request = Request::builder()
            .method(Method::POST)
            .uri(path)
            .header(header::HOST, server.public_host())
            .header(header::ORIGIN, server.origin())
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                43210,
            ))))
            .body(Body::from(body.to_string()))
            .unwrap();
        if path.starts_with("/native-transcription/") {
            crate::native_ingest::route(State(server.clone()), request).await
        } else {
            route(State(server.clone()), request).await
        }
    }

    #[tokio::test]
    async fn native_consent_and_meeting_generation_are_enforced() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let calls = Calls::from_paths(root, root.join("data"), "realtime").unwrap();
        {
            let mut call = calls.current.lock().unwrap();
            call.brain = "openai".into();
            call.transcription = "realtime".into();
        }
        let id = calls.id();
        let generation = calls.native_transcription_generation(&id).unwrap();
        let server = crate::Server {
            calls: calls.clone(),
            port: 12345,
            realtime: Arc::default(),
            native_ingest: Arc::default(),
            scheme: "http",
        };
        let wrong_provider = request(
            &server,
            "/native-transcription/start",
            json!({
                "callId":id,"channel":"yo","consent":true,"provider":"ollama"
            }),
        )
        .await;
        assert_eq!(wrong_provider.status(), StatusCode::BAD_REQUEST);
        let no_consent = request(
            &server,
            "/native-transcription/start",
            json!({
                "callId":id,"channel":"cliente","provider":"openai"
            }),
        )
        .await;
        assert_eq!(no_consent.status(), StatusCode::BAD_REQUEST);

        assert_eq!(
            request(
                &server,
                "/meeting-review/current/agenda",
                json!({
                    "client":"Sintético","purpose":"seguimiento","context":"Pauta de prueba",
                    "objectives":[{"id":"o1","text":"Acordar alcance"}]
                })
            )
            .await
            .status(),
            StatusCode::OK
        );
        let review = calls
            .review_route("GET", "/meeting-review/current", Value::Null)
            .await;
        let bytes = to_bytes(review.into_body(), 8_400_000).await.unwrap();
        let state: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(state["providerId"], "openai");
        let previous_memory = {
            let mut call = calls.current.lock().unwrap();
            std::mem::replace(
                &mut call.data["previousMemory"],
                json!({"summary":"Memoria anterior de prueba"}),
            )
        };
        assert!(calls.start_advice(false, None, String::new()).unwrap());
        assert!(calls.current.lock().unwrap().advice.is_none());
        let inherited = json!({"question":"Pregunta de prueba","provider":"openai","consent":true,"callId":"otra"});
        assert_eq!(
            request(&server, "/ask", inherited).await.status(),
            StatusCode::FORBIDDEN
        );
        calls.current.lock().unwrap().data["previousMemory"] = previous_memory;
        let utterance = json!({"speaker":"yo","text":"Frase sintética","start":0,"end":0});
        assert_eq!(
            calls
                .capture_native(
                    &id,
                    "native:mic:0",
                    "yo",
                    42.0,
                    &[utterance],
                    json!({"captureEnd":142}),
                    &generation
                )
                .unwrap(),
            Some(true)
        );

        for path in [
            "/ask",
            "/push-to-talk",
            "/deep-analysis",
            "/meeting-review/current/reviews",
        ] {
            let wrong = json!({"callId":id,"question":"Pregunta de prueba","provider":"ollama","consent":true});
            assert_eq!(
                request(&server, path, wrong).await.status(),
                StatusCode::FORBIDDEN,
                "{path}"
            );
            let missing = json!({"callId":id,"question":"Pregunta de prueba"});
            assert_eq!(
                request(&server, path, missing).await.status(),
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
        assert!(calls.start_advice(false, None, String::new()).unwrap());
        assert!(calls.current.lock().unwrap().advice.is_none());

        assert_eq!(
            request(
                &server,
                "/meeting-review/current/workflow",
                json!({
                    "phase":"live","running":false,"progress":{"o1":"partial"}
                })
            )
            .await
            .status(),
            StatusCode::OK
        );
        assert_eq!(
            calls.reviews.store.load(&id).unwrap()["workflow"]["progress"]["o1"],
            "partial"
        );

        assert_eq!(
            request(&server, "/transcription-mode", json!({"mode":"whisper"}))
                .await
                .status(),
            StatusCode::OK
        );
        assert!(generation.has_changed().unwrap());
        // Even if Realtime is re-enabled for the same call, only new leases may persist text.
        calls.current.lock().unwrap().transcription = "realtime".into();
        assert_eq!(
            calls
                .capture_native(
                    &id,
                    "native:mic:1",
                    "yo",
                    142.0,
                    &[],
                    json!({"captureEnd":242}),
                    &generation
                )
                .unwrap(),
            None
        );
        assert_eq!(
            request(&server, "/reset", json!({})).await.status(),
            StatusCode::OK
        );
        assert_ne!(calls.id(), id);
    }

    #[test]
    fn inherited_transcripts_and_memory_require_current_call_and_provider() {
        assert!(!inherited_context(&new_call()));
        assert!(inherited_context(
            &json!({"previousTranscript":["turno antiguo"]})
        ));
        assert!(inherited_context(
            &json!({"previousMemory":{"needs":["dato antiguo"]}})
        ));
        assert!(!provider_consent(
            &json!({"callId":"old","provider":"openai","consent":true}),
            "new",
            "openai"
        ));
        assert!(!provider_consent(
            &json!({"callId":"new","provider":"openrouter","consent":true}),
            "new",
            "openai"
        ));
        assert!(provider_consent(
            &json!({"callId":"new","provider":"openai","consent":true}),
            "new",
            "openai"
        ));
    }

    #[test]
    fn native_capture_blocks_automatic_reasoning_even_after_reload() {
        assert!(automatic_inference_allowed(
            &json!({"processedChunks":["old:1"]})
        ));
        assert!(!automatic_inference_allowed(
            &json!({"processedChunks":["old:1","native:session:0"]})
        ));
        assert!(!automatic_inference_allowed(&json!({})));
    }
}

struct AdviceJob {
    deep: bool,
    manual: bool,
    protected: bool,
    epoch: u64,
    version: u64,
    newest: f64,
    brain: String,
    mode: String,
    timing: Value,
    prompt: String,
    cancel: Arc<AtomicBool>,
}

fn instructions(mode: &str, deep: bool) -> String {
    const SOURCE: &str = include_str!("../../../src/voice/copilot-companion.ts");
    let (prompt, contract) = if deep {
        ("copilot-deep.prompt.md", "MEMORY_CONTRACT")
    } else {
        (
            MODES
                .iter()
                .find(|&&(id, _, _)| id == mode)
                .unwrap_or(&MODES[0])
                .2,
            "SUPPORT_CONTRACT",
        )
    };
    let custom = crate::app_root().join("src/prompts").join(prompt);
    let packaged = match prompt {
        "copilot-deep.prompt.md" => include_str!("../../../src/prompts/copilot-deep.prompt.md"),
        "copilot-cuenta.prompt.md" => include_str!("../../../src/prompts/copilot-cuenta.prompt.md"),
        "copilot-entrenamiento.prompt.md" => {
            include_str!("../../../src/prompts/copilot-entrenamiento.prompt.md")
        }
        _ => include_str!("../../../src/prompts/copilot.prompt.md"),
    };
    let mut result = fs::read_to_string(custom).unwrap_or_else(|_| packaged.into());
    let contract = SOURCE
        .split_once(&format!("const {contract} = `"))
        .and_then(|(_, s)| s.split_once('`'))
        .map(|(s, _)| s)
        .unwrap_or_default();
    result.push_str(contract);
    if !deep {
        result.push_str("\nEvalúa la pauta, memoria y acuerdos acumulados de toda la conversación. No aconsejes sobre una frase aislada ni repitas preguntas ya resueltas. Los parciales no son acuerdos confirmados.");
    }
    result
}

impl Calls {
    pub async fn review_route(self: &Arc<Self>, method: &str, path: &str, body: Value) -> Response {
        let (provider, id) = {
            let call = self.current.lock().unwrap();
            (call.brain.clone(), call.id().to_owned())
        };
        let mut route = path.split('/').filter(|part| !part.is_empty()).skip(1);
        let target = route
            .next()
            .filter(|target| *target != "current")
            .unwrap_or(&id)
            .to_owned();
        let consent = provider_consent(&body, &target, &provider);
        let explicit = std::env::var_os("NEXUS_EXPLICIT_AI").is_some();
        let versions=(body["agendaVersion"].as_u64(),body["transcriptVersion"].as_u64());
        let protected = |target: &str| {
            if explicit {return true}
            !self
                .reviews
                .store
                .load(target)
                .is_ok_and(|review| automatic_inference_allowed(&review))
        };
        if matches!(method, "POST" | "PUT")
            && route.next() == Some("reviews")
            && !consent
            && protected(&target)
        {
            return error(403, INFERENCE_CONSENT);
        }
        let emit = self.clone();
        let delete = self.clone();
        let agenda = self.clone();
        let eval = self.clone();
        let brain = provider.clone();
        let (status, mut value) = self.reviews.handle(
            method,
            path,
            &id,
            body,
            ReviewCallbacks {
                evaluate: Arc::new(move |prompt, instructions, cancel| {
                    let app = eval.clone();
                    let brain = brain.clone();
                    let id = target.clone();
                    Box::pin(async move {
                        if cancel.load(Ordering::Acquire) {
                            return Err("Revisión cancelada".into());
                        }
                        if explicit {
                            let current=app.current.lock().unwrap();
                            if !consent || current.brain!=brain || current.id()!=id || !app.reviews.store.load(&id).is_ok_and(|r|
                                versions.0.is_some() && versions.1.is_some() && (r["agendaVersion"].as_u64(),r["transcriptVersion"].as_u64())==versions){
                                return Err(INFERENCE_CONSENT.into());
                            }
                        }
                        if !consent
                            && !app
                                .reviews
                                .store
                                .load(&id)
                                .is_ok_and(|review| automatic_inference_allowed(&review))
                        {
                            return Err(INFERENCE_CONSENT.into());
                        }
                        let (text, inference) =
                            providers::run(&brain, &prompt, &instructions, true, &cancel, || {})
                                .await?;
                        let mut call = app.current.lock().unwrap();
                        if call.id() == id {
                            call.inference = inference;
                            app.emit(json!({"inference":call.inference}));
                        }
                        Ok(text)
                    })
                }),
                emit: Arc::new(move |value| emit.emit(value)),
                delete_call: Some(Arc::new(move |id, key| delete.delete(id, key))),
                agenda_changed: Some(Arc::new(move |id| agenda.agenda_changed(id))),
                provider: providers::provider_label(&provider),
            },
        );
        if method == "GET" && status == 200 && value.get("provider").is_some() {
            value["providerId"] = provider.into();
        }
        json_reply(status, value)
    }

    pub fn capture(
        &self,
        id: &str,
        chunk: &str,
        channel: &str,
        start: f64,
        segments: &[Value],
        timing: Option<Value>,
    ) -> Result<Option<bool>, String> {
        let mut call = self.current.lock().unwrap();
        if call.id() != id {
            return Ok(None);
        }
        self.capture_locked(&mut call, chunk, channel, start, segments, timing)
    }

    pub fn capture_native(
        &self,
        id: &str,
        chunk: &str,
        channel: &str,
        start: f64,
        segments: &[Value],
        timing: Value,
        generation: &watch::Receiver<()>,
    ) -> Result<Option<bool>, String> {
        let mut call = self.current.lock().unwrap();
        if call.id() != id || generation.has_changed().unwrap_or(true) {
            return Ok(None);
        }
        self.capture_locked(&mut call, chunk, channel, start, segments, Some(timing))
    }

    fn capture_locked(
        &self,
        call: &mut Call,
        chunk: &str,
        channel: &str,
        start: f64,
        segments: &[Value],
        timing: Option<Value>,
    ) -> Result<Option<bool>, String> {
        let id = call.id();
        let mut resolved = Vec::new();
        let mut entries = Vec::new();
        for segment in segments {
            let mut segment = segment.clone();
            if timing.is_some() && string(&segment["text"]).trim().is_empty() {
                continue;
            }
            let room = string(&segment["speaker"]);
            let generic = room
                .strip_prefix("SPEAKER_")
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
            if room.is_empty() || generic {
                segment["speaker"] = if channel == "cliente" {
                    call.data["clientLabel"]
                        .as_str()
                        .unwrap_or(if timing.is_some() {
                            "Canal cliente (identidad no verificada)"
                        } else {
                            "Desconocido"
                        })
                } else {
                    "yo"
                }
                .into();
            }
            let offset = segment["start"]
                .as_f64()
                .ok_or("Inicio de segmento inválido")?;
            let mut entry=json!({"speaker":segment["speaker"],"text":segment["text"],"ts":start+offset*1000.0});
            if let Some(end)=segment["end"].as_f64().filter(|end|*end>offset && *end-offset<=15.) {
                entry["speechMs"]=json!(((end-offset)*1000.).round() as u64);
            }
            entries.push(entry);
            resolved.push(segment);
        }
        if !self.reviews.store.append_capture(id, chunk, &entries)? || resolved.is_empty() {
            return Ok(Some(false));
        }
        for entry in &entries {
            let mut item =
                json!({"type":"transcript","speaker":entry["speaker"],"text":entry["text"]});
            if timing.is_some() {
                item["source"] = "realtime".into();
                item["itemId"] = chunk.strip_prefix("realtime:").unwrap_or(chunk).into();
            }
            self.log(id, item);
        }
        let cutoff = call
            .last_deep
            .min((millis() - number("COPILOT_CONTEXT_WINDOW_MS", 90000) as i64 * 4) as f64);
        let transcript = call.data["transcript"].as_array_mut().unwrap();
        transcript.extend(entries);
        transcript.sort_by(|a, b| timestamp(a).total_cmp(&timestamp(b)));
        if timing.is_none() {
            transcript.retain(|entry| timestamp(entry) >= cutoff);
        }
        call.last_capture = millis();
        call.version += 1;
        let mut event = json!({"transcriptSegments":resolved});
        if let Some(timing) = timing {
            call.timing = timing.clone();
            event["performance"] = timing;
        }
        self.save(call);
        self.emit(event);
        Ok(Some(true))
    }

    async fn chunk(self: &Arc<Self>, body: Value) -> Response {
        if self.transcription() != "whisper" {
            return text(409, "Modo realtime activo; no se duplicó por Whisper");
        }
        let id = string(&body["callId"]);
        if id != self.id() {
            return text(409, "Llamada anterior");
        }
        let chunk = string(&body["id"]);
        if (!body["id"].is_null() && !body["id"].is_string()) || chunk.encode_utf16().count() > 100
        {
            return text(400, "");
        }
        if !chunk.is_empty()
            && self
                .reviews
                .store
                .load(id)
                .is_ok_and(|state| array(&state["processedChunks"]).iter().any(|v| v == chunk))
        {
            return text(204, "");
        }
        let (Some(audio), Some(start)) = (
            body["audio"].as_str().filter(|x| !x.is_empty()),
            body["chunkStartMs"].as_f64(),
        ) else {
            return error(400, "Falta 'audio' o 'chunkStartMs'");
        };
        let speaker = string(&body["speaker"]);
        if !matches!(speaker, "yo" | "cliente") {
            return text(400, "Canal inválido");
        }
        let local = body["localCapture"] == true;
        let local_client;
        let (service,client) = if local {
            if !chunk.starts_with("native:mac-") { return text(400,"Identificador de captura inválido"); }
            // Native local capture must never follow a redirect or a provider override.
            local_client = match reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build() {
                Ok(c)=>c, Err(_)=>return error(502,"Whisper local no disponible")
            };
            let endpoint="http://127.0.0.1:15003";
            let ready=async {
                let response=local_client.get(format!("{endpoint}/health")).timeout(Duration::from_secs(2)).send().await?;
                response.json::<Value>().await
            }.await;
            if !ready.is_ok_and(|v|v["service"]=="nexus-echo-whisper" && v["ready"]==true) {
                return error(502,"Inicia npm run whisper:local");
            }
            (endpoint.to_owned(),&local_client)
        } else { (service_url("DIARIZE_URL", "http://localhost:15003"), &*HTTP) };
        let result = client
            .post(format!("{service}/transcribe"))
            .timeout(Duration::from_secs(15))
            .json(&json!({"audio":audio,"locale":if local {"es-CL"} else {""}}))
            .send()
            .await;
        if self.id() != id {
            return text(409, "");
        }
        let reply = match result {
            Ok(reply) if reply.status().is_success() => reply,
            Ok(reply) => {
                let status = reply.status().as_u16();
                if local {return error(502,"Whisper local rechazó el bloque");}
                let message = reply
                    .text()
                    .await
                    .unwrap_or_default()
                    .chars()
                    .take(200)
                    .collect::<String>();
                self.emit(json!({"error":format!("No se pudo transcribir (servicio de transcripción {status}): {message}")}));
                return text(204, "");
            }
            Err(_) => {
                self.emit(
                    json!({"error":"No se pudo transcribir: el servicio local no respondió"}),
                );
                return error(502, "El servicio local de transcripción no respondió");
            }
        };
        let data = match reply.json::<Value>().await {
            Ok(value) => value,
            Err(_) => return error(502, "Respuesta de transcripción inválida"),
        };
        let mut segments=array(&data["transcript_segments"]).to_vec();
        if local {
            if !data["transcript_segments"].is_array(){return error(502,"Respuesta de Whisper inválida");}
            for row in &mut segments {
                if !row.is_object(){return error(502,"Segmento inválido");}
                row["speaker"]=json!(if speaker=="yo" {"yo"} else {"Participantes (identidad no verificada)"});
            }
        }
        match self.capture(
            id,
            chunk,
            speaker,
            start,
            &segments,
            None,
        ) {
            Ok(Some(updated)) => {
                if updated && !local {
                    self.schedule();
                }
                text(204, "")
            }
            Ok(None) => text(409, ""),
            Err(message) => {
                self.emit(json!({"error":format!("No se pudo transcribir: {message}")}));
                error(502, &message)
            }
        }
    }

    async fn health(&self) -> Response {
        let (brain, mode, audio, inference, advice, memory) = {
            let c = self.current.lock().unwrap();
            (
                c.brain.clone(),
                c.transcription.clone(),
                c.audio,
                c.inference.clone(),
                c.auto_advice,
                c.auto_memory,
            )
        };
        let diarize_url = service_url("DIARIZE_URL", "http://localhost:15003");
        let tts_url = service_url("TTS_URL", "http://localhost:15002");
        let (diarize, kokoro, brain_ready) = tokio::join!(
            providers::reachable(&diarize_url, "/health", 2500, false),
            providers::reachable(&tts_url, "/", 2500, false),
            providers::ready(&brain)
        );
        let transcription_ready = if mode == "realtime" {
            crate::settings::active_openai_key().is_some()
        } else {
            diarize
        };
        let ok = transcription_ready && (audio == "off" || kokoro) && brain_ready;
        let configured = match brain.as_str() {
            "openai" => Some(providers::model("openai", false)),
            "codex" => Some(config(
                "COPILOT_CODEX_MODEL",
                "Predeterminado de Codex; no verificado",
            )),
            _ => None,
        };
        json_reply(
            if ok { 200 } else { 503 },
            json!({"status":if ok{"ok"}else{"degraded"},"copilot":"up",
            "diarize":if diarize{"up"}else{"down"},"kokoro":if kokoro{"up"}else{"down"},
            "brain":brain,"brainReady":brain_ready,"transcriptionMode":mode,"transcriptionReady":transcription_ready,
            "readiness":"Configuración/sesión y servicios accesibles; no valida inferencia ni saldo","configuredModel":configured,
            "lastInference":inference,"automaticAdvice":advice,"automaticMemory":memory}),
        )
    }

    async fn brain(&self) -> Response {
        let (codex, ollama) =
            tokio::join!(providers::ready("codex"), providers::ollama_available());
        let c = self.current.lock().unwrap();
        json_reply(
            200,
            json!({"current":c.brain,"automaticAdvice":c.auto_advice,"automaticMemory":c.auto_memory,"lastInference":c.inference,
                "options":[
                {"id":"openai","label":format!("OpenAI API ({})",providers::model("openai",false)),"note":"Facturación por tokens, independiente de ChatGPT. Requiere clave en el servidor.","available":crate::settings::active_openai_key().is_some()&&!providers::model("openai",false).is_empty()},
                {"id":"codex","label":"ChatGPT suscripción (Codex)","note":"Consume límites de ChatGPT; sin API facturada. Consejos y análisis usan Codex.","available":codex},
                {"id":"openrouter","label":format!("OpenRouter ({})",providers::model("openrouter",false)),"note":"El costo y la disponibilidad dependen del modelo","available":crate::settings::active_provider_key("openrouter").is_some()},
                {"id":"cli","label":format!("Claude suscripción ({})",providers::model("cli",false)),"note":"Consume límites de Claude","available":true},
                {"id":"ollama","label":format!("Local ({})",providers::model("ollama",false)),"note":if ollama{"Servidor accesible; modelo no verificado"}else{"Inicia Ollama y descarga el modelo elegido"},"available":ollama}
            ]}),
        )
    }

    fn reset(&self) -> Response {
        let mut call = self.current.lock().unwrap();
        self.save(&call);
        if self.store.archive(&call.data).is_err() {
            return text(500, "No se pudo archivar la llamada; se conserva");
        }
        self.reviews.cancel(call.id());
        call.invalidate();
        call.data = new_call();
        self.save(&call);
        self.emit(json!({"reset":true,"callId":call.id(),"memory":call.data["memory"],"context":"","contextFromAgenda":false}));
        json_reply(200, json!({"ok":true}))
    }

    fn link_client(&self, body: Value) -> Response {
        let Some(key) = body["key"]
            .as_str()
            .filter(|key| key.encode_utf16().count() <= 200)
        else {
            return text(400, "Cliente inválido");
        };
        let key = key.trim();
        let id = {
            let mut call = self.current.lock().unwrap();
            if !array(&call.data["transcript"]).is_empty() && call.data["clientKey"] != key {
                return text(409, "Inicia una llamada nueva antes de cambiar de cliente");
            }
            let (Ok(memory), Ok(tail)) = (
                self.store.load_client(key),
                self.store.load_client_transcript(key),
            ) else {
                return text(500, "No se pudo recuperar la memoria del cliente");
            };
            call.data["clientKey"] = key.into();
            call.data["previousMemory"] = memory;
            call.data["previousTranscript"] = tail;
            self.save(&call);
            call.id().to_owned()
        };
        let Ok(mut result) = self.reviews.store.auto(&id, key) else {
            return text(500, "No se pudo recuperar la memoria del cliente");
        };
        if result["loaded"] == true {
            let _ = self.agenda_changed(&id);
        }
        let call = self.current.lock().unwrap();
        if call.id() != id {
            return text(409, "Llamada anterior");
        }
        self.emit(json!({"clientKey":key,"previousMemory":call.data["previousMemory"]}));
        result["hasAgenda"] = (!self.review(&call)["agenda"].is_null()).into();
        json_reply(200, result)
    }
}

async fn events(app: Arc<Calls>) -> Response {
    let rx = app.events.subscribe();
    let first = app.event_state();
    let stream = futures_util::stream::unfold(
        (rx, Some(first), true),
        |(mut rx, mut first, connect)| async move {
            let data = if connect {
                ": conectado\n\n".into()
            } else if let Some(first) = first.take() {
                format!("data: {first}\n\n")
            } else {
                match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
                    Ok(Ok(value)) => format!("data: {value}\n\n"),
                    Ok(Err(broadcast::error::RecvError::Closed)) => return None,
                    _ => ": heartbeat\n\n".into(),
                }
            };
            Some((Ok::<_, std::convert::Infallible>(data), (rx, first, false)))
        },
    );
    (
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}

pub async fn route(State(server): State<crate::Server>, req: Request) -> Response {
    let app = &server.calls;
    let method = req.method().clone();
    let local_consent = crate::local_peer(&req)
        && crate::audio_health::same_origin(
            server.public_host(),
            server.scheme,
            &method,
            req.headers(),
        );
    let path = req.uri().path().to_owned();
    if method == Method::GET {
        match path.as_str() {
            "/events" => return events(app.clone()).await,
            "/health" => return app.health().await,
            "/brain" => return app.brain().await,
            "/state" => return json_reply(200, app.public_state(&app.current.lock().unwrap())),
            "/context" => {
                let call = app.current.lock().unwrap();
                return json_reply(
                    200,
                    json!({"context":call.data["context"],"contextFromAgenda":!app.review(&call)["agenda"].is_null()}),
                );
            }
            "/mode" => {
                return json_reply(
                    200,
                    json!({"current":app.current.lock().unwrap().mode,"options":MODES.map(|(id,label,_)|json!({"id":id,"label":label}))}),
                );
            }
            _ => {}
        }
    }
    if path == "/transcription-mode" && method != Method::POST {
        return json_reply(
            200,
            json!({"mode":app.transcription(),"realtimeAvailable":crate::settings::active_openai_key().is_some()}),
        );
    }
    let review = path.starts_with("/meeting-review");
    if review
        && (method == Method::GET
            || matches!(
                path.as_str(),
                "/meeting-review/catalog" | "/meeting-review/history"
            ))
    {
        return app.review_route(method.as_str(), &path, json!({})).await;
    }
    if !review && method != Method::POST {
        return error(404, "Not found");
    }
    if !review {
        match path.as_str() {
            "/reset" => return app.reset(),
            "/push-to-talk" | "/deep-analysis" => {}
            "/transcribe-chunk" if app.transcription() != "whisper" => {
                return text(409, "Modo realtime activo; no se duplicó por Whisper");
            }
            "/transcription-mode" => {
                if !crate::local_peer(&req)
                    || req
                        .headers()
                        .get(header::ORIGIN)
                        .and_then(|v| v.to_str().ok())
                        != Some(&server.origin())
                {
                    return text(403, "");
                }
            }
            "/ask" | "/audio-policy" | "/client" | "/capture-gap" | "/transcribe-chunk"
            | "/mode" | "/brain" | "/context" | "/label-client" => {}
            _ => return error(404, "Not found"),
        }
    }
    let bytes = match to_bytes(
        req.into_body(),
        if review { 8_400_000 } else { 64 * 1024 * 1024 },
    )
    .await
    {
        Ok(bytes) => bytes,
        Err(_) => return error(400, "Entrada demasiado grande"),
    };
    let mut body = if bytes.is_empty()
        && (review || matches!(path.as_str(), "/push-to-talk" | "/deep-analysis"))
        || review && method == Method::GET
    {
        json!({})
    } else {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) => value,
            Err(_) => {
                return match path.as_str() {
                    "/ask" => text(400, "Consulta inválida"),
                    "/audio-policy" => text(400, ""),
                    "/transcribe-chunk" => error(502, "JSON inválido"),
                    "/capture-gap" => text(400, "Intervalo inválido"),
                    _ => error(400, "JSON inválido"),
                };
            }
        }
    };
    if !local_consent && let Some(fields) = body.as_object_mut() {
        fields.remove("consent");
    }
    if path == "/meeting-review/current/coach" && method == Method::POST {
        return context_coach::analyze(app,&body).await;
    }
    if review {
        return app.review_route(method.as_str(), &path, body).await;
    }
    match path.as_str() {
        "/client" => return app.link_client(body),
        "/transcribe-chunk" => return app.chunk(body).await,
        "/push-to-talk" | "/deep-analysis" => {
            let deep = path == "/deep-analysis";
            return manual_reply(
                app.start_advice(deep, Some(&body), String::new()),
                if deep {
                    "Ya hay un análisis profundo en curso"
                } else {
                    "Ya hay un consejo en curso"
                },
            );
        }
        "/ask" => {
            let Some(question) = body["question"]
                .as_str()
                .filter(|q| !q.trim().is_empty() && q.encode_utf16().count() <= 1000)
            else {
                return text(400, "Escribe una consulta de hasta 1000 caracteres");
            };
            {
                let c = app.current.lock().unwrap();
                if c.advice.is_some() {
                    return text(429, "Hay una respuesta en curso; vuelve a intentarlo");
                }
                if array(&c.data["transcript"]).is_empty()
                    && string(&c.data["memory"]["summary"]).is_empty()
                    && string(&c.data["context"]).trim().is_empty()
                {
                    return text(400, "Agrega contexto o comienza la llamada primero");
                }
            }
            return manual_reply(
                app.start_advice(false, Some(&body), question.trim().into()),
                "Ya hay una respuesta en curso",
            );
        }
        _ => {}
    }
    if path == "/brain" && body["brain"] == "codex" && !providers::ready("codex").await {
        return error(400, "Inicia sesión con ChatGPT mediante codex login.");
    }
    let mut call = app.current.lock().unwrap();
    match path.as_str() {
        "/context" => {
            if !app.review(&call)["agenda"].is_null() {
                return error(
                    400,
                    "El contexto viene de la pauta. Edita y guarda una versión de la pauta para cambiarlo.",
                );
            }
            match body.get("text") {
                None => call.data["context"] = "".into(),
                Some(Value::String(text)) => call.data["context"] = text.as_str().into(),
                _ => return error(400, "Contexto inválido"),
            }
            app.save(&call);
            json_reply(200, json!({"ok":true}))
        }
        "/mode" => {
            let mode = string(&body["mode"]);
            if !MODES.iter().any(|&(id, _, _)| id == mode) {
                return error(400, "mode inválido. Válidos: cierre, cuenta, entrenamiento");
            }
            call.mode = mode.into();
            json_reply(200, json!({"ok":true,"current":call.mode}))
        }
        "/brain" => {
            let brain = string(&body["brain"]);
            if brain == "openai" && crate::settings::active_openai_key().is_none() {
                return error(
                    400,
                    "Configura OPENAI_API_KEY en el servidor antes de seleccionar OpenAI API.",
                );
            }
            if call.deep.is_some() || call.advice.is_some() || app.reviews.is_running() {
                return error(
                    400,
                    "Espera a que termine la respuesta antes de cambiar proveedor.",
                );
            }
            if !BRAINS.contains(&brain) {
                return error(
                    400,
                    "brain inválido. Válidos: codex, openai, openrouter, cli, ollama",
                );
            }
            call.brain = brain.into();
            if let Some(v) = body["autoAdvice"].as_bool() {
                call.auto_advice = v;
            }
            if let Some(v) = body["autoMemory"].as_bool() {
                call.auto_memory = v;
            }
            json_reply(200, json!({"ok":true,"current":call.brain}))
        }
        "/audio-policy" => {
            call.audio = match body["policy"].as_str() {
                Some("critical") => "critical",
                Some("off") => "off",
                _ => return text(400, ""),
            };
            app.emit(json!({"audioPolicy":call.audio}));
            text(200, "")
        }
        "/label-client" => {
            if !body["name"].is_null() && !body["name"].is_string() {
                return error(400, "Etiqueta inválida");
            }
            let label = string(&body["name"]).trim();
            call.data["clientLabel"] = if label.is_empty() {
                Value::Null
            } else {
                label.into()
            };
            app.save(&call);
            json_reply(200, json!({"ok":true,"current":call.data["clientLabel"]}))
        }
        "/capture-gap" => {
            if body["callId"] != call.id() {
                return text(409, "");
            }
            if app.reviews.store.capture_gap(call.id(), &body).is_err() {
                return text(400, "Intervalo inválido");
            }
            text(204, "")
        }
        "/transcription-mode" => {
            let mode = string(&body["mode"]);
            if app.review(&call)["workflow"]["running"] == true
                || server.realtime.active(call.id())
                || !matches!(mode, "whisper" | "realtime")
                || (mode == "realtime" && crate::settings::active_openai_key().is_none())
            {
                return error(
                    400,
                    "Modo no disponible; revisa API key o elige Whisper local.",
                );
            }
            if call.transcription != mode {
                call.transcription = mode.into();
                call.native_generation.send_replace(());
            }
            json_reply(
                200,
                json!({"mode":call.transcription,"realtimeAvailable":crate::settings::active_openai_key().is_some()}),
            )
        }
        _ => error(404, "Not found"),
    }
}
