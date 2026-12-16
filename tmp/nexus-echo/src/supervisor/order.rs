//! A worker owns exactly one event stream. EOF is out of band. Never let a
//! duplicate terminal event or an older generation change a newer recording.
#[derive(Default)]
pub(super) struct EventOrder {
    generation: Option<String>,
    last: u64,
    elapsed_ms: u64,
    recording: Option<String>,
}
impl EventOrder {
    pub(super) fn accept(&mut self, value: &serde_json::Value) -> bool {
        if value["event"] == "disconnected" {
            return true;
        }
        let (Some(seq), Some(generation), Some(ms)) = (
            value["sequence"].as_u64(),
            value["generation"].as_str(),
            value["elapsed_ms"].as_u64(),
        ) else {
            return false;
        };
        if seq <= self.last
            || ms < self.elapsed_ms
            || self
                .generation
                .as_deref()
                .is_some_and(|id| id != generation)
        {
            return false;
        }
        if let Some(id) = value["recording_id"].as_str() {
            if self.recording.as_deref().is_some_and(|prev| prev != id) {
                return false;
            }
            self.recording.get_or_insert_with(|| id.to_owned());
        }
        self.generation.get_or_insert_with(|| generation.to_owned());
        self.last = seq;
        self.elapsed_ms = ms;
        true
    }
}
#[test]
fn rejects_reordered_duplicate_and_foreign_updates() {
    use serde_json::json;
    let mut events = EventOrder::default();
    let mut v = json!({"generation":"first","recording_id":"a","elapsed_ms":20,"sequence":1,"event":"recording"});
    assert!(events.accept(&v));
    assert!(!events.accept(&v));
    v["sequence"] = json!(2);
    v["generation"] = json!("old");
    assert!(!events.accept(&v));
    v["generation"] = json!("first");
    v["recording_id"] = json!("b");
    assert!(!events.accept(&v));
    v["recording_id"] = json!("a");
    v["elapsed_ms"] = json!(18);
    assert!(!events.accept(&v));
    v["elapsed_ms"] = json!(22);
    v["event"] = json!("stopped");
    assert!(events.accept(&v));
    assert!(!events.accept(&v));
}
