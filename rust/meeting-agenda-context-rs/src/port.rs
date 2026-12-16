#![forbid(unsafe_code)]
use crate::{js, utf16::units as u};
use serde_json::Value;
fn truth(v: &Value) -> bool {
    !v.is_null()
        && !js::is_undefined(v)
        && v != &Value::Bool(false)
        && js::as_number(v).is_none_or(|n| n != 0.0 && !n.is_nan())
        && js::string_units(v).is_none_or(|s| !s.is_empty())
}
fn text(v: Option<&Value>) -> Result<Vec<u16>, String> {
    let Some(v) = v else {
        return Ok(u("undefined"));
    };
    if let Some(s) = js::string_units(v) {
        return Ok(s);
    }
    let s = if js::is_undefined(v) {
        "undefined".into()
    } else if let Some(n) = js::as_number(v) {
        js::number_to_string(n)
    } else {
        match v {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Array(a) => {
                return a
                    .iter()
                    .map(|v| {
                        if v.is_null() || js::is_undefined(v) {
                            Ok(Vec::new())
                        } else {
                            text(Some(v))
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|parts| parts.join(&[44][..]));
            }
            Value::Object(o) if o.contains_key("toString") => {
                return Err("TypeError: Cannot convert object to primitive value".into());
            }
            _ => "[object Object]".into(),
        }
    };
    Ok(u(&s))
}
fn error(v: Option<&Value>, property: &str) -> String {
    format!(
        "TypeError: Cannot read properties of {} (reading '{property}')",
        if v.is_some_and(Value::is_null) {
            "null"
        } else {
            "undefined"
        }
    )
}
fn space(c: &u16) -> bool {
    matches!(*c,9..=13|32|160|5760|8192..=8202|8232|8233|8239|8287|12288|65279)
}
fn objective(o: &Value) -> Result<Vec<u16>, String> {
    if o.is_null() || js::is_undefined(o) {
        return Err(error(Some(o), "priority"));
    }
    Ok([
        u("- [P"),
        text(o.get("priority"))?,
        u("] "),
        text(o.get("text"))?,
    ]
    .concat())
}
pub fn agenda_call_context(agenda: Option<Value>, fallback: Value) -> Result<Value, String> {
    let Some(a) = agenda.filter(truth) else {
        return Ok(fallback);
    };
    let mut out = [
        u("Cliente: "),
        text(a.get("client"))?,
        u("\n\nPropósito: "),
        text(a.get("purpose"))?,
    ]
    .concat();
    let context = text_string(a.get("context"))?;
    let objectives = a.get("objectives");
    if objectives.is_none_or(|v| v.is_null() || js::is_undefined(v)) {
        return Err(error(objectives, "length"));
    }
    if !context.is_empty() {
        out.extend(u("\n\n"));
        out.extend(context);
    }
    if let Some(v) = objectives {
        if let Some(array) = v.as_array() {
            let lines = array.iter().map(objective).collect::<Result<Vec<_>, _>>()?;
            if !lines.is_empty() {
                out.extend(u("\n\nObjetivos:\n"));
                out.extend(lines.join(&[10][..]));
            }
        } else if js::string_units(v).is_some_and(|s| !s.is_empty())
            || v.get("length").is_some_and(truth)
        {
            return Err("TypeError: agenda.objectives.map is not a function".into());
        }
    }
    Ok(js::utf16_string(&out))
}

fn text_string(v: Option<&Value>) -> Result<Vec<u16>, String> {
    if v.is_none_or(|x| x.is_null() || js::is_undefined(x)) {
        return Err(error(v, "trim"));
    }
    let Some(s) = v.and_then(js::string_units) else {
        return Err("TypeError: agenda.context.trim is not a function".into());
    };
    let first = s.iter().position(|c| !space(c)).unwrap_or(s.len());
    let last = s.iter().rposition(|c| !space(c)).map_or(first, |i| i + 1);
    Ok(s[first..last].to_vec())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn null_keeps_utf16() {
        assert_eq!(
            agenda_call_context(None, js::utf16_string(&[0xd800])).ok(),
            Some(js::utf16_string(&[0xd800]))
        );
    }
    #[test]
    fn trim_spaces() {
        assert_eq!(
            text_string(Some(&Value::String("\u{feff} bien \u{feff}".into()))).ok(),
            Some("bien".encode_utf16().collect())
        );
    }
}
