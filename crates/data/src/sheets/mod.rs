pub mod csv_io;
pub mod infer;
mod render;
pub mod table;
pub mod text;
mod tree;
pub mod workbook;
pub mod xlsx_out;
mod xml_io;
mod yaml_io;

use byfiles_core::{ConvertError, ConvertJob, Engine, EngineStatus, Fidelity, JobCtx, OutputPlan, Result, Route};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use table::Sheet;

const WORKBOOKS: [&str; 3] = ["xlsx", "xls", "ods"];
const STRUCTURED: [&str; 3] = ["json", "yaml", "xml"];

/// Everything is parsed in memory, so a limit gives a clear message instead of an exhausted PC.
const MAX_TEXT_INPUT: u64 = 2 << 30;

/// A piece of the progress of a job, so that a step can count from 0 to 1.
#[derive(Clone, Copy)]
pub struct Span<'a> {
    pub ctx: &'a JobCtx,
    from: f32,
    size: f32,
}

impl<'a> Span<'a> {
    pub fn new(ctx: &'a JobCtx, from: f32, to: f32) -> Self {
        Self { ctx, from, size: to - from }
    }

    pub fn part(&self, index: usize, count: usize) -> Self {
        let size = self.size / count.max(1) as f32;
        Self { ctx: self.ctx, from: self.from + size * index as f32, size }
    }

    pub fn progress(&self, fraction: f32, stage: &str) {
        self.ctx.progress(self.from + self.size * fraction, stage);
    }
}

pub struct SheetEngine;

fn routes() -> Vec<Route> {
    use Fidelity::*;
    let mut out = Vec::new();
    for from in WORKBOOKS {
        // Values, dates and sheet names survive; colours, formulas and charts do not.
        if from != "xlsx" {
            out.push(Route::new(from, "xlsx", Basic));
        }
        for to in ["csv", "json", "yaml", "xml", "html", "md"] {
            out.push(Route::new(from, to, Good));
        }
    }
    out.extend([
        Route::new("csv", "xlsx", High),
        Route::new("csv", "json", High),
        Route::new("csv", "yaml", High),
        Route::new("csv", "xml", Good),
        Route::new("csv", "html", High),
        Route::new("csv", "md", High),
        Route::new("json", "yaml", High),
        // Comments are lost.
        Route::new("yaml", "json", Good),
        Route::new("json", "xml", Good),
        Route::new("yaml", "xml", Good),
        Route::new("xml", "json", Good),
        Route::new("xml", "yaml", Good),
    ]);
    for from in STRUCTURED {
        out.push(Route::new(from, "xlsx", Good));
        out.push(Route::new(from, "csv", Good));
    }
    out
}

impl Engine for SheetEngine {
    fn id(&self) -> &'static str {
        "sheets"
    }

    fn routes(&self) -> Vec<Route> {
        routes()
    }

    fn status(&self) -> EngineStatus {
        EngineStatus {
            id: self.id().into(),
            label: "ByFiles Sheets".into(),
            available: true,
            detail: env!("CARGO_PKG_VERSION").into(),
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        crate::guard(|| convert(job, ctx))
    }
}

/// Tabular sources become sheets, structured ones a tree; each target asks for what it needs.
enum Content {
    Sheets(Vec<Sheet>),
    Tree(Value),
    /// From XML, where everything is text.
    Untyped(Value),
}

impl Content {
    fn into_sheets(self, name: &str) -> Vec<Sheet> {
        match self {
            Self::Sheets(sheets) => sheets,
            Self::Tree(value) => tree::to_sheets(value, name),
            Self::Untyped(value) => {
                let mut sheets = tree::to_sheets(value, name);
                tree::infer_types(&mut sheets);
                sheets
            }
        }
    }

    fn into_tree(self, to: &str) -> Value {
        match self {
            Self::Sheets(sheets) if to == "xml" => tree::sheets_to_xml_tree(sheets),
            Self::Sheets(sheets) => tree::sheets_to_tree(sheets),
            Self::Tree(value) | Self::Untyped(value) => value,
        }
    }
}

