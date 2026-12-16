//! Explicit synthetic-audio smoke test, never reads a microphone or meeting.
use std::path::PathBuf;
#[tokio::main]
async fn main() {
    let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Some(key)=pilot::realtime_voice::api_key(&root) else {eprintln!("Falta credencial OpenAI");std::process::exit(1)};
    let pcm=std::fs::read(root.join("tmp/nexus-echo/realtime-smoke.pcm")).expect("Audio sintético no disponible");
    match pilot::native_transcription::Session::connect(&key,&["es"]).await {
        Ok(mut session)=>match session.transcribe(&pcm).await {Ok(text)=>println!("Transcripción sintética: {text}"),Err(e)=>{eprintln!("{e}");std::process::exit(1)}},
        Err(e)=>{eprintln!("{e}");std::process::exit(1)}
    }
}
