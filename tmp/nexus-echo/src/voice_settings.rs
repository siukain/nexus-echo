//! Persist shared voice preferences without discarding unrelated settings.
use serde_json::{json,Value};
use std::{path::Path,sync::Mutex};
static LOCK:Mutex<()>=Mutex::new(());

pub fn update(root:&Path,changes:Value)->Result<Value,String> {
    let _guard=LOCK.lock().map_err(|_|crate::i18n::text("No se pudo bloquear la configuración"))?;
    let changes=changes.as_object().ok_or(crate::i18n::text("Configuración inválida"))?;
    std::fs::create_dir_all(root).map_err(|e|e.to_string())?;
    let path=root.join("voice.json");
    let mut config=match std::fs::read(&path) {Ok(data)=>serde_json::from_slice::<Value>(&data).map_err(|_|crate::i18n::text("Configuración de voz inválida"))?,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>json!({"mode":"local","model":"gpt-realtime-2.1","voice":"marin","language":"es"}),Err(e)=>return Err(e.to_string())};
    let object=config.as_object_mut().ok_or(crate::i18n::text("Configuración de voz inválida"))?;
    for (key,value) in changes {
        let valid=match key.as_str() {
            "mode"=>value.as_str().is_some_and(|v|matches!(v,"local"|"realtime")),
            "voice"=>value.as_str().is_some_and(|v|matches!(v,"marin"|"cedar"|"alloy"|"ash"|"ballad"|"coral"|"echo"|"sage"|"shimmer"|"verse")),
            "language"=>value.as_str().is_some_and(|v|matches!(v,"es"|"en"|"pt"|"fr"|"de")),
            "speed"=>value.as_f64().is_some_and(|v|(0.25..=1.5).contains(&v)),
            "personality"=>value.as_str().is_some_and(|v|v.chars().count()<=300&&!v.chars().any(|c|c.is_control())),
            _=>false,
        };
        if !valid {return Err(crate::i18n::text("Ajuste de voz inválido").into())} object.insert(key.clone(),value.clone());
    }
    let mut tmp=tempfile::NamedTempFile::new_in(root).map_err(|e|e.to_string())?;
    serde_json::to_writer(tmp.as_file_mut(),&config).map_err(|e|e.to_string())?;
    tmp.as_file().sync_all().map_err(|e|e.to_string())?;
    tmp.persist(path).map_err(|e|e.to_string())?;
    Ok(config)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn update_preserves_voice_language_and_custom_style() {
        let dir=tempfile::tempdir().unwrap();
        update(dir.path(),json!({"mode":"realtime","voice":"cedar","language":"fr","speed":1.15,"personality":"Calm and warm"})).unwrap();
        let v=update(dir.path(),json!({"voice":"marin"})).unwrap();
        assert_eq!(v["language"],"fr");assert_eq!(v["speed"],1.15);assert_eq!(v["personality"],"Calm and warm");
        assert!(update(dir.path(),json!({"speed":2.0})).is_err());
        assert!(update(dir.path(),json!({"personality":"line\nbreak"})).is_err());
        let saved:Value=serde_json::from_slice(&std::fs::read(dir.path().join("voice.json")).unwrap()).unwrap();assert_eq!(saved,v);
    }
}
