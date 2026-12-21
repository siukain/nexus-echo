use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(super) type Edits = [Option<String>; 4];
#[derive(Default)]
pub(super) struct Drafts {
    path: Option<PathBuf>,
    pub previous: Vec<PathBuf>,
    pub failed: bool,
    pub confirm: Option<PathBuf>,
}
fn key(v: &Value) -> String {
    Sha256::digest(v.to_string())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn read(path: &Path) -> io::Result<Edits> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
impl Drafts {
    pub fn load(&mut self, root: &Path, state: &Value) -> Edits {
        *self = Self::default();
        let Some(report) = current_report(state) else {
            return Default::default();
        };
        if !state["callId"].is_string() {
            return Default::default();
        }
        // Windows persist uses a native rename; preserve extended paths for deep profiles.
        #[cfg(windows)]
        let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
        let dir = root.join("drafts").join(key(&state["callId"]));
        let path = dir.join(format!(
            "{}.json",
            key(&json!([
                revision(state),
                state["agendaVersion"],
                state["transcriptVersion"],
                report
            ]))
        ));
        self.previous = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p != &path
                    && p.extension().is_some_and(|s| s == "json")
                    && p.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            })
            .collect();
        self.previous
            .sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
        self.path = Some(path.clone());
        read(&path).unwrap_or_else(|e| {
            self.failed = e.kind() != io::ErrorKind::NotFound;
            Default::default()
        })
    }
    pub fn save(&mut self, edits: &Edits) {
        self.confirm = None;
        let Some(path) = &self.path else {
            self.failed = true;
            return;
        };
        let result = (|| -> io::Result<()> {
            let dir = path.parent().unwrap();
            fs::create_dir_all(dir)?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&serde_json::to_vec(edits)?)?;
            file.as_file().sync_all()?;
            file.persist(path).map_err(|e| e.error)?;
            Ok(())
        })();
        self.failed = result.is_err()
    }
    pub fn discard(&mut self, path: &Path) {
        if !self.previous.iter().any(|p| p == path) {
            return;
        }
        if self.confirm.as_deref() != Some(path) {
            self.confirm = Some(path.to_owned());
            return;
        }
        if fs::remove_file(path).is_ok() {
            self.previous.retain(|p| p != path)
        } else {
            self.failed = true
        }
        self.confirm = None;
    }
    pub fn export(&self, path: &Path) -> Option<String> {
        if !self.previous.iter().any(|p| p == path) {
            return None;
        }
        let edits = read(path).ok()?;
        Some(
            edits
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n\n———\n\n"),
        )
    }
}
pub(super) fn revision(s: &Value) -> Option<&str> {
    entries(&s["reviews"])
        .iter()
        .rev()
        .find(|r| r["status"] == "completed" && r["stale"] == false && r["report"].is_object())
        .and_then(|r| r["id"].as_str())
}
#[cfg(test)]
#[test]
fn restart_revisions_and_discard() {
    let tmp = tempfile::tempdir().unwrap();
    let mut state = json!({"callId":"../A","agenda":{"client":"Demo"},"reviews":[{"id":"one","status":"completed","stale":false,"report":{}}]});
    let mut store = Drafts::default();
    let mut edits = store.load(tmp.path(), &state);
    edits[1] = Some("Mensaje A".into());
    store.save(&edits);
    assert!(!store.failed, "draft save failed");
    let mut store = Drafts::default();
    assert_eq!(store.load(tmp.path(), &state), edits);
    state["callId"] = json!("B");
    assert!(store.load(tmp.path(), &state)[1].is_none());
    assert!(store.previous.is_empty());
    state["callId"] = json!("../A");
    state["reviews"][0]["id"] = json!("two");
    assert!(store.load(tmp.path(), &state)[1].is_none());
    let old = store.previous[0].clone();
    assert_eq!(store.export(&old).unwrap(), "Mensaje A");
    store.discard(&old);
    assert!(old.exists());
    store.discard(&old);
    assert!(!old.exists());
}
