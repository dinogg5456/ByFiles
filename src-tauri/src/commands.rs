use crate::app::{App, WorkRequest};
use crate::queue::{Job, Work};
use base64::Engine as _;
use byfiles_core::{
    ConvertError, ConvertOptions, EngineStatus, FORMATS, Family, FormatInfo, PdfInfo, PdfToolRequest, Route,
    detect_format,
};
use byfiles_system::{HistoryItem, Profile, Settings, WatchRule};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

/// Dropping a whole drive must not freeze the app.
const MAX_FILES: usize = 5000;

#[derive(Debug, Serialize)]
pub struct ApiError {
    code: &'static str,
    detail: String,
}

impl From<ConvertError> for ApiError {
    fn from(e: ConvertError) -> Self {
        Self { code: e.code(), detail: e.to_string() }
    }
}

pub type Api<T> = Result<T, ApiError>;
pub type Shared<'a> = State<'a, Arc<App>>;

pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> byfiles_core::Result<T> + Send + 'static) -> Api<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| ApiError { code: "failed", detail: e.to_string() })?
        .map_err(Into::into)
}

#[derive(Serialize)]
pub struct Catalog {
    formats: &'static [FormatInfo],
    routes: Vec<Route>,
}

#[derive(Serialize)]
pub struct FileInfo {
    path: PathBuf,
    name: String,
    size: u64,
    format: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    data_url: String,
    width: u32,
    height: u32,
    pages: u32,
}

#[tauri::command]
pub async fn get_catalog(app: Shared<'_>) -> Api<Catalog> {
    let app = app.inner().clone();
    blocking(move || Ok(Catalog { formats: FORMATS, routes: app.registry.routes() })).await
}

#[tauri::command]
pub async fn get_engines(app: Shared<'_>) -> Api<Vec<EngineStatus>> {
    let app = app.inner().clone();
    blocking(move || Ok(app.registry.status())).await
}

#[tauri::command]
pub async fn inspect_paths(paths: Vec<PathBuf>) -> Api<Vec<FileInfo>> {
    blocking(move || Ok(inspect(paths))).await
}

fn inspect(paths: Vec<PathBuf>) -> Vec<FileInfo> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, bool)> = paths.into_iter().rev().map(|p| (p, true)).collect();
    while let Some((path, chosen)) = stack.pop() {
        if out.len() >= MAX_FILES {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                let mut children: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                children.sort();
                stack.extend(children.into_iter().rev().map(|p| (p, false)));
            }
            continue;
        }
        let format = detect_format(&path).map(|f| f.id);
        // Inside folders only list what can be converted; explicit picks are always shown.
        let noise = name.starts_with("~$") || name.starts_with('.') || format.is_none();
        if (chosen && std::fs::metadata(&path).is_ok_and(|m| m.is_file())) || (meta.is_file() && !noise) {
            out.push(FileInfo { path, name, size: meta.len(), format });
        }
    }
    out
}

