use super::align::{self, EMPTY, Grid};
use super::load::{Loaded, Table, find, fold};
use super::show;
use crate::sheets::Span;
use crate::sheets::table::{Cell, number_text};
use byfiles_core::{Change, ChangeKind, CompareOptions, CompareReport, ConvertError, Result};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;

const MAX_CHANGES: usize = 500;
const MAX_SUMMARY: usize = 160;

#[derive(Clone, Copy)]
pub enum Line {
    /// Row of the first table and row of the second.
    Both(usize, usize),
    Added(usize),
    Removed(usize),
}

pub struct SheetDiff {
    pub name: String,
    pub before: Table,
    pub after: Table,
    /// Columns in both tables, by position in each.
    pub columns: Vec<(usize, usize)>,
    /// In the order of the second table, each removed row after the one it followed.
    pub lines: Vec<Line>,
    pub added: u32,
    pub removed: u32,
    pub changed_rows: u32,
    pub changed_cells: u32,
    grid_before: Grid,
    grid_after: Grid,
}

pub fn differences(
    before: Loaded,
    after: Loaded,
    options: &CompareOptions,
    span: Span,
) -> Result<(Vec<SheetDiff>, CompareReport)> {
    let mut report = CompareReport::default();
    let mut before: Vec<Option<Table>> = before.tables().into_iter().map(Some).collect();
    let after = after.tables();
    let names: Vec<String> = before.iter().flatten().map(|t| t.name.clone()).collect();
    let single = before.len() == 1 && after.len() == 1;
    let mut pairs = Vec::new();
    for table in after {
        let place = if single { Some(0) } else { find_free(&names, &table.name, &before) };
        match place.and_then(|i| before[i].take()) {
            Some(old) => pairs.push((old, table)),
            None => report.only_after.push(table.name),
        }
    }
    report.only_before.extend(before.into_iter().flatten().map(|t| t.name));

    let key = options.key.as_deref().filter(|k| !k.trim().is_empty());
    if let Some(key) = key
        && !pairs.iter().any(|(b, a)| b.column(key).is_some() && a.column(key).is_some())
    {
        return Err(ConvertError::InvalidOption(format!("both files need a column {key:?}")));
    }
    let count = pairs.len();
    let mut sheets = Vec::with_capacity(count);
    for (i, (before, after)) in pairs.into_iter().enumerate() {
        let sheet = compare(before, after, key, options, span.part(i, count))?;
        sheet.describe(&mut report);
        sheets.push(sheet);
    }
    Ok((sheets, report))
}

fn find_free(names: &[String], wanted: &str, tables: &[Option<Table>]) -> Option<usize> {
    let exact = find(names, wanted).filter(|i| tables[*i].is_some());
    exact.or_else(|| (0..names.len()).find(|i| tables[*i].is_some() && fold(&names[*i]) == fold(wanted)))
}

