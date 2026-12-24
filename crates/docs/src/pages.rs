//! Page selections such as "1-3,7,10-".
use byfiles_core::{ConvertError, Result};

fn bad(text: &str, why: &str) -> ConvertError {
    ConvertError::InvalidOption(format!("pages \"{text}\": {why}"))
}

/// Zero-based indexes in the order written, without repetitions. `None` or blank selects all.
pub fn parse_pages(text: Option<&str>, total: usize) -> Result<Vec<usize>> {
    let text = text.unwrap_or("").trim();
    if text.is_empty() {
        return Ok((0..total).collect());
    }
    let mut out = Vec::new();
    let mut seen = vec![false; total];
    for part in text.split([',', ';']).map(str::trim) {
        if part.is_empty() {
            return Err(bad(text, "there is an empty part between commas"));
        }
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => {
                let a = if a.trim().is_empty() { 1 } else { number(a, text)? };
                let b = if b.trim().is_empty() { total } else { number(b, text)? };
                (a, b)
            }
            None => {
                let n = number(part, text)?;
                (n, n)
            }
        };
        if part.trim_matches(['-', '–', ' ']).is_empty() {
            return Err(bad(text, "a range needs at least one number"));
        }
        if a == 0 || b == 0 {
            return Err(bad(text, "pages start at 1"));
        }
        if a > total || b > total {
            return Err(bad(text, &format!("the document has {total} page(s)")));
        }
        if a > b {
            return Err(bad(text, &format!("range {a}-{b} is reversed")));
        }
        for (i, known) in seen.iter_mut().enumerate().take(b).skip(a - 1) {
            if !std::mem::replace(known, true) {
                out.push(i);
            }
        }
    }
    Ok(out)
}

fn number(s: &str, text: &str) -> Result<usize> {
    let s = s.trim();
    s.parse().map_err(|_| bad(text, &format!("\"{s}\" is not a page number")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_pages(Some("1-3,7"), 9).unwrap(), [0, 1, 2, 6]);
        assert_eq!(parse_pages(Some(" 8- , 2,2"), 9).unwrap(), [7, 8, 1]);
        assert_eq!(parse_pages(None, 2).unwrap(), [0, 1]);
        for wrong in ["0", "3-1", "10", "a", "1,,2", "-", "1-2-3", "99999999999999999999999"] {
            assert!(matches!(parse_pages(Some(wrong), 9), Err(ConvertError::InvalidOption(_))), "{wrong}");
        }
    }
}
