use regex::Regex;
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::LazyLock};

#[path = "../../meeting-review-evidence-rs/src/port.rs"]
mod evidence;

const INVALID: &str = "Formato inválido";
const PURPOSES: &[&str] = &[
    "descubrimiento",
    "propuesta",
    "negociacion",
    "seguimiento",
    "practica",
    "tecnica",
];
const RESULTS: &[&str] = &["cumplido", "parcial", "no_observado", "no_evaluable"];
const REVIEW_STATUSES: &[&str] = &["queued", "running", "completed", "failed", "cancelled"];
const PHASES: &[&str] = &["prepare", "live", "review"];
const PROGRESS: &[&str] = &["pending", "partial", "done"];
static FENCES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^```(?:json)?\s*|\s*```$").expect("static report regex"));

pub(super) fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
pub(super) fn string(v: &Value) -> Result<&str, String> {
    v.as_str().ok_or_else(|| INVALID.into())
}
pub(super) fn number(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| INVALID.into())
}
pub(super) fn object(v: &Value) -> Result<&Map<String, Value>, String> {
    v.as_object().ok_or_else(|| INVALID.into())
}
pub(super) fn array(v: &Value) -> Result<&Vec<Value>, String> {
    v.as_array().ok_or_else(|| INVALID.into())
}
pub(super) fn length(s: &str) -> usize {
    s.encode_utf16().count()
}
fn bounded(v: &Value, min: usize, max: usize) -> Result<Value, String> {
    let s = string(v)?;
    if (min..=max).contains(&length(s)) {
        Ok(v.clone())
    } else {
        Err(INVALID.into())
    }
}
fn tag(v: &Value, values: &[&str]) -> Result<Value, String> {
    if values.contains(&string(v)?) {
        Ok(v.clone())
    } else {
        Err(INVALID.into())
    }
}
fn strings(v: &Value) -> Result<Value, String> {
    for item in array(v)? {
        string(item)?;
    }
    Ok(v.clone())
}
fn nullable(v: &Value) -> Result<Value, String> {
    if !v.is_null() {
        string(v)?;
    }
    Ok(v.clone())
}
fn default(v: &Value, key: &str, fallback: Value) -> Value {
    v.get(key).cloned().unwrap_or(fallback)
}
pub(super) fn agenda(v: &Value) -> Result<Value, String> {
    let client = bounded(&v["client"], 0, 200)?;
    let purpose = tag(&default(v, "purpose", json!("descubrimiento")), PURPOSES)?;
    let context = bounded(&default(v, "context", json!("")), 0, 50_000)?;
    let rows = array(&v["objectives"])?;
    if rows.len() > 40 {
        return Err(INVALID.into());
    }
    let objectives: Vec<Value> = rows
        .iter()
        .map(|row| {
            let id = bounded(&row["id"], 1, usize::MAX)?;
            let text = bounded(&row["text"], 1, 3000)?;
            let priority = default(row, "priority", json!(2));
            let n = number(&priority)?;
            if n.fract() != 0.0 || !(1.0..=4.0).contains(&n) {
                return Err(INVALID.into());
            }
            Ok(json!({"id":id,"text":text,"priority":priority}))
        })
        .collect::<Result<_, String>>()?;
    Ok(json!({"client":client,"purpose":purpose,"context":context,"objectives":objectives}))
}
pub(super) fn unique_objectives(v: &Value) -> Result<(), String> {
    let mut seen = HashSet::new();
    if array(&v["objectives"])?
        .iter()
        .any(|item| !seen.insert(&item["id"]))
    {
        return Err("Objetivos duplicados".into());
    }
    Ok(())
}
fn segment(v: &Value) -> Result<Value, String> {
    let mut out = json!({"id":string(&v["id"])?,"speaker":string(&v["speaker"])?,
        "text":bounded(&v["text"],1,usize::MAX)?,"origin":string(&v["origin"])?});
    if let Some(ms)=v["speechMs"].as_u64().filter(|ms|*ms<=15000) {
        out["speechMs"]=json!(ms);
    }
    if let Some(ts) = v.get("ts") {
        number(ts)?;
        out["ts"] = ts.clone();
    }
    Ok(out)
}
pub(super) fn workflow(v: &Value) -> Result<Value, String> {
    object(v)?;
    let phase = tag(&default(v, "phase", json!("prepare")), PHASES)?;
    let started = default(v, "startedAt", Value::Null);
    let elapsed = default(v, "elapsedMs", json!(0));
    let running = default(v, "running", json!(false));
    if (!started.is_null() && number(&started)? < 0.0)
        || number(&elapsed)? < 0.0
        || !running.is_boolean()
    {
        return Err(INVALID.into());
    }
    let progress = default(v, "progress", json!({}));
    for status in object(&progress)?.values() {
        tag(status, PROGRESS)?;
    }
    let locks = default(v, "manualLocks", json!({}));
    if object(&locks)?.values().any(|v| !v.is_boolean()) { return Err(INVALID.into()); }
    Ok(
        json!({"phase":phase,"startedAt":started,"elapsedMs":elapsed,"running":running,"progress":progress,"manualLocks":locks}),
    )
}
pub(super) fn gap(v: &Value, enforce_limits: bool) -> Result<Value, String> {
    let id = string(&v["id"])?;
    let channel = string(&v["channel"])?;
    let reason = string(&v["reason"])?;
    let start = number(&v["startMs"])?;
    let end = number(&v["endMs"])?;
    if enforce_limits
        && (id.is_empty()
            || length(id) > 100
            || length(channel) > 80
            || length(reason) > 300
            || start < 0.0
            || end < 0.0)
    {
        return Err(INVALID.into());
    }
    if enforce_limits && end < start {
        return Err("Intervalo inválido".into());
    }
    Ok(json!({"id":id,"startMs":v["startMs"],"endMs":v["endMs"],"channel":channel,"reason":reason}))
}
fn validations(
    v: &Value,
    check: impl Fn(&Value) -> Result<Value, String>,
) -> Result<Value, String> {
    array(v)?
        .iter()
        .map(check)
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}
fn citations(v: &Value) -> Result<Value, String> {
    validations(v, |item| {
        let mut out = json!({"segmentId":string(&item["segmentId"])?,"quote":bounded(&item["quote"],1,usize::MAX)?,"speaker":string(&item["speaker"])?});
        if let Some(ts) = item.get("timestamp") {
            number(ts)?;
            out["timestamp"] = ts.clone();
        }
        Ok(out)
    })
}
fn report_shape(v: &Value) -> Result<Value, String> {
    let objective_results = validations(&v["objectiveResults"], |r| {
        Ok(
            json!({"objectiveId":string(&r["objectiveId"])?,"status":tag(&r["status"],RESULTS)?,
            "rationale":string(&r["rationale"])?,"evidence":citations(&r["evidence"])?,
            "uncertainties":strings(&r["uncertainties"])?,"nextQuestion":string(&r["nextQuestion"])?}),
        )
    })?;
    let strengths = validations(&v["strengths"], |r| {
        Ok(json!({"observation":string(&r["observation"])?,"evidence":citations(&r["evidence"])?}))
    })?;
    if array(&v["improvements"])?.len() > 3 {
        return Err(INVALID.into());
    }
    let improvements = validations(&v["improvements"], |r| {
        number(&r["priority"])?;
        if r.get("alternative").is_none() {
            return Err(INVALID.into());
        }
        Ok(
            json!({"priority":r["priority"],"observation":string(&r["observation"])?,
            "evidence":citations(&r["evidence"])?,"alternative":string(&r["alternative"])?}),
        )
    })?;
    let commitments = validations(&v["commitments"], |r| {
        if r.get("owner").is_none() || r.get("date").is_none() {
            return Err(INVALID.into());
        }
        Ok(
            json!({"action":string(&r["action"])?,"owner":nullable(&r["owner"])?,"date":nullable(&r["date"])?,"evidence":citations(&r["evidence"])?}),
        )
    })?;
    Ok(
        json!({"summary":string(&v["summary"])?,"coverage":string(&v["coverage"])?,"objectiveResults":objective_results,
        "strengths":strengths,"improvements":improvements,"commitments":commitments,
        "unknowns":strings(&v["unknowns"])?,"spokenSummary":bounded(&v["spokenSummary"],0,1800)?}),
    )
}
fn field_units(v: &Value, key: &str) -> Vec<Vec<u16>> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v[key].as_str())
        .map(units)
        .collect()
}
fn checked_report(report: Value, agenda: &Value, segments: &Value) -> Result<Value, String> {
    if let Some(fail) = evidence::identity_evidence_failure(
        field_units(&agenda["objectives"], "id"),
        field_units(segments, "id"),
        field_units(&report["objectiveResults"], "objectiveId"),
    )? {
        return Err(fail);
    }
    let groups = [
        "objectiveResults",
        "strengths",
        "improvements",
        "commitments",
    ];
    let refs: Vec<_> = groups
        .iter()
        .flat_map(|&field| report[field].as_array().into_iter().flatten())
        .collect();
    let counts: Vec<_> = refs
        .iter()
        .map(|item| item["evidence"].as_array().map_or(0, Vec::len) as f64)
        .collect();
    if evidence::required_evidence_missing(
        counts,
        refs.iter()
            .map(|item| item.get("observation").is_some() || item.get("action").is_some())
            .collect(),
    )? {
        return Err("Afirmación sin evidencia".into());
    }
    for item in refs {
        for citation in array(&item["evidence"])? {
            let segment = array(segments)?
                .iter()
                .find(|segment| segment["id"] == citation["segmentId"]);
            let Some(segment) = segment else {
                return Err("Evidencia no coincide con la transcripción".into());
            };
            if !evidence::citation_matches(
                segment["text"].clone(),
                units(string(&segment["speaker"])?),
                segment
                    .get("ts")
                    .cloned()
                    .unwrap_or_else(crate::js::undefined),
                units(string(&citation["quote"])?),
                units(string(&citation["speaker"])?),
                citation
                    .get("timestamp")
                    .cloned()
                    .unwrap_or_else(crate::js::undefined),
            )? {
                return Err("Evidencia no coincide con la transcripción".into());
            }
        }
    }
    if evidence::result_evidence_missing(
        field_units(&report["objectiveResults"], "status"),
        array(&report["objectiveResults"])?
            .iter()
            .map(|item| item["evidence"].as_array().map_or(0, Vec::len) as f64)
            .collect(),
    )? {
        return Err("Resultado sin evidencia".into());
    }
    Ok(report)
}
pub(super) fn report(raw: &str, agenda: &Value, segments: &Value) -> Result<Value, String> {
    let value: Value =
        serde_json::from_str(&FENCES.replace_all(raw, "")).map_err(|_| INVALID.to_owned())?;
    checked_report(report_shape(&value)?, agenda, segments)
}
fn required_agenda(v: &Value) -> Result<Value, String> {
    let value = v.get("agenda").ok_or_else(|| INVALID.to_owned())?;
    if value.is_null() {
        Ok(Value::Null)
    } else {
        agenda(value)
    }
}
fn review(v: &Value, validate_evidence: bool) -> Result<Value, String> {
    let snapshot = &v["snapshot"];
    let agenda = required_agenda(snapshot)?;
    let segments = validations(&snapshot["segments"], segment)?;
    let mut out = json!({"id":string(&v["id"])?,"fingerprint":string(&v["fingerprint"])?});
    if let Some(provider) = v.get("provider") {
        string(provider)?;
        out["provider"] = provider.clone();
    }
    number(&v["agendaVersion"])?;
    number(&v["transcriptVersion"])?;
    out["status"] = tag(&v["status"], REVIEW_STATUSES)?;
    out["agendaVersion"] = v["agendaVersion"].clone();
    out["transcriptVersion"] = v["transcriptVersion"].clone();
    out["snapshot"] =
        json!({"agenda":agenda,"segments":segments,"coverage":string(&snapshot["coverage"])?});
    if let Some(report) = v.get("report") {
        let shape = report_shape(report)?;
        out["report"] = if validate_evidence {
            checked_report(shape, &agenda, &segments)?
        } else {
            shape
        };
    }
    if let Some(error) = v.get("error") {
        string(error)?;
        out["error"] = error.clone();
    }
    Ok(out)
}
pub(super) fn state(v: &Value, validate_evidence: bool) -> Result<Value, String> {
    number(&v["agendaVersion"])?;
    number(&v["transcriptVersion"])?;
    Ok(
        json!({"callId":string(&v["callId"])?,"agenda":required_agenda(v)?,"agendaVersion":v["agendaVersion"],
        "agendaSource":nullable(&default(v,"agendaSource",Value::Null))?,"transcriptVersion":v["transcriptVersion"],
        "coverage":string(&v["coverage"])?,"processedChunks":strings(&default(v,"processedChunks",json!([])))?,
        "captureGaps":validations(&default(v,"captureGaps",json!([])),|v|gap(v,false))?,
        "workflow":workflow(&default(v,"workflow",json!({})))?,"segments":validations(&v["segments"],segment)?,
        "reviews":validations(&v["reviews"],|v|review(v,validate_evidence))?}),
    )
}

