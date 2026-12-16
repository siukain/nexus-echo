use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug)]
pub struct Advice {
    pub session: String,
    pub topic: String,
    pub source: String,
    pub agenda_version: u64,
    pub evidence_version: u64,
    pub text: String,
}
#[derive(Default)]
pub struct AdviceQueue {
    session: Option<String>,
    pub current: Option<Advice>,
    pending: VecDeque<Advice>,
    resolved: HashMap<String, u64>,
    seen: HashSet<String>,
    pub actions: Vec<String>,
    latest_version: Option<u64>,
    pub decision_micros: u128,
    pub evaluated_turns: u64,
}
impl AdviceQueue {
    pub fn offer(&mut self, a: Advice, session: &str, topic: &str, agenda: u64) -> bool {
        if a.session != session
            || a.topic != topic
            || a.agenda_version != agenda
            || a.source.trim().is_empty()
            || a.text.trim().is_empty()
            || a.text.trim() == "—"
            || self
                .resolved
                .get(&a.topic)
                .is_some_and(|v| a.evidence_version <= *v)
        {
            return false;
        }
        if self.current.is_some() && self.pending.len() >= 3 {
            return false;
        }
        let key = format!(
            "{}\0{}\0{}\0{}",
            a.session,
            a.topic,
            a.evidence_version,
            a.text.trim()
        );
        if !self.seen.insert(key) {
            return false;
        }
        if self.current.is_none() {
            self.current = Some(a);
        } else if self.pending.len() < 3 {
            self.pending.push_back(a);
        } else {
            return false;
        }
        true
    }
    pub fn next(&mut self) {
        self.actions.push("siguiente".into());
        self.current = self.pending.pop_front();
    }
    pub fn resolve(&mut self) {
        if let Some(a) = self.current.take() {
            self.resolved.insert(a.topic.clone(), a.evidence_version);
            self.pending.retain(|p| p.topic != a.topic);
            self.actions.push("resuelto".into());
        }
        self.current = self.pending.pop_front();
    }
    pub fn feedback(&mut self, value: &str) {
        if self.current.is_some() {
            self.actions.push(value.into());
        }
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn advice(i: usize) -> Advice {
        Advice {
            session: "s".into(),
            topic: "t".into(),
            source: format!("turno-{i}"),
            agenda_version: 1,
            evidence_version: i as u64 + 1,
            text: format!("Pregunta {i}"),
        }
    }
    #[test]
    fn twenty_deterministic_filter_cases() {
        for i in 0..20 {
            let mut q = AdviceQueue::default();
            let mut a = advice(i);
            match i % 5 {
                0 => a.session = "otra".into(),
                1 => a.topic = "superado".into(),
                2 => a.source.clear(),
                3 => a.agenda_version = 0,
                _ => {}
            }
            assert_eq!(q.offer(a, "s", "t", 1), i % 5 == 4);
        }
    }
    #[test]
    fn stable_bounded_and_resolved() {
        let mut q = AdviceQueue::default();
        for i in 0..4 {
            assert!(q.offer(advice(i), "s", "t", 1));
        }
        assert!(!q.offer(advice(4), "s", "t", 1));
        assert_eq!(q.current.as_ref().unwrap().text, "Pregunta 0");
        assert_eq!(q.pending_len(), 3);
        q.resolve();
        assert!(q.current.is_none());
        assert!(!q.offer(advice(0), "s", "t", 1));
    }
}

impl AdviceQueue {
    /// Only use committed evidence. Ambiguous or stale input cannot interrupt.
    fn normalized(text: &str) -> String {
        text.trim()
            .trim_end_matches(['.', '!', '?'])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }
    pub fn sync_review(&mut self, selected: Option<&str>, review: &serde_json::Value) {
        let tick = std::time::Instant::now();
        let previous = (self.session.clone(), self.latest_version);
        self.evaluate(selected, review);
        if self.latest_version.is_some() && previous != (self.session.clone(), self.latest_version)
        {
            self.evaluated_turns += 1;
            self.decision_micros = tick.elapsed().as_micros();
        }
    }
    /// Ordinary prompts use an explicit agenda reference. The rule is
    /// deliberately narrow: a final turn must explicitly say "falta definir:"
    /// followed by an exact agenda objective. Ambiguous language stays silent.
    fn evaluate(&mut self, selected: Option<&str>, review: &serde_json::Value) {
        use std::hash::{Hash, Hasher};
        let Some(call) = selected.filter(|s| !s.is_empty()) else {
            self.reset();
            return;
        };
        if review["callId"].as_str() != Some(call) {
            self.reset();
            return;
        }
        if self.session.as_deref() != Some(call) {
            self.reset();
            self.session = Some(call.into());
        }
        let Some(version) = review["transcriptVersion"].as_u64() else {
            self.reset();
            return;
        };
        let Some(segments) = review["segments"].as_array() else {
            self.reset();
            return;
        };
        if self.latest_version.is_some_and(|v| version < v) {
            return;
        }
        self.latest_version = Some(version);
        let objectives = review["agenda"]["objectives"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        review["agenda"].to_string().hash(&mut h);
        let agenda = h.finish();
        let valid = |a: &Advice| {
            a.session == call
                && a.agenda_version == agenda
                && review["workflow"]["progress"][&a.topic] != "done"
                && segments
                    .iter()
                    .rev()
                    .take(12)
                    .any(|s| s["id"].as_str() == Some(a.source.as_str()))
        };
        self.pending.retain(&valid);
        if self.current.as_ref().is_some_and(|a| !valid(a)) {
            self.current = self.pending.pop_front();
        }
        let Some(last) = segments.last() else { return };
        let Some(source) = last["id"].as_str().filter(|s| !s.trim().is_empty()) else {
            return;
        };
        let Some(turn) = last["text"].as_str() else {
            return;
        };
        let phrase = Self::normalized(turn);
        // Direct withdrawals of consent require attention even without an agenda.
        if matches!(
            phrase.as_str(),
            "no autorizo la grabación"
                | "no quiero que me graben"
                | "detengan la grabación"
                | "no autorizo la transcripción" | "stop recording" | "stop transcribing" | "i do not consent to recording" | "i do not consent to transcription"
        ) {
            if self.current.as_ref().is_some_and(|a| a.source == source) {
                return;
            }
            let critical = Advice {
                session: call.into(),
                topic: "consentimiento".into(),
                source: source.into(),
                agenda_version: agenda,
                evidence_version: version,
                text: crate::ui_format!("Alerta · «{}». Detén la captura y confirma el consentimiento.","Alert · “{}”. Stop capture and confirm consent.",
                    turn.trim()
                ),
            };
            let prior = self.current.take();
            if self.offer(critical, call, "consentimiento", agenda) {
                if let Some(a) = prior {
                    self.pending.push_front(a);
                    self.pending.truncate(3);
                }
            } else {
                self.current = prior;
            }
            return;
        }
        // A subsequent answer can invalidate a visible or queued prompt without
        // replacing an unrelated card just because a new turn was received.
        let resolved = |a: &Advice| {
            let Some(label) = objectives
                .iter()
                .find(|o| o["id"] == a.topic)
                .and_then(|o| o["text"].as_str())
            else {
                return false;
            };
            let word = Self::normalized(label);
            !word.is_empty()
                && !turn.contains('?')
                && (phrase.starts_with(&format!("el {word} es "))
                    || phrase.starts_with(&format!("{word} es "))
                    || phrase == format!("ya definimos {word}") || phrase.starts_with(&format!("the {word} is ")) || phrase.starts_with(&format!("{word} is "))
                    || phrase.starts_with(&format!("{word}: ")))
        };
        self.pending.retain(|a| !resolved(a));
        if self.current.as_ref().is_some_and(resolved) {
            self.current = self.pending.pop_front();
        }
        let Some(unresolved) = [
            "falta definir: ",
            "queda pendiente: ",
            "necesitamos definir: ",
            "no hemos definido: ", "we need to define: ", "still pending: ", "not yet defined: ",
        ]
        .iter()
        .find_map(|p| phrase.strip_prefix(p)) else {
            return;
        };
        let mut matched = objectives.iter().filter(|o| {
            o["text"]
                .as_str()
                .is_some_and(|t| Self::normalized(t) == unresolved)
        });
        let Some(objective) = matched.next() else {
            return;
        };
        if matched.next().is_some() {
            return;
        }
        let Some(topic) = objective["id"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        if review["workflow"]["progress"][topic] == "done"
            || self
                .current
                .iter()
                .chain(self.pending.iter())
                .any(|a| a.topic == topic)
        {
            return;
        }
        let item = Advice {
            session: call.into(),
            topic: topic.into(),
            source: source.into(),
            agenda_version: agenda,
            evidence_version: version,
            text: crate::ui_format!("¿Podemos definir {unresolved}?","Can we clarify {unresolved}?"),
        };
        self.offer(item, call, topic, agenda);
    }
}

#[cfg(test)]
mod dialogue_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn twenty_labelled_synthetic_dialogues() {
        let cases = [
            ("Falta definir: presupuesto", "pending", true),
            ("Falta definir: presupuesto", "done", false),
            ("El presupuesto es 100", "pending", false),
            ("¿Cuál es el presupuesto?", "pending", false),
            ("Falta definir: plazo", "pending", false),
            ("No sabemos el presupuesto", "pending", false),
            ("Falta definir: presupuesto", "partial", true),
            ("Falta definir: presupuesto", "done", false),
            ("Falta definir: presupuesto", "pending", true),
            ("Falta definir: presupuesto ", "pending", true),
            ("Falta definir: presupuesto y plazo", "pending", false),
            ("Falta definir presupuesto", "pending", false),
            ("Ya definimos presupuesto", "pending", false),
            ("Cambiemos de tema", "pending", false),
            ("Falta definir: presupuesto", "partial", true),
            ("", "pending", false),
            ("Falta definir: presupuesto", "done", false),
            ("Falta definir: equipo", "partial", false),
            ("Hola", "pending", false),
            ("Falta definir: presupuesto", "pending", true),
        ];
        for (turn, status, expected) in cases {
            let mut q = AdviceQueue::default();
            let v = json!({"callId":"s","transcriptVersion":1,"segments":[{"id":"turno-1","text":turn}],"agenda":{"objectives":[{"id":"b","text":"presupuesto"}]},"workflow":{"progress":{"b":status}}});
            q.sync_review(Some("s"), &v);
            assert_eq!(q.current.is_some(), expected, "{turn} {status}");
        }
    }
    #[test]
    fn later_resolution_and_session_switch_remove_old_question() {
        let mut q = AdviceQueue::default();
        let mut v = json!({"callId":"s","transcriptVersion":1,"segments":[{"id":"1","text":"Falta definir: presupuesto"}],"agenda":{"objectives":[{"id":"b","text":"presupuesto"}]},"workflow":{"progress":{"b":"pending"}}});
        q.sync_review(Some("s"), &v);
        assert!(q.current.is_some());
        v["transcriptVersion"] = json!(2);
        v["segments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"2","text":"El presupuesto es 100"}));
        q.sync_review(Some("s"), &v);
        assert!(q.current.is_none());
        q.sync_review(Some("otra"), &v);
        assert!(q.current.is_none());
    }
}

#[cfg(test)]
mod renewed_evidence_tests {
    use super::*;
    #[test]
    fn resolved_topic_can_return_only_with_new_evidence() {
        let mut q = AdviceQueue::default();
        let a = Advice {
            session: "s".into(),
            topic: "t".into(),
            source: "1".into(),
            agenda_version: 1,
            evidence_version: 1,
            text: "¿Falta definirlo?".into(),
        };
        assert!(q.offer(a.clone(), "s", "t", 1));
        q.resolve();
        assert!(!q.offer(a.clone(), "s", "t", 1));
        let mut newer = a;
        newer.evidence_version = 2;
        newer.source = "2".into();
        assert!(q.offer(newer, "s", "t", 1));
    }
}

#[cfg(test)]
mod critical_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_verified_alert_interrupts_once_and_preserves_prior_card() {
        let mut queue = AdviceQueue::default();
        let mut v = json!({"callId":"a","transcriptVersion":1,"agenda":{"objectives":[{"id":"p","text":"Plazo"}]},"segments":[{"id":"1","text":"Queda pendiente: plazo."}]});
        queue.sync_review(Some("a"), &v);
        v["segments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"2","text":"No autorizo la grabación."}));
        v["transcriptVersion"] = json!(2);
        queue.sync_review(Some("a"), &v);
        queue.sync_review(Some("a"), &v);
        assert_eq!(queue.current.as_ref().unwrap().source, "2");
        assert_eq!(queue.pending_len(), 1);
        assert_eq!(queue.evaluated_turns, 2);
        queue.next();
        queue.sync_review(Some("a"), &v);
        assert_eq!(queue.current.as_ref().unwrap().source, "1");
        assert!(queue.pending.is_empty());
    }
}
