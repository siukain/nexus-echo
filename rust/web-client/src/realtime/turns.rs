use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::Value;

pub(super) const COMMIT: &str = r#"{"type":"input_audio_buffer.commit"}"#;
pub(super) const CLEAR: &str = r#"{"type":"input_audio_buffer.clear"}"#;

#[derive(Default)]
struct Item {
    partial: String,
    text: Option<String>,
    available: Option<f64>,
}

struct Turn {
    start: f64,
    end: f64,
    item: Option<String>,
    text: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Transcript {
    pub item: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub available: f64,
}

#[derive(Default)]
pub(super) struct Events {
    pub partial: Option<String>,
    pub finals: Vec<Transcript>,
}

#[derive(Default)]
pub(super) struct Observation {
    pub speaking: Option<bool>,
    pub command: Option<&'static str>,
}

pub(super) struct Turns {
    turns: VecDeque<Turn>,
    items: HashMap<String, Item>,
    finished: HashSet<String>,
    speaking: bool,
    reported_speech: Option<bool>,
    buffer_start: f64,
    speech_start: f64,
    last_voice: f64,
}

impl Turns {
    pub fn new(now: f64) -> Self {
        Self {
            turns: VecDeque::new(),
            items: HashMap::new(),
            finished: HashSet::new(),
            speaking: false,
            reported_speech: None,
            buffer_start: now,
            speech_start: 0.0,
            last_voice: 0.0,
        }
    }

    pub fn ready(&mut self, now: f64) {
        self.buffer_start = now;
    }

    pub fn pending(&self) -> bool {
        !self.turns.is_empty()
    }

    pub fn observe(&mut self, samples: &[f32], rate: f64, now: f64) -> Observation {
        let energy = samples
            .iter()
            .map(|&sample| f64::from(sample).powi(2))
            .sum::<f64>();
        if (energy / samples.len() as f64).sqrt() > 0.008 {
            if !self.speaking {
                self.speech_start = now - samples.len() as f64 / rate * 1000.0;
            }
            self.speaking = true;
            self.last_voice = now;
        }
        let active = now - self.last_voice < 800.0;
        let speaking = if self.reported_speech == Some(active) {
            None
        } else {
            self.reported_speech = Some(active);
            Some(active)
        };
        let elapsed = now - self.buffer_start;
        let command = if self.speaking
            && elapsed >= 120.0
            && (now - self.last_voice >= 300.0 || elapsed >= 8000.0)
        {
            self.commit(now)
        } else if !self.speaking && elapsed >= 2000.0 {
            self.buffer_start = now;
            Some(CLEAR)
        } else {
            None
        };
        Observation { speaking, command }
    }

    pub fn commit(&mut self, now: f64) -> Option<&'static str> {
        if !self.speaking || now - self.buffer_start < 120.0 {
            return None;
        }
        self.turns.push_back(Turn {
            start: if self.speech_start == 0.0 || self.speech_start.is_nan() {
                self.buffer_start
            } else {
                self.speech_start
            },
            end: now,
            item: None,
            text: None,
        });
        self.speaking = false;
        self.buffer_start = now;
        Some(COMMIT)
    }

