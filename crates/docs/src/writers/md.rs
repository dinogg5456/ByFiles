use super::txt::cell_line;
use crate::model::*;

/// `image` stores a picture and returns the reference to write.
pub fn write(doc: &Doc, image: &mut dyn FnMut(&Image) -> Option<String>) -> String {
    let mut out = String::new();
    blocks(&doc.blocks, image, &mut out);
    format!("{}\n", out.trim_matches('\n'))
}

fn blocks(list: &[Block], image: &mut dyn FnMut(&Image) -> Option<String>, out: &mut String) {
    for b in list {
        match b {
            Block::Heading { level, runs } => {
                let text = inline(runs, true).replace('\n', " ");
                if !text.trim().is_empty() {
                    out.push_str(&format!("{} {}\n\n", "#".repeat((*level).clamp(1, 6) as usize), text.trim()));
                }
            }
            Block::Para { runs, .. } => {
                let text = inline(runs, false);
                if !text.trim().is_empty() {
                    out.push_str(&escape_start(text.trim()));
                    out.push_str("\n\n");
                }
            }
            Block::List { ordered, start, items } => {
                for (i, item) in items.iter().enumerate() {
                    let marker = if *ordered { format!("{}. ", start + i as u32) } else { "- ".into() };
                    let mut inner = String::new();
                    blocks(item, image, &mut inner);
                    let simple = item.iter().all(|b| matches!(b, Block::Para { .. } | Block::List { .. }));
                    let inner = inner.trim_matches('\n');
                    let inner = if simple { inner.replace("\n\n", "\n") } else { inner.to_string() };
                    out.push_str(&prefixed(&inner, &marker, &" ".repeat(marker.len())));
                }
                out.push('\n');
            }
            Block::Table(t) => table(t, out),
            Block::Image(i) => {
                let alt = i.alt.replace(['[', ']', '\n'], " ");
                if let Some(src) = image(i) {
                    let src = src.replace(' ', "%20").replace('(', "%28").replace(')', "%29");
                    out.push_str(&format!("![{}]({src})\n\n", alt.trim()));
                } else if !alt.trim().is_empty() {
                    out.push_str(&format!("*{}*\n\n", escape(alt.trim())));
                }
            }
            Block::Quote(b) => {
                let mut inner = String::new();
                blocks(b, image, &mut inner);
                out.push_str(&prefixed(inner.trim_matches('\n'), "> ", "> "));
                out.push('\n');
            }
            Block::Code(t) => {
                // The fence must be longer than any run of backticks inside.
                let longest = t.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(longest.max(2) + 1);
                out.push_str(&format!("{fence}\n{}\n{fence}\n\n", t.trim_end_matches('\n')));
            }
            Block::Rule => out.push_str("---\n\n"),
            Block::PageBreak => {}
        }
    }
}

fn prefixed(text: &str, first: &str, rest: &str) -> String {
    let mut out = String::new();
    for (i, l) in text.split('\n').enumerate() {
        out.push_str(format!("{}{l}", if i == 0 { first } else { rest }).trim_end());
        out.push('\n');
    }
    out
}

/// Pipe tables have no merged cells, so spans become blanks.
fn table(t: &Table, out: &mut String) {
    let mut grid: Vec<Vec<Option<String>>> = vec![Vec::new(); t.rows.len()];
    for (r, row) in t.rows.iter().enumerate() {
        let mut c = 0;
        for cell in row {
            while grid[r].get(c).is_some_and(Option::is_some) {
                c += 1;
            }
            let (rows, cols) = (cell.rowspan.clamp(1, 1000) as usize, cell.colspan.clamp(1, 200) as usize);
            for target in grid.iter_mut().skip(r).take(rows) {
                if target.len() < c + cols {
                    target.resize(c + cols, None);
                }
                target[c..c + cols].fill(Some(String::new()));
            }
            grid[r][c] = Some(escape(&cell_line(cell)).replace('|', "\\|"));
            c += cols;
        }
    }
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return;
    }
    for (i, row) in grid.iter().enumerate() {
        out.push('|');
        for c in 0..width {
            out.push_str(&format!(" {} |", row.get(c).and_then(Option::as_deref).unwrap_or("")));
        }
        out.push('\n');
        if i == 0 {
            out.push_str(&format!("|{}\n", " --- |".repeat(width)));
        }
    }
    out.push('\n');
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\`*_[]<>".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Characters that only mean something at the start of a line.
fn escape_start(s: &str) -> String {
    let mut lines = Vec::new();
    for l in s.split('\n') {
        let digits = l.bytes().take_while(u8::is_ascii_digit).count();
        if l.starts_with(['#', '+', '-', '=', '~']) {
            lines.push(format!("\\{l}"));
        } else if digits > 0 && l[digits..].starts_with(['.', ')']) {
            lines.push(format!("{}\\{}", &l[..digits], &l[digits..]));
        } else {
            lines.push(l.to_string());
        }
    }
    lines.join("\n")
}

fn inline(runs: &[Run], heading: bool) -> String {
    let mut out = String::new();
    for r in runs {
        // Marks must touch the text: blanks go outside.
        let body = r.text.trim();
        if body.is_empty() {
            out.push_str(&r.text.replace('\n', "  \n"));
            continue;
        }
        let at = r.text.find(body).unwrap_or(0);
        let (lead, tail) = (&r.text[..at], &r.text[at + body.len()..]);
        let mut t = if r.style.code {
            if body.contains('`') { format!("`` {body} ``") } else { format!("`{body}`") }
        } else {
            escape(body).replace('\n', "  \n")
        };
        if r.style.strike {
            t = format!("~~{t}~~");
        }
        if r.style.italic {
            t = format!("*{t}*");
        }
        if r.style.bold && !heading {
            t = format!("**{t}**");
        }
        if r.style.sup {
            t = format!("<sup>{t}</sup>");
        }
        if r.style.sub {
            t = format!("<sub>{t}</sub>");
        }
        if let Some(l) = &r.link {
            t = format!("[{t}](<{}>)", l.replace(['<', '>', '\n'], ""));
        }
        out.push_str(&lead.replace('\n', "  \n"));
        out.push_str(&t);
        out.push_str(&tail.replace('\n', "  \n"));
    }
    out
}
