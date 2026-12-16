#![forbid(unsafe_code)]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{SecondsFormat, Utc};
use serde::Serializer;
use serde::ser::SerializeMap;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::companion;
#[allow(dead_code)]
#[path = "../../copilot-store-data-rs/src/port.rs"]
pub(crate) mod data;

const MEMORY_LISTS: [&str; 5] = ["needs", "objections", "agreements", "nextSteps", "unknowns"];

pub struct CopilotStore {
    directory: PathBuf,
}

pub fn new_call() -> Value {
    json!({
        "id": Uuid::new_v4().to_string(),
        "startedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        "context": "",
        "clientLabel": null,
        "memory": empty_memory(),
        "support": null,
        "transcript": [],
        "clientKey": "",
        "previousMemory": empty_memory(),
        "previousTranscript": [],
    })
}

impl CopilotStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn load(&self) -> Value {
        self.load_saved().unwrap_or_else(new_call)
    }

    fn load_saved(&self) -> Option<Value> {
        let path = self.directory.join("current.json");
        let mut saved = read_optional(&path).ok().flatten()?;
        if !saved["id"].as_str().is_some_and(valid_id) || !saved["context"].is_string() {
            return None;
        }
        let transcript = saved["transcript"].as_array();
        if transcript.is_some_and(|entries| entries.iter().any(Value::is_null)) {
            return None;
        }
        let transcript: Vec<Value> = transcript
            .into_iter()
            .flatten()
            .filter(|entry| {
                entry["speaker"].is_string()
                    && entry["text"].is_string()
                    && entry["ts"].is_number()
                    && data::valid_transcript_entry(
                        entry["speaker"].clone(),
                        entry["text"].clone(),
                        entry["ts"].clone(),
                    )
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        saved["memory"] = normalize_memory(&saved["memory"])?;
        saved["transcript"] = Value::Array(transcript);
        if saved["clientKey"].as_str().is_none_or(str::is_empty) {
            saved["clientKey"] = json!("");
        }
        saved["previousMemory"] =
            normalize_memory(&saved["previousMemory"]).unwrap_or_else(empty_memory);
        saved["previousTranscript"] = string_tail(saved["previousTranscript"].clone());
        Some(saved)
    }

    pub fn save(&self, call: &Value) -> Result<(), String> {
        write_atomic(&self.directory.join("current.json"), |writer| {
            serde_json::to_writer_pretty(writer, call)
        })
    }

    pub fn archive(&self, call: &Value) -> Result<(), String> {
        let id = call["id"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or("ID de llamada inválido")?;
        write_atomic(&self.directory.join(format!("{id}.json")), |writer| {
            serde_json::to_writer_pretty(writer, call)
        })?;
        let Some(key) = call["clientKey"].as_str().filter(|key| !key.is_empty()) else {
            return Ok(());
        };
        let memory = merge_memories(&call["previousMemory"], &call["memory"])?;
        let transcript = call["transcript"]
            .as_array()
            .ok_or("Transcripción inválida")?;
        let tail = transcript.iter().skip(transcript.len().saturating_sub(12));
        let transcript = tail
            .map(|entry| {
                let speaker = entry["speaker"]
                    .as_str()
                    .ok_or("Entrada de transcripción inválida")?;
                let text = entry["text"]
                    .as_str()
                    .ok_or("Entrada de transcripción inválida")?;
                let units = data::archive_text(text.encode_utf16().collect())?;
                let line = speaker
                    .encode_utf16()
                    .chain(": ".encode_utf16())
                    .chain(units);
                raw_transcript_line(&line.collect::<Vec<_>>())
            })
            .collect::<Result<Vec<_>, _>>()?;
        write_atomic(&self.client_path(key), |writer| {
            let mut serializer = serde_json::Serializer::pretty(writer);
            let mut document = serializer.serialize_map(Some(3))?;
            document.serialize_entry("memory", &memory)?;
            document.serialize_entry("lastCall", id)?;
            document.serialize_entry("transcript", &transcript)?;
            document.end()
        })
    }

    pub fn delete_call(&self, id: &str, clear_client: Option<&str>) -> Result<(), String> {
        if !valid_id(id) {
            return Err("ID inválido".into());
        }
        let archive = self.directory.join(format!("{id}.json"));
        let current_path = self.directory.join("current.json");
        let archived = read_optional(&archive)?;
        let current = read_optional(&current_path)?;
        if let Some(call) = archived.as_ref().or(current.as_ref())
            && call["id"].as_str() == Some(id)
            && let Some(key) = clear_client.filter(|key| !key.is_empty())
        {
            if call["clientKey"].as_str() != Some(key) {
                return Err("Cliente no coincide; no se borró memoria compartida".into());
            }
            remove_if_exists(&self.client_path(key))?;
        }
        if current.is_some_and(|call| call["id"].as_str() == Some(id)) {
            remove_if_exists(&current_path)?;
        }
        remove_if_exists(&archive)
    }

    pub fn expired_call_ids(&self, days: f64) -> Result<Vec<String>, String> {
        if days <= 0.0 || !days.is_finite() {
            return Ok(Vec::new());
        }
        let Some(cutoff) = Duration::try_from_secs_f64(days * 86_400.0)
            .ok()
            .and_then(|age| SystemTime::now().checked_sub(age))
        else {
            return Ok(Vec::new());
        };
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut expired = Vec::new();
        for entry in entries {
            let entry = entry.map_err(display_error)?;
            let path = entry.path();
            let Some(id) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".json"))
                .filter(|name| valid_id(name))
            else {
                continue;
            };
            let mtime = match fs::metadata(&path).and_then(|metadata| metadata.modified()) {
                Ok(mtime) => mtime,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error.to_string()),
            };
            if mtime < cutoff {
                expired.push(id.to_owned());
            }
        }
        expired.sort_unstable();
        Ok(expired)
    }

    pub fn load_client(&self, key: &str) -> Result<Value, String> {
        let bytes = match fs::read(self.client_path(key)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(empty_memory()),
            Err(error) => return Err(error.to_string()),
        };
        parse_memory(&String::from_utf8_lossy(&bytes))
            .ok_or("La memoria del cliente no tiene un formato válido".into())
    }

    pub fn load_client_transcript(&self, key: &str) -> Result<Value, String> {
        let Some(document) = read_optional(&self.client_path(key))? else {
            return Ok(json!([]));
        };
        Ok(string_tail(document["transcript"].clone()))
    }

    fn client_path(&self, key: &str) -> PathBuf {
        let normalized: String = key.nfkc().collect();
        let normalized = normalized.trim_matches(js_space).to_lowercase();
        let hash = Sha256::digest(normalized.as_bytes());
        self.directory
            .join("clients")
            .join(format!("{hash:x}.json"))
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'f' | b'0'..=b'9' | b'-'))
}

