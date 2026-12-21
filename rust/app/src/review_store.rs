use super::model::{self, array, string, units};
use crate::store::data as data_policy;
use chrono::Utc;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};
use tempfile::NamedTempFile;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

static EMBEDDED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?si)<script[^>]+id=["']meeting-agenda["'][^>]*>(.*?)</script>"#)
        .expect("static agenda regex")
});
static SCRUB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?si)<script\b[^>]*>.*?</script>|<style\b[^>]*>.*?</style>")
        .expect("static agenda regex")
});
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]+>").expect("static agenda regex"));
static SPACING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\n[\s\u{feff}]*\n").expect("static agenda regex"));
static SLUG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^a-z0-9]+").expect("static agenda regex"));

const COVERAGE: &str = "Captura disponible; completitud y hablantes sujetos a validación.";

#[derive(Clone)]
pub struct ReviewStore {
    inner: Arc<Directories>,
}

struct Directories {
    reviews: PathBuf,
    agendas: PathBuf,
    lock: Mutex<()>,
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(super) fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

fn js_space(ch: char) -> bool {
    (ch.is_whitespace() && ch != '\u{85}') || ch == '\u{feff}'
}

fn spoken_line(line: &str) -> Option<(&str, &str)> {
    let (speaker, text) = line.split_once(':')?;
    if speaker.is_empty() || model::length(speaker) > 80 || text.is_empty() {
        return None;
    }
    let trimmed = text.trim_start_matches(js_space);
    let spoken = if trimmed.is_empty() {
        let last = text.chars().next_back()?;
        &text[text.len() - last.len_utf8()..]
    } else {
        trimmed
    };
    (!spoken.contains(['\r', '\u{2028}', '\u{2029}'])).then_some((speaker, spoken))
}

fn normalized(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

fn is_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f' | b'-'))
}

fn valid_file(path: &str) -> Option<&str> {
    path.strip_suffix(".json").filter(|id| is_id(id))
}

fn state_default(id: &str) -> Value {
    json!({"callId":id,"agenda":null,"agendaVersion":0,"agendaSource":null,"transcriptVersion":0,
        "captureGaps":[],"processedChunks":[],"coverage":COVERAGE,
        "workflow":{"phase":"prepare","startedAt":null,"elapsedMs":0,"running":false,"progress":{}},"segments":[],"reviews":[]})
}

fn write_atomic(path: &Path, state: &Value) -> Result<(), String> {
    let parent = path.parent().ok_or("Directorio inválido")?;
    let mut file = NamedTempFile::new_in(parent).map_err(err)?;
    serde_json::to_writer_pretty(file.as_file_mut(), state).map_err(err)?;
    file.as_file().sync_all().map_err(err)?;
    file.persist(path).map_err(err)?;
    Ok(())
}

fn rows<'a>(v: &'a Value, key: &str) -> Vec<&'a str> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item[key].as_str())
        .collect()
}

fn utf16_prefix(s: &str, chars: usize) -> String {
    String::from_utf16_lossy(&s.encode_utf16().take(chars).collect::<Vec<_>>())
}

fn apply_agenda(state: &mut Value, agenda: Value, source: Option<&str>) -> Result<(), String> {
    model::unique_objectives(&agenda)?;
    let old = &state["agenda"]["objectives"];
    let next = &agenda["objectives"];
    let next_ids = rows(next, "id").into_iter().map(units).collect();
    let next_texts = rows(next, "text").into_iter().map(units).collect();
    let (old_ids, old_texts) = (
        rows(old, "id").into_iter().map(units).collect(),
        rows(old, "text").into_iter().map(units).collect(),
    );
    let progress = state["workflow"]["progress"]
        .as_object_mut()
        .ok_or("Progreso inválido")?;
    let keys = data_policy::preserved_progress_keys(
        progress.keys().map(|s| units(s)).collect(),
        next_ids,
        next_texts,
        old_ids,
        old_texts,
    )?;
    progress.retain(|key, _| {
        keys.iter()
            .any(|k| k.iter().copied().eq(key.encode_utf16()))
    });
    if let Some(locks) = state["workflow"].get_mut("manualLocks").and_then(Value::as_object_mut) { locks.retain(|key, _| keys.iter().any(|k| k.iter().copied().eq(key.encode_utf16()))); }
    state["agenda"] = agenda;
    state["agendaSource"] = json!(source);
    increment(state, "agendaVersion");
    Ok(())
}

