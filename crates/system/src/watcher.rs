//! Watched folders, by listing them every second or so.
//!
//! Change notifications are not used on purpose: they need an open handle, which blocks ejecting a
//! USB drive or deleting the folder, and they get lost on network shares and under heavy load. A
//! listing costs a few milliseconds, always tells the truth and covers copies, renames,
//! downloads and folders that go away and come back in the same way.
use crate::types::WatchRule;
use byfiles_core::detect_format;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

const SCAN: Duration = Duration::from_millis(1000);
const POLL_PENDING: Duration = Duration::from_millis(250);
const STABLE: Duration = Duration::from_millis(1500);
/// Listing never takes more than about 2% of the time, however large or slow the folder is.
const SCAN_COST_FACTOR: u32 = 50;
/// How long to wait for a slow drive before going on without it.
const PATIENCE: Duration = Duration::from_millis(500);
const MAX_IGNORED: usize = 20_000;
const FILE_SHARE_READ: u32 = 1;

type Callback = dyn Fn(&WatchRule, PathBuf) + Send + Sync;

pub struct Watcher {
    on_file: Arc<Callback>,
    ignored: Arc<Ignored>,
    workers: Mutex<HashMap<String, Worker>>,
}

struct Worker {
    folder: PathBuf,
    rule: Arc<Mutex<WatchRule>>,
    stop: Arc<Stop>,
    thread: JoinHandle<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watcher {
    /// `on_file` runs on a background thread and should only queue the job.
    pub fn new(on_file: impl Fn(&WatchRule, PathBuf) + Send + Sync + 'static) -> Self {
        Self { on_file: Arc::new(on_file), ignored: Arc::default(), workers: Mutex::default() }
    }

    /// Replaces every rule. One that keeps its id and folder also keeps what it already knows, so
    /// a file that is still being copied is not lost.
    pub fn set_rules(&self, rules: Vec<WatchRule>) {
        let mut started = Vec::new();
        {
            let mut workers = lock(&self.workers);
            let mut old = std::mem::take(&mut *workers);
            for rule in rules.into_iter().filter(|r| r.enabled) {
                let id = rule.id.clone();
                let worker = match old.remove(&id) {
                    Some(worker) if worker.folder == rule.folder => {
                        *lock(&worker.rule) = rule;
                        worker
                    }
                    previous => {
                        if let Some(worker) = previous {
                            worker.stop.set();
                        }
                        let (worker, ready) = self.start(rule);
                        started.push(ready);
                        worker
                    }
                };
                if let Some(duplicate) = workers.insert(id, worker) {
                    duplicate.stop.set();
                }
            }
            old.into_values().for_each(|w| w.stop.set());
        }
        // Once this returns, a file that appears counts as new.
        let deadline = Instant::now() + PATIENCE;
        for ready in started {
            let _ = ready.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
    }

    /// Files ByFiles itself has just written, so that no rule converts them again. They count again
    /// if somebody changes them later.
    pub fn ignore(&self, paths: &[PathBuf]) {
        self.ignored.add(paths);
    }

    fn start(&self, rule: WatchRule) -> (Worker, mpsc::Receiver<()>) {
        let (send, ready) = mpsc::channel();
        let folder = rule.folder.clone();
        let rule = Arc::new(Mutex::new(rule));
        let stop = Arc::new(Stop::default());
        let mut task = Task {
            folder: folder.clone(),
            rule: rule.clone(),
            stop: stop.clone(),
            on_file: self.on_file.clone(),
            ignored: self.ignored.clone(),
            known: None,
            pending: HashMap::new(),
            handled: HashMap::new(),
        };
        let thread = thread::spawn(move || {
            task.first_look();
            let _ = send.send(());
            task.run();
        });
        (Worker { folder, rule, stop, thread }, ready)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let workers: Vec<Worker> = std::mem::take(&mut *lock(&self.workers)).into_values().collect();
        workers.iter().for_each(|w| w.stop.set());
        let deadline = Instant::now() + PATIENCE;
        for worker in workers {
            // A thread stuck on a dead network share ends by itself; closing the app cannot wait
            // for it. Neither can a callback that drops its own watcher.
            while !worker.thread.is_finished()
                && Instant::now() < deadline
                && worker.thread.thread().id() != thread::current().id()
            {
                thread::sleep(Duration::from_millis(5));
            }
            if worker.thread.is_finished() {
                let _ = worker.thread.join();
            }
        }
    }
}

#[derive(Default)]
struct Stop {
    stopped: Mutex<bool>,
    changed: Condvar,
}

impl Stop {
    fn set(&self) {
        *lock(&self.stopped) = true;
        self.changed.notify_all();
    }

    fn is_set(&self) -> bool {
        *lock(&self.stopped)
    }

    /// Returns true when it is time to leave.
    fn wait(&self, time: Duration) -> bool {
        let guard = lock(&self.stopped);
        let result = self.changed.wait_timeout_while(guard, time, |stopped| !*stopped);
        *result.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Sorts by date, so that files are delivered oldest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Stamp {
    modified: Option<SystemTime>,
    size: u64,
}

impl From<&Metadata> for Stamp {
    fn from(m: &Metadata) -> Self {
        Self { size: m.len(), modified: m.modified().ok() }
    }
}

#[derive(Default)]
struct Ignored {
    files: Mutex<HashMap<String, Stamp>>,
}

impl Ignored {
    /// The same file can be written in several ways: case, "\\?\", short names, mapped links.
    fn key(path: &Path) -> Option<String> {
        fs::canonicalize(path).ok().map(|p| p.to_string_lossy().to_lowercase())
    }

    fn add(&self, paths: &[PathBuf]) {
        let found: Vec<_> = paths
            .iter()
            .filter_map(|p| Some((Self::key(p)?, Stamp::from(&fs::metadata(p).ok().filter(Metadata::is_file)?))))
            .collect();
        let mut files = lock(&self.files);
        if files.len() + found.len() > MAX_IGNORED {
            files.retain(|path, _| Path::new(path).exists());
        }
        files.extend(found);
    }

    fn contains(&self, path: &Path, stamp: Stamp) -> bool {
        Self::key(path).is_some_and(|key| lock(&self.files).get(&key) == Some(&stamp))
    }
}

struct Pending {
    stamp: Stamp,
    since: Instant,
}

struct Task {
    folder: PathBuf,
    rule: Arc<Mutex<WatchRule>>,
    stop: Arc<Stop>,
    on_file: Arc<Callback>,
    ignored: Arc<Ignored>,
    /// The last listing. None until the folder has been seen for the first time.
    known: Option<HashMap<OsString, Stamp>>,
    pending: HashMap<OsString, Pending>,
    /// State of each file when it was last delivered. A listing can lag behind the real size, so
    /// the same version of a file may look changed twice.
    handled: HashMap<OsString, Stamp>,
}

impl Task {
    /// Files already there are not converted.
    fn first_look(&mut self) {
        self.known = match list(&self.folder) {
            Ok(files) => Some(files),
            // Whatever appears in a folder that does not exist yet is new. If the whole drive is
            // missing, its files were there before and the first listing decides.
            Err(_) if self.folder.ancestors().last().is_some_and(Path::exists) => Some(HashMap::new()),
            Err(_) => None,
        };
    }

    fn run(&mut self) {
        let mut next_scan = Instant::now() + SCAN;
        loop {
            let until_scan = next_scan.saturating_duration_since(Instant::now());
            let wait = if self.pending.is_empty() { until_scan } else { until_scan.min(POLL_PENDING) };
            if self.stop.wait(wait) {
                return;
            }
            if Instant::now() >= next_scan {
                let start = Instant::now();
                self.scan();
                next_scan = Instant::now() + SCAN.max(start.elapsed() * SCAN_COST_FACTOR);
            }
            self.deliver();
        }
    }

    fn scan(&mut self) {
        // While the folder is away, what was known about it stays valid for when it returns.
        let Ok(now) = list(&self.folder) else { return };
        let Some(before) = self.known.replace(now) else { return };
        let now = self.known.as_ref().expect("just set");
        let mut gone: HashSet<(Stamp, Option<&str>)> = HashSet::new();
        for (name, stamp) in &before {
            // One still pending has to be delivered under its new name.
            if !now.contains_key(name) && !self.pending.contains_key(name) && !is_temporary(name) {
                gone.insert((*stamp, format_of(name)));
            }
        }
        for (name, stamp) in now {
            let changed = match before.get(name) {
                Some(old) => old != stamp,
                // Renaming a file that was already here does not make it new.
                None => stamp.size == 0 || !gone.contains(&(*stamp, format_of(name))),
            };
            if changed && !is_temporary(name) {
                self.pending.insert(name.clone(), Pending { stamp: *stamp, since: Instant::now() });
            }
        }
        self.handled.retain(|name, _| now.contains_key(name));
    }

    fn deliver(&mut self) {
        let mut ready = Vec::new();
        let handled = &self.handled;
        self.pending.retain(|name, pending| {
            let path = self.folder.join(name);
            let stamp = match fs::metadata(&path) {
                Ok(m) if m.is_file() => Stamp::from(&m),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return true,
                _ => return false,
            };
            if stamp != pending.stamp {
                *pending = Pending { stamp, since: Instant::now() };
                return true;
            }
            if pending.since.elapsed() < STABLE {
                return true;
            }
            // Browsers reserve the name with an empty file; filling it shows up as a change.
            if stamp.size == 0 || handled.get(name) == Some(&stamp) || self.ignored.contains(&path, stamp) {
                return false;
            }
            if !nobody_writing(&path) {
                return true;
            }
            ready.push((stamp, name.clone(), path));
            false
        });
        ready.sort();
        for (stamp, name, path) in ready {
            // A copy, because the callback may change the rules.
            let rule = lock(&self.rule).clone();
            if self.stop.is_set() {
                return;
            }
            self.handled.insert(name, stamp);
            if accepts(&rule, &path) {
                // A failure in one file must not end the watch.
                let _ = catch_unwind(AssertUnwindSafe(|| (self.on_file)(&rule, path)));
            }
        }
    }
}

fn list(folder: &Path) -> io::Result<HashMap<OsString, Stamp>> {
    let mut files = HashMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if let Ok(metadata) = entry.metadata()
            && metadata.is_file()
        {
            files.insert(entry.file_name(), Stamp::from(&metadata));
        }
    }
    Ok(files)
}

fn format_of(name: &OsStr) -> Option<&'static str> {
    detect_format(Path::new(name)).map(|f| f.id)
}

fn is_temporary(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_lowercase();
    let suffixes = [".tmp", ".crdownload", ".part", ".partial", ".download", ".opdownload"];
    name.starts_with("~$") || name.starts_with(".byfiles-") || suffixes.iter().any(|s| name.ends_with(s))
}

/// A file already in the target format is never taken: it may be our own output, and there would
/// be nothing to convert.
fn accepts(rule: &WatchRule, path: &Path) -> bool {
    detect_format(path)
        .is_some_and(|f| f.id != rule.to && (rule.from.is_empty() || rule.from.iter().any(|id| id == f.id)))
}

/// Fails while another program has the file open for writing, even if it has paused.
fn nobody_writing(path: &Path) -> bool {
    OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path).is_ok()
}
