//! Pure Codex event interpretation. JSON syntax errors remain with V8 at the boundary.
#![forbid(unsafe_code)]
use crate::js;
use serde_json::Value;

pub fn codex_event_text(input: Value) -> Result<Option<Value>, String> {
    if input.is_null() {
        return Err("TypeError: Cannot read properties of null (reading 'type')".into());
    }
    if js::is_undefined(&input) {
        return Err("TypeError: Cannot read properties of undefined (reading 'type')".into());
    }
    let kind = input.get("type").and_then(Value::as_str);
    if matches!(kind, Some("error" | "turn.failed")) {
        return Err(
            "Codex no pudo completar el análisis; revisa sesión o límites de ChatGPT.".into(),
        );
    }
    if kind == Some("item.completed") {
        let item = input.get("item");
        if item.and_then(|v| v.get("type")).and_then(Value::as_str) == Some("agent_message")
            && let Some(units) = item.and_then(|v| v.get("text")).and_then(js::string_units)
        {
            return Ok(Some(js::utf16_string(&units)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn accepts_only_agent_text() -> Result<(), String> {
        assert_eq!(codex_event_text(json!({"type":"turn.completed"}))?, None);
        assert_eq!(
            codex_event_text(
                json!({"type":"item.completed","item":{"type":"agent_message","text":"hola"}})
            )?,
            Some(json!("hola"))
        );
        Ok(())
    }
    #[test]
    fn failures_and_utf16() -> Result<(), String> {
        assert!(codex_event_text(Value::Null).is_err());
        assert!(codex_event_text(json!({"type":"turn.failed"})).is_err());
        let input = json!({"type":"item.completed","item":{"type":"agent_message","text":js::utf16_string(&[0xd800])}});
        assert_eq!(
            codex_event_text(input)?.as_ref().and_then(js::string_units),
            Some(vec![0xd800])
        );
        Ok(())
    }
}
