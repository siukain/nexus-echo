//! Pauta y avance manual sobre las rutas existentes del servidor local.
//! El avance manual no es una evaluación automática ni evidencia de cumplimiento.
use serde_json::{json,Value};
use std::sync::Mutex;
static PROGRESS_LOCK:Mutex<()>=Mutex::new(());

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct AgendaChoice { pub id:String, pub label:String }

pub fn catalog(port:u16)->Result<Vec<AgendaChoice>,String> {
    let data=crate::request(port,"GET","/meeting-review/catalog",None)?;
    let items=data.as_array().ok_or(crate::i18n::text("Catálogo de pautas inválido"))?;
    Ok(items.iter().filter_map(|item|Some(AgendaChoice {
        id:item["id"].as_str()?.to_owned(), label:item["label"].as_str()?.to_owned(),
    })).collect())
}

pub fn select(port:u16,id:&str)->Result<Value,String> {
    if id.is_empty() || id.len()>512 {return Err(crate::i18n::text("Pauta inválida").into())}
    crate::request(port,"POST","/meeting-review/current/select",Some(json!({"name":id,"client":""})))
}

/// Accept a structured agenda without reading or writing unrelated files.
pub fn parse_agenda(text:&str)->Result<Value,String> {
    if text.len()>100_000 {return Err(crate::i18n::text("La pauta excede el tamaño permitido").into())}
    let value:Value=if text.trim_start().starts_with('{') {serde_json::from_str(text).map_err(|_|crate::i18n::text("La pauta debe ser un JSON válido"))?} else {
        let mut lines=text.lines().map(str::trim).filter(|s|!s.is_empty());
        let client=lines.next().ok_or(crate::i18n::text("Falta el cliente o proyecto"))?;
        let objectives:Vec<_>=lines.enumerate().map(|(i,line)|json!({"id":format!("objetivo-{}",i+1),"text":line,"priority":2})).collect();
        json!({"client":client,"purpose":"descubrimiento","context":"","objectives":objectives})
    };
    let client=value["client"].as_str().filter(|s|!s.trim().is_empty()).ok_or(crate::i18n::text("Falta el cliente o proyecto"))?;
    let objectives=value["objectives"].as_array().filter(|v|!v.is_empty()&&v.len()<=40).ok_or(crate::i18n::text("La pauta necesita entre 1 y 40 objetivos"))?;
    let mut ids=std::collections::HashSet::new();
    for item in objectives {
        let id=item["id"].as_str().filter(|s|!s.trim().is_empty()).ok_or(crate::i18n::text("Un objetivo no tiene ID"))?;
        if !ids.insert(id) {return Err(crate::i18n::text("Hay objetivos con el mismo ID").into())}
        if item["text"].as_str().is_none_or(|s|s.trim().is_empty()) {return Err(crate::i18n::text("Un objetivo no tiene texto").into())}
    }
    if client.len()>800 {return Err(crate::i18n::text("Cliente demasiado largo").into())}
    Ok(value)
}

pub fn save(port:u16,agenda:Value)->Result<Value,String> {
    crate::request(port,"POST","/meeting-review/current/agenda",Some(agenda))
}

fn workflow_with_progress(state:&Value,id:&str,status:&str)->Result<Value,String> {
    if !matches!(status,"pending"|"partial"|"done") {return Err(crate::i18n::text("Avance inválido").into())}
    let found=state["agenda"]["objectives"].as_array().is_some_and(|items|items.iter().any(|item|item["id"].as_str()==Some(id)));
    if !found {return Err(crate::i18n::text("El objetivo ya no está en la pauta actual").into())}
    let mut workflow=state["workflow"].clone();
    let progress=workflow.get_mut("progress").and_then(Value::as_object_mut).ok_or(crate::i18n::text("Avance no disponible"))?;
    progress.insert(id.to_owned(),json!(status));
    Ok(workflow)
}

pub fn set_progress(port:u16,call:&str,id:&str,status:&str)->Result<Value,String> {
    let _guard=PROGRESS_LOCK.lock().map_err(|_|crate::i18n::text("No se pudo actualizar el avance"))?;
    let path=format!("/meeting-review/{call}");
    let current=crate::request(port,"GET",&path,None)?;
    let mut workflow=workflow_with_progress(&current,id,status)?;
    if !workflow["manualLocks"].is_object() { workflow["manualLocks"] = json!({}); }
    workflow["manualLocks"][id] = json!(true);
    crate::request(port,"POST",&format!("{path}/workflow"),Some(workflow))
}

