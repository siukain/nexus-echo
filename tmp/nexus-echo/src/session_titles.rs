//! Resolve Codex's local session names without loading transcripts.
use std::{collections::{HashMap, HashSet}, io::{BufRead, BufReader}, path::Path};

pub fn read_titles(path:&Path, ids:&HashSet<String>) -> HashMap<String,String> {
    let mut names=HashMap::new();
    let Ok(file)=std::fs::File::open(path) else {return names};
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if line.len()>65536 {continue}
        let Ok(value)=serde_json::from_str::<serde_json::Value>(&line) else {continue};
        let Some(id)=value["id"].as_str().filter(|id|ids.contains(*id)) else {continue};
        if let Some(name)=value["thread_name"].as_str().map(str::trim).filter(|s|!s.is_empty()) {
            names.insert(id.to_owned(),name.chars().take(180).collect());
        }
    }
    names
}

pub fn codex_index() -> Option<std::path::PathBuf> {
    std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from)
        .or_else(||std::env::var_os("USERPROFILE").map(|p|std::path::PathBuf::from(p).join(".codex")))
        .or_else(||std::env::var_os("HOME").map(|p|std::path::PathBuf::from(p).join(".codex")))
        .map(|p|p.join("session_index.jsonl"))
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn resolves_latest_matching_name_and_ignores_invalid() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("index");
        std::fs::write(&path,"{\"id\":\"a\",\"thread_name\":\"Anterior\"}\ninvalid\n{\"id\":\"b\",\"thread_name\":\"Otro\"}\n{\"id\":\"a\",\"thread_name\":\"Título actualizado\"}\n").unwrap();
        let result=read_titles(&path,&HashSet::from(["a".to_owned()]));
        assert_eq!(result.get("a").map(String::as_str),Some("Título actualizado"));assert!(!result.contains_key("b"));
    }
}
