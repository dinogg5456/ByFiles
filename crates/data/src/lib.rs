//! Spreadsheets, structured data and archives.
mod archives;
mod sheets;
pub mod tools;

use byfiles_core::{ConvertError, Engine, Result};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

pub fn engines() -> Vec<Arc<dyn Engine>> {
    vec![Arc::new(sheets::SheetEngine), Arc::new(archives::ArchiveEngine)]
}

/// Third-party parsers may panic on hostile files; the user should only see a damaged file.
fn guard<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| Err(ConvertError::InvalidInput(panic_text(&*panic))))
}

fn panic_text(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|s| s.to_string());
    text.or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "unexpected content".into())
}