fn js_space(ch: char) -> bool {
    ch == '\u{feff}' || (ch.is_whitespace() && ch != '\u{0085}')
}

fn empty_memory() -> Value {
    // The port's constant constructor is infallible.
    companion::empty_memory().unwrap_or_else(|_| {
        json!({"summary":"","needs":[],"objections":[],"agreements":[],"nextSteps":[],"unknowns":[]})
    })
}

fn normalize_memory(value: &Value) -> Option<Value> {
    let encoded = serde_json::to_string(&json!({ "memory": value })).ok()?;
    parse_memory(&encoded)
}

fn parse_memory(encoded: &str) -> Option<Value> {
    let parsed = companion::parse_analysis(encoded.encode_utf16().collect()).ok()??;
    let mut memory = parsed["memory"].clone();
    // The browser can represent isolated UTF-16 units. Keep the surrounding stored
    // text usable when the native API needs a Unicode scalar string.
    memory["summary"] = scalar_text(&memory["summary"]);
    for key in MEMORY_LISTS {
        if let Some(list) = memory[key].as_array_mut() {
            for entry in list {
                *entry = scalar_text(entry);
            }
        }
    }
    Some(memory)
}

fn scalar_text(value: &Value) -> Value {
    if let Some(units) = crate::js::string_units(value) {
        Value::String(String::from_utf16_lossy(&units))
    } else {
        value.clone()
    }
}

