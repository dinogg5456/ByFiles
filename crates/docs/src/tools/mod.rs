//! PDF tools. Pdfium opens and unlocks; lopdf edits the objects.
mod areas;
mod compress;
mod content;
mod font;
mod from_images;
mod merge;
mod metadata;
pub mod ocr;
pub mod pages;
mod picture;
mod protect;
mod redact;
mod stamp;

use crate::DocsConfig;
use crate::pages::parse_pages;
use crate::pdf::PdfDoc;
use crate::util::{failed, invalid};
use byfiles_core::{ConvertError, JobCtx, OutputPlan, PdfInfo, PdfTool, PdfToolRequest, Result};
use lopdf::Document;
use protect::Protection;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// An open input and the protection its results should keep.
struct Input {
    doc: PdfDoc,
    protection: Option<Protection>,
}

impl Input {
    fn open(cfg: &DocsConfig, path: &Path, password: Option<&str>) -> Result<Self> {
        let doc = PdfDoc::open(&cfg.pdfium_dll, path, password)?;
        let protection = Protection::of(cfg, &doc, password)?;
        Ok(Self { doc, protection })
    }

    /// For tools that change the document.
    fn editable(cfg: &DocsConfig, path: &Path, password: Option<&str>) -> Result<Self> {
        let input = Self::open(cfg, path, password)?;
        input.doc.require_modify()?;
        Ok(input)
    }
}

/// Unencrypted object tree. Files lopdf cannot read, or reads differently, go through Pdfium,
/// which repairs them.
pub fn load_from(doc: &PdfDoc) -> Result<Document> {
    if !doc.is_encrypted()
        && let Ok(pdf) = Document::load_mem(&doc.data)
        && pdf.page_iter().count() == doc.pages
    {
        return Ok(pdf);
    }
    let pdf = Document::load_mem(&doc.save_plain()?).map_err(invalid)?;
    if pdf.page_iter().count() != doc.pages {
        return Err(invalid("the page tree of the PDF is damaged"));
    }
    Ok(pdf)
}

pub fn save(pdf: &mut Document, path: &Path) -> Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    if pdf.is_encrypted() {
        pdf.save_to(&mut out)?;
    } else {
        // Many readers do not know 2.0, and nothing written here needs it.
        if pdf.version.as_str() > "1.7" {
            pdf.version = "1.7".into();
        }
        pdf.save_modern(&mut out)?;
    }
    Ok(out.flush()?)
}

fn save_protected(pdf: &mut Document, protection: Option<&Protection>, path: &Path) -> Result<()> {
    if let Some(p) = protection {
        p.apply(pdf)?;
    }
    save(pdf, path)
}

pub fn run(cfg: &DocsConfig, req: &PdfToolRequest, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let first = req.inputs.first().ok_or_else(|| ConvertError::InvalidOption("no input files".into()))?;
    ctx.check()?;
    ctx.progress(0.0, "reading");
    let mut plan = OutputPlan::new(output_dir)?;

    match &req.tool {
        PdfTool::Merge => {
            let (mut pdf, protection) = merge::run(cfg, req, ctx)?;
            save_protected(&mut pdf, protection.as_ref(), &plan.file_for(first, "-merged", "pdf"))?;
        }
        PdfTool::FromImages { page_size, margin } => {
            let mut pdf = from_images::run(&req.inputs, *page_size, *margin, ctx)?;
            save(&mut pdf, &plan.file_for(first, "-images", "pdf"))?;
        }
        // The rest work file by file.
        tool => {
            for (n, path) in req.inputs.iter().enumerate() {
                ctx.check()?;
                let share = 1.0 / req.inputs.len() as f32;
                let part = JobCtxPart { ctx, from: n as f32 * share, share };
                one(cfg, tool, path, req.password_for(n), &mut plan, &part)?;
            }
        }
    }
    ctx.check()?;
    if !matches!(req.tool, PdfTool::Compress { .. }) {
        ctx.progress(1.0, "writing");
    }
    plan.commit()
}

pub fn info(cfg: &DocsConfig, path: &Path, password: Option<&str>) -> Result<PdfInfo> {
    let doc = PdfDoc::open(&cfg.pdfium_dll, path, password)?;
    Ok(PdfInfo {
        pages: doc.pages as u32,
        title: doc.meta("Title"),
        author: doc.meta("Author"),
        subject: doc.meta("Subject"),
        keywords: doc.meta("Keywords"),
        creator: doc.meta("Creator").or_else(|| doc.meta("Producer")),
        encrypted: doc.is_encrypted(),
    })
}

/// Progress of one file among several.
pub struct JobCtxPart<'a> {
    ctx: &'a JobCtx,
    from: f32,
    share: f32,
}

impl JobCtxPart<'_> {
    fn step(&self, done: usize, total: usize, stage: &str) -> Result<()> {
        self.ctx.progress(self.from + self.share * done as f32 / total.max(1) as f32, stage);
        self.ctx.check()
    }
}

