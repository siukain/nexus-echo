use super::*;
use std::{
    f64::consts::TAU,
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use wasapi::DeviceEnumerator;

const FREQUENCY_ENV: &str = "COPILOT_WASAPI_SMOKE_FIXTURE_HZ";
const FIRST_HZ: u32 = 997;
const SECOND_HZ: u32 = 1597;

#[test]
#[ignore = "fixture entry point launched only by the opt-in WASAPI smoke"]
fn render_fixture() {
    let Ok(hz) = std::env::var(FREQUENCY_ENV) else {
        return;
    };
    let hz: u32 = hz.parse().unwrap();
    assert!(matches!(hz, FIRST_HZ | SECOND_HZ));
    let (stop, input) = mpsc::channel();
    thread::spawn(move || {
        let _ = io::stdin().read(&mut [0]);
        let _ = stop.send(());
    });

    wasapi::initialize_mta().ok().unwrap();
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { wasapi::deinitialize() }
        }
    }
    let _apartment = Apartment;
    let device = DeviceEnumerator::new()
        .unwrap()
        .get_default_device(Direction::Render)
        .unwrap();
    let mut client = device.get_iaudioclient().unwrap();
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    client
        .initialize_client(
            &format,
            Direction::Render,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            },
            None,
        )
        .unwrap();
    let event = client.set_get_eventhandle().unwrap();
    let renderer = client.get_audiorenderclient().unwrap();
    let mut frame = 0u64;
    let mut buffer = Vec::new();
    let mut write = || {
        let frames = client.get_available_space_in_frames().unwrap();
        if frames == 0 {
            return;
        }
        buffer.clear();
        for _ in 0..frames {
            let phase = TAU * f64::from(hz) * (frame % 48_000) as f64 / 48_000.0;
            let sample = (phase.sin() * 0.005) as f32;
            buffer.extend(sample.to_le_bytes());
            buffer.extend(sample.to_le_bytes());
            frame += 1;
        }
        renderer.write_to_device(&buffer, None).unwrap();
    };
    write();
    client.start_stream().unwrap();
    eprintln!("WASAPI fixture ready");
    io::stderr().flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while input.try_recv() == Err(mpsc::TryRecvError::Empty) && Instant::now() < deadline {
        let _ = event.wait_for_event(75);
        write();
    }
    client.stop_stream().unwrap();
}

struct Fixture(Child);
impl Fixture {
    fn launch(directory: &Path, name: &str, hz: u32) -> Self {
        let executable = directory.join(name);
        std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let mut fixture = Self(
            Command::new(executable)
                .args([
                    "--ignored",
                    "--exact",
                    "capture::application_loopback::smoke::render_fixture",
                    "--nocapture",
                ])
                .env(FREQUENCY_ENV, hz.to_string())
                .creation_flags(0x08000000)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let output = fixture.0.stderr.take().unwrap();
        let (tx, ready) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if line == "WASAPI fixture ready" {
                    let _ = tx.send(());
                } else {
                    eprintln!("WASAPI fixture: {line}");
                }
            }
        });
        ready
            .recv_timeout(Duration::from_secs(5))
            .expect("synthetic render source must start");
        fixture
    }

    fn finish(&mut self) -> Duration {
        let start = Instant::now();
        drop(self.0.stdin.take());
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success());
                return start.elapsed();
            }
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "fixture did not exit on stdin close"
            );
            thread::sleep(Duration::from_millis(15));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

struct Capture {
    samples: super::super::transcription_fanout::Consumer,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

impl Capture {
    fn launch(pid: u32) -> Self {
        let mut system = System::new();
        let target = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[target]),
            ProcessRefreshKind::new(),
        );
        let started = system.process(target).unwrap().start_time();
        let (producer, samples) = super::super::transcription_fanout::channel();
        let (ready, readiness) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || run(pid, started, flag, producer, ready));
        let capture = Self {
            samples,
            stop,
            thread: Some(thread),
        };
        readiness
            .recv_timeout(Duration::from_secs(5))
            .expect("capture ready deadline")
            .expect("WASAPI loopback failed to start");
        capture
    }

    fn spectrum(&self, after: u64) -> (f64, f64) {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let packet = self
                .samples
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("WASAPI did not produce a complete capture packet");
            if packet.pcm_f32.len() < 48_000 * 4 || packet.capture_qpc_100ns <= after {
                continue;
            }
            let count = packet.pcm_f32.len() / 4;
            let magnitude = |hz| {
                let (real, imaginary) = packet.pcm_f32.chunks_exact(4).enumerate().fold(
                    (0.0, 0.0),
                    |(real, imaginary), (index, bytes)| {
                        let sample = f64::from(f32::from_le_bytes(bytes.try_into().unwrap()));
                        let phase = TAU * f64::from(hz) * index as f64 / 48_000.0;
                        (
                            real + sample * phase.cos(),
                            imaginary + sample * phase.sin(),
                        )
                    },
                );
                real.hypot(imaginary) * 2.0 / count as f64
            };
            return (magnitude(FIRST_HZ), magnitude(SECOND_HZ));
        }
    }

    fn wait(&self) -> Duration {
        let start = Instant::now();
        while !self.thread.as_ref().unwrap().is_finished() {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "loopback did not stop"
            );
            thread::sleep(Duration::from_millis(10));
        }
        start.elapsed()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[test]
#[ignore = "requires a Windows render endpoint; plays low-amplitude synthetic tones"]
fn synthetic_process_isolation_and_cancellation() {
    let directory = tempfile::tempdir().unwrap();
    // These are our own test executables. Production source validation still applies.
    let mut first = Fixture::launch(directory.path(), "zoom.exe", FIRST_HZ);
    let mut second = Fixture::launch(directory.path(), "discord.exe", SECOND_HZ);
    println!("Synthetic source PIDs: {}, {}", first.0.id(), second.0.id());
    let selected = Capture::launch(first.0.id());
    let other = Capture::launch(second.0.id());
    let first_spectrum = selected.spectrum(0);
    let second_spectrum = other.spectrum(0);
    println!("997 Hz selected: {first_spectrum:?}; 1597 Hz selected: {second_spectrum:?}");
    assert!(first_spectrum.0 > 0.0001 && first_spectrum.0 > first_spectrum.1 * 30.0);
    assert!(second_spectrum.1 > 0.0001 && second_spectrum.1 > second_spectrum.0 * 30.0);

    selected.stop.store(true, Ordering::Release);
    let cancel_time = selected.wait();
    while other.samples.rx.try_recv().is_ok() {}
    let continuing = other.spectrum(0);
    assert!(continuing.1 > 0.0001 && continuing.1 > continuing.0 * 30.0);
    assert!(
        first.0.try_wait().unwrap().is_none(),
        "cancellation must not stop source"
    );
    let first_exit = first.finish();
    let second_exit = second.finish();
    let source_close = other.wait();

    // Capture has a Drop guard, so replace the joined handles with already finished handles.
    let mut selected = selected;
    let mut other = other;
    assert!(selected.thread.take().unwrap().join().unwrap().is_ok());
    let result = other.thread.take().unwrap().join().unwrap();
    assert_eq!(
        result.unwrap_err(),
        "La aplicación elegida se cerró o cambió"
    );
    println!(
        "Capture cancellation: {cancel_time:?}; source-loss detection: {source_close:?}; fixture exits: {first_exit:?}, {second_exit:?}"
    );
}
