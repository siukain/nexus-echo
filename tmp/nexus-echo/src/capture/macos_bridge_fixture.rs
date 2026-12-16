use super::*;
use std::{
    fs,
    io::BufReader,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

const HELPER: &str = r#"
param([string]$Directory)
$ErrorActionPreference = 'Stop'
$fixture = $env:COPILOT_MACOS_BRIDGE_FIXTURE
$case = $env:COPILOT_MACOS_BRIDGE_CASE
$next = 0
$pending = ''
$closing = $false
[IO.File]::WriteAllText((Join-Path $fixture 'pid.txt'), [string]$PID)
function Event($name, $details = @{}) {
    $details['version'] = 1
    $details['event'] = $name
    [Console]::WriteLine(($details | ConvertTo-Json -Compress))
}
function Segment([int]$index, [bool]$final) {
    $file = "helper-01234567-89ab-4cde-8f01-23456789abcd-${index}.mp4.tmp"
    $start = 2000 * $index
    $duration = if ($final) { 1000 } else { 2000 }
    $source = if ($final) { 'last.mp4' } else { 'first.mp4' }
    $target = [IO.Path]::Combine($Directory, $file)
    if ($final -and $case -eq 'corrupt') { [IO.File]::WriteAllText($target, 'invalid MP4') }
    else { [IO.File]::Copy((Join-Path $fixture $source), $target) }
    Event 'segment_ready' @{file=$file; start_ms=$start; end_ms=$start+$duration}
    $file
}
Event 'ready'
while ($null -ne ($line = [Console]::ReadLine())) {
    $request = $line | ConvertFrom-Json
    if ($request.version -ne 1) { throw 'Unexpected version' }
    switch ($request.command) {
        'select' {
            if ($case -eq 'cancel') { Event 'selection_cancelled' }
            elseif ($case -ne 'stop_picker') { Event 'selected' }
        }
        'start' {
            Event 'recording'
            $pending = Segment 0 $false
        }
        'stop' {
            if ($case -eq 'stop_picker') { Event 'stopped' }
            else {
                if ($pending -ne '') { throw 'Sent stop before committing previous fragment' }
                $closing = $true
                $pending = Segment 1 $true
            }
        }
        'segment_ack' {
            if ($pending -eq '' -or $request.file -ne $pending) { throw 'Wrong ACK' }
            if ([IO.File]::Exists([IO.Path]::Combine($Directory, $pending))) { throw 'ACK sent before moving segment' }
            $manifest = [IO.File]::ReadAllText([IO.Path]::Combine($Directory, 'manifest.json')) | ConvertFrom-Json
            if ($manifest.segments.Count -ne $next + 1 -or $manifest.segments[$next].sequence -ne $next) {
                throw 'ACK sent before publishing manifest'
            }
            [IO.File]::AppendAllText((Join-Path $fixture 'ack.txt'), "$next`n")
            $next++
            $pending = ''
            if ($closing) { Event 'stopped' }
        }
        'shutdown' { exit 0 }
        default { throw 'Unexpected command' }
    }
}
"#;

#[test]
fn worker_child() {
    let Some(fixture) = std::env::var_os("COPILOT_MACOS_BRIDGE_FIXTURE") else {
        return;
    };
    let script = PathBuf::from(fixture).join("helper.ps1");
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        script.to_str().unwrap(),
    ];
    protocol_run(Some((PathBuf::from("powershell.exe"), &args))).unwrap();
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    output: Receiver<Value>,
}

