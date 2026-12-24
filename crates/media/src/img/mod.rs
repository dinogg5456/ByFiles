mod anim;
mod color;
mod encode;
mod heif;
mod pdf;
mod source;
mod svg;
mod tiff_pages;
mod webp;
mod wic;

use crate::ffmpeg::Ffmpeg;
use byfiles_core::{
    ConvertError, ConvertJob, ConvertOptions, Engine, EngineStatus, Fidelity, JobCtx, OutputPlan, PreviewImage, Result,
    Route, format_by_id,
};
use image::{DynamicImage, ImageFormat};
use source::Source;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const READ: &[&str] = &["jpg", "png", "webp", "avif", "heic", "tiff", "bmp", "gif", "ico", "svg"];
const WRITE: &[&str] = &["jpg", "png", "webp", "avif", "tiff", "bmp", "gif", "ico"];

pub struct ImageEngine {
    ffmpeg: Arc<Ffmpeg>,
}

impl ImageEngine {
    pub fn new(ffmpeg: Arc<Ffmpeg>) -> Self {
        Self { ffmpeg }
    }
}

fn fidelity(from: &str, to: &str) -> Fidelity {
    let animated = |x: &str| matches!(x, "gif" | "webp");
    match (from, to) {
        (f, t) if animated(f) && animated(t) => Fidelity::Good,
        // Only the first frame of an animation survives.
        ("gif", _) => Fidelity::Basic,
        ("webp", _) => Fidelity::Good,
        (_, "png" | "tiff" | "pdf") => Fidelity::High,
        (_, "webp") => Fidelity::High,
        _ => Fidelity::Good,
    }
}

impl Engine for ImageEngine {
    fn id(&self) -> &'static str {
        "images"
    }

    fn routes(&self) -> Vec<Route> {
        let mut routes = Vec::new();
        for from in READ {
            routes.extend(WRITE.iter().map(|to| Route::new(from, to, fidelity(from, to))));
            if *from != "ico" {
                routes.push(Route::new(from, "pdf", fidelity(from, "pdf")));
            }
        }
        routes
    }

    fn status(&self) -> EngineStatus {
        EngineStatus {
            id: self.id().into(),
            label: "Images".into(),
            available: true,
            detail: env!("CARGO_PKG_VERSION").into(),
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        if !self.routes().iter().any(|r| r.from == job.from && r.to == job.to) {
            return Err(ConvertError::Unsupported(format!("{} -> {}", job.from, job.to)));
        }
        guard(|| self.run(job, ctx))
    }
}

impl ImageEngine {
    fn run(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let o = &job.options;
        validate(o)?;
        ctx.check()?;
        ctx.progress(0.02, "reading");
        let mut src = Source::open(&job.input, self.ffmpeg.clone())?;
        let mut plan = OutputPlan::new(&job.output_dir)?;
        let ext = format_by_id(job.to).map_or(job.to, |f| f.extensions[0]);

        if matches!(job.to, "gif" | "webp") && src.is_animated() {
            let out = plan.file_for(&job.input, "", ext);
            anim::convert(&src, job.to, o, &out, ctx)?;
        } else {
            let pages = select_pages(o.pages.as_deref(), src.pages())?;
            match job.to {
                "pdf" => {
                    let bytes = pdf::build(&mut src, &pages, o, ctx)?;
                    ctx.progress(0.95, "writing");
                    std::fs::write(plan.file_for(&job.input, "", ext), bytes)?;
                }
                "tiff" => {
                    let out = plan.file_for(&job.input, "", ext);
                    encode::tiff(&mut src, &pages, o, &out, ctx)?;
                }
                _ => {
                    let digits = src.pages().to_string().len();
                    for (n, &index) in pages.iter().enumerate() {
                        ctx.check()?;
                        let page = src.page(index, o, job.to == "ico", ctx)?;
                        ctx.check()?;
                        ctx.progress((n as f32 + 0.5) / pages.len() as f32, "converting");
                        let suffix = if src.pages() > 1 { format!("-{:0digits$}", index + 1) } else { String::new() };
                        let out = plan.file_for(&job.input, &suffix, ext);
                        encode::still(page, job.to, o, src.is_lossy(), &out)?;
                    }
                }
            }
        }
        ctx.check()?;
        ctx.progress(0.98, "writing");
        let files = plan.commit()?;
        ctx.progress(1.0, "writing");
        Ok(files)
    }
}

