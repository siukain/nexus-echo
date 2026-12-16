use axum::{extract::{Request, State}, http::{header, Method, StatusCode}, response::{IntoResponse, Response}, Json};
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}, process::Stdio};
use crate::{app_root, local_peer, Server};

pub fn directory() -> PathBuf { app_root().join("data").join("codex-notices") }

pub fn start_worker() -> Option<tokio::process::Child> {
    let Ok(current) = std::env::current_exe() else { return None };
    let executable = if cfg!(windows) { "codex-notices.exe" } else { "codex-notices" };
    let installed = directory().join("bin").join(executable);
    let binary = if installed.is_file() { installed } else { current.with_file_name(executable) };
    if !binary.is_file() { eprintln!("Avisos Codex: falta compilar codex-notices"); return None; }
    let mut child = tokio::process::Command::new(binary);
    child.arg("watch").arg(directory()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)] { child.creation_flags(0x08000000); }
    match child.spawn() { Ok(process) => Some(process), Err(err) => { eprintln!("Avisos Codex: no se pudo iniciar el procesador: {err}"); None } }
}

fn entries(path: &Path, pending: bool) -> Vec<Value> {
    let mut files: Vec<_> = fs::read_dir(path).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|v| v == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_unstable_by(|a,b| b.0.cmp(&a.0));
    files.into_iter().take(30).filter_map(|(_, path)| {
        let id = path.file_stem()?.to_str()?.to_owned();
        let retry_path = path.with_extension("retry");
        let bytes = fs::read(path).ok()?;
        if bytes.len() > 128_000 { return None; }
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        let retry: Option<Value> = fs::read(retry_path).ok().and_then(|data| serde_json::from_slice(&data).ok());
        Some(if pending { json!({"id":id,"event":value,"pending":true,"retry":retry}) } else { json!({"id":id,"event":value.get("event"),"summary":value.get("summary"),"provider":value.get("provider"),"model":value.get("model"),"error":value.get("error"),"pending":false}) })
    }).collect()
}

fn clear_processed(root: &Path) -> usize {
    let mut deleted = 0;
    for entry in fs::read_dir(root.join("notices")).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|v| v == "json") && path.file_stem().and_then(|v| v.to_str()).is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()) && fs::remove_file(path).is_ok() { deleted += 1; }
    }
    deleted
}

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    if !local_peer(&req) || !crate::audio_health::same_origin(server.public_host(), server.scheme, req.method(), req.headers()) { return StatusCode::FORBIDDEN.into_response(); }
    let root = directory();
    if req.method() == Method::POST {
        return ([(header::CACHE_CONTROL, "no-store")], Json(json!({"deleted":clear_processed(&root)}))).into_response();
    }
    let mut items = entries(&root.join("pending"), true);
    items.extend(entries(&root.join("notices"), false));
    ([(header::CACHE_CONTROL, "no-store")], Json(json!({"items":items}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clearing_processed_notices_preserves_pending_and_unrelated_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("pending")).unwrap();
        fs::create_dir_all(root.join("notices")).unwrap();
        let name = format!("{}.json", uuid::Uuid::new_v4());
        fs::write(root.join("pending").join(&name), b"{}").unwrap();
        fs::write(root.join("notices").join(&name), b"{}").unwrap();
        fs::write(root.join("notices/other.json"), b"{}").unwrap();
        assert_eq!(clear_processed(root), 1);
        assert!(root.join("pending").join(name).exists());
        assert!(root.join("notices/other.json").exists());
    }
}
