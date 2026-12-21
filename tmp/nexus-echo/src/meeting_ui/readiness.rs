use super::*;
use crate::advice_queue::AdviceQueue;
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[derive(Default)]
pub(super) struct Readiness {
    owned: Option<Owned>,
    busy: bool,
    status: String,
    simulation: Option<Simulation>,
}
#[derive(Default)]
struct Simulation {
    step: usize,
    queue: AdviceQueue,
}
const LINES: [&str; 5] = [
    "Estamos comparando proveedores.",
    "Está muy caro.",
    "Necesito aprobación.",
    "Queremos hacer un piloto.",
    "Ana enviará la propuesta el viernes.",
];
impl Simulation {
    fn advance(&mut self) {
        self.step = (self.step + 1).min(LINES.len() + 1);
        let turns = LINES
            .iter()
            .take(self.step)
            .enumerate()
            .map(|(i, t)| json!({"id":i.to_string(),"speaker":"Cliente","text":t}))
            .collect::<Vec<_>>();
        self.queue.sync_review(
            Some("demo"),
            &json!({"callId":"demo","transcriptVersion":self.step,"segments":turns}),
        );
    }
    fn summary(&self) -> String {
        followup::generate(
            0,
            &json!({"summary":"Se evaluará un piloto.","commitments":[{"action":"Enviar propuesta","owner":"Ana","date":"viernes"}]}),
            &json!({"client":"Demo Andes"}),
        )
    }
}
#[derive(PartialEq, Debug)]
enum Health {
    Free,
    Ready,
    Occupied,
}
fn probe(port: u16) -> Health {
    let wait = Duration::from_millis(600);
    let mut stream = match TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), wait) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => return Health::Free,
        _ => return Health::Occupied,
    };
    let mut answer = String::new();
    if stream.set_read_timeout(Some(wait)).is_err()
        || stream.set_write_timeout(Some(wait)).is_err()
        || stream
            .write_all(b"GET /health HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .is_err()
        || stream.take(8192).read_to_string(&mut answer).is_err()
    {
        return Health::Occupied;
    }
    let data = answer
        .split_once("\r\n\r\n")
        .and_then(|(_, s)| serde_json::from_str::<Value>(s).ok())
        .unwrap_or_default();
    if answer.lines().next().is_some_and(|s| s.contains(" 200 "))
        && data["service"] == "nexus-echo-whisper"
        && data["ready"] == true
    {
        Health::Ready
    } else {
        Health::Occupied
    }
}
fn model_path() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let cache = std::env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HF_HOME")
                .map(PathBuf::from)
                .unwrap_or(home.join(".cache/huggingface"))
                .join("hub")
        });
    std::fs::read_dir(cache.join("models--Systran--faster-whisper-small/snapshots"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            ["model.bin", "config.json", "tokenizer.json"]
                .iter()
                .all(|file| p.join(file).is_file())
        })
}
fn python() -> PathBuf {
    let local = crate::pilot_profile().join(".venv/bin/python");
    if local.is_file() {
        return local;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.venv/bin/python")
}
fn permissions() -> String {
    let result = crate::package_dir()
        .and_then(|p| {
            Command::new(p.join("meeting-capture-macos"))
                .arg("--permissions")
                .output()
                .ok()
        })
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok());
    let Some(v) = result else {
        return tr("Permisos sin comprobar", "Permissions unchecked").into();
    };
    let state = |k: &str| {
        if v[k] == true {
            "✓"
        } else {
            tr("pendiente", "pending")
        }
    };
    format!(
        "{} {} · {} {}",
        tr("Micrófono", "Mic"),
        state("mic"),
        tr("Pantalla", "Screen"),
        state("screen")
    )
}
fn service(mut owned: Option<Owned>, action: &str) -> (Option<Owned>, String) {
    if action == "stop" {
        drop(owned);
        return (
            None,
            tr("Servicio propio detenido", "Managed service stopped").into(),
        );
    }
    if owned
        .as_mut()
        .is_some_and(|o| matches!(o.0.try_wait(), Ok(Some(_))))
    {
        owned = None
    }
    service_with(owned, action, probe(15003), python(), model_path())
}
fn service_with(
    owned: Option<Owned>,
    action: &str,
    health: Health,
    py: PathBuf,
    model: Option<PathBuf>,
) -> (Option<Owned>, String) {
    let status = match health {
        Health::Ready => tr(
            "Transcripción disponible en este Mac.",
            "Transcription available on this Mac.",
        ),
        Health::Occupied => tr(
            "Hay otro servicio de audio activo. Ciérralo y vuelve a intentarlo.",
            "Another audio service is running. Close it and try again.",
        ),
        Health::Free if !py.is_file() => tr(
            "La transcripción no está instalada en este Mac. Puedes usar la demo o importar una transcripción.",
            "Transcription is not installed on this Mac. Try the demo or import a transcript.",
        ),
        Health::Free if model.is_none() => tr(
            "Falta el paquete de voz. Puedes importar una transcripción desde Revisar.",
            "Speech data is missing. You can import a transcript in Review.",
        ),
        Health::Free if owned.is_some() => tr(
            "Servicio sin respuesta · detén y reinicia",
            "No response · stop and restart",
        ),
        Health::Free if action == "start" => {
            let dir = crate::package_dir()
                .map(|p| p.join("../Resources"))
                .unwrap_or_else(|| {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../services")
                });
            if let Ok(child) = Command::new(py)
                .arg("-B")
                .arg(dir.join("transcription.py"))
                .env(
                    "COPILOT_ROOT",
                    crate::pilot_profile().join("whisper-offline"),
                )
                .env("HF_HUB_OFFLINE", "1")
                .env("WHISPER_MODEL_SIZE", model.unwrap())
                .env("WHISPER_DEVICE", "cpu")
                .env("WHISPER_LANGUAGE", "es")
                .env("DIARIZE_PORT", "15003")
                .env("FLASK_DEBUG", "0")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                let mut handle = Owned(child);
                for _ in 0..80 {
                    std::thread::sleep(Duration::from_millis(250));
                    if !matches!(handle.0.try_wait(), Ok(None)) {
                        break;
                    }
                    if probe(15003) == Health::Ready {
                        return (
                            Some(handle),
                            tr(
                                "Transcripción lista. Actívala en Grabación cuando tengas permiso.",
                                "Transcription is ready. Enable it under Recording with permission.",
                            )
                            .into(),
                        );
                    }
                }
            }
            tr(
                "No se pudo iniciar la transcripción. Vuelve a intentarlo o importa el texto en Revisar.",
                "Could not start transcription. Try again or import text under Review.",
            )
        }
        Health::Free => tr(
            "La transcripción está instalada y lista para iniciar.",
            "Transcription is installed and ready to start.",
        ),
    };
    (owned, status.into())
}
impl Demo {
    fn check_local(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let r = &mut self.meeting_ui.readiness;
        if r.busy || self.capture_ui.busy() {
            return;
        }
        r.busy = true;
        let owned = r.owned.take();
        let job = cx.background_executor().spawn(async move {
            let (owned, status) = service(owned, action);
            (owned, format!("{}\n{}", status, permissions()))
        });
        cx.spawn(async move |this, cx| {
            let (owned, status) = job.await;
            let _ = this.update(cx, |this, cx| {
                let r = &mut this.meeting_ui.readiness;
                r.owned = owned;
                r.status = status;
                r.busy = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    pub(crate) fn readiness_panel(&self, cx: &Context<Self>) -> gpui::Div {
        let r = &self.meeting_ui.readiness;
        let mut card = panel().child(heading(tr("Antes de empezar", "Before you start")));
        if let Some(sim) = &r.simulation {
            let step = sim.step;
            card = card.child(
                secondary(tr(
                    "SIMULACIÓN · Demo Andes · Validar un piloto",
                    "SIMULATION · Demo Andes · Validate a pilot",
                ))
                .text_color(rgb(theme::HINT)),
            );
            if step > LINES.len() {
                card = card.child(secondary(sim.summary()))
            } else {
                if step > 0 {
                    card = card.child(
                        div()
                            .whitespace_normal()
                            .child(format!("«{}»", LINES[step - 1])),
                    );
                }
                if let Some(t) = &sim.queue.current {
                    card = card.child(secondary(t.text.clone()).text_color(rgb(theme::HINT)))
                }
                card = card.child(
                    button("sim-step")
                        .child(if step == LINES.len() {
                            tr("Ver minuta", "View minutes")
                        } else {
                            tr("Siguiente intervención", "Next turn")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = &mut this.meeting_ui.readiness.simulation {
                                s.advance()
                            }
                            cx.notify()
                        })),
                );
            }
            return card.child(
                button("sim-exit")
                    .child(tr("Salir de la demo", "Exit demo"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.meeting_ui.readiness.simulation = None;
                        cx.notify()
                    })),
            );
        }
        if cfg!(target_os = "macos") {
            card = card.child(secondary(
                if r.busy {
                    tr("Comprobando…", "Checking…")
                } else if r.status.is_empty() {
                    tr(
                        "Comprueba el audio y los permisos sin iniciar una grabación.",
                        "Check audio and permissions without recording.",
                    )
                } else {
                    &r.status
                }
                .to_owned(),
            ));
            if !r.busy && !self.capture_ui.busy() {
                let action = if r.owned.is_some() { "stop" } else { "start" };
                card = card.child(
                    div().flex().flex_wrap().gap_2().children(
                        [
                            ("check", tr("Diagnóstico", "Check")),
                            (
                                action,
                                if action == "stop" {
                                    tr("Detener motor de voz", "Stop speech engine")
                                } else {
                                    tr("Preparar transcripción", "Prepare transcription")
                                },
                            ),
                        ]
                        .into_iter()
                        .map(|(a, label)| {
                            button(a).child(label).on_click(
                                cx.listener(move |this, _, _, cx| this.check_local(a, cx)),
                            )
                        }),
                    ),
                );
            }
        }
        card.child(
            button("sim-open")
                .child(tr("Probar demo sin grabar", "Try demo without recording"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.meeting_ui.readiness.simulation = Some(Default::default());
                    cx.notify()
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_without_devices() {
        let mut s = Simulation::default();
        for topic in [
            "signal/competition",
            "objection/price",
            "objection/approval",
            "signal/pilot",
        ] {
            s.advance();
            assert_eq!(s.queue.current.as_ref().unwrap().topic, topic);
        }
        s.advance();
        s.advance();
        assert!(s.summary().contains("Ana"));
        assert!(s.summary().contains("viernes"));
    }

    #[test]
    fn diagnostics_without_capture() {
        let fake = std::env::current_exe().unwrap();
        let (_, busy) = service_with(None, "start", Health::Occupied, fake.clone(), None);
        assert!(!busy.is_empty() && !busy.contains("15003"));
        let (_, missing) = service_with(None, "start", Health::Free, fake, None);
        assert!(!missing.is_empty() && missing != busy);
        let (handle, failed) = service_with(
            None,
            "start",
            Health::Free,
            PathBuf::from("/usr/bin/false"),
            Some(PathBuf::new()),
        );
        assert!(handle.is_none() && !failed.is_empty() && failed != missing);
    }
    #[test]
    #[ignore = "requires a free loopback port and cached small model"]
    fn managed_whisper_offline() {
        assert_eq!(probe(15003), Health::Free);
        assert!(model_path().is_some() && python().is_file());
        let (owned, msg) = service(None, "start");
        assert!(owned.is_some(), "{msg}");
        assert_eq!(probe(15003), Health::Ready);
        let (external, _) = service(None, "start");
        assert!(external.is_none());
        drop(external);
        assert_eq!(probe(15003), Health::Ready);
        drop(service(owned, "stop"));
        assert_eq!(probe(15003), Health::Free);
    }
}
