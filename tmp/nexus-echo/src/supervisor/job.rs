#[cfg(windows)]
pub struct Job(windows::Win32::Foundation::HANDLE);
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
impl Job {
    pub fn attach(child: &std::process::Child) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows::{core::PCWSTR, Win32::{Foundation::{CloseHandle, HANDLE}, System::JobObjects::{CreateJobObjectW, SetInformationJobObject, AssignProcessToJobObject, JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE}}};
        unsafe {
            let handle = CreateJobObjectW(None, PCWSTR::null()).map_err(|e| e.to_string())?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = SetInformationJobObject(handle, JobObjectExtendedLimitInformation, &limits as *const _ as _, std::mem::size_of_val(&limits) as u32)
                .and_then(|_| AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle())));
            if let Err(e) = configured { let _ = CloseHandle(handle); return Err(format!("No se pudo proteger el proceso hijo: {e}")); }
            Ok(Self(handle))
        }
    }
}
#[cfg(windows)]
impl Drop for Job { fn drop(&mut self) { unsafe { let _ = windows::Win32::Foundation::CloseHandle(self.0); } } }

#[cfg(all(test, windows))]
mod tests {
    use super::Job;
    use std::{io::{BufRead, BufReader, Write}, process::{Command, Stdio}, time::Duration};
    use windows::Win32::{Foundation::{CloseHandle, WAIT_OBJECT_0}, System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE}};

    #[test]
    fn job_child() {
        if std::env::var_os("GPUI_JOB_TEST_CHILD").is_none() { return; }
        let child = Command::new("cmd.exe").args(["/C", "ping -t 127.0.0.1 >NUL"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let _job = Job::attach(&child).unwrap();
        println!("JOB_CHILD_PID={}", child.id());
        std::io::stdout().flush().unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn child_exits_when_supervisor_is_killed() {
        let mut parent = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "supervisor::job::tests::job_child", "--nocapture"])
            .env("GPUI_JOB_TEST_CHILD", "1").stdout(Stdio::piped()).spawn().unwrap();
        let mut lines = BufReader::new(parent.stdout.take().unwrap()).lines();
        let pid = lines.by_ref().find_map(|line| line.ok()?.strip_prefix("JOB_CHILD_PID=")?.parse::<u32>().ok()).expect("helper did not report child");
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).unwrap();
            parent.kill().unwrap(); parent.wait().unwrap();
            let result = WaitForSingleObject(process, 5000);
            let _ = CloseHandle(process);
            assert_eq!(result, WAIT_OBJECT_0, "child survived supervisor termination");
        }
    }
}

