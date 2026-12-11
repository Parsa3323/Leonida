//! Keeps the programs Leonida starts from outliving it.

use std::process::Child;
use std::time::{Duration, Instant};

/// Wait for `child` to end. False if it's still running after `secs`.
pub fn ended(child: &mut Child, secs: u64) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::{Console, JobObjects};

    /// Have Windows end `child` when this process ends, even by a crash.
    pub fn tie(child: &Child) {
        static JOB: OnceLock<usize> = OnceLock::new();
        unsafe {
            // Never closed: Windows does that when this process ends.
            let job = *JOB.get_or_init(|| {
                let job = JobObjects::CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let mut info: JobObjects::JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags =
                    JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                JobObjects::SetInformationJobObject(
                    job,
                    JobObjects::JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                );
                job as usize
            });
            JobObjects::AssignProcessToJobObject(job as _, child.as_raw_handle() as _);
        }
    }

    /// Let programs started from here be asked to end. One that ignores Ctrl+C
    /// passes that on, and this process may have got it that way.
    pub fn heed_ctrl_c() {
        unsafe { Console::SetConsoleCtrlHandler(None, 0) };
    }

    /// Ask a program that has its own hidden console to end, as Ctrl+C does.
    pub fn ask_to_end(child: &mut Child) {
        unsafe {
            Console::FreeConsole();
            if Console::AttachConsole(child.id()) == 0 {
                return;
            }
            // It reaches every program on that console, this one included.
            Console::SetConsoleCtrlHandler(None, 1);
            Console::GenerateConsoleCtrlEvent(Console::CTRL_C_EVENT, 0);
            super::ended(child, 6);
            Console::FreeConsole();
            Console::SetConsoleCtrlHandler(None, 0);
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::process::{Child, Command};

    pub fn tie(_: &Child) {}

    pub fn heed_ctrl_c() {}

    pub fn ask_to_end(child: &mut Child) {
        let _ = Command::new("kill").arg(child.id().to_string()).status();
        super::ended(child, 6);
    }
}

pub use imp::{ask_to_end, heed_ctrl_c, tie};
