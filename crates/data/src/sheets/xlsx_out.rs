use super::table::{Cell, MAX_EXACT, Sheet};
use byfiles_core::{ConvertError, JobCtx, Result};
use rust_xlsxwriter::{Color, ExcelDateTime, Format, FormatBorder, Workbook, Worksheet, XlsxError};
use std::collections::HashSet;
use std::path::Path;

const MAX_ROWS: usize = 1_048_576;
const MAX_COLUMNS: usize = 16_384;
const MAX_CHARS: usize = 32_767;
const MAX_NAME: usize = 31;
/// From here rows go to a temporary file instead of staying in memory.
const LARGE: usize = 500_000;

struct Formats {
    header: Format,
    date: Format,
    datetime: Format,
    time: Format,
}

pub fn write(out: &Path, temp: &Path, sheets: Vec<Sheet>, ctx: &JobCtx) -> Result<()> {
    let mut book = Workbook::new();
    book.set_tempdir(temp).map_err(failed)?;
    let formats = Formats {
        header: Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x1F4E78))
            .set_border_bottom(FormatBorder::Thin),
        date: Format::new().set_num_format("yyyy-mm-dd"),
        datetime: Format::new().set_num_format("yyyy-mm-dd hh:mm:ss"),
        time: Format::new().set_num_format("[h]:mm:ss"),
    };
    let total: usize = sheets.iter().map(|s| s.rows.len()).sum::<usize>().max(1);
    let mut done = 0;
    let mut names = HashSet::new();
    for sheet in &sheets {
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
            write_row(page, 0, header, &formats, true)?;
            for (i, row) in part.iter().enumerate() {
                if i % 500 == 0 {
                    ctx.check()?;
                    ctx.progress(0.5 + 0.35 * (done + i) as f32 / total as f32, "converting");
                }
                write_row(page, i as u32 + 1, row, &formats, false)?;
            }
            done += part.len();
        }
    }
    ctx.check()?;
    ctx.progress(0.88, "writing");
    book.save(out).map_err(failed)
}

fn failed(e: XlsxError) -> ConvertError {
    match e {
        XlsxError::IoError(e) => ConvertError::Io(e),
        e => ConvertError::Failed(e.to_string()),
    }
}

fn layout(page: &mut Worksheet, header: &[Cell], rows: &[Vec<Cell>]) -> Result<()> {
    let mut widths: Vec<usize> = Vec::new();
    for row in std::iter::once(header).chain(rows.iter().take(1000).map(Vec::as_slice)) {
        widths.resize(widths.len().max(row.len()), 0);
        for (cell, width) in row.iter().zip(&mut widths) {
            let longest_line = cell.text().lines().map(|l| l.chars().count()).max().unwrap_or(0);
            *width = (*width).max(longest_line);
        }
    }
    for (i, width) in widths.into_iter().enumerate() {
        page.set_column_width(i as u16, (width + 2).clamp(9, 60) as f64).map_err(failed)?;
    }
    if !header.is_empty() {
        page.set_freeze_panes(1, 0).map_err(failed)?;
    }
    Ok(())
}

fn write_row(page: &mut Worksheet, row: u32, cells: &[Cell], formats: &Formats, header: bool) -> Result<()> {
    for (i, cell) in cells.iter().enumerate() {
        let column = i as u16;
        let result = match cell {
            Cell::Empty if header => page.write_string_with_format(row, column, "", &formats.header),
            Cell::Empty => continue,
            cell if header => {
                let text = checked(cell.text().into_owned(), row, column)?;
                page.write_string_with_format(row, column, text, &formats.header)
            }
            // Always as a string: "=cmd" from a CSV must never become a formula.
            Cell::Text(text) => page.write_string(row, column, checked(text.clone(), row, column)?),
            Cell::Number(n) if n.abs() <= MAX_EXACT || n.fract() != 0.0 || n.abs() >= 1e21 => {
                page.write_number(row, column, *n)
            }
            Cell::Number(_) => page.write_string(row, column, cell.text().into_owned()),
            Cell::Bool(b) => page.write_boolean(row, column, *b),
            Cell::Date(text) => write_date(page, row, column, text, formats),
        };
        result.map_err(failed)?;
    }
    Ok(())
}

fn write_date<'a>(
    page: &'a mut Worksheet,
    row: u32,
    column: u16,
    text: &str,
    formats: &Formats,
) -> std::result::Result<&'a mut Worksheet, XlsxError> {
    let format = match (text.contains('-'), text.contains('T')) {
        (true, true) => &formats.datetime,
        (true, false) => &formats.date,
        _ => &formats.time,
    };
    match ExcelDateTime::parse_from_str(text) {
        Ok(date) => page.write_datetime_with_format(row, column, &date, format),
        // Before 1900 or negative, which Excel cannot hold as a date.
        Err(_) => page.write_string(row, column, text),
    }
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
fn sheet_name(name: &str, taken: &mut HashSet<String>) -> String {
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

fn cut(text: &str, max_units: usize) -> &str {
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
        write(&out, dir.path(), vec![Sheet { name: "datos".into(), rows }], &JobCtx::silent()).unwrap();
        let sheets = super::super::workbook::read(&out, "xlsx", &JobCtx::silent()).unwrap();
        assert_eq!(
            sheets.iter().map(|s| (s.name.as_str(), s.rows.len())).collect::<Vec<_>>(),
            [("datos", MAX_ROWS), ("datos (2)", 2)]
        );
        assert_eq!(sheets[1].rows[0], sheets[0].rows[0]);
        assert_eq!(sheets[1].rows[1], [Cell::Number(MAX_ROWS as f64 - 1.0)]);
    }
}
