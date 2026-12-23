//! `byfiles-cli`: the same engines without a window, for scripts.
use crate::app::registry;
use byfiles_core::{
    CompareOptions, ConvertError, ConvertJob, ConvertOptions, FORMATS, FillField, FillOutput, JobCtx, MergeMode,
    OcrMode, OfficeTool, OfficeToolRequest, PdfTool, PdfToolRequest, Registry, ReplaceRule, Result, SplitBy, TextStyle,
    detect_format, format_by_id,
};
use byfiles_docs::DocsConfig;
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Parser)]
#[command(name = "byfiles-cli", version, about = "Convert files locally, without uploading anything")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert files to another format
    Convert {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Target format id, such as docx, pdf or mp3 (see `formats`)
        #[arg(short, long)]
        to: String,
        #[command(flatten)]
        output: Output,
        /// 1-100, for lossy images, video and compression
        #[arg(short, long, value_parser = clap::value_parser!(u8).range(1..=100))]
        quality: Option<u8>,
        /// Resolution for pages turned into pictures
        #[arg(long, value_parser = clap::value_parser!(u32).range(36..=600))]
        dpi: Option<u32>,
        /// Pages, such as 1-3,7
        #[arg(long)]
        pages: Option<String>,
        /// Read text from pictures and scans
        #[arg(long, value_enum, default_value = "auto")]
        ocr: Ocr,
    },
    /// Join PDFs in the given order
    Merge {
        #[arg(required = true, num_args = 2..)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        output: Output,
    },
    /// Make PDFs smaller
    Compress {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long, default_value = "60", value_parser = clap::value_parser!(u8).range(1..=100))]
        quality: u8,
        #[command(flatten)]
        output: Output,
    },
    /// Join spreadsheets into one table
    JoinSheets {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Keep every sheet apart, in one workbook
        #[arg(long)]
        tabs: bool,
        /// Add a column with the file each row came from
        #[arg(long, conflicts_with = "tabs")]
        source: bool,
        #[command(flatten)]
        output: Folder,
    },
    /// Split a spreadsheet by sheets, rows or the values of a column
    SplitSheet {
        file: PathBuf,
        /// Rows per file
        #[arg(long, conflicts_with = "column", value_parser = clap::value_parser!(u32).range(1..))]
        rows: Option<u32>,
        /// One file per value of this column
        #[arg(long)]
        column: Option<String>,
        /// Sheet to split by rows or column; the first by default
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: Folder,
    },
    /// Compare two spreadsheets and write one with the differences coloured
    Compare {
        before: PathBuf,
        after: PathBuf,
        /// Column that identifies each row
        #[arg(long)]
        key: Option<String>,
        #[command(flatten)]
        output: Folder,
    },
    /// Replace a text in Word, Excel and PowerPoint files. Writes copies
    Replace {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(short, long)]
        find: String,
        #[arg(short, long)]
        replace: String,
        #[arg(long)]
        match_case: bool,
        #[arg(long)]
        whole_word: bool,
        #[command(flatten)]
        output: Folder,
    },
    /// Make one document per row of a list from a Word template
    Fill {
        template: PathBuf,
        #[arg(short, long)]
        list: PathBuf,
        /// Text of the template and the column that takes its place, such as "{{Name}}=Name". Repeatable
        #[arg(long = "field", required = true, value_parser = field)]
        fields: Vec<FillField>,
        #[arg(long)]
        sheet: Option<String>,
        /// File names, with columns between braces
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long)]
        pdf: bool,
        #[command(flatten)]
        output: Folder,
    },
    /// List formats, or the targets of one format
    Formats { from: Option<String> },
    /// Show which conversion engines work on this computer
    Doctor,
}

#[derive(Args)]
struct Output {
    /// Output folder; next to the original by default. Existing files are never overwritten
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// Password of the input. Prefer the variable: arguments are visible to other programs
    #[arg(long, env = "BYFILES_PASSWORD", hide_env_values = true)]
    password: Option<String>,
}

impl Output {
    fn dir(&self, input: &Path) -> PathBuf {
        folder(&self.out, input)
    }
}

