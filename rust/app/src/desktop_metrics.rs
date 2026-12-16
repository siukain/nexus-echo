use axum::{extract::{Request, State}, http::StatusCode, response::{IntoResponse, Response}, Json};
use crate::Server;

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req) || !crate::audio_health::same_origin(server.public_host(), server.scheme, req.method(), req.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match sample() {
        Some(metrics) => Json(metrics).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(windows)]
fn sample() -> Option<serde_json::Value> {
    use std::{collections::HashSet, sync::{LazyLock, Mutex}};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    static SYSTEM: LazyLock<Mutex<System>> = LazyLock::new(|| Mutex::new(System::new()));
    let parent: u32 = std::env::var("COPILOT_DESKTOP_PID").ok()?.parse().ok()?;
    let mut system = SYSTEM.lock().ok()?;
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory());
    let parent = Pid::from_u32(parent);
    if !system.processes().contains_key(&parent) { return None; }
    let mut ids = HashSet::from([parent]);
    loop {
        let before = ids.len();
        for process in system.processes().values() {
            if process.parent().is_some_and(|p| ids.contains(&p)) { ids.insert(process.pid()); }
        }
        if ids.len() == before { break; }
    }
    let mut memory = 0u64;
    let mut cpu = 0f32;
    let mut processes = 0;
    for id in ids {
        if let Some(process) = system.process(id) {
            memory += process.memory(); cpu += process.cpu_usage(); processes += 1;
        }
    }
    Some(serde_json::json!({"workingSetBytes":memory,"cpuPercentOneCore":cpu,"processes":processes}))
}

#[cfg(not(windows))]
fn sample() -> Option<serde_json::Value> { None }
