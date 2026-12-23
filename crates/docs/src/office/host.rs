//! The Office process behind an automation object: who it is, whether it is ours, and how to end it
//! without ever touching the one the user has open.
use super::com::Obj;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0};
use windows::Win32::System::Com::Marshal::{CoMarshalInterface, CoReleaseMarshalData};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{MSHCTX_LOCAL, MSHLFLAGS_NORMAL, STREAM_SEEK_SET};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::{BOOL, IUnknown, Interface, PCWSTR};

/// Ids of the running processes with this file name.
pub fn processes(exe: &str) -> Vec<u32> {
    let mut out = Vec::new();
    // SAFETY: the entry declares its size; the snapshot is closed.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e);
        while more.is_ok() {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..end]).eq_ignore_ascii_case(exe) {
                out.push(e.th32ProcessID);
            }
            more = Process32NextW(snap, &mut e);
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Low 16 bits of the server's process id, taken from the marshalled reference: COM stores it in
/// the interface id of the stub (IPID). 0xFFFF means it did not fit.
fn server_mark(obj: &Obj) -> Option<u16> {
    let unknown: IUnknown = obj.0.cast().ok()?;
    // SAFETY: the stream owns its memory; the marshalled reference is released before leaving.
    unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true).ok()?;
        CoMarshalInterface(&stream, &IUnknown::IID, &unknown, MSHCTX_LOCAL.0 as u32, None, MSHLFLAGS_NORMAL.0 as u32)
            .ok()?;
        let memory = GetHGlobalFromStream(&stream).ok()?;
        let size = GlobalSize(memory);
        let p = GlobalLock(memory) as *const u8;
        let mut mark = None;
        if !p.is_null() {
            let bytes = std::slice::from_raw_parts(p, size);
            // OBJREF: "MEOW", flags, iid; then STDOBJREF: flags, refs, oxid, oid, ipid.
            const IPID: usize = 24 + 4 + 4 + 8 + 8;
            if bytes.starts_with(b"MEOW") && bytes.len() >= IPID + 16 {
                mark = Some(u16::from_le_bytes([bytes[IPID + 4], bytes[IPID + 5]]));
            }
            let _ = GlobalUnlock(memory);
        }
        let _ = stream.Seek(0, STREAM_SEEK_SET, None);
        let _ = CoReleaseMarshalData(&stream);
        mark
    }
}

pub struct Host {
    pub pid: Option<u32>,
    /// It was already running (PowerPoint has a single instance): never quit or kill it.
    pub shared: bool,
    process: Option<HANDLE>,
    job: Option<HANDLE>,
}

// SAFETY: process and job handles may be used from any thread.
unsafe impl Send for Host {}

impl Host {
    /// `before`: processes of the same program seen just before creating `obj`.
    pub fn identify(obj: &Obj, exe: &str, before: &[u32]) -> Self {
        let now = processes(exe);
        let mark = server_mark(obj);
        let mut found: Vec<u32> = match mark {
            Some(m) if m != u16::MAX => now.iter().copied().filter(|p| *p as u16 == m).collect(),
            _ => now.iter().copied().filter(|p| !before.contains(p)).collect(),
        };
        let mut host = Self { pid: None, shared: false, process: None, job: None };
        if found.len() != 1 {
            // Uncertain: keep hands off, as if it were the user's.
            host.shared = now.iter().any(|p| before.contains(p));
            return host;
        }
        let pid = found.remove(0);
        host.pid = Some(pid);
        host.shared = before.contains(&pid);
        if !host.shared {
            host.own(pid);
        }
        host
    }

    /// Takes charge of a process started on our behalf.
    pub fn adopt(pid: u32) -> Self {
        let mut host = Self { pid: Some(pid), shared: false, process: None, job: None };
        host.own(pid);
        host
    }

    /// Ties the process to ours, so that it dies too if ByFiles crashes.
    fn own(&mut self, pid: u32) {
        // SAFETY: handles are stored and closed in Drop.
        unsafe {
            let rights =
                PROCESS_TERMINATE | PROCESS_SET_QUOTA | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
            self.process = OpenProcess(rights, false, pid).ok();
            if let (Some(process), Ok(job)) = (self.process, CreateJobObjectW(None, PCWSTR::null())) {
                set_kill_on_close(job, true);
                let _ = AssignProcessToJobObject(job, process);
                self.job = Some(job);
            }
        }
    }

    /// The user opened something of theirs in this process: leave it alive.
    pub fn give_up(&mut self) {
        self.shared = true;
        if let Some(job) = self.job {
            set_kill_on_close(job, false);
        }
    }

    /// Ends the process if it is ours. Returns whether it did.
    pub fn kill(&mut self) -> bool {
        if self.shared {
            return false;
        }
        if self.pid.is_some_and(has_main_window) {
            self.give_up();
            return false;
        }
        // SAFETY: the open handle guarantees this is still the same process.
        self.process.is_some_and(|p| unsafe { TerminateProcess(p, 1).is_ok() })
    }

    /// Waits for a process that was asked to quit, and ends it if it lingers.
    pub fn finish(&mut self, patience: Duration) {
        if self.shared {
            return;
        }
        if let Some(p) = self.process {
            // SAFETY: valid handle.
            let gone = unsafe { WaitForSingleObject(p, patience.as_millis() as u32) } == WAIT_OBJECT_0;
            if !gone && self.kill() {
                // SAFETY: valid handle.
                unsafe { WaitForSingleObject(p, 5000) };
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for h in [self.process.take(), self.job.take()].into_iter().flatten() {
            // SAFETY: owned handles, closed once.
            let _ = unsafe { CloseHandle(h) };
        }
    }
}

fn set_kill_on_close(job: HANDLE, on: bool) {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    if on {
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    }
    // SAFETY: the structure matches the information class.
    let _ = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    };
}

/// Our instances never show a main window, so one on screen means the user is working in it.
fn has_main_window(pid: u32) -> bool {
    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Search below, alive during EnumWindows.
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == search.pid && IsWindowVisible(hwnd).as_bool() {
                let mut name = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut name).max(0) as usize;
                let name = String::from_utf16_lossy(&name[..n]);
                search.found |= name == "OpusApp" || name == "XLMAIN" || name.contains("FrameClass");
            }
        }
        true.into()
    }
    let mut search = Search { pid, found: false };
    // SAFETY: the callback only runs during this call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut search) as isize)) };
    search.found
}
