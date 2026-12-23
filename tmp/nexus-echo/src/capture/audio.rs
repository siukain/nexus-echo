//! Microphone input primitive. The recording pipeline does not yet consume it.
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc::SyncSender, Arc};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat, WasapiError};
/// Lists active input endpoints on an owned COM thread; no device is opened.
pub fn list_microphones() -> Result<Vec<serde_json::Value>, String> {
    std::thread::spawn(|| {
        wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;
        struct Apartment; impl Drop for Apartment { fn drop(&mut self) { unsafe { wasapi::deinitialize() } } }
        let _apartment=Apartment;
        let enumerator=DeviceEnumerator::new().map_err(|e|e.to_string())?;
        let devices=enumerator.get_device_collection(Direction::Capture).map_err(|e|e.to_string())?;
        let mut result=Vec::new();
        for device in &devices { let device=device.map_err(|e|e.to_string())?; result.push(serde_json::json!({"id":device.get_id().map_err(|e|e.to_string())?,"name":device.get_friendlyname().map_err(|e|e.to_string())?})); }
        Ok(result)
    }).join().map_err(|_|"No se pudo enumerar micrófonos".to_string())?
}
pub fn default_microphone_id() -> Result<String,String> {
    std::thread::spawn(|| {
        wasapi::initialize_mta().ok().map_err(|e|e.to_string())?;
        struct Apartment; impl Drop for Apartment { fn drop(&mut self) { unsafe { wasapi::deinitialize() } } }
        let _apartment=Apartment;
        DeviceEnumerator::new().map_err(|e|e.to_string())?.get_default_device(Direction::Capture).map_err(|e|e.to_string())?.get_id().map_err(|e|e.to_string())
    }).join().map_err(|_|"No se pudo consultar el micrófono".to_owned())?
}
pub fn run_selected(stop:Arc<AtomicBool>, packets:SyncSender<AudioPacket>, ready:SyncSender<Result<(),String>>, fanout:Option<super::transcription_fanout::Sender>, id:Option<String>) -> Result<(),String> {
    run_input(stop,Some(packets),ready,fanout,id)
}
const ACCESS_DENIED: &str = "Windows denegó el acceso al micrófono";
const UNAVAILABLE: &str = "El micrófono fue desconectado o dejó de estar disponible";

fn endpoint_failure(code: u32) -> Option<&'static str> {
    match code {
        0x80070005 => Some(ACCESS_DENIED), // E_ACCESSDENIED
        0x88890004 | 0x80070490 => Some(UNAVAILABLE), // device invalidated / endpoint not found
        _ => None,
    }
}

fn microphone_error(error: WasapiError) -> String {
    if let WasapiError::Windows(e) = &error {
        if let Some(message) = endpoint_failure(e.code().0 as u32) {
            return message.into();
        }
    }
    format!("Error del micrófono: {error}")
}

// Expose only stable categories to the diagnostic client, never driver details.
pub fn probe_failure(error: &str) -> &'static str {
    match error {
        ACCESS_DENIED => "microphone_access_denied",
        UNAVAILABLE => "microphone_unavailable",
        _ => "microphone_error",
    }
}

