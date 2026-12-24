//! Cells as text for people.
use crate::sheets::table::{Cell, NumFormat, number_text};
use byfiles_core::{DateStyle, TextStyle};

const MONTHS_ES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The whole value, for comparing, grouping and naming: ISO dates and every decimal.
pub fn value(cell: &Cell) -> String {
    let format = own_format(cell);
    match cell.plain() {
        Cell::Number(n) => {
            let shape = format.and_then(Shape::of);
            match shape {
                Some(s) if s.percent => format!("{}%", number_text(clean(n * 100.0))),
                Some(s) => padded(number_text(clean(*n)), s.digits),
                None => number_text(clean(*n)),
            }
        }
        Cell::Date(iso) => visible_date(iso, format).replace('T', " "),
        cell => cell.text().into_owned(),
    }
}

/// What Excel shows, without currency or thousands.
pub fn styled(cell: &Cell, style: TextStyle) -> String {
    let format = own_format(cell);
    match cell.plain() {
        Cell::Number(n) => {
            let text = number(*n, format.and_then(Shape::of));
            if style.decimal_comma { text.replace('.', ",") } else { text }
        }
        Cell::Bool(b) => match (b, style.decimal_comma) {
            (true, true) => "Sí",
            (true, false) => "Yes",
            _ => "No",
        }
        .into(),
        Cell::Date(iso) => date(visible_date(iso, format), style),
        cell => cell.text().trim().to_string(),
    }
}

fn own_format(cell: &Cell) -> Option<&NumFormat> {
    if let Cell::Formatted(_, format) = cell { Some(format) } else { None }
}

/// Excel works with 15 digits; the rest is noise such as 0.30000000000000004.
pub fn clean(n: f64) -> f64 {
    if n.fract() == 0.0 { n } else { format!("{n:.14e}").parse().unwrap_or(n) }
}

fn number(n: f64, shape: Option<Shape>) -> String {
    let Some(shape) = shape else { return number_text(clean(n)) };
    let n = if shape.percent { n * 100.0 } else { n };
    // Pushes 1.005, stored a little below, to the side where Excel rounds it.
    let mut text = format!("{:.*}", shape.max_decimals, n * (1.0 + 1e-15));
    if text.contains('.') {
        let least = text.len() - (shape.max_decimals - shape.min_decimals);
        while text.len() > least && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text.starts_with('-') && !text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        text.remove(0);
    }
    let text = padded(text, shape.digits);
    if shape.percent { format!("{text}%") } else { text }
}

fn padded(text: String, digits: usize) -> String {
    let (sign, rest) = text.strip_prefix('-').map_or(("", text.as_str()), |r| ("-", r));
    let whole = rest.find('.').unwrap_or(rest.len());
    format!("{sign}{}{rest}", "0".repeat(digits.saturating_sub(whole)))
}

/// What a number format does to the digits.
struct Shape {
    digits: usize,
    min_decimals: usize,
    max_decimals: usize,
    percent: bool,
}

impl Shape {
    /// None for what cannot be told in a few digits: General, fractions, scientific, thousands of thousands.
    fn of(format: &NumFormat) -> Option<Self> {
        let code = bare(&format.code);
        let percent = code.contains('%');
        let is_digit = |c: char| "0#?".contains(c);
        let first = code.find(is_digit)?;
        // ".00" starts at its point, unlike "Rs.0".
        let bare_point = code[..first].strip_suffix('.').is_some_and(|c| !c.ends_with(char::is_alphabetic));
        let core = &code[first - bare_point as usize..=code.rfind(is_digit)?];
        let scaled = code[code.rfind(is_digit)? + 1..].starts_with(',');
        if scaled || !core.chars().all(|c| is_digit(c) || c == ',' || c == '.') || code.contains(['/', '@']) {
            return None;
        }
        let (whole, decimals) = core.split_once('.').unwrap_or((core, ""));
        let zeros = |s: &str| s.matches('0').count();
        // ".50" is written "0.50" in any case.
        let (digits, max) = (zeros(whole).max(1), decimals.len());
        (digits <= 30 && max <= 30).then(|| Self { digits, min_decimals: zeros(decimals), max_decimals: max, percent })
    }
}

/// The part of the code for positive numbers, without literals, colours or spacing.
fn bare(code: &str) -> String {
    let mut out = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => while chars.next().is_some_and(|c| c != '"') {},
            '[' => while chars.next().is_some_and(|c| c != ']') {},
            '\\' | '_' | '*' => {
                chars.next();
            }
            ';' => break,
            c => out.push(c),
        }
    }
    out
}

/// A cell may hide the time of its date.
fn visible_date<'a>(iso: &'a str, format: Option<&NumFormat>) -> &'a str {
    let hides_time = format.is_some_and(|f| !bare(&f.code).to_lowercase().contains('h'));
    match iso.split_once('T') {
        Some((date, _)) if hides_time => date,
        _ => iso,
    }
}

fn date(iso: &str, style: TextStyle) -> String {
    let (day, time) = match iso.split_once('T') {
        Some((day, time)) => (Some(day), Some(time)),
        None if iso.get(1..).is_some_and(|s| s.contains('-')) => (Some(iso), None),
        None => (None, Some(iso)),
    };
    let time = time.map(|t| t.strip_suffix(":00").filter(|t| t.contains(':')).unwrap_or(t));
    let day = day.map(|text| {
        let mut parts = text.splitn(3, '-');
        let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return text.to_string() };
        let month = m.parse::<usize>().ok().and_then(|m| m.checked_sub(1)).filter(|m| *m < 12);
        let short = d.trim_start_matches('0');
        match (style.date, month) {
            (DateStyle::Dmy, _) => format!("{d}/{m}/{y}"),
            (DateStyle::Mdy, _) => format!("{m}/{d}/{y}"),
            (DateStyle::Long, Some(m)) if style.decimal_comma => format!("{short} de {} de {y}", MONTHS_ES[m]),
            (DateStyle::Long, Some(m)) => format!("{} {short}, {y}", MONTHS_EN[m]),
            _ => text.to_string(),
        }
    });
    [day.as_deref(), time].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn numbers_follow_their_format() {
        let show = |n: f64, code: &str| {
            let format = Arc::new(NumFormat { code: code.into(), builtin: None });
            styled(&Cell::Formatted(Box::new(Cell::Number(n)), format), TextStyle::default())
        };
        for (n, code, text) in [
            (1234.5, "#,##0.00", "1234.50"),
            (1234.5, "#,##0.00\\ \"€\";[Red]-#,##0.00\\ \"€\"", "1234.50"),
            (1.005, "0.00", "1.01"),
            (100.0 / 3.0, "[$€-C0A] #,##0.00", "33.33"),
            (0.21, "0%", "21%"),
            (0.125, "0.0%", "12.5%"),
            (123.0, "00000", "00123"),
            (2.5, "0.##", "2.5"),
            (3.0, "0.##", "3"),
            (-0.001, "0.00", "0.00"),
            (0.5, ".00", "0.50"),
            (1500000.0, "0.0,,", "1500000"),
            (0.5, "# ?/?", "0.5"),
            (1500.0, "0.00E+00", "1500"),
        ] {
            assert_eq!(show(n, code), text, "{n} as {code}");
        }
        assert_eq!(value(&Cell::Number(0.1 + 0.2)), "0.3");
    }
}