pub fn closing_message(state: &Value) -> String {
    let pending:Vec<_>=state["agenda"]["objectives"].as_array().into_iter().flatten().filter_map(|o| {
        let id=o["id"].as_str()?;
        if state["workflow"]["progress"][id]=="done" { return None; }
        o["text"].as_str()
    }).collect();
    if pending.is_empty() { crate::i18n::text("Quedan cinco minutos para el cierre.").into() } else { crate::ui_format!("Quedan cinco minutos. Pendientes: {}","Five minutes left. Open items: {}",pending.join(" · ")) }
}
pub fn reactivate(port:u16,call:&str,id:&str)->Result<Value,String> {
    let _guard=PROGRESS_LOCK.lock().map_err(|_|crate::i18n::text("No se pudo actualizar la pauta"))?;
    let path=format!("/meeting-review/{call}");
    let current=crate::request(port,"GET",&path,None)?;
    if !current["agenda"]["objectives"].as_array().is_some_and(|a|a.iter().any(|o|o["id"].as_str()==Some(id))) { return Err(crate::i18n::text("El objetivo ya no está en la pauta").into()); }
    let mut workflow=current["workflow"].clone();
    if !workflow["manualLocks"].is_object() { workflow["manualLocks"]=json!({}); }
    workflow["manualLocks"][id]=json!(false);
    crate::request(port,"POST",&format!("{path}/workflow"),Some(workflow))
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn progress_preserves_other_state_and_rejects_stale_objectives() {
        let state=json!({"agenda":{"objectives":[{"id":"one"},{"id":"two"}]},"workflow":{"phase":"live","elapsedMs":3500,"startedAt":1,"running":true,"progress":{"two":"done"}}});
        let result=workflow_with_progress(&state,"one","partial").unwrap();
        assert_eq!(result["progress"],json!({"one":"partial","two":"done"}));
        assert_eq!(result["phase"],"live");assert_eq!(result["elapsedMs"],3500);assert_eq!(result["running"],true);
        assert!(workflow_with_progress(&state,"unknown","done").is_err());
        assert!(workflow_with_progress(&state,"one","invented").is_err());
    }
    #[test] fn rejects_unusable_or_duplicate_goals_before_saving() {
        assert!(parse_agenda(r#"{"client":"Demo","objectives":[{"id":"a","text":"Presupuesto"}]}"#).is_ok());
        assert!(parse_agenda(r#"{"client":"Demo","objectives":[]}"#).is_err());
        assert!(parse_agenda(r#"{"client":"Demo","objectives":[{"id":"a","text":"Uno"},{"id":"a","text":"Dos"}]}"#).is_err());
        let simple=parse_agenda("Cliente\nRevisar avances\nAcordar próximos pasos").unwrap();assert_eq!(simple["client"],crate::i18n::text("Cliente"));assert_eq!(simple["objectives"].as_array().unwrap().len(),2);
    }
}

/// Per-session guard for asynchronous evaluations. Manual changes invalidate in-flight work.
#[derive(Default)]
pub struct EvaluationGuard { revisions: std::collections::HashMap<String,u64>, locked: std::collections::HashSet<String> }
impl EvaluationGuard {
    pub fn revision(&self,id:&str)->u64 { *self.revisions.get(id).unwrap_or(&0) }
    pub fn manual(&mut self,id:&str) { *self.revisions.entry(id.to_owned()).or_default() += 1; self.locked.insert(id.to_owned()); }
    #[allow(dead_code)]
    pub fn reactivate(&mut self,id:&str) { *self.revisions.entry(id.to_owned()).or_default() += 1; self.locked.remove(id); }
    #[allow(dead_code)]
    pub fn automatic(&self,state:&Value,id:&str,status:&str,revision:u64,segment_id:&str,quote:&str)->Result<Value,String> {
        if state["workflow"]["manualLocks"][id] == true || self.locked.contains(id) || self.revision(id)!=revision {return Err(crate::i18n::text("Evaluación obsoleta o bloqueada").into())}
        if quote.trim().is_empty() || !state["segments"].as_array().is_some_and(|segments| segments.iter().any(|s| s["id"].as_str()==Some(segment_id) && s["text"].as_str().is_some_and(|t|t.contains(quote)))) {return Err(crate::i18n::text("Falta evidencia verificable").into())}
        workflow_with_progress(state,id,status)
    }
}

#[cfg(test)] mod dynamic_tests {
 use super::*;
 #[test] fn five_goals_and_late_response() {
  let mut state=json!({"agenda":{"objectives":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"budget"},{"id":"e"}]},"segments":[{"id":"s1","text":"El presupuesto es 100"}],"workflow":{"progress":{"a":"done","b":"done","c":"done"}}});
  let mut guard=EvaluationGuard::default();
  let count=|s:&Value| s["workflow"]["progress"].as_object().unwrap().values().filter(|v|**v=="done").count();
  assert_eq!(count(&state),3);
  assert!(guard.automatic(&state,"budget","done",0,"s1","¿Presupuesto?").is_err());
  state["workflow"]=guard.automatic(&state,"budget","done",0,"s1","presupuesto es 100").unwrap();
  assert_eq!(count(&state),4);
  let mut persisted=state.clone(); persisted["workflow"]["manualLocks"]=json!({"budget":true});
  assert!(EvaluationGuard::default().automatic(&persisted,"budget","done",0,"s1","presupuesto es 100").is_err());
  let old=guard.revision("budget"); guard.manual("budget");
  state["workflow"]=workflow_with_progress(&state,"budget","partial").unwrap();
  assert_eq!(count(&state),3);
  assert!(guard.automatic(&state,"budget","done",old,"s1","presupuesto es 100").is_err());
  state["agenda"]=Value::Null;
  assert!(guard.automatic(&state,"budget","done",guard.revision("budget"),"s1","presupuesto es 100").is_err());
 }
}





#[cfg(test)] mod reminder_tests {
 use super::*;
 #[test] fn reminder_lists_only_uncovered_goals() {
  let state=json!({"agenda":{"objectives":[{"id":"a","text":"Alcance"},{"id":"b","text":"Precio"}]},"workflow":{"progress":{"a":"done","b":"partial"}}});
  let msg=closing_message(&state); assert!(msg.contains("Precio")); assert!(!msg.contains("Alcance"));
 }
}