    pub fn event(&mut self, event: Value, now: f64) -> Result<Events, String> {
        let kind = event["type"].as_str().unwrap_or_default();
        let mut output = Events::default();
        match kind {
            "error" | "conversation.item.input_audio_transcription.failed" => {
                let code = event["error"]["code"]
                    .as_str()
                    .filter(|code| !code.is_empty())
                    .unwrap_or(kind);
                return Err(format!("Error de transcripción API: {code}"));
            }
            "input_audio_buffer.committed" => {
                let turn = self
                    .turns
                    .iter_mut()
                    .find(|turn| turn.item.is_none())
                    .ok_or_else(|| {
                        "Commit sin turno local; no se persistió texto incierto".to_owned()
                    })?;
                let item = item_id(&event)?;
                turn.item = Some(item.to_owned());
                turn.text = self.items.get(item).and_then(|item| item.text.clone());
            }
            "conversation.item.input_audio_transcription.delta" => {
                let item = item_id(&event)?;
                if !self.finished.contains(item) {
                    let item = self.items.entry(item.to_owned()).or_default();
                    item.partial
                        .push_str(event["delta"].as_str().unwrap_or_default());
                    output.partial = Some(item.partial.clone());
                }
            }
            "conversation.item.input_audio_transcription.completed" => {
                let id = item_id(&event)?;
                if !self.finished.contains(id) {
                    let item = self.items.entry(id.to_owned()).or_default();
                    let transcript = event["transcript"].as_str().unwrap_or_default().to_owned();
                    item.text = Some(transcript.clone());
                    item.available = Some(now);
                    if let Some(turn) = self
                        .turns
                        .iter_mut()
                        .find(|turn| turn.item.as_deref() == Some(id))
                    {
                        turn.text = Some(transcript);
                    }
                }
            }
            _ => {}
        }
        while self
            .turns
            .front()
            .is_some_and(|turn| turn.item.is_some() && turn.text.is_some())
        {
            let Some(Turn {
                item: Some(item),
                text: Some(text),
                start,
                end,
            }) = self.turns.pop_front()
            else {
                break;
            };
            if self.finished.insert(item.clone()) {
                let available = self
                    .items
                    .get(&item)
                    .and_then(|item| item.available)
                    .unwrap_or(now);
                output.finals.push(Transcript {
                    item,
                    start,
                    end,
                    text,
                    available,
                });
            }
        }
        Ok(output)
    }
}

fn item_id(event: &Value) -> Result<&str, String> {
    event["item_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "Evento realtime sin identificador de turno".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vad_retains_minimum_buffer_silence_limit_and_clear() {
        let mut turns = Turns::new(1000.0);
        let speech = [0.1; 2400];
        let silence = [0.0; 2400];
        assert_eq!(turns.observe(&speech, 24000.0, 1000.0).speaking, Some(true));
        assert_eq!(turns.commit(1119.0), None);
        assert_eq!(turns.observe(&silence, 24000.0, 1299.0).command, None);
        assert_eq!(
            turns.observe(&silence, 24000.0, 1300.0).command,
            Some(COMMIT)
        );
        assert_eq!(
            turns.observe(&silence, 24000.0, 1800.0).speaking,
            Some(false)
        );
        assert_eq!(
            turns.observe(&silence, 24000.0, 3300.0).command,
            Some(CLEAR)
        );
        assert_eq!(
            turns.observe(&speech, 24000.0, 11300.0).command,
            Some(COMMIT)
        );
    }

    #[test]
    fn buffers_early_finals_and_releases_them_only_in_commit_order() {
        let mut turns = Turns::new(1000.0);
        turns.observe(&[0.1; 24], 24000.0, 1000.0);
        turns.commit(1500.0);
        turns.observe(&[0.1; 24], 24000.0, 1700.0);
        turns.commit(2200.0);
        let mut event = |kind, id, text, now| {
            turns
                .event(
                    json!({"type": kind, "item_id":id, "transcript":text, "delta": text}),
                    now,
                )
                .unwrap()
        };
        assert_eq!(
            event(
                "conversation.item.input_audio_transcription.delta",
                "b",
                "Provisional",
                2500.0
            )
            .partial
            .as_deref(),
            Some("Provisional")
        );
        assert!(
            event(
                "conversation.item.input_audio_transcription.completed",
                "b",
                "Segundo",
                2600.0
            )
            .finals
            .is_empty()
        );
        assert!(
            event("input_audio_buffer.committed", "a", "", 2700.0)
                .finals
                .is_empty()
        );
        assert!(
            event("input_audio_buffer.committed", "b", "", 2800.0)
                .finals
                .is_empty()
        );
        let output = event(
            "conversation.item.input_audio_transcription.completed",
            "a",
            "Primero",
            2900.0,
        );
        assert_eq!(
            output
                .finals
                .iter()
                .map(|value| value.text.as_str())
                .collect::<Vec<_>>(),
            ["Primero", "Segundo"]
        );
        assert_eq!(output.finals[0].start, 999.0);
        assert_eq!(output.finals[1].available, 2600.0);
        assert!(
            event(
                "conversation.item.input_audio_transcription.completed",
                "a",
                "Duplicado",
                3000.0
            )
            .finals
            .is_empty()
        );
        assert!(!turns.pending());
        assert!(
            turns
                .event(
                    json!({"type":"input_audio_buffer.committed", "item_id":"z"}),
                    3100.0
                )
                .is_err()
        );
    }
}
