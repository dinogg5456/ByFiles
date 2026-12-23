//! Log file and the text users can paste in a bug report.
use crate::commands::{Api, Shared, blocking};
use byfiles_core::ConvertError;
use serde::Serialize;
use std::fmt::Write;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime, plugin::TauriPlugin};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};
use tauri_plugin_opener::OpenerExt;

const LOG_NAME: &str = "byfiles";
const RECENT_LINES: usize = 60;

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_log::Builder::new()
        .targets([Target::new(TargetKind::LogDir { file_name: Some(LOG_NAME.into()) })])
        .level(log::LevelFilter::Info)
        // Libraries may log file names.
        .filter(|m| m.target().starts_with("byfiles"))
        .max_file_size(1_000_000)
        .rotation_strategy(RotationStrategy::KeepOne)
        .build()
}

/// The place only: panic messages can quote document content.
pub fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(place) = info.location() {
            let file = place.file().rsplit(['/', '\\']).next().unwrap_or_default();
            log::error!(target: "byfiles", "panic at {file}:{}", place.line());
        }
        default(info);
    }));
}

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    tauri: &'static str,
    os: String,
}

fn info() -> AppInfo {
    AppInfo { version: env!("CARGO_PKG_VERSION"), tauri: tauri::VERSION, os: format!("Windows {}", windows_version()) }
}

fn windows_version() -> String {
    let mut command = std::process::Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let text = command.args(["/c", "ver"]).output().map(|o| o.stdout).unwrap_or_default();
    // "Microsoft Windows [Versión 10.0.26300.1]" in any language.
    String::from_utf8_lossy(&text)
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .find(|part| part.matches('.').count() >= 2)
        .unwrap_or("?")
        .to_string()
}

#[tauri::command]
pub async fn app_info() -> Api<AppInfo> {
    blocking(|| Ok(info())).await
}

#[tauri::command]
pub async fn diagnostics(handle: AppHandle, app: Shared<'_>) -> Api<String> {
    let app = app.inner().clone();
    let log = log_dir(&handle)?.join(format!("{LOG_NAME}.log"));
    blocking(move || {
        let AppInfo { version, tauri, os } = info();
        let mut text = format!("ByFiles {version} (Tauri {tauri})\n{os}\n\n");
        for engine in app.registry.status() {
            let state = if engine.available { "yes" } else { "no" };
            // LibreOffice reports its folder, which may include the user name.
            let detail = if engine.detail.contains(['\\', '/']) { "" } else { &engine.detail };
            let _ = writeln!(text, "{:<12} {state:<4} {detail}", engine.id);
        }
        let log = std::fs::read(log).unwrap_or_default();
        let log = String::from_utf8_lossy(&log);
        let lines: Vec<&str> = log.lines().collect();
        let _ = write!(text, "\n{}", lines[lines.len().saturating_sub(RECENT_LINES)..].join("\n"));
        Ok(text)
    })
    .await
}

fn log_dir(handle: &AppHandle) -> byfiles_core::Result<PathBuf> {
    handle.path().app_log_dir().map_err(|e| ConvertError::Failed(e.to_string()))
}

fn open_dir(handle: &AppHandle, dir: PathBuf) -> Api<()> {
    std::fs::create_dir_all(&dir).map_err(ConvertError::from)?;
    handle
        .opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| ConvertError::Failed(e.to_string()).into())
}

#[tauri::command]
pub async fn open_logs(handle: AppHandle) -> Api<()> {
    open_dir(&handle, log_dir(&handle)?)
}

#[tauri::command]
pub async fn open_licenses(handle: AppHandle) -> Api<()> {
    let resources = handle.path().resource_dir().map_err(|e| ConvertError::Failed(e.to_string()))?;
    open_dir(&handle, resources.join("licenses"))
}
