use super::{
    application_loopback, audio, transcription_fanout,
    transcription_sender::{self, Config},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

enum Source {
    Microphone(Option<String>),
    Application {
        pid: u32,
        started: u64,
    },
    #[cfg(test)]
    Synthetic(&'static str),
}

impl Source {
    fn channel(&self) -> &'static str {
        match self {
            Self::Microphone(_) => "yo",
            Self::Application { .. } => "cliente",
            #[cfg(test)]
            Self::Synthetic(channel) => channel,
        }
    }
}

struct Track {
    source: Source,
    config: Config,
}

fn parse(input: &Value) -> Result<Vec<Track>, &'static str> {
    let string = |key| {
        input[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    };
    let port = input["port"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| *v != 0)
        .ok_or("Puerto de transcripción inválido")?;
    let call_id = string("callId").ok_or("Falta la reunión de transcripción")?;
    let token = string("tokenYo").ok_or("Falta la sesión del micrófono")?;
    let participant = &input["participant"];
    let mut tracks = Vec::with_capacity(2);
    if !participant.is_null() {
        let pid = participant["pid"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v != 0)
            .ok_or("PID de la aplicación inválido")?;
        let started = participant["started"]
            .as_u64()
            .filter(|v| *v != 0)
            .ok_or("Identidad de la aplicación inválida")?;
        let remote_token = participant["tokenCliente"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && *s != token)
            .ok_or("Falta una sesión independiente para los participantes")?;
        tracks.push(Track {
            source: Source::Application { pid, started },
            config: Config {
                port,
                call_id: call_id.clone(),
                token: remote_token.into(),
            },
        });
    }
    let microphone = match &input["microphone_id"] {
        Value::Null => None,
        Value::String(id) if !id.trim().is_empty() => Some(id.clone()),
        _ => return Err("Identificador de micrófono inválido"),
    };
    tracks.push(Track {
        source: Source::Microphone(microphone),
        config: Config {
            port,
            call_id,
            token,
        },
    });
    Ok(tracks)
}

fn run_track(
    track: Track,
    stop: Arc<AtomicBool>,
    mut emit: impl FnMut(Value),
) -> Result<(), String> {
    let channel = track.source.channel();
    let mut config = track.config;
    let (producer, consumer) = transcription_fanout::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let capture_stop = stop.clone();
    let capture = thread::spawn(move || {
        let result = match track.source {
            Source::Microphone(id) => {
                audio::run_transcription(capture_stop.clone(), ready_tx, producer, id)
            }
            Source::Application { pid, started } => {
                application_loopback::run(pid, started, capture_stop.clone(), producer, ready_tx)
            }
            #[cfg(test)]
            Source::Synthetic(channel) => {
                tests::render_fixture(channel, &capture_stop, producer, ready_tx)
            }
        };
        if result.is_err() {
            capture_stop.store(true, Ordering::Release);
        }
        result
    });
    let ready = loop {
        if stop.load(Ordering::Acquire) {
            break false;
        }
        match ready_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result.is_ok(),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break false,
        }
    };
    let mut result = Ok(());
    if ready && !stop.load(Ordering::Acquire) {
        emit(json!({"event":"transcription_started"}));
        result = transcription_sender::run(consumer, &mut config, channel, &stop, &mut emit)
            .map_err(str::to_owned);
    }
    stop.store(true, Ordering::Release);
    let closed = transcription_sender::close(&config).map_err(str::to_owned);
    let capture_result = capture
        .join()
        .map_err(|_| "El hilo de audio terminó inesperadamente".to_owned())
        .and_then(|v| v);
    result.and(capture_result).and(closed)
}

enum Message {
    Input(Value),
    Eof,
    Event(Value),
    Done(Option<String>),
}

pub fn protocol() -> io::Result<()> {
    protocol_with(parse)
}

