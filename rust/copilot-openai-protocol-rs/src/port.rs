//! Responses request policy and sanitized status mapping; never performs network I/O.
#![forbid(unsafe_code)]
use crate::js;
use serde_json::{Map, Value, json};

pub fn open_ai_parameters(
    model: Vec<u16>,
    deep_model: Vec<u16>,
    prompt: Vec<u16>,
    instructions: Vec<u16>,
    requested_effort: Vec<u16>,
    deep: bool,
) -> Result<Value, String> {
    let active = if deep { deep_model } else { model };
    let requested = String::from_utf16(&requested_effort);
    let effort = match requested.as_deref() {
        Ok(v @ ("none" | "low" | "medium" | "high")) => v,
        _ => {
            if deep {
                "low"
            } else {
                "none"
            }
        }
    };
    let mut parameters = Map::new();
    parameters.insert("model".into(), js::utf16_string(&active));
    parameters.insert("instructions".into(), js::utf16_string(&instructions));
    if active.starts_with(&[103, 112, 116, 45]) && matches!(active.get(4), Some(53 | 54)) {
        parameters.insert("reasoning".into(), json!({"effort":effort}));
    }
    parameters.insert("input".into(), js::utf16_string(&prompt));
    parameters.insert("store".into(), Value::Bool(false));
    parameters.insert(
        "max_output_tokens".into(),
        json!(if deep { 6000 } else { 650 }),
    );
    Ok(Value::Object(parameters))
}
pub fn open_ai_error_message(status: Option<f64>) -> Result<String, String> {
    Ok(if status == Some(401.0) {
        "OpenAI API: clave inválida."
    } else if status == Some(429.0) {
        "OpenAI API: límite o saldo insuficiente."
    } else {
        "OpenAI API no completó la respuesta. No se cambió de proveedor."
    }
    .into())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::utf16::units as u;
    #[test]
    fn request_policy() -> Result<(), String> {
        let value = open_ai_parameters(
            u("gpt-6.1-terra"),
            u("deep"),
            vec![0xd800],
            u("instrucciones"),
            u("invalid"),
            false,
        )?;
        assert_eq!(value["reasoning"]["effort"], "none");
        assert_eq!(value["max_output_tokens"], 650);
        assert_eq!(value["store"], false);
        assert_eq!(js::string_units(&value["input"]), Some(vec![0xd800]));
        Ok(())
    }
    #[test]
    fn errors_do_not_expose_diagnostics() -> Result<(), String> {
        assert_eq!(
            open_ai_error_message(Some(401.0))?,
            "OpenAI API: clave inválida."
        );
        assert_eq!(
            open_ai_error_message(Some(429.0))?,
            "OpenAI API: límite o saldo insuficiente."
        );
        assert_eq!(
            open_ai_error_message(None)?,
            open_ai_error_message(Some(f64::NAN))?
        );
        Ok(())
    }
}