impl Worker {
    fn launch(fixture: &Path, scenario: &str) -> Self {
        fs::write(fixture.join("helper.ps1"), HELPER).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "macos_bridge_fixture::worker_child",
                "--nocapture",
            ])
            .env("COPILOT_MACOS_BRIDGE_FIXTURE", fixture)
            .env("COPILOT_MACOS_BRIDGE_CASE", scenario)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(event) = line
                    .find('{')
                    .and_then(|index| serde_json::from_str(&line[index..]).ok())
                {
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            child,
            stdin,
            output,
        }
    }

    fn command(&mut self, name: &str, directory: &Path) {
        let request = json!({"version":1,"command":name,"request_id":name,"recording_id":"mac-fixture","directory":directory});
        writeln!(self.stdin, "{request}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn expect(&self, event: &str, request: &str) -> Value {
        let value = self
            .output
            .recv_timeout(Duration::from_secs(8))
            .expect("worker event timed out");
        assert_eq!(value["event"], event, "{value}");
        assert_eq!(value["request_id"], request, "{value}");
        assert_eq!(value["recording_id"], "mac-fixture", "{value}");
        value
    }

    fn finish(&mut self, directory: &Path) {
        self.command("shutdown", directory);
        self.expect("stopped", "shutdown");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(Instant::now() < deadline, "worker did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn make_sample(path: &Path, seconds: &str) {
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x64:rate=15",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                seconds,
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-y"
            ])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

fn assert_helper_exited(fixture: &Path) {
    let pid = fs::read_to_string(fixture.join("pid.txt"))
        .unwrap()
        .parse()
        .unwrap();
    // If the exited process is already gone, OpenProcess returns ERROR_INVALID_PARAMETER.
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(handle) => {
            let wait = unsafe { WaitForSingleObject(handle, 1000) };
            let _ = unsafe { CloseHandle(handle) };
            assert_eq!(wait, WAIT_OBJECT_0, "helper process remained running");
        }
        Err(error) => assert_eq!(error.code().0 as u32, 0x80070057),
    }
}

#[test]
fn selects_before_recording_and_acks_only_durably_committed_segments() {
    for scenario in ["success", "corrupt"] {
        let fixture = tempfile::tempdir().unwrap();
        make_sample(&fixture.path().join("first.mp4"), "2");
        make_sample(&fixture.path().join("last.mp4"), "1");
        let directory = fixture.path().join("recording");
        fs::create_dir(&directory).unwrap();
        let mut worker = Worker::launch(fixture.path(), scenario);
        worker.command("select_native", &directory);
        worker.expect("selecting", "select_native");
        worker.expect("selected", "select_native");
        assert!(matches!(
            worker.output.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);

        worker.command("start_native", &directory);
        worker.expect("recording", "start_native");
        let first = worker.expect("fragment_committed", "start_native");
        assert_eq!(first["fragment_sequence"], 0);
        assert_eq!(first["end_ms"], 2000);
        worker.command("stop", &directory);

        if scenario == "success" {
            let final_segment = worker.expect("fragment_committed", "stop");
            assert_eq!(final_segment["fragment_sequence"], 1);
            assert_eq!(final_segment["start_ms"], 2000);
            assert_eq!(final_segment["end_ms"], 3000);
            worker.expect("stopped", "stop");
        } else {
            worker.expect("error", "stop");
        }
        worker.finish(&directory);
        assert_helper_exited(fixture.path());
        let ack = fs::read_to_string(fixture.path().join("ack.txt")).unwrap();
        let recovery = recording::recover(&directory).unwrap();
        if scenario == "success" {
            assert_eq!(ack, "0\n1\n");
            assert_eq!(recovery.prefix.len(), 2);
            assert!(recovery.incomplete.is_empty());
        } else {
            assert_eq!(ack, "0\n");
            assert_eq!(recovery.prefix.len(), 1);
            assert_eq!(recovery.incomplete.len(), 1);
        }
    }
}

#[test]
fn ends_picker_on_cancel_without_recording() {
    for scenario in ["cancel", "stop_picker"] {
        let fixture = tempfile::tempdir().unwrap();
        let directory = fixture.path().join("recording");
        fs::create_dir(&directory).unwrap();
        let mut worker = Worker::launch(fixture.path(), scenario);
        worker.command("select_native", &directory);
        worker.expect("selecting", "select_native");
        if scenario == "cancel" {
            worker.expect("selection_cancelled", "select_native");
        } else {
            worker.command("stop", &directory);
            worker.expect("stopped", "stop");
        }
        worker.finish(&directory);
        assert_helper_exited(fixture.path());
        assert_eq!(fs::read_dir(directory).unwrap().count(), 0);
    }
}

#[test]
fn helper_exits_on_eof_after_forced_worker_exit() {
    let fixture = tempfile::tempdir().unwrap();
    let directory = fixture.path().join("recording");
    fs::create_dir(&directory).unwrap();
    let mut worker = Worker::launch(fixture.path(), "force_exit");
    worker.command("select_native", &directory);
    worker.expect("selecting", "select_native");
    worker.expect("selected", "select_native");
    worker.child.kill().unwrap();
    worker.child.wait().unwrap();
    assert_helper_exited(fixture.path());
    assert_eq!(fs::read_dir(directory).unwrap().count(), 0);
}
