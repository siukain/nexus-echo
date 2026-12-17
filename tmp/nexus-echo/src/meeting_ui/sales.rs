// Local, extractive views. Never append client notes to an inference prompt.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Topic {
    Need,
    Budget,
    Authority,
    Objection,
    Promise,
    Opportunity,
}

const TOPICS: [Topic; 6] = [
    Topic::Need,
    Topic::Budget,
    Topic::Authority,
    Topic::Objection,
    Topic::Promise,
    Topic::Opportunity,
];
impl Topic {
    fn label(self) -> &'static str {
        match self {
            Self::Need => tr("Necesidades", "Needs"),
            Self::Budget => tr("Presupuesto", "Budget"),
            Self::Authority => tr("Decisión y aprobación", "Decision and approval"),
            Self::Objection => tr("Objeciones", "Objections"),
            Self::Promise => tr("Compromisos", "Commitments"),
            Self::Opportunity => tr("Oportunidad", "Opportunity"),
        }
    }
    fn matches(self, s: &str) -> bool {
        let line = s.to_lowercase();
        let cues: &[&str] = match self {
            Self::Need => &[
                "necesit",
                "problema",
                "demora",
                "perdemos",
                "manual",
                "need ",
                "pain point",
            ],
            Self::Budget => &["presupuesto", " clp", " uf", "pesos", "budget", " usd"],
            Self::Authority => &[
                "aprueba",
                "autoriza",
                "decide",
                "aprobación",
                "directorio",
                "approv",
                "decision maker",
            ],
            Self::Objection => &[
                "muy caro",
                "demasiado caro",
                "se sale de",
                "objeción",
                "no es prioridad",
                "no es una prioridad",
                "no nos sirve",
                "too expensive",
                "not a priority",
            ],
            Self::Promise => &[
                "acordamos",
                "se acordó",
                "se compromet",
                "enviará",
                "pendiente",
                "we agreed",
                "will send",
            ],
            Self::Opportunity => &[
                "piloto",
                "cotización",
                "propuesta",
                "orden de compra",
                "contrato",
                "pilot",
                "quote",
                "purchase order",
            ],
        };
        cues.iter().any(|cue| line.contains(cue))
    }
}

pub(crate) fn signal_title(topic: &str) -> &'static str {
    match topic {
        "signal/buy" | "signal/quote" => tr("Señal de compra", "Buying signal"),
        "signal/competition"=>tr("Comparación de proveedores","Vendor comparison"),
        "signal/open"=>tr("Consulta del cliente","Customer question"),
        "signal/pilot" => tr("Oportunidad de piloto", "Pilot opportunity"),
        "signal/close" => tr("Cierre de reunión", "Wrap up"),
        "objection/price" => tr("Objeción de precio", "Price objection"),
        "objection/timing" => tr("Prioridad del proyecto", "Project timing"),
        "objection/approval" => tr("Aprobación pendiente", "Approval needed"),
        "consentimiento" => tr("Revisar consentimiento", "Check consent"),
        _ => tr("Pregunta pendiente", "Open question"),
    }
}

pub(super) fn usable(fact: &Value, call: &str) -> bool {
    fact["session_id"]
        .as_str()
        .is_some_and(|id| !id.is_empty() && id != call)
        && fact["excluded"] != 1
        && fact["excluded"] != true
        && fact["eligible"] != 0
        && fact["eligible"] != false
}

pub(super) fn related(topic: &str, ui: &MeetingUi) -> Option<String> {
    let categories: &[Topic] = match topic {
        "objection/price" => &[Topic::Budget, Topic::Need],
        "objection/approval" => &[Topic::Authority],
        "signal/close" => &[Topic::Promise],
        "signal/buy" | "signal/quote" | "signal/pilot" | "objection/timing" => {
            &[Topic::Need, Topic::Opportunity]
        }
        _ => return None,
    };
    if !ui.memory_linked || ui.memory_busy {
        return None;
    }
    let call = ui.call.as_deref()?;
    let fact = categories.iter().find_map(|cat| {
        ui.memory_facts
            .iter()
            .find(|f| usable(f, call) && cat.matches(text(&f["text"], "")))
    })?;
    Some(format!(
        "{} · {}",
        tr("Nota validada anterior", "Earlier verified note"),
        text(&fact["text"], "")
    ))
}

