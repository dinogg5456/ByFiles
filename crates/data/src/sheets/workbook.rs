use super::Span;
use super::table::{Cell, NumFormat, Sheet};
use byfiles_core::{ConvertError, JobCtx, Result};
use calamine::{Data, ExcelDateTime, Ods, OdsError, Reader, SheetType, Xls, XlsError, Xlsx, XlsxError};
use std::fmt::Display;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;
use std::sync::Arc;

/// An .xlsx or .ods is a zip; this much XML inside means a bomb, or a file that would not fit in
/// memory anyway.
const MAX_UNPACKED: u64 = 4 << 30;

/// Zero-based place of the first cell that has something.
#[derive(Default)]
pub struct Placed {
    pub sheet: Sheet,
    pub first_row: u32,
    pub first_column: u32,
}

pub fn read(input: &Path, format: &str, ctx: &JobCtx) -> Result<Vec<Sheet>> {
    let sheets = read_placed(input, format, false, Span::new(ctx, 0.0, 0.5))?;
    Ok(sheets.into_iter().map(|p| p.sheet).collect())
}

/// `formats` keeps the number formats, which only .xlsx files give.
pub fn read_placed(input: &Path, format: &str, formats: bool, span: Span) -> Result<Vec<Placed>> {
    let mut file = BufReader::new(File::open(input)?);
    if format != "xls" {
        check_container(&mut file)?;
        file.rewind()?;
    }
    match format {
        "xlsx" => {
            let book = Xlsx::new(file).map_err(|e| match e {
                XlsxError::Password => ConvertError::Password,
                e => damaged(e),
            })?;
            if formats { read_sheets(book, span, formatted) } else { read_sheets(book, span, values) }
        }
        "xls" => {
            let book = Xls::new(file).map_err(|e| match e {
                XlsError::Password => ConvertError::Password,
                e => damaged(e),
            })?;
            read_sheets(book, span, values)
        }
        _ => {
            let book = Ods::new(file).map_err(|e| match e {
                OdsError::Password => ConvertError::Password,
                e => damaged(e),
            })?;
            read_sheets(book, span, values)
        }
    }
}

fn damaged(e: impl Display) -> ConvertError {
    ConvertError::InvalidInput(e.to_string())
}

fn check_container(file: &mut (impl Read + Seek)) -> Result<()> {
    // Not a zip: the reader gives a better error, or recognises an encrypted workbook.
    let Ok(archive) = zip::ZipArchive::new(file) else { return Ok(()) };
    let sizes = (0..archive.len()).filter_map(|i| archive.by_index_data(i).ok().map(|e| e.size()));
    if sizes.fold(0u64, u64::saturating_add) > MAX_UNPACKED {
        return Err(ConvertError::InvalidInput("the workbook expands to a suspicious size".into()));
    }
    Ok(())
}

fn read_sheets<R: Read + Seek, B: Reader<R>>(
    mut book: B,
    span: Span,
    read: impl Fn(&mut B, &str, &JobCtx) -> Result<Placed>,
) -> Result<Vec<Placed>> {
    let names: Vec<String> = book
        .sheets_metadata()
        .iter()
        .filter(|s| matches!(s.typ, SheetType::WorkSheet))
        .map(|s| s.name.clone())
        .collect();
    let mut sheets = Vec::new();
    for (i, name) in names.iter().enumerate() {
        span.ctx.check()?;
        span.progress(i as f32 / names.len() as f32, "reading");
        let mut placed = read(&mut book, name, span.ctx)?;
        placed.sheet.name = name.clone();
        sheets.push(placed);
    }
    // New workbooks often carry blank sheets, which would only make empty files.
    if sheets.iter().any(|s| !s.sheet.rows.is_empty()) {
        sheets.retain(|s| !s.sheet.rows.is_empty());
    } else {
        sheets.truncate(1);
    }
    if sheets.is_empty() {
        return Err(ConvertError::InvalidInput("the workbook has no sheets with cells".into()));
    }
    Ok(sheets)
}

fn values<R: Read + Seek, B: Reader<R>>(book: &mut B, name: &str, _: &JobCtx) -> Result<Placed>
where
    B::Error: Display,
{
    let range = book.worksheet_range(name).map_err(damaged)?;
    let rows = range.rows().map(|row| trim(row.iter().map(cell).collect())).collect();
    let (first_row, first_column) = range.start().unwrap_or_default();
    Ok(Placed { sheet: Sheet { name: String::new(), rows }, first_row, first_column })
}

