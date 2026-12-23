//! Tools for whole workbooks: join, split, compare, and tables for other parts of the app.
mod align;
mod compare;
mod load;
mod merge;
mod report;
mod show;

use crate::sheets::table::{Cell, MAX_EXACT, NumFormat, Sheet};
use crate::sheets::{Span, csv_io, infer, xlsx_out};
use byfiles_core::{
    CompareOptions, CompareReport, ConvertError, DateStyle, FieldKind, JobCtx, MergeMode, OutputPlan, Result,
    SheetInfo, SplitBy, TextStyle,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Formats these tools read.
pub const TABLE_FORMATS: [&str; 4] = ["xlsx", "xls", "ods", "csv"];

const MAX_FILES: usize = 1000;
const SAMPLE: usize = 5;

/// A sheet as text, for filling documents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn sheet_info(path: &Path, ctx: &JobCtx) -> Result<Vec<SheetInfo>> {
    crate::guard(|| {
        let tables = load::load(path, true, Span::new(ctx, 0.0, 1.0))?.tables();
        let info = |table: load::Table| SheetInfo {
            rows: table.rows.len() as u32,
            sample: table
                .rows
                .iter()
                .take(SAMPLE)
                .map(|r| texts(r, table.columns.len(), TextStyle { date: DateStyle::Iso, decimal_comma: false }))
                .collect(),
            name: table.name,
            columns: table.columns,
        };
        Ok(tables.into_iter().map(info).collect())
    })
}

pub fn read_text(path: &Path, sheet: Option<&str>, style: TextStyle, ctx: &JobCtx) -> Result<TextTable> {
    crate::guard(|| {
        let table = load::load(path, true, Span::new(ctx, 0.0, 0.9))?.table(sheet)?;
        ctx.check()?;
        let rows = table.rows.iter().map(|r| texts(r, table.columns.len(), style)).collect();
        Ok(TextTable { columns: table.columns, rows })
    })
}

fn texts(row: &load::Row, width: usize, style: TextStyle) -> Vec<String> {
    (0..width).map(|i| row.cells.get(i).map(|c| show::styled(c, style)).unwrap_or_default()).collect()
}

/// Leaves room for the extension and " (2)" in names made of parts.
fn short(text: &str, max: usize) -> String {
    text.chars().take(max).collect::<String>().trim().to_string()
}

fn finish(plan: OutputPlan, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    ctx.check()?;
    let done = plan.commit()?;
    ctx.progress(1.0, "writing");
    Ok(done)
}

/// "enero.xlsx" and two more give "enero + 2.xlsx".
pub fn merge(
    inputs: &[PathBuf],
    mode: MergeMode,
    source_column: bool,
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    crate::guard(|| {
        let first = inputs.first().ok_or_else(|| ConvertError::InvalidOption("no files to merge".into()))?;
        let stem = short(&OutputPlan::stem(first), 120);
        let name = if inputs.len() > 1 { format!("{stem} + {}", inputs.len() - 1) } else { stem };
        let reading = Span::new(ctx, 0.0, 0.5);
        let sources = merge::sources(inputs);
        let mut stack = merge::Stack::default();
        let mut sheets = Vec::new();
        for (i, input) in inputs.iter().enumerate() {
            let span = reading.part(i, inputs.len());
            let loaded = load::load(input, true, span)?;
            match mode {
                MergeMode::Tabs => merge::tabs(&OutputPlan::stem(input), loaded, &mut sheets),
                MergeMode::Stack => {
                    for table in loaded.tables() {
                        stack.add(table, source_column.then_some(sources[i].as_str()), span)?;
                    }
                }
            }
        }
        if !stack.is_empty() {
            sheets.push(stack.into_sheet(name.clone(), source_column));
        }
        if sheets.is_empty() {
            return Err(ConvertError::InvalidInput("the files have no rows".into()));
        }
        let mut plan = OutputPlan::new(output_dir)?;
        let out = plan.file(&format!("{name}.xlsx"));
        xlsx_out::write(&out, plan.staging(), &sheets, Span::new(ctx, 0.5, 1.0))?;
        finish(plan, ctx)
    })
}