// Compare only unambiguous integer amounts in the same explicit currency.
fn amount(line: &str) -> Option<(u64, String)> {
    let line = line.trim().trim_end_matches('.').to_lowercase();
    let value = [
        "el presupuesto es ",
        "presupuesto: ",
        "nuestro presupuesto es ",
        "the budget is ",
    ]
    .iter()
    .find_map(|p| line.strip_prefix(p))?;
    let value = value.strip_prefix("de ").unwrap_or(value);
    let (number, currency) = value.split_once(' ')?;
    let (scale, currency) = if let Some(c) = currency
        .strip_prefix("millones de ")
        .or_else(|| currency.strip_prefix("millón de "))
    {
        (1_000_000, c)
    } else {
        (1, currency)
    };
    if !matches!(currency, "uf" | "clp" | "usd" | "pesos") {
        return None;
    }
    let groups = number.split('.').collect::<Vec<_>>();
    if groups.len() > 1 && (groups[0].len() > 3 || groups[1..].iter().any(|s| s.len() != 3)) {
        return None;
    }
    if !groups
        .iter()
        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some((
        groups.concat().parse::<u64>().ok()?.checked_mul(scale)?,
        currency.to_owned(),
    ))
}

pub(super) fn budget_change(review: &Value, ui: &MeetingUi) -> Option<String> {
    if !ui.memory_linked || ui.memory_busy {
        return None;
    }
    let call = ui.call.as_deref()?;
    if review["callId"] != call {
        return None;
    }
    let (new, unit) = entries(&review["segments"])
        .iter()
        .rev()
        .take(3)
        .filter(|row| row["speaker"] != "yo")
        .find_map(|row| amount(row["text"].as_str()?))?;
    let (old, _) = ui
        .memory_facts
        .iter()
        .filter(|f| usable(f, call))
        .filter_map(|f| amount(f["text"].as_str()?))
        .find(|(_, u)| u == &unit)?;
    let currency = unit.to_uppercase();
    (new != old).then(|| {
        crate::ui_format!(
            "Confirma el presupuesto · nota anterior {old} {currency} · ahora {new} {currency}",
            "Confirm budget · previous note {old} {currency} · now {new} {currency}"
        )
    })
}

pub(super) fn profile(facts: &[Value], calls: &[&Value]) -> gpui::Div {
    panel()
        .child(theme::section(
            "target",
            tr("Contexto comercial", "Sales context"),
        ))
        .child(secondary(tr(
            "Temas sugeridos a partir de notas validadas.",
            "Suggested topics from verified notes.",
        )))
        .children(TOPICS.iter().filter_map(|topic| {
            let rows = facts
                .iter()
                .filter(|f| topic.matches(text(&f["text"], "")))
                .collect::<Vec<_>>();
            let latest = rows.first()?;
            let sessions = rows
                .iter()
                .filter_map(|f| f["session_id"].as_str())
                .collect::<BTreeSet<_>>();
            let mut block = div()
                .flex()
                .flex_col()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(rgb(theme::EDGE))
                .child(div().text_color(rgb(theme::HINT)).child(format!(
                    "{} · {} {}",
                    topic.label(),
                    sessions.len(),
                    tr("sesiones", "sessions")
                )));
            if *topic == Topic::Opportunity || *topic == Topic::Promise {
                for call in calls
                    .iter()
                    .filter(|c| sessions.contains(text(&c["id"], "")))
                    .take(3)
                {
                    if let Some(row) = rows.iter().find(|r| r["session_id"] == call["id"]) {
                        block = block.child(secondary(format!(
                            "{} · {}",
                            text(&call["date"], "—"),
                            text(&row["text"], "")
                        )));
                    }
                }
                if !calls.iter().any(|c| c["id"] == latest["session_id"]) {
                    block = block.child(secondary(text(&latest["text"], "")));
                }
            } else {
                block = block.child(secondary(text(&latest["text"], "")));
            }
            Some(block)
        }))
}

