//! HTML and the XHTML used by EPUB. Only known tags are ever written, so nothing active survives.
use crate::model::*;
use crate::util::esc;
use base64::Engine as _;

const CSS: &str = "body{font-family:'Segoe UI',Calibri,Arial,sans-serif;line-height:1.5;max-width:50rem;margin:2rem auto;padding:0 1rem;color:#1b1b1b}\
img{max-width:100%;height:auto}table{border-collapse:collapse;margin:1rem 0}td,th{border:1px solid #bbb;padding:.3rem .6rem;vertical-align:top}\
th{background:#f3f3f3;text-align:left}td p,th p,li p{margin:0}pre{background:#f6f6f6;padding:.8rem;overflow:auto}code{font-family:Consolas,monospace}\
blockquote{border-left:3px solid #ccc;margin-left:0;padding-left:1rem;color:#444}";

/// Where pictures end up: inside the page or in files of the package.
pub type ImageSink<'a> = dyn FnMut(&Image) -> Option<String> + 'a;

pub fn write(doc: &Doc) -> String {
    let body = body(&doc.blocks, &mut data_uri);
    format!(
        "<!DOCTYPE html>\n<html{}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        doc.language.as_ref().map(|l| format!(" lang=\"{}\"", esc(l))).unwrap_or_default(),
        esc(doc.title.as_deref().unwrap_or("")),
    )
}

pub fn data_uri(i: &Image) -> Option<String> {
    match &i.data {
        Some(d) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(d.as_slice());
            Some(format!("data:image/{};base64,{b64}", i.kind))
        }
        None => i.url.clone(),
    }
}

pub fn body(blocks: &[Block], sink: &mut ImageSink) -> String {
    let mut out = String::new();
    write_blocks(blocks, sink, &mut out);
    out
}

fn write_blocks(blocks: &[Block], sink: &mut ImageSink, out: &mut String) {
    for b in blocks {
        match b {
            Block::Heading { level, runs } => {
                let l = level.clamp(&1, &6);
                out.push_str(&format!("<h{l}>{}</h{l}>\n", runs_html(runs)));
            }
            Block::Para { runs, align } => {
                let style = match align {
                    Align::Start => "",
                    Align::Center => " style=\"text-align:center\"",
                    Align::End => " style=\"text-align:right\"",
                    Align::Justify => " style=\"text-align:justify\"",
                };
                if !b.is_blank() {
                    out.push_str(&format!("<p{style}>{}</p>\n", runs_html(runs)));
                }
            }
            Block::List { ordered, start, items } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let from = if *ordered && *start != 1 { format!(" start=\"{start}\"") } else { String::new() };
                out.push_str(&format!("<{tag}{from}>\n"));
                for item in items {
                    out.push_str("<li>");
                    // A plain item needs no paragraph.
                    match item.split_first() {
                        Some((Block::Para { runs, .. }, rest)) => {
                            out.push_str(&runs_html(runs));
                            write_blocks(rest, sink, out);
                        }
                        _ => write_blocks(item, sink, out),
                    }
                    out.push_str("</li>\n");
                }
                out.push_str(&format!("</{tag}>\n"));
            }
            Block::Table(t) => write_table(t, sink, out),
            Block::Image(i) => {
                if let Some(src) = sink(i) {
                    let size = i.size.map(|(w, _)| format!(" style=\"width:{w:.0}pt\"")).unwrap_or_default();
                    out.push_str(&format!("<p><img src=\"{}\" alt=\"{}\"{size}/></p>\n", esc(&src), esc(&i.alt)));
                } else if !i.alt.trim().is_empty() {
                    out.push_str(&format!("<p>[{}]</p>\n", esc(i.alt.trim())));
                }
            }
            Block::Quote(b) => {
                out.push_str("<blockquote>\n");
                write_blocks(b, sink, out);
                out.push_str("</blockquote>\n");
            }
            Block::Code(t) => out.push_str(&format!("<pre><code>{}</code></pre>\n", esc(t))),
            Block::Rule => out.push_str("<hr/>\n"),
            Block::PageBreak => {}
        }
    }
}

fn write_table(t: &Table, sink: &mut ImageSink, out: &mut String) {
    if t.rows.iter().all(Vec::is_empty) {
        return;
    }
    out.push_str("<table>\n");
    for (i, row) in t.rows.iter().enumerate() {
        let tag = if i == 0 && t.header { "th" } else { "td" };
        out.push_str("<tr>");
        for c in row {
            out.push_str(&format!("<{tag}"));
            if c.colspan > 1 {
                out.push_str(&format!(" colspan=\"{}\"", c.colspan));
            }
            if c.rowspan > 1 {
                out.push_str(&format!(" rowspan=\"{}\"", c.rowspan));
            }
            out.push('>');
            match c.blocks.as_slice() {
                [Block::Para { runs, align: Align::Start }] => out.push_str(&runs_html(runs)),
                b => write_blocks(b, sink, out),
            }
            out.push_str(&format!("</{tag}>"));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>\n");
}

fn runs_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for r in runs {
        let mut t = esc(&r.text).replace('\n', "<br/>");
        let s = &r.style;
        let mut css = String::new();
        if let Some(pt) = s.size {
            css.push_str(&format!("font-size:{pt}pt;"));
        }
        if let Some([r, g, b]) = s.color {
            css.push_str(&format!("color:#{r:02x}{g:02x}{b:02x};"));
        }
        if !css.is_empty() {
            t = format!("<span style=\"{css}\">{t}</span>");
        }
        for (on, tag) in [
            (s.code, "code"),
            (s.sup, "sup"),
            (s.sub, "sub"),
            (s.strike, "s"),
            (s.underline && r.link.is_none(), "u"),
            (s.italic, "em"),
            (s.bold, "strong"),
        ] {
            if on {
                t = format!("<{tag}>{t}</{tag}>");
            }
        }
        if let Some(href) = r.link.as_deref().and_then(safe_link) {
            t = format!("<a href=\"{}\">{t}</a>", esc(&href));
        }
        out.push_str(&t);
    }
    out
}
