mod audio;
mod config;
mod vad;
mod whisper;
#[cfg(windows)]
mod windows_ort;

use any_tts::{DeviceSelection, ModelType, SynthesisRequest, TtsConfig, TtsModel};
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use config::{Settings, cached_model, fetch_model_file};
use serde_json::{Value, json};
use std::{env, io::Read, thread};
use tiny_http::{Header, Method, Request, Response, Server};

const BODY_LIMIT: usize = 8 * 1024 * 1024;
const KOKORO_REPO: &str = "hexgrad/Kokoro-82M";

fn main() -> Result<()> {
    let settings = Settings::load()?;
    let mode = env::args().nth(1).unwrap_or_else(|| "all".to_owned());
    match mode.as_str() {
        "stt" => serve_whisper(settings),
        "tts" => serve_kokoro(settings),
        "all" => {
            let (send, receive) = std::sync::mpsc::channel();
            let other = send.clone();
            let tts_settings = Settings::load()?;
            thread::spawn(move || {
                let _ = other.send(serve_whisper(settings));
            });
            thread::spawn(move || {
                let _ = send.send(serve_kokoro(tts_settings));
            });
            receive.recv()?
        }
        _ => bail!("Uso: nexus-echo-voice [all|stt|tts]"),
    }
}

fn serve_whisper(settings: Settings) -> Result<()> {
    let server = bind("127.0.0.1", "DIARIZE_PORT", 15003)?;
    let mut whisper =
        whisper::Transcriber::load(&settings).context("No se pudo iniciar Whisper")?;
    eprintln!("Whisper listo en {}", server.server_addr());
    for mut request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or_default();
        let result = match (request.method(), path) {
            (&Method::Get | &Method::Head, "/health") => Reply::json(200, json!({"status": "ok"})),
            (&Method::Post, "/transcribe") => match request_json(&mut request) {
                Ok(data) => transcribe(&mut whisper, data),
                Err(response) => response,
            },
            (_, "/health" | "/transcribe") => Reply::error(405, "Método no permitido"),
            _ => Reply::error(404, "No encontrado"),
        };
        result.send(request);
    }
    Ok(())
}

fn transcribe(whisper: &mut whisper::Transcriber, body: Value) -> Reply {
    let Some(encoded) = body.get("audio").and_then(Value::as_str) else {
        return Reply::error(400, "Falta audio base64");
    };
    let result = (|| -> Result<Value> {
        let bytes = STANDARD.decode(encoded)?;
        let samples = audio::decode_audio(bytes)?;
        whisper.transcribe(&samples)
    })();
    match result {
        Ok(value) => Reply::json(200, value),
        Err(error) => Reply::error(400, error.to_string()),
    }
}