fn compare(before: Table, after: Table, key: Option<&str>, options: &CompareOptions, span: Span) -> Result<SheetDiff> {
    let ctx = span.ctx;
    let places: HashMap<_, usize> = before.keys().into_iter().zip(0..).collect();
    let columns: Vec<(usize, usize)> =
        after.keys().into_iter().enumerate().filter_map(|(a, k)| Some((*places.get(&k)?, a))).collect();
    let grid = |table: &Table, columns: Vec<usize>, span: Span| -> Result<Grid> {
        let mut cells = Vec::with_capacity(table.rows.len() * columns.len());
        for (i, row) in table.rows.iter().enumerate() {
            if i % 5000 == 0 {
                ctx.check()?;
                span.progress(i as f32 / table.rows.len() as f32, "converting");
            }
            let hash = |c: &usize| row.cells.get(*c).map_or(EMPTY, |cell| hash(cell, options));
            cells.extend(columns.iter().map(hash));
        }
        Ok(Grid { cells, width: columns.len() })
    };
    let grid_before = grid(&before, columns.iter().map(|c| c.0).collect(), span.part(0, 3))?;
    let grid_after = grid(&after, columns.iter().map(|c| c.1).collect(), span.part(1, 3))?;

    let all = |table: &Table| (0..table.rows.len()).collect::<Vec<_>>();
    let by_key = key.and_then(|k| before.column(k).zip(after.column(k)));
    let pairs = if let Some((key_before, key_after)) = by_key {
        let options = CompareOptions { ignore_spaces: true, ..options.clone() };
        let hash = |table: &Table, row: usize, column| {
            table.rows[row].cells.get(column).map_or(EMPTY, |cell| hash(cell, &options))
        };
        let mut waiting: HashMap<u64, Vec<usize>> = HashMap::new();
        // Backwards, so that repeated keys come out in order.
        all(&before).into_iter().rev().for_each(|i| waiting.entry(hash(&before, i, key_before)).or_default().push(i));
        let mut without_key = waiting.remove(&EMPTY).unwrap_or_default();
        without_key.reverse();
        let mut pairs = Vec::new();
        let mut others = Vec::new();
        for i in all(&after) {
            match hash(&after, i, key_after) {
                EMPTY => others.push(i),
                key => pairs.extend(waiting.get_mut(&key).and_then(Vec::pop).map(|b| (b, i))),
            }
        }
        pairs.extend(align::by_content(&grid_before, &grid_after, &without_key, &others, ctx)?);
        pairs
    } else {
        align::by_content(&grid_before, &grid_after, &all(&before), &all(&after), ctx)?
    };
    ctx.check()?;
    span.progress(0.9, "converting");

    let lines = arrange(&pairs, before.rows.len(), after.rows.len());
    let mut diff = SheetDiff {
        name: after.name.clone(),
        before,
        after,
        columns,
        lines,
        added: 0,
        removed: 0,
        changed_rows: 0,
        changed_cells: 0,
        grid_before,
        grid_after,
    };
    for line in &diff.lines {
        match *line {
            Line::Added(_) => diff.added += 1,
            Line::Removed(_) => diff.removed += 1,
            Line::Both(b, a) => {
                let cells = diff.changed(b, a).count() as u32;
                diff.changed_cells += cells;
                diff.changed_rows += (cells > 0) as u32;
            }
        }
    }
    Ok(diff)
}

fn arrange(pairs: &[(usize, usize)], before: usize, after: usize) -> Vec<Line> {
    let mut partner = vec![None; after];
    let mut next = vec![None; before];
    for (b, a) in pairs {
        partner[*a] = Some(*b);
        next[*b] = Some(*a);
    }
    let mut start = Vec::new();
    let mut following: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut last = None;
    for (b, a) in next.into_iter().enumerate() {
        match (a, last) {
            (Some(a), _) => last = Some(a),
            (None, Some(a)) => following.entry(a).or_default().push(b),
            (None, None) => start.push(b),
        }
    }
    let mut lines: Vec<Line> = start.into_iter().map(Line::Removed).collect();
    for (a, b) in partner.into_iter().enumerate() {
        lines.push(b.map_or(Line::Added(a), |b| Line::Both(b, a)));
        lines.extend(following.remove(&a).into_iter().flatten().map(Line::Removed));
    }
    lines
}

