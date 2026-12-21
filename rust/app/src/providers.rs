use crate::{
    settings,
    speech::{service_url, setting},
};
use serde_json::{Value, json};
use std::{
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub const BRAINS: [&str; 5] = ["codex", "openai", "openrouter", "cli", "ollama"];

pub static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .build()
        .expect("HTTP client")
});

pub fn config(key: &str, default: &str) -> String {
    settings::runtime_model(key)
        .map(str::to_owned)
        .or_else(|| setting(key))
        .unwrap_or_else(|| default.into())
}

pub fn model(brain: &str, deep: bool) -> String {
    let (key, fallback) = match brain {
        "openai" => ("COPILOT_OPENAI_MODEL", "gpt-6.1-terra"),
        "codex" => (
            "COPILOT_CODEX_MODEL",
            "predeterminado de Codex (no verificado)",
        ),
        "cli" if deep => ("COPILOT_DEEP_MODEL", "claude-sonnet-5"),
        "cli" => ("COPILOT_MODEL", "claude-haiku-4-5"),
        "ollama" => ("COPILOT_OLLAMA_MODEL", "qwen2.5:7b"),
        _ => ("COPILOT_OR_MODEL", "google/gemini-3.5-flash"),
    };
    let base = config(key, fallback);
    if !deep || brain == "cli" {
        return base;
    }
    config(&key.replace("_MODEL", "_DEEP_MODEL"), &base)
}

pub fn provider_label(brain: &str) -> String {
    match brain {
        "openai" => format!(
            "OpenAI API ({}); facturación por tokens; sin fallback",
            model(brain, true)
        ),
        "codex" => "Codex / sesión ChatGPT; consume límites; sin fallback".into(),
        _ => format!("{brain}; proveedor seleccionado; sin fallback"),
    }
}

pub async fn reachable(base: &str, path: &str, timeout: u64, require_ok: bool) -> bool {
    HTTP.get(format!("{base}{path}"))
        .timeout(Duration::from_millis(timeout))
        .send()
        .await
        .is_ok_and(|response| !require_ok || response.status().is_success())
}

pub async fn ollama_available() -> bool {
    reachable(
        &service_url("OLLAMA_BASE_URL", "http://localhost:11434"),
        "/api/tags",
        2000,
        true,
    )
    .await
}

pub async fn ready(brain: &str) -> bool {
    match brain {
        "openai" => settings::active_openai_key().is_some() && !model(brain, false).is_empty(),
        "codex" => pilot::codex::chatgpt_status().await,
        "cli" => true,
        "ollama" => ollama_available().await,
        _ => settings::active_provider_key("openrouter").is_some(),
    }
}

pub async fn run(
    brain: &str,
    prompt: &str,
    instructions: &str,
    deep: bool,
    cancel: &AtomicBool,
    on_first: impl FnOnce() + Send,
) -> Result<(String, Value), String> {
    let started = super::calls::millis();
    let mut active_model = model(brain, deep);
    let mut usage = None;
    let task = async {
        match brain {
            "openai" => {
                let key = settings::active_openai_key().unwrap_or_default().to_owned();
                let client =
                    pilot::openai::OpenAi::new(key, model(brain, false), model(brain, true))
                        .map_err(|_| "No se pudo iniciar OpenAI API")?;
                let mut callback = Some(on_first);
                let mut delta = |_: &str, _: &str| {
                    if let Some(callback) = callback.take() {
                        callback();
                    }
                };
                let answer = client
                    .run(
                        prompt,
                        instructions,
                        deep,
                        (!deep).then_some(&mut delta as pilot::openai::DeltaHandler<'_>),
                        Some(cancel),
                    )
                    .await?;
                active_model = answer.model;
                usage = Some((answer.input_tokens, answer.output_tokens));
                Ok(answer.text)
            }
            "codex" => {
                let model =
                    (!active_model.starts_with("predeterminado")).then_some(active_model.as_str());
                let timeout = deep.then(|| {
                    config("COPILOT_REVIEW_TIMEOUT_MS", "180000")
                        .parse()
                        .unwrap_or(180000)
                });
                pilot::codex::run(prompt, instructions, model, timeout, Some(cancel)).await
            }
            "cli" => claude(prompt, instructions, &active_model).await,
            _ => completion(brain, prompt, instructions, &active_model).await,
        }
    };
    let answer = tokio::select! {
        result = task => result,
        () = async { while !cancel.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(25)).await; } } => Err("Análisis cancelado".into())
    }?;
    let now = super::calls::millis();
    let mut metadata =
        json!({"provider":brain,"model":active_model,"completedAt":now,"responseMs":now-started});
    if let Some((input, output)) = usage {
        metadata["inputTokens"] = input.into();
        metadata["outputTokens"] = output.into();
    }
    Ok((answer, metadata))
}

