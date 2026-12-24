use super::show;
use crate::sheets::table::{Cell, Sheet};
use crate::sheets::workbook::{self, Placed};
use crate::sheets::{Span, csv_io, infer, read_bytes, text};
use byfiles_core::{ConvertError, OutputPlan, Result, detect_format};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Row {
    /// As Excel numbers it.
    pub number: u32,
    pub cells: Vec<Cell>,
}

/// A sheet without its blank rows.
#[derive(Default)]
pub struct Table {
    pub name: String,
    /// As in the file; it may have blanks and repeated names.
    pub header: Vec<Cell>,
    /// Unique and never blank.
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

pub struct Loaded {
    pub sheets: Vec<Placed>,
    /// Row numbers and delimiter of a CSV.
    csv: Option<(Vec<u32>, u8)>,
}

/// `typed` finds the numbers and dates of a CSV; without it every text stays as it is in the file.
pub fn load(path: &Path, typed: bool, span: Span) -> Result<Loaded> {
    span.ctx.check()?;
    span.progress(0.0, "reading");
    let format = detect_format(path).map_or("", |f| f.id);
    if !super::TABLE_FORMATS.contains(&format) {
        return Err(ConvertError::Unsupported(format!("{} is not a spreadsheet", path.display())));
    }
    if format != "csv" {
        return Ok(Loaded { sheets: workbook::read_placed(path, format, true, span)?, csv: None });
    }
    let text = text::decode(&read_bytes(path)?);
    let mut raw = csv_io::parse(&text, csv_io::delimiter_from_extension(path), span)?;
    if typed {
        infer::infer_shown(&mut raw.rows, raw.delimiter != b',');
    }
    let sheet = Sheet { name: OutputPlan::stem(path), rows: raw.rows };
    Ok(Loaded { sheets: vec![Placed { sheet, ..Default::default() }], csv: Some((raw.numbers, raw.delimiter)) })
}

impl Loaded {
    pub fn delimiter(&self) -> Option<u8> {
        self.csv.as_ref().map(|c| c.1)
    }

    pub fn names(&self) -> Vec<&str> {
        self.sheets.iter().map(|p| p.sheet.name.as_str()).collect()
    }

    pub fn tables(self) -> Vec<Table> {
        let numbers = self.csv.map(|c| c.0);
        self.sheets.into_iter().map(|p| table(p, numbers.as_deref())).collect()
    }

    /// None means the first sheet.
    pub fn table(mut self, sheet: Option<&str>) -> Result<Table> {
        let index = match sheet {
            Some(wanted) => find(&self.names(), wanted)
                .ok_or_else(|| ConvertError::InvalidOption(format!("there is no sheet {wanted:?}")))?,
            None => 0,
        };
        let placed = self.sheets.swap_remove(index);
        Ok(table(placed, self.csv.as_ref().map(|c| c.0.as_slice())))
    }
}

/// The exact name first, then without case, accents or spaces around.
pub fn find(names: &[impl AsRef<str>], wanted: &str) -> Option<usize> {
    let exact = names.iter().position(|n| n.as_ref() == wanted);
    exact.or_else(|| names.iter().position(|n| fold(n.as_ref()) == fold(wanted)))
}

fn is_blank(cell: &Cell) -> bool {
    match cell.plain() {
        Cell::Empty => true,
        Cell::Text(text) => text.trim().is_empty(),
        _ => false,
    }
}

fn table(placed: Placed, numbers: Option<&[u32]>) -> Table {
    let Placed { sheet, first_row, first_column } = placed;
    let width = sheet.width();
    let number = |i: usize| numbers.map_or(first_row + i as u32 + 1, |n| n[i]);
    let mut rows = sheet.rows.into_iter().enumerate();
    // A CSV may start with a line of delimiters only.
    let Some((_, mut header)) = rows.find(|(_, r)| !r.iter().all(is_blank)) else {
        return Table { name: sheet.name, ..Default::default() };
    };
    let mut rows: Vec<Row> = rows
        .filter(|(_, cells)| !cells.iter().all(is_blank))
        .map(|(i, cells)| Row { number: number(i), cells })
        .collect();
    header.resize(width, Cell::Empty);
    let mut used: Vec<bool> = header.iter().map(|c| !is_blank(c)).collect();
    if used.contains(&false) {
        for row in &rows {
            row.cells.iter().zip(&mut used).for_each(|(cell, used)| *used |= !is_blank(cell));
        }
    }
    let letters: Vec<u32> = (0..width).filter(|i| used[*i]).map(|i| first_column + i as u32).collect();
    if used.contains(&false) {
        for cells in rows.iter_mut().map(|r| &mut r.cells).chain([&mut header]) {
            let mut keep = used.iter();
            cells.retain(|_| *keep.next().unwrap_or(&true));
        }
    }
    let mut taken = HashSet::new();
    let columns = header.iter().zip(letters).map(|(cell, letter)| {
        let name = show::value(cell).trim().to_string();
        let name = if name.is_empty() {
            format!("Columna {}", rust_xlsxwriter::utility::column_number_to_name(letter as u16))
        } else {
            name
        };
        unique(name, &mut taken)
    });
    Table { name: sheet.name, columns: columns.collect(), header, rows }
}

/// Adds " (2)" and so on to a name that is taken, ignoring case.
pub fn unique(name: String, taken: &mut HashSet<String>) -> String {
    let mut candidate = name.clone();
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{name} ({n})");
        n += 1;
    }
    candidate
}

impl Table {
    pub fn column(&self, wanted: &str) -> Option<usize> {
        find(&self.columns, wanted)
    }

    /// Identifies each column across files: the folded name and how many equal ones come before.
    pub fn keys(&self) -> Vec<(String, usize)> {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let names = self.header.iter().map(|c| fold(&show::value(c)));
        names
            .map(|name| {
                let n = seen.entry(name.clone()).or_default();
                *n += 1;
                (name, *n)
            })
            .collect()
    }
}

/// A name without case, accents or extra spaces.
pub fn fold(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for word in name.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().flat_map(char::to_lowercase).filter_map(without_accent));
    }
    out
}

fn without_accent(c: char) -> Option<char> {
    Some(match c {
        // Accents written as a separate character, and marks nobody sees.
        '\u{300}'..='\u{36f}' | '\u{200b}' | '\u{feff}' => return None,
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'į' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ś' | 'š' | 'ş' | 'ș' => 's',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    })
}