fn convert(job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    if !routes().iter().any(|r| r.from == job.from && r.to == job.to) {
        return Err(ConvertError::Unsupported(format!("{} -> {}", job.from, job.to)));
    }
    let delimiter = job.options.csv_delimiter.as_deref().map(csv_io::parse_delimiter).transpose()?;
    ctx.check()?;
    ctx.progress(0.0, "reading");
    let name = OutputPlan::stem(&job.input);
    let content = read(job, &name, delimiter, ctx)?;
    ctx.check()?;
    ctx.progress(0.5, "converting");

    let mut plan = OutputPlan::new(&job.output_dir)?;
    match job.to {
        "csv" => {
            let sheets = content.into_sheets(&name);
            let several = sheets.len() > 1;
            for (i, sheet) in sheets.iter().enumerate() {
                ctx.progress(0.5 + 0.5 * i as f32 / sheets.len() as f32, "writing");
                let suffix = if several { format!(" - {}", sheet.name) } else { String::new() };
                csv_io::write(&plan.file_for(&job.input, &suffix, "csv"), sheet, delimiter.unwrap_or(b','), ctx)?;
            }
        }
        "xlsx" => {
            let sheets = content.into_sheets(&name);
            let out = plan.file_for(&job.input, "", "xlsx");
            xlsx_out::write(&out, plan.staging(), &sheets, Span::new(ctx, 0.5, 0.9))?;
        }
        "html" | "md" => {
            let sheets = content.into_sheets(&name);
            let out = plan.file_for(&job.input, "", job.to);
            let mut file = BufWriter::new(File::create(out)?);
            if job.to == "html" {
                render::html(&mut file, &name, &sheets, ctx)?;
            } else {
                render::markdown(&mut file, &sheets, ctx)?;
            }
            file.flush()?;
        }
        _ => {
            let value = content.into_tree(job.to);
            ctx.check()?;
            ctx.progress(0.75, "writing");
            write_tree(&plan.file_for(&job.input, "", job.to), job.to, &value, ctx)?;
        }
    }
    ctx.check()?;
    let done = plan.commit()?;
    ctx.progress(1.0, "writing");
    Ok(done)
}

fn read(job: &ConvertJob, name: &str, delimiter: Option<u8>, ctx: &JobCtx) -> Result<Content> {
    if WORKBOOKS.contains(&job.from) {
        return workbook::read(&job.input, job.from, ctx).map(Content::Sheets);
    }
    let bytes = read_bytes(&job.input)?;
    ctx.check()?;
    ctx.progress(0.2, "reading");
    if job.from == "xml" {
        return xml_io::parse(&xml_io::decode(&bytes)).map(Content::Untyped);
    }
    let text = text::decode(&bytes);
    drop(bytes);
    match job.from {
        "csv" => {
            let hint = delimiter.or_else(|| csv_io::delimiter_from_extension(&job.input));
            csv_io::read(&text, name, hint, ctx).map(|s| Content::Sheets(vec![s]))
        }
        "json" => serde_json::from_str(&text).map(Content::Tree).map_err(|e| ConvertError::InvalidInput(e.to_string())),
        _ => yaml_io::parse(&text).map(Content::Tree),
    }
}

pub fn read_bytes(input: &Path) -> Result<Vec<u8>> {
    if fs::metadata(input)?.len() > MAX_TEXT_INPUT {
        return Err(ConvertError::Unsupported("text files over 2 GB".into()));
    }
    Ok(fs::read(input)?)
}

fn write_tree(out: &Path, to: &str, value: &Value, ctx: &JobCtx) -> Result<()> {
    let mut file = CheckedWriter { inner: BufWriter::new(File::create(out)?), ctx };
    let written: std::result::Result<(), String> = match to {
        "json" => serde_json::to_writer_pretty(&mut file, value).map_err(|e| e.to_string()),
        "yaml" => serde_yaml_ng::to_writer(&mut file, value).map_err(|e| e.to_string()),
        _ => xml_io::write(&mut file, value).map_err(|e| e.to_string()),
    };
    ctx.check()?;
    written.map_err(ConvertError::Failed)?;
    if to != "yaml" {
        file.write_all(b"\n")?;
    }
    file.flush()?;
    Ok(())
}

/// Lets a serializer be cancelled in the middle of a large file.
struct CheckedWriter<'a, W> {
    inner: W,
    ctx: &'a JobCtx,
}

impl<W: Write> Write for CheckedWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.ctx.is_cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