fn string_tail(value: Value) -> Value {
    if let Value::Array(values) = value {
        // Only real JSON strings are eligible, including when stored data contains
        // a user object that happens to have the shape of a bridge marker.
        let values = values.into_iter().filter(Value::is_string).collect();
        data::stored_string_tail(Value::Array(values)).unwrap_or_else(|_| json!([]))
    } else {
        json!([])
    }
}

fn merge_memories(previous: &Value, current: &Value) -> Result<Value, String> {
    let units = |value: &Value| {
        value
            .as_str()
            .unwrap_or_default()
            .encode_utf16()
            .collect::<Vec<_>>()
    };
    let list = |value: &Value| {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter(|value| value.is_string())
            .map(units)
            .collect()
    };
    let summary =
        data::preferred_memory_summary(units(&current["summary"]), units(&previous["summary"]))?;
    let mut merged = json!({ "summary": String::from_utf16_lossy(&summary) });
    for key in MEMORY_LISTS {
        let items = data::merge_memory_lists(list(&previous[key]), list(&current[key]))?;
        merged[key] = Value::Array(
            items
                .iter()
                .map(|item| Value::String(String::from_utf16_lossy(item)))
                .collect(),
        );
    }
    Ok(merged)
}

fn raw_transcript_line(units: &[u16]) -> Result<Box<RawValue>, String> {
    let encoded = match String::from_utf16(units) {
        Ok(line) => serde_json::to_string(&line).map_err(display_error)?,
        Err(_) => {
            let (last, prefix) = units
                .split_last()
                .ok_or("Entrada de transcripción inválida")?;
            let prefix = String::from_utf16(prefix).map_err(display_error)?;
            let mut encoded = serde_json::to_string(&prefix).map_err(display_error)?;
            encoded.pop();
            encoded.push_str(&format!("\\u{last:04x}\""));
            encoded
        }
    };
    RawValue::from_string(encoded).map_err(display_error)
}

