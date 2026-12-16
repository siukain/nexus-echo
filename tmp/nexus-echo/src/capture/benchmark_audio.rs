//! Test tone for controlled benchmarks. Never opens an input endpoint.
use super::audio::AudioPacket;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceFrequency(out: *mut i64) -> i32;
    fn QueryPerformanceCounter(out: *mut i64) -> i32;
}
pub(super) fn run(
    stop: Arc<AtomicBool>,
    tx: SyncSender<AudioPacket>,
    ready: SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let (mut ticks, mut freq) = (0, 0);
    // SAFETY: both Win32 APIs write one signed LARGE_INTEGER into local storage.
    if unsafe {
        QueryPerformanceFrequency(&mut freq) == 0 || QueryPerformanceCounter(&mut ticks) == 0
    } || freq <= 0
    {
        let _ = ready.send(Err("QPC no disponible".into()));
        return Err("QPC no disponible".into());
    }
    let origin = (ticks as u128 * 10_000_000 / freq as u128) as u64;
    let now = Instant::now();
    let bytes: Vec<u8> = (0..480)
        .flat_map(|i| {
            (0.1 * (std::f32::consts::TAU * 500. * i as f32 / 48000.).sin()).to_le_bytes()
        })
        .collect();
    ready.send(Ok(())).map_err(|e| e.to_string())?;
    let markers = std::env::var("MC_SYNC_MARKERS").as_deref()==Ok("1");
    for i in 0u64.. {
        if stop.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis((i + 1) * 10).saturating_sub(now.elapsed()));
        tx.try_send(AudioPacket {
            bytes: if markers && (origin/10_000+i*10)%2000>=400 {vec![0;bytes.len()]} else {bytes.clone()},
            timestamp_100ns: origin + i * 100000,
            device_index: i * 480,
            discontinuity: false,
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

