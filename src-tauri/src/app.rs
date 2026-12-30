//! Application state: engines, queue, storage and watched folders.
use crate::office::{self, Viewables};
use crate::queue::{Host, Job, JobState, Queue, Work};
use byfiles_core::{ConvertError, ConvertJob, ConvertOptions, JobCtx, Registry, Result, detect_format, format_by_id};
use byfiles_docs::DocsConfig;
use byfiles_media::{
    MediaConfig,
    links::{self, LinkTools},
};
use byfiles_system::{HistoryItem, Store, WatchRule, Watcher};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

pub struct App {
    pub registry: Registry,
    pub docs: DocsConfig,
    pub store: Store,
    pub viewables: Viewables,
    pub links: LinkTools,
    /// The Downloads folder of Windows.
    downloads: Option<PathBuf>,
    queue: OnceLock<Queue>,
    watcher: OnceLock<Watcher>,
    startup_files: Mutex<Vec<PathBuf>>,
}

#[derive(Deserialize)]
pub struct WorkRequest {
    pub path: PathBuf,
    pub from: String,
    pub to: String,
}

impl App {
    pub fn start(
        handle: AppHandle,
        data_dir: &Path,
        resources: &Path,
        startup_files: Vec<PathBuf>,
    ) -> Result<Arc<Self>> {
        let docs = || DocsConfig { pdfium_dll: resources.join("pdfium.dll") };
        let app = Arc::new(Self {
            registry: registry(docs(), resources),
            docs: docs(),
            store: Store::open(data_dir)?,
            viewables: Viewables::default(),
            links: LinkTools::new(data_dir.join("tools")),
            downloads: handle.path().download_dir().ok(),
            queue: OnceLock::new(),
            watcher: OnceLock::new(),
            startup_files: Mutex::new(startup_files),
        });
        let limit = app.store.settings()?.parallel_jobs as usize;
        let _ = app.queue.set(Queue::new(Desktop { app: app.clone(), handle }, limit));
        let for_watcher = Arc::downgrade(&app);
        let _ = app.watcher.set(Watcher::new(move |rule, path| {
            if let Some(app) = for_watcher.upgrade() {
                app.enqueue_watched(rule, path);
            }
        }));
        app.reload_watches()?;
        Ok(app)
    }

    pub fn queue(&self) -> &Queue {
        self.queue.get().expect("set in start")
    }

    pub fn reload_watches(&self) -> Result<()> {
        let rules = self.store.watches()?.into_iter().filter(|r| r.enabled).collect();
        if let Some(w) = self.watcher.get() {
            w.set_rules(rules);
        }
        Ok(())
    }

    /// So that a watched folder does not take our own files for new ones.
    pub fn ignore_in_watches(&self, paths: &[PathBuf]) {
        if let Some(w) = self.watcher.get() {
            w.ignore(paths);
        }
    }

    pub fn take_startup_files(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.startup_files.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// None means next to the original. The interface already took the folder in settings into account.
    pub fn output_dir(&self, chosen: Option<PathBuf>, input: &Path) -> Result<PathBuf> {
        chosen
            .or_else(|| input.parent().map(Path::to_path_buf))
            .ok_or_else(|| ConvertError::InvalidOption("no output folder".into()))
    }

    /// For what has no original to be next to.
    pub fn download_dir(&self, chosen: Option<PathBuf>) -> Result<PathBuf> {
        chosen
            .or(self.store.settings()?.output_dir)
            .or_else(|| self.downloads.clone())
            .ok_or_else(|| ConvertError::InvalidOption("no output folder".into()))
    }

    pub fn convert_work(
        &self,
        request: WorkRequest,
        options: ConvertOptions,
        output_dir: Option<PathBuf>,
    ) -> Result<Work> {
        let id = |id: &str| format_by_id(id).map(|f| f.id).ok_or_else(|| ConvertError::Unsupported(id.into()));
        Ok(Work::Convert(ConvertJob {
            from: id(&request.from)?,
            to: id(&request.to)?,
            output_dir: self.output_dir(output_dir, &request.path)?,
            input: request.path,
            options,
        }))
    }

    fn enqueue_watched(&self, rule: &WatchRule, path: PathBuf) {
        let Some(from) = detect_format(&path) else { return };
        // A rule for "any" file only takes those that can reach the target.
        if !self.registry.routes().iter().any(|r| r.from == from.id && r.to == rule.to) {
            return;
        }
        let request = WorkRequest { path, from: from.id.into(), to: rule.to.clone() };
        let dir = Some(PathBuf::from(&rule.output_dir)).filter(|d| !d.as_os_str().is_empty());
        if let Ok(work) = self.convert_work(request, rule.options.clone(), dir) {
            self.queue().push(vec![work], Some(rule.id.clone()));
        }
    }
}

pub fn registry(docs: DocsConfig, resources: &Path) -> Registry {
    let mut registry = Registry::default();
    let media = MediaConfig { ffmpeg_dir: Some(resources.join("ffmpeg")) };
    // Documents first: Office keeps formatting that the native sheet reader drops.
    for engine in
        byfiles_docs::engines(docs).into_iter().chain(byfiles_media::engines(media)).chain(byfiles_data::engines())
    {
        registry.add(engine);
    }
    registry
}

/// Connects the queue with the window, the history and the watched folders.
struct Desktop {
    app: Arc<App>,
    handle: AppHandle,
}

impl Host for Desktop {
    fn run(&self, work: &Work, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let outputs = match work {
            Work::Convert(job) => self.app.registry.convert(job, ctx)?,
            Work::Tool { request, output_dir } => byfiles_docs::run_pdf_tool(&self.app.docs, request, output_dir, ctx)?,
            Work::Office { request, output_dir } => office::run(&self.app.registry, request, output_dir, ctx)?,
            Work::Link { request, output_dir } => links::grab(&self.app.links, request, output_dir, ctx)?,
        };
        self.app.ignore_in_watches(&outputs);
        Ok(outputs)
    }

    fn updated(&self, job: &Job) {
        let _ = self.handle.emit("job-update", job);
    }

    fn finished(&self, job: &Job, took: Duration, idle: bool) {
        // Never names, paths or error details: this file is meant to be shared in bug reports.
        log::info!(
            "{} {}->{} {:?} {} in {} ms",
            job.tool.as_deref().unwrap_or("convert"),
            job.from,
            job.to,
            job.state,
            job.error_code.unwrap_or("ok"),
            took.as_millis()
        );
        if job.state == JobState::Cancelled {
            return;
        }
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let _ = self.app.store.add_history(&HistoryItem {
            id: 0,
            finished_at: now.as_millis() as i64,
            name: job.name.clone(),
            input: job.inputs.first().map(text).unwrap_or_default(),
            from: job.from.clone(),
            to: job.to.clone(),
            tool: job.tool.clone(),
            outputs: job.outputs.iter().map(text).collect(),
            ok: job.state == JobState::Done,
            error_code: job.error_code.map(String::from),
            duration_ms: took.as_millis() as _,
        });
        let open = idle && job.watch_id.is_none() && self.app.store.settings().is_ok_and(|s| s.open_when_done);
        if open && let Some(output) = job.outputs.first() {
            let _ = self.handle.opener().reveal_item_in_dir(output);
        }
    }
}
