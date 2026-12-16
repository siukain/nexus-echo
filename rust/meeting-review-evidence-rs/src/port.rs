#![forbid(unsafe_code)]
use {crate::js, serde_json::Value, std::collections::HashSet};
fn unique(v: &[Vec<u16>]) -> bool {
    v.iter().collect::<HashSet<_>>().len() == v.len()
}
fn truth(v: Option<&f64>) -> bool {
    v.is_some_and(|v| *v != 0.0 && !v.is_nan())
}
fn named(v: &[u16], s: &str) -> bool {
    v.iter().copied().eq(s.encode_utf16())
}
pub fn identity_evidence_failure(
    agenda_ids: Vec<Vec<u16>>,
    segment_ids: Vec<Vec<u16>>,
    objective_ids: Vec<Vec<u16>>,
) -> Result<Option<String>, String> {
    if !unique(&agenda_ids) || !unique(&segment_ids) {
        return Ok(Some("IDs duplicados".into()));
    }
    if objective_ids.len() != agenda_ids.len()
        || !unique(&objective_ids)
        || objective_ids.iter().any(|id| !agenda_ids.contains(id))
    {
        return Ok(Some(
            "Objetivos del informe no coinciden con la pauta".into(),
        ));
    }
    Ok(None)
}
pub fn required_evidence_missing(counts: Vec<f64>, required: Vec<bool>) -> Result<bool, String> {
    Ok(counts
        .iter()
        .enumerate()
        .any(|(i, n)| required.get(i) == Some(&true) && !truth(Some(n))))
}
pub fn citation_matches(
    text: Value,
    speaker: Vec<u16>,
    time: Value,
    quote: Vec<u16>,
    expected_speaker: Vec<u16>,
    expected_time: Value,
) -> Result<bool, String> {
    let text = js::string_units(&text).ok_or_else(|| {
        if text.is_null() {
            "TypeError: Cannot read properties of null (reading 'includes')"
        } else if js::is_undefined(&text) {
            "TypeError: Cannot read properties of undefined (reading 'includes')"
        } else {
            "TypeError: text.includes is not a function"
        }
        .to_string()
    })?;
    let equal_time = match (js::as_number(&time), js::as_number(&expected_time)) {
        (Some(a), Some(b)) => a == b,
        _ => !time.is_object() && !time.is_array() && time == expected_time,
    };
    Ok(
        (quote.is_empty() || text.windows(quote.len()).any(|part| part == quote))
            && expected_speaker == speaker
            && (js::is_undefined(&expected_time) || equal_time),
    )
}
pub fn result_evidence_missing(statuses: Vec<Vec<u16>>, counts: Vec<f64>) -> Result<bool, String> {
    Ok(statuses
        .iter()
        .enumerate()
        .any(|(i, s)| (named(s, "cumplido") || named(s, "parcial")) && !truth(counts.get(i))))
}
#[cfg(test)]
mod tests {
    use {super::*, crate::utf16::units as u};
    #[test]
    fn guards_are_ordered() {
        let duplicate = identity_evidence_failure(vec![u("O"), u("O")], vec![], vec![]).ok();
        assert_eq!(duplicate, Some(Some("IDs duplicados".into())));
        let required = required_evidence_missing(vec![0.0], vec![true]).ok();
        assert_eq!(required, Some(true));
    }
    #[test]
    fn citations_keep_utf16_and_ieee_times() {
        let (text, person, time) = (js::utf16_string(&[0xd83d, 0xde00]), u("C"), Value::Null);
        let other_person = person.clone();
        let other_time = time.clone();
        let quote = vec![0xd83d];
        let matched = citation_matches(text, person, time, quote, other_person, other_time);
        assert_eq!(matched.ok(), Some(true));
        let nan = js::number(f64::NAN);
        let matched = citation_matches("x".into(), u("C"), nan.clone(), u("x"), u("C"), nan);
        assert_eq!(matched.ok(), Some(false));
    }
}
