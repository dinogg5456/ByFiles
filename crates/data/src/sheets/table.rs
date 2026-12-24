use std::borrow::Cow;
use std::sync::Arc;

/// How a workbook shows a value.
#[derive(Debug, PartialEq)]
pub struct NumFormat {
    pub code: String,
    /// Dates that follow the regional settings of each PC exist only as a number.
    pub builtin: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Cell {
    #[default]
    Empty,
    Text(String),
    Number(f64),
    Bool(bool),
    /// ISO 8601 date, date and time, or time of day / duration (hours may pass 24).
    Date(String),
    /// A number or date with its own format. Only the tools for workbooks ask for it.
    Formatted(Box<Cell>, Arc<NumFormat>),
}

/// The first row holds the column names.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

impl Sheet {
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Unique, non-empty names for every column.
    pub fn column_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for i in 0..self.width() {
            let given = self.rows.first().and_then(|r| r.get(i)).map(|c| c.text().trim().to_string());
            let base = given.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("column_{}", i + 1));
            let mut name = base.clone();
            let mut n = 2;
            while !seen.insert(name.clone()) {
                name = format!("{base}_{n}");
                n += 1;
            }
            names.push(name);
        }
        names
    }
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// Without its format.
    pub fn plain(&self) -> &Cell {
        if let Self::Formatted(cell, _) = self { cell } else { self }
    }

    pub fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Empty => Cow::Borrowed(""),
            Self::Text(s) | Self::Date(s) => Cow::Borrowed(s),
            Self::Number(n) => Cow::Owned(number_text(*n)),
            Self::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Self::Formatted(cell, _) => cell.text(),
        }
    }
}

/// Integers up to this are exact in a 64-bit float.
pub const MAX_EXACT: f64 = 9_007_199_254_740_992.0;

pub fn number_text(n: f64) -> String {
    let size = n.abs();
    if n == 0.0 {
        "0".into()
    } else if (1e-7..1e21).contains(&size) {
        n.to_string()
    } else {
        format!("{n:E}")
    }
}
