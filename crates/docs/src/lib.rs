//! Documents and PDF for ByFiles: Office automation, LibreOffice and native conversions.
mod extract;
mod images;
mod libreoffice;
mod model;
mod native;
mod ocr;
mod office;
mod pages;
mod pdf;
mod raster;
mod readers;
mod tools;
mod util;
mod writers;

use byfiles_core::{Engine, JobCtx, PdfInfo, PdfToolRequest, PreviewImage, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use extract::{extract_fields, learn_field, name_facts};
pub use ocr::ocr_languages;
pub use pages::parse_pages;

#[derive(Debug, Clone)]
pub struct DocsConfig {
    pub pdfium_dll: PathBuf,
}

/// In priority order: Microsoft Office, LibreOffice, native.
pub fn engines(cfg: DocsConfig) -> Vec<Arc<dyn Engine>> {
    vec![
        Arc::new(office::Office::new(cfg.clone())),
        Arc::new(libreoffice::LibreOffice::new(cfg.clone())),
        Arc::new(native::Native { cfg }),
    ]
}

pub fn run_pdf_tool(cfg: &DocsConfig, req: &PdfToolRequest, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    tools::run(cfg, req, output_dir, ctx)
}

pub fn pdf_info(cfg: &DocsConfig, path: &Path, password: Option<&str>) -> Result<PdfInfo> {
    tools::info(cfg, path, password)
}

/// `page` starts at 1. PDF only.
pub fn render_preview(
    cfg: &DocsConfig,
    path: &Path,
    page: u32,
    width: u32,
    password: Option<&str>,
) -> Result<PreviewImage> {
    raster::preview(cfg, path, page, width, password)
}

/// Plain text recognised in a picture. `language` is BCP-47; `None` uses the Windows languages.
pub fn ocr_image(path: &Path, language: Option<&str>, ctx: &JobCtx) -> Result<String> {
    let format = byfiles_core::detect_format(path).map_or("", |f| f.id);
    Ok(writers::txt::write(&native::ocr_image(path, format, language, ctx)?.into_doc()))
}
