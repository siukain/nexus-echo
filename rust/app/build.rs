use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../web-client");
    let files = [
        "target/browser/copilot_web.js",
        "target/browser/copilot_web_bg.wasm",
        "host/copilot-audio-worklet.js",
        "target/browser/copilot_pcm.wasm",
    ]
    .map(|file| source.join(file));
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let initializer = if files.iter().all(|path| path.is_file()) {
        let bytes = files.map(|path| format!("include_bytes!({path:?}) as &[u8]"));
        format!("Some([{}])", bytes.join(", "))
    } else {
        "None".into()
    };
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("web_assets.rs");
    fs::write(
        output,
        format!("const BUNDLED: Option<[&[u8]; 4]> = {initializer};\n"),
    )
}
