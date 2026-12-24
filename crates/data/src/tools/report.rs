//! The workbook with the differences in colour.
use super::compare::{Line, SheetDiff};
use super::show;
use crate::sheets::Span;
use crate::sheets::table::Cell;
use crate::sheets::xlsx_out::{Formats, LARGE, MAX_ROWS, Paint, column_widths, cut, failed, sheet_name, write_cell};
use byfiles_core::{CompareReport, Result};
use rust_xlsxwriter::{Format, Note, Workbook, Worksheet};
use std::collections::HashSet;
use std::path::Path;

/// Notes make a file slow to open; the column with the previous values has them all.
const MAX_NOTES: usize = 2000;
const LEADING: [&str; 3] = ["Estado", "Fila", "Antes"];

pub struct Titles<'a> {
    pub before: &'a str,
    pub after: &'a str,
    pub key: Option<&'a str>,
}

pub fn write(
    out: &Path,
    temp: &Path,
    titles: Titles,
    sheets: &[SheetDiff],
    report: &CompareReport,
    span: Span,
) -> Result<()> {
    let mut book = Workbook::new();
    book.set_tempdir(temp).map_err(failed)?;
    let mut names = HashSet::new();
    let page = book.add_worksheet();
    page.set_name(sheet_name("Resumen", &mut names)).map_err(failed)?;
    summary(page, titles, sheets, report)?;

    let mut formats = Formats::default();
    let mut notes = 0;
    for (i, sheet) in sheets.iter().enumerate() {
        let view = View::new(sheet);
        let span = span.part(i, sheets.len() + 1);
        let mut parts: Vec<&[Line]> = sheet.lines.chunks(MAX_ROWS - 1).collect();
        if parts.is_empty() {
            parts.push(&[]);
        }
        for part in parts {
            let large = part.len() * (view.width() + LEADING.len()) > LARGE;
            let page = if large { book.add_worksheet_with_low_memory().map_err(failed)? } else { book.add_worksheet() };
            page.set_name(sheet_name(&sheet.name, &mut names)).map_err(failed)?;
            view.header(page, part.len(), &mut formats)?;
            for (n, line) in part.iter().enumerate() {
                if n % 500 == 0 {
                    span.ctx.check()?;
                    span.progress(n as f32 / part.len() as f32, "writing");
                }
                view.line(page, n as u32 + 1, *line, &mut formats, &mut notes)?;
            }
        }
    }
    span.ctx.check()?;
    span.progress(0.97, "writing");
    book.save(out).map_err(failed)
}

/// All the columns of the second table, then the ones that are gone.
struct View<'a> {
    sheet: &'a SheetDiff,
    only_before: Vec<usize>,
    /// For each column of the second table, its place in `SheetDiff::columns`.
    shared: Vec<Option<usize>>,
}

impl<'a> View<'a> {
    fn new(sheet: &'a SheetDiff) -> Self {
        let shared = (0..sheet.after.columns.len()).map(|a| sheet.columns.iter().position(|c| c.1 == a)).collect();
        Self { sheet, only_before: sheet.only_before(), shared }
    }

    fn width(&self) -> usize {
        self.shared.len() + self.only_before.len()
    }

    fn header(&self, page: &mut Worksheet, rows: usize, formats: &mut Formats) -> Result<()> {
        let sheet = self.sheet;
        let text = |t: &str| Cell::Text(t.into());
        let mut column = 0;
        let mut put = |page: &mut Worksheet, name: &str, paint, width: f64| -> Result<()> {
            write_cell(page, 0, column, &text(name), formats, paint)?;
            page.set_column_width(column, width).map_err(failed)?;
            column += 1;
            Ok(())
        };
        for (name, width) in LEADING.into_iter().zip([12.0, 8.0, 32.0]) {
            put(page, name, Paint::Header, width)?;
        }
        let widths = |table: &super::load::Table| {
            let first = table.rows.iter().take(1000).map(|r| r.cells.as_slice());
            column_widths(std::iter::once(table.header.as_slice()).chain(first))
        };
        let (new, old) = (widths(&sheet.after), widths(&sheet.before));
        for (i, name) in sheet.after.columns.iter().enumerate() {
            let paint = if self.shared[i].is_some() { Paint::Header } else { Paint::Added };
            put(page, name, paint, new[i])?;
        }
        for i in &self.only_before {
            put(page, &sheet.before.columns[*i], Paint::Removed, old[*i])?;
        }
        page.set_freeze_panes(1, 0).map_err(failed)?;
        if rows > 0 {
            page.autofilter(0, 0, rows as u32, column - 1).map_err(failed)?;
        }
        Ok(())
    }

