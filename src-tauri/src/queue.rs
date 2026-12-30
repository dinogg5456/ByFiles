//! Job queue: a fixed pool of threads, of which at most `limit` work at once.
use crate::office;
use byfiles_core::{ConvertError, ConvertJob, JobCtx, OfficeToolRequest, PdfTool, PdfToolRequest, Result};
use byfiles_media::links::LinkRequest;
use serde::Serialize;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const MAX_WORKERS: usize = 8;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(80);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub inputs: Vec<PathBuf>,
    pub from: String,
    pub to: String,
    pub tool: Option<String>,
    pub state: JobState,
    pub progress: f32,
    pub stage: String,
    pub outputs: Vec<PathBuf>,
    pub error_code: Option<&'static str>,
    pub error_detail: Option<String>,
    pub watch_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Work {
    Convert(ConvertJob),
    Tool { request: PdfToolRequest, output_dir: PathBuf },
    Office { request: OfficeToolRequest, output_dir: PathBuf },
    Link { request: LinkRequest, output_dir: PathBuf },
}

impl Work {
    fn describe(&self, id: u64, watch_id: Option<String>) -> Job {
        let (inputs, from, to, tool) = match self {
            Work::Convert(j) => (vec![j.input.clone()], j.from, j.to, None),
            Work::Tool { request, .. } => (request.inputs.clone(), "pdf", "pdf", Some(tool_kind(&request.tool))),
            Work::Office { request, .. } => {
                let (from, to) = office::formats(request);
                (request.inputs.clone(), from, to, Some(office::kind(&request.tool).into()))
            }
            Work::Link { request, .. } => {
                (vec![PathBuf::from(&request.url)], request.format(), request.format(), Some("download".into()))
            }
        };
        let name = match self {
            Work::Link { request, .. } => request.title.clone(),
            _ => {
                inputs.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            }
        };
        Job {
            id,
            name,
            inputs,
            from: from.into(),
            to: to.into(),
            tool,
            state: JobState::Queued,
            progress: 0.0,
            stage: String::new(),
            outputs: Vec::new(),
            error_code: None,
            error_detail: None,
            watch_id,
        }
    }

    fn set_password(&mut self, password: String) {
        match self {
            Work::Convert(j) => j.options.password = Some(password),
            Work::Tool { request, .. } => request.password = Some(password),
            Work::Office { .. } | Work::Link { .. } => {}
        }
    }
}

fn tool_kind(tool: &PdfTool) -> String {
    serde_json::to_value(tool).ok().and_then(|v| v.get("kind")?.as_str().map(String::from)).unwrap_or_default()
}

/// What the queue needs from the application.
pub trait Host: Send + Sync + 'static {
    fn run(&self, work: &Work, ctx: &JobCtx) -> Result<Vec<PathBuf>>;
    fn updated(&self, job: &Job);
    fn finished(&self, job: &Job, took: Duration, idle: bool);
}

struct Entry {
    job: Job,
    work: Work,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<u64, Entry>,
    next_id: u64,
    running: usize,
    limit: usize,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    host: Box<dyn Host>,
}

#[derive(Clone)]
pub struct Queue(Arc<Shared>);

