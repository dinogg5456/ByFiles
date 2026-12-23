use super::load::{Loaded, Table, unique};
use super::show;
use crate::sheets::Span;
use crate::sheets::table::{Cell, Sheet};
use crate::sheets::xlsx_out::{MAX_NAME, cut};
use byfiles_core::Result;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The header first, then the rows of every table.
#[derive(Default)]
pub struct Stack {
    places: HashMap<(String, usize), usize>,
    names: Vec<String>,
    taken: HashSet<String>,
    rows: Vec<Vec<Cell>>,
}

impl Stack {
    pub fn add(&mut self, table: Table, source: Option<&str>, span: Span) -> Result<()> {
        let keys = table.keys();
        let mut places = Vec::with_capacity(keys.len());
        for (key, name) in keys.iter().zip(&table.columns) {
            let place = *self.places.entry(key.clone()).or_insert_with(|| {
                self.names.push(unique(name.clone(), &mut self.taken));
                self.names.len() - 1
            });
            places.push(place);
        }
        let shift = source.is_some() as usize;
        let width = places.iter().max().map_or(0, |p| p + 1) + shift;
        for (i, row) in table.rows.into_iter().enumerate() {
            if i % 5000 == 0 {
                span.ctx.check()?;
            }
            // Tables pasted under each other bring their header along.
            let named = table.header.iter().filter(|c| !c.is_empty()).count();
            if named > 1 && same_as_header(&row.cells, &table.header) {
                continue;
            }
            let mut cells = vec![Cell::Empty; width];
            if let Some(source) = source {
                cells[0] = Cell::Text(source.into());
            }
            for (cell, place) in row.cells.into_iter().zip(&places) {
                cells[place + shift] = cell;
            }
            self.rows.push(cells);
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn into_sheet(mut self, name: String, source_column: bool) -> Sheet {
        let mut header: Vec<Cell> = Vec::new();
        if source_column {
            header.push(Cell::Text(unique("Archivo".into(), &mut self.taken)));
        }
        header.extend(self.names.into_iter().map(Cell::Text));
        self.rows.insert(0, header);
        Sheet { name, rows: self.rows }
    }
}

fn same_as_header(cells: &[Cell], header: &[Cell]) -> bool {
    let at = |i: usize| cells.get(i).unwrap_or(&Cell::Empty);
    cells.len() <= header.len() && (0..header.len()).all(|i| at(i).plain() == header[i].plain())
}

/// The name of each file, with its folder where two files have the same one.
pub fn sources(inputs: &[PathBuf]) -> Vec<String> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let repeated = |p: &PathBuf| inputs.iter().filter(|q| name(q).to_lowercase() == name(p).to_lowercase()).count() > 1;
    inputs
        .iter()
        .map(|p| match p.parent().and_then(|f| f.file_name()) {
            Some(folder) if repeated(p) => format!("{}\\{}", folder.to_string_lossy(), name(p)),
            _ => name(p),
        })
        .collect()
}

/// Sheets named after their file; the writer makes the names valid and unique.
pub fn tabs(stem: &str, loaded: Loaded, out: &mut Vec<Sheet>) {
    let sheets: Vec<Sheet> = loaded.sheets.into_iter().map(|p| p.sheet).filter(|s| !s.rows.is_empty()).collect();
    let several = sheets.len() > 1;
    for mut sheet in sheets {
        sheet.name = if several { tab_name(stem, &sheet.name) } else { stem.to_string() };
        out.push(sheet);
    }
}

/// "file - sheet", shortening the file first because the sheets of one file share it.
fn tab_name(file: &str, sheet: &str) -> String {
    let units = |s: &str| s.encode_utf16().count();
    let room = MAX_NAME.saturating_sub(units(sheet) + 3).max(10);
    format!("{} - {sheet}", cut(file, room).trim_end())
}

/// A value and its rows.
pub type Group = (String, Vec<Vec<Cell>>);

/// Displayed text of each group in order of appearance, with its rows. None if there are too many.
pub fn group(table: Table, column: usize, max: usize) -> (Vec<Cell>, Option<Vec<Group>>) {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for row in table.rows {
        let text = row.cells.get(column).map(show::value).unwrap_or_default().trim().to_string();
        let place = *places.entry(text.to_lowercase()).or_insert_with(|| {
            groups.push((text, Vec::new()));
            groups.len() - 1
        });
        if groups.len() > max {
            return (table.header, None);
        }
        groups[place].1.push(row.cells);
    }
    (table.header, Some(groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_file_names_keep_the_sheet() {
        assert_eq!(tab_name("enero", "Hoja1"), "enero - Hoja1");
        assert_eq!(tab_name("Ventas de la sucursal del centro", "Hoja1"), "Ventas de la sucursal d - Hoja1");
        assert!(tab_name("Ventas de la sucursal", &"h".repeat(31)).starts_with("Ventas de - h"));
    }
}