fn protocol_with(
    parse_tracks: impl Fn(&Value) -> Result<Vec<Track>, &'static str>,
) -> io::Result<()> {
    let (tx, rx) = mpsc::channel();
    let stdin = tx.clone();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let value = serde_json::from_str(&line).unwrap_or(Value::Null);
            if stdin.send(Message::Input(value)).is_err() {
                return;
            }
        }
        let _ = stdin.send(Message::Eof);
    });
    let mut stdout = io::stdout().lock();
    let mut sequence = 0;
    let mut request_id = None::<String>;
    let mut call_id = None::<String>;
    let mut stops = Vec::<Arc<AtomicBool>>::new();
    let mut pending = 0;
    let mut errors = Vec::new();
    let mut emit =
        |mut event: Value, request: Option<&str>, call: Option<&str>| -> io::Result<()> {
            sequence += 1;
            event["version"] = json!(1);
            event["sequence"] = json!(sequence);
            event["request_id"] = json!(request);
            event["callId"] = json!(call);
            writeln!(stdout, "{event}")?;
            stdout.flush()
        };
    while let Ok(message) = rx.recv() {
        match message {
            Message::Input(command) => {
                let id = command["request_id"].as_str().filter(|s| !s.is_empty());
                let name = command["command"].as_str();
                let valid = command["version"].as_u64() == Some(1) && id.is_some();
                if valid && matches!(name, Some("stop_transcription" | "shutdown")) {
                    request_id = id.map(str::to_owned);
                    for stop in &stops {
                        stop.store(true, Ordering::Release);
                    }
                    if pending == 0 {
                        emit(
                            json!({"event":"transcription_stopped"}),
                            id,
                            call_id.as_deref(),
                        )?;
                        break;
                    }
                    continue;
                }
                if pending != 0 {
                    continue;
                }
                let tracks = if valid && name == Some("start_transcription") {
                    parse_tracks(&command)
                } else {
                    Err("Comando de transcripción inválido")
                };
                match tracks {
                    Ok(tracks) => {
                        request_id = id.map(str::to_owned);
                        call_id = command["callId"].as_str().map(str::to_owned);
                        pending = tracks.len();
                        for track in tracks {
                            let stop = Arc::new(AtomicBool::new(false));
                            stops.push(stop.clone());
                            let tx = tx.clone();
                            thread::spawn(move || {
                                let channel = track.source.channel();
                                let emit = |mut event: Value| {
                                    event["channel"] = json!(channel);
                                    let _ = tx.send(Message::Event(event));
                                };
                                let error = run_track(track, stop, &emit).err();
                                if let Some(message) = &error {
                                    emit(json!({"event":"transcription_error","message":message}));
                                }
                                emit(json!({"event":"transcription_stopped"}));
                                let _ = tx.send(Message::Done(error));
                            });
                        }
                    }
                    Err(message) => {
                        let call = command["callId"].as_str();
                        emit(
                            json!({"event":"transcription_error","message":message}),
                            id,
                            call,
                        )?;
                        emit(
                            json!({"event":"transcription_stopped","message":message}),
                            id,
                            call,
                        )?;
                        break;
                    }
                }
            }
            Message::Eof => {
                for stop in &stops {
                    stop.store(true, Ordering::Release);
                }
                if pending == 0 {
                    break;
                }
            }
            Message::Event(event) => emit(event, request_id.as_deref(), call_id.as_deref())?,
            Message::Done(error) => {
                if let Some(error) = error {
                    errors.push(error);
                }
                pending -= 1;
                if pending == 0 {
                    let mut event = json!({"event":"transcription_stopped"});
                    if !errors.is_empty() {
                        event["message"] = json!(errors.join(" · "));
                    }
                    emit(event, request_id.as_deref(), call_id.as_deref())?;
                    break;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn render_fixture(
        channel: &str,
        stop: &AtomicBool,
        producer: transcription_fanout::Sender,
        ready: mpsc::SyncSender<Result<(), String>>,
    ) -> Result<(), String> {
        ready
            .send(Ok(()))
            .map_err(|_| "Inicio sintético cancelado")?;
        let sample = if channel == "yo" {
            0.0f32
        } else {
            257.0 / 32767.0
        };
        let samples = sample.to_le_bytes().repeat(4_800);
        for sequence in 0..2 {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            producer
                .offer(
                    &samples,
                    1 + sequence * 1_000_000,
                    sequence == 1 && channel == "yo",
                )
                .map_err(str::to_owned)?;
        }
        while !stop.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    #[test]
    #[ignore = "child of the isolated backend WebSocket fixture"]
    fn synthetic_worker_process() {
        if std::env::var("GPUI_SYNTHETIC_WORKER").as_deref() != Ok("1") {
            return;
        }
        // Keep the first NDJSON record on its own line even under libtest --nocapture.
        writeln!(io::stdout().lock()).unwrap();
        protocol_with(|message| {
            let mut tracks = parse(message)?;
            for track in &mut tracks {
                track.source = Source::Synthetic(track.source.channel());
            }
            Ok(tracks)
        })
        .unwrap();
    }

    #[test]
    fn validates_scope_before_any_source_starts() {
        let mut input = json!({"port":3080,"callId":"synthetic","tokenYo":"mic"});
        assert_eq!(parse(&input).unwrap().len(), 1);
        input["participant"] = json!({"pid":12,"started":34,"tokenCliente":"other"});
        assert_eq!(parse(&input).unwrap().len(), 2);
        input["participant"]["tokenCliente"] = json!("mic");
        assert!(parse(&input).is_err());
        input["participant"] = Value::Null;
        input["port"] = json!(65_536);
        assert!(parse(&input).is_err());
    }
}
