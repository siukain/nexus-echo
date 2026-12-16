use anyhow::{Context, Result};
use hf_hub::api::sync::ApiBuilder;
use serde_json::{Map, Value};
use std::{env, fs, path::PathBuf};

pub struct Settings {
    saved: Map<String, Value>,
}

impl Settings {
    pub fn load() -> Result<Self> {
        let root = match env::var_os("COPILOT_ROOT") {
            Some(path) => PathBuf::from(path),
            None => {
                let cwd = env::current_dir()?;
                cwd.ancestors()
                    .find(|path| path.join("rust/voice-local/Cargo.toml").is_file())
                    .map_or(cwd.clone(), std::path::Path::to_path_buf)
            }
        };
        let path = root.join(".env.models");
        let saved = match fs::read(&path) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).context("Configuración de audio inválida")?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self { saved })
    }

    pub fn get(&self, key: &str, variable: &str, default: &str) -> String {
        self.saved
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| env::var(variable).ok())
            .unwrap_or_else(|| default.to_owned())
    }
}

pub fn model_cache() -> Option<PathBuf> {
    env::var_os("HF_HUB_CACHE").map(PathBuf::from).or_else(|| {
        env::var_os("HF_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cache").join("huggingface")))
            .map(|home| home.join("hub"))
    })
}

pub fn offline() -> bool {
    env::var("HF_HUB_OFFLINE").is_ok_and(|value| {
        matches!(
            value.to_ascii_uppercase().as_str(),
            "1" | "ON" | "YES" | "TRUE"
        )
    })
}

pub fn cached_model(repo: &str) -> Option<PathBuf> {
    let repo = model_cache()?.join(format!("models--{}", repo.replace('/', "--")));
    let revision = fs::read_to_string(repo.join("refs").join("main")).ok()?;
    let snapshot = repo.join("snapshots").join(revision.trim());
    snapshot.is_dir().then_some(snapshot)
}

pub fn fetch_model_file(repo: &str, file: &str) -> Result<PathBuf> {
    let repo = ApiBuilder::from_env()
        .with_token(None)
        .build()?
        .model(repo.to_owned());
    Ok(repo.get(file)?)
}
