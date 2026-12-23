//! One private Office instance per job, one job at a time per program, with a watchdog.
use super::com::{Apartment, Arg, ComError, Obj};
use super::host::{Host, processes};
use crate::util::failed;
use byfiles_core::{ConvertError, JobCtx, Result};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App {
    Word,
    Excel,
    PowerPoint,
}

impl App {
    pub fn prog_id(self) -> &'static str {
        ["Word.Application", "Excel.Application", "PowerPoint.Application"][self as usize]
    }

    pub fn exe(self) -> &'static str {
        ["WINWORD.EXE", "EXCEL.EXE", "POWERPNT.EXE"][self as usize]
    }

    fn documents(self) -> &'static str {
        ["Documents", "Workbooks", "Presentations"][self as usize]
    }
}

static BUSY: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];

/// Turn to use a program. Held by the worker, so a stuck one keeps others from piling up.
struct Turn(App);

impl Turn {
    fn wait(app: App, ctx: &JobCtx) -> Result<Self> {
        while BUSY[app as usize].compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            ctx.check()?;
            std::thread::sleep(Duration::from_millis(40));
        }
        Ok(Self(app))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        BUSY[self.0 as usize].store(false, Ordering::Release);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `work` against a fresh instance. Cancelling, or going over `timeout`, ends the process.
pub fn run<T: Send + 'static>(
    app: App,
    ctx: &JobCtx,
    timeout: Duration,
    work: impl FnOnce(&Obj, &dyn Fn() -> bool) -> Result<T> + Send + 'static,
) -> Result<T> {
    let turn = Turn::wait(app, ctx)?;
    let host: Arc<Mutex<Option<Host>>> = Arc::default();
    let abort = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (host2, abort2) = (host.clone(), abort.clone());
    std::thread::Builder::new().name("office".into()).spawn(move || {
        let deliver = |result| {
            let _ = tx.send(result);
        };
        let done = catch_unwind(AssertUnwindSafe(|| drive(app, turn, &host2, &abort2, work, &deliver)));
        if done.is_err() {
            deliver(Err(failed("the Office worker crashed")));
        }
    })?;

    let start = Instant::now();
    let stop = loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => {
                ctx.check()?;
                return result;
            }
            Err(RecvTimeoutError::Disconnected) => return Err(failed("the Office worker stopped")),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let elapsed = start.elapsed();
        // No real progress to report: approach the end without reaching it.
        ctx.progress(0.1 + 0.8 * (1.0 - (-elapsed.as_secs_f32() / 12.0).exp()), "converting");
        if ctx.is_cancelled() {
            break ConvertError::Cancelled;
        }
        if elapsed > timeout {
            break ConvertError::Failed(format!("Office did not finish within {} s", timeout.as_secs()));
        }
    };
    abort.store(true, Ordering::Relaxed);
    let running = lock(&host).as_mut().map(Host::kill).is_some();
    // The pending call now fails and the worker cleans up. A shared PowerPoint cannot be killed: it
    // is given a moment and then left to finish on its own, as is a program still starting.
    if running {
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
    Err(stop)
}

fn start(app: App) -> Result<(Apartment, Vec<u32>, Obj)> {
    let apartment = Apartment::enter().map_err(failed)?;
    let before = processes(app.exe());
    let object =
        Obj::create(app.prog_id()).map_err(|e| ConvertError::EngineUnavailable(format!("{}: {e}", app.prog_id())))?;
    Ok((apartment, before, object))
}

fn drive<T>(
    app: App,
    turn: Turn,
    slot: &Arc<Mutex<Option<Host>>>,
    abort: &AtomicBool,
    work: impl FnOnce(&Obj, &dyn Fn() -> bool) -> Result<T>,
    deliver: &dyn Fn(Result<T>),
) {
    let (_apartment, before, object) = match start(app) {
        Ok(started) => started,
        Err(e) => return deliver(Err(e)),
    };
    let host = Host::identify(&object, app.exe(), &before);
    let shared = host.shared;
    *lock(slot) = Some(host);
    let result = if abort.load(Ordering::Relaxed) {
        Err(ConvertError::Cancelled)
    } else {
        work_quietly(app, &object, shared, abort, work)
    };
    // Office takes seconds to leave: the result does not wait for it, and neither does the next job,
    // except in PowerPoint, which would be handed the instance that is closing.
    let turn = (app == App::PowerPoint).then_some(turn);
    deliver(result);
    quit(app, object, slot);
    drop(turn);
}

fn work_quietly<T>(
    app: App,
    o: &Obj,
    shared: bool,
    abort: &AtomicBool,
    work: impl FnOnce(&Obj, &dyn Fn() -> bool) -> Result<T>,
) -> Result<T> {
    // In a program the user already had open, settings go back to what they were.
    let saved = shared.then(|| (o.number("DisplayAlerts").ok(), o.number("AutomationSecurity").ok()));
    let setup = || -> std::result::Result<(), ComError> {
        const NO_MACROS: i32 = 3;
        o.put("AutomationSecurity", Arg::I(NO_MACROS))?;
        match app {
            App::Word => {
                o.put("DisplayAlerts", Arg::I(0))?;
                if !shared {
                    o.put("Visible", Arg::B(false))?;
                }
            }
            App::Excel => {
                o.put("DisplayAlerts", Arg::B(false))?;
                if !shared {
                    o.put("Visible", Arg::B(false))?;
                    o.put("EnableEvents", Arg::B(false))?;
                }
            }
            // It has no hidden mode: it stays hidden as long as nothing opens a window.
            App::PowerPoint => o.put("DisplayAlerts", Arg::I(1))?,
        }
        Ok(())
    };
    // Without macros disabled nothing may be opened.
    let result = setup().map_err(failed).and_then(|()| work(o, &|| abort.load(Ordering::Relaxed)));
    if let Some((alerts, security)) = saved {
        for (name, value) in [("DisplayAlerts", alerts), ("AutomationSecurity", security)] {
            if let Some(v) = value {
                let _ = o.put(name, Arg::I(v as i32));
            }
        }
    }
    result
}

fn quit(app: App, object: Obj, slot: &Arc<Mutex<Option<Host>>>) {
    // Nobody watches any more, so a program that does not answer is ended from here.
    let (done, waiting) = channel::<()>();
    let watched = slot.clone();
    std::thread::spawn(move || {
        if waiting.recv_timeout(Duration::from_secs(20)) == Err(RecvTimeoutError::Timeout)
            && let Some(h) = lock(&watched).as_mut()
        {
            h.kill();
        }
    });
    let shared = lock(slot).as_ref().is_none_or(|h| h.shared);
    if !shared {
        // Windows may have handed a file of the user's to our hidden instance.
        let others = object.get(app.documents()).and_then(|d| d.number("Count")).unwrap_or(0.0);
        if others > 0.0 {
            if let Some(h) = lock(slot).as_mut() {
                h.give_up();
            }
            let _ = object.put("Visible", if app == App::PowerPoint { Arg::I(-1) } else { Arg::B(true) });
        } else {
            const DISCARD: Arg = Arg::I(0);
            let _ = object.call("Quit", if app == App::Word { &[DISCARD] } else { &[] });
        }
    }
    // The server only leaves once every reference is gone.
    drop(object);
    if let Some(mut h) = lock(slot).take() {
        h.finish(Duration::from_secs(8));
    }
    drop(done);
}
