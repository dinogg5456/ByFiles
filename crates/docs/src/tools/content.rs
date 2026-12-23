//! Light reading of content streams: enough to know what they leave open and which resources they
//! name, also when they are damaged and a full parser would give up.
use std::collections::HashSet;

pub enum Token<'a> {
    Operator(&'a [u8]),
    Name(Vec<u8>),
}

fn is_space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_regular(b: u8) -> bool {
    !is_space(b) && !b"()<>[]{}/%".contains(&b)
}

/// Names may write any byte as #xx.
fn name(raw: &[u8]) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'#'
            && let (Some(a), Some(b)) = (hex(raw.get(i + 1)), hex(raw.get(i + 2)))
        {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

pub fn scan<'a>(s: &'a [u8], mut each: impl FnMut(Token<'a>)) {
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'%' => i += s[i..].iter().position(|b| matches!(b, 10 | 13)).unwrap_or(s.len() - i),
            b'(' => i = after_string(s, i),
            b'<' if s.get(i + 1) != Some(&b'<') => {
                i += s[i..].iter().position(|b| *b == b'>').unwrap_or(s.len() - i);
            }
            b'<' => i += 2,
            b'/' => {
                let len = s[i + 1..].iter().take_while(|b| is_regular(**b)).count();
                each(Token::Name(name(&s[i + 1..i + 1 + len])));
                i += 1 + len;
            }
            b if is_regular(b) => {
                let len = s[i..].iter().take_while(|b| is_regular(**b)).count();
                let word = &s[i..i + len];
                i += len;
                if word == b"ID" {
                    i = after_inline_image(s, i);
                } else {
                    each(Token::Operator(word));
                }
            }
            _ => i += 1,
        }
    }
}

fn after_string(s: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < s.len() {
        match s[i] {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// The data has no length: it ends at an EI followed by something that looks like text.
fn after_inline_image(s: &[u8], from: usize) -> usize {
    (from + 1..s.len().saturating_sub(2))
        .find(|&i| {
            let rest = &s[i + 3..(i + 15).min(s.len())];
            is_space(s[i])
                && &s[i + 1..i + 3] == b"EI"
                && rest.first().is_none_or(|b| is_space(*b))
                && rest.iter().all(|b| is_space(*b) || (32..127).contains(b))
        })
        .map_or(s.len(), |i| i + 3)
}

/// How many `q` to write before, and what to write after, for a drawing added at the end to start
/// from a clean state.
pub fn guards(content: &[u8]) -> (usize, Vec<u8>) {
    let (mut depth, mut lowest, mut marked, mut text) = (0usize, 0usize, 0usize, false);
    scan(content, |t| {
        let Token::Operator(op) = t else { return };
        match op {
            b"q" => depth += 1,
            // `lowest` counts those that had nothing to restore.
            b"Q" if depth == 0 => lowest += 1,
            b"Q" => depth -= 1,
            b"BT" => text = true,
            b"ET" => text = false,
            b"BMC" | b"BDC" => marked += 1,
            b"EMC" => marked = marked.saturating_sub(1),
            _ => {}
        }
    });
    let mut after = b"\n".to_vec();
    if text {
        after.extend(b"ET ");
    }
    after.extend(b"EMC ".repeat(marked));
    after.extend(b"Q ".repeat(depth + 1));
    (lowest + 1, after)
}

pub fn names(content: &[u8]) -> HashSet<Vec<u8>> {
    let mut out = HashSet::new();
    scan(content, |t| {
        if let Token::Name(n) = t {
            out.insert(n);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers() {
        let of = |s: &[u8]| {
            let (before, after) = guards(s);
            (before, String::from_utf8(after).unwrap().trim().to_string())
        };
        assert_eq!(of(b"q 1 0 0 1 0 0 cm Q"), (1, "Q".into()));
        assert_eq!(of(b"q q 1 w"), (1, "Q Q Q".into()));
        assert_eq!(of(b"Q Q q"), (3, "Q Q".into()));
        assert_eq!(of(b"/OC /a BDC BT (q \\) q) Tj % q\n<71> Tj"), (1, "ET EMC Q".into()));
        assert_eq!(of(b"BI /W 1 ID \xff q q ( EI Q"), (2, "Q".into()));
        assert!(
            names(b"/A#42 Do BI /CS /C1 ID (( EI /F 1 Tf")
                .is_superset(&[b"AB".to_vec(), b"C1".to_vec(), b"F".to_vec()].into())
        );
    }
}
