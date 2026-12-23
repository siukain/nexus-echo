//! State for local preflight; generations reject results from cancelled attempts.
#[derive(Debug, Default)]
pub struct Diagnostic {
    generation: u64,
    running: bool,
    complete: bool,
}
impl Diagnostic {
    pub fn begin(&mut self) -> Option<u64> {
        if self.running {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        self.running = true;
        self.complete = false;
        Some(self.generation)
    }
    pub fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.running = false;
        self.complete = false;
    }
    pub fn finish(&mut self, generation: u64, success: bool) -> bool {
        if !self.running || self.generation != generation {
            return false;
        }
        self.running = false;
        self.complete = success;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_rejects_late_result_and_allows_retry() {
        let mut d = Diagnostic::default();
        let old = d.begin().unwrap();
        assert_eq!(d.begin(), None);
        d.cancel();
        let next = d.begin().unwrap();
        assert!(!d.finish(old, true));
        assert!(d.finish(next, false));
        assert!(d.begin().is_some());
    }
}
pub fn microphone(cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, microphone_id: Option<String>) -> Result<f32, String> {
    let mut args=vec!["--audio-probe".to_owned()];
    if let Some(id)=microphone_id { args.push(id); }
    run_probe(cancel, args)
}
pub fn application(cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, pid:u32, started:u64) -> Result<f32,String> {
    if pid==0 || started==0 { return Err(crate::i18n::text("Selecciona una aplicación válida").into()); }
    run_probe(cancel,vec!["--application-audio-probe".into(),pid.to_string(),started.to_string()])
}
fn probe_response(success: bool, text: &str) -> Result<f32, String> {
    if success {
        return text.parse::<f32>().ok()
            .filter(|peak| (0.0..=1.0).contains(peak))
            .ok_or_else(|| crate::i18n::text("Nivel de micrófono inválido").to_string());
    }
    Err(match text {
        "microphone_access_denied" => crate::ui_format!(
            "Windows denegó el acceso. En Configuración, abre Privacidad y seguridad → Micrófono, permite el acceso de las aplicaciones de escritorio y vuelve a probar.",
            "Windows denied access. In Settings, open Privacy & security → Microphone, allow desktop apps to access it and try again."),
        "microphone_unavailable" => crate::ui_format!(
            "Dispositivo desconectado o no disponible. Reconecta el micrófono o selecciona otro y vuelve a probar.",
            "Device disconnected or unavailable. Reconnect the microphone or select another one and try again."),
        _ => crate::i18n::text("No se pudo comprobar la fuente. Revisa permisos y conexión.").into(),
    })
}

#[cfg(test)]
#[test]
fn synthetic_permission_retry_and_levels() {
    let mut state = Diagnostic::default();
    let first = state.begin().unwrap();
    let denied = probe_response(false, "microphone_access_denied").unwrap_err();
    assert!(denied.contains("Windows"));
    assert!(state.finish(first, false));
    let retry = state.begin().unwrap();
    assert_ne!(denied, probe_response(false, "microphone_unavailable").unwrap_err());
    assert!(!probe_response(false, "private driver details").unwrap_err().contains("private"));
    for invalid in ["NaN", "inf", "-0.2", "1.1", ""] {
        assert!(probe_response(true, invalid).is_err());
    }
    assert_eq!(probe_response(true, "0"), Ok(0.0));
    assert_eq!(probe_response(true, "0.5"), Ok(0.5));
    assert!(state.finish(retry, true));
}

#[cfg(test)]
#[test]
fn cancelled_before_launch_does_not_need_a_worker() {
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    assert_eq!(run_probe(cancelled, vec!["--invalid-synthetic-test".into()]),
        Err(crate::i18n::text("Diagnóstico cancelado").into()));
}

fn run_probe(cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, args:Vec<String>) -> Result<f32,String> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    let mut path = std::env::current_exe().map_err(|e| e.to_string())?;
    path.set_file_name(if cfg!(windows) {
        "capture-worker.exe"
    } else {
        "capture-worker"
    });
    let mut command = Command::new(path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    // Storage checks may still have been running when the user cancelled.
    if cancel.load(Ordering::Acquire) {
        return Err(crate::i18n::text("Diagnóstico cancelado").into());
    }
    let mut child = command
        .spawn()
        .map_err(|e| crate::ui_format!("No se pudo abrir el diagnóstico: {e}","Could not start the check: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::i18n::text("La fuente no respondió a tiempo.").into());
        }
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::i18n::text("Diagnóstico cancelado").into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                use std::io::Read;
                let mut text = String::new();
                child.stdout.take().unwrap().take(256).read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                return probe_response(status.success(), text.trim());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
}




/// Prueba de escritura local y espacio libre; no conserva la muestra.
pub fn storage(path: &std::path::Path) -> Result<u64, String> {
    std::fs::create_dir_all(path).map_err(|e| crate::ui_format!("No se pudo crear la carpeta de grabación: {e}","Could not create the recording folder: {e}"))?;
    let mut probe=tempfile::NamedTempFile::new_in(path).map_err(|e| crate::ui_format!("No se puede escribir en la carpeta de grabación: {e}","Cannot write to the recording folder: {e}"))?;
    use std::io::Write;
    probe.write_all(b"preflight").and_then(|_|probe.as_file().sync_all()).map_err(|e|crate::ui_format!("No se pudo confirmar escritura: {e}","Could not verify the write: {e}"))?;
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        #[link(name="kernel32")] unsafe extern "system" { fn GetDiskFreeSpaceExW(path:*const u16, available:*mut u64, total:*mut u64, free:*mut u64)->i32; }
        let path:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut available=0;
        if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) }==0 { return Err(crate::ui_format!("No se pudo consultar el espacio libre: {}","Could not check free space: {}",std::io::Error::last_os_error())); }
        Ok(available)
    }
    #[cfg(target_os = "macos")] {
        let output = std::process::Command::new("/bin/df").arg("-Pk").arg(path)
            .env("LC_ALL","C").output().map_err(|e| e.to_string())?;
        let data = String::from_utf8_lossy(&output.stdout);
        data.lines().nth(1).filter(|_| output.status.success())
            .and_then(|line| line.split_whitespace().nth(3))
            .and_then(|n| n.parse::<u64>().ok()).and_then(|kb| kb.checked_mul(1024))
            .ok_or_else(|| crate::i18n::text("Consulta de espacio libre no disponible en esta plataforma").into())
    }
    #[cfg(not(any(windows,target_os = "macos")))] { Err(crate::i18n::text("Consulta de espacio libre no disponible en esta plataforma").into()) }
}

#[cfg(all(test,any(windows,target_os="macos")))]
mod storage_tests {
    #[test] fn checks_write_and_removes_probe() {
        let dir=tempfile::tempdir().unwrap();
        assert!(super::storage(dir.path()).unwrap()>0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),0);
    }
    #[test] fn rejects_path_that_is_a_file() {
        let file=tempfile::NamedTempFile::new().unwrap();
        assert!(super::storage(file.path()).is_err());
    }
}