fn formatted<R: Read + Seek>(book: &mut Xlsx<R>, name: &str, ctx: &JobCtx) -> Result<Placed> {
    let mut reader = book.worksheet_cells_reader(name).map_err(damaged)?;
    let formats: Vec<Option<Arc<NumFormat>>> = reader.styles().iter().map(number_format).collect();
    let mut cells = Vec::new();
    while let Some((found, style)) = reader.next_cell_with_style_id().map_err(damaged)? {
        if cells.len() % 50_000 == 0 {
            ctx.check()?;
        }
        let value = cell(&Data::from(found.get_value().clone()));
        let value = match (value, formats.get(style).cloned().flatten()) {
            (Cell::Empty, _) => continue,
            (value @ (Cell::Number(_) | Cell::Date(_)), Some(format)) => Cell::Formatted(Box::new(value), format),
            (value, _) => value,
        };
        cells.push((found.get_position(), value));
    }
    let bounds = |f: fn(&(u32, u32)) -> u32| {
        let all = || cells.iter().map(|(position, _)| f(position));
        all().min().zip(all().max())
    };
    let (Some((first_row, last_row)), Some((first_column, _))) = (bounds(|p| p.0), bounds(|p| p.1)) else {
        return Ok(Placed::default());
    };
    let mut rows = vec![Vec::new(); (last_row - first_row) as usize + 1];
    let mut room = calamine::MAX_CELLS;
    for ((row, column), value) in cells {
        let row: &mut Vec<Cell> = &mut rows[(row - first_row) as usize];
        let column = (column - first_column) as usize;
        if column >= row.len() {
            room = room
                .checked_sub(column + 1 - row.len())
                .ok_or_else(|| ConvertError::InvalidInput("the sheet has too many cells".into()))?;
            row.resize(column + 1, Cell::Empty);
        }
        row[column] = value;
    }
    Ok(Placed { sheet: Sheet { name: String::new(), rows }, first_row, first_column })
}

fn number_format(style: &calamine::Style) -> Option<Arc<NumFormat>> {
    let format = style.number_format.as_ref().filter(|f| !f.format_code.eq_ignore_ascii_case("general"))?;
    let builtin = format.format_id.filter(|id| matches!(id, 14..=22 | 45..=47)).map(|id| id as u8);
    Some(Arc::new(NumFormat { code: format.format_code.clone(), builtin }))
}

fn trim(mut row: Vec<Cell>) -> Vec<Cell> {
    while row.last().is_some_and(Cell::is_empty) {
        row.pop();
    }
    row
}

fn cell(data: &Data) -> Cell {
    match data {
        Data::Empty => Cell::Empty,
        Data::String(s) if s.is_empty() => Cell::Empty,
        Data::String(s) => Cell::Text(s.clone()),
        Data::Int(n) => Cell::Number(*n as f64),
        Data::Float(n) if n.is_finite() => Cell::Number(*n),
        Data::Float(n) => Cell::Text(n.to_string()),
        Data::Bool(b) => Cell::Bool(*b),
        Data::DateTime(t) => Cell::Date(iso(t)),
        Data::DateTimeIso(s) => Cell::Date(s.strip_suffix("T00:00:00").unwrap_or(s).to_string()),
        Data::DurationIso(s) => Cell::Date(duration(s).unwrap_or_else(|| s.clone())),
        Data::Error(e) => Cell::Text(e.to_string()),
    }
}

fn iso(t: &ExcelDateTime) -> String {
    let serial = t.as_f64();
    // Below one there is no date: Excel uses it for a time of day.
    if t.is_duration() || (0.0..1.0).contains(&serial) {
        let seconds = (serial.abs() * 86_400.0).round() as u64;
        let sign = if serial < 0.0 { "-" } else { "" };
        return format!("{sign}{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60);
    }
    // Rounding to seconds first avoids 09:59:59.999 for a cell that shows 10:00.
    let rounded = (serial * 86_400.0).round() / 86_400.0 + 1e-9;
    let exact = ExcelDateTime::new(rounded, calamine::ExcelDateTimeType::DateTime, is_1904(t));
    let (year, month, day, hour, minute, second, _) = exact.to_ymd_hms_milli();
    let date = format!("{year:04}-{month:02}-{day:02}");
    if (hour, minute, second) == (0, 0, 0) { date } else { format!("{date}T{hour:02}:{minute:02}:{second:02}") }
}

/// The epoch is private in the library, but the two give different years for the same number.
fn is_1904(t: &ExcelDateTime) -> bool {
    let plain = ExcelDateTime::new(t.as_f64(), calamine::ExcelDateTimeType::DateTime, false);
    plain.to_ymd_hms_milli() != t.to_ymd_hms_milli()
}

/// OpenDocument times such as "PT26H30M05S" -> "26:30:05".
fn duration(text: &str) -> Option<String> {
    let (sign, body) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let (mut total, mut number) = (0.0f64, String::new());
    for c in body.strip_prefix("PT")?.chars() {
        let unit = match c {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            _ => {
                number.push(if c == ',' { '.' } else { c });
                continue;
            }
        };
        total += number.parse::<f64>().ok()? * unit;
        number.clear();
    }
    let seconds = total.round() as u64;
    Some(format!("{sign}{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::ExcelDateTimeType::{DateTime, TimeDelta};

    #[test]
    fn dates_are_iso() {
        let date = |v, kind, old| iso(&ExcelDateTime::new(v, kind, old));
        assert_eq!(date(45943.0, DateTime, false), "2025-10-13");
        assert_eq!(date(45943.4375, DateTime, false), "2025-10-13T10:30:00");
        assert_eq!(date(45943.0 + 10.0 / 24.0 - 1e-9, DateTime, false), "2025-10-13T10:00:00");
        assert_eq!(date(0.4375, DateTime, false), "10:30:00");
        assert_eq!(date(1.5, TimeDelta, false), "36:00:00");
        assert_eq!(date(1.0, DateTime, true), "1904-01-02");
        assert_eq!(duration("PT26H30M05S").unwrap(), "26:30:05");
        assert_eq!(duration("nada"), None);
    }
}
