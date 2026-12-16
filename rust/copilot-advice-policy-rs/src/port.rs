#![forbid(unsafe_code)]
pub fn context_entry_indexes(ts: Vec<f64>, cutoff: f64, after: f64) -> Result<Vec<f64>, String> {
    Ok(ts
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (*t >= cutoff || *t > after).then_some(i as f64))
        .collect())
}
fn space(c: u16) -> bool {
    matches!(c,0x9..=0xd|0x20|0xa0|0x1680|0x2000..=0x200a|0x2028|0x2029|0x202f|0x205f|0x3000|0xfeff)
}
fn trim(s: &[u16]) -> &[u16] {
    let start = s.iter().position(|c| !space(*c)).unwrap_or(s.len());
    let s = &s[start..];
    let end = s.iter().rposition(|c| !space(*c)).map_or(0, |i| i + 1);
    &s[..end]
}
fn add(out: &mut Vec<u16>, s: &str) {
    out.extend(s.encode_utf16());
}
fn section(out: &mut Vec<u16>, label: &str, value: &[u16]) {
    add(out, &format!("[{label}]\n"));
    out.extend(value);
    add(out, "\n\n");
}
pub fn advice_context_prefix(
    context: Vec<u16>,
    coverage: Vec<u16>,
    previous_json: Vec<u16>,
    previous_tail: Vec<Vec<u16>>,
    memory_json: Vec<u16>,
    support_json: Vec<u16>,
) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    let trimmed = trim(&context);
    if !trimmed.is_empty() {
        section(&mut out, LABELS[0], trimmed);
    }
    let tail = previous_tail.join(&10);
    for (label, value) in
        LABELS[1..]
            .iter()
            .zip([coverage, previous_json, tail, memory_json, support_json])
    {
        section(&mut out, label, &value);
    }
    Ok(out)
}
pub fn advice_prompt(
    mut prefix: Vec<u16>,
    context_text: Vec<u16>,
    question: Vec<u16>,
    manual: bool,
) -> Result<Vec<u16>, String> {
    if !question.is_empty() {
        add(&mut prefix, DIRECT);
        prefix.extend(&question);
        add(&mut prefix, DIRECT_END);
    } else {
        add(&mut prefix, if manual { MANUAL } else { AUTOMATIC });
    }
    prefix.extend(context_text);
    if question.is_empty() && !manual {
        add(&mut prefix, AUTO_END);
    }

    Ok(prefix)
}

const LABELS: [&str; 6] = [
    "CONTEXTO DE LA LLAMADA: pauta seleccionada o contexto manual",
    "COBERTURA DE CAPTURA: no asumir conversación completa",
    "ANTECEDENTES DE LLAMADAS ANTERIORES CON ESTE CLIENTE, confirmar vigencia; no son acuerdos nuevos",
    "CIERRE LITERAL DE LA LLAMADA ANTERIOR, puede contener acuerdos aún sin resumir",
    "MEMORIA FACTUAL DE ESTA LLAMADA",
    "ÚLTIMO APOYO MOSTRADO, no repetir ni confundir con acuerdos",
];
const DIRECT: &str = "[PREGUNTA DIRECTA DE USUARIO] Consulta escrita: ";
const DIRECT_END: &str =
    "\nResponde en focus; usa los otros campos solo si ayudan.\n\nTranscripción reciente:\n";
const MANUAL: &str = "[PREGUNTA DIRECTA DE USUARIO] Dame el mejor consejo para decir ahora mismo.\n\nTranscripción reciente:\n";
const AUTOMATIC: &str = "Transcripción reciente de la llamada (más nueva al final):\n";
const AUTO_END: &str = "\n\nSi corresponde, dame tu consejo. Si no hay nada útil que agregar todavía, responde solo con \"—\".";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utf16::units as u;
    #[test]
    fn unsummarized_is_retained() {
        let actual = context_entry_indexes(vec![1.0, 100.0, 200.0, f64::NAN], 150.0, 50.0).ok();
        assert_eq!(actual, Some(vec![1.0, 2.0]));
    }
    #[test]
    fn trimming_matches_ecmascript() {
        assert_eq!(trim(&[0xfeff, 65, 0xa0]), &[65]);
        assert_eq!(trim(&[0x85]), &[0x85]);
    }
    #[test]
    fn explicit_question_beats_manual() -> Result<(), String> {
        let out = advice_prompt(vec![0xd800], u("contexto"), u("pregunta"), true)?;
        assert_eq!(out.first(), Some(&0xd800));
        let needle = u("Consulta escrita");
        assert!(out.windows(needle.len()).any(|s| s == needle));
        Ok(())
    }
}
