use super::table::{Cell, Sheet};
use byfiles_core::{JobCtx, Result};
use std::io::Write;

const STYLE: &str = "body{font-family:'Segoe UI',system-ui,sans-serif;margin:2rem;color:#1c1c1c}\
table{border-collapse:collapse;margin-bottom:2rem}th,td{border:1px solid #d0d4da;padding:.35rem .6rem;text-align:left;vertical-align:top;white-space:pre-wrap}\
th{background:#1f4e78;color:#fff;position:sticky;top:0}td.n{text-align:right}tbody tr:nth-child(even){background:#f5f7fa}";

pub fn html(out: &mut impl Write, title: &str, sheets: &[Sheet], ctx: &JobCtx) -> Result<()> {
    write!(
        out,
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n",
        escape(title)
    )?;
    for (i, sheet) in sheets.iter().enumerate() {
        ctx.progress(0.5 + 0.5 * i as f32 / sheets.len() as f32, "writing");
        if sheets.len() > 1 {
            writeln!(out, "<h2>{}</h2>", escape(&sheet.name))?;
        }
        let width = sheet.width();
        writeln!(out, "<table>")?;
        for (n, row) in sheet.rows.iter().enumerate() {
            if n % 1000 == 0 {
                ctx.check()?;
            }
            out.write_all(if n == 0 { b"<thead><tr>" } else { b"<tr>" })?;
            for column in 0..width {
                let cell = row.get(column).unwrap_or(&Cell::Empty);
                let text = escape(&cell.text());
                match cell {
                    _ if n == 0 => write!(out, "<th>{text}</th>")?,
                    Cell::Number(_) => write!(out, "<td class=\"n\">{text}</td>")?,
                    _ => write!(out, "<td>{text}</td>")?,
                }
            }
            out.write_all(if n == 0 { b"</tr></thead>\n<tbody>\n" } else { b"</tr>\n" })?;
        }
        writeln!(out, "{}</table>", if sheet.rows.is_empty() { "" } else { "</tbody>\n" })?;
    }
    out.write_all(b"</body>\n</html>\n")?;
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn markdown(out: &mut impl Write, sheets: &[Sheet], ctx: &JobCtx) -> Result<()> {
    for (i, sheet) in sheets.iter().enumerate() {
        ctx.progress(0.5 + 0.5 * i as f32 / sheets.len() as f32, "writing");
        if i > 0 {
            writeln!(out)?;
        }
        if sheets.len() > 1 {
            writeln!(out, "## {}\n", markdown_text(&sheet.name))?;
        }
        let width = sheet.width();
        for (n, row) in sheet.rows.iter().enumerate() {
            if n % 1000 == 0 {
                ctx.check()?;
            }
            for column in 0..width {
                write!(out, "| {} ", markdown_text(&row.get(column).map(Cell::text).unwrap_or_default()))?;
            }
            writeln!(out, "|")?;
            if n == 0 {
                writeln!(out, "{}|", "| --- ".repeat(width))?;
            }
        }
    }
    Ok(())
}

/// Keeps every cell on its own line and its characters literal.
fn markdown_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("<br>"),
            '\r' => {}
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            '|' | '\\' | '`' | '*' | '_' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}
