#![forbid(unsafe_code)]
use crate::js;
use serde_json::{Value, json};
pub fn loopback_address(address: Vec<u16>) -> Result<bool, String> {
    Ok(["127.0.0.1", "::1", "::ffff:127.0.0.1"]
        .iter()
        .any(|s| s.encode_utf16().eq(address.iter().copied())))
}
pub fn origin_facts_allowed(
    host_matches: bool,
    is_get: bool,
    origin_present: bool,
    origin_matches: bool,
) -> Result<bool, String> {
    Ok(host_matches
        && if is_get {
            !origin_present || origin_matches
        } else {
            origin_matches
        })
}
fn finite(v: &Value) -> Option<f64> {
    if v.is_number() {
        v.as_f64().filter(|n| n.is_finite())
    } else if v.get("$num").is_some() {
        js::as_number(v).filter(|n| n.is_finite())
    } else {
        None
    }
}
pub fn final_transcript_valid(
    path: Value,
    item_id: Value,
    text: Value,
    capture_start: Value,
    capture_end: Value,
    transcript_available: Value,
) -> Result<bool, String> {
    let path = js::string_units(&path).ok_or("TypeError: path.endsWith is not a function")?;
    let suffix = "/final".encode_utf16().collect::<Vec<_>>();
    let Some(item) = js::string_units(&item_id) else {
        return Ok(false);
    };
    let Some(text) = js::string_units(&text) else {
        return Ok(false);
    };
    Ok(path.ends_with(&suffix)
        && item.len() <= 150
        && text.len() <= 16000
        && match (
            finite(&capture_start),
            finite(&capture_end),
            finite(&transcript_available),
        ) {
            (Some(start), Some(end), Some(_)) => end >= start,
            _ => false,
        })
}
pub fn make_transcription_session() -> Result<Value, String> {
    Ok(
        json!({"type":"transcription","audio":{"input":{"format":{"type":"audio/pcm","rate":24000},"transcription":{"model":"gpt-live-transcribe","delay":"minimal"},"turn_detection":null}}}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origin_security() -> Result<(), String> {
        assert!(loopback_address("::1".encode_utf16().collect())?);
        assert!(!loopback_address("localhost".encode_utf16().collect())?);
        assert!(origin_facts_allowed(true, true, false, false)?);
        assert!(!origin_facts_allowed(true, false, false, false)?);
        Ok(())
    }
    #[test]
    fn final_numbers() -> Result<(), String> {
        let p = json!("/final");
        assert!(!final_transcript_valid(
            p,
            json!("x"),
            json!("texto"),
            json!(false),
            json!(1),
            json!(1)
        )?);
        assert_eq!(make_transcription_session()?["type"], "transcription");
        Ok(())
    }
}
