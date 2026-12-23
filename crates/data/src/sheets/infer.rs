//! Decides which CSV and XML texts are numbers. A wrong guess destroys data, so when in doubt a
//! value stays text: codes with leading zeros, long digit strings, "1-2", "1E5" or "+34 600".
use super::table::Cell;

/// Excel and JSON readers keep 15 significant digits.
const MAX_DIGITS: usize = 15;

pub fn infer(rows: &mut [Vec<Cell>], decimal_comma_allowed: bool) {
    let comma = decimal_comma_allowed && uses_decimal_comma(rows);
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    // One "00123" means the whole column holds codes, even where "123" would pass for a number.
    let mut codes = vec![false; width];
    for row in rows.iter().skip(1) {
        for (cell, code) in row.iter().zip(&mut codes) {
            if let Cell::Text(text) = cell {
                *code |= is_code(text);
            }
        }
    }
    for row in rows.iter_mut().skip(1) {
        for (cell, code) in row.iter_mut().zip(&codes) {
            if let Cell::Text(text) = cell
                && !code
                && let Some(n) = parse_number(text, comma)
            {
                *cell = Cell::Number(n);
            }
        }
    }
}

fn is_code(text: &str) -> bool {
    let all_digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    all_digits && (text.len() > MAX_DIGITS || (text.len() > 1 && text.starts_with('0')))
}

/// Splits "-12.5" into its integer and decimal digits.
fn split(text: &str, separator: char) -> Option<(&str, Option<&str>)> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, decimals) = match digits.split_once(separator) {
        Some((w, d)) => (w, Some(d)),
        None => (digits, None),
    };
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (is_digits(whole) && decimals.is_none_or(is_digits)).then_some((whole, decimals))
}

fn uses_decimal_comma(rows: &[Vec<Cell>]) -> bool {
    let texts =
        || rows.iter().skip(1).flatten().filter_map(|c| if let Cell::Text(t) = c { Some(t.as_str()) } else { None });
    let has = |separator| texts().filter_map(move |t| split(t, separator)?.1);
    // "1.234" could be a grouped number, but "1.5" proves that the point is the decimal mark.
    has(',').next().is_some() && has('.').all(|d| d.len() == 3)
}

fn parse_number(text: &str, decimal_comma: bool) -> Option<f64> {
    let normal;
    let text = if decimal_comma {
        // Ambiguous here: one thousand and something, or a decimal.
        if text.contains('.') && !text.contains(',') {
            return None;
        }
        normal = without_groups(text)?.replace(',', ".");
        &normal
    } else {
        text
    };
    let (whole, decimals) = split(text, '.')?;
    let digits = whole.len() + decimals.map_or(0, str::len);
    let leading_zero = whole.len() > 1 && whole.starts_with('0');
    if leading_zero || digits > MAX_DIGITS || text == "-0" {
        return None;
    }
    text.parse().ok()
}

/// "1.234.567,89" -> "1234567,89", only when every group has three digits.
fn without_groups(text: &str) -> Option<String> {
    let Some((whole, decimals)) = text.split_once(',') else { return Some(text.into()) };
    let mut groups = whole.trim_start_matches('-').split('.');
    let first = groups.next()?;
    let mut rest = groups.peekable();
    if rest.peek().is_some() && first.len() > 3 || !rest.all(|g| g.len() == 3) {
        return None;
    }
    Some(format!("{},{decimals}", whole.replace('.', "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(values: &[&str], comma: bool) -> Vec<Cell> {
        let mut rows = vec![vec![Cell::Text("h".into())]];
        rows.extend(values.iter().map(|v| vec![Cell::Text(v.to_string())]));
        infer(&mut rows, comma);
        rows.into_iter().skip(1).map(|mut r| r.remove(0)).collect()
    }

    #[test]
    fn numbers_and_text() {
        assert_eq!(run(&["12", "-3.50", "0.5", "0"], false), [12.0, -3.5, 0.5, 0.0].map(Cell::Number));
        for text in ["1-2", "1E5", "+34600", "1/2", "12%", "1,5", ".5", "5.", "", " 1", "NaN", "inf", "0x10", "-", "٣"]
        {
            assert_eq!(run(&[text], false), [Cell::Text(text.into())], "{text}");
        }
    }

    #[test]
    fn a_code_makes_the_column_text() {
        assert!(run(&["00123", "123"], false).iter().all(|c| matches!(c, Cell::Text(_))));
        assert!(run(&["1234567890123456", "1"], false).iter().all(|c| matches!(c, Cell::Text(_))));
    }

    #[test]
    fn decimal_comma() {
        assert_eq!(run(&["1234,56", "1.234.567,89", "7"], true), [1234.56, 1234567.89, 7.0].map(Cell::Number));
        assert_eq!(run(&["1,5", "1.234"], true), [Cell::Number(1.5), Cell::Text("1.234".into())]);
        assert_eq!(run(&["1.5", "2,5"], true), [Cell::Number(1.5), Cell::Text("2,5".into())]);
    }
}
