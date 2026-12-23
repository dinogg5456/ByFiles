//! Changes the text of Word, Excel and PowerPoint files without touching anything else in them.
use byfiles_core::{ConvertError, JobCtx, ReplaceCount, ReplaceRule, Result};
use std::path::{Path, PathBuf};

/// Formats these functions read: docx, xlsx and pptx, macro versions included.
pub const FORMATS: [&str; 3] = ["docx", "xlsx", "pptx"];

pub fn count_matches(path: &Path, rules: &[ReplaceRule], ctx: &JobCtx) -> Result<ReplaceCount> {
    let _ = (path, rules, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

/// Writes a copy with the changes. `NoMatches` is not an error: the caller checks `count_matches`.
pub fn replace_text(path: &Path, rules: &[ReplaceRule], output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let _ = (path, rules, output_dir, ctx);
    Err(ConvertError::Unsupported("not ready".into()))
}

/// The paragraphs of a .docx as plain text, to choose which parts change.
pub fn template_text(path: &Path) -> Result<Vec<String>> {
    let _ = path;
    Err(ConvertError::Unsupported("not ready".into()))
}

/// Writes `template` to `out` with each `(find, value)` replaced.
pub fn fill_template(template: &Path, values: &[(String, String)], out: &Path) -> Result<()> {
    let _ = (template, values, out);
    Err(ConvertError::Unsupported("not ready".into()))
}
