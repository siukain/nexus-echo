//! Capture only the explicitly selected application process tree on Windows.
use super::transcription_fanout::{Batcher, Sender};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::SyncSender,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

fn valid_source(system: &mut System, pid: u32, started: u64) -> bool {
    let id = Pid::from_u32(pid);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), ProcessRefreshKind::new());
    system.process(id).is_some_and(|p| {
        p.start_time() == started
            && matches!(
                p.name().to_string_lossy().to_ascii_lowercase().as_str(),
                "zoom.exe" | "discord.exe" | "discordptb.exe" | "discordcanary.exe"
            )
    })
}

pub fn run(
    pid: u32,
    started: u64,
    stop: Arc<AtomicBool>,
    sender: Sender,
    ready: SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let mut ready = Some(ready);
    let result = run_inner(pid, started, stop, sender, &mut ready);
    if let Err(error) = &result {
        if let Some(ready) = ready {
            let _ = ready.send(Err(error.clone()));
        }
    }
    result
}
fn run_inner(
    pid: u32,
    started: u64,
    stop: Arc<AtomicBool>,
    sender: Sender,
    ready: &mut Option<SyncSender<Result<(), String>>>,
) -> Result<(), String> {
    let mut system = System::new();
    struct Target(HANDLE);
    impl Drop for Target {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    let target = Target(
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
            .map_err(|_| "La aplicación elegida dejó de estar disponible")?,
    );
    let running = || (unsafe { WaitForSingleObject(target.0, 0) }) == WAIT_TIMEOUT;
    if !valid_source(&mut system, pid, started) {
        return Err("La aplicación elegida cambió o dejó de estar disponible".into());
    }
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    wasapi::initialize_mta().ok().map_err(|e| e.to_string())?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { wasapi::deinitialize() }
        }
    }
    let _apartment = Apartment;
    let mut engine =
        AudioClient::new_application_loopback_client(pid, true).map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
    let event = engine.set_get_eventhandle().map_err(|e| e.to_string())?;
    let capture = engine.get_audiocaptureclient().map_err(|e| e.to_string())?;
    if !running() {
        return Err("La aplicación elegida cambió durante el inicio".into());
    }
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    engine.start_stream().map_err(|e| e.to_string())?;
    if let Some(ready) = ready.take() {
        ready.send(Ok(())).map_err(|_| "Inicio cancelado")?;
    }
    let mut batch = Batcher::new(sender);
    let mut raw = Vec::new();
    while !stop.load(Ordering::Acquire) {
        if !running() {
            return Err("La aplicación elegida se cerró o cambió".into());
        }
        while let Some(frames) = capture
            .get_next_packet_size()
            .map_err(|e| e.to_string())?
            .filter(|n| *n > 0)
        {
            if stop.load(Ordering::Acquire) {
                break;
            }
            if !running() {
                return Err("La aplicación elegida se cerró o cambió".into());
            }
            if frames > 48_000 {
                return Err("Paquete de aplicación demasiado grande".into());
            }
            raw.resize(frames as usize * 8, 0);
            let (read, info) = capture
                .read_from_device(&mut raw)
                .map_err(|e| e.to_string())?;
            if info.flags.timestamp_error {
                return Err("Marca de tiempo de aplicación inválida".into());
            }
            let mut mono = Vec::with_capacity(read as usize * 4);
            for frame in raw[..read as usize * 8].chunks_exact(8) {
                let a = f32::from_le_bytes(frame[..4].try_into().unwrap());
                let b = f32::from_le_bytes(frame[4..].try_into().unwrap());
                let sample = if info.flags.silent || !a.is_finite() || !b.is_finite() {
                    0.0
                } else {
                    a * 0.5 + b * 0.5
                };
                mono.extend(sample.to_le_bytes());
            }
            batch
                .push(&mono, info.timestamp, info.flags.data_discontinuity)
                .map_err(str::to_owned)?;
        }
        let _ = event.wait_for_event(150);
    }
    engine.stop_stream().map_err(|e| e.to_string())?;
    Ok(())
}

/// Ocho segundos locales. Los paquetes permanecen en memoria y se descartan.
pub fn probe(pid:u32, started:u64) -> Result<f32,String> {
    use std::{sync::mpsc, thread, time::{Duration,Instant}};
    let stop=Arc::new(AtomicBool::new(false));
    let (producer,consumer)=super::transcription_fanout::channel();
    let (ready_tx,ready_rx)=mpsc::sync_channel(1);
    let stop_worker=stop.clone();
    let worker=thread::spawn(move || run(pid,started,stop_worker,producer,ready_tx));
    let ready=ready_rx.recv_timeout(Duration::from_secs(5)).map_err(|_|"La aplicación no respondió a tiempo".to_owned()).and_then(|r|r);
    let mut peak=0f32;
    if ready.is_ok() {
        let deadline=Instant::now()+Duration::from_secs(8);
        while Instant::now()<deadline {
            match consumer.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(packet)=>update_peak(&mut peak,&packet.pcm_f32),
                Err(mpsc::RecvTimeoutError::Timeout)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>break,
            }
        }
    }
    stop.store(true,Ordering::Release);
    let result=worker.join().map_err(|_|"La prueba de aplicación terminó inesperadamente".to_owned())?;
    ready?; result?; Ok(peak)
}
fn update_peak(peak:&mut f32, pcm:&[u8]) {
    for sample in pcm.chunks_exact(4) { let value=f32::from_le_bytes(sample.try_into().unwrap()).abs(); if value.is_finite() { *peak=peak.max(value.min(1.0)); } }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn synthetic_meter_uses_only_supplied_samples() {
        let mut peak=0.0; update_peak(&mut peak,&[0.0f32, -0.5, f32::NAN, 0.25].into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>());
        assert_eq!(peak,0.5);
    }
    #[test]
    fn rejects_a_process_outside_the_source_list_before_capture() {
        let mut system = System::new();
        let pid = std::process::id();
        let target = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[target]),
            ProcessRefreshKind::new(),
        );
        let started = system.process(target).unwrap().start_time();
        let (samples, consumer) = super::super::transcription_fanout::channel();
        let (ready, readiness) = mpsc::sync_channel(1);
        assert!(
            run(
                pid,
                started,
                Arc::new(AtomicBool::new(false)),
                samples,
                ready
            )
            .is_err()
        );
        assert!(readiness.recv().unwrap().is_err());
        assert!(consumer.rx.try_recv().is_err());
    }
}

#[cfg(test)]
#[path = "application_loopback_smoke.rs"]
mod smoke;
