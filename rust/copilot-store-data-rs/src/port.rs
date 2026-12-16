#![forbid(unsafe_code)]
use crate::js;
use serde_json::Value;
use std::collections::HashSet;

pub fn merge_memory_lists(
    previous: Vec<Vec<u16>>,
    current: Vec<Vec<u16>>,
) -> Result<Vec<Vec<u16>>, String> {
    let mut seen = HashSet::new();
    let mut distinct = previous
        .into_iter()
        .chain(current)
        .filter(|item| seen.insert(item.clone()))
        .collect::<Vec<_>>();
    let start = distinct.len().saturating_sub(12);
    Ok(distinct.split_off(start))
}
pub fn preferred_memory_summary(current: Vec<u16>, previous: Vec<u16>) -> Result<Vec<u16>, String> {
    if !current.is_empty() {
        return Ok(current);
    }
    Ok(previous)
}
pub fn archive_text(mut text: Vec<u16>) -> Result<Vec<u16>, String> {
    text.truncate(300);
    Ok(text)
}
pub fn stored_string_tail(value: Value) -> Result<Value, String> {
    let Some(values) = value.as_array() else {
        return Ok(Value::Array(Vec::new()));
    };
    let strings = values
        .iter()
        .filter_map(js::string_units)
        .collect::<Vec<_>>();
    let start = strings.len().saturating_sub(12);
    let result = strings[start..]
        .iter()
        .map(|s| js::utf16_string(s))
        .collect();
    Ok(Value::Array(result))
}
pub fn preserved_progress_keys(
    keys: Vec<Vec<u16>>,
    ids: Vec<Vec<u16>>,
    texts: Vec<Vec<u16>>,
    prior_ids: Vec<Vec<u16>>,
    prior_texts: Vec<Vec<u16>>,
) -> Result<Vec<Vec<u16>>, String> {
    let allowed = ids
        .iter()
        .enumerate()
        .filter(|(index, id)| {
            prior_ids.iter().enumerate().any(|(prior_index, prior_id)| {
                prior_id == *id && prior_texts.get(prior_index) == texts.get(*index)
            })
        })
        .map(|(_, id)| id)
        .collect::<Vec<_>>();
    Ok(keys
        .into_iter()
        .filter(|key| allowed.contains(&key))
        .collect())
}

fn number_at(numbers: &[f64], index: usize) -> String {
    numbers
        .get(index)
        .map_or_else(|| "undefined".into(), |n| js::number_to_string(*n))
}

pub fn capture_gap_coverage(
    channels: Vec<Vec<u16>>,
    starts: Vec<f64>,
    ends: Vec<f64>,
    reasons: Vec<Vec<u16>>,
) -> Result<Vec<u16>, String> {
    let mut out = format!(
        "Captura incompleta: {} intervalo(s) con pérdida o resultado incierto. ",
        channels.len()
    )
    .encode_utf16()
    .collect::<Vec<_>>();
    for (index, channel) in channels.iter().enumerate() {
        if index > 0 {
            out.extend("; ".encode_utf16());
        }
        out.extend(channel);
        out.extend(
            format!(
                ": {}–{}, ",
                number_at(&starts, index),
                number_at(&ends, index)
            )
            .encode_utf16(),
        );
        match reasons.get(index) {
            Some(reason) => out.extend(reason),
            None => out.extend("undefined".encode_utf16()),
        }
    }
    Ok(out)
}
pub fn valid_transcript_entry(
    speaker: Value,
    text: Value,
    timestamp: Value,
) -> Result<bool, String> {
    Ok(js::string_units(&speaker).is_some()
        && js::string_units(&text).is_some()
        && js::as_number(&timestamp).is_some_and(f64::is_finite))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::utf16::units as u;
    #[test]
    fn merge_order_and_tail() -> Result<(), String> {
        assert_eq!(
            merge_memory_lists(vec![u("a"), u("b")], vec![u("a"), u("c")])?,
            vec![u("a"), u("b"), u("c")]
        );
        assert_eq!(
            merge_memory_lists((0..14).map(|n| u(&n.to_string())).collect(), vec![])?.first(),
            Some(&u("2"))
        );
        Ok(())
    }
    #[test]
    fn utf16_boundaries() -> Result<(), String> {
        let mut v = vec![65; 299];
        v.extend([0xd83d, 0xde00]);
        assert_eq!(archive_text(v)?.last(), Some(&0xd83d));
        let summary = preferred_memory_summary(vec![], vec![0xd800])?;
        assert_eq!(summary, vec![0xd800]);
        Ok(())
    }
    #[test]
    fn unknown_items_and_progress() -> Result<(), String> {
        assert_eq!(
            stored_string_tail(serde_json::json!(["a",1,null,{"$object":{"$utf16":[65]}}]))?,
            serde_json::json!(["a"])
        );
        let x = vec![u("x")];
        let actual =
            preserved_progress_keys(x.clone(), x.clone(), vec![u("new")], x, vec![u("old")])?;
        assert_eq!(actual, Vec::<Vec<u16>>::new());
        Ok(())
    }
    #[test]
    fn gap_numbers_and_missing_entries() -> Result<(), String> {
        let c = vec![u("yo")];
        let r = vec![u("razón")];
        let actual = capture_gap_coverage(c, vec![-0.0], vec![f64::INFINITY], r)?;
        let expected = "Captura incompleta: 1 intervalo(s) con pérdida o resultado incierto. yo: 0–Infinity, razón";
        assert_eq!(actual, u(expected));
        Ok(())
    }
}
