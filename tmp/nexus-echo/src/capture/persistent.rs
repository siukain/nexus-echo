use super::*;
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    process::Stdio,
    sync::Weak,
};
// Buffer at most 30 presentation times. Bound storage by
// distinct buffers as well as timestamps, even if WGC reissues a static frame.
struct FrameQueue {
    tx: mpsc::SyncSender<Arc<Vec<u8>>>,
    pending: Vec<Weak<Vec<u8>>>,
    limit: usize,
}
impl FrameQueue {
    fn new(limit: usize) -> (Self, mpsc::Receiver<Arc<Vec<u8>>>) {
        let (tx, rx) = mpsc::sync_channel(30);
        (
            Self {
                tx,
                pending: Vec::with_capacity(limit),
                limit,
            },
            rx,
        )
    }
    fn push(&mut self, pixels: &Arc<Vec<u8>>) -> Result<(), CaptureError> {
        self.pending.retain(|frame| frame.strong_count() != 0);
        let previous = self.pending.last().and_then(Weak::upgrade);
        let frame = match previous {
            Some(last) if Arc::ptr_eq(&last, pixels) || last.as_slice() == pixels.as_slice() => {
                last
            }
            _ => {
                if self.pending.len() >= self.limit {
                    return Err("Cola de video llena".into());
                }
                self.pending.push(Arc::downgrade(pixels));
                Arc::clone(pixels)
            }
        };
        self.tx.try_send(frame).map_err(|err| match err {
            mpsc::TrySendError::Full(_) => "Cola de video llena".into(),
            mpsc::TrySendError::Disconnected(_) => "FFmpeg cerró la entrada de video".into(),
        })
    }
}
fn queue_slots(width: u32, height: u32) -> usize {
    (6 * 1280 * 720 / (width * height)).clamp(6, 22) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_writer_preserves_all_timestamps_with_two_buffers() {
        let (mut queue, rx) = FrameQueue::new(2);
        for t in 0..30 {
            queue.push(&Arc::new(vec![t / 15; 4])).unwrap();
        }
        let frames: Vec<_> = rx.try_iter().collect();
        assert_eq!(frames.len(), 30);
        assert!(Arc::ptr_eq(&frames[0], &frames[14]));
        assert!(Arc::ptr_eq(&frames[15], &frames[29]));
        assert_eq!(frames[15][0], 1);
        assert!(queue.push(&Arc::new(vec![2; 4])).is_err());
        drop(frames);
        queue.push(&Arc::new(vec![2; 4])).unwrap();
    }

    #[test]
    fn frame_queue_respects_byte_budget() {
        for (w, h) in [(2, 2), (642, 392), (960, 540), (1280, 720)] {
            let slots = queue_slots(w, h);
            assert!(slots * w as usize * h as usize <= 6 * 1280 * 720);
        }
    }
}
// One encoder for a continuous interval. Interleaved AVI lets
// both streams share stdin without a network socket or named pipe.
const SAMPLES_PER_FRAME: usize = 48000 / 15;
fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn chunk(out: &mut impl Write, tag: &[u8; 4], bytes: &[u8]) -> io::Result<()> {
    out.write_all(tag)?;
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)?;
    if bytes.len() % 2 != 0 {
        out.write_all(&[0])?;
    }
    Ok(())
}
fn stream(
    header: &mut Vec<u8>,
    kind: &[u8; 8],
    scale: u32,
    rate: u32,
    sample: u32,
    format: &[u8],
) -> io::Result<()> {
    let mut list = b"strl".to_vec();
    let mut fields = kind.to_vec();
    fields.extend(words(&[
        0,
        0,
        0,
        scale,
        rate,
        0,
        0,
        0,
        u32::MAX,
        sample,
        0,
        0,
    ]));
    chunk(&mut list, b"strh", &fields)?;
    chunk(&mut list, b"strf", format)?;
    chunk(header, b"LIST", &list)
}
fn avi(out: &mut impl Write, (w, h): (u32, u32)) -> io::Result<()> {
    let mut header = b"hdrl".to_vec();
    chunk(
        &mut header,
        b"avih",
        &words(&[66667, 0, 0, 0x100, 0, 0, 2, 0, w, h, 0, 0, 0, 0]),
    )?;
    // Lossless PNG video and WAVE_FORMAT_IEEE_FLOAT mono.
    stream(
        &mut header,
        b"vidsMPNG",
        1,
        15,
        0,
        &words(&[
            40,
            w,
            h,
            1 | (24 << 16),
            u32::from_le_bytes(*b"MPNG"),
            w * h * 3,
            0,
            0,
            0,
            0,
        ]),
    )?;
    stream(
        &mut header,
        b"auds\0\0\0\0",
        4,
        192000,
        4,
        &words(&[3 | (1 << 16), 48000, 192000, 4 | (32 << 16)]),
    )?;
    out.write_all(b"RIFF\xff\xff\xff\xffAVI ")?;
    chunk(out, b"LIST", &header)?;
    out.write_all(b"LIST\xff\xff\xff\xffmovi")
}

