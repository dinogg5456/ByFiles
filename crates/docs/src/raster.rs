//! PDF pages as pictures.
use crate::DocsConfig;
use crate::pages::parse_pages;
use crate::pdf::PdfDoc;
use crate::util::failed;
use byfiles_core::{ConvertJob, ConvertOptions, JobCtx, OutputPlan, PreviewImage, Result};
use image::codecs::jpeg::{JpegEncoder, PixelDensity};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageFormat, RgbImage};
use std::fs::File;
use std::io::{BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};

pub fn dpi(o: &ConvertOptions, default: u32) -> f32 {
    o.dpi.unwrap_or(default).clamp(36, 600) as f32
}

/// Pixels for a size in points, within the limits asked for.
pub fn pixels(size: (f32, f32), o: &ConvertOptions) -> (u32, u32, f32) {
    let dpi = dpi(o, 150);
    let (w, h) = (size.0 * dpi / 72.0, size.1 * dpi / 72.0);
    let fit = |max: Option<u32>, v: f32| max.map_or(1.0, |m| m.max(1) as f32 / v);
    let k = fit(o.max_width, w).min(fit(o.max_height, h)).min(1.0);
    ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32, dpi * k)
}

/// "-01", "-02"... or nothing for a single page.
pub fn suffix(number: usize, total_pages: usize, files: usize) -> String {
    if files == 1 {
        return String::new();
    }
    let width = total_pages.to_string().len().max(2);
    format!("-{number:0width$}")
}

pub fn save(img: &RgbImage, format: &str, quality: Option<u8>, dpi: f32, path: &Path) -> Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    let (w, h) = img.dimensions();
    match format {
        "jpg" => {
            let mut enc = JpegEncoder::new_with_quality(&mut out, quality.unwrap_or(88).clamp(1, 100));
            enc.set_pixel_density(PixelDensity::dpi(dpi.round() as u16));
            enc.write_image(img.as_raw(), w, h, ExtendedColorType::Rgb8).map_err(failed)?;
        }
        "png" => PngEncoder::new_with_quality(&mut out, CompressionType::Default, FilterType::Adaptive)
            .write_image(img.as_raw(), w, h, ExtendedColorType::Rgb8)
            .map_err(failed)?,
        other => {
            let format = if other == "webp" { ImageFormat::WebP } else { ImageFormat::Tiff };
            let mut mem = Cursor::new(Vec::new());
            img.write_to(&mut mem, format).map_err(failed)?;
            out.write_all(mem.get_ref())?;
        }
    }
    Ok(out.flush()?)
}

pub fn jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8)
        .map_err(failed)?;
    Ok(out)
}

pub fn pdf_to_images(cfg: &DocsConfig, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let o = &job.options;
    ctx.progress(0.0, "reading");
    let doc = PdfDoc::open(&cfg.pdfium_dll, &job.input, o.password.as_deref())?;
    doc.require_copy()?;
    let pages = parse_pages(o.pages.as_deref(), doc.pages)?;
    let mut plan = OutputPlan::new(&job.output_dir)?;
    for (n, &i) in pages.iter().enumerate() {
        ctx.check()?;
        ctx.progress(n as f32 / pages.len() as f32, "converting");
        let (w, h, dpi) = pixels(doc.page_size(i)?, o);
        let img = doc.render(i, w, h)?;
        ctx.check()?;
        let path = plan.file_for(&job.input, &suffix(i + 1, doc.pages, pages.len()), job.to);
        save(&img, job.to, o.quality, dpi, &path)?;
    }
    ctx.check()?;
    ctx.progress(1.0, "writing");
    plan.commit()
}

pub fn pdf_to_pptx(cfg: &DocsConfig, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let o = &job.options;
    let doc = PdfDoc::open(&cfg.pdfium_dll, &job.input, o.password.as_deref())?;
    doc.require_copy()?;
    let pages = parse_pages(o.pages.as_deref(), doc.pages)?;
    let mut plan = OutputPlan::new(&job.output_dir)?;
    let path = plan.file_for(&job.input, "", "pptx");
    let mut slides = crate::writers::pptx::Slides::create(&path, doc.page_size(pages[0])?)?;
    for (n, &i) in pages.iter().enumerate() {
        ctx.check()?;
        ctx.progress(n as f32 / pages.len() as f32, "converting");
        let img = doc.render_dpi(i, dpi(o, 200))?;
        slides.add(&jpeg(&img, o.quality.unwrap_or(90).clamp(1, 100))?, img.width(), img.height())?;
    }
    ctx.check()?;
    ctx.progress(1.0, "writing");
    slides.finish()?;
    plan.commit()
}

pub fn preview(cfg: &DocsConfig, path: &Path, page: u32, width: u32, password: Option<&str>) -> Result<PreviewImage> {
    let doc = PdfDoc::open(&cfg.pdfium_dll, path, password)?;
    let index = (page as usize).checked_sub(1).filter(|i| *i < doc.pages).ok_or_else(|| {
        byfiles_core::ConvertError::InvalidOption(format!("page {page}: the document has {} page(s)", doc.pages))
    })?;
    let (pw, ph) = doc.page_size(index)?;
    let width = width.clamp(16, 8000);
    let img = doc.render(index, width, (width as f32 * ph / pw.max(1.0)).round() as u32)?;
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8)
        .map_err(failed)?;
    Ok(PreviewImage { png, width: img.width(), height: img.height(), pages: doc.pages as u32 })
}
