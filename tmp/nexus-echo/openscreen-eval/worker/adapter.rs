//! Experimental OpenScreen helper adapter. The caller validates window identity,
//! owns output publication and interprets the helper's lifecycle events.
use serde_json::json;
use std::{io::{self, BufRead, BufReader, Write}, path::Path, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc::{self, Receiver}, time::{Duration, Instant}};

pub struct Capture { child: Child, input: ChildStdin, events: Receiver<String> }

impl Capture {
    /// Launch with a previously validated HWND. No limit is applied to source size.
    /// Output remains an unfinished, helper-owned file, not a committed segment.
    pub fn launch(helper: &Path, output: &Path, hwnd: u64, capture_mic: bool) -> io::Result<Self> {
        Self::launch_with_microphone(helper,output,hwnd,capture_mic,None)
    }
    pub fn launch_with_microphone(helper: &Path, output: &Path, hwnd: u64, capture_mic: bool, microphone_id: Option<&str>) -> io::Result<Self> {
        if hwnd == 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid window handle")); }
        let path = output.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "output path is not Unicode"))?;
        let config = json!({"schemaVersion": 1, "sourceType": "window", "windowHandle": hwnd.to_string(),
            "outputPath": path, "fps": 15, "videoWidth": 1280, "videoHeight": 720,
            "captureMic": capture_mic, "microphoneDeviceId":microphone_id.unwrap_or(""), "captureSystemAudio": false, "captureCursor": false});
        // Drain stdout on a separate thread; helper messages must not enter worker NDJSON.
        let mut command=Command::new(helper);
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child = command.arg(config.to_string()).stdin(Stdio::piped())
            .stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()?;
        let input = match child.stdin.take() { Some(input) => input, None => { let _ = child.kill(); let _ = child.wait(); return Err(io::Error::other("helper stdin unavailable")); } };
        let output = child.stdout.take().ok_or_else(|| io::Error::other("helper stdout unavailable"))?;
        let (tx, events) = mpsc::sync_channel(32);
        std::thread::spawn(move || { for line in BufReader::new(output).lines().map_while(Result::ok) { let _ = tx.try_send(line); } });
        Ok(Self { child, input, events })
    }

    /// Only this specific helper event confirms the capture started.
    pub fn wait_started(&mut self, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait()? { return Err(io::Error::other(format!("helper exited before start: {status}"))); }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() { return Err(io::Error::new(io::ErrorKind::TimedOut, "helper start timed out")); }
            match self.events.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Ok(line) => if serde_json::from_str::<serde_json::Value>(&line).ok().is_some_and(|v| v["event"] == "recording-started" && v["schemaVersion"] == 2) { return Ok(()); },
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(io::Error::other("helper event stream closed")),
                Err(mpsc::RecvTimeoutError::Timeout) => (),
            }
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> { self.child.try_wait() }

    pub fn stop(mut self, timeout: Duration) -> io::Result<()> {
        let write_result = self.input.write_all(b"stop\n").and_then(|_| self.input.flush());
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return if status.success() { write_result } else { Err(io::Error::other(format!("helper exited {status}"))) };
            }
            if Instant::now() >= deadline { let _ = self.child.kill(); let _ = self.child.wait(); return Err(io::Error::new(io::ErrorKind::TimedOut, "helper stop timed out")); }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) { if !matches!(self.child.try_wait(), Ok(Some(_))) { let _ = self.child.kill(); let _ = self.child.wait(); } }
}
