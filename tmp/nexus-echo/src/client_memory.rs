//! Local subprocess bridge; payload travels through stdin, never command-line arguments.
use serde_json::{json, Value};
use std::{io::Write, process::{Command, Stdio}};

pub fn run(action: &str, call: Option<&str>, client: Option<&str>) -> Result<Value, String> {
    send(json!({"action":action, "callId":call, "clientId":client, "name":client}))
}
pub fn save(call: &str, evidence: &str, text: &str) -> Result<Value, String> {
    send(json!({"action":"save", "callId":call, "evidence":evidence, "text":text}))
}
pub fn edit(action: &str, call: &str, id: Option<&str>, text: Option<&str>) -> Result<Value, String> {
    send(json!({"action":action, "callId":call, "id":id, "text":text}))
}
pub fn integration(provider: &str, file: Option<std::path::PathBuf>) -> Result<Value, String> {
    send(json!({"action":"integrations", "provider":provider, "file":file, "profile":crate::pilot_profile()}))
}

fn send(mut input: Value) -> Result<Value, String> {
    let root = crate::notice_root();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let script = crate::package_dir()
        .map(|dir| if cfg!(target_os = "macos") { dir.join("../Resources") } else { dir })
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .join("client_memory_cli.mjs");
    #[cfg(target_os = "macos")]
    let mut command = Command::new(node_runtime());
    #[cfg(not(target_os = "macos"))]
    let mut command = Command::new("node");
    command.arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    let mut child = command.spawn().map_err(|e| crate::ui_format!("No se pudo iniciar Node local: {e}","Could not start local Node.js: {e}"))?;
    input["db"] = json!(root.join("client-memory.sqlite"));
    child.stdin.take().ok_or(crate::i18n::text("Entrada local no disponible"))?.write_all(input.to_string().as_bytes()).map_err(|e|e.to_string())?;
    let output = child.wait_with_output().map_err(|e|e.to_string())?;
    if !output.status.success() {return Err(crate::ui_format!("Memoria local: {}","Local memory: {}", String::from_utf8_lossy(&output.stderr)))}
    serde_json::from_slice(&output.stdout).map_err(|e|e.to_string())
}


// Finder does not load nvm. Prefer the user's Node 24 installation when
// the system-wide binary predates node:sqlite.
#[cfg(target_os = "macos")]
fn node_runtime() -> &'static std::path::Path {
    use std::path::PathBuf;
    static NODE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    NODE.get_or_init(|| {
        let candidates = std::env::home_dir()
            .and_then(|h| std::fs::read_dir(h.join(".nvm/versions/node")).ok());
        candidates.into_iter().flatten().flatten().filter_map(|entry| {
            let version = entry.file_name().to_str()?.strip_prefix("v24.")?.split('.')
                .map(str::parse::<u32>).collect::<Result<Vec<_>,_>>().ok()?;
            let path = entry.path().join("bin/node");
            (version.len()==2 && path.is_file()).then_some((version,path))
        }).max().map(|(_,path)|path).unwrap_or_else(||"node".into())
    })
}

pub fn create_approved_note(provider:&str,target:Value,body:String)->Result<Value,String>{
    send(json!({"action":"integrations","provider":provider,"profile":crate::pilot_profile(),
        "publish":true,"approved":true,"target":target,"body":body}))
}
