use crate::model::*;

pub fn write(doc: &Doc) -> String {
    let mut out = String::new();
    blocks(&doc.blocks, "", &mut out);
    let text = out.trim_matches('\n');
    // Windows line ends, for Notepad and friends.
    format!("{}\r\n", text.replace('\n', "\r\n"))
}

fn blocks(list: &[Block], indent: &str, out: &mut String) {
    for b in list {
        match b {
            Block::Heading { runs, .. } | Block::Para { runs, .. } => {
                let text = runs_text(runs);
                if !text.trim().is_empty() {
                    line(&text, indent, out);
                    out.push('\n');
                }
            }
            Block::List { ordered, start, items } => {
                for (i, item) in items.iter().enumerate() {
                    let marker = if *ordered { format!("{}. ", start + i as u32) } else { "- ".into() };
                    let mut inner = String::new();
                    blocks(item, "", &mut inner);
                    let inner = inner.trim_matches('\n').replace("\n\n", "\n");
                    for (n, l) in inner.split('\n').enumerate() {
                        out.push_str(indent);
                        out.push_str(&if n == 0 { marker.clone() } else { " ".repeat(marker.len()) });
                        out.push_str(l);
                        out.push('\n');
                    }
                }
                out.push('\n');
            }
            Block::Table(t) => {
                for row in &t.rows {
                    let cells: Vec<String> = row.iter().map(cell_line).collect();
                    out.push_str(indent);
                    out.push_str(cells.join("\t").trim_end());
                    out.push('\n');
                }
                out.push('\n');
            }
            Block::Quote(b) => blocks(b, &format!("{indent}    "), out),
            Block::Code(t) => {
                line(t, indent, out);
                out.push('\n');
            }
            Block::Image(i) if !i.alt.trim().is_empty() => {
                line(&format!("[{}]", i.alt.trim()), indent, out);
                out.push('\n');
            }
            Block::Rule => out.push_str(&format!("{indent}----------\n\n")),
            Block::Image(_) | Block::PageBreak => {}
        }
    }
}

fn line(text: &str, indent: &str, out: &mut String) {
    for l in text.trim_end().split('\n') {
        out.push_str(indent);
        out.push_str(l);
        out.push('\n');
    }
}

/// A cell on a single line.
pub fn cell_line(cell: &Cell) -> String {
    let mut s = String::new();
    blocks(&cell.blocks, "", &mut s);
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
