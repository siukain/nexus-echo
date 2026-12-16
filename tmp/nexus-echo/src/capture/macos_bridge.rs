use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: usize = 4_096;
const READY_TIMEOUT: Duration = Duration::from_secs(8);
const STOP_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(PartialEq, Eq)]
enum Phase {
    Booting,
    Selecting,
    Selected,
    Starting,
    Recording,
    Stopping,
}

pub struct Capture {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<io::Result<Value>>,
    directory: PathBuf,
    phase: Phase,
    deadline: Option<Instant>,
    recording_started: bool,
    segment_index: u64,
    segment_end: u64,
    session: Option<String>,
}

pub enum Event {
    Selected,
    Recording,
    Committed {
        index: u64,
        start_ms: u64,
        end_ms: u64,
    },
    Cancelled,
    Stopped,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Capture {
    pub fn launch(executable: &Path, directory: &Path, args: &[&str]) -> io::Result<Self> {
        if !fs::symlink_metadata(directory)?.file_type().is_dir() {
            return Err(invalid("Se requiere un directorio de grabación reservado"));
        }
        let directory = directory.canonicalize()?;
        if fs::read_dir(&directory)?.next().is_some() {
            return Err(invalid(
                "El directorio de una nueva grabación debe estar vacío",
            ));
        }
        let mut command = Command::new(executable);
        command
            .args(args)
            .arg(&directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let mut reader = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (tx, output) = mpsc::sync_channel(4);
        thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                let message = match reader
                    .by_ref()
                    .take(MAX_LINE as u64 + 1)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(n) if n <= MAX_LINE && line.ends_with(b"\n") => {
                        serde_json::from_slice(&line)
                            .map_err(|_| invalid("NDJSON inválido del helper macOS"))
                    }
                    Ok(_) => Err(invalid(
                        "El mensaje del helper macOS supera el límite o está incompleto",
                    )),
                    Err(error) => Err(error),
                };
                let valid = message.is_ok();
                if tx.send(message).is_err() || !valid {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input: Some(input),
            output,
            directory,
            phase: Phase::Booting,
            deadline: Some(Instant::now() + READY_TIMEOUT),
            recording_started: false,
            segment_index: 0,
            segment_end: 0,
            session: None,
        })
    }

    fn send(&mut self, command: &str, file: Option<&str>) -> io::Result<()> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| invalid("El helper macOS ya se cerró"))?;
        let mut message = json!({"version":1,"command":command});
        if let Some(file) = file {
            message["file"] = json!(file);
        }
        writeln!(input, "{message}")?;
        input.flush()
    }

    pub fn selected(&self) -> bool {
        self.phase == Phase::Selected
    }

    pub fn start(&mut self) -> io::Result<()> {
        self.send("start", None)?;
        self.phase = Phase::Starting;
        Ok(())
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if self.phase == Phase::Stopping {
            return Ok(());
        }
        self.send("stop", None)?;
        self.phase = Phase::Stopping;
        self.deadline = Some(Instant::now() + STOP_TIMEOUT);
        Ok(())
    }

    pub fn poll(&mut self, mut emit: impl FnMut(Event) -> io::Result<()>) -> io::Result<()> {
        loop {
            let message = match self.output.try_recv() {
                Ok(result) => result?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err(invalid("El helper macOS terminó sin confirmar el cierre"));
                }
            };
            if message["version"].as_u64() != Some(1) {
                return Err(invalid("Versión inválida del helper macOS"));
            }
            match message["event"].as_str() {
                Some("ready") if self.phase == Phase::Booting => {
                    self.send("select", None)?;
                    self.phase = Phase::Selecting;
                    self.deadline = None;
                }
                Some("ready" | "selected") if self.phase == Phase::Stopping => {}
                Some("selected") if self.phase == Phase::Selecting => {
                    self.phase = Phase::Selected;
                    emit(Event::Selected)?;
                }
                Some("recording")
                    if matches!(self.phase, Phase::Starting | Phase::Stopping)
                        && !self.recording_started =>
                {
                    if self.phase == Phase::Starting {
                        self.phase = Phase::Recording;
                        emit(Event::Recording)?;
                    }
                    self.recording_started = true;
                }
                Some("segment_ready") if self.recording_started => {
                    let segment = self.commit_segment(&message)?;
                    emit(segment)?;
                    self.send("segment_ack", message["file"].as_str())?;
                }
                Some("selection_cancelled")
                    if matches!(self.phase, Phase::Selecting | Phase::Stopping) =>
                {
                    self.send("shutdown", None)?;
                    emit(Event::Cancelled)?;
                    return Ok(());
                }
                Some("stopped") if self.phase == Phase::Stopping => {
                    self.send("shutdown", None)?;
                    emit(Event::Stopped)?;
                    return Ok(());
                }
                Some("error") => {
                    return Err(io::Error::other(
                        message["message"]
                            .as_str()
                            .unwrap_or("Error del helper macOS"),
                    ));
                }
                _ => return Err(invalid("Evento fuera de orden del helper macOS")),
            }
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            let stage = if self.phase == Phase::Booting {
                "inicio"
            } else {
                "cierre"
            };
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("El helper macOS no confirmó el {stage}"),
            ));
        }
        Ok(())
    }

    fn commit_segment(&mut self, message: &Value) -> io::Result<Event> {
        let (file, session) = message["file"]
            .as_str()
            .and_then(|file| {
                segment_session(file, self.segment_index).map(|session| (file, session))
            })
            .ok_or_else(|| invalid("Nombre de segmento macOS inválido"))?;
        if self
            .session
            .as_deref()
            .is_some_and(|expected| expected != session)
        {
            return Err(invalid(
                "El segmento pertenece a otra sesión del helper macOS",
            ));
        }
        let start_ms = message["start_ms"]
            .as_u64()
            .filter(|value| {
                *value == self.segment_end && self.segment_index.checked_mul(2_000) == Some(*value)
            })
            .ok_or_else(|| invalid("El segmento macOS no continúa el intervalo anterior"))?;
        let end_ms = message["end_ms"]
            .as_u64()
            .filter(|value| {
                value
                    .checked_sub(start_ms)
                    .is_some_and(|duration| (1..=2_000).contains(&duration))
            })
            .ok_or_else(|| invalid("Duración de segmento macOS inválida"))?;
        let temporary = self.directory.join(file);
        let metadata = fs::symlink_metadata(&temporary)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(invalid(
                "El segmento macOS debe ser un archivo regular no vacío",
            ));
        }
        let index = crate::recording::commit(&self.directory, &temporary, start_ms, end_ms)?;
        if index != self.segment_index {
            return Err(invalid("El manifiesto cambió durante la captura macOS"));
        }
        self.session.get_or_insert_with(|| session.to_owned());
        self.segment_index += 1;
        self.segment_end = end_ms;
        Ok(Event::Committed {
            index,
            start_ms,
            end_ms,
        })
    }
}

fn segment_session(file: &str, index: u64) -> Option<&str> {
    let id = file.strip_prefix("helper-")?.strip_suffix(".mp4.tmp")?;
    let (session, number) = id.rsplit_once('-')?;
    if number != index.to_string() || session.len() != 36 {
        return None;
    }
    session
        .bytes()
        .enumerate()
        .all(|(position, byte)| match position {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
        .then_some(session)
}

impl Drop for Capture {
    fn drop(&mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_millis(350);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
