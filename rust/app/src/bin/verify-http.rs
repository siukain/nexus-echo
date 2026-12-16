use std::{env, fs, io, path::PathBuf, process::Command};

fn main() -> io::Result<()> {
    if env::args().skip(1).eq(["login", "status"]) {
        println!("Logged in using ChatGPT");
        return Ok(());
    }
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).canonicalize()?;
    let report = root.join("rust/app-cases/replay-report.md");
    let previous_report = match fs::read(&report) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let result = verify(&root);
    let restore = match previous_report {
        Some(bytes) => fs::write(report, bytes),
        None => match fs::remove_file(report) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        },
    };
    result.and(restore)
}

fn verify(root: &std::path::Path) -> io::Result<()> {
    let verifier = env::current_exe()?;
    let binary = verifier.with_file_name(if cfg!(windows) { "pilot.exe" } else { "pilot" });
    let tool = env::var_os("RUST_ANYTHING_BIN").unwrap_or_else(|| "rust-anything".into());
    let fixture = tempfile::tempdir()?;
    let agendas = fixture.path().join("Pautas");
    fs::create_dir(&agendas)?;
    fs::write(agendas.join("pauta-fixture.md"), "Agenda de prueba")?;
    fs::write(agendas.join("omit.tmp"), "No es una pauta")?;
    for build in [None, Some(&binary)] {
        let mut replay = Command::new(&tool);
        replay
            .current_dir(root)
            .args(["app", "replay", "."])
            .env("COPILOT_ROOT", fixture.path())
            .env("COPILOT_HOST", "127.0.0.1")
            .env("COPILOT_BRAIN", "cli")
            .env("COPILOT_TRANSCRIPTION", "whisper")
            .env("COPILOT_WASM_UI", "0")
            .env("COPILOT_CODEX_BIN", &verifier)
            .env("COPILOT_CHUNK_MS", "2500")
            .env("COPILOT_MODE", "cierre")
            .env("OPENAI_API_KEY", "")
            .env("OPENROUTER_API_KEY", "")
            .env("DIARIZE_URL", "http://127.0.0.1:0")
            .env("OLLAMA_BASE_URL", "http://127.0.0.1:0")
            .env_remove("COPILOT_PORT");
        if let Some(build) = build {
            replay.arg("--build").arg(build);
        }
        if !replay.status()?.success() {
            return Err(io::Error::other(
                "Falló la reproducción de los contratos HTTP",
            ));
        }
    }
    Ok(())
}