fn read_optional(path: &Path) -> Result<Option<Value>, String> {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let parsed = serde_json::from_str(&text).or_else(|error| {
                let compatible = replace_isolated_surrogates(&text);
                if compatible == text {
                    Err(error)
                } else {
                    serde_json::from_str(&compatible)
                }
            });
            parsed.map(Some).map_err(display_error)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn replace_isolated_surrogates(text: &str) -> String {
    fn escaped_unit(bytes: &[u8], offset: usize) -> Option<u16> {
        let escape = bytes.get(offset..offset + 6)?.strip_prefix(b"\\u")?;
        let hex = std::str::from_utf8(escape).ok()?;
        u16::from_str_radix(hex, 16).ok()
    }
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut copied = 0;
    let mut output = String::new();
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        match escaped_unit(bytes, at) {
            Some(0xd800..=0xdbff)
                if matches!(escaped_unit(bytes, at + 6), Some(0xdc00..=0xdfff)) =>
            {
                at += 12;
            }
            Some(0xd800..=0xdfff) => {
                output.push_str(&text[copied..at]);
                output.push_str("\\ufffd");
                at += 6;
                copied = at;
            }
            _ => at += 2,
        }
    }
    output.push_str(&text[copied..]);
    output
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> Result<(), serde_json::Error>,
) -> Result<(), String> {
    let directory = path.parent().ok_or("Ruta de almacenamiento inválida")?;
    fs::create_dir_all(directory).map_err(display_error)?;
    let mut temp = NamedTempFile::new_in(directory).map_err(display_error)?;
    write(temp.as_file_mut()).map_err(display_error)?;
    temp.as_file().sync_all().map_err(display_error)?;
    temp.persist(path)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

fn display_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY_ID: &str = "963e2651-0c69-4a9a-b619-856bc68cef27";

    #[test]
    fn legacy_restart_recovers_memory_without_inventing_turns() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(display_error)?;
        let store = CopilotStore::new(root.path());
        fs::write(
            root.path().join("current.json"),
            r#"{"id":"963e2651-0c69-4a9a-b619-856bc68cef27","context":"Piloto","legacy":true,"transcript":[{"speaker":"yo","text":"Hola","ts":42,"origin":"mic"},{"speaker":"cliente","text":"No válida","ts":"43"}],"memory":{"summary":"  Sí ","needs":[" Alcance ","Alcance",17],"objections":[],"agreements":[],"nextSteps":[],"unknowns":[]},"previousTranscript":["Vieja",5,"Última"]}"#,
        ).map_err(display_error)?;
        let snapshot = store.load();
        assert_eq!(snapshot["id"], LEGACY_ID);
        assert_eq!(snapshot["legacy"], true);
        assert_eq!(snapshot["memory"]["summary"], "Sí");
        assert_eq!(snapshot["memory"]["needs"], json!(["Alcance"]));
        assert_eq!(snapshot["clientKey"], "");
        assert_eq!(snapshot["previousMemory"], empty_memory());
        assert_eq!(snapshot["previousTranscript"], json!(["Vieja", "Última"]));
        assert_eq!(
            snapshot["transcript"],
            json!([{"speaker":"yo","text":"Hola","ts":42,"origin":"mic"}])
        );
        store.save(&snapshot)?;
        assert_eq!(CopilotStore::new(root.path()).load(), snapshot);
        Ok(())
    }

    #[test]
    fn archive_keeps_node_client_hash_merges_memory_and_keeps_utf16_boundary() -> Result<(), String>
    {
        let root = tempfile::tempdir().map_err(display_error)?;
        let store = CopilotStore::new(root.path());
        let mut call = new_call();
        let key = " ｐＲＯＹＥＣＴＯ ＯΣ ";
        call["clientKey"] = json!(key);
        call["previousMemory"]["summary"] = json!("Anterior");
        call["previousMemory"]["needs"] = json!(["Estado", "Iteración"]);
        call["memory"]["needs"] = json!(["Estado", "Presupuesto"]);
        call["transcript"] = json!([
            {"speaker":"yo","text":format!("{}🟡", "a".repeat(299)),"ts":0},
            {"speaker":"cliente","text":"Enviar mañana","ts":1}
        ]);
        store.save(&call)?;
        store.archive(&call)?;
        let archived = root
            .path()
            .join("clients")
            .join("23a4dd9401c233117e7ab07384f8e504098422704e7c1c7066fc17ca356980ce.json");
        let encoded = fs::read_to_string(&archived).map_err(display_error)?;
        assert!(encoded.contains("\\ud83d"));
        let memory = store.load_client("proyecto oς")?;
        assert_eq!(memory["summary"], "Anterior");
        assert_eq!(
            memory["needs"],
            json!(["Estado", "Iteración", "Presupuesto"])
        );
        assert_eq!(store.load_client("otro")?, empty_memory());
        let transcript = store.load_client_transcript("proyecto oς")?;
        assert_eq!(transcript[0], format!("yo: {}�", "a".repeat(299)));
        assert_eq!(transcript[1], "cliente: Enviar mañana");
        let id = call["id"].as_str().ok_or("ID ausente")?;
        assert!(store.delete_call(id, Some("proyecto oς")).is_err());
        assert!(archived.exists());
        assert_eq!(store.load()["id"], id);
        store.delete_call(id, Some(key))?;
        assert!(!archived.exists());
        assert_ne!(store.load()["id"], id);
        Ok(())
    }

    #[test]
    fn expires_only_call_archives_and_keeps_unrelated_records() -> Result<(), String> {
        let root = tempfile::tempdir().map_err(display_error)?;
        let store = CopilotStore::new(root.path());
        let mut expired = new_call();
        expired["id"] = json!(LEGACY_ID);
        store.archive(&expired)?;
        let current = new_call();
        store.save(&current)?;
        store.archive(&current)?;
        let old = SystemTime::now() - Duration::from_secs(17 * 86_400);
        for path in ["current.json".to_owned(), format!("{LEGACY_ID}.json")] {
            fs::OpenOptions::new()
                .write(true)
                .open(root.path().join(path))
                .and_then(|file| file.set_modified(old))
                .map_err(display_error)?;
        }
        assert_eq!(store.expired_call_ids(0.0)?, Vec::<String>::new());
        assert_eq!(store.expired_call_ids(14.0)?, [LEGACY_ID]);
        store.delete_call(LEGACY_ID, None)?;
        assert_eq!(store.load()["id"], current["id"]);
        assert!(store.delete_call("../outside", None).is_err());
        Ok(())
    }
}