impl SheetDiff {
    /// Index in `columns` of the cells that changed.
    pub fn changed(&self, before: usize, after: usize) -> impl Iterator<Item = usize> + '_ {
        let (old, new) = (self.grid_before.row(before), self.grid_after.row(after));
        let differ =
            move |i: &usize| old[*i] != new[*i] && !nearly_equal(self.old_cell(before, *i), self.new_cell(after, *i));
        (0..self.columns.len()).filter(differ)
    }

    pub fn old_cell(&self, row: usize, column: usize) -> &Cell {
        self.before.rows[row].cells.get(self.columns[column].0).unwrap_or(&Cell::Empty)
    }

    pub fn new_cell(&self, row: usize, column: usize) -> &Cell {
        self.after.rows[row].cells.get(self.columns[column].1).unwrap_or(&Cell::Empty)
    }

    /// Positions of the columns that only one of the tables has.
    pub fn only_before(&self) -> Vec<usize> {
        (0..self.before.columns.len()).filter(|i| !self.columns.iter().any(|c| c.0 == *i)).collect()
    }

    pub fn only_after(&self) -> Vec<usize> {
        (0..self.after.columns.len()).filter(|i| !self.columns.iter().any(|c| c.1 == *i)).collect()
    }

    fn describe(&self, report: &mut CompareReport) {
        let named = |column: &String| format!("{}: {column}", self.name);
        report.only_before.extend(self.only_before().into_iter().map(|i| named(&self.before.columns[i])));
        report.only_after.extend(self.only_after().into_iter().map(|i| named(&self.after.columns[i])));
        report.added_rows += self.added;
        report.removed_rows += self.removed;
        report.changed_cells += self.changed_cells;
        for line in &self.lines {
            if report.changes.len() >= MAX_CHANGES {
                return;
            }
            let change = |kind, row| Change {
                kind,
                sheet: self.name.clone(),
                row,
                column: None,
                before: String::new(),
                after: String::new(),
            };
            match *line {
                Line::Added(a) => {
                    let row = &self.after.rows[a];
                    report.changes.push(Change { after: summary(&row.cells), ..change(ChangeKind::Added, row.number) });
                }
                Line::Removed(b) => {
                    let row = &self.before.rows[b];
                    report
                        .changes
                        .push(Change { before: summary(&row.cells), ..change(ChangeKind::Removed, row.number) });
                }
                Line::Both(b, a) => {
                    let room = MAX_CHANGES - report.changes.len();
                    report.changes.extend(self.changed(b, a).take(room).map(|i| Change {
                        column: Some(self.after.columns[self.columns[i].1].clone()),
                        before: show::value(self.old_cell(b, i)),
                        after: show::value(self.new_cell(a, i)),
                        ..change(ChangeKind::Changed, self.after.rows[a].number)
                    }));
                }
            }
        }
    }
}

fn summary(cells: &[Cell]) -> String {
    let texts: Vec<String> = cells.iter().map(show::value).filter(|t| !t.trim().is_empty()).take(12).collect();
    let text = texts.join(" · ");
    match text.char_indices().nth(MAX_SUMMARY) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// Equal for what a person sees as equal: 1 and 1.0, a number stored as text, float noise.
fn hash(cell: &Cell, options: &CompareOptions) -> u64 {
    match cell.plain() {
        Cell::Empty => EMPTY,
        Cell::Number(n) => hash_number(*n),
        Cell::Bool(b) => hash_bool(*b),
        Cell::Text(text) | Cell::Date(text) => {
            let spaced;
            let text = if options.ignore_spaces {
                spaced = text.split_whitespace().collect::<Vec<_>>().join(" ");
                &spaced
            } else {
                text
            };
            if text.is_empty() {
                return EMPTY;
            }
            if let Some(n) = plain_number(text) {
                return hash_number(n);
            }
            let is = |words: [&str; 2]| words.iter().any(|w| text.eq_ignore_ascii_case(w));
            if is(["true", "verdadero"]) || is(["false", "falso"]) {
                return hash_bool(is(["true", "verdadero"]));
            }
            if options.ignore_case { hash_bytes(text.to_lowercase().as_bytes()) } else { hash_bytes(text.as_bytes()) }
        }
        Cell::Formatted(..) => EMPTY,
    }
}

/// Only if it is written exactly as the number would be: "007" and "1.50" are something else.
fn plain_number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if text.len() > 17 || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    text.parse().ok().filter(|n| number_text(*n) == text)
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish() | 1
}

fn hash_bool(value: bool) -> u64 {
    hash_bytes(if value { b"\0true" } else { b"\0false" })
}

fn hash_number(n: f64) -> u64 {
    // Adding zero turns -0 into 0.
    hash_bytes(&(show::clean(n) + 0.0).to_bits().to_le_bytes())
}

/// Two numbers with noise around the point where the 15th digit rounds.
fn nearly_equal(a: &Cell, b: &Cell) -> bool {
    match (a.plain(), b.plain()) {
        (Cell::Number(a), Cell::Number(b)) if a.fract() != 0.0 || b.fract() != 0.0 => {
            (a - b).abs() <= 1e-12f64.max(1e-13 * a.abs().max(b.abs()))
        }
        _ => false,
    }
}
