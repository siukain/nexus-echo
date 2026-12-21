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
    pub paused: bool,
    discarded: Option<Advice>,
    processed: usize,
    last_id: Option<String>,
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
        if (self.paused && topic != "consentimiento")
            || a.session != session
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
        if self.current.is_none() {
            return;
        }
        self.discarded = self.current.take();
        self.actions.push("siguiente".into());
        self.current = self.pending.pop_front();
    }
    pub fn can_undo(&self) -> bool {
        !self.paused
            && self.discarded.is_some()
            && !self
                .current
                .as_ref()
                .is_some_and(|a| a.topic == "consentimiento")
    }
    pub fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        if let Some(item) = self.current.take() {
            self.pending.push_front(item);
            self.pending.truncate(3)
        }
        self.current = self.discarded.take();
    }
    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            self.pending.retain(|a| a.topic == "consentimiento");
            if !self
                .current
                .as_ref()
                .is_some_and(|a| a.topic == "consentimiento")
            {
                self.current = self.pending.pop_front()
            }
            self.discarded = None;
        }
    }
    pub fn resolve(&mut self) {
        self.discarded = None;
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
        let rows = review["segments"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if self.session.as_deref() == selected
            && self.latest_version > review["transcriptVersion"].as_u64()
            && review["transcriptVersion"].is_u64()
        {
            return;
        }
        let append = self.session.as_deref() == selected
            && self.processed > 0
            && rows.get(self.processed - 1).and_then(|s| s["id"].as_str())
                == self.last_id.as_deref();
        let start = if append {
            self.processed
        } else {
            rows.len().saturating_sub(12)
        };
        for end in start.saturating_add(1)..rows.len() {
            self.evaluate(selected, review, &rows[..end]);
        }
        self.evaluate(selected, review, rows);
        self.processed = rows.len();
        self.last_id = rows
            .last()
            .and_then(|s| s["id"].as_str())
            .map(str::to_owned);
        if self.latest_version.is_some() && previous != (self.session.clone(), self.latest_version)
        {
            self.evaluated_turns += 1;
            self.decision_micros = tick.elapsed().as_micros();
        }
    }
    /// Ordinary prompts use an explicit agenda reference. The rule is
    /// deliberately narrow: a final turn must explicitly say "falta definir:"
    /// followed by an exact agenda objective. Ambiguous language stays silent.
    fn evaluate(
        &mut self,
        selected: Option<&str>,
        review: &serde_json::Value,
        segments: &[serde_json::Value],
    ) {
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
        if !review["segments"].is_array() {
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
                && (!(a.topic.starts_with("objection/") || a.topic.starts_with("signal/"))
                    || segments.last().is_some_and(|s| s["id"] == a.source)
                        && a.evidence_version == version)
                && a.agenda_version == agenda
                && review["workflow"]["progress"][&a.topic] != "done"
                && segments
                    .iter()
                    .rev()
                    .take(12)
                    .any(|s| s["id"].as_str() == Some(a.source.as_str()))
        };
        if self.discarded.as_ref().is_some_and(|a| !valid(a)) {
            self.discarded = None
        }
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
        if last["final"] == false || last["isFinal"] == false {
            return;
        }
        let phrase = Self::normalized(turn);
        // Direct withdrawals of consent require attention even without an agenda.
        if matches!(
            phrase.as_str(),
            "no autorizo la grabación"
                | "no quiero que me graben"
                | "detengan la grabación"
                | "no autorizo la transcripción"
                | "stop recording"
                | "stop transcribing"
                | "i do not consent to recording"
                | "i do not consent to transcription"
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
                text: crate::ui_format!(
                    "Alerta · «{}». Detén la captura y confirma el consentimiento.",
                    "Alert · “{}”. Stop capture and confirm consent.",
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
                    || phrase == format!("ya definimos {word}")
                    || phrase.starts_with(&format!("the {word} is "))
                    || phrase.starts_with(&format!("{word} is "))
                    || phrase.starts_with(&format!("{word}: ")))
        };
        if self.discarded.as_ref().is_some_and(&resolved) {
            self.discarded = None
        }
        self.pending.retain(|a| !resolved(a));
        if self.current.as_ref().is_some_and(resolved) {
            self.current = self.pending.pop_front();
        }
        // Never attribute a sales signal to our own channel. Keep consent alerts above.
        let speaker = last["speaker"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if self.paused
            || matches!(
                speaker.as_str(),
                "yo" | "me" | "vendedor" | "seller" | "mic" | "microphone" | "local" | "asesor"
            )
        {
            return;
        }
        if segments.iter().rev().nth(1).is_some_and(|s| {
            s["speaker"] == last["speaker"]
                && s["id"] != last["id"]
                && Self::normalized(s["text"].as_str().unwrap_or("")) == phrase
        }) {
            return;
        }
        let phrase = phrase.trim_start_matches('¿');
        let question = turn.contains('?') || turn.contains('¿');
        let new_signal = match phrase {
            "estamos comparando proveedores"
            | "estamos evaluando otras alternativas"
            | "tenemos otra oferta"
            | "we are comparing vendors"
                if !question =>
            {
                Some((
                    "competition",
                    crate::ui_format!(
                        "¿Qué criterios van a pesar más al comparar las alternativas?",
                        "Which criteria matter most when comparing alternatives?"
                    ),
                ))
            }
            "qué incluye la propuesta"
            | "cómo funciona el soporte"
            | "qué incluye el precio"
            | "what is included"
                if question =>
            {
                Some((
                    "open",
                    crate::ui_format!(
                        "Aclara la consulta y pregunta si queda alguna duda.",
                        "Answer the question and check what remains unclear."
                    ),
                ))
            }
            "nos interesa contratar" | "queremos avanzar" if !question => Some((
                "buy",
                crate::ui_format!(
                    "¿Qué paso queda para formalizar la decisión?",
                    "What remains to finalize the decision?"
                ),
            )),
            "cuándo podemos empezar"
            | "cuándo podrían partir"
            | "cuánto demora la implementación"
            | "when can we start" => Some((
                "buy",
                crate::ui_format!(
                    "¿Qué fecha de inicio y qué requisitos deberíamos confirmar?",
                    "What start date and requirements should we confirm?"
                ),
            )),
            "nos pueden mandar una cotización"
            | "me mandas la cotización"
            | "necesitamos una cotización"
            | "send us a quote" => Some((
                "quote",
                crate::ui_format!(
                    "¿Qué alcance, plazo y destinatario incluimos en la cotización?",
                    "What scope, timing and recipient should the quote include?"
                ),
            )),
            "queremos hacer un piloto" | "queremos probarlo" | "we want a pilot" if !question => {
                Some((
                    "pilot",
                    crate::ui_format!(
                        "¿Cómo medirían el éxito del piloto y quién lo evaluaría?",
                        "How would you measure pilot success and who would evaluate it?"
                    ),
                ))
            }
            "nos quedan cinco minutos"
            | "nos queda poco tiempo"
            | "tenemos que cerrar"
            | "se nos acaba el tiempo"
            | "we need to wrap up"
                if !question =>
            {
                Some((
                    "close",
                    crate::ui_format!(
                        "Antes de cerrar, ¿qué acción queda acordada, quién la asume y para cuándo?",
                        "Before we finish, what action is agreed, who owns it and by when?"
                    ),
                ))
            }
            _ => None,
        };
        if let Some((key, text)) = new_signal {
            let topic = format!("signal/{key}");
            self.offer(
                Advice {
                    session: call.into(),
                    topic: topic.clone(),
                    source: source.into(),
                    agenda_version: agenda,
                    evidence_version: version,
                    text,
                },
                call,
                &topic,
                agenda,
            );
            return;
        }
        if question {
            return;
        }
        // Keep a sales prompt for the latest explicit objection only.
        let signal = match phrase {
            "no nos alcanza el presupuesto"
            | "supera nuestro presupuesto"
            | "es demasiado caro"
            | "está muy caro"
            | "se nos escapa del presupuesto"
            | "se sale de nuestro presupuesto"
            | "it is too expensive"
            | "it's too expensive"
            | "it's over our budget" => Some((
                "price",
                crate::ui_format!(
                    "¿Qué presupuesto y qué resultado justificarían la inversión?",
                    "What budget and outcome would justify the investment?"
                ),
            )),
            "el plazo es demasiado largo"
            | "no llegamos a tiempo"
            | "no es una prioridad"
            | "not a priority"
            | "it's not a priority" => Some((
                "timing",
                crate::ui_format!(
                    "¿Qué tendría que cambiar para retomar el proyecto?",
                    "What would need to change to revisit the project?"
                ),
            )),
            "lo decide gerencia"
            | "debo consultarlo con mi jefe"
            | "tengo que consultarlo"
            | "necesito aprobación"
            | "i need approval" => Some((
                "approval",
                crate::ui_format!(
                    "¿Quién más debe participar y qué necesita para decidir?",
                    "Who else needs to be involved and what do they need to decide?"
                ),
            )),
            _ => None,
        };
        if let Some((key, question)) = signal {
            let topic = format!("objection/{key}");
            self.offer(
                Advice {
                    session: call.into(),
                    topic: topic.clone(),
                    source: source.into(),
                    agenda_version: agenda,
                    evidence_version: version,
                    text: question,
                },
                call,
                &topic,
                agenda,
            );
            return;
        }
        let Some(unresolved) = [
            "falta definir: ",
            "queda pendiente: ",
            "necesitamos definir: ",
            "no hemos definido: ",
            "we need to define: ",
            "still pending: ",
            "not yet defined: ",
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
            text: crate::ui_format!(
                "¿Podemos definir {unresolved}?",
                "Can we clarify {unresolved}?"
            ),
        };
        self.offer(item, call, topic, agenda);
    }
}

#[cfg(test)]
mod dialogue_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn explicit_objection_expires_on_the_next_turn() {
        let mut queue = AdviceQueue::default();
        let mut state = json!({"callId":"c","transcriptVersion":1,"segments":[{"id":"a","text":"Es demasiado caro."}]});
        queue.sync_review(Some("c"), &state);
        assert_eq!(queue.current.as_ref().unwrap().topic, "objection/price");
        state["transcriptVersion"] = json!(2);
        state["segments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"b","text":"No es demasiado caro."}));
        queue.sync_review(Some("c"), &state);
        assert!(queue.current.is_none());
    }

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

#[test]
fn commercial_cues_require_a_matching_external_turn() {
    for (speaker, phrase, expected) in [
        ("yo", "¿Cuándo podemos empezar?", None),
        ("Ana", "No queremos hacer un piloto.", None),
        ("Ana", "¿Está muy caro?", None),
        ("Ana", "Está muy caro.", Some("objection/price")),
        ("Ana", "¿Cuándo podrían partir?", Some("signal/buy")),
        ("Ana", "Queremos hacer un piloto.", Some("signal/pilot")),
        (
            "Ana",
            "¿Nos pueden mandar una cotización?",
            Some("signal/quote"),
        ),
        ("Ana", "Se nos acaba el tiempo.", Some("signal/close")),
    ] {
        let mut q = AdviceQueue::default();
        let state = serde_json::json!({"callId":"s","transcriptVersion":1,"segments":[{"id":"a","speaker":speaker,"text":phrase}]});
        q.sync_review(Some("s"), &state);
        assert_eq!(
            q.current.as_ref().map(|a| a.topic.as_str()),
            expected,
            "{phrase}"
        );
    }
}

#[cfg(test)]
mod beta_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn labelled_dialogues() {
        let groups: &[(&str, &[&str])] = &[
            (
                "objection/price",
                &[
                    "Es demasiado caro",
                    "No nos alcanza el presupuesto",
                    "Está muy caro",
                    "Supera nuestro presupuesto",
                    "Se nos escapa del presupuesto",
                ],
            ),
            (
                "objection/timing",
                &[
                    "El plazo es demasiado largo",
                    "No llegamos a tiempo",
                    "No es una prioridad",
                    "Not a priority",
                ],
            ),
            (
                "objection/approval",
                &[
                    "Lo decide gerencia",
                    "Necesito aprobación",
                    "Debo consultarlo con mi jefe",
                    "Tengo que consultarlo",
                ],
            ),
            (
                "signal/competition",
                &[
                    "Estamos comparando proveedores",
                    "Tenemos otra oferta",
                    "Estamos evaluando otras alternativas",
                    "We are comparing vendors",
                ],
            ),
            (
                "signal/buy",
                &[
                    "¿Cuándo podemos empezar?",
                    "Queremos avanzar",
                    "Nos interesa contratar",
                    "¿Cuánto demora la implementación?",
                ],
            ),
            (
                "signal/open",
                &[
                    "¿Qué incluye la propuesta?",
                    "¿Cómo funciona el soporte?",
                    "¿Qué incluye el precio?",
                    "What is included?",
                ],
            ),
            (
                "signal/close",
                &[
                    "Se nos acaba el tiempo",
                    "Nos quedan cinco minutos",
                    "Tenemos que cerrar",
                    "Nos queda poco tiempo",
                ],
            ),
            (
                "signal/pilot",
                &[
                    "Queremos hacer un piloto",
                    "Queremos probarlo",
                    "We want a pilot",
                ],
            ),
            (
                "signal/quote",
                &[
                    "Necesitamos una cotización",
                    "¿Me mandas la cotización?",
                    "Send us a quote",
                ],
            ),
            (
                "consentimiento",
                &[
                    "Detengan la grabación",
                    "No quiero que me graben",
                    "Stop recording",
                ],
            ),
            (
                "",
                &[
                    "¿Está muy caro?",
                    "No está muy caro",
                    "Si queremos avanzar",
                    "No queremos probarlo",
                    "Quizás lo decide gerencia",
                    "No necesito aprobación",
                    "Está muy caro pero lo resolvimos",
                    "El precio ya está definido",
                    "No tenemos otra oferta",
                    "Si tuviéramos otro proveedor",
                    "Podría ser",
                    "¿Tenemos que cerrar?",
                ],
            ),
        ];
        let mut stats = std::collections::BTreeMap::<&str, [usize; 3]>::new();
        for &(topic, lines) in groups {
            for line in lines {
                let mut q = AdviceQueue::default();
                let s = json!({"callId":"c","transcriptVersion":2,"segments":[{"speaker":"Yo","text":"¿Qué opinas?","id":"0"},{"speaker":"Cliente","text":line,"id":"1"}]});
                q.sync_review(Some("c"), &s);
                let actual = q.current.as_ref().map_or("", |a| {
                    assert_eq!(a.source, "1");
                    a.topic.as_str()
                });
                if actual == topic {
                    stats.entry(topic).or_default()[0] += 1
                } else {
                    if !topic.is_empty() {
                        stats.entry(topic).or_default()[1] += 1
                    }
                    if !actual.is_empty() {
                        let name = groups.iter().find(|(k, _)| *k == actual).unwrap().0;
                        stats.entry(name).or_default()[2] += 1
                    }
                }
            }
        }
        println!("classified (correct,miss,false) {stats:?}");
        assert!(stats.values().all(|v| v[1..] == [0, 0]));
    }
    #[test]
    fn interruption_and_stress() {
        let mut q = AdviceQueue::default();
        let mut state = json!({"callId":"A","segments":[]});
        let mut times = Vec::new();
        let mut peak = 0;
        for n in 1..=5000 {
            let line = match n % 5 {
                0 => "Está muy caro",
                1 => "Debo consultarlo con mi jefe",
                2 => "Queremos hacer un piloto",
                3 => "Gracias",
                _ => "Qué bien",
            };
            state["transcriptVersion"] = json!(n);
            state["segments"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":n.to_string(),"speaker":"Cliente","text":line}));
            q.sync_review(Some("A"), &state);
            peak = peak.max(q.pending_len());
            times.push(q.decision_micros);
        }
        times.sort();
        println!(
            "5000 turns p95={}us max={}us peak_pending={peak}",
            times[4750], times[4999]
        );
        assert!(peak <= 3);
        q.next();
        assert!(q.can_undo());
        q.undo();
        assert!(q.current.is_some());
        q.toggle_pause();
        assert!(q.current.is_none());
        state["transcriptVersion"] = json!(5002);
        state["segments"].as_array_mut().unwrap().extend([
            json!({"id":"alert","text":"Stop recording"}),
            json!({"id":"after","text":"Está muy caro"}),
        ]);
        q.sync_review(Some("A"), &state);
        assert_eq!(q.current.unwrap().source, "alert");
    }
}
