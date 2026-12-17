use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};

use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};

use crate::{
    Server,
    audio_health::{denied, respond, same_origin},
    speech::{service_url, setting},
};

const MODELS: &[(&str, &str, Option<&str>)] = &[
    ("brain", "COPILOT_BRAIN", Some("codex")),
    (
        "transcriptionMode",
        "COPILOT_TRANSCRIPTION",
        Some("whisper"),
    ),
    ("realtimeLanguages", "COPILOT_REALTIME_LANGUAGES", Some("auto")),
    (
        "realtime",
        "COPILOT_REALTIME_MODEL",
        Some("gpt-live-transcribe"),
    ),
    ("live", "COPILOT_LIVE_MODEL", Some("gpt-live-1.1")),
    ("whisperModel", "WHISPER_MODEL_SIZE", Some("small")),
    ("whisperDevice", "WHISPER_DEVICE", Some("cpu")),
    ("whisperCompute", "WHISPER_COMPUTE_TYPE", None),
    ("whisperLanguage", "WHISPER_LANGUAGE", Some("es")),
    ("kokoroVoice", "TTS_VOICE", Some("em_alex")),
    ("kokoroLanguage", "TTS_LANGUAGE", Some("e")),
    ("kokoroSpeed", "TTS_SPEED", Some("1.15")),
    ("openai", "COPILOT_OPENAI_MODEL", Some("gpt-6.1-terra")),
    ("openaiDeep", "COPILOT_OPENAI_DEEP_MODEL", None),
    (
        "openrouter",
        "COPILOT_OR_MODEL",
        Some("google/gemini-3.5-flash"),
    ),
    ("openrouterDeep", "COPILOT_OR_DEEP_MODEL", None),
    ("ollama", "COPILOT_OLLAMA_MODEL", Some("qwen2.5:7b")),
    ("ollamaDeep", "COPILOT_OLLAMA_DEEP_MODEL", None),
    ("codex", "COPILOT_CODEX_MODEL", None),
    ("codexDeep", "COPILOT_CODEX_DEEP_MODEL", None),
    ("claude", "COPILOT_MODEL", Some("claude-haiku-4-5")),
    ("claudeDeep", "COPILOT_DEEP_MODEL", Some("claude-sonnet-5")),
];
const CREDENTIALS: [(&str, &str); 2] = [
    ("openai", "OPENAI_API_KEY"),
    ("openrouter", "OPENROUTER_API_KEY"),
];
const MODEL_ERROR: &str = "No se pudo guardar el modelo. Revisa el identificador y los permisos.";
const CREDENTIAL_ERROR: &str =
    "No se pudo guardar. Revisa la entrada y los permisos del archivo local.";
type Values = BTreeMap<String, String>;
type Validate = fn(&str, &str) -> Option<bool>;

static FILE_LOCK: Mutex<()> = Mutex::new(());
static START: LazyLock<Snapshot> = LazyLock::new(Snapshot::new);
static CATALOG: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("HTTP client")
});

struct Snapshot {
    model_path: PathBuf,
    credential_path: PathBuf,
    external_credentials: Values,
    active_credentials: Values,
    active_models: Values,
}

pub fn initialize() {
    LazyLock::force(&START);
}

pub fn active_openai_key() -> Option<String> { active_provider_key("openai") }

pub fn active_provider_key(provider:&str)->Option<String>{
    if pilot::vault::profile().is_some(){return pilot::vault::key(provider)}
    START.active_credentials.get(provider).filter(|v|!v.is_empty()).cloned()
}

pub fn runtime_model(key: &str) -> Option<&'static str> {
    let &(field, _, _) = MODELS.iter().find(|&&(_, variable, _)| key == variable)?;
    START.active_models.get(field).map(String::as_str)
}

pub fn active_live_model() -> &'static str {
    START
        .active_models
        .get("live")
        .map(String::as_str)
        .filter(|model| valid_identifier(model))
        .unwrap_or("gpt-live-1.1")
}

