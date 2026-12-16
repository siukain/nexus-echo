use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Some(key) = pilot::realtime_voice::api_key(&root) else { eprintln!("Falta credencial OpenAI"); std::process::exit(1) };
    match pilot::realtime_voice::generate_styled(&key, "gpt-realtime-2.1", "cedar", "Esta es una prueba de audio de Nexus Echo.", "Lee exactamente el texto en español, sin añadir palabras.", 1.1, "Warm and clear, at a measured pace.").await {
        Ok(result) => { let path = root.join("tmp/nexus-echo/realtime-smoke.wav"); std::fs::write(&path, &result.wav).unwrap(); println!("Audio: {} bytes; transcripción: {}; archivo: {}", result.wav.len(), result.transcript, path.display()); }
        Err(error) => { eprintln!("Error: {error}"); std::process::exit(1); }
    }
}
