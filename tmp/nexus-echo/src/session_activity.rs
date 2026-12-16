use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone)]
pub(super) struct Notice {
    pub id: String,
    pub kind: &'static str,
    pub source: &'static str,
    pub body: String,
    pub summary_file: Option<PathBuf>,
    time: SystemTime,
    received_time: bool,
}

impl Notice {
    pub fn when(&self) -> String {
        let relative = match SystemTime::now().duration_since(self.time) {
            _ if self.time == UNIX_EPOCH => crate::i18n::text("Sin fecha registrada").to_owned(),
            Ok(age) if age.as_secs() < 60 => crate::i18n::text("Hace menos de un minuto").into(),
            Ok(age) if age.as_secs() < 3_600 => crate::ui_format!("Hace {} min","{} min ago", age.as_secs() / 60),
            Ok(age) if age.as_secs() < 86_400 => crate::ui_format!("Hace {} h","{} h ago", age.as_secs() / 3_600),
            Ok(age) => crate::ui_format!("Hace {} días","{} days ago", age.as_secs() / 86_400),
            Err(_) => crate::i18n::text("Fecha posterior al reloj local").into(),
        };
        if self.received_time || self.time == UNIX_EPOCH {
            relative
        } else {
            crate::ui_format!("{relative} · fecha del archivo","{relative} · file date")
        }
    }
}

#[derive(Clone)]
pub(super) struct NoticeGroup {
    pub session: String,
    pub title: String,
    pub items: Vec<Notice>,
}

pub(super) fn read_codex_notices(root: &Path) -> Result<Vec<NoticeGroup>, String> {
    let mut notices = Vec::new();
    let mut seen = HashSet::new();
    // A summary may already have been published while its pending file still exists.
    for (folder, pending) in [("notices", false), ("pending", true)] {
        let entries = match std::fs::read_dir(root.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.to_string()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            if seen.contains(id) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > 128_000 {
                continue;
            }
            let Ok(raw) = std::fs::read(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_slice::<Value>(&raw) else {
                continue;
            };
            let event = if pending { &value } else { &value["event"] };
            let kind = match event["event"].as_str() {
                Some("PermissionRequest") => crate::i18n::text("Solicitud de autorización · estado no confirmado"),
                Some("Stop") => crate::i18n::text("Turno terminado"),
                _ => continue,
            };
            let session = event["session_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("sin-id-{id}"));
            let summary = value["summary"]
                .as_str()
                .filter(|body| !body.trim().is_empty());
            let (source, body) = if let Some(summary) = summary {
                (
                    if event["event"] == "Stop" {
                        crate::i18n::text("Resumen del último mensaje del turno")
                    } else {
                        crate::i18n::text("Resumen de la solicitud")
                    },
                    summary,
                )
            } else if let Some(description) = event["description"].as_str() {
                (crate::i18n::text("Descripción de la solicitud"), description)
            } else if let Some(message) = event["message"]
                .as_str()
                .filter(|body| !body.trim().is_empty())
            {
                (crate::i18n::text("Último mensaje del turno · texto original"), message)
            } else if pending {
                (
                    crate::i18n::text("Resumen pendiente"),
                    crate::i18n::text("El procesador todavía tiene este aviso en cola."),
                )
            } else {
                (
                    crate::i18n::text("Resumen no disponible"),
                    crate::i18n::text("No hay texto guardado para este aviso."),
                )
            };
            let received = event["received_at_ms"]
                .as_u64()
                .and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms)));
            seen.insert(id.to_owned());
            notices.push((
                session,
                Notice {
                    id: id.to_owned(),
                    kind,
                    source,
                    body: body.to_owned(),
                    summary_file: summary.map(|_| path.clone()),
                    time: received
                        .or_else(|| meta.modified().ok())
                        .unwrap_or(UNIX_EPOCH),
                    received_time: received.is_some(),
                },
            ));
        }
    }
    notices.sort_by(|(_, a), (_, b)| b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id)));
    let mut groups: Vec<NoticeGroup> = Vec::new();
    for (session, notice) in notices.into_iter().take(30) {
        if let Some(group) = groups.iter_mut().find(|group| group.session == session) {
            group.items.push(notice);
        } else {
            groups.push(NoticeGroup {
                session,
                title: String::new(),
                items: vec![notice],
            });
        }
    }
    let ids = groups.iter().map(|group| group.session.clone()).collect();
    let titles = super::session_titles::codex_index()
        .map(|path| super::session_titles::read_titles(&path, &ids))
        .unwrap_or_default();
    for group in &mut groups {
        group.title = titles.get(&group.session).cloned().unwrap_or_else(|| {
            if group.session.starts_with("sin-id-") {
                crate::i18n::text("Aviso sin sesión identificada").into()
            } else {
                crate::ui_format!("Sesión {}","Session {}", group.session)
            }
        });
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_by_reception_and_keeps_the_processed_copy() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        std::fs::create_dir(root.join("pending")).unwrap();
        std::fs::create_dir(root.join("notices")).unwrap();
        let event = |time| json!({"event": "Stop", "session_id": "demo", "received_at_ms": time});
        for (name, value) in [
            ("pending/new.json", event(3000)),
            (
                "notices/new.json",
                json!({"event": event(3000), "summary": crate::i18n::text("Resumen más reciente")}),
            ),
            (
                "notices/old.json",
                json!({"event": event(1000), "summary": crate::i18n::text("Resumen anterior")}),
            ),
        ] {
            std::fs::write(root.join(name), value.to_string()).unwrap();
        }
        let groups = read_codex_notices(root).unwrap();
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].items[0].body, crate::i18n::text("Resumen más reciente"));
        assert_eq!(groups[0].items[1].body, crate::i18n::text("Resumen anterior"));
        assert_eq!(
            groups[0].items[0].summary_file,
            Some(root.join("notices/new.json"))
        );
    }
}
