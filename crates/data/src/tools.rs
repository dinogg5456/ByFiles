//! Tools for whole workbooks: join, split, compare, and tables for other parts of the app.
use byfiles_core::{
    CompareOptions, CompareReport, ConvertError, FieldKind, JobCtx, MergeMode, Result, SheetInfo, SplitBy, TextStyle,
};
use std::path::{Path, PathBuf};

/// Formats these tools read.
pub const TABLE_FORMATS: [&str; 4] = ["xlsx", "xls", "ods", "csv"];

/// A sheet as text, for filling documents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn sheet_info(path: &Path, ctx: &JobCtx) -> Result<Vec<SheetInfo>> {
    let _ = (path, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

pub fn read_text(path: &Path, sheet: Option<&str>, style: TextStyle, ctx: &JobCtx) -> Result<TextTable> {
    let _ = (path, sheet, style, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

pub fn merge(
    inputs: &[PathBuf],
    mode: MergeMode,
    source_column: bool,
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    let _ = (inputs, mode, source_column, output_dir, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

pub fn split(input: &Path, by: &SplitBy, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let _ = (input, by, output_dir, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

pub fn compare(before: &Path, after: &Path, options: &CompareOptions, ctx: &JobCtx) -> Result<CompareReport> {
    let _ = (before, after, options, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

pub fn write_comparison(
    before: &Path,
    after: &Path,
    options: &CompareOptions,
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    let _ = (before, after, options, output_dir, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

/// Writes extracted data. Values are normalised as `ExtractedValue::value`; one that does not fit its kind stays text.
pub fn write_table(
    name: &str,
    columns: &[(String, FieldKind)],
    rows: &[Vec<String>],
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    let _ = (name, columns, rows, output_dir, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}