fn folder(chosen: &Option<PathBuf>, input: &Path) -> PathBuf {
    let parent = input.parent().filter(|p| !p.as_os_str().is_empty());
    chosen.clone().unwrap_or_else(|| parent.unwrap_or(Path::new(".")).to_path_buf())
}

#[derive(Args)]
struct Folder {
    /// Output folder; next to the original by default. Existing files are never overwritten
    #[arg(short, long)]
    out: Option<PathBuf>,
}

fn field(text: &str) -> std::result::Result<FillField, String> {
    match text.rsplit_once('=') {
        Some((find, column)) if !find.is_empty() && !column.is_empty() => {
            Ok(FillField { find: find.into(), column: column.into() })
        }
        _ => Err("use TEXT=COLUMN".into()),
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Ocr {
    Auto,
    Never,
    Always,
}

struct Tools {
    registry: Registry,
    docs: DocsConfig,
    ctx: JobCtx,
}

/// 0: everything worked. 1: something failed. 2: wrong arguments (from clap).
pub fn run() -> ExitCode {
    // Windows shells leave "*.heic" to the program.
    let cli = Cli::parse_from(wild::args_os());
    let resources =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default();
    let docs = || DocsConfig { pdfium_dll: resources.join("pdfium.dll") };
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    // Lets the engines remove their temporary files and close Office.
    let _ = ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed));
    let tools = Tools { registry: registry(docs(), &resources), docs: docs(), ctx: JobCtx::new(cancelled, |_, _| {}) };
    if tools.execute(cli.command) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

impl Tools {
    fn execute(&self, command: Command) -> bool {
        match command {
            Command::Convert { files, to, output, quality, dpi, pages, ocr } => {
                let options = ConvertOptions {
                    quality,
                    dpi,
                    pages,
                    password: output.password.clone(),
                    ocr: match ocr {
                        Ocr::Auto => OcrMode::Auto,
                        Ocr::Never => OcrMode::Never,
                        Ocr::Always => OcrMode::Always,
                    },
                    ..Default::default()
                };
                each(&files, |f| self.convert(f, &to, output.dir(f), options.clone()))
            }
            Command::Merge { files, output } => {
                let dir = output.dir(&files[0]);
                report(&files[0], self.pdf(files.clone(), PdfTool::Merge, output.password, &dir))
            }
            Command::Compress { files, quality, output } => each(&files, |f| {
                let tool = PdfTool::Compress { quality };
                self.pdf(vec![f.to_path_buf()], tool, output.password.clone(), &output.dir(f))
            }),
            Command::JoinSheets { files, tabs, source, output } => {
                let mode = if tabs { MergeMode::Tabs } else { MergeMode::Stack };
                self.office(files, OfficeTool::MergeSheets { mode, source_column: source }, &output)
            }
            Command::SplitSheet { file, rows, column, sheet, output } => {
                let split = match (rows, column) {
                    (Some(count), _) => SplitBy::Rows { count, sheet },
                    (_, Some(column)) => SplitBy::Column { column, sheet },
                    _ => SplitBy::Sheets,
                };
                self.office(vec![file], OfficeTool::SplitSheet { split }, &output)
            }
            Command::Compare { before, after, key, output } => {
                let options = CompareOptions { key, ..Default::default() };
                self.office(vec![before, after], OfficeTool::CompareSheets { options }, &output)
            }
            Command::Replace { files, find, replace, match_case, whole_word, output } => {
                let rules = vec![ReplaceRule { find, replace, match_case, whole_word }];
                let one = |f: PathBuf| self.office(vec![f], OfficeTool::ReplaceText { rules: rules.clone() }, &output);
                // All of them, even after a failure.
                files.into_iter().map(one).filter(|ok| !ok).count() == 0
            }
            Command::Fill { template, list, fields, sheet, name, pdf, output } => {
                let format = if pdf { FillOutput::Pdf } else { FillOutput::Docx };
                let style = TextStyle::default();
                let tool = OfficeTool::FillTemplate { list, sheet, fields, name_pattern: name, output: format, style };
                self.office(vec![template], tool, &output)
            }
            Command::Formats { from } => self.formats(from.as_deref()),
            Command::Doctor => {
                for e in self.registry.status() {
                    let state = if e.available { "ok" } else { "missing" };
                    println!("{:<18} {state:<8} {}", e.label, e.detail);
                }
                true
            }
        }
    }

    fn convert(&self, input: &Path, to: &str, output_dir: PathBuf, options: ConvertOptions) -> Result<Vec<PathBuf>> {
        std::fs::metadata(input)?;
        let from = detect_format(input).ok_or_else(|| ConvertError::Unsupported("unknown file type".into()))?;
        let to = format_by_id(&to.to_lowercase())
            .ok_or_else(|| ConvertError::Unsupported(format!("unknown target format {to}")))?;
        let input = std::path::absolute(input)?;
        let output_dir = std::path::absolute(output_dir)?;
        let job = ConvertJob { input, from: from.id, to: to.id, output_dir, options };
        self.registry.convert(&job, &self.ctx)
    }

    fn pdf(
        &self,
        inputs: Vec<PathBuf>,
        tool: PdfTool,
        password: Option<String>,
        output_dir: &Path,
    ) -> Result<Vec<PathBuf>> {
        let inputs = inputs.iter().map(std::path::absolute).collect::<std::io::Result<_>>()?;
        let request = PdfToolRequest { inputs, tool, password, passwords: Vec::new() };
        byfiles_docs::run_pdf_tool(&self.docs, &request, &std::path::absolute(output_dir)?, &self.ctx)
    }

    fn office(&self, inputs: Vec<PathBuf>, tool: OfficeTool, output: &Folder) -> bool {
        let first = inputs[0].clone();
        let run = || {
            let inputs = inputs.iter().map(std::path::absolute).collect::<std::io::Result<_>>()?;
            let dir = std::path::absolute(folder(&output.out, &first))?;
            crate::office::run(&self.registry, &OfficeToolRequest { inputs, tool }, &dir, &self.ctx)
        };
        report(&first, run())
    }

    fn formats(&self, from: Option<&str>) -> bool {
        let routes = self.registry.routes();
        let shown: Vec<_> = FORMATS.iter().filter(|f| from.is_none_or(|id| id.eq_ignore_ascii_case(f.id))).collect();
        if shown.is_empty() {
            eprintln!("unknown format");
            return false;
        }
        for f in shown {
            let targets: Vec<_> = routes.iter().filter(|r| r.from == f.id).map(|r| r.to).collect();
            if !targets.is_empty() {
                println!("{:<6} -> {}", f.id, targets.join(" "));
            }
        }
        true
    }
}

fn each(files: &[PathBuf], convert: impl Fn(&Path) -> Result<Vec<PathBuf>>) -> bool {
    let mut all = true;
    for file in files {
        let result = convert(file);
        let cancelled = matches!(result, Err(ConvertError::Cancelled));
        all &= report(file, result);
        if cancelled {
            break;
        }
    }
    all
}

/// Results go to stdout, one path per line, so scripts can read them.
fn report(input: &Path, result: Result<Vec<PathBuf>>) -> bool {
    match result {
        Ok(outputs) => {
            outputs.iter().for_each(|p| println!("{}", p.display()));
            true
        }
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn arguments_are_consistent() {
        Cli::command().debug_assert();
        assert!(Cli::try_parse_from(["byfiles-cli", "merge", "one.pdf"]).is_err());
        assert!(Cli::try_parse_from(["byfiles-cli", "convert", "a.md", "--to", "pdf", "-q", "0"]).is_err());
        assert!(
            Cli::try_parse_from(["byfiles-cli", "fill", "a.docx", "-l", "a.csv", "--field", "sin columna"]).is_err()
        );
        assert_eq!(field("{{a=b}}=Nombre").unwrap(), FillField { find: "{{a=b}}".into(), column: "Nombre".into() });
    }

    #[test]
    fn writes_next_to_the_original_unless_told() {
        let output = Output { out: None, password: None };
        assert_eq!(output.dir(Path::new("a.md")), Path::new("."));
        assert_eq!(output.dir(Path::new("x/a.md")), Path::new("x"));
    }
}