impl Snapshot {
    fn new() -> Self {
        let root = crate::app_root();
        let model_path = root.join(".env.models");
        let credential_path = std::env::var_os("COPILOT_CREDENTIAL_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(".env.credentials"));
        let external_credentials: Values = if pilot::vault::profile().is_some(){Values::new()}else{CREDENTIALS
            .iter()
            .filter_map(|&(field, key)| setting(key).map(|value| (field.into(), value)))
            .collect()};
        let mut active_credentials = external_credentials.clone();
        if pilot::vault::profile().is_none(){
        active_credentials
            .extend(read_values(&credential_path, credential_valid).unwrap_or_default());
        }
        let mut active_models: Values = MODELS
            .iter()
            .filter_map(|&(field, key, _)| setting(key).map(|value| (field.into(), value)))
            .collect();
        active_models.extend(read_values(&model_path, model_valid).unwrap_or_default());
        Self {
            model_path,
            credential_path,
            external_credentials,
            active_credentials,
            active_models,
        }
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn valid_identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 160
        && bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"_.:/-".contains(&b))
}

fn model_valid(field: &str, value: &str) -> Option<bool> {
    MODELS.iter().find(|&&(name, _, _)| name == field)?;
    Some(match field {
        "brain" => matches!(value, "openai" | "openrouter" | "ollama" | "codex" | "cli"),
        "transcriptionMode" => matches!(value, "whisper" | "realtime"),
        "realtimeLanguages" => matches!(value, "auto" | "es" | "en" | "pt" | "fr" | "de" | "es,en"),
        "whisperDevice" => matches!(value, "cpu" | "cuda" | "auto"),
        "kokoroLanguage" => value.len() == 1 && "abefhijpz".contains(value),
        "kokoroSpeed" => {
            let (whole, fraction) = value.split_once('.').unwrap_or((value, "0"));
            !whole.is_empty()
                && whole.bytes().all(|n| n.is_ascii_digit())
                && (1..=2).contains(&fraction.len())
                && fraction.bytes().all(|n| n.is_ascii_digit())
                && value
                    .parse::<f64>()
                    .is_ok_and(|speed| (0.5..=2.0).contains(&speed))
        }
        _ => valid_identifier(value),
    })
}

fn credential_valid(field: &str, value: &str) -> Option<bool> {
    CREDENTIALS.iter().find(|&&(name, _)| name == field)?;
    Some((1..=2048).contains(&value.len()) && value.bytes().all(|byte| (33..=126).contains(&byte)))
}

fn read_values(path: &Path, validate: Validate) -> io::Result<Values> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Values::new()),
        Err(error) => return Err(error),
    };
    let value = serde_json::from_slice::<Value>(&bytes)?;
    value
        .as_object()
        .ok_or_else(invalid)?
        .iter()
        .filter_map(|(field, value)| {
            let text = value.as_str().unwrap_or_default();
            validate(field, text).map(|valid| {
                if valid {
                    Ok((field.clone(), text.into()))
                } else {
                    Err(invalid())
                }
            })
        })
        .collect()
}

