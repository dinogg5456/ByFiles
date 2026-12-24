//! Microsoft Office, driven through COM automation.
mod com;
mod excel;
mod host;
mod powerpoint;
pub mod protect;
mod reflow;
mod scrub;
mod session;
mod word;

pub use scrub::copy as copy_clean;

use crate::pages::parse_pages;
use crate::pdf::PdfDoc;
use crate::util::{failed, temp_dir};
use crate::{DocsConfig, native, raster, tools};
use byfiles_core::{
    ConvertError, ConvertJob, ConvertOptions, Engine, EngineStatus, Fidelity, JobCtx, OcrMode, OutputPlan, Result,
    Route,
};
use session::App;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tempfile::TempDir;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::HSTRING;

pub struct Office {
    cfg: DocsConfig,
}

/// Installed programs with their version, found in the registry without starting them.
fn installed() -> &'static [(App, String)] {
    static FOUND: OnceLock<Vec<(App, String)>> = OnceLock::new();
    FOUND.get_or_init(|| {
        [App::Word, App::Excel, App::PowerPoint]
            .into_iter()
            .filter_map(|app| {
                let id = app.prog_id();
                let clsid = class_value(&format!("{id}\\CLSID"))?;
                let command = class_value(&format!("CLSID\\{clsid}\\LocalServer32"))?;
                let end = command.to_ascii_uppercase().find(".EXE")? + 4;
                if !Path::new(command[..end].trim_start_matches('"')).is_file() {
                    return None;
                }
                let version = class_value(&format!("{id}\\CurVer"))?.rsplit('.').next()?.to_string();
                // Earlier versions cannot read PDF nor export as reliably.
                version.parse::<u32>().is_ok_and(|v| v >= 15).then_some((app, version))
            })
            .collect()
    })
}