fn encode_frame(
    size: (u32, u32),
    bgra: &[u8],
    rgb: &mut Vec<u8>,
    encoded: &mut Vec<u8>,
) -> io::Result<()> {
    rgb.clear();
    encoded.clear();
    // WGC's CPU surface is stored bottom-up for the native encoder.
    for line in bgra.chunks_exact(size.0 as usize * 4).rev() {
        for pixel in line.chunks_exact(4) {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    let mut encoder = png::Encoder::new(encoded, size.0, size.1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fastest);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb)?;
    writer.finish()?;
    Ok(())
}

fn feed(
    out: impl Write,
    size: (u32, u32),
    frames: mpsc::Receiver<Arc<Vec<u8>>>,
    pcm: mpsc::Receiver<Vec<u8>>,
) -> io::Result<usize> {
    // Batch AVI headers and chunks, but never hold a completed frame.
    let mut out = io::BufWriter::with_capacity(64 * 1024, out);
    avi(&mut out, size)?;
    let mut data = Vec::with_capacity(SAMPLES_PER_FRAME * 4 + 4096);
    let mut count = 0;
    let mut previous: Option<Arc<Vec<u8>>> = None;
    let mut rgb = Vec::with_capacity((size.0 * size.1 * 3) as usize);
    let mut encoded = Vec::new();
    for pixels in frames {
        if !previous
            .as_ref()
            .is_some_and(|last| Arc::ptr_eq(last, &pixels) || last == &pixels)
        {
            encode_frame(size, &pixels, &mut rgb, &mut encoded)?;
            previous = Some(pixels);
        }
        while data.len() < SAMPLES_PER_FRAME * 4 {
            let packet = pcm
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| io::Error::other("Faltan muestras para el video"))?;
            data.extend_from_slice(&packet);
        }
        chunk(&mut out, b"00dc", &encoded)?;
        chunk(&mut out, b"01wb", &data[..SAMPLES_PER_FRAME * 4])?;
        out.flush()?;
        data.drain(..SAMPLES_PER_FRAME * 4);
        count += 1;
    }
    out.flush()?;
    Ok(count)
}
type VideoPart = (std::path::PathBuf, i64, i64);
// A default anonymous pipe can block the producer on every small read.
// Keep one 640x360 BGRA frame in transit, independent of the FFmpeg queues.
fn input_pipe() -> io::Result<(Stdio, File)> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreatePipe(
            read: *mut RawHandle,
            write: *mut RawHandle,
            attrs: *const std::ffi::c_void,
            bytes: u32,
        ) -> i32;
    }
    let (mut read, mut write) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: both pointers refer to writable slots. Each new handle is
    // transferred once on success. Command duplicates only the read end.
    unsafe {
        if CreatePipe(&mut read, &mut write, std::ptr::null(), 1024 * 1024) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            Stdio::from(OwnedHandle::from_raw_handle(read)),
            File::from_raw_handle(write),
        ))
    }
}
fn closed(
    out: impl io::Read,
    dir: &Path,
    times: mpsc::Receiver<(i64, i64)>,
    tx: mpsc::SyncSender<VideoPart>,
) -> io::Result<usize> {
    let mut count = 0;
    for line in BufReader::new(out).lines() {
        let line = line?;
        let expected = format!("live-{count:08}.tmp");
        if line.split(',').next() != Some(expected.as_str()) {
            return Err(io::Error::other("Secuencia de video inconsistente"));
        }
        let (first, last) = times
            .recv_timeout(Duration::from_secs(2))
            .map_err(io::Error::other)?;
        tx.try_send((dir.join(expected), first, last))
            .map_err(io::Error::other)?;
        count += 1;
    }
    Ok(count)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    dir: &Path,
    size: (u32, u32),
    duration: Duration,
    origin: Arc<std::sync::atomic::AtomicI64>,
    tx: mpsc::SyncSender<VideoPart>,
    pcm: mpsc::Receiver<Vec<u8>>,
    latest: &Arc<Mutex<Option<Latest>>>,
    stop: Arc<AtomicBool>,
    check: impl Fn() -> Result<(), CaptureError>,
) -> Result<(), CaptureError> {
    // Keep the producer, audio drain and encoder responsive during CPU contention.
    // Restore the original class even on an early return. Never use high/realtime.
    use windows::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, NORMAL_PRIORITY_CLASS,
        SetPriorityClass,
    };
    struct RestorePriority;
    impl Drop for RestorePriority {
        fn drop(&mut self) {
            // SAFETY: the pseudo-handle always refers to this worker.
            unsafe { let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS); }
        }
    }
    // Respect a host-imposed class. A restricted job can also reject the change.
    let _priority = unsafe {
        let process = GetCurrentProcess();
        (GetPriorityClass(process) == NORMAL_PRIORITY_CLASS.0
            && SetPriorityClass(process, ABOVE_NORMAL_PRIORITY_CLASS).is_ok())
            .then(|| RestorePriority)
    };
    let encoder_priority = if _priority.is_some() { ABOVE_NORMAL_PRIORITY_CLASS.0 } else { 0 };
    // Only the CSV notification for a closed file admits it to the existing
    // validation, durability, and anchor path. Never trust a path from stdout.
    let (reader_end, input) = input_pipe()?;
    let mut child = Command::new("ffmpeg")
        .creation_flags(windows::Win32::System::Threading::DETACHED_PROCESS.0 | encoder_priority)
        .current_dir(dir)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-filter_threads",
            "1",
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-thread_queue_size",
            "2",
            "-threads:v",
            "1",
            "-f",
            "avi",
            "-i",
            "pipe:0",
            "-map",
            "0:v",
            "-map",
            "0:a",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-threads:v",
            "1",
            "-preset",
            "ultrafast",
            "-tune",
            "zerolatency",
            "-g",
            "15",
            "-sc_threshold",
            "0",
            "-bf",
            "0",
            "-c:a",
            "aac",
            "-threads:a",
            "1",
            "-f",
            "segment",
            "-avoid_negative_ts",
            "disabled",
            "-segment_format",
            "mp4",
            "-segment_time",
            "1",
            "-reset_timestamps",
            "1",
            "-segment_list_type",
            "csv",
            "-segment_list",
            "pipe:1",
            "live-%08d.tmp",
        ])
        .stdin(reader_end)
        .stdout(Stdio::piped())
        .spawn()?;
    eprintln!("persistent_encoder={}", child.id());
    let output = child.stdout.take().unwrap();
    let (mut frames, rx) = FrameQueue::new(queue_slots(size.0, size.1));
    let (stamp, times) = mpsc::sync_channel(16);
    let dir = dir.to_owned();
    let writer = thread::spawn(move || feed(input, size, rx, pcm));
    let reader = thread::spawn(move || closed(output, &dir, times, tx));
    let result = (|| -> Result<usize, CaptureError> {
        let begin = Instant::now();
        let (mut first, mut last, mut tick) = (0, 0, 0usize);
        while begin.elapsed() < duration && !stop.load(Ordering::Acquire) {
            check()?;
            if writer.is_finished() || reader.is_finished() {
                return Err("FFmpeg terminó durante la captura".into());
            }
            let target = begin + Duration::from_nanos(tick as u64 * 1_000_000_000 / 15);
            if Instant::now().saturating_duration_since(target) > Duration::from_millis(150) {
                return Err("Retraso del encoder supera 150 ms".into());
            }
            {
                let guard = latest.lock().map_err(|_| "Copia inaccesible")?;
                let frame = guard.as_ref().ok_or("Falta fotograma")?;
                last = presentation_time(qpc()?, frame.timestamp)?;
                if tick % 15 == 0 {
                    first = last;
                    if tick == 0 {
                        origin.store(first, Ordering::SeqCst);
                    }
                }
                frames.push(&frame.pixels)?;
            }
            tick += 1;
            if tick % 15 == 0 {
                stamp.try_send((first, last))?;
            }
            let next = begin + Duration::from_nanos(tick as u64 * 1_000_000_000 / 15);
            if let Some(delay) = next.checked_duration_since(Instant::now()) {
                thread::sleep(delay);
            }
        }
        if tick % 15 != 0 {
            stamp.try_send((first, last))?;
        }
        Ok(tick)
    })();
    drop(stamp);
    drop(frames);
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait()?.is_none() {
        if result.is_err() || Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let status = child.wait()?;
    let written = writer.join().map_err(|_| "Escritor interrumpido")?;
    let parts = reader.join().map_err(|_| "Lector interrumpido")?;
    let ticks = result?;
    if written? != ticks || !status.success() || parts? != ticks.div_ceil(15) {
        return Err("Salida incompleta de FFmpeg".into());
    }
    Ok(())
}
