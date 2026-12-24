//! JSON shapes shared with src/lib/api.ts.
use byfiles_core::{ConvertError, ConvertOptions, ExtractField, Result, format_by_id};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    Es,
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    /// None means next to the original.
    pub output_dir: Option<PathBuf>,
    pub parallel_jobs: u32,
    pub open_when_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let cpus = std::thread::available_parallelism().map_or(2, |n| n.get() as u32);
        Self {
            theme: Theme::System,
            language: Language::Es,
            output_dir: None,
            parallel_jobs: (cpus / 2).clamp(2, 4),
            open_when_done: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub to: String,
    pub options: ConvertOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchRule {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    /// Format ids to pick up. Empty means any, and then the caller skips those without a route.
    pub from: Vec<String>,
    pub to: String,
    pub options: ConvertOptions,
    pub output_dir: PathBuf,
    pub enabled: bool,
}

/// What a person taught with one document, to read the same data in others.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractTemplate {
    pub id: String,
    pub name: String,
    pub fields: Vec<ExtractField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    /// Unix milliseconds.
    pub finished_at: i64,
    pub name: String,
    pub input: String,
    pub from: String,
    pub to: String,
    pub tool: Option<String>,
    pub outputs: Vec<String>,
    pub ok: bool,
    pub error_code: Option<String>,
    pub duration_ms: u64,
}

pub const MAX_PARALLEL_JOBS: u32 = 32;

impl Settings {
    pub(crate) fn validated(&self) -> Result<Self> {
        let mut out = self.clone();
        out.output_dir = out.output_dir.filter(|d| !is_blank(d));
        if let Some(dir) = &out.output_dir {
            check_absolute("outputDir", dir)?;
        }
        if !(1..=MAX_PARALLEL_JOBS).contains(&out.parallel_jobs) {
            return Err(ConvertError::InvalidOption(format!("parallelJobs {}", out.parallel_jobs)));
        }
        Ok(out)
    }
}

impl Profile {
    pub(crate) fn validated(&self) -> Result<Self> {
        check_text("id", &self.id)?;
        check_text("name", &self.name)?;
        check_format(&self.to)?;
        Ok(Self { options: without_password(&self.options), ..self.clone() })
    }
}

impl ExtractTemplate {
    pub(crate) fn validated(&self) -> Result<()> {
        check_text("id", &self.id)?;
        check_text("name", &self.name)?;
        if self.fields.is_empty() {
            return Err(ConvertError::InvalidOption("fields is empty".into()));
        }
        self.fields.iter().try_for_each(|f| check_text("field name", &f.name))
    }
}

impl WatchRule {
    pub(crate) fn validated(&self) -> Result<Self> {
        check_text("id", &self.id)?;
        check_text("name", &self.name)?;
        check_absolute("folder", &self.folder)?;
        check_format(&self.to)?;
        self.from.iter().try_for_each(|f| check_format(f))?;
        let output_dir = if is_blank(&self.output_dir) { self.folder.clone() } else { self.output_dir.clone() };
        check_absolute("outputDir", &output_dir)?;
        Ok(Self { options: without_password(&self.options), output_dir, ..self.clone() })
    }
}

/// Passwords only live in memory, for the job they were typed for.
fn without_password(options: &ConvertOptions) -> ConvertOptions {
    ConvertOptions { password: None, ..options.clone() }
}

fn is_blank(path: &Path) -> bool {
    path.to_string_lossy().trim().is_empty()
}

fn check_text(field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(ConvertError::InvalidOption(format!("{field} is empty")));
    }
    Ok(())
}

fn check_absolute(field: &str, path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(ConvertError::InvalidOption(format!("{field} is not a full path: {}", path.display())));
    }
    Ok(())
}

fn check_format(id: &str) -> Result<()> {
    format_by_id(id).map(|_| ()).ok_or_else(|| ConvertError::InvalidOption(format!("unknown format {id:?}")))
}
