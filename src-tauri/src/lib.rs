pub mod app;
pub mod cli;
mod commands;
mod diagnostics;
pub mod office;
pub mod queue;

use app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

/// Files in a command line, resolved against the folder it was run from.
fn files_from_args(args: impl IntoIterator<Item = String>, cwd: PathBuf) -> Vec<PathBuf> {
    args.into_iter().skip(1).map(|a| cwd.join(a)).filter(|p| p.exists()).collect()
}

/// Scratch folders survive only if the app was killed; a day is longer than any conversion.
fn remove_stale_temp() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for entry in entries.flatten() {
        let ours =
            entry.file_name().to_string_lossy().starts_with("byfiles-") && entry.file_type().is_ok_and(|t| t.is_dir());
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > Duration::from_secs(24 * 3600)));
        if ours && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        // Must be the first plugin: a second launch hands its files to the open window and exits.
        .plugin(tauri_plugin_single_instance::init(|handle, args, cwd| {
            let files = files_from_args(args, cwd.into());
            if !files.is_empty() {
                let _ = handle.emit("open-files", files);
            }
            if let Some(window) = handle.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(diagnostics::plugin())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|tauri_app| {
            diagnostics::log_panics();
            log::info!("ByFiles {} started", env!("CARGO_PKG_VERSION"));
            let handle = tauri_app.handle().clone();
            let files = files_from_args(std::env::args(), std::env::current_dir().unwrap_or_default());
            let app = App::start(
                handle.clone(),
                &handle.path().app_local_data_dir()?,
                &handle.path().resource_dir()?,
                files,
            )?;
            tauri_app.manage(app);
            if let Ok(exe) = std::env::current_exe()
                && let Err(e) = byfiles_system::migrate_shell_integration(&exe)
            {
                log::warn!("the Explorer menu was not migrated: {}", e.code());
            }
            std::thread::spawn(remove_stale_temp);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && let Some(app) = window.try_state::<Arc<App>>()
            {
                let active = app.queue().active();
                if active > 0 {
                    api.prevent_close();
                    let _ = window.emit("close-blocked", active);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_catalog,
            commands::get_engines,
            commands::inspect_paths,
            commands::enqueue,
            commands::enqueue_pdf_tool,
            commands::enqueue_office_tool,
            commands::sheet_info,
            commands::compare_sheets,
            commands::count_matches,
            commands::template_text,
            commands::viewable,
            commands::learn_field,
            commands::extract_fields,
            commands::save_table,
            commands::extract_templates_list,
            commands::extract_template_save,
            commands::extract_template_delete,
            commands::name_facts,
            commands::rename_files,
            commands::link_tools,
            commands::link_tools_install,
            commands::look_link,
            commands::link_thumbnail,
            commands::enqueue_links,
            commands::list_jobs,
            commands::cancel_job,
            commands::retry_job,
            commands::clear_finished,
            commands::preview,
            commands::ocr_languages,
            commands::pdf_info,
            diagnostics::app_info,
            diagnostics::diagnostics,
            diagnostics::open_logs,
            diagnostics::open_licenses,
            commands::history_list,
            commands::history_clear,
            commands::profiles_list,
            commands::profile_save,
            commands::profile_delete,
            commands::watches_list,
            commands::watch_save,
            commands::watch_delete,
            commands::settings_get,
            commands::settings_set,
            commands::shell_integration_get,
            commands::shell_integration_set,
            commands::take_startup_files,
            commands::quit,
            commands::open_path,
            commands::reveal_path,
        ])
        .build(tauri::generate_context!())
        .expect("ByFiles could not start")
        .run(|handle, event| {
            if let RunEvent::Exit = event
                && let Some(app) = handle.try_state::<Arc<App>>()
            {
                app.queue().shutdown(Duration::from_secs(5));
                app.viewables.clear();
            }
        });
}
