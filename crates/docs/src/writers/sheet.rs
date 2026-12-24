//! Tables found in a PDF, as a workbook or as CSV.
use crate::pdf::flow::PdfContent;
use crate::pdf::layout::Flow;
use crate::util::failed;
use byfiles_core::{ConvertError, Result};
use rust_xlsxwriter::{Format, FormatAlign, Workbook};
use std::path::Path;

struct Row {
    cells: Vec<String>,
    table: bool,
}

fn rows_of(flow: &[Flow]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for f in flow {
        match f {
            Flow::Table(g) => {
                if !out.is_empty() {
                    out.push(Row { cells: Vec::new(), table: false });
                }
                out.extend(g.matrix().into_iter().map(|cells| Row { cells, table: true }));
                out.push(Row { cells: Vec::new(), table: false });
            }
            Flow::Para { lines, .. } => {
                out.extend(lines.iter().map(|l| Row { cells: vec![l.text()], table: false }));
            }
            Flow::Picture(_) => {}
        }
    }
    while out.last().is_some_and(|r| r.cells.is_empty()) {
        out.pop();
    }
    out
}

/// One sheet per page.
pub fn write_xlsx(content: &PdfContent, path: &Path) -> Result<()> {
    let mut book = Workbook::new();
    let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);
    let pages: Vec<(usize, Vec<Row>)> = content.pages.iter().map(|p| (p.number, rows_of(&p.flow))).collect();
    let texts = || pages.iter().flat_map(|p| &p.1).filter(|r| r.table).flat_map(|r| &r.cells);
    let comma = decimal_comma(texts());
    for (number, rows) in &pages {
        let sheet = book.add_worksheet();
        sheet.set_name(format!("{number}")).map_err(failed)?;
        let mut widths: Vec<usize> = Vec::new();
        for (r, row) in rows.iter().enumerate().take(1_048_576) {
            for (c, text) in row.cells.iter().enumerate().take(16_384) {
                if text.is_empty() {
                    continue;
                }
                let (r32, c16) = (r as u32, c as u16);
                if row.table {
                    if widths.len() <= c {
                        widths.resize(c + 1, 0);
                    }
                    widths[c] = widths[c].max(text.lines().map(|l| l.chars().count()).max().unwrap_or(0));
                }
                match number_of(text, comma).filter(|_| row.table) {
                    Some((v, decimals, percent)) => {
                        let mut code =
                            String::from(if text.contains(['.', ',']) && v.abs() >= 1000.0 { "#,##0" } else { "0" });
                        if decimals > 0 {
                            code.push('.');
                            code.push_str(&"0".repeat(decimals));
                        }
                        if percent {
                            code.push('%');
                        }
                        let f = Format::new().set_num_format(code).set_align(FormatAlign::Top);
                        sheet.write_number_with_format(r32, c16, v, &f).map_err(failed)?;
                    }
                    None => {
                        let text: String = text.chars().take(32_767).collect();
                        if text.contains('\n') {
                            sheet.write_string_with_format(r32, c16, text, &wrap).map_err(failed)?;
                        } else {
                            sheet.write_string(r32, c16, text).map_err(failed)?;
                        }
                    }
                }
            }
        }
        for (c, w) in widths.iter().enumerate() {
            sheet.set_column_width(c as u16, (*w as f64 + 2.0).clamp(8.0, 60.0)).map_err(failed)?;
        }
    }
    book.save(path).map_err(failed)
}

