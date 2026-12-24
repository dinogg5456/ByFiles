//! Runs FFmpeg without a window, without deadlocks, and never leaves it behind.
use byfiles_core::{ConvertError, JobCtx, Result};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::thread;
use std::time::Duration;

const STDERR_LINES: usize = 40;

pub struct Outcome {
    pub success: bool,
    /// Last lines of stderr, oldest first.
    pub errors: Vec<String>,
}

impl Outcome {
    /// The lines that explain a failure, short enough for a dialog.
    pub fn reason(&self) -> String {
        let useful: Vec<&str> = self
            .errors
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with("Conversion failed"))
            .collect();
        let text = useful[useful.len().saturating_sub(4)..].join("\n");
        if text.is_empty() { "FFmpeg stopped without an explanation".into() } else { text }
    }
}

/// Kills the child if anything makes us leave early.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn run(program: &Path, args: &[OsString], ctx: &JobCtx, on_stdout: &mut dyn FnMut(&[u8])) -> Result<Outcome> {
    ctx.check()?;
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let child = command
        .spawn()
        .map_err(|e| ConvertError::EngineUnavailable(format!("{} could not start: {e}", program.display())))?;
    #[cfg(windows)]
    job::adopt(&child);
    let mut child = Running(child);
    let (Some(mut stdout), Some(stderr)) = (child.0.stdout.take(), child.0.stderr.take()) else {
        return Err(ConvertError::Failed("FFmpeg pipes".into()));
    };

    let (tx, rx) = sync_channel::<Vec<u8>>(16);
    thread::spawn(move || {
        let mut buf = vec![0; 64 * 1024];
        while let Ok(n @ 1..) = stdout.read(&mut buf) {
            if tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let errors = thread::spawn(move || {
        let mut lines = VecDeque::new();
        let mut reader = BufReader::new(stderr);
        let mut line = Vec::new();
        // Bounded, in case something writes without ever ending the line.
        while let Ok(1..) = reader.by_ref().take(8192).read_until(b'\n', &mut line) {
            if lines.len() == STDERR_LINES {
                lines.pop_front();
            }
            lines.push_back(String::from_utf8_lossy(&line).trim_end().chars().take(500).collect());
            line.clear();
        }
        Vec::from(lines)
    });

    let poll = Duration::from_millis(40);
    loop {
        ctx.check()?;
        match rx.recv_timeout(poll) {
            Ok(data) => on_stdout(&data),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = loop {
        ctx.check()?;
        match child.0.try_wait()? {
            Some(status) => break status,
            None => thread::sleep(Duration::from_millis(5)),
        }
    };
    Ok(Outcome { success: status.success(), errors: errors.join().unwrap_or_default() })
}

/// Ties the children to this process, so a crash of the app does not leave them running.
#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::LazyLock;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;

    struct Job(Option<HANDLE>);
    // SAFETY: a job handle can be used from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    static JOB: LazyLock<Job> = LazyLock::new(|| unsafe {
        let Ok(job) = CreateJobObjectW(None, None) else { return Job(None) };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&info) as u32;
        let set =
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, std::ptr::from_ref(&info).cast(), size);
        Job(set.is_ok().then_some(job))
    });

    pub fn adopt(child: &Child) {
        if let Some(job) = JOB.0 {
            let _ = unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) };
        }
    }
}