fn serve_kokoro(settings: Settings) -> Result<()> {
    let host = env::var("COPILOT_AUDIO_HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());
    let server = bind(&host, "TTS_PORT", 15002)?;
    let voice = settings.get("kokoroVoice", "TTS_VOICE", "em_alex");
    let language = settings.get("kokoroLanguage", "TTS_LANGUAGE", "e");
    let speed: f64 = settings.get("kokoroSpeed", "TTS_SPEED", "1.15").parse()?;
    if !speed.is_finite() || speed <= 0.0 {
        bail!("Velocidad de Kokoro inválida");
    }
    let device_name = env::var("TTS_DEVICE")
        .unwrap_or_else(|_| if cfg!(windows) { "cpu" } else { "auto" }.into());
    let device = match device_name.as_str() {
        "auto" => DeviceSelection::Auto,
        "cpu" => DeviceSelection::Cpu,
        "cuda" => DeviceSelection::Cuda(0),
        "metal" => DeviceSelection::Metal(0),
        _ => bail!("Dispositivo de Kokoro inválido: {device_name}"),
    };
    if voice.is_empty() || !voice.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        bail!("Nombre de voz Kokoro inválido");
    }
    let voice_file = format!("voices/{voice}.pt");
    let local = env::var_os("KOKORO_MODEL_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            cached_model(KOKORO_REPO).filter(|path| {
                path.join("config.json").is_file()
                    && path.join("kokoro-v1_0.pth").is_file()
                    && path.join(&voice_file).is_file()
            })
        });
    let path = match local {
        Some(path) => path,
        None if config::offline() => {
            bail!("Modelo o voz de Kokoro ausente de la caché")
        }
        None => {
            let config = fetch_model_file(KOKORO_REPO, "config.json")?;
            fetch_model_file(KOKORO_REPO, "kokoro-v1_0.pth")?;
            fetch_model_file(KOKORO_REPO, &voice_file)?;
            config
                .parent()
                .context("El modelo Kokoro no tiene carpeta")?
                .to_path_buf()
        }
    };
    let config = TtsConfig::new(ModelType::Kokoro)
        .with_device(device)
        .with_model_path(path.to_str().context("Ruta de Kokoro inválida")?);
    let model = any_tts::load_model(config).context("No se pudo iniciar Kokoro")?;
    model
        .synthesize(
            &SynthesisRequest::new("Hola.")
                .with_voice(&voice)
                .with_language(&language)
                .with_speed(speed),
        )
        .context("No se pudo preparar la voz de Kokoro")?;
    eprintln!("Kokoro listo en {}", server.server_addr());
    for mut request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or_default();
        let result = match (request.method(), path) {
            (&Method::Get | &Method::Head, "/health") => Reply::json(200, json!({"status": "ok"})),
            (&Method::Post, "/") => match request_json(&mut request) {
                Ok(body) => synthesize(model.as_ref(), body, &voice, &language, speed),
                Err(response) => response,
            },
            (_, "/" | "/health") => Reply::error(405, "Método no permitido"),
            _ => Reply::error(404, "No encontrado"),
        };
        result.send(request);
    }
    Ok(())
}

fn synthesize(model: &dyn TtsModel, body: Value, voice: &str, language: &str, speed: f64) -> Reply {
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if text.is_empty() {
        return Reply::error(400, "No text provided");
    }
    let request = SynthesisRequest::new(text)
        .with_voice(voice)
        .with_language(language)
        .with_speed(speed);
    match model
        .synthesize(&request)
        .map_err(anyhow::Error::from)
        .and_then(|audio| audio::encode_wave(&audio.samples, audio.sample_rate))
    {
        Ok(body) => Reply {
            status: 200,
            content_type: "audio/wav",
            body,
        },
        Err(error) => Reply::error(500, error.to_string()),
    }
}

fn bind(host: &str, variable: &str, default: u16) -> Result<Server> {
    let port = env::var(variable)
        .ok()
        .map(|port| port.parse())
        .transpose()?
        .unwrap_or(default);
    Server::http((host, port)).map_err(|error| anyhow!("No se pudo abrir {host}:{port}: {error}"))
}

fn request_json(request: &mut Request) -> std::result::Result<Value, Reply> {
    if request.body_length().is_some_and(|size| size > BODY_LIMIT) {
        return Err(Reply::error(413, "Solicitud demasiado grande"));
    }
    let mut bytes = Vec::new();
    request
        .as_reader()
        .take(BODY_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Reply::error(400, error.to_string()))?;
    if bytes.len() > BODY_LIMIT {
        return Err(Reply::error(413, "Solicitud demasiado grande"));
    }
    serde_json::from_slice(&bytes).map_err(|error| Reply::error(400, error.to_string()))
}

struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Reply {
    fn json(status: u16, body: Value) -> Self {
        Self {
            status,
            content_type: "application/json",
            body: body.to_string().into_bytes(),
        }
    }

    fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(status, json!({ "error": message.into() }))
    }

    fn send(self, request: Request) {
        let mut response = Response::from_data(self.body).with_status_code(self.status);
        if let Ok(header) = Header::from_bytes("Content-Type", self.content_type) {
            response.add_header(header);
        }
        let _ = request.respond(response);
    }
}