    fn line(&self, page: &mut Worksheet, row: u32, line: Line, formats: &mut Formats, notes: &mut usize) -> Result<()> {
        let sheet = self.sheet;
        let lead = LEADING.len();
        let changed: Vec<usize> = if let Line::Both(b, a) = line { sheet.changed(b, a).collect() } else { Vec::new() };
        let (state, paint, number) = match line {
            Line::Added(a) => ("Añadida", Paint::Added, sheet.after.rows[a].number),
            Line::Removed(b) => ("Eliminada", Paint::Removed, sheet.before.rows[b].number),
            Line::Both(_, a) if changed.is_empty() => ("", Paint::Plain, sheet.after.rows[a].number),
            Line::Both(_, a) => ("Cambiada", Paint::Changed, sheet.after.rows[a].number),
        };
        let mut put = |page: &mut Worksheet, column: usize, cell: &Cell, paint| {
            write_cell(page, row, column as u16, cell, formats, paint)
        };
        let state = if state.is_empty() { Cell::Empty } else { Cell::Text(state.into()) };
        put(page, 0, &state, paint)?;
        put(page, 1, &Cell::Number(number as f64), Paint::Plain)?;
        if let Line::Both(b, _) = line
            && !changed.is_empty()
        {
            let old = changed
                .iter()
                .take(50)
                .map(|i| format!("{}: {}", sheet.after.columns[sheet.columns[*i].1], previous(sheet.old_cell(b, *i))));
            let text = old.collect::<Vec<_>>().join("\n");
            put(page, 2, &Cell::Text(cut(&text, 2000).into()), Paint::Plain)?;
        }
        let at = |cells: &[Cell], i: usize| cells.get(i).cloned().unwrap_or_default();
        for (i, shared) in self.shared.iter().enumerate() {
            let (cell, paint) = match line {
                Line::Added(a) => (at(&sheet.after.rows[a].cells, i), Paint::Added),
                Line::Removed(b) => (shared.map(|s| sheet.old_cell(b, s).clone()).unwrap_or_default(), Paint::Removed),
                Line::Both(b, a) => {
                    let paint = match shared {
                        None => Paint::Added,
                        Some(s) if changed.contains(s) => {
                            if *notes < MAX_NOTES {
                                *notes += 1;
                                let old = previous(sheet.old_cell(b, *s));
                                let note = Note::new(format!("Antes: {}", cut(&old, 1000))).add_author_prefix(false);
                                page.insert_note(row, (lead + i) as u16, &note).map_err(failed)?;
                            }
                            Paint::Changed
                        }
                        Some(_) => Paint::Plain,
                    };
                    (at(&sheet.after.rows[a].cells, i), paint)
                }
            };
            put(page, lead + i, &cell, paint)?;
        }
        for (i, column) in self.only_before.iter().enumerate() {
            let (cell, paint) = match line {
                Line::Added(_) => (Cell::Empty, Paint::Added),
                Line::Removed(b) | Line::Both(b, _) => (at(&sheet.before.rows[b].cells, *column), Paint::Removed),
            };
            put(page, lead + self.shared.len() + i, &cell, paint)?;
        }
        Ok(())
    }
}

fn previous(cell: &Cell) -> String {
    let text = show::value(cell);
    if text.is_empty() { "(vacío)".into() } else { text }
}

fn summary(page: &mut Worksheet, titles: Titles, sheets: &[SheetDiff], report: &CompareReport) -> Result<()> {
    let bold = Format::new().set_bold();
    let header = Paint::Header.format();
    let text = |page: &mut Worksheet, row: u32, column: u16, text: &str, format: &Format| {
        page.write_string_with_format(row, column, text, format).map(drop).map_err(failed)
    };
    let plain = Format::new();
    page.set_column_width(0, 34).map_err(failed)?;
    for column in 1..=4 {
        page.set_column_width(column, 20).map_err(failed)?;
    }
    text(page, 0, 0, "Comparación", &Format::new().set_bold().set_font_size(16))?;
    let rows_by = titles.key.map_or("Contenido".into(), |k| format!("Columna {k}"));
    for (row, (name, value)) in
        (2..).zip([("Antes", titles.before), ("Después", titles.after), ("Filas emparejadas por", &rows_by)])
    {
        text(page, row, 0, name, &bold)?;
        text(page, row, 1, value, &plain)?;
    }
    let mut row = 6;
    let same = report.added_rows + report.removed_rows + report.changed_cells == 0
        && report.only_before.is_empty()
        && report.only_after.is_empty();
    if same {
        text(page, row, 0, "No hay diferencias.", &bold)?;
        row += 2;
    }
    let titles_row = ["Hoja", "Filas añadidas", "Filas eliminadas", "Filas cambiadas", "Celdas cambiadas"];
    for (column, name) in (0..).zip(titles_row) {
        text(page, row, column, name, &header)?;
    }
    let mut totals = [0u32; 4];
    for sheet in sheets {
        row += 1;
        text(page, row, 0, &sheet.name, &plain)?;
        let counts = [sheet.added, sheet.removed, sheet.changed_rows, sheet.changed_cells];
        for (column, (count, total)) in (1..).zip(counts.into_iter().zip(&mut totals)) {
            page.write_number(row, column, count).map_err(failed)?;
            *total += count;
        }
    }
    if sheets.len() > 1 {
        row += 1;
        text(page, row, 0, "Total", &bold)?;
        for (column, total) in (1..).zip(totals) {
            page.write_number_with_format(row, column, total, &bold).map_err(failed)?;
        }
    }
    row += 2;
    for (title, names, paint) in [
        ("Hojas y columnas que ya no están", &report.only_before, Paint::Removed),
        ("Hojas y columnas nuevas", &report.only_after, Paint::Added),
    ] {
        if !names.is_empty() {
            text(page, row, 0, title, &bold)?;
            for name in names {
                row += 1;
                text(page, row, 0, name, &paint.format())?;
            }
            row += 2;
        }
    }
    text(page, row, 0, "Colores", &bold)?;
    for (name, paint) in [("Añadida", Paint::Added), ("Eliminada", Paint::Removed), ("Cambiada", Paint::Changed)] {
        row += 1;
        text(page, row, 0, name, &paint.format())?;
    }
    Ok(())
}
