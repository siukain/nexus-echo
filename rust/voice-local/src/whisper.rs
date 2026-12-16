use anyhow::{Context, Result, bail};
use ct2rs::{ComputeType, Config, Device, Whisper, WhisperOptions};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

use crate::{
    config::{Settings, cached_model, fetch_model_file, offline},
    vad::{Silero, Speech},
};

pub struct Transcriber {
    model: Whisper,
    vad: Silero,
    language: String,
    _prepared_model: Option<TempDir>,
}

impl Transcriber {
    pub fn load(settings: &Settings) -> Result<Self> {
        let size = settings.get("whisperModel", "WHISPER_MODEL_SIZE", "small");
        let model_dir = resolve_model(&size)?;
        let prepared_model = prepare_model(&model_dir, &size)?;
        let path = prepared_model
            .as_ref()
            .map_or(model_dir.as_path(), TempDir::path);
        let device_name = settings.get("whisperDevice", "WHISPER_DEVICE", "cpu");
        let device = match device_name.as_str() {
            "cpu" => Device::CPU,
            "cuda" => Device::CUDA,
            "auto" if cfg!(feature = "cuda") && ct2rs::sys::get_device_count(Device::CUDA) > 0 => {
                Device::CUDA
            }
            "auto" => Device::CPU,
            _ => bail!("Dispositivo Whisper inválido: {device_name}"),
        };
        let default_compute = if device == Device::CPU {
            "int8"
        } else {
            "float16"
        };
        let compute_name = settings.get("whisperCompute", "WHISPER_COMPUTE_TYPE", default_compute);
        let compute_type = match compute_name.as_str() {
            "default" => ComputeType::DEFAULT,
            "auto" => ComputeType::AUTO,
            "float32" => ComputeType::FLOAT32,
            "int8" => ComputeType::INT8,
            "int8_float32" => ComputeType::INT8_FLOAT32,
            "int8_float16" => ComputeType::INT8_FLOAT16,
            "int8_bfloat16" => ComputeType::INT8_BFLOAT16,
            "int16" => ComputeType::INT16,
            "float16" => ComputeType::FLOAT16,
            "bfloat16" => ComputeType::BFLOAT16,
            _ => bail!("Precisión Whisper inválida: {compute_name}"),
        };
        let model = Whisper::new(
            path,
            Config {
                device,
                compute_type,
                ..Config::default()
            },
        )?;
        let language = settings.get("whisperLanguage", "WHISPER_LANGUAGE", "es");
        let vad = Silero::load().context("No se pudo iniciar Silero")?;
        Ok(Self {
            model,
            vad,
            language,
            _prepared_model: prepared_model,
        })
    }

    pub fn transcribe(&mut self, samples: &[f32]) -> Result<Value> {
        let speech = self.vad.speech(samples)?;
        if speech.audio.is_empty() {
            return Ok(json!({"transcript_segments": []}));
        }
        let options = WhisperOptions {
            beam_size: 1,
            ..Default::default()
        };
        let language = match self.language.as_str() {
            "" | "auto" => None,
            language => Some(language),
        };
        let segments: Vec<_> = self
            .model
            .generate(&speech.audio, language, true, &options)?
            .into_iter()
            .flat_map(|decoded| timestamped_segments(&decoded, &speech))
            .collect();
        Ok(json!({ "transcript_segments": segments }))
    }
}

fn timestamped_segments(mut decoded: &str, speech: &Speech) -> Vec<Value> {
    let duration = speech.audio.len() as f64 / 16_000.0;
    let mut segments = Vec::new();
    let mut start = 0.0;
    let mut text = String::new();
    while let Some((prefix, marker)) = decoded.split_once("<|") {
        let Some((tag, tail)) = marker.split_once("|>") else {
            break;
        };
        text.push_str(prefix);
        if let Ok(time) = tag.parse::<f64>()
            && (0.0..=30.0).contains(&time)
        {
            let end = time.min(duration);
            push_segment(&mut segments, speech, start, end, &text);
            start = end;
            text.clear();
        }
        decoded = tail;
    }
    text.push_str(decoded);
    push_segment(&mut segments, speech, start, duration, &text);
    segments
}