#[cfg(test)]
#[test]
fn maps_windows_probe_failures_without_opening_audio() {
    for (code, tag) in [(0x80070005, "microphone_access_denied"),
                        (0x88890004, "microphone_unavailable"),
                        (0x80070490, "microphone_unavailable")] {
        assert_eq!(probe_failure(endpoint_failure(code).unwrap()), tag);
    }
    assert_eq!(endpoint_failure(0x80004005), None);
    assert_eq!(probe_failure("unknown driver failure"), "microphone_error");
}
pub struct AudioPacket { pub bytes: Vec<u8>, pub timestamp_100ns: u64, pub device_index: u64, pub discontinuity: bool }
/// Runs on a dedicated COM thread. An overflowing queue or invalid timestamp stops capture.
pub fn run(stop: Arc<AtomicBool>, packets: SyncSender<AudioPacket>, ready: SyncSender<Result<(), String>>) -> Result<(), String> {
    run_with_fanout(stop, packets, ready, None)
}
pub fn run_with_fanout(stop: Arc<AtomicBool>, packets: SyncSender<AudioPacket>, ready: SyncSender<Result<(), String>>, fanout: Option<super::transcription_fanout::Sender>) -> Result<(), String> {
    run_input(stop, Some(packets), ready, fanout, None)
}
pub fn run_transcription(stop: Arc<AtomicBool>, ready: SyncSender<Result<(), String>>, sender: super::transcription_fanout::Sender, microphone_id: Option<String>) -> Result<(), String> {
    run_input(stop, None, ready, Some(sender), microphone_id)
}
fn run_input(stop: Arc<AtomicBool>, packets: Option<SyncSender<AudioPacket>>, ready: SyncSender<Result<(), String>>, fanout:Option<super::transcription_fanout::Sender>, microphone_id: Option<String>) -> Result<(), String> {
    let mut ready = Some(ready);
    let result = run_inner(stop, packets, &mut ready, fanout, microphone_id);
    if let Err(ref error) = result { if let Some(channel) = ready { let _ = channel.send(Err(error.clone())); } }
    result
}
fn run_inner(stop: Arc<AtomicBool>, packets: Option<SyncSender<AudioPacket>>, ready: &mut Option<SyncSender<Result<(), String>>>, fanout:Option<super::transcription_fanout::Sender>, microphone_id: Option<String>) -> Result<(), String> {
    wasapi::initialize_mta().ok().map_err(|e| e.to_string())?;
    struct Apartment;
    impl Drop for Apartment { fn drop(&mut self) { unsafe { wasapi::deinitialize() } } }
    let _apartment = Apartment;
    let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
    let device = match microphone_id {
        Some(id) => enumerator.get_device(&id),
        None => enumerator.get_default_device(Direction::Capture),
    }.map_err(microphone_error)?;
    let mut client = device.get_iaudioclient().map_err(microphone_error)?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 1, None);
    client.initialize_client(&format, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 }, None).map_err(microphone_error)?;
    let event = client.set_get_eventhandle().map_err(microphone_error)?;
    let capture = client.get_audiocaptureclient().map_err(microphone_error)?;
    if stop.load(Ordering::Acquire) { return Ok(()); }
    client.start_stream().map_err(microphone_error)?;
    if let Some(channel) = ready.take() { channel.send(Ok(())).map_err(|e| e.to_string())?; }

    let mut last_packet = std::time::Instant::now();
    let mut batch=fanout.map(super::transcription_fanout::Batcher::new);
    while !stop.load(Ordering::Acquire) {
        while let Some(frames) = capture.get_next_packet_size().map_err(microphone_error)?.filter(|n| *n > 0) {
            if stop.load(Ordering::Acquire) { break; }
            if frames > 48_000 { return Err("Paquete de micrófono demasiado grande".into()); }
            let mut bytes = vec![0; frames as usize * 4];
            let (read, info) = capture.read_from_device(&mut bytes).map_err(microphone_error)?;
            if info.flags.timestamp_error { return Err("Marca de tiempo inválida en micrófono".into()); }

            if read > 0 { last_packet = std::time::Instant::now(); }
            bytes.truncate(read as usize * 4);
            if info.flags.silent { bytes.fill(0); }
            if !bytes.is_empty() {
                if let Some(batch)=&mut batch { batch.push(&bytes,info.timestamp,info.flags.data_discontinuity).map_err(str::to_owned)?; }
                if let Some(packets)=&packets {
                    packets.try_send(AudioPacket { bytes, timestamp_100ns: info.timestamp, device_index: info.index, discontinuity: info.flags.data_discontinuity }).map_err(|e| format!("Cola de micrófono no disponible: {e}"))?;
                }
            }
        }
        if last_packet.elapsed() >= std::time::Duration::from_secs(2) { return Err("El micrófono dejó de entregar audio durante 2 segundos".into()); }
        let _ = event.wait_for_event(150);
    }
    if let (Some(_), Some(batch)) = (&packets, &mut batch) { let _ = batch.flush(); }
    client.stop_stream().map_err(|e| e.to_string())?;
    Ok(())
}
/// Short diagnostic that reports byte count and validates that the queue remains bounded.
pub fn probe(microphone_id: Option<String>) -> Result<(u64, f32), String> {
    use std::{sync::mpsc, thread, time::Duration};
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::sync_channel::<AudioPacket>(64);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread_stop = stop.clone();
    let worker = thread::spawn(move || run_input(thread_stop, Some(tx), ready_tx, None, microphone_id));
    let readiness = ready_rx.recv().map_err(|e| e.to_string()).and_then(|v| v);
    let mut bytes = 0u64; let mut peak = 0.0_f32;
    if readiness.is_ok() {
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        while std::time::Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(packet) => { if packet.timestamp_100ns == 0 { stop.store(true, Ordering::Release); let _ = worker.join(); return Err("Micrófono sin marca de tiempo".into()); } bytes += packet.bytes.len() as u64;
                    for sample in packet.bytes.chunks_exact(4) {
                        let level = f32::from_le_bytes(sample.try_into().unwrap()).abs();
                        if level.is_finite() { peak = peak.max(level.min(1.0)); }
                    } }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
    stop.store(true, Ordering::Release);
    let result = worker.join().map_err(|_| "Hilo de micrófono terminó inesperadamente".to_string())?;
    readiness?; result?; if bytes == 0 { return Err("Micrófono no entregó muestras".into()); } Ok((bytes,peak))
}
