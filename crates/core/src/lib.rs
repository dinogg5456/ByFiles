//! Contract shared by every ByFiles engine. Engines depend on this crate only, never on each other.
mod formats;
mod office;
mod output;
mod registry;
mod tools;

pub use formats::{FORMATS, Family, FormatInfo, detect_format, format_by_id};
pub use office::*;
pub use output::{OutputPlan, safe_name};
pub use registry::Registry;
pub use tools::{Area, PageSize, PdfInfo, PdfTool, PdfToolRequest, PreviewImage, WatermarkPosition};

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub type Result<T> = std::result::Result<T, ConvertError>;

/// `Display` text is a stable English fallback. The UI translates by `code()`.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("cancelled")]
    Cancelled,
    /// The engine cannot run on this machine; the registry then tries the next engine.
    #[error("engine unavailable: {0}")]
    EngineUnavailable(String),
    #[error("conversion not supported: {0}")]
    Unsupported(String),
    #[error("password required or incorrect")]
    Password,
    #[error("the file is damaged or unreadable: {0}")]
    InvalidInput(String),
    #[error("no text was recognised")]
    NoText,
    #[error("invalid option: {0}")]
    InvalidOption(String),
    /// A video from the web: what went wrong, as one of the codes the UI knows, and the detail.
    #[error("{1}")]
    Link(&'static str, String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Failed(String),
}

impl ConvertError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::EngineUnavailable(_) => "engineUnavailable",
            Self::Unsupported(_) => "unsupported",
            Self::Password => "password",
            Self::InvalidInput(_) => "invalidInput",
            Self::NoText => "noText",
            Self::InvalidOption(_) => "invalidOption",
            Self::Link(code, _) => code,
            Self::Io(_) => "io",
            Self::Failed(_) => "failed",
        }
    }
}

/// How close to the original the result is expected to be. Shown in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fidelity {
    High,
    Good,
    /// Content survives, layout may not.
    Basic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub from: &'static str,
    pub to: &'static str,
    pub fidelity: Fidelity,
}

impl Route {
    pub const fn new(from: &'static str, to: &'static str, fidelity: Fidelity) -> Self {
        Self { from, to, fidelity }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub id: String,
    pub label: String,
    pub available: bool,
    /// Version if available, otherwise why it is not.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OcrMode {
    /// Only for pages without a text layer.
    #[default]
    Auto,
    Never,
    Always,
}

/// Every field is optional: `None` means the engine picks a sensible default.
/// Engines ignore the fields that do not apply to them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConvertOptions {
    /// 1-100, for lossy images and compression.
    pub quality: Option<u8>,
    /// Rasterising resolution, 36-600.
    pub dpi: Option<u32>,
    /// Longest allowed size; keeps aspect ratio and never enlarges.
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub strip_metadata: bool,
    /// 1-based page selection such as "1-3,7".
    pub pages: Option<String>,
    pub password: Option<String>,
    pub ocr: OcrMode,
    /// BCP-47, such as "es" or "en-US". None uses the Windows profile languages.
    pub ocr_language: Option<String>,
    pub audio_bitrate_kbps: Option<u32>,
    /// Target height such as 1080; never enlarges.
    pub video_height: Option<u32>,
    pub fps: Option<u32>,
    /// Seconds.
    pub trim_start: Option<f64>,
    pub trim_end: Option<f64>,
    /// "," ";" or "\t". None detects on read and uses "," on write.
    pub csv_delimiter: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ConvertJob {
    pub input: PathBuf,
    pub from: &'static str,
    pub to: &'static str,
    pub output_dir: PathBuf,
    pub options: ConvertOptions,
}

type ProgressFn = dyn Fn(f32, &str) + Send + Sync;

/// Progress and cancellation. Cheap to clone.
#[derive(Clone)]
pub struct JobCtx {
    cancelled: Arc<AtomicBool>,
    progress: Arc<ProgressFn>,
}

impl JobCtx {
    pub fn new(cancelled: Arc<AtomicBool>, progress: impl Fn(f32, &str) + Send + Sync + 'static) -> Self {
        Self { cancelled, progress: Arc::new(progress) }
    }

    /// For tests and headless use.
    pub fn silent() -> Self {
        Self::new(Arc::new(AtomicBool::new(false)), |_, _| {})
    }

    /// The same cancellation without progress, for a step inside a larger job.
    pub fn quiet(&self) -> Self {
        Self { cancelled: self.cancelled.clone(), progress: Arc::new(|_, _| {}) }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Call between units of work (page, sheet, frame).
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() { Err(ConvertError::Cancelled) } else { Ok(()) }
    }

    /// `fraction` is 0.0-1.0. `stage` is a stable key the UI translates:
    /// "reading" | "downloading" | "converting" | "ocr" | "writing", or "alreadyOptimal" as the last one when
    /// compressing gained nothing and the result is a plain copy.
    pub fn progress(&self, fraction: f32, stage: &str) {
        (self.progress)(fraction.clamp(0.0, 1.0), stage);
    }
}

pub trait Engine: Send + Sync {
    fn id(&self) -> &'static str;
    /// All routes this engine implements, whether or not it is available right now.
    fn routes(&self) -> Vec<Route>;
    /// Must be fast (cache slow probes) and must not start other programs' windows.
    fn status(&self) -> EngineStatus;
    /// Returns the files created. Must write through `OutputPlan`, never over an existing file,
    /// and must leave nothing behind when it fails or is cancelled.
    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>>;
}