fn push_segment(segments: &mut Vec<Value>, speech: &Speech, start: f64, end: f64, text: &str) {
    let text = text.trim();
    if start < end && !text.is_empty() {
        segments.push(json!({
            "start": speech.original_time(start, false), "end": speech.original_time(end, true),
            "text": text, "speaker": null
        }));
    }
}

fn resolve_model(size: &str) -> Result<PathBuf> {
    let path = Path::new(size);
    if path.is_dir() {
        return Ok(path.to_path_buf());
    }
    let repo = match size {
        "large" | "large-v3" => "Systran/faster-whisper-large-v3".to_owned(),
        "turbo" | "large-v3-turbo" => "mobiuslabsgmbh/faster-whisper-large-v3-turbo".to_owned(),
        "distil-large-v2" => "Systran/faster-distil-whisper-large-v2".to_owned(),
        "distil-large-v3" => "Systran/faster-distil-whisper-large-v3".to_owned(),
        "distil-large-v3.5" => "distil-whisper/distil-large-v3.5-ct2".to_owned(),
        "distil-medium.en" => "Systran/faster-distil-whisper-medium.en".to_owned(),
        "distil-small.en" => "Systran/faster-distil-whisper-small.en".to_owned(),
        "tiny" | "tiny.en" | "base" | "base.en" | "small" | "small.en" | "medium" | "medium.en"
        | "large-v1" | "large-v2" => format!("Systran/faster-whisper-{size}"),
        id if id.contains('/') => id.to_owned(),
        _ => bail!("Modelo Whisper inválido: {size}"),
    };
    if let Some(path) = cached_model(&repo)
        .filter(|path| path.join("model.bin").is_file() && path.join("tokenizer.json").is_file())
    {
        return Ok(path);
    }
    if offline() {
        bail!("Modelo Whisper ausente de la caché: {repo}");
    }
    let config = fetch_model_file(&repo, "config.json")?;
    fetch_model_file(&repo, "tokenizer.json")?;
    fetch_model_file(&repo, "model.bin")?;
    if let Err(error) = fetch_model_file(&repo, "vocabulary.json") {
        fetch_model_file(&repo, "vocabulary.txt").context(error)?;
    }
    let _ = fetch_model_file(&repo, "preprocessor_config.json");
    Ok(config
        .parent()
        .context("El modelo Whisper no tiene carpeta")?
        .to_path_buf())
}

fn prepare_model(source: &Path, model: &str) -> Result<Option<TempDir>> {
    if source.join("preprocessor_config.json").is_file() {
        return Ok(None);
    }
    let config: Value = serde_json::from_slice(&fs::read(source.join("config.json"))?)?;
    let default_features = if matches!(model, "large" | "turbo")
        || model.contains("large-v3")
        || source.to_string_lossy().contains("large-v3")
    {
        128
    } else {
        80
    };
    let features = config
        .get("num_mel_bins")
        .and_then(Value::as_u64)
        .unwrap_or(default_features);
    let directory = tempfile::tempdir()?;
    for item in fs::read_dir(source)? {
        let item = item?;
        if !item.path().is_file() {
            continue;
        }
        let destination = directory.path().join(item.file_name());
        let path = fs::canonicalize(item.path())?;
        if fs::hard_link(&path, &destination).is_err() {
            fs::copy(&path, &destination)
                .with_context(|| format!("No se pudo preparar {}", path.display()))?;
        }
    }
    let preprocessor = json!({
        "chunk_length": 30, "feature_extractor_type": "WhisperFeatureExtractor",
        "feature_size": features, "hop_length": 160, "n_fft": 400, "n_samples": 480_000,
        "nb_max_frames": 3000, "padding_side": "right", "padding_value": 0.0,
        "processor_class": "WhisperProcessor", "return_attention_mask": false,
        "sampling_rate": 16_000
    });
    fs::write(
        directory.path().join("preprocessor_config.json"),
        preprocessor.to_string(),
    )?;
    Ok(Some(directory))
}