impl Queue {
    pub fn new(host: impl Host, limit: usize) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State { next_id: 1, limit: limit.clamp(1, MAX_WORKERS), ..Default::default() }),
            wake: Condvar::new(),
            host: Box::new(host),
        });
        for _ in 0..MAX_WORKERS {
            let shared = shared.clone();
            std::thread::spawn(move || shared.work_loop());
        }
        Self(shared)
    }

    pub fn set_limit(&self, limit: usize) {
        self.0.lock().limit = limit.clamp(1, MAX_WORKERS);
        self.0.wake.notify_all();
    }

    pub fn push(&self, works: Vec<Work>, watch_id: Option<String>) -> Vec<Job> {
        let mut state = self.0.lock();
        let mut jobs = Vec::with_capacity(works.len());
        for work in works {
            let id = state.next_id;
            state.next_id += 1;
            let job = work.describe(id, watch_id.clone());
            jobs.push(job.clone());
            state.entries.insert(id, Entry { job, work, cancel: Arc::default() });
        }
        drop(state);
        for job in &jobs {
            self.0.host.updated(job);
        }
        self.0.wake.notify_all();
        jobs
    }

    pub fn list(&self) -> Vec<Job> {
        self.0.lock().entries.values().map(|e| e.job.clone()).collect()
    }

    /// Queued or running.
    pub fn active(&self) -> usize {
        let state = self.0.lock();
        state.entries.values().filter(|e| matches!(e.job.state, JobState::Queued | JobState::Running)).count()
    }

    pub fn cancel(&self, id: u64) {
        let mut state = self.0.lock();
        let Some(entry) = state.entries.get_mut(&id) else { return };
        entry.cancel.store(true, Ordering::Relaxed);
        if entry.job.state == JobState::Queued {
            entry.job.state = JobState::Cancelled;
            entry.job.error_code = Some(ConvertError::Cancelled.code());
            let job = entry.job.clone();
            drop(state);
            self.0.host.updated(&job);
        }
    }

    pub fn retry(&self, id: u64, password: Option<String>) {
        let mut state = self.0.lock();
        let Some(entry) = state.entries.get_mut(&id) else { return };
        if !matches!(entry.job.state, JobState::Failed | JobState::Cancelled) {
            return;
        }
        if let Some(p) = password {
            entry.work.set_password(p);
        }
        entry.cancel = Arc::default();
        entry.job = entry.work.describe(id, entry.job.watch_id.take());
        let job = entry.job.clone();
        drop(state);
        self.0.host.updated(&job);
        self.0.wake.notify_all();
    }

    pub fn clear_finished(&self) {
        self.0.lock().entries.retain(|_, e| matches!(e.job.state, JobState::Queued | JobState::Running));
    }

    /// Cancels everything and gives running jobs a moment to remove their temporary files.
    pub fn shutdown(&self, patience: Duration) {
        let mut state = self.0.lock();
        state.closed = true;
        state.entries.values().for_each(|e| e.cancel.store(true, Ordering::Relaxed));
        self.0.wake.notify_all();
        let deadline = Instant::now() + patience;
        while state.running > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            state = self.0.wake.wait_timeout(state, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work_loop(self: Arc<Self>) {
        while let Some((id, work, cancel, job)) = self.take_next() {
            self.host.updated(&job);
            let started = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| self.host.run(&work, &self.context(id, cancel))))
                .unwrap_or_else(|_| Err(ConvertError::Failed("internal error in the converter".into())));

            let mut state = self.lock();
            state.running -= 1;
            let idle = state.running == 0 && !state.entries.values().any(|e| e.job.state == JobState::Queued);
            let job = state.entries.get_mut(&id).map(|entry| {
                let job = &mut entry.job;
                match result {
                    Ok(outputs) => {
                        job.state = JobState::Done;
                        job.progress = 1.0;
                        job.outputs = outputs;
                    }
                    Err(e) => {
                        job.state = match e {
                            ConvertError::Cancelled => JobState::Cancelled,
                            _ => JobState::Failed,
                        };
                        job.error_code = Some(e.code());
                        job.error_detail = Some(e.to_string());
                    }
                }
                if job.stage != "alreadyOptimal" || job.state != JobState::Done {
                    job.stage.clear();
                }
                job.clone()
            });
            drop(state);
            self.wake.notify_all();
            if let Some(job) = job {
                self.host.updated(&job);
                self.host.finished(&job, started.elapsed(), idle);
            }
        }
    }

    fn take_next(&self) -> Option<(u64, Work, Arc<AtomicBool>, Job)> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if state.running < state.limit
                && let Some(entry) = state.entries.values_mut().find(|e| e.job.state == JobState::Queued)
            {
                entry.job.state = JobState::Running;
                let next = (entry.job.id, entry.work.clone(), entry.cancel.clone(), entry.job.clone());
                state.running += 1;
                return Some(next);
            }
            state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn context(self: &Arc<Self>, id: u64, cancel: Arc<AtomicBool>) -> JobCtx {
        let shared = self.clone();
        let last_sent = Mutex::new(None::<Instant>);
        JobCtx::new(cancel, move |fraction, stage| {
            let mut last = last_sent.lock().unwrap_or_else(|e| e.into_inner());
            let mut state = shared.lock();
            let Some(entry) = state.entries.get_mut(&id) else { return };
            if entry.job.state != JobState::Running {
                return;
            }
            let new_stage = entry.job.stage != stage;
            entry.job.progress = fraction.max(entry.job.progress);
            if new_stage {
                entry.job.stage = stage.into();
            }
            if new_stage || last.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
                *last = Some(Instant::now());
                let job = entry.job.clone();
                drop(state);
                shared.host.updated(&job);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc::{Receiver, Sender, channel};

    #[derive(Default)]
    struct Load {
        now: AtomicUsize,
        max: AtomicUsize,
    }

    struct Fake {
        load: Arc<Load>,
        done: Mutex<Sender<(Job, bool)>>,
    }

    impl Host for Fake {
        fn run(&self, work: &Work, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
            let Work::Convert(job) = work else { unreachable!() };
            let name = job.input.to_string_lossy();
            if name == "panic" {
                panic!("expected by the test");
            }
            if name == "locked" && job.options.password.is_none() {
                return Err(ConvertError::Password);
            }
            let now = self.load.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.load.max.fetch_max(now, Ordering::SeqCst);
            let mut result = Ok(vec![job.input.clone()]);
            for i in 0..if name == "slow" { 1000 } else { 5 } {
                std::thread::sleep(Duration::from_millis(5));
                ctx.progress(i as f32 / 1000.0, "converting");
                if let Err(e) = ctx.check() {
                    result = Err(e);
                    break;
                }
            }
            self.load.now.fetch_sub(1, Ordering::SeqCst);
            result
        }
        fn updated(&self, _: &Job) {}
        fn finished(&self, job: &Job, _: Duration, idle: bool) {
            let _ = self.done.lock().unwrap().send((job.clone(), idle));
        }
    }

    fn setup(limit: usize) -> (Queue, Arc<Load>, Receiver<(Job, bool)>) {
        let (tx, rx) = channel();
        let load = Arc::new(Load::default());
        (Queue::new(Fake { load: load.clone(), done: Mutex::new(tx) }, limit), load, rx)
    }

    fn work(name: &str) -> Work {
        Work::Convert(ConvertJob {
            input: name.into(),
            from: "txt",
            to: "pdf",
            output_dir: ".".into(),
            options: Default::default(),
        })
    }

    fn next(rx: &Receiver<(Job, bool)>) -> (Job, bool) {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn respects_the_limit_and_reports_idle_once() {
        let (q, load, rx) = setup(3);
        q.push((0..12).map(|i| work(&format!("f{i}"))).collect(), None);
        let results: Vec<_> = (0..12).map(|_| next(&rx)).collect();
        assert!(results.iter().all(|(j, _)| j.state == JobState::Done));
        assert_eq!(results.iter().filter(|(_, idle)| *idle).count(), 1);
        assert_eq!(load.max.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn survives_panics_and_retries_with_password() {
        let (q, _, rx) = setup(1);
        let ids: Vec<_> = q.push(vec![work("panic"), work("locked")], None).iter().map(|j| j.id).collect();
        // Another worker may report the second job before the first one.
        let mut failed = [next(&rx).0, next(&rx).0];
        failed.sort_by_key(|j| j.id);
        assert_eq!(failed.map(|j| j.error_code), [Some("failed"), Some("password")]);
        q.retry(ids[1], Some("x".into()));
        let job = next(&rx).0;
        assert_eq!((job.state, job.error_code), (JobState::Done, None));
    }

    #[test]
    fn cancels_running_and_queued_and_shuts_down() {
        let (q, _, rx) = setup(1);
        let ids: Vec<_> = q.push(vec![work("slow"), work("b"), work("slow")], None).iter().map(|j| j.id).collect();
        q.cancel(ids[1]);
        std::thread::sleep(Duration::from_millis(50));
        q.cancel(ids[0]);
        assert_eq!(next(&rx).0.state, JobState::Cancelled);
        std::thread::sleep(Duration::from_millis(50));
        let t = Instant::now();
        q.shutdown(Duration::from_secs(3));
        assert!(t.elapsed() < Duration::from_secs(1));
        assert!(q.list().iter().all(|j| j.state == JobState::Cancelled || j.id == ids[2]));
    }
}
