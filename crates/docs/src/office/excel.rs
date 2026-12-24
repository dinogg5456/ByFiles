use super::com::{Arg, ComResult, Obj};
use super::word::{NO_PASSWORD, text};
use crate::util::{decode_text, failed, read_file};
use byfiles_core::{ConvertError, Result};
use std::path::Path;

pub fn convert(excel: &Obj, input: &Path, output: &Path, to: &str, password: Option<&str>) -> Result<()> {
    let format = match to {
        "pdf" => 0,
        "xlsx" => 51,
        "xls" => 56,
        "ods" => 60,
        _ => return Err(ConvertError::Unsupported(to.into())),
    };
    let book = open(excel, input, password).map_err(|e| ConvertError::InvalidInput(e.to_string()))?;
    let path = text(output);
    let result = if to == "pdf" {
        book.call_named(
            "ExportAsFixedFormat",
            &[("Type", Arg::I(0)), ("Filename", Arg::S(&path)), ("OpenAfterPublish", Arg::B(false))],
        )
    } else {
        let _ = book.put("CheckCompatibility", Arg::B(false));
        book.call_named(
            "SaveAs",
            &[("Filename", Arg::S(&path)), ("FileFormat", Arg::I(format)), ("AddToMru", Arg::B(false))],
        )
    };
    let _ = book.call("Close", &[Arg::B(false)]);
    result.map(|_| ()).map_err(failed)
}

fn open(excel: &Obj, input: &Path, password: Option<&str>) -> ComResult<Obj> {
    let path = text(input);
    let password = password.filter(|p| !p.is_empty()).unwrap_or(NO_PASSWORD);
    let book = excel.get("Workbooks")?.call_named(
        "Open",
        &[
            ("Filename", Arg::S(&path)),
            ("UpdateLinks", Arg::I(0)),
            ("ReadOnly", Arg::B(true)),
            ("Password", Arg::S(password)),
            ("WriteResPassword", Arg::S(password)),
            ("IgnoreReadOnlyRecommended", Arg::B(true)),
            ("Notify", Arg::B(false)),
            ("AddToMru", Arg::B(false)),
        ],
    )?;
    book.ok_or_else(|| super::com::ComError { code: 0, text: "Excel did not open the workbook".into() })
}

/// CSV goes through a workbook made here: Excel would guess encoding and separator from the
/// regional settings, and would run formulas found in it.
pub fn csv_to_xlsx(input: &Path, delimiter: Option<&str>, output: &Path) -> Result<()> {
    let text = decode_text(&read_file(input)?, None);
    let sep = match delimiter {
        Some("\\t") => '\t',
        Some(d) if d.chars().count() == 1 => d.chars().next().unwrap_or(','),
        Some(d) => return Err(ConvertError::InvalidOption(format!("CSV delimiter \"{d}\""))),
        None => sniff(&text),
    };
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    let mut widths: Vec<usize> = Vec::new();
    for (r, row) in parse(&text, sep).iter().enumerate().take(1_048_576) {
        for (c, cell) in row.iter().enumerate().take(16_384) {
            if widths.len() <= c {
                widths.push(0);
            }
            widths[c] = widths[c].max(cell.chars().count());
            let cell: String = cell.chars().take(32_767).collect();
            sheet.write_string(r as u32, c as u16, cell).map_err(failed)?;
        }
    }
    for (c, w) in widths.iter().enumerate() {
        sheet.set_column_width(c as u16, (*w as f64 + 1.5).clamp(6.0, 60.0)).map_err(failed)?;
    }
    if widths.iter().sum::<usize>() > 90 {
        sheet.set_landscape();
    }
    sheet.set_paper_size(9);
    sheet.set_print_fit_to_pages(1, 0);
    book.save(output).map_err(failed)
}

fn sniff(text: &str) -> char {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(20).collect();
    let score = |s: char| {
        let n: Vec<usize> = lines.iter().map(|l| l.matches(s).count()).collect();
        // The same count on every line beats many here and none there.
        let min = n.iter().min().copied().unwrap_or(0);
        (min, n.iter().sum::<usize>())
    };
    [',', ';', '\t', '|'].into_iter().rev().max_by_key(|s| score(*s)).unwrap_or(',')
}

fn parse(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("never empty");
        let cell = row.last_mut().expect("never empty");
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(String::new());
        } else if c == '\n' {
            rows.push(vec![String::new()]);
        } else if c != '\r' {
            cell.push(c);
        }
    }
    if rows.last().is_some_and(|r| r.len() == 1 && r[0].is_empty()) {
        rows.pop();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv() {
        let text = "a;b\n\"x;1\"\"\ny\";2,5\n";
        assert_eq!(sniff(text), ';');
        assert_eq!(parse(text, ';'), [vec!["a", "b"], vec!["x;1\"\ny", "2,5"]]);
    }
}
