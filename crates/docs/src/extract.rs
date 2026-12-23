//! Reads chosen data from documents that look like an example, and facts to name files.
use crate::DocsConfig;
use byfiles_core::{Area, ConvertError, ExtractField, ExtractedValue, JobCtx, LearnedField, NameFacts, Result};
use std::path::Path;

/// `path` is a PDF or a picture; scans go through OCR.
pub fn learn_field(
    cfg: &DocsConfig,
    path: &Path,
    area: Area,
    password: Option<&str>,
    ctx: &JobCtx,
) -> Result<LearnedField> {
    let _ = (cfg, path, area, password, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

/// One value per field, in order. `path` is a PDF or a picture.
pub fn extract_fields(
    cfg: &DocsConfig,
    path: &Path,
    fields: &[ExtractField],
    password: Option<&str>,
    ctx: &JobCtx,
) -> Result<Vec<ExtractedValue>> {
    let _ = (cfg, path, fields, password, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

/// Reads PDF, pictures, docx, txt, html, md and epub; other formats are `Unsupported`.
pub fn name_facts(cfg: &DocsConfig, path: &Path, password: Option<&str>, ctx: &JobCtx) -> Result<NameFacts> {
    let _ = (cfg, path, password, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}
