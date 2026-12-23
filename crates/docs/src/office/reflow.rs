//! Word opens PDFs through a helper process, PDFREFLOW.EXE, that asks whether to convert no matter
//! what DisplayAlerts says. The only switch is a setting of the user's in the registry, which is not
//! ours to change, so the question is answered here in the helper of our own instance.
use super::host::{Host, processes};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetWindowThreadProcessId, PostMessageW, SW_HIDE, ShowWindow, WM_KEYDOWN,
    WM_KEYUP,
};
use windows::core::{BOOL, PCWSTR, w};

const EXE: &str = "PDFREFLOW.EXE";

/// While alive, answers the question; when dropped, the helper is gone too.
pub struct Reflow {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Reflow {
    /// To be called right before opening the PDF: any helper that appears later is ours.
    pub fn watch() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let before = processes(EXE);
        let thread = std::thread::spawn(move || {
            // More than one: the first may only launch the real one and leave.
            let mut helpers: Vec<(u32, Host, Option<Instant>)> = Vec::new();
            while !done.load(Ordering::Relaxed) {
                for pid in processes(EXE) {
                    if !before.contains(&pid) && helpers.iter().all(|h| h.0 != pid) {
                        helpers.push((pid, Host::adopt(pid), None));
                    }
                }
                for (pid, _, answered) in &mut helpers {
                    if answered.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) && accept(*pid) {
                        *answered = Some(Instant::now());
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            // Dropping the hosts ends the helpers.
        });
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for Reflow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Search {
    pid: u32,
    found: Option<HWND>,
}

unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the Search of `accept`, alive during EnumWindows.
    unsafe {
        let search = &mut *(data.0 as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == search.pid {
            let mut name = [0u16; 32];
            let n = GetClassNameW(hwnd, &mut name).max(0) as usize;
            if String::from_utf16_lossy(&name[..n]) == "NUIDialog" {
                search.found = Some(hwnd);
            }
        }
    }
    true.into()
}

/// Presses Enter in the dialog of that process, out of sight and without taking the focus.
fn accept(pid: u32) -> bool {
    let mut search = Search { pid, found: None };
    // SAFETY: the callback only runs during the call; posting to a window that is gone just fails.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM((&raw mut search) as isize));
        let Some(dialog) = search.found else { return false };
        let Ok(inner) = FindWindowExW(Some(dialog), None, w!("NetUIHWND"), PCWSTR::null()) else { return false };
        let _ = ShowWindow(dialog, SW_HIDE);
        const ENTER: WPARAM = WPARAM(13);
        PostMessageW(Some(inner), WM_KEYDOWN, ENTER, LPARAM(0x1C_0001)).is_ok()
            && PostMessageW(Some(inner), WM_KEYUP, ENTER, LPARAM(0xC01C_0001)).is_ok()
    }
}