/// Every table; or every line when there are no tables.
pub fn csv(content: &PdfContent, delimiter: Option<&str>) -> Result<String> {
    let sep = match delimiter.unwrap_or(",") {
        "\\t" => '\t',
        d if d.chars().count() == 1 && !d.contains(['"', '\n', '\r']) => d.chars().next().unwrap_or(','),
        d => return Err(ConvertError::InvalidOption(format!("CSV delimiter \"{d}\""))),
    };
    let rows: Vec<Row> = content.pages.iter().flat_map(|p| rows_of(&p.flow)).collect();
    let tables = rows.iter().any(|r| r.table);
    // The mark lets Excel read the accents.
    let mut out = String::from("\u{feff}");
    for r in rows.iter().filter(|r| !r.cells.is_empty() && (r.table || !tables)) {
        let cells: Vec<String> =
            r.cells
                .iter()
                .map(|c| {
                    if c.contains([sep, '"', '\n', '\r']) {
                        format!("\"{}\"", c.replace('"', "\"\""))
                    } else {
                        c.clone()
                    }
                })
                .collect();
        out.push_str(&cells.join(&sep.to_string()));
        out.push_str("\r\n");
    }
    Ok(out)
}

/// Whether the document writes 1.234,56. `None` when nothing settles it.
fn decimal_comma<'a>(texts: impl Iterator<Item = &'a String>) -> Option<bool> {
    let (mut comma, mut point) = (0, 0);
    for t in texts {
        let t: String = t.chars().filter(|c| c.is_ascii_digit() || ",.".contains(*c)).collect();
        let Some(at) = t.rfind([',', '.']) else { continue };
        let is_comma = t.as_bytes()[at] == b',';
        let both = t.contains(',') && t.contains('.');
        let same = t.bytes().filter(|b| *b == t.as_bytes()[at]).count();
        let tail = t.len() - at - 1;
        if both || (same == 1 && tail != 3) {
            if is_comma { comma += 1 } else { point += 1 }
        } else if same > 1 {
            // Repeated: it separates thousands.
            if is_comma { point += 1 } else { comma += 1 }
        }
    }
    (comma != point).then_some(comma > point)
}

/// Value, decimals and whether it is a percentage. Only when the reading is certain: codes with
/// leading zeros, long identifiers and ambiguous "1.234" stay as text.
fn number_of(text: &str, comma: Option<bool>) -> Option<(f64, usize, bool)> {
    let t = text.trim();
    let (t, percent) = t.strip_suffix('%').map_or((t, false), |t| (t.trim_end(), true));
    let (t, negative) = match t.strip_prefix(['-', '−']) {
        Some(t) => (t, true),
        None => (t, false),
    };
    if t.is_empty()
        || !t.starts_with(|c: char| c.is_ascii_digit())
        || !t.chars().all(|c| c.is_ascii_digit() || ",.".contains(c))
    {
        return None;
    }
    let digits = t.bytes().filter(u8::is_ascii_digit).count();
    if digits > 15 || (t.len() > 1 && t.starts_with('0') && !t[1..].starts_with([',', '.'])) {
        return None;
    }
    let (dec, thousands) =
        if t.contains([',', '.']) { if comma? { (',', '.') } else { ('.', ',') } } else { ('.', ',') };
    let (int, frac) = t.split_once(dec).unwrap_or((t, ""));
    if frac.contains([',', '.']) {
        return None;
    }
    let groups: Vec<&str> = int.split(thousands).collect();
    if groups.len() > 1 && (groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3)) {
        return None;
    }
    let v: f64 = format!("{}.{}", groups.concat(), if frac.is_empty() { "0" } else { frac }).parse().ok()?;
    let v = if percent { v / 100.0 } else { v };
    Some((if negative { -v } else { v }, frac.len(), percent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(number_of("1.234,56", Some(true)), Some((1234.56, 2, false)));
        assert_eq!(number_of("1,234.5", Some(false)), Some((1234.5, 1, false)));
        assert_eq!(number_of("-12", None), Some((-12.0, 0, false)));
        assert_eq!(number_of("007", None), None);
        assert_eq!(number_of("1.234", None), None);
        assert_eq!(number_of("1.23.4", Some(true)), None);
        assert_eq!(number_of("12/3", None), None);
        let spanish = ["1.234,50".to_string(), "3".into()];
        assert_eq!(decimal_comma(spanish.iter()), Some(true));
    }
}