pub fn preview(path: &Path, width: u32) -> Result<PreviewImage> {
    let width = width.clamp(1, 8192);
    let mut src = Source::open(path, Ffmpeg::current())?;
    let opts = ConvertOptions { max_width: Some(width), ..Default::default() };
    let page = if src.is_svg() { src.svg_at_width(width)? } else { src.page(0, &opts, false, &JobCtx::silent())? };
    let page = color::into_srgb(page);
    let img = if page.image.color().has_alpha() {
        DynamicImage::ImageRgba8(page.image.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(page.image.into_rgb8())
    };
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(encode_error)?;
    Ok(PreviewImage { png, width: img.width(), height: img.height(), pages: 1 })
}

/// Decoders are third-party code fed with untrusted files: a panic must stay inside the job.
pub fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|e| {
        let text = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        Err(ConvertError::InvalidInput(format!("the decoder failed: {text}")))
    })
}

fn validate(o: &ConvertOptions) -> Result<()> {
    let bad = |m: &str| Err(ConvertError::InvalidOption(m.into()));
    if o.quality.is_some_and(|q| !(1..=100).contains(&q)) {
        return bad("quality must be 1-100");
    }
    if o.dpi.is_some_and(|d| !(36..=600).contains(&d)) {
        return bad("dpi must be 36-600");
    }
    if o.max_width == Some(0) || o.max_height == Some(0) {
        return bad("the maximum size must be greater than 0");
    }
    Ok(())
}

/// "1-3,7" to 0-based indices, in ascending order and without repeats.
fn select_pages(spec: Option<&str>, total: usize) -> Result<Vec<usize>> {
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty() && total > 1) else {
        return Ok((0..total).collect());
    };
    let bad = || ConvertError::InvalidOption(format!("pages \"{spec}\" (the file has {total})"));
    let mut keep = vec![false; total];
    for part in spec.split(',') {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let a: usize = a.trim().parse().map_err(|_| bad())?;
        let b: usize = if b.trim().is_empty() { total } else { b.trim().parse().map_err(|_| bad())? };
        if a == 0 || a > b || a > total {
            return Err(bad());
        }
        keep[a - 1..b.min(total)].fill(true);
    }
    Ok((0..total).filter(|&i| keep[i]).collect())
}

fn decode_error(e: image::ImageError) -> ConvertError {
    match e {
        image::ImageError::IoError(e)
            if !matches!(
                e.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::InvalidData
                    | std::io::ErrorKind::InvalidInput
                    | std::io::ErrorKind::Other
            ) =>
        {
            ConvertError::Io(e)
        }
        image::ImageError::Limits(_) => ConvertError::InvalidInput("the image is too large".into()),
        image::ImageError::Unsupported(e) => ConvertError::Unsupported(e.to_string()),
        e => ConvertError::InvalidInput(e.to_string()),
    }
}

fn encode_error(e: image::ImageError) -> ConvertError {
    match e {
        image::ImageError::IoError(e) => ConvertError::Io(e),
        e => ConvertError::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_selection() {
        assert_eq!(select_pages(None, 3).unwrap(), [0, 1, 2]);
        assert_eq!(select_pages(Some("3,1-2,2"), 4).unwrap(), [0, 1, 2]);
        assert_eq!(select_pages(Some("2-"), 4).unwrap(), [1, 2, 3]);
        assert!(select_pages(Some("9"), 4).is_err());
        assert!(select_pages(Some("a"), 4).is_err());
        assert_eq!(select_pages(Some("9"), 1).unwrap(), [0]);
    }

    #[test]
    fn panics_become_errors() {
        let r: Result<()> = guard(|| panic!("boom"));
        assert_eq!(r.unwrap_err().code(), "invalidInput");
    }
}