fn class_value(key: &str) -> Option<String> {
    let key = HSTRING::from(key);
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: the buffer and its size in bytes match.
    let status = unsafe {
        RegGetValueW(HKEY_CLASSES_ROOT, &key, None, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

impl Office {
    pub fn new(cfg: DocsConfig) -> Self {
        Self { cfg }
    }
}

fn all_routes() -> Vec<(App, Route)> {
    use Fidelity::{Good, High};
    let mut r = Vec::new();
    for from in ["docx", "doc", "odt", "rtf"] {
        for to in ["pdf", "docx", "doc", "odt", "rtf", "txt", "html"] {
            if from != to {
                let f = if matches!(to, "odt" | "html") || from == "odt" { Good } else { High };
                r.push((App::Word, Route::new(from, to, f)));
            }
        }
    }
    // Through our own Word document, which also feeds Markdown and books.
    for from in ["txt", "md", "epub"] {
        for to in ["pdf", "doc", "odt", "rtf"] {
            r.push((App::Word, Route::new(from, to, if from == "epub" { Good } else { High })));
        }
    }
    for from in ["doc", "odt", "rtf"] {
        for to in ["md", "epub"] {
            r.push((App::Word, Route::new(from, to, Good)));
        }
    }
    for to in ["pdf", "docx", "doc", "odt", "rtf"] {
        r.push((App::Word, Route::new("html", to, Good)));
    }
    for to in ["docx", "doc", "odt", "rtf"] {
        r.push((App::Word, Route::new("pdf", to, Good)));
    }
    for (from, to, f) in [
        ("xlsx", "pdf", High),
        ("xls", "pdf", High),
        ("ods", "pdf", Good),
        ("csv", "pdf", Good),
        ("xls", "xlsx", High),
        ("ods", "xlsx", Good),
        ("xlsx", "xls", Good),
        ("xlsx", "ods", Good),
        ("xls", "ods", Good),
        ("ods", "xls", Good),
    ] {
        r.push((App::Excel, Route::new(from, to, f)));
    }
    for from in ["pptx", "ppt", "odp"] {
        for to in ["pdf", "png", "jpg"] {
            r.push((App::PowerPoint, Route::new(from, to, if from == "odp" { Good } else { High })));
        }
    }
    for (from, to, f) in [("pptx", "ppt", Good), ("pptx", "odp", Good), ("ppt", "pptx", High), ("odp", "pptx", Good)] {
        r.push((App::PowerPoint, Route::new(from, to, f)));
    }
    r
}

impl Engine for Office {
    fn id(&self) -> &'static str {
        "office"
    }

    /// With only part of Office installed, just what that part does.
    fn routes(&self) -> Vec<Route> {
        let have = installed();
        all_routes().into_iter().filter(|r| have.is_empty() || have.iter().any(|h| h.0 == r.0)).map(|r| r.1).collect()
    }

    fn status(&self) -> EngineStatus {
        let have = installed();
        let detail = match have.first() {
            Some((_, version)) => {
                let names: Vec<String> = have.iter().map(|h| format!("{:?}", h.0)).collect();
                format!("{version}.0 ({})", names.join(", "))
            }
            None => "not installed".into(),
        };
        EngineStatus { id: self.id().into(), label: "Microsoft Office".into(), available: !have.is_empty(), detail }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let app = all_routes().into_iter().find(|r| r.1.from == job.from && r.1.to == job.to).map(|r| r.0);
        let app = app.ok_or_else(|| ConvertError::Unsupported(format!("{} -> {}", job.from, job.to)))?;
        if !installed().iter().any(|h| h.0 == app) {
            return Err(ConvertError::EngineUnavailable(format!("{app:?} is not installed")));
        }
        ctx.check()?;
        ctx.progress(0.0, "reading");
        fs::metadata(&job.input)?;
        let locked = job.from != "pdf" && protect::is_encrypted(&job.input, job.from);
        if locked && job.options.password.as_deref().is_none_or(str::is_empty) {
            return Err(ConvertError::Password);
        }
        let result = match app {
            App::Word => self.word(job, ctx),
            App::Excel => self.excel(job, ctx),
            App::PowerPoint => self.powerpoint(job, ctx),
        };
        match result {
            // Excel and PowerPoint only say that they could not open it.
            Err(ConvertError::InvalidInput(_)) if locked => Err(ConvertError::Password),
            other => other,
        }
    }
}

fn timeout(input: &Path) -> Duration {
    let mb = fs::metadata(input).map_or(0, |m| m.len() >> 20);
    Duration::from_secs((300 + mb * 10).min(1800))
}

/// Runs Word on files inside `dir`.
fn run_word(
    dir: &Arc<TempDir>,
    input: &Path,
    from: &'static str,
    to: &'static str,
    o: &ConvertOptions,
    ctx: &JobCtx,
) -> Result<PathBuf> {
    let output = dir.path().join(format!("out.{to}"));
    let (dir, src, dst, password) = (dir.clone(), input.to_path_buf(), output.clone(), o.password.clone());
    session::run(App::Word, ctx, timeout(input), move |word, _| {
        let _keep = dir;
        word::convert(word, &src, &dst, from, to, password.as_deref())
    })?;
    Ok(output)
}

impl Office {
    fn word(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let dir = Arc::new(temp_dir()?);
        let input = dir.path().join(format!("in.{}", job.from));
        let o = &job.options;
        let result = match job.from {
            "pdf" => match self.pdf_for_word(job, &input, ctx)? {
                Source::Ready => match run_word(&dir, &input, "pdf", job.to, o, ctx) {
                    // Some PDFs are too much for Word; the native reader still gets the content out.
                    Err(ConvertError::InvalidInput(_) | ConvertError::Failed(_)) => {
                        if job.to == "docx" {
                            return native::convert(&self.cfg, job, ctx);
                        }
                        self.through_docx(job, &dir, ctx)?
                    }
                    other => other?,
                },
                Source::Scanned if job.to == "docx" => return native::convert(&self.cfg, job, ctx),
                Source::Scanned => self.through_docx(job, &dir, ctx)?,
            },
            "txt" | "md" | "epub" => self.through_docx(job, &dir, ctx)?,
            from => {
                scrub::copy(&job.input, from, &input)?;
                ctx.check()?;
                if matches!(job.to, "md" | "epub") {
                    let docx = run_word(&dir, &input, from, "docx", o, ctx)?;
                    let named = dir.path().join(format!("{}.docx", OutputPlan::stem(&job.input)));
                    fs::rename(docx, &named)?;
                    let next = ConvertJob { input: named, from: "docx", ..job.clone() };
                    return native::convert(&self.cfg, &next, ctx);
                }
                run_word(&dir, &input, from, job.to, o, ctx)?
            }
        };
        let mut plan = OutputPlan::new(&job.output_dir)?;
        self.deliver(&result, job, "", &mut plan)?;
        ctx.check()?;
        ctx.progress(1.0, "writing");
        plan.commit()
    }

    /// Our reader makes a Word document, and Word does the rest.
    fn through_docx(&self, job: &ConvertJob, dir: &Arc<TempDir>, ctx: &JobCtx) -> Result<PathBuf> {
        let doc = native::load(&self.cfg, &job.input, job.from, &job.options, true, ctx)?;
        let input = dir.path().join("in.docx");
        crate::writers::docx::write(&doc, &input)?;
        run_word(dir, &input, "docx", job.to, &ConvertOptions::default(), ctx)
    }

    /// Leaves in `out` a PDF with only the pages wanted, unlocked and with text on all of them.
    fn pdf_for_word(&self, job: &ConvertJob, out: &Path, ctx: &JobCtx) -> Result<Source> {
        let o = &job.options;
        let doc = PdfDoc::open(&self.cfg.pdfium_dll, &job.input, o.password.as_deref())?;
        doc.require_copy()?;
        let pages = parse_pages(o.pages.as_deref(), doc.pages)?;
        if o.ocr == OcrMode::Always {
            return Ok(Source::Scanned);
        }
        let mut scanned = Vec::new();
        if o.ocr == OcrMode::Auto {
            for &i in &pages {
                ctx.check()?;
                if doc.read_page(i, false)?.needs_ocr() {
                    scanned.push(i);
                }
            }
        }
        if !scanned.is_empty() && scanned.len() * 2 >= pages.len() {
            return Ok(Source::Scanned);
        }
        let whole = pages.len() == doc.pages && pages.is_sorted();
        // Word takes a PDF 2.0 for plain text; saved again it says 1.7.
        let known = !doc.data.starts_with(b"%PDF-2");
        if whole && known && scanned.is_empty() && !doc.is_encrypted() {
            drop(doc);
            fs::write(out, crate::util::read_file(&job.input)?)?;
            return Ok(Source::Ready);
        }
        let mut pdf = tools::load_from(&doc)?;
        if !scanned.is_empty() {
            tools::ocr::replace_scans(&doc, &mut pdf, &scanned, o.ocr_language.as_deref(), ctx)?;
        }
        if !whole {
            tools::pages::keep(&mut pdf, &pages)?;
        }
        tools::save(&mut pdf, out)?;
        Ok(Source::Ready)
    }

    fn excel(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let dir = Arc::new(temp_dir()?);
        let input = if job.from == "csv" {
            let path = dir.path().join("in.xlsx");
            excel::csv_to_xlsx(&job.input, job.options.csv_delimiter.as_deref(), &path)?;
            path
        } else {
            let path = dir.path().join(format!("in.{}", job.from));
            scrub::copy(&job.input, job.from, &path)?;
            path
        };
        ctx.check()?;
        let output = dir.path().join(format!("out.{}", job.to));
        let (keep, src, dst, to, password) = (dir.clone(), input, output.clone(), job.to, job.options.password.clone());
        session::run(App::Excel, ctx, timeout(&job.input), move |app, _| {
            let _keep = keep;
            excel::convert(app, &src, &dst, to, password.as_deref())
        })?;
        let mut plan = OutputPlan::new(&job.output_dir)?;
        self.deliver(&output, job, "", &mut plan)?;
        ctx.check()?;
        ctx.progress(1.0, "writing");
        plan.commit()
    }

    fn powerpoint(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let dir = Arc::new(temp_dir()?);
        let input = dir.path().join(format!("in.{}", job.from));
        scrub::copy(&job.input, job.from, &input)?;
        ctx.check()?;
        let (keep, to, o) = (dir.clone(), job.to, job.options.clone());
        let made = session::run(App::PowerPoint, ctx, timeout(&job.input), move |app, cancelled| {
            powerpoint::convert(app, &input, keep.path(), to, &o, cancelled)
        })?;
        let mut plan = OutputPlan::new(&job.output_dir)?;
        for (file, suffix) in made {
            ctx.check()?;
            self.deliver(&file, job, &suffix, &mut plan)?;
        }
        ctx.progress(1.0, "writing");
        plan.commit()
    }

    /// Takes a result out of the temporary folder.
    fn deliver(&self, made: &Path, job: &ConvertJob, suffix: &str, plan: &mut OutputPlan) -> Result<()> {
        let target = plan.file_for(&job.input, suffix, job.to);
        match job.to {
            "html" => fs::write(target, scrub::inline_pictures(made)?)?,
            "jpg" => {
                let img = image::open(made).map_err(failed)?;
                let dpi = raster::dpi(&job.options, 150);
                raster::save(&crate::images::on_white(img), "jpg", job.options.quality, dpi, &target)?;
            }
            "pdf" if job.options.pages.is_some() => {
                let doc = PdfDoc::open(&self.cfg.pdfium_dll, made, None)?;
                let pages = parse_pages(job.options.pages.as_deref(), doc.pages)?;
                let mut pdf = tools::load_from(&doc)?;
                tools::pages::keep(&mut pdf, &pages)?;
                tools::save(&mut pdf, &target)?;
            }
            _ => {
                fs::copy(made, target)?;
            }
        }
        Ok(())
    }
}

enum Source {
    Ready,
    Scanned,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    /// A stuck instance must die on cancellation and on timeout, leaving no process behind.
    #[test]
    fn watchdog_kills_only_its_own_process() {
        if !installed().iter().any(|h| h.0 == App::Word) {
            eprintln!("skipped: Word is not installed");
            return;
        }
        let before = host::processes(App::Word.exe());
        let flag = Arc::new(AtomicBool::new(false));
        let ctx = JobCtx::new(flag.clone(), |_, _| {});
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_secs(6));
                flag.store(true, Ordering::Relaxed);
            });
            // Blocks until the process dies: the call to a dead server is what ends the loop.
            let stuck = |w: &com::Obj, _: &dyn Fn() -> bool| -> Result<()> {
                while w.number("Build").is_ok() || w.get("Documents").is_ok() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(failed("dead"))
            };
            let r = session::run(App::Word, &ctx, Duration::from_secs(100), stuck);
            assert!(matches!(r, Err(ConvertError::Cancelled)), "{r:?}");
            let r = session::run(App::Word, &JobCtx::silent(), Duration::from_secs(5), stuck);
            assert!(matches!(r, Err(ConvertError::Failed(_))), "{r:?}");
        });
        assert!(start.elapsed() < Duration::from_secs(40), "{:?}", start.elapsed());
        // Killing is immediate, but Windows takes a moment to forget the process.
        let end = Instant::now() + Duration::from_secs(10);
        while host::processes(App::Word.exe()).iter().any(|p| !before.contains(p)) {
            assert!(Instant::now() < end, "left running");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
