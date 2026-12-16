use std::time::Duration;

use axum::{
    Json,
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc, oneshot};

use crate::{Server, audio_health::same_origin};

static CAPTURE: Semaphore = Semaphore::const_new(1);

#[derive(Serialize)]
struct Source {
    pid: u32,
    started: u64,
    name: &'static str,
}

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"error":message})),
    )
        .into_response()
}

pub async fn route(State(server): State<Server>, req: Request) -> Response {
    if !crate::local_peer(&req)
        || !same_origin(
            server.public_host(),
            server.scheme,
            req.method(),
            req.headers(),
        )
    {
        return error(
            StatusCode::FORBIDDEN,
            "Captura disponible solo desde el copiloto local.",
        );
    }
    if req.method() == Method::GET {
        let sources = tokio::task::spawn_blocking(platform::sources)
            .await
            .unwrap_or_default();
        return (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"available":cfg!(windows),"sources":sources})),
        )
            .into_response();
    }
    if req.method() != Method::POST {
        return error(StatusCode::METHOD_NOT_ALLOWED, "Método inválido.");
    }
    if !cfg!(windows) {
        return error(
            StatusCode::NOT_IMPLEMENTED,
            "La captura de aplicaciones requiere Windows.",
        );
    }
    let Ok(body) = to_bytes(req.into_body(), 1024).await else {
        return error(StatusCode::BAD_REQUEST, "Solicitud de captura inválida.");
    };
    let selection = serde_json::from_slice::<Value>(&body).unwrap_or_default();
    let Some(pid) = selection["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return error(StatusCode::BAD_REQUEST, "Selecciona una aplicación.");
    };
    let Some(started) = selection["started"].as_u64() else {
        return error(StatusCode::BAD_REQUEST, "Selecciona una aplicación.");
    };
    let Ok(permit) = CAPTURE.try_acquire() else {
        return error(
            StatusCode::CONFLICT,
            "Ya hay una captura de aplicación activa en el copiloto.",
        );
    };
    let (sender, receiver) = mpsc::channel(48);
    let (ready, start) = oneshot::channel();
    let worker = std::thread::Builder::new()
        .name("copilot-wasapi".into())
        .spawn(move || {
            let _permit = permit;
            platform::capture(pid, started, sender, ready)
        });
    if worker.is_err() {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "No se pudo iniciar la captura de audio.",
        );
    }
    match tokio::time::timeout(Duration::from_secs(10), start).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(message))) => return error(StatusCode::UNPROCESSABLE_ENTITY, &message),
        _ => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Windows no inició la captura de la aplicación a tiempo.",
            );
        }
    }
    let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
        Some((receiver.recv().await?, receiver))
    });
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}