#[tauri::command]
pub async fn enqueue(
    app: Shared<'_>,
    files: Vec<WorkRequest>,
    options: ConvertOptions,
    output_dir: Option<PathBuf>,
) -> Api<Vec<Job>> {
    let works = files
        .into_iter()
        .map(|f| app.convert_work(f, options.clone(), output_dir.clone()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(app.queue().push(works, None))
}

#[tauri::command]
pub async fn enqueue_pdf_tool(app: Shared<'_>, request: PdfToolRequest, output_dir: Option<PathBuf>) -> Api<Job> {
    let first = request.inputs.first().ok_or_else(|| ConvertError::InvalidOption("no input files".into()))?;
    let output_dir = app.output_dir(output_dir, first)?;
    let mut jobs = app.queue().push(vec![Work::Tool { request, output_dir }], None);
    Ok(jobs.remove(0))
}

#[tauri::command]
pub fn list_jobs(app: Shared<'_>) -> Vec<Job> {
    app.queue().list()
}

#[tauri::command]
pub fn cancel_job(app: Shared<'_>, id: u64) {
    app.queue().cancel(id)
}

#[tauri::command]
pub fn retry_job(app: Shared<'_>, id: u64, password: Option<String>) {
    app.queue().retry(id, password)
}

#[tauri::command]
pub fn clear_finished(app: Shared<'_>) {
    app.queue().clear_finished()
}

#[tauri::command]
pub async fn preview(app: Shared<'_>, path: PathBuf, page: u32, width: u32, password: Option<String>) -> Api<Preview> {
    let app = app.inner().clone();
    let width = width.clamp(16, 4000);
    blocking(move || {
        let image = match detect_format(&path) {
            Some(f) if f.id == "pdf" => {
                byfiles_docs::render_preview(&app.docs, &path, page, width, password.as_deref())?
            }
            Some(f) if f.family == Family::Image => byfiles_media::render_preview(&path, width)?,
            _ => return Err(ConvertError::Unsupported("no preview for this file type".into())),
        };
        let data = base64::engine::general_purpose::STANDARD.encode(&image.png);
        Ok(Preview {
            data_url: format!("data:image/png;base64,{data}"),
            width: image.width,
            height: image.height,
            pages: image.pages,
        })
    })
    .await
}

#[tauri::command]
pub async fn pdf_info(app: Shared<'_>, path: PathBuf, password: Option<String>) -> Api<PdfInfo> {
    let app = app.inner().clone();
    blocking(move || byfiles_docs::pdf_info(&app.docs, &path, password.as_deref())).await
}

#[tauri::command]
pub async fn ocr_languages() -> Api<Vec<String>> {
    blocking(|| Ok(byfiles_docs::ocr_languages())).await
}

#[tauri::command]
pub async fn history_list(app: Shared<'_>, query: String, limit: u32) -> Api<Vec<HistoryItem>> {
    Ok(app.store.history(&query, limit)?)
}

#[tauri::command]
pub async fn history_clear(app: Shared<'_>) -> Api<()> {
    Ok(app.store.clear_history()?)
}

#[tauri::command]
pub async fn profiles_list(app: Shared<'_>) -> Api<Vec<Profile>> {
    Ok(app.store.profiles()?)
}

#[tauri::command]
pub async fn profile_save(app: Shared<'_>, profile: Profile) -> Api<()> {
    Ok(app.store.save_profile(&profile)?)
}

#[tauri::command]
pub async fn profile_delete(app: Shared<'_>, id: String) -> Api<()> {
    Ok(app.store.delete_profile(&id)?)
}

#[tauri::command]
pub async fn watches_list(app: Shared<'_>) -> Api<Vec<WatchRule>> {
    Ok(app.store.watches()?)
}

#[tauri::command]
pub async fn watch_save(app: Shared<'_>, rule: WatchRule) -> Api<()> {
    app.store.save_watch(&rule)?;
    Ok(app.reload_watches()?)
}

#[tauri::command]
pub async fn watch_delete(app: Shared<'_>, id: String) -> Api<()> {
    app.store.delete_watch(&id)?;
    Ok(app.reload_watches()?)
}

#[tauri::command]
pub async fn settings_get(app: Shared<'_>) -> Api<Settings> {
    Ok(app.store.settings()?)
}

#[tauri::command]
pub async fn settings_set(app: Shared<'_>, settings: Settings) -> Api<()> {
    app.store.save_settings(&settings)?;
    app.queue().set_limit(settings.parallel_jobs as usize);
    Ok(())
}

#[tauri::command]
pub async fn shell_integration_get() -> bool {
    byfiles_system::shell_integration_enabled()
}

#[tauri::command]
pub async fn shell_integration_set(enabled: bool) -> Api<()> {
    let exe = std::env::current_exe().map_err(ConvertError::from)?;
    Ok(byfiles_system::set_shell_integration(enabled, &exe)?)
}

#[tauri::command]
pub fn take_startup_files(app: Shared<'_>) -> Vec<PathBuf> {
    app.take_startup_files()
}

#[tauri::command]
pub fn quit(handle: AppHandle) {
    handle.exit(0)
}

#[tauri::command]
pub async fn open_path(handle: AppHandle, path: PathBuf) -> Api<()> {
    // The page may only open documents and folders, never launch programs.
    if !path.is_dir() && detect_format(&path).is_none() {
        return Err(ConvertError::Unsupported("this file type is not opened from ByFiles".into()).into());
    }
    handle
        .opener()
        .open_path(existing(&path)?.to_string_lossy(), None::<&str>)
        .map_err(|e| ConvertError::Failed(e.to_string()).into())
}

#[tauri::command]
pub async fn reveal_path(handle: AppHandle, path: PathBuf) -> Api<()> {
    handle.opener().reveal_item_in_dir(existing(&path)?).map_err(|e| ConvertError::Failed(e.to_string()).into())
}

fn existing(path: &Path) -> byfiles_core::Result<&Path> {
    std::fs::metadata(path)?;
    Ok(path)
}
