use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const WASM_TARGET: &str = "wasm32-unknown-unknown";

fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;
    if status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{command:?} terminó con {status}"
    )))
}

fn build(cargo: &Path, manifest: &Path, target: &Path, worklet: bool) -> io::Result<PathBuf> {
    let mut command = Command::new(cargo);
    command
        .args(["build", "--release", "--locked", "--target", WASM_TARGET])
        .arg("--manifest-path")
        .arg(manifest)
        .arg("--target-dir")
        .arg(target);
    if worklet {
        command.arg("--no-default-features");
    }
    run(&mut command)?;
    Ok(target
        .join(WASM_TARGET)
        .join("release")
        .join("copilot_web.wasm"))
}

fn main() -> io::Result<()> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo = PathBuf::from(env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into()));
    let bindgen = env::var_os("WASM_BINDGEN").unwrap_or_else(|| "wasm-bindgen".into());
    let manifest = crate_dir.join("Cargo.toml");
    let target = crate_dir.join("target");
    let browser = target.join("browser");
    let version = Command::new(&bindgen).arg("--version").output()?;
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout).trim() != "wasm-bindgen 0.2.106"
    {
        return Err(io::Error::other("Se requiere wasm-bindgen-cli 0.2.106"));
    }

    let workspace = build(&cargo, &manifest, &target, false)?;
    let worklet = build(&cargo, &manifest, &target.join("worklet"), true)?;
    fs::create_dir_all(&browser)?;
    run(Command::new(bindgen)
        .arg(workspace)
        .args([
            "--target",
            "web",
            "--out-name",
            "copilot_web",
            "--no-typescript",
            "--out-dir",
        ])
        .arg(&browser))?;
    fs::copy(worklet, browser.join("copilot_pcm.wasm"))?;
    println!("{}", browser.display());
    Ok(())
}