type Packets = mpsc::Sender<Result<Bytes, std::io::Error>>;
type Ready = oneshot::Sender<Result<(), String>>;

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn sources() -> Vec<Source> {
        Vec::new()
    }
    pub fn capture(_: u32, _: u64, _: Packets, _: Ready) {}
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{collections::HashMap, time::Instant};
    use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System};
    use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

    fn name(process: &Process) -> Option<&'static str> {
        let executable = process.name().to_str()?.to_ascii_lowercase();
        match executable.as_str() {
            "zoom.exe" => Some("Zoom"),
            "discord.exe" => Some("Discord"),
            "discordptb.exe" => Some("Discord PTB"),
            "discordcanary.exe" => Some("Discord Canary"),
            _ => None,
        }
    }

    pub fn sources() -> Vec<Source> {
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let recognized: HashMap<_, _> = system
            .processes()
            .values()
            .filter_map(|process| Some((process.pid(), name(process)?)))
            .collect();
        let mut sources: Vec<_> = system
            .processes()
            .values()
            .filter_map(|process| {
                let name = *recognized.get(&process.pid())?;
                if process
                    .parent()
                    .and_then(|id| recognized.get(&id))
                    .is_some_and(|parent| *parent == name)
                {
                    return None;
                }
                Some(Source {
                    pid: process.pid().as_u32(),
                    started: process.start_time(),
                    name,
                })
            })
            .collect();
        sources.sort_by_key(|source| (source.name, source.pid));
        sources
    }

    pub fn capture(pid: u32, started: u64, packets: Packets, ready: Ready) {
        if !sources()
            .iter()
            .any(|source| source.pid == pid && source.started == started)
        {
            let _ = ready.send(Err(
                "La aplicación ya no está disponible. Actualiza la lista y elígela de nuevo."
                    .into(),
            ));
            return;
        }
        record(pid, started, packets, ready);
    }

    fn record(pid: u32, started: u64, packets: Packets, ready: Ready) {
        let mut pending = Some(ready);
        let result = run(pid, started, &packets, &mut pending);
        if let Err(error) = result {
            if let Some(ready) = pending.take() {
                let _ = ready.send(Err(format!(
                    "Windows no pudo capturar el audio de esta aplicación: {error}"
                )));
            } else {
                let _ = packets.try_send(Err(std::io::Error::other(error)));
            }
        }
    }

    fn run(
        pid: u32,
        started: u64,
        packets: &Packets,
        ready: &mut Option<Ready>,
    ) -> Result<(), String> {
        wasapi::initialize_mta()
            .ok()
            .map_err(|error| error.to_string())?;
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                // This guard is created after COM initializes on this same thread.
                unsafe {
                    wasapi::deinitialize();
                }
            }
        }
        let _apartment = Apartment;
        let mut engine = AudioClient::new_application_loopback_client(pid, true)
            .map_err(|error| error.to_string())?;
        let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
        engine
            .initialize_client(
                &format,
                Direction::Capture,
                StreamMode::EventsShared {
                    autoconvert: true,
                    buffer_duration_hns: 0,
                },
                None,
            )
            .map_err(|error| error.to_string())?;
        let event = engine
            .set_get_eventhandle()
            .map_err(|error| error.to_string())?;
        let capture = engine
            .get_audiocaptureclient()
            .map_err(|error| error.to_string())?;
        engine.start_stream().map_err(|error| error.to_string())?;
        if ready.take().unwrap().send(Ok(())).is_err() {
            return Ok(());
        }
        let mut raw = Vec::new();
        let mut system = System::new();
        let process = Pid::from_u32(pid);
        let mut checked = Instant::now();
        while !packets.is_closed() {
            if checked.elapsed() >= Duration::from_secs(1) {
                system.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[process]),
                    true,
                    ProcessRefreshKind::nothing(),
                );
                if !system
                    .process(process)
                    .is_some_and(|process| process.start_time() == started)
                {
                    break;
                }
                checked = Instant::now();
            }
            while let Some(frames) = capture
                .get_next_packet_size()
                .map_err(|error| error.to_string())?
                .filter(|n| *n > 0)
            {
                let size = frames as usize * 8;
                if size > 8 * 48_000 {
                    return Err("Paquete WASAPI demasiado grande.".into());
                }
                raw.resize(size, 0);
                let (read, info) = capture
                    .read_from_device(&mut raw)
                    .map_err(|error| error.to_string())?;
                let mut mono = Vec::with_capacity(read as usize * 4);
                for frame in raw[..read as usize * 8].chunks_exact(8) {
                    let a = f32::from_le_bytes(frame[..4].try_into().unwrap());
                    let b = f32::from_le_bytes(frame[4..].try_into().unwrap());
                    let sample = if info.flags.silent || !a.is_finite() || !b.is_finite() {
                        0.0
                    } else {
                        a * 0.5 + b * 0.5
                    };
                    mono.extend_from_slice(&sample.to_le_bytes());
                }
                if !mono.is_empty() && packets.try_send(Ok(mono.into())).is_err() {
                    if packets.is_closed() {
                        return Ok(());
                    }
                    return Err("El navegador dejó de consumir el audio de la aplicación.".into());
                }
            }
            let _ = event.wait_for_event(150);
        }
        let _ = engine.stop_stream();
        Ok(())
    }
}
