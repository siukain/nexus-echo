#[path = "../../copilot-advice-policy-rs/src/port.rs"]
pub mod advice_policy;
#[path = "../../meeting-agenda-context-rs/src/port.rs"]
pub mod agenda_context;
pub mod codex;
#[path = "../../copilot-companion-rs/src/port.rs"]
pub mod companion;
#[path = "../../copilot-live-rs/src/port.rs"]
pub mod live_payload;
pub mod openai;
pub mod realtime_voice;
pub mod native_transcription;
pub mod reviews;
pub mod store;

#[allow(dead_code)]
#[path = "../../copilot-store-data-rs/src/js.rs"]
mod js;
#[path = "../../copilot-openai-protocol-rs/src/port.rs"]
mod openai_policy;
#[path = "../../copilot-transport-policy-rs/src/port.rs"]
pub mod transport_policy;
#[allow(dead_code)]
#[path = "../../copilot-store-data-rs/src/utf16.rs"]
mod utf16;
pub mod vault;