fn increment(state: &mut Value, key: &str) {
    state[key] = if let Some(count) = state[key].as_u64().and_then(|n| n.checked_add(1)) {
        json!(count)
    } else {
        json!(state[key].as_f64().unwrap_or_default() + 1.0)
    };
}

fn append_entry(state: &mut Value, entry: &Value) -> Result<bool, String> {
    let key = fingerprint(entry);
    let segments = state["segments"]
        .as_array_mut()
        .ok_or("Segmentos inválidos")?;
    if segments.iter().any(|item| item["id"] == key) {
        return Ok(false);
    }
    let mut segment = entry.clone();
    model::object(&segment)?;
    segment["id"] = json!(key);
    segment["origin"] = json!("captura");
    segments.push(segment);
    increment(state, "transcriptVersion");
    Ok(true)
}

pub(super) fn js_json(value: &Value) -> String {
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Number(n) => {
                out.push_str(&crate::js::number_to_string(n.as_f64().unwrap_or_default()))
            }
            Value::Array(values) => {
                out.push('[');
                for (i, value) in values.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(value, out);
                }
                out.push(']');
            }
            Value::Object(values) => {
                let index = |key: &str| {
                    key.parse::<u32>()
                        .ok()
                        .filter(|n| *n != u32::MAX && n.to_string() == key)
                };
                let mut keys: Vec<_> = values.keys().collect();
                keys.sort_by_key(|key| index(key).unwrap_or(u32::MAX));
                out.push('{');
                for (i, key) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&json!(key).to_string());
                    out.push(':');
                    write(&values[*key], out);
                }
                out.push('}');
            }
            _ => out.push_str(&v.to_string()),
        }
    }
    let mut output = String::new();
    write(value, &mut output);
    output
}

pub(super) fn fingerprint(value: &Value) -> String {
    format!("{:x}", Sha256::digest(js_json(value).as_bytes()))
}

