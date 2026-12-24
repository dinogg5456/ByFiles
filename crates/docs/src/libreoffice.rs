//! LibreOffice without windows, for machines without Microsoft Office.
use crate::pages::parse_pages;
use crate::pdf::PdfDoc;
use crate::util::{failed, temp_dir};
use crate::{DocsConfig, native, office, tools};
use byfiles_core::{ConvertError, ConvertJob, Engine, EngineStatus, Fidelity, JobCtx, OutputPlan, Result, Route};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub struct LibreOffice {
    cfg: DocsConfig,
}

const NO_WINDOW: u32 = 0x0800_0000;

fn program() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
                .iter()
                .filter_map(std::env::var_os)
                .map(|p| PathBuf::from(p).join("LibreOffice").join("program").join("soffice.exe"))
                .find(|p| p.is_file())
        })
        .as_deref()
}

impl LibreOffice {
    pub fn new(cfg: DocsConfig) -> Self {
        Self { cfg }
    }

    fn run(&self, exe: &Path, dir: &Path, input: &Path, to: &str, ctx: &JobCtx) -> Result<PathBuf> {
        // Its own profile: independent of a LibreOffice the user may have open.
        let profile =
            format!("file:///{}", dir.join("profile").to_string_lossy().replace('\\', "/").replace(' ', "%20"));
        let filter = match to {
            "txt" => "txt:Text (encoded):UTF8",
            "html" => "html:HTML (StarWriter):EmbedImages",
            to => to,
        };
        let out = dir.join("out");
        let mut child = Command::new(exe)
            .arg(format!("-env:UserInstallation={profile}"))
            .args(["--headless", "--norestore", "--nolockcheck", "--nodefault", "--convert-to", filter, "--outdir"])
            .arg(&out)
            .arg(input)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(|e| ConvertError::EngineUnavailable(e.to_string()))?;
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break s;
            }
            let late = start.elapsed() > Duration::from_secs(600);
            if ctx.is_cancelled() || late {
                // soffice.exe is only a launcher: the whole tree has to go.
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &child.id().to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(NO_WINDOW)
                    .status();
                let _ = child.wait();
                return Err(if late { failed("LibreOffice did not finish in time") } else { ConvertError::Cancelled });
            }
            ctx.progress(0.1 + 0.8 * (1.0 - (-start.elapsed().as_secs_f32() / 12.0).exp()), "converting");
            std::thread::sleep(Duration::from_millis(80));
        };
        let made = out.join("in").with_extension(to);
        if status.success() && made.is_file() {
            Ok(made)
        } else {
            Err(ConvertError::InvalidInput("LibreOffice could not convert the file".into()))
        }
    }
}

impl Engine for LibreOffice {
    fn id(&self) -> &'static str {
        "libreoffice"
    }

    fn routes(&self) -> Vec<Route> {
        use Fidelity::{Basic, Good};
        let mut r = Vec::new();
        for (from, to) in [
            (&["docx", "doc", "odt", "rtf"][..], &["pdf", "docx", "doc", "odt", "rtf", "txt", "html"][..]),
            (&["txt", "md", "epub", "html"], &["pdf", "doc", "odt", "rtf"]),
            (&["xlsx", "xls", "ods", "csv"], &["pdf"]),
            (&["xlsx", "xls", "ods"], &["xlsx", "xls", "ods"]),
            (&["pptx", "ppt", "odp"], &["pdf", "pptx", "ppt", "odp"]),
        ] {
            for f in from {
                r.extend(
                    to.iter().filter(|t| *t != f).map(|t| Route::new(f, t, if *f == "html" { Basic } else { Good })),
                );
            }
        }
        r
    }

    fn status(&self) -> EngineStatus {
        let found = program();
        EngineStatus {
            id: self.id().into(),
            label: "LibreOffice".into(),
            available: found.is_some(),
            detail: found.map_or("not installed".into(), |p| p.to_string_lossy().into_owned()),
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        let exe = program().ok_or_else(|| ConvertError::EngineUnavailable("LibreOffice is not installed".into()))?;
        ctx.check()?;
        ctx.progress(0.0, "reading");
        // Its command line has no way to give a password.
        if office::protect::is_encrypted(&job.input, job.from) {
            return Err(ConvertError::Password);
        }
        let dir = temp_dir()?;
        let input = match job.from {
            // Read here, so nothing remote is ever fetched.
            "txt" | "md" | "epub" | "html" => {
                let doc = native::load(&self.cfg, &job.input, job.from, &job.options, true, ctx)?;
                let path = dir.path().join("in.docx");
                crate::writers::docx::write(&doc, &path)?;
                path
            }
            from => {
                let path = dir.path().join(format!("in.{from}"));
                office::copy_clean(&job.input, from, &path)?;
                path
            }
        };
        let made = self.run(exe, dir.path(), &input, job.to, ctx)?;
        let mut plan = OutputPlan::new(&job.output_dir)?;
        let target = plan.file_for(&job.input, "", job.to);
        if job.to == "pdf" && job.options.pages.is_some() {
            let doc = PdfDoc::open(&self.cfg.pdfium_dll, &made, None)?;
            let pages = parse_pages(job.options.pages.as_deref(), doc.pages)?;
            let mut pdf = tools::load_from(&doc)?;
            tools::pages::keep(&mut pdf, &pages)?;
            tools::save(&mut pdf, &target)?;
        } else {
            fs::copy(made, target)?;
        }
        ctx.check()?;
        ctx.progress(1.0, "writing");
        plan.commit()
    }
}