/// "ventas - Hoja1.xlsx", "ventas-01.xlsx" or "ventas - Madrid.xlsx".
pub fn split(input: &Path, by: &SplitBy, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    crate::guard(|| {
        // The pieces of a CSV keep every text as it is.
        let loaded = load::load(input, false, Span::new(ctx, 0.0, 0.4))?;
        let delimiter = loaded.delimiter();
        let too_many = || ConvertError::InvalidOption(format!("this makes more than {MAX_FILES} files"));
        let pieces: Vec<(String, Sheet)> = match by {
            SplitBy::Sheets => {
                let sheets = loaded.sheets.into_iter().map(|p| p.sheet);
                sheets.map(|sheet| (format!(" - {}", short(&sheet.name, 80)), sheet)).collect()
            }
            SplitBy::Rows { count: 0, .. } => {
                return Err(ConvertError::InvalidOption("0 rows per file".into()));
            }
            SplitBy::Rows { count, sheet } => {
                let load::Table { name, header, rows, .. } = loaded.table(sheet.as_deref())?;
                let files = rows.len().div_ceil(*count as usize).max(1);
                if files > MAX_FILES {
                    return Err(too_many());
                }
                let digits = files.to_string().len().max(2);
                let mut rows = rows.into_iter().map(|r| r.cells);
                let piece = |i: usize| {
                    let rows = std::iter::once(header.clone()).chain(rows.by_ref().take(*count as usize)).collect();
                    (format!("-{:0digits$}", i + 1), Sheet { name: name.clone(), rows })
                };
                (0..files).map(piece).collect()
            }
            SplitBy::Column { column, sheet } => {
                let table = loaded.table(sheet.as_deref())?;
                let index = table
                    .column(column)
                    .ok_or_else(|| ConvertError::InvalidOption(format!("there is no column {column:?}")))?;
                let name = table.name.clone();
                let (header, groups) = merge::group(table, index, MAX_FILES);
                let piece = |(value, mut rows): merge::Group| {
                    rows.insert(0, header.clone());
                    let value = if value.is_empty() { "(vacío)".into() } else { short(&value, 80) };
                    (format!(" - {value}"), Sheet { name: name.clone(), rows })
                };
                groups.ok_or_else(too_many)?.into_iter().map(piece).collect()
            }
        };
        if pieces.len() > MAX_FILES {
            return Err(too_many());
        }
        if pieces.iter().all(|(_, sheet)| sheet.rows.is_empty()) || pieces.is_empty() {
            return Err(ConvertError::InvalidInput("the sheet has no rows".into()));
        }

        let mut plan = OutputPlan::new(output_dir)?;
        let stem = short(&OutputPlan::stem(input), 85);
        // A .tsv stays a .tsv.
        let extension = input.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let writing = Span::new(ctx, 0.4, 1.0);
        let count = pieces.len();
        for (i, (suffix, sheet)) in pieces.into_iter().enumerate() {
            ctx.check()?;
            let span = writing.part(i, count);
            match delimiter {
                Some(delimiter) => {
                    span.progress(0.0, "writing");
                    csv_io::write(&plan.file(&format!("{stem}{suffix}.{extension}")), &sheet, delimiter, ctx)?;
                }
                None => {
                    let out = plan.file(&format!("{stem}{suffix}.xlsx"));
                    xlsx_out::write(&out, plan.staging(), &[sheet], span)?;
                }
            }
        }
        finish(plan, ctx)
    })
}

fn differences(
    before: &Path,
    after: &Path,
    options: &CompareOptions,
    span: Span,
) -> Result<(Vec<compare::SheetDiff>, CompareReport)> {
    let old = load::load(before, true, span.part(0, 3))?;
    let new = load::load(after, true, span.part(1, 3))?;
    compare::differences(old, new, options, span.part(2, 3))
}

pub fn compare(before: &Path, after: &Path, options: &CompareOptions, ctx: &JobCtx) -> Result<CompareReport> {
    crate::guard(|| {
        let (_, report) = differences(before, after, options, Span::new(ctx, 0.0, 1.0))?;
        ctx.progress(1.0, "converting");
        Ok(report)
    })
}

/// "enero vs febrero.xlsx".
pub fn write_comparison(
    before: &Path,
    after: &Path,
    options: &CompareOptions,
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    crate::guard(|| {
        let (sheets, report) = differences(before, after, options, Span::new(ctx, 0.0, 0.6))?;
        let mut plan = OutputPlan::new(output_dir)?;
        let stem = |p: &Path| short(&OutputPlan::stem(p), 80);
        let out = plan.file(&format!("{} vs {}.xlsx", stem(before), stem(after)));
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let titles = report::Titles {
            before: &name(before),
            after: &name(after),
            key: options.key.as_deref().filter(|k| !k.trim().is_empty()),
        };
        report::write(&out, plan.staging(), titles, &sheets, &report, Span::new(ctx, 0.6, 1.0))?;
        finish(plan, ctx)
    })
}

/// Writes extracted data. Values are normalised as `ExtractedValue::value`; one that does not fit its kind stays text.
pub fn write_table(
    name: &str,
    columns: &[(String, FieldKind)],
    rows: &[Vec<String>],
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    crate::guard(|| {
        ctx.check()?;
        // Amounts look like amounts: if one has decimals, all show two or more.
        let decimals = |column: usize| {
            let values = rows.iter().filter_map(|r| r.get(column)).filter(|v| number(v).is_some());
            values.filter_map(|v| v.split_once('.')).map(|(_, d)| d.len()).max().map(|d| d.clamp(2, 10))
        };
        let formats: Vec<Option<Arc<NumFormat>>> = (0..columns.len())
            .map(|i| decimals(i).filter(|_| columns[i].1 == FieldKind::Number))
            .map(|d| d.map(|d| Arc::new(NumFormat { code: format!("#,##0.{:0d$}", 0), builtin: None })))
            .collect();
        let cell = |column: usize, value: &String| {
            let text = value.trim();
            let typed = match columns.get(column).map(|c| c.1) {
                Some(FieldKind::Number) => number(text).map(|n| match &formats[column] {
                    Some(format) => Cell::Formatted(Box::new(Cell::Number(n)), format.clone()),
                    None => Cell::Number(n),
                }),
                Some(FieldKind::Date) => infer::is_iso_date(text).then(|| Cell::Date(text.into())),
                _ => None,
            };
            typed.unwrap_or_else(|| if text.is_empty() { Cell::Empty } else { Cell::Text(value.clone()) })
        };
        let header = columns.iter().map(|c| Cell::Text(c.0.clone())).collect();
        let body = rows.iter().map(|r| r.iter().enumerate().map(|(i, v)| cell(i, v)).collect());
        let sheet = Sheet { name: name.into(), rows: std::iter::once(header).chain(body).collect() };
        let mut plan = OutputPlan::new(output_dir)?;
        let out = plan.file(&format!("{}.xlsx", short(name, 170)));
        xlsx_out::write(&out, plan.staging(), &[sheet], Span::new(ctx, 0.0, 1.0))?;
        finish(plan, ctx)
    })
}

/// Plain digits only, and no more than Excel can hold.
fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let plain = digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && digits.bytes().filter(u8::is_ascii_digit).count() <= 15;
    text.parse().ok().filter(|n: &f64| plain && n.abs() < MAX_EXACT)
}
