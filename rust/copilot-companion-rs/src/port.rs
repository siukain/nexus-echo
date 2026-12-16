//! Exact companion contracts. Strings stay in UTF-16 across the public binding.
#![forbid(unsafe_code)]
use crate::js;
use serde_json::{Map, Value, json};

fn space(c: u16) -> bool {
    matches!(c, 0x0009..=0x000d | 0x0020 | 0x00a0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}
fn trim(mut s: &[u16]) -> &[u16] {
    while s.first().is_some_and(|c| space(*c)) {
        s = &s[1..];
    }
    while s.last().is_some_and(|c| space(*c)) {
        s = &s[..s.len() - 1];
    }
    s
}
fn short(s: &[u16], max: usize) -> Vec<u16> {
    let s = trim(s);
    s[..s.len().min(max)].to_vec()
}
// Only quoted tokens need adapting: serde_json validates the JSON grammar. Keeping every
// value string as code units preserves JS JSON.parse's acceptance of unpaired surrogates.
struct Token {
    start: usize,
    end: usize,
    units: Vec<u16>,
    key: bool,
}
fn quoted(s: &[u16], pos: &mut usize) -> Option<Vec<u16>> {
    *pos += 1;
    let mut out = Vec::new();
    while *pos < s.len() {
        let c = s[*pos];
        *pos += 1;
        match c {
            34 => return Some(out),
            0..=31 => return None,
            92 => {
                let e = *s.get(*pos)?;
                *pos += 1;
                out.push(match e {
                    34 | 47 | 92 => e,
                    98 => 8,
                    102 => 12,
                    110 => 10,
                    114 => 13,
                    116 => 9,
                    117 => {
                        let mut n = 0u16;
                        for _ in 0..4 {
                            let d = *s.get(*pos)?;
                            *pos += 1;
                            n = n * 16
                                + match d {
                                    48..=57 => d - 48,
                                    65..=70 => d - 55,
                                    97..=102 => d - 87,
                                    _ => return None,
                                };
                        }
                        n
                    }
                    _ => return None,
                });
            }
            _ => out.push(c),
        }
    }
    None
}
fn object(text: &[u16]) -> Option<(Map<String, Value>, String)> {
    let mut s = trim(text);
    if s.starts_with(&[96, 96, 96]) {
        s = &s[3..];
        if s.len() >= 4
            && s[..4]
                .iter()
                .zip([106u16, 115, 111, 110])
                .all(|(a, b)| *a == b || *a == b - 32)
        {
            s = &s[4..];
        }
        while s.first().is_some_and(|c| space(*c)) {
            s = &s[1..];
        }
    }
    if s.ends_with(&[96, 96, 96]) {
        s = &s[..s.len() - 3];
        while s.last().is_some_and(|c| space(*c)) {
            s = &s[..s.len() - 1];
        }
    }
    let mut tokens = Vec::new();
    let mut pos = 0;
    while pos < s.len() {
        if s[pos] != 34 {
            pos += 1;
            continue;
        }
        let start = pos;
        let units = quoted(s, &mut pos)?;
        let mut next = pos;
        while s.get(next).is_some_and(|c| matches!(*c, 9 | 10 | 13 | 32)) {
            next += 1;
        }
        tokens.push(Token {
            start,
            end: pos,
            units,
            key: s.get(next) == Some(&58),
        });
    }
    let mut marker = String::from("\0copilot");
    while tokens
        .iter()
        .any(|t| t.key && t.units == marker.encode_utf16().collect::<Vec<_>>())
    {
        marker.push('_');
    }
    let mut encoded = String::new();
    let mut done = 0;
    for t in tokens {
        encoded.push_str(&String::from_utf16(&s[done..t.start]).ok()?);
        let replacement = if t.key {
            {
                let key = String::from_utf16_lossy(&t.units);
                // These names are ordinary properties to JSON.parse, but serde's
                // arbitrary-precision Value visitor treats them as private tags.
                Value::String(if key.starts_with("$serde_json::private::") {
                    format!("\u{1}{key}")
                } else {
                    key
                })
            }
        } else {
            json!({marker.clone():t.units})
        };
        encoded.push_str(&serde_json::to_string(&replacement).ok()?);
        done = t.end;
    }
    encoded.push_str(&String::from_utf16(&s[done..]).ok()?);
    let mut de = serde_json::Deserializer::from_str(&encoded);
    de.disable_recursion_limit();
    let value: Value = serde::Deserialize::deserialize(&mut de).ok()?;
    de.end().ok()?;
    if s.first() != Some(&123) {
        return None;
    }
    match value {
        Value::Object(o) => Some((o, marker)),
        _ => None,
    }
}
fn text_units(v: Option<&Value>, marker: &str) -> Option<Vec<u16>> {
    let o = v?.as_object()?;
    if o.len() != 1 {
        return None;
    }
    o.get(marker)?
        .as_array()?
        .iter()
        .map(|v| v.as_u64().and_then(|n| u16::try_from(n).ok()))
        .collect()
}
fn field(o: &Map<String, Value>, name: &str, marker: &str, max: usize) -> Vec<u16> {
    // Matches the original shortText: non-string fields become an empty string.
    match text_units(o.get(name), marker) {
        Some(v) => short(&v, max),
        None => Vec::new(),
    }
}
fn list(v: Option<&Value>, marker: &str) -> Value {
    let mut result: Vec<Vec<u16>> = Vec::new();
    if let Some(a) = v.and_then(Value::as_array) {
        for value in a {
            if let Some(s) = text_units(Some(value), marker) {
                let s = short(&s, 400);
                if !s.is_empty() && !result.contains(&s) {
                    result.push(s);
                    if result.len() == 12 {
                        break;
                    }
                }
            }
        }
    }
    Value::Array(result.iter().map(|s| js::utf16_string(s)).collect())
}
fn spoken(s: &[u16]) -> Vec<u16> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut pos = 0;
    let mut count = 0;
    loop {
        if pos == s.len() || space(s[pos]) {
            if count > 0 {
                result.push(32);
            }
            result.extend_from_slice(&s[start..pos]);
            count += 1;
            if count == 15 || pos == s.len() {
                break;
            }
            while pos < s.len() && space(s[pos]) {
                pos += 1;
            }
            start = pos;
        } else {
            pos += 1;
        }
    }
    result
}
fn card(fields: [&[u16]; 4], critical: bool, say: &[u16]) -> Value {
    let [focus, question, objection, warning] = fields;
    json!({"focus":js::utf16_string(focus),"question":js::utf16_string(question),"objection":js::utf16_string(objection),"warning":js::utf16_string(warning),"critical":critical,"say":js::utf16_string(say)})
}
pub fn empty_memory() -> Result<Value, String> {
    Ok(
        json!({"summary":"","needs":[],"objections":[],"agreements":[],"nextSteps":[],"unknowns":[]}),
    )
}
pub fn parse_support(text: Vec<u16>) -> Result<Option<Value>, String> {
    let t = trim(&text);
    if t.is_empty() || t.iter().all(|c| space(*c) || *c == 45 || *c == 0x2014) {
        return Ok(None);
    }
    let Some((o, marker)) = object(&text) else {
        if matches!(t.first(), Some(123 | 91)) || t.starts_with(&[96, 96, 96]) {
            return Ok(None);
        }
        return Ok(Some(card([&short(&text, 400), &[], &[], &[]], false, &[])));
    };
    let fields =
        ["focus", "question", "objection", "warning"].map(|key| field(&o, key, &marker, 400));
    if fields.iter().all(Vec::is_empty) {
        return Ok(None);
    }
    let critical = o.get("critical") == Some(&Value::Bool(true)) && !fields[3].is_empty();
    let say = spoken(&field(&o, "say", &marker, 180));
    Ok(Some(card(
        fields.each_ref().map(Vec::as_slice),
        critical,
        &say,
    )))
}

