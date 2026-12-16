mod audio;
#[cfg(feature = "workspace")]
mod live_lab;
#[cfg(feature = "workspace")]
mod microphone;
#[cfg(feature = "workspace")]
mod realtime;
#[cfg(feature = "workspace")]
mod recording;
#[cfg(feature = "workspace")]
mod theme;
#[cfg(not(feature = "workspace"))]
mod worklet;

#[cfg(feature = "workspace")]
use wasm_bindgen::prelude::*;

#[cfg(feature = "workspace")]
#[wasm_bindgen]
pub fn install_workspace() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsError::new("No se encontró la ventana"))?;
    theme::install(&window)?;
    microphone::install(&window)?;
    live_lab::install(&window)?;
    recording::install(&window)?;
    Ok(())
}
