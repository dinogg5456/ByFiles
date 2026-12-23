use super::Span;
use super::table::{Cell, MAX_EXACT, NumFormat, Sheet};
use byfiles_core::{ConvertError, Result};
use rust_xlsxwriter::{Color, ExcelDateTime, Format, FormatBorder, Workbook, Worksheet, XlsxError};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

pub const MAX_ROWS: usize = 1_048_576;
const MAX_COLUMNS: usize = 16_384;
const MAX_CHARS: usize = 32_767;
pub const MAX_NAME: usize = 31;
/// From here rows go to a temporary file instead of staying in memory.
pub const LARGE: usize = 500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paint {
    Plain,
    Header,
    Added,
    Removed,
    Changed,
}

impl Paint {
    pub fn format(self) -> Format {
        let fill = |back: u32, text: u32| {
            Format::new().set_background_color(Color::RGB(back)).set_font_color(Color::RGB(text))
        };
        match self {
            Self::Plain => Format::new(),
            Self::Header => fill(0x1F4E78, 0xFFFFFF).set_bold().set_border_bottom(FormatBorder::Thin),
            Self::Added => fill(0xC6EFCE, 0x006100),
            Self::Removed => fill(0xFFC7CE, 0x9C0006),
            Self::Changed => fill(0xFFEB9C, 0x7F6000),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Shown {
    General,
    Date,
    DateTime,
    Time,
    /// The format is alive as long as the cells that hold it.
    Own(*const NumFormat),
}

#[derive(Default)]
pub struct Formats(HashMap<(Paint, Shown), Format>);

impl Formats {
    fn get(&mut self, paint: Paint, shown: Shown, own: Option<&Arc<NumFormat>>) -> &Format {
        self.0.entry((paint, shown)).or_insert_with(|| {
            let format = paint.format();
            match (shown, own) {
                (Shown::Own(_), Some(own)) => match own.builtin {
                    Some(id) => format.set_num_format_index(id),
                    None => format.set_num_format(&own.code),
                },
                (Shown::Date, _) => format.set_num_format("yyyy-mm-dd"),
                (Shown::DateTime, _) => format.set_num_format("yyyy-mm-dd hh:mm:ss"),
                (Shown::Time, _) => format.set_num_format("[h]:mm:ss"),
                _ => format,
            }
        })
    }
}

pub fn write(out: &Path, temp: &Path, sheets: &[Sheet], span: Span) -> Result<()> {
    let mut book = Workbook::new();
    book.set_tempdir(temp).map_err(failed)?;
    let mut formats = Formats::default();
    let total: usize = sheets.iter().map(|s| s.rows.len()).sum::<usize>().max(1);
    let mut done = 0;
    let mut names = HashSet::new();
    for sheet in sheets {
        let width = sheet.width();
        if width > MAX_COLUMNS {
            return Err(ConvertError::Unsupported(format!("{width} columns; Excel allows {MAX_COLUMNS}")));
        }
        let (header, body) = sheet.rows.split_first().map_or((&[][..], &[][..]), |(h, b)| (h.as_slice(), b));
        // More rows than Excel allows continue in another sheet, under the same header.
        let mut parts: Vec<&[Vec<Cell>]> = body.chunks(MAX_ROWS - 1).collect();
        if parts.is_empty() {
            parts.push(&[]);
        }
        for part in parts {
            let large = part.len() * width > LARGE;
            let page = if large { book.add_worksheet_with_low_memory().map_err(failed)? } else { book.add_worksheet() };
            page.set_name(sheet_name(&sheet.name, &mut names)).map_err(failed)?;
            layout(page, header, part)?;
            write_row(page, 0, header, &mut formats, Paint::Header)?;
            for (i, row) in part.iter().enumerate() {
                if i % 500 == 0 {
                    span.ctx.check()?;
                    span.progress(0.9 * (done + i) as f32 / total as f32, "converting");
                }
                write_row(page, i as u32 + 1, row, &mut formats, Paint::Plain)?;
            }
            done += part.len();
        }
    }
    span.ctx.check()?;
    span.progress(0.95, "writing");
    book.save(out).map_err(failed)
}

pub fn failed(e: XlsxError) -> ConvertError {
    match e {
        XlsxError::IoError(e) => ConvertError::Io(e),
        e => ConvertError::Failed(e.to_string()),
    }
}

fn layout(page: &mut Worksheet, header: &[Cell], rows: &[Vec<Cell>]) -> Result<()> {
    let first = rows.iter().take(1000).map(Vec::as_slice);
    for (i, width) in column_widths(std::iter::once(header).chain(first)).into_iter().enumerate() {
        page.set_column_width(i as u16, width).map_err(failed)?;
    }
    if !header.is_empty() {
        page.set_freeze_panes(1, 0).map_err(failed)?;
        if !rows.is_empty() {
            page.autofilter(0, 0, rows.len() as u32, header.len() as u16 - 1).map_err(failed)?;
        }
    }
    Ok(())
}

pub fn column_widths<'a>(rows: impl Iterator<Item = &'a [Cell]>) -> Vec<f64> {
    let mut widths: Vec<usize> = Vec::new();
    for row in rows {
        widths.resize(widths.len().max(row.len()), 0);
        for (cell, width) in row.iter().zip(&mut widths) {
            let longest_line = cell.text().lines().map(|l| l.chars().count()).max().unwrap_or(0);
            // Room for the currency and the thousands.
            let longest_line = longest_line + if matches!(cell, Cell::Formatted(..)) { 4 } else { 0 };
            *width = (*width).max(longest_line);
        }
    }
    widths.into_iter().map(|width| (width + 3).clamp(9, 60) as f64).collect()
}

fn write_row(page: &mut Worksheet, row: u32, cells: &[Cell], formats: &mut Formats, paint: Paint) -> Result<()> {
    for (i, cell) in cells.iter().enumerate() {
        write_cell(page, row, i as u16, cell, formats, paint)?;
    }
    Ok(())
}

pub fn write_cell(
    page: &mut Worksheet,
    row: u32,
    column: u16,
    cell: &Cell,
    formats: &mut Formats,
    paint: Paint,
) -> Result<()> {
    let (cell, own) = match cell {
        Cell::Formatted(cell, own) => (&**cell, Some(own)),
        cell => (cell, None),
    };
    let text_format = |formats: &mut Formats| formats.get(paint, Shown::General, None).clone();
    let shown = |default| own.map_or(default, |f| Shown::Own(Arc::as_ptr(f)));
    let result = match cell {
        Cell::Empty if paint == Paint::Plain => return Ok(()),
        Cell::Empty => page.write_blank(row, column, &text_format(formats)),
        cell if paint == Paint::Header => {
            let text = checked(cell.text().into_owned(), row, column)?;
            page.write_string_with_format(row, column, text, &text_format(formats))
        }
        Cell::Number(n) if n.abs() <= MAX_EXACT || n.fract() != 0.0 || n.abs() >= 1e21 => {
            match (paint, shown(Shown::General)) {
                (Paint::Plain, Shown::General) => page.write_number(row, column, *n),
                (_, shown) => page.write_number_with_format(row, column, *n, formats.get(paint, shown, own)),
            }
        }
        Cell::Bool(b) if paint == Paint::Plain => page.write_boolean(row, column, *b),
        Cell::Bool(b) => page.write_boolean_with_format(row, column, *b, &text_format(formats)),
        Cell::Date(text) if ExcelDateTime::parse_from_str(text).is_ok() => {
            let date = ExcelDateTime::parse_from_str(text).map_err(failed)?;
            let default = match (text.contains('-'), text.contains('T')) {
                (true, true) => Shown::DateTime,
                (true, false) => Shown::Date,
                _ => Shown::Time,
            };
            page.write_datetime_with_format(row, column, &date, formats.get(paint, shown(default), own))
        }
        // Always as a string: "=cmd" from a CSV must never become a formula. Also dates before 1900
        // or negative, which Excel cannot hold.
        cell => {
            let text = checked(cell.text().into_owned(), row, column)?;
            if paint == Paint::Plain {
                page.write_string(row, column, text)
            } else {
                page.write_string_with_format(row, column, text, &text_format(formats))
            }
        }
    };
    result.map(drop).map_err(failed)
}

fn checked(text: String, row: u32, column: u16) -> Result<String> {
    let size = text.encode_utf16().count();
    if size > MAX_CHARS {
        let cell = rust_xlsxwriter::utility::row_col_to_cell(row, column);
        return Err(ConvertError::Unsupported(format!(
            "{cell} has {size} characters; Excel allows {MAX_CHARS} per cell"
        )));
    }
    Ok(text)
}

/// Excel's rules: 31 characters, a few forbidden ones, unique ignoring case.
pub fn sheet_name(name: &str, taken: &mut HashSet<String>) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r"[]:*?/\".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('\'');
    let base =
        if clean.is_empty() || clean.eq_ignore_ascii_case("history") { format!("{clean}_") } else { clean.into() };
    for n in 1.. {
        let suffix = if n == 1 { String::new() } else { format!(" ({n})") };
        let candidate = format!("{}{suffix}", cut(&base, MAX_NAME - suffix.len()));
        if taken.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

pub fn cut(text: &str, max_units: usize) -> &str {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max_units {
            return text[..i].trim_end_matches('\'');
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use byfiles_core::JobCtx;

    #[test]
    fn sheet_names_follow_excel() {
        let mut taken = HashSet::new();
        assert_eq!(sheet_name("Año 2024/25", &mut taken), "Año 2024_25");
        assert_eq!(sheet_name("año 2024/25", &mut taken), "año 2024_25 (2)");
        assert_eq!(sheet_name("", &mut taken), "_");
        let long = "x".repeat(50);
        assert_eq!(sheet_name(&long, &mut taken).len(), 31);
        assert_eq!(sheet_name(&long, &mut taken), format!("{} (2)", "x".repeat(27)));
    }

    #[test]
    fn rows_past_the_limit_continue_in_another_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("a.xlsx");
        let mut rows = vec![vec![Cell::Text("n".into())]];
        rows.extend((0..MAX_ROWS).map(|i| vec![Cell::Number(i as f64)]));
        write(&out, dir.path(), &[Sheet { name: "datos".into(), rows }], Span::new(&JobCtx::silent(), 0.0, 1.0))
            .unwrap();
        let sheets = super::super::workbook::read(&out, "xlsx", &JobCtx::silent()).unwrap();
        assert_eq!(
            sheets.iter().map(|s| (s.name.as_str(), s.rows.len())).collect::<Vec<_>>(),
            [("datos", MAX_ROWS), ("datos (2)", 2)]
        );
        assert_eq!(sheets[1].rows[0], sheets[0].rows[0]);
        assert_eq!(sheets[1].rows[1], [Cell::Number(MAX_ROWS as f64 - 1.0)]);
    }
}