impl ReviewStore {
    pub fn new(directory: PathBuf, agendas: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&directory).map_err(err)?;
        fs::create_dir_all(&agendas).map_err(err)?;
        Ok(Self {
            inner: Arc::new(Directories {
                reviews: directory,
                agendas,
                lock: Mutex::new(()),
            }),
        })
    }
    fn path(&self, id: &str) -> Result<PathBuf, String> {
        if !is_id(id) {
            return Err("ID inválido".into());
        }
        Ok(self.inner.reviews.join(format!("{id}.json")))
    }
    pub fn load(&self, id: &str) -> Result<Value, String> {
        let path = self.path(id)?;
        match fs::read(path) {
            Ok(bytes) => model::state(&serde_json::from_slice(&bytes).map_err(err)?, true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(state_default(id)),
            Err(error) => Err(err(error)),
        }
    }
    fn save_unlocked(&self, state: &Value) -> Result<(), String> {
        model::state(state, false)?;
        write_atomic(&self.path(string(&state["callId"])?)?, state)
    }
    pub fn save(&self, state: &Value) -> Result<(), String> {
        let _guard = self.inner.lock.lock().map_err(err)?;
        self.save_unlocked(state)
    }
    pub fn transaction<T>(
        &self,
        id: &str,
        edit: impl FnOnce(&mut Value) -> Result<(T, bool), String>,
    ) -> Result<T, String> {
        let _guard = self.inner.lock.lock().map_err(err)?;
        let mut state = self.load(id)?;
        let (result, changed) = edit(&mut state)?;
        if changed {
            self.save_unlocked(&state)?;
        }
        Ok(result)
    }
    pub fn mark_processed(&self, id: &str, chunk: &str) -> Result<(), String> {
        self.transaction(id, |s| {
            let entries = s["processedChunks"]
                .as_array_mut()
                .ok_or("Bloques inválidos")?;
            if entries.iter().any(|existing| existing == chunk) {
                return Ok(((), false));
            }
            entries.push(json!(chunk));
            Ok(((), true))
        })
    }
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let _guard = self.inner.lock.lock().map_err(err)?;
        match fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(err(error)),
        }
    }
    pub fn append(&self, id: &str, entry: &Value) -> Result<(), String> {
        self.transaction(id, |s| Ok(((), append_entry(s, entry)?)))
    }
    pub fn append_capture(&self, id: &str, chunk: &str, entries: &[Value]) -> Result<bool, String> {
        self.transaction(id, |s| {
            if !chunk.is_empty()
                && array(&s["processedChunks"])?
                    .iter()
                    .any(|entry| entry == chunk)
            {
                return Ok((false, false));
            }
            let mut changed = false;
            for entry in entries {
                changed |= append_entry(s, entry)?;
            }
            if !chunk.is_empty() {
                s["processedChunks"]
                    .as_array_mut()
                    .ok_or("Bloques inválidos")?
                    .push(json!(chunk));
                changed = true;
            }
            Ok((true, changed))
        })
    }
    pub fn capture_gap(&self, id: &str, input: &Value) -> Result<(), String> {
        let gap = model::gap(input, true)?;
        self.transaction(id, |s| {
            let gaps = s["captureGaps"]
                .as_array_mut()
                .ok_or("Intervalos inválidos")?;
            if gaps.iter().any(|g| g["id"] == gap["id"]) {
                return Ok(((), false));
            }
            gaps.push(gap);
            let coverage = data_policy::capture_gap_coverage(
                gaps.iter()
                    .filter_map(|v| v["channel"].as_str().map(units))
                    .collect(),
                gaps.iter().filter_map(|v| v["startMs"].as_f64()).collect(),
                gaps.iter().filter_map(|v| v["endMs"].as_f64()).collect(),
                gaps.iter()
                    .filter_map(|v| v["reason"].as_str().map(units))
                    .collect(),
            )?;
            s["coverage"] = json!(String::from_utf16_lossy(&coverage));
            increment(s, "transcriptVersion");
            Ok(((), true))
        })
    }
    pub fn agenda(&self, id: &str, value: &Value, source: Option<&str>) -> Result<Value, String> {
        let agenda = model::agenda(value)?;
        self.transaction(id, |s| {
            apply_agenda(s, agenda, source)?;
            Ok((s.clone(), true))
        })
    }
    pub fn save_agenda(&self, id: &str, value: &Value) -> Result<Value, String> {
        let agenda = model::agenda(value)?;
        model::unique_objectives(&agenda)?;
        let normal = normalized(string(&agenda["client"])?);
        let mut slug = SLUG.replace_all(&normal, "-").into_owned();
        slug.truncate(slug.len().min(70));
        if slug.is_empty() {
            slug.push_str("pauta");
        }
        let name = format!(
            "{slug}-{}-{}.json",
            Utc::now().timestamp_millis(),
            &Uuid::new_v4().to_string()[..8]
        );
        let file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(self.inner.agendas.join(&name))
            .map_err(err)?;
        serde_json::to_writer_pretty(file, &agenda).map_err(err)?;
        self.agenda(id, &agenda, Some(&name))
    }
    pub fn import(&self, id: &str, text: &str, coverage: &str) -> Result<Value, String> {
        if js_trim(text).is_empty() || model::length(text) > 2_000_000 {
            return Err("Transcripción vacía o supera 2 MB".into());
        }
        self.transaction(id, |s| {
            let segments=text.split_inclusive('\n').map(|line| {
                match line.strip_suffix('\n') {
                    Some(line) => line.strip_suffix('\r').unwrap_or(line),
                    None => line,
                }
            })
                .filter(|line| !js_trim(line).is_empty())
                .map(|line| {
                    let (speaker,text)=spoken_line(line).unwrap_or(("Desconocido",line));
                    json!({"id":format!("import-{}",Uuid::new_v4()),"speaker":speaker,"text":text,"origin":"importación"})
                }).collect::<Vec<_>>();
            s["segments"]=json!(segments);
            increment(s,"transcriptVersion");
            s["workflow"]["phase"]=json!("review");
            s["workflow"]["running"]=json!(false);
            s["workflow"]["startedAt"]=Value::Null;
            s["coverage"]=json!(utf16_prefix(coverage,2000));
            Ok((s.clone(),true))
        })
    }
    /// Apply only a completed report for the current immutable versions, under the same
    /// lock as manual workflow updates. Reports are validated against the live evidence.
    pub fn apply_report_progress(&self, id: &str, report_id: &str) -> Result<Value, String> {
        self.transaction(id, |state| {
            let report = state["reviews"].as_array().and_then(|items| items.iter().find(|r| r["id"].as_str()==Some(report_id) && r["status"]=="completed")).cloned().ok_or("Informe no disponible")?;
            if report["agendaVersion"] != state["agendaVersion"] || report["transcriptVersion"] != state["transcriptVersion"] { return Err("Informe desactualizado".into()); }
            let validated = model::report(&report["report"].to_string(), &state["agenda"], &state["segments"])?;
            let mut changes = Vec::new();
            for item in validated["objectiveResults"].as_array().into_iter().flatten() {
                let Some(goal)=item["objectiveId"].as_str() else { continue; };
                if state["workflow"]["manualLocks"][goal]==true { continue; }
                if !item["evidence"].as_array().is_some_and(|e| !e.is_empty()) { continue; }
                let status = match item["status"].as_str() { Some("cumplido")=>"done",Some("parcial")=>"partial",_=>continue };
                if state["workflow"]["progress"][goal] != status { changes.push((goal.to_owned(),status)); }
            }
            let changed=!changes.is_empty();
            for (goal,status) in changes { state["workflow"]["progress"][goal]=json!(status); }
            Ok((state.clone(),changed))
        })
    }
    pub fn workflow(&self, id: &str, value: &Value) -> Result<Value, String> {
        let mut workflow = model::workflow(value)?;
        self.transaction(id, |s| {
            if value.get("manualLocks").is_none() { workflow["manualLocks"] = s["workflow"]["manualLocks"].as_object().map_or(json!({}), |v| json!(v)); }
            let keys = rows(&s["agenda"]["objectives"], "id");
            if model::object(&workflow["progress"])?
                .keys()
                .any(|key| !keys.contains(&key.as_str()))
            {
                return Err("Objetivo de progreso desconocido".into());
            }
            if model::object(&workflow["manualLocks"])?.keys().any(|key| !keys.contains(&key.as_str())) { return Err("Objetivo de bloqueo desconocido".into()); }
            s["workflow"] = workflow;
            Ok((s.clone(), true))
        })
    }
    fn ids(&self) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        for file in fs::read_dir(&self.inner.reviews).map_err(err)? {
            if let Some(id) = valid_file(&file.map_err(err)?.file_name().to_string_lossy()) {
                ids.push(id.to_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }
    // Read-only overview. Transcripts never leave the store on an empty query.
    pub fn workspace(&self, query: &str) -> Result<Value, String> {
        let query = normalized(query);
        let mut rows = Vec::new();
        for id in self.ids()? {
            let s = self.load(&id)?;
            let report = array(&s["reviews"])?.iter().rev().find(|r| {
                r["status"] == "completed" && r["report"].is_object()
                    && r["agendaVersion"] == s["agendaVersion"]
                    && r["transcriptVersion"] == s["transcriptVersion"]
            }).map(|r| &r["report"]).unwrap_or(&Value::Null);
            let timestamp = s["workflow"]["startedAt"].as_f64()
                .filter(|ms| *ms > 1_000_000_000_000.)
                .and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64));
            let updated = || fs::metadata(self.inner.reviews.join(format!("{id}.json")))
                .ok()?.modified().ok().map(chrono::DateTime::<Utc>::from);
            let date = timestamp.or_else(updated).map(|t| t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M").to_string());
            let segments = array(&s["segments"])?;
            let mut matches = Vec::new();
            if !query.is_empty() {
                for segment in segments {
                    let line = segment["text"].as_str().unwrap_or("");
                    if normalized(line).contains(&query) {
                        matches.push(json!({"speaker":segment["speaker"],"text":line}));
                    }
                }
            }
            rows.push(json!({"id":id, "date":date, "updated":timestamp.is_none(),
                "client":s["agenda"]["client"], "summary":report["summary"],
                "commitments":report["commitments"], "matches":matches,
                "segments":segments.len()}));
        }
        rows.sort_by(|a,b| b["date"].as_str().cmp(&a["date"].as_str()));
        Ok(json!(rows))
    }

    pub fn history(&self) -> Result<Value, String> {
        let mut list = Vec::new();
        for id in self.ids()? {
            let s = self.load(&id)?;
            let owner = s["agenda"]["client"]
                .as_str()
                .filter(|x| !x.is_empty())
                .unwrap_or("Sin cliente");
            list.push(
                json!({"callId":s["callId"],"client":owner,"reviews":array(&s["reviews"])?.len(),
                "phase":s["workflow"]["phase"],"startedAt":s["workflow"]["startedAt"]}),
            );
        }
        list.sort_by(|a, b| {
            b["startedAt"]
                .as_f64()
                .unwrap_or_default()
                .total_cmp(&a["startedAt"].as_f64().unwrap_or_default())
        });
        Ok(json!(list))
    }
    pub fn recover_interrupted(&self) -> Result<(), String> {
        for id in self.ids()? {
            self.transaction(&id, |s| {
                let mut changed = false;
                for review in s["reviews"].as_array_mut().ok_or("Revisiones inválidas")? {
                    if matches!(review["status"].as_str(), Some("queued" | "running")) {
                        review["status"] = json!("cancelled");
                        review["error"] =
                            json!("Revisión interrumpida por reinicio; reintenta explícitamente.");
                        changed = true;
                    }
                }
                Ok(((), changed))
            })?;
        }
        Ok(())
    }
    pub fn catalog(&self) -> Result<Value, String> {
        let root = self.inner.agendas.canonicalize().map_err(err)?;
        let mut names = Vec::new();
        for entry in fs::read_dir(root).map_err(err)? {
            let entry = entry.map_err(err)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let allowed = Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "html" | "md" | "txt" | "json"
                    )
                });
            if !allowed {
                continue;
            }
            let meta = entry.metadata().map_err(err)?;
            if meta.is_file() && meta.len() <= 500_000 {
                names.push(name);
            }
        }
        names.sort();
        Ok(json!(
            names
                .iter()
                .map(|name| json!({"id":name,"label":name}))
                .collect::<Vec<_>>()
        ))
    }
    pub fn read_agenda(&self, name: &str, client: &str) -> Result<Value, String> {
        if !array(&self.catalog()?)?
            .iter()
            .any(|item| item["id"] == name)
        {
            return Err("Pauta no disponible".into());
        }
        let root = self.inner.agendas.canonicalize().map_err(err)?;
        let path = root.join(name).canonicalize().map_err(err)?;
        if !path.starts_with(&root) || path == root {
            return Err("Ruta inválida".into());
        }
        let raw = fs::read(path).map_err(err)?;
        let raw = String::from_utf8_lossy(&raw);
        if let Some(embedded) = EMBEDDED.captures(&raw) {
            return model::agenda(&serde_json::from_str(&embedded[1]).map_err(err)?);
        }
        if Path::new(name).extension().is_some_and(|ext| ext == "json") {
            return model::agenda(&serde_json::from_str(&raw).map_err(err)?);
        }
        let scrub = SCRUB.replace_all(&raw, "");
        let text = TAG
            .replace_all(&scrub, "\n")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&");
        let collapsed = SPACING.replace_all(&text, "\n");
        model::agenda(
            &json!({"client":client,"purpose":"descubrimiento","context":js_trim(&collapsed),"objectives":[]}),
        )
    }
    pub fn auto(&self, id: &str, client: &str) -> Result<Value, String> {
        let normalized_client = normalized(client);
        let normalized_client = js_trim(&normalized_client);
        if model::length(normalized_client) < 3 {
            return Ok(json!({"matches":[],"loaded":false}));
        }
        let catalog = self.catalog()?;
        let matches = array(&catalog)?
            .iter()
            .filter(|item| {
                item["label"]
                    .as_str()
                    .is_some_and(|label| normalized(label).contains(normalized_client))
                    || item["id"]
                        .as_str()
                        .and_then(|name| self.read_agenda(name, "").ok())
                        .and_then(|a| a["client"].as_str().map(normalized))
                        .is_some_and(|key| {
                            let key = js_trim(&key);
                            model::length(key) >= 3
                                && (key == normalized_client
                                    || normalized_client.starts_with(&format!("{key} ")))
                        })
            })
            .cloned()
            .collect::<Vec<_>>();
        self.transaction(id, |s| {
            let update = matches.len() == 1 && s["agenda"].is_null();
            if update {
                let source = string(&matches[0]["id"])?;
                apply_agenda(s, self.read_agenda(source, client)?, Some(source))?;
            }
            Ok((json!({"matches":matches,"loaded":update}), update))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_search_only_returns_matching_turns() {
        let root = tempfile::tempdir().unwrap();
        let store = ReviewStore::new(root.path().join("data"), root.path().join("Pautas")).unwrap();
        let id = "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee";
        store.append(id, &json!({"text":"Revisión técnica", "speaker":"Ana", "ts":10})).unwrap();
        store.append(id, &json!({"text":"Otra", "speaker":"Beto", "ts":11})).unwrap();
        let home = store.workspace("").unwrap();
        assert_eq!(home[0]["matches"], json!([]));
        assert!(home[0]["date"].is_string());
        let result = store.workspace("TECNICA").unwrap();
        assert_eq!(result[0]["matches"], json!([{"text":"Revisión técnica","speaker":"Ana"}]));
    }

    #[test]
    fn manual_lock_survives_reload_legacy_update_and_reactivation() {
        let root=tempfile::tempdir().unwrap();
        let store=ReviewStore::new(root.path().join("data"),root.path().join("Pautas")).unwrap();
        let id="eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee";
        store.agenda(id,&json!({"client":"Demo","objectives":[{"id":"a","text":"Meta"}]}),None).unwrap();
        store.workflow(id,&json!({"progress":{"a":"partial"},"manualLocks":{"a":true}})).unwrap();
        assert_eq!(store.load(id).unwrap()["workflow"]["manualLocks"]["a"],true);
        store.workflow(id,&json!({"progress":{"a":"partial"}})).unwrap();
        assert_eq!(store.load(id).unwrap()["workflow"]["manualLocks"]["a"],true);
        store.workflow(id,&json!({"progress":{"a":"partial"},"manualLocks":{"a":false}})).unwrap();
        assert_eq!(store.load(id).unwrap()["workflow"]["manualLocks"]["a"],false);
        assert!(store.workflow(id,&json!({"manualLocks":{"other":true}})).is_err());
    }
    #[test]
    fn captured_chunk_commits_all_valid_entries_and_marker_together() {
        let root = tempfile::tempdir().unwrap();
        let store = ReviewStore::new(root.path().join("data"), root.path().join("Pautas")).unwrap();
        let id = "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee";
        let entry = json!({"speaker":"Cliente","text":"Viernes.","ts":10});
        let invalid = json!({"speaker":"Cliente","text":"","ts":20});
        assert!(
            store
                .append_capture(id, "retry", &[entry.clone(), invalid])
                .is_err()
        );
        let untouched = store.load(id).unwrap();
        assert_eq!(untouched["segments"], json!([]));
        assert_eq!(untouched["processedChunks"], json!([]));
        assert!(
            store
                .append_capture(id, "retry", &[entry.clone(), entry])
                .unwrap()
        );
        assert!(!store.append_capture(id, "retry", &[]).unwrap());
        assert!(store.append_capture(id, "silence", &[]).unwrap());
        let state = store.load(id).unwrap();
        assert_eq!(state["transcriptVersion"], 1);
        assert_eq!(state["processedChunks"], json!(["retry", "silence"]));
    }
}





