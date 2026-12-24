use super::Span;
use super::infer;
use super::table::{Cell, Sheet};
use byfiles_core::{ConvertError, JobCtx, Result};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

const CANDIDATES: [u8; 4] = *b";,\t|";

pub fn parse_delimiter(option: &str) -> Result<u8> {
    match option {
        "\\t" | "tab" => Ok(b'\t'),
        _ => match option.as_bytes() {
            [b] if CANDIDATES.contains(b) => Ok(*b),
            _ => Err(ConvertError::InvalidOption(format!("csvDelimiter {option:?}"))),
        },
    }
}

pub fn delimiter_from_extension(input: &Path) -> Option<u8> {
    input.extension().is_some_and(|e| e.eq_ignore_ascii_case("tsv")).then_some(b'\t')
}

pub fn read(text: &str, name: &str, delimiter: Option<u8>, ctx: &JobCtx) -> Result<Sheet> {
    let mut raw = parse(text, delimiter, Span::new(ctx, 0.2, 0.45))?;
    infer::infer(&mut raw.rows, raw.delimiter != b',');
    Ok(Sheet { name: name.into(), rows: raw.rows })
}

/// The texts as they are in the file.
pub struct Raw {
    pub rows: Vec<Vec<Cell>>,
    /// Row that Excel gives to each one, from 1: it shows the blank lines that the parser skips.
    pub numbers: Vec<u32>,
    pub delimiter: u8,
}

pub fn parse(text: &str, delimiter: Option<u8>, span: Span) -> Result<Raw> {
    let (declared, text) = excel_directive(text);
    let delimiter = delimiter.or(declared).unwrap_or_else(|| detect(text));
    let (mut rows, mut numbers, mut blank) = (Vec::new(), Vec::new(), 0);
    for (i, record) in reader(text, delimiter).records().enumerate() {
        if i % 1000 == 0 {
            span.ctx.check()?;
        }
        let record = record.map_err(|e| ConvertError::InvalidInput(e.to_string()))?;
        let position = record.position().map_or(0, |p| p.byte() as usize);
        blank += blank_lines(text.as_bytes(), position);
        numbers.push(i as u32 + blank + 1);
        rows.push(record.iter().map(|f| if f.is_empty() { Cell::Empty } else { Cell::Text(f.into()) }).collect());
        if i % 10_000 == 0 {
            span.progress(position as f32 / text.len().max(1) as f32, "reading");
        }
    }
    Ok(Raw { rows, numbers, delimiter })
}

/// Line ends from `start` on, without the one that closes the previous record.
fn blank_lines(text: &[u8], start: usize) -> u32 {
    let closing = start > 0 && text[start - 1] == b'\r' && text.get(start) == Some(&b'\n');
    let mut rest = &text[start + closing as usize..];
    let mut count = 0;
    while let Some(next) = rest.strip_prefix(b"\r\n").or_else(|| rest.strip_prefix(b"\n")) {
        rest = next;
        count += 1;
    }
    count
}

fn reader(text: &str, delimiter: u8) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delimiter).from_reader(text.as_bytes())
}

/// Excel's own way to declare the delimiter: a first line such as "sep=;".
fn excel_directive(text: &str) -> (Option<u8>, &str) {
    let Some(rest) = text.strip_prefix("sep=") else { return (None, text) };
    let (line, body) = rest.split_once('\n').unwrap_or((rest, ""));
    match line.trim_end_matches('\r').as_bytes() {
        [b] if CANDIDATES.contains(b) => (Some(*b), body),
        _ => (None, text),
    }
}

/// The right delimiter splits most rows into the same number of fields, more than one.
fn detect(text: &str) -> u8 {
    let mut best = (0.0, b',');
    for candidate in CANDIDATES {
        let records = reader(text, candidate).into_records().take(100).map_while(|r| r.ok());
        let widths: Vec<usize> = records.map(|r| r.len()).collect();
        let Some(&first) = widths.iter().find(|w| **w > 1) else { continue };
        let common = widths.iter().copied().max_by_key(|w| widths.iter().filter(|x| *x == w).count()).unwrap_or(first);
        if common < 2 {
            continue;
        }
        let share = widths.iter().filter(|w| **w == common).count() as f64 / widths.len() as f64;
        // Consistency first; the number of columns only breaks ties.
        let score = share + common.min(100) as f64 / 1000.0;
        if score > best.0 {
            best = (score, candidate);
        }
    }
    best.1
}

/// UTF-8 with a byte order mark: without it Excel shows broken accents.
pub fn write(out: &Path, sheet: &Sheet, delimiter: u8, ctx: &JobCtx) -> Result<()> {
    let mut file = BufWriter::new(File::create(out)?);
    file.write_all(b"\xEF\xBB\xBF")?;
    let mut writer = csv::WriterBuilder::new().delimiter(delimiter).terminator(csv::Terminator::CRLF).from_writer(file);
    let width = sheet.width().max(1);
    let mut record = csv::StringRecord::new();
    for (i, row) in sheet.rows.iter().enumerate() {
        if i % 1000 == 0 {
            ctx.check()?;
        }
        record.clear();
        for column in 0..width {
            record.push_field(&row.get(column).map(Cell::text).unwrap_or_default());
        }
        writer.write_record(&record).map_err(|e| ConvertError::Failed(e.to_string()))?;
    }
    writer.into_inner().map_err(|e| ConvertError::Failed(e.to_string()))?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_delimiters() {
        assert_eq!(detect("a,b\n1,2\n"), b',');
        assert_eq!(detect("a;b\n1,5;2,5\n3,5;4,5\n"), b';');
        assert_eq!(detect("a\tb\nx, y\tz\n"), b'\t');
        assert_eq!(detect("a|b|c\n1|2|3\n"), b'|');
        assert_eq!(detect("name;note\n\"a;b\";\"x\ny\"\n"), b';');
        assert_eq!(detect("solo\nuna\n"), b',');
        assert_eq!(detect(""), b',');
        assert_eq!(excel_directive("sep=;\r\na;b"), (Some(b';'), "a;b"));
    }
}