fn one(
    cfg: &DocsConfig,
    tool: &PdfTool,
    path: &Path,
    password: Option<&str>,
    plan: &mut OutputPlan,
    ctx: &JobCtxPart,
) -> Result<()> {
    match tool {
        PdfTool::Merge | PdfTool::FromImages { .. } => Ok(()),
        PdfTool::Sign { image, areas } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            areas::sign(&mut pdf, image, areas, ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-signed", "pdf"))
        }
        PdfTool::Redact { areas } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = redact::run(&input.doc, areas, ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-redacted", "pdf"))
        }
        PdfTool::Crop { left, top, right, bottom, pages } => {
            let input = Input::editable(cfg, path, password)?;
            let chosen = parse_pages(pages.as_deref(), input.doc.pages)?;
            let mut pdf = load_from(&input.doc)?;
            areas::crop(&mut pdf, [*left, *top, *right, *bottom], &chosen)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-cropped", "pdf"))
        }
        PdfTool::Metadata { title, author, subject, keywords, clear } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            metadata::run(&mut pdf, [title, author, subject, keywords].map(Clone::clone), *clear)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-metadata", "pdf"))
        }
        PdfTool::Split { ranges } => {
            let input = Input::editable(cfg, path, password)?;
            let total = input.doc.pages;
            let parts: Vec<(String, Vec<usize>)> = if ranges.is_empty() {
                (0..total).map(|i| (crate::raster::suffix(i + 1, total, total.max(2)), vec![i])).collect()
            } else {
                let name = |r: &String| format!("-{}", r.split_whitespace().collect::<String>().replace(',', "_"));
                let parse = |r: &String| -> Result<(String, Vec<usize>)> {
                    if r.trim().is_empty() {
                        return Err(ConvertError::InvalidOption("a range to split is empty".into()));
                    }
                    Ok((name(r), parse_pages(Some(r), total)?))
                };
                ranges.iter().map(parse).collect::<Result<_>>()?
            };
            let mut pdf = load_from(&input.doc)?;
            let ids = pages::flatten(&mut pdf)?;
            pages::resolve_names(&mut pdf);
            for (n, (suffix, chosen)) in parts.iter().enumerate() {
                ctx.step(n, parts.len(), "converting")?;
                let mut piece = pages::subset(&pdf, &ids, chosen)?;
                save_protected(&mut piece, input.protection.as_ref(), &plan.file_for(path, suffix, "pdf"))?;
            }
            Ok(())
        }
        PdfTool::Reorder { order } => {
            let input = Input::editable(cfg, path, password)?;
            let order = pages::check_order(order, input.doc.pages)?;
            let mut pdf = load_from(&input.doc)?;
            ctx.step(1, 2, "converting")?;
            pages::keep(&mut pdf, &order)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-pages", "pdf"))
        }
        PdfTool::Rotate { degrees, pages } => {
            if degrees % 90 != 0 {
                return Err(ConvertError::InvalidOption(format!("{degrees}: only multiples of 90 degrees")));
            }
            let input = Input::editable(cfg, path, password)?;
            let chosen = parse_pages(pages.as_deref(), input.doc.pages)?;
            let mut pdf = load_from(&input.doc)?;
            let ids = pages::flatten(&mut pdf)?;
            for i in chosen {
                pages::rotate(&mut pdf, ids[i], *degrees)?;
            }
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-rotated", "pdf"))
        }
        PdfTool::Compress { quality } => {
            if !(1..=100).contains(quality) {
                return Err(ConvertError::InvalidOption(format!("quality {quality}: from 1 to 100")));
            }
            let input = Input::editable(cfg, path, password)?;
            let target = plan.file_for(path, "-compressed", "pdf");
            let mut pdf = load_from(&input.doc)?;
            compress::run(&mut pdf, *quality, ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &target)?;
            let smaller = fs::metadata(&target)?.len() < input.doc.data.len() as u64;
            // A broken result would be worse than a big one.
            let sound =
                smaller && PdfDoc::open(&cfg.pdfium_dll, &target, password).is_ok_and(|d| d.pages == input.doc.pages);
            if sound {
                return ctx.step(1, 1, "writing");
            }
            fs::write(&target, input.doc.data.as_slice())?;
            ctx.step(1, 1, "alreadyOptimal")
        }
        PdfTool::Protect { password: new } => {
            protect::check(new)?;
            // Changing the protection takes full rights over the file.
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            Protection::new(new)?.apply(&mut pdf)?;
            save(&mut pdf, &plan.file_for(path, "-protected", "pdf"))
        }
        PdfTool::Unlock { password } => {
            let doc = protect::unlock(cfg, path, password)?;
            save(&mut load_from(&doc)?, &plan.file_for(path, "-unlocked", "pdf"))
        }
        PdfTool::Watermark { text, opacity, position } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            stamp::watermark(&mut pdf, text, *opacity, *position, ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-watermark", "pdf"))
        }
        PdfTool::Number { start, format } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            stamp::number(&mut pdf, *start, format, ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-numbered", "pdf"))
        }
        PdfTool::ExtractImages => {
            let doc = PdfDoc::open(&cfg.pdfium_dll, path, password)?;
            doc.require_copy()?;
            let mut seen = std::collections::HashSet::new();
            let mut count = 0;
            for i in 0..doc.pages {
                ctx.step(i, doc.pages, "converting")?;
                for (data, kind) in doc.page_images(i)? {
                    // A logo repeated on every page comes out once.
                    if !seen.insert(hash(&data)) {
                        continue;
                    }
                    count += 1;
                    fs::write(plan.file_for(path, &format!("-img{count:03}"), crate::writers::image_ext(kind)), data)?;
                }
            }
            if count == 0 { Err(invalid("the PDF has no images")) } else { Ok(()) }
        }
        PdfTool::Ocr { language } => {
            let input = Input::editable(cfg, path, password)?;
            let mut pdf = load_from(&input.doc)?;
            ocr::add_layer(&input.doc, &mut pdf, language.as_deref(), ctx)?;
            save_protected(&mut pdf, input.protection.as_ref(), &plan.file_for(path, "-ocr", "pdf"))
        }
    }
}

fn hash(data: &[u8]) -> (u64, usize) {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    h.write(data);
    (h.finish(), data.len())
}

fn bad_pdf(e: lopdf::Error) -> ConvertError {
    invalid(e)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(failed)?;
    Ok(b)
}