pub fn parse_analysis(text: Vec<u16>) -> Result<Option<Value>, String> {
    let Some((o, marker)) = object(&text) else {
        return Ok(None);
    };
    let Some(memory) = o.get("memory").and_then(Value::as_object) else {
        return Ok(None);
    };
    if text_units(memory.get("summary"), &marker).is_none()
        || ["needs", "objections", "agreements", "nextSteps", "unknowns"]
            .iter()
            .any(|k| !memory.get(*k).is_some_and(Value::is_array))
    {
        return Ok(None);
    }
    Ok(Some(
        json!({"memory":{"summary":js::utf16_string(&field(memory,"summary",&marker,1800)),
      "needs":list(memory.get("needs"),&marker),"objections":list(memory.get("objections"),&marker),
      "agreements":list(memory.get("agreements"),&marker),"nextSteps":list(memory.get("nextSteps"),&marker),"unknowns":list(memory.get("unknowns"),&marker)},
      "insight":js::utf16_string(&field(&o,"insight",&marker,700))}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::utf16::units as u;
    fn support(s: &str) -> Result<Value, String> {
        parse_support(u(s))?.ok_or("Missing expected card".into())
    }
    #[test]
    fn json_lone_surrogates_and_markers() -> Result<(), String> {
        let value = support(r#"{"focus":"\ud800","warning":"riesgo","critical":true}"#)?;
        assert!(value.is_object());
        assert_eq!(js::string_units(&value["focus"]), Some(vec![0xd800]));
        assert_eq!(parse_support(u(r#"{"focus":{"$utf16":[65]}}"#))?, None);
        assert_eq!(
            support(r#"{"$serde_json::private::Number":"1","focus":"valid"}"#)?["focus"],
            "valid"
        );
        Ok(())
    }
    #[test]
    fn utf16_boundary_and_ecma_spaces() -> Result<(), String> {
        let mut units = vec![120; 399];
        units.extend([0xd83d, 0xde00]);
        let value = parse_support(units)?.ok_or("Missing truncated card")?;
        assert_eq!(
            js::string_units(&value["focus"]).and_then(|s| s.last().copied()),
            Some(0xd83d)
        );
        assert_eq!(short(&[0xfeff, 65, 0xfeff], 400), vec![65]);
        assert_eq!(short(&[0x85], 400), vec![0x85]);
        Ok(())
    }
    #[test]
    fn critical_and_voice_limits() -> Result<(), String> {
        assert_eq!(
            support(r#"{"focus":"precio","critical":true}"#)?["critical"],
            false
        );
        assert_eq!(spoken(&u("uno  dos ")), u("uno dos "));
        let expected = std::iter::repeat_n("palabra", 15)
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(spoken(&u(&"palabra ".repeat(25))), u(&expected));
        Ok(())
    }
    #[test]
    fn malformed_memory_is_not_empty_memory() -> Result<(), String> {
        assert_eq!(parse_analysis(u(r#"{"memory":{"summary":"hola"}}"#))?, None);
        assert_eq!(empty_memory()?["agreements"], json!([]));
        Ok(())
    }
}
