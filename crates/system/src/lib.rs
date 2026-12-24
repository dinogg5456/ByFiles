//! What ByFiles remembers and how it hooks into Windows: settings, history, profiles, watched
//! folders and the Explorer menu.
mod shell;
mod store;
mod types;
mod watcher;

pub use shell::{migrate_shell_integration, set_shell_integration, shell_integration_enabled};
pub use store::Store;
pub use types::{ExtractTemplate, HistoryItem, Language, Profile, Settings, Theme, WatchRule};
pub use watcher::Watcher;