async fn completion(
    brain: &str,
    prompt: &str,
    instructions: &str,
    model: &str,
) -> Result<String, String> {
    let (base, key, tokens) = if brain == "ollama" {
        (
            format!(
                "{}/v1",
                service_url("OLLAMA_BASE_URL", "http://localhost:11434")
            ),
            "ollama".to_string(),
            700,
        )
    } else {
        let key = settings::active_provider_key("openrouter")
            .ok_or("OPENROUTER_API_KEY no está definida (rama openrouter)")?;
        ("https://openrouter.ai/api/v1".into(), key, 1024)
    };
    let request = json!({"model":model,"max_tokens":tokens,"messages":[{"role":"system","content":instructions},{"role":"user","content":prompt}]});
    let response = HTTP
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .json(&request)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| format!("{brain}: la solicitud no se completó"))?;
    if !response.status().is_success() {
        return Err(format!("{brain}: HTTP {}", response.status().as_u16()));
    }
    let response: Value = response
        .json()
        .await
        .map_err(|_| format!("{brain}: respuesta inválida"))?;
    Ok(response["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .into())
}

fn claude_binary() -> std::path::PathBuf {
    use std::{env, fs, path::PathBuf};
    if let Some(bin) = env::var_os("COPILOT_CLAUDE_BIN").filter(|value| !value.is_empty()) {
        return bin.into();
    }
    let list = |path: PathBuf| {
        let mut entries: Vec<_> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        entries
    };
    let versions = |path| {
        list(path)
            .into_iter()
            .rev()
            .map(|dir| dir.join("claude.exe"))
            .find(|file| file.is_file())
    };
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        for package in list(PathBuf::from(local).join("Packages")) {
            if package
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("Claude_"))
                && let Some(bin) = versions(package.join("LocalCache/Roaming/Claude/claude-code"))
            {
                return bin;
            }
        }
    }
    if let Some(roaming) = env::var_os("APPDATA")
        && let Some(bin) = versions(PathBuf::from(roaming).join("Claude/claude-code"))
    {
        return bin;
    }
    "claude".into()
}

async fn claude(prompt: &str, instructions: &str, model: &str) -> Result<String, String> {
    let mut command = tokio::process::Command::new(claude_binary());
    command
        .current_dir(crate::app_root())
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .args([
            "--print",
            "--output-format",
            "stream-json",
            "--verbose",
            "--model",
            model,
            "--safe-mode",
        ]);
    if !instructions.is_empty() {
        command.args(["--append-system-prompt", instructions]);
    }
    let output = tokio::time::timeout(Duration::from_secs(45), command.arg(prompt).output())
        .await
        .map_err(|_| "Análisis cancelado o fuera de tiempo")?
        .map_err(|_| "No se pudo iniciar Claude CLI")?;
    let text: String = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value["type"] == "assistant")
        .flat_map(|value| {
            value["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter(|block| block["type"] == "text")
        .filter_map(|value| value["text"].as_str().map(str::to_owned))
        .collect();
    if !output.status.success() && text.is_empty() {
        return Err("Claude CLI no completó la respuesta".into());
    }
    Ok(text)
}
