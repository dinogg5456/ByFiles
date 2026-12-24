//! Conversions that need nothing installed.
use crate::model::{Doc, Image};
use crate::pdf::flow::{PdfContent, read_image, read_pdf};
use crate::readers::{self, html::Options};
use crate::util::{decode_text, html_charset, invalid, read_file};
use crate::writers::{docx, epub, html, image_ext, md, sheet, txt};
use crate::{DocsConfig, images, raster};
use byfiles_core::{
    ConvertError, ConvertJob, ConvertOptions, Engine, EngineStatus, Fidelity, JobCtx, OcrMode, OutputPlan, Result,
    Route,
};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Native {
    pub cfg: DocsConfig,
}

const PICTURES: [&str; 6] = ["jpg", "png", "tiff", "bmp", "webp", "heic"];

impl Engine for Native {
    fn id(&self) -> &'static str {
        "docsNative"
    }

    fn routes(&self) -> Vec<Route> {
        use Fidelity::{Basic, Good, High};
        let mut r: Vec<Route> = [
            ("jpg", High),
            ("png", High),
            ("webp", High),
            ("tiff", High),
            ("txt", Good),
            ("html", Basic),
            ("md", Basic),
            ("docx", Basic),
            ("xlsx", Basic),
            ("csv", Basic),
            ("epub", Basic),
            ("pptx", Basic),
        ]
        .map(|(to, f)| Route::new("pdf", to, f))
        .to_vec();
        for from in ["md", "html", "docx", "epub", "txt"] {
            for to in ["html", "md", "docx", "txt", "epub"] {
                if from == to || (from, to) == ("txt", "md") {
                    continue;
                }
                let f = match (from, to) {
                    ("md", _) | ("txt", _) => High,
                    ("html", _) => Basic,
                    _ => Good,
                };
                r.push(Route::new(from, to, f));
            }
        }
        for from in PICTURES {
            r.push(Route::new(from, "txt", Good));
            r.push(Route::new(from, "docx", Basic));
        }
        r
    }

    fn status(&self) -> EngineStatus {
        let ok = self.cfg.pdfium_dll.is_file();
        EngineStatus {
            id: self.id().into(),
            label: "ByFiles".into(),
            // Everything but PDF input works without Pdfium.
            available: true,
            detail: if ok { concat!("v", env!("CARGO_PKG_VERSION")).into() } else { "pdfium.dll not found".into() },
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        convert(&self.cfg, job, ctx)
    }
}

pub fn convert(cfg: &DocsConfig, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    ctx.check()?;
    match (job.from, job.to) {
        ("pdf", "jpg" | "png" | "webp" | "tiff") => return raster::pdf_to_images(cfg, job, ctx),
        ("pdf", "pptx") => return raster::pdf_to_pptx(cfg, job, ctx),
        ("pdf", "xlsx" | "csv") => {
            let content = read_pdf(cfg, &job.input, &job.options, false, ctx)?;
            let mut plan = OutputPlan::new(&job.output_dir)?;
            let path = plan.file_for(&job.input, "", job.to);
            ctx.progress(0.9, "writing");
            if job.to == "xlsx" {
                sheet::write_xlsx(&content, &path)?;
            } else {
                fs::write(path, sheet::csv(&content, job.options.csv_delimiter.as_deref())?)?;
            }
            ctx.check()?;
            return plan.commit();
        }
        _ => {}
    }
    let pictures = job.to != "txt";
    let doc = load(cfg, &job.input, job.from, &job.options, pictures, ctx)?;
    ctx.check()?;
    ctx.progress(0.85, "writing");
    let mut plan = OutputPlan::new(&job.output_dir)?;
    save(&doc, job, &mut plan)?;
    ctx.check()?;
    ctx.progress(1.0, "writing");
    plan.commit()
}

/// Reads any supported document into the neutral model.
pub fn load(
    cfg: &DocsConfig,
    input: &Path,
    from: &str,
    o: &ConvertOptions,
    pictures: bool,
    ctx: &JobCtx,
) -> Result<Doc> {
    ctx.progress(0.0, "reading");
    let folder = input.parent().unwrap_or(Path::new("."));
    let image = |src: &str| readers::load_local(folder, src);
    let html_options = Options { image: &image, keep_relative: true };
    match from {
        "pdf" => {
            let content = read_pdf(cfg, input, o, pictures, ctx)?;
            if o.ocr == OcrMode::Never && content.is_blank() {
                return Err(invalid("the PDF has no text and text recognition is off"));
            }
            Ok(content.into_doc())
        }
        "txt" => Ok(readers::txt(&decode_text(&read_file(input)?, None))),
        "md" => Ok(readers::md::read(&decode_text(&read_file(input)?, None), &html_options)),
        "html" => {
            let data = read_file(input)?;
            Ok(readers::html::read(&decode_text(&data, html_charset(&data).as_deref()), &html_options))
        }
        "docx" => readers::docx::read(input),
        "epub" => readers::epub::read(input, ctx),
        f if PICTURES.contains(&f) => ocr_image(input, f, o.ocr_language.as_deref(), ctx).map(PdfContent::into_doc),
        f => Err(ConvertError::Unsupported(f.to_string())),
    }
}

/// Text recognised in a picture, one page per frame.
pub fn ocr_image(path: &Path, format: &str, language: Option<&str>, ctx: &JobCtx) -> Result<PdfContent> {
    let frames = images::load(path, format)?;
    let mut all: Option<PdfContent> = None;
    for (i, img) in frames.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.1 + 0.7 * i as f32 / frames.len() as f32, "ocr");
        let mut page = read_image(img, language)?;
        match &mut all {
            Some(a) => a.pages.append(&mut page.pages),
            None => all = Some(page),
        }
    }
    all.filter(|a| !a.is_blank()).ok_or(ConvertError::NoText)
}

fn save(doc: &Doc, job: &ConvertJob, plan: &mut OutputPlan) -> Result<()> {
    let path = plan.file_for(&job.input, "", if job.to == "html" { "html" } else { job.to });
    let named;
    let doc = if doc.title.is_none() {
        named = Doc { title: Some(OutputPlan::stem(&job.input)), ..doc.clone() };
        &named
    } else {
        doc
    };
    match job.to {
        "txt" => fs::write(path, txt::write(doc))?,
        "html" => fs::write(path, html::write(doc))?,
        "docx" => docx::write(doc, &path)?,
        "epub" => epub::write(doc, &OutputPlan::stem(&job.input), &path)?,
        "md" => {
            // Markdown cannot embed pictures: they go to a folder whose name must be known now.
            let stem = OutputPlan::stem(&job.input);
            let folder = (1..)
                .map(|n| if n == 1 { format!("{stem}_img") } else { format!("{stem}_img{n}") })
                .find(|f| !job.output_dir.join(f).exists())
                .unwrap_or_default();
            let mut files = Vec::new();
            let mut store = |i: &Image| match &i.data {
                Some(d) => {
                    let name = format!("{}.{}", files.len() + 1, image_ext(i.kind));
                    files.push((name.clone(), d.clone()));
                    Some(format!("{folder}/{name}"))
                }
                None => i.url.clone(),
            };
            let text = md::write(doc, &mut store);
            fs::write(path, text)?;
            if !files.is_empty() {
                let dir = plan.file(&folder);
                fs::create_dir_all(&dir)?;
                for (name, data) in files {
                    fs::write(dir.join(name), data.as_slice())?;
                }
            }
        }
        to => return Err(ConvertError::Unsupported(to.to_string())),
    }
    Ok(())
}
