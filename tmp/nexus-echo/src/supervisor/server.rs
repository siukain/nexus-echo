use std::{io::{BufRead, BufReader, Write}, path::Path, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};

/// Owns only the explicitly launched isolated server and its stdin.
pub struct Server { child: Child, input: ChildStdin, pub port: u16, #[cfg(windows)] _job: super::job::Job }
impl Server {
    pub fn launch(executable: &Path, root: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(root.join("data")).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(executable);
        #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
        cmd.env_clear();
        crate::desktop_environment(&mut cmd,root);
        // These operating-system variables are needed by Windows, not provider credentials.
        for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(key) { cmd.env(key, value); }
        }
        let shared_root=if crate::package_dir().is_some() || std::env::var_os("GPUI_EVAL_PROFILE").is_some() {root.to_path_buf()} else {Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")};
        // GPUI owns the notification worker so its pause control can stop it.
        cmd.env("NEXUS_EXPLICIT_AI","1").env("NEXUS_ECHO_EXTERNAL_NOTICES", "1").env("COPILOT_ROOT", root).env("COPILOT_DATA_DIR", root.join("data"))
            .env("COPILOT_SHARED_ROOT", &shared_root)
            .env("COPILOT_CREDENTIAL_PATH", shared_root.join(".env.credentials"))
            .env("COPILOT_ANNOUNCE_PORT", "1").env("COPILOT_SHUTDOWN_STDIN", "1")
            .env("COPILOT_HOST", "127.0.0.1").env("PORT", "0")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut child = cmd.spawn().map_err(|e| format!("No se pudo iniciar el servidor: {e}"))?;
        #[cfg(windows)]
        let job = match super::job::Job::attach(&child) { Ok(job) => job, Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e); } };
        let input = child.stdin.take().ok_or("stdin del servidor no disponible")?;
        let output = child.stdout.take().ok_or("stdout del servidor no disponible")?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut tx = Some(tx);
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some(port) = line.strip_prefix("COPILOT_READY http://localhost:").and_then(|s| s.parse::<u16>().ok()).filter(|p| *p != 0) {
                    if let Some(tx) = tx.take() { let _ = tx.send(port); }
                }
            }
        });
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(port) => Ok(Self { child, input, port, #[cfg(windows)] _job: job }),
            Err(e) => { let _ = child.kill(); let _ = child.wait(); Err(format!("El servidor no anunció su puerto: {e}")) }
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.input.write_all(b"\n");
        let _ = self.input.flush();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) { return; }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}