fn update(path: &Path, changes: BTreeMap<String, Value>, validate: Validate) -> io::Result<()> {
    let _lock = FILE_LOCK.lock().map_err(|_| invalid())?;
    let mut values = read_values(path, validate)?;
    for (field, value) in changes {
        match value {
            Value::Null if validate(&field, "").is_some() => {
                values.remove(&field);
            }
            Value::String(text) if validate(&field, &text) == Some(true) => {
                values.insert(field, text);
            }
            _ => return Err(invalid()),
        }
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
    serde_json::to_writer(tmp.as_file_mut(), &values)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn submitted_changes(body: Value, model_request: bool) -> Option<BTreeMap<String, Value>> {
    let object = body.as_object()?;
    if model_request && object.len() == 1 && object.contains_key("changes") {
        return object["changes"].as_object().map(|fields| {
            fields
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        });
    }
    let key = if model_request { "field" } else { "provider" };
    if object.keys().any(|field| field != key && field != "value") {
        return None;
    }
    Some(BTreeMap::from([(
        object.get(key)?.as_str()?.into(),
        object.get("value")?.clone(),
    )]))
}

fn model_status(saved: Values) -> Value {
    let active = |field| {
        START
            .active_models
            .get(field)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    };
    Value::Object(
        MODELS
            .iter()
            .map(|&(field, _, default)| {
                let inherited = match field {
                    "openaiDeep" => active("openai").or(Some("gpt-6.1-terra")),
                    "codexDeep" => active("codex"),
                    _ => default,
                };
                (
                    field.into(),
                    json!({"saved":saved.get(field), "active":active(field).or(inherited)}),
                )
            })
            .collect(),
    )
}

fn credential_status(saved: Values) -> Value {
    let present = |values: &Values, field| values.get(field).is_some_and(|value| !value.is_empty());
    Value::Object(
        CREDENTIALS
            .iter()
            .map(|&(field, _)| {
                (
                    field.into(),
                    json!({
                        "saved":present(&saved, field),
                        "external":present(&START.external_credentials, field),
                        "active":present(&START.active_credentials, field),
                    }),
                )
            })
            .collect(),
    )
}

pub async fn files(State(server): State<Server>, req: Request) -> Response {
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
    let models = req.uri().path() == "/settings/models";
    if !models && pilot::vault::profile().is_some(){
        // Privileged account changes are only accepted over the desktop subprocess pipe.
        if req.method()!=Method::GET{return denied()}
        let mut status=json!({});
        for id in pilot::vault::PROVIDERS{
            let present=active_provider_key(id).is_some();
            status[id]=json!({"active":present,"saved":present,"external":false});
        }
        return respond(StatusCode::OK,status)
    }
    let (path, validate, status, error_message): (_, Validate, fn(Values) -> Value, _) = if models {
        (&START.model_path, model_valid, model_status, MODEL_ERROR)
    } else {
        (
            &START.credential_path,
            credential_valid,
            credential_status,
            CREDENTIAL_ERROR,
        )
    };
    let invalid_request = || respond(StatusCode::BAD_REQUEST, json!({"error":error_message}));
    if req.method() == Method::GET {
        return match read_values(path, validate) {
            Ok(saved) => respond(StatusCode::OK, status(saved)),
            Err(_) => invalid_request(),
        };
    }
    let content_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| match value.split_once(';') {
            Some((kind, _)) => kind.trim_end().eq_ignore_ascii_case("application/json"),
            None => value.eq_ignore_ascii_case("application/json"),
        });
    if req.method() != Method::POST || !content_json {
        return respond(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({"error":"Método o contenido inválido"}),
        );
    }
    let Ok(bytes) = to_bytes(req.into_body(), 4096).await else {
        return invalid_request();
    };
    let Some(changes) = serde_json::from_slice(&bytes)
        .ok()
        .and_then(|body| submitted_changes(body, models))
    else {
        return invalid_request();
    };
    if tokio::task::spawn_blocking(move || update(path, changes, validate))
        .await
        .is_ok_and(|value| value.is_ok())
    {
        respond(StatusCode::OK, json!({"ok":true,"restartRequired":true}))
    } else {
        invalid_request()
    }
}

async fn catalog_models(provider: &str) -> Option<BTreeSet<String>> {
    let (request, list_key, id_key) = if provider == "ollama" {
        let base = service_url("OLLAMA_BASE_URL", "http://localhost:11434");
        let url = format!("{}/api/tags", base.trim_end_matches('/'));
        (
            CATALOG.get(url).timeout(Duration::from_millis(2500)),
            "models",
            "model",
        )
    } else {
        let key=if pilot::vault::profile().is_some(){active_provider_key(provider)}
        else{read_values(&START.credential_path,credential_valid).ok()?.get(provider).or_else(|| START.external_credentials.get(provider)).cloned()};
        let Some(key)=key.filter(|s|!s.is_empty()) else{return Some(BTreeSet::new())};
        let url = if provider == "openai" {
            "https://api.openai.com/v1/models"
        } else {
            "https://openrouter.ai/api/v1/models/user"
        };
        let request = CATALOG
            .get(url)
            .bearer_auth(key)
            .timeout(Duration::from_secs(8));
        (request, "data", "id")
    };
    let answer = request.send().await.ok()?;
    if !answer.status().is_success() {
        return None;
    }
    let body: Value = answer.json().await.ok()?;
    Some(
        body[list_key]
            .as_array()?
            .iter()
            .filter_map(|item| {
                let id = &item[id_key];
                let model = if provider == "ollama" && id.is_null() {
                    &item["name"]
                } else {
                    id
                };
                model
                    .as_str()
                    .filter(|name| valid_identifier(name))
                    .map(str::to_owned)
            })
            .collect(),
    )
}

pub async fn catalog(State(server): State<Server>, req: Request) -> Response {
    let host = server.public_host();
    if !crate::local_peer(&req)
        || !same_origin(host.clone(), server.scheme, req.method(), req.headers())
    {
        return denied();
    }
    if req.method() != Method::GET {
        return respond(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({"error":"Método inválido"}),
        );
    }
    let provider = reqwest::Url::parse(&format!("http://{host}{}", req.uri()))
        .ok()
        .and_then(|uri| {
            uri.query_pairs()
                .find(|(key, _)| key == "provider")
                .map(|(_, value)| value.into_owned())
        });
    let Some(provider @ ("ollama" | "openai" | "openrouter")) = provider.as_deref() else {
        return respond(
            StatusCode::BAD_REQUEST,
            json!({"error":"Proveedor inválido"}),
        );
    };
    if let Some(models) = catalog_models(provider).await {
        return respond(StatusCode::OK, json!({"models":models}));
    }
    let error = if provider == "ollama" {
        "No se pudo contactar a Ollama."
    } else {
        "No se pudo consultar el catálogo. Revisa la clave o ingresa un modelo manualmente."
    };
    respond(StatusCode::BAD_GATEWAY, json!({"error":error}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcription_languages_are_explicit_and_independent() {
        assert_eq!(model_valid("realtimeLanguages","auto"),Some(true));
        assert_eq!(model_valid("realtimeLanguages","es,en"),Some(true));
        assert_eq!(model_valid("realtimeLanguages","es,unknown"),Some(false));
    }

    #[test]
    fn saves_credentials_without_disclosing_them_in_status() -> io::Result<()> {
        let root=tempfile::tempdir()?;
        let path=root.path().join(".env.credentials");
        update(&path,BTreeMap::from([("openai".into(),json!("fake-key-for-test"))]),credential_valid)?;
        let saved=read_values(&path,credential_valid)?;
        assert_eq!(saved.get("openai").map(String::as_str),Some("fake-key-for-test"));
        let status=credential_status(saved).to_string();
        assert!(!status.contains("fake-key-for-test"));
        Ok(())
    }

    #[test]
    fn invalid_model_batch_leaves_file_unchanged() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join(".env.models");
        update(
            &path,
            BTreeMap::from([("whisperLanguage".into(), json!("es"))]),
            model_valid,
        )?;
        let first = fs::read(&path)?;
        let result = update(
            &path,
            BTreeMap::from([
                ("brain".into(), json!("cli")),
                ("kokoroSpeed".into(), json!("1.251")),
            ]),
            model_valid,
        );
        assert!(result.is_err());
        assert_eq!(fs::read(path)?, first);
        Ok(())
    }
}