pub(super) fn participation(segments: &[Value]) -> Option<String> {
    let mut counts = BTreeMap::<&str, (u64, u64)>::new();
    let mut timed = true;
    for row in segments {
        let speaker = text(&row["speaker"], tr("Sin identificar", "Unknown"));
        let words = text(&row["text"], "").split_whitespace().count() as u64;
        if words == 0 {
            continue;
        }
        let entry = counts.entry(speaker).or_default();
        entry.0 += words;
        let duration = row["speechMs"].as_u64().unwrap_or(0);
        timed &= duration > 0;
        entry.1 += duration;
    }
    if counts.is_empty() {
        return None;
    }
    let unit = if timed {
        tr("Habla estimada", "Estimated speech")
    } else {
        tr("Participación por palabras", "Word share")
    };
    let metric = |v: &(u64, u64)| if timed { v.1 } else { v.0 };
    let total = counts.values().map(metric).sum::<u64>();
    let parts = counts
        .iter()
        .map(|(name, v)| {
            let percent = metric(v) * 100 / total;
            if timed {
                format!("{name} {:.1} s ({percent}%)", v.1 as f64 / 1000.)
            } else {
                format!("{name} {percent}%")
            }
        })
        .collect::<Vec<_>>();
    Some(format!("{unit} · {}", parts.join("  ·  ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_budget_context_disappears_after_exclusion() {
        let mut app = gpui::TestAppContext::single();
        let (_,cx)=app.add_window_view(|_,cx| {
            let mut demo=crate::gpui_interaction_tests::fixture_demo(cx);
            demo.accept_meeting_snapshot(json!({
                "callId":"today","transcriptVersion":2,
                "segments":[{"id":"a","speaker":"Ana","text":"El presupuesto es de 3 millones de pesos."},
                {"id":"b","speaker":"Ana","text":"Está muy caro."}]
            }));
            demo.show_meeting_stage(Stage::Live);
            let topic=&demo.advice_queue.current.as_ref().unwrap().topic;
            let ui=&mut demo.meeting_ui;
            ui.memory_linked=true;
            ui.memory_facts=vec![json!({"session_id":"previous","text":"Presupuesto: 2.000.000 pesos"})];
            assert!(related(topic,ui).unwrap().contains("2.000.000"));
            assert!(budget_change(&demo.meeting_review,ui).unwrap().contains("3000000"));
            ui.memory_facts[0]["excluded"]=json!(1);
            assert!(related(topic,ui).is_none());
            assert!(budget_change(&demo.meeting_review,ui).is_none());
            demo
        });
        cx.update(|window, app| window.draw(app).clear(app));
    }

    #[test]
    fn conservative_budget_matching() {
        assert_eq!(
            amount("El presupuesto es de 3 millones de pesos."),
            Some((3_000_000, "pesos".into()))
        );
        assert_eq!(
            amount("El presupuesto es 3.500.000 CLP."),
            Some((3500000, "clp".into()))
        );
        for line in [
            "¿Presupuesto: 4 UF?",
            "El presupuesto es 4,5 UF",
            "El presupuesto es 10 a 20 UF",
            "El presupuesto es 3000",
        ] {
            assert!(amount(line).is_none());
        }
        assert!(!usable(&json!({"session_id":"a","excluded":1}), "b"));
        assert!(!usable(&json!({"session_id":"a","eligible":0}), "b"));
        assert!(!usable(&json!({"session_id":"a"}), "a"));
    }
    #[test]
    fn never_invent_time_for_imports() {
        let mut rows = json!([{"speaker":"Ana","text":"uno dos tres","speechMs":1000},{"speaker":"Beto","text":"cuatro","speechMs":1000}]);
        assert!(
            participation(entries(&rows))
                .unwrap()
                .contains("Ana 1.0 s (50%)")
        );
        rows[0]["speechMs"] = Value::Null;
        assert!(participation(entries(&rows)).unwrap().contains("Ana 75%"));
    }
}
