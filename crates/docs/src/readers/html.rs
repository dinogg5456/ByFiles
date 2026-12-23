//! HTML to the neutral document. Unknown or active content is dropped by construction.
use super::{ImageBytes, data_image};
use crate::model::*;
use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom};

/// Beyond this nesting only the text is kept; real pages never get near it.
const MAX_DEPTH: usize = 150;

pub struct Options<'a> {
    pub image: &'a dyn Fn(&str) -> Option<ImageBytes>,
    /// Addresses that are not absolute make sense in the result (false for the pages of a book).
    pub keep_relative: bool,
}

pub fn read(text: &str, o: &Options) -> Doc {
    let dom = html5ever::parse_document(RcDom::default(), Default::default()).one(text);
    let mut doc = Doc::default();
    let mut w = Walker { o, title: None, language: None };
    let mut out = Sink::default();
    w.children(&dom.document, &Style::default(), None, &mut out, 0);
    out.flush();
    doc.blocks = out.blocks;
    doc.title = w.title;
    doc.language = w.language;
    doc
}

#[derive(Default)]
struct Sink {
    blocks: Vec<Block>,
    runs: Vec<Run>,
    align: Align,
    /// Inside `<pre>`: blanks count.
    pre: bool,
}

impl Sink {
    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        if !self.pre {
            trim_runs(&mut runs);
        }
        if !runs.is_empty() {
            self.blocks.push(Block::Para { runs, align: self.align });
        }
    }

    fn push(&mut self, b: Block) {
        self.flush();
        self.blocks.push(b);
    }

    fn text(&mut self, text: &str, style: &Style, link: Option<&str>) {
        let text = if self.pre {
            text.to_string()
        } else {
            let mut out = String::new();
            let mut blank = self.runs.last().is_none_or(|r| r.text.ends_with([' ', '\n']));
            for c in text.chars() {
                if matches!(c, ' ' | '\n' | '\t' | '\r' | '\u{c}') {
                    if !blank {
                        out.push(' ');
                    }
                    blank = true;
                } else {
                    out.push(c);
                    blank = false;
                }
            }
            out
        };
        push_run(&mut self.runs, Run { text, style: style.clone(), link: link.map(str::to_owned) });
    }
}

struct Walker<'a> {
    o: &'a Options<'a>,
    title: Option<String>,
    language: Option<String>,
}

pub fn attr(node: &Handle, name: &str) -> Option<String> {
    match &node.data {
        NodeData::Element { attrs, .. } => {
            attrs.borrow().iter().find(|a| &*a.name.local == name).map(|a| a.value.to_string())
        }
        _ => None,
    }
}

pub fn tag(node: &Handle) -> Option<String> {
    match &node.data {
        NodeData::Element { name, .. } => Some(name.local.to_string()),
        _ => None,
    }
}

/// All the text below a node, without recursion.
pub fn text_of(node: &Handle) -> String {
    let mut out = String::new();
    let mut stack = vec![node.clone()];
    while let Some(n) = stack.pop() {
        if let NodeData::Text { contents } = &n.data {
            out.push_str(&contents.borrow());
        }
        if !matches!(tag(&n).as_deref(), Some("script" | "style")) {
            stack.extend(n.children.borrow().iter().rev().cloned());
        }
    }
    out
}

impl Walker<'_> {
    fn children(&mut self, node: &Handle, style: &Style, link: Option<&str>, out: &mut Sink, depth: usize) {
        for c in node.children.borrow().iter() {
            self.node(c, style, link, out, depth + 1);
        }
    }

    /// Reads the children as blocks of their own.
    fn nested(&mut self, node: &Handle, style: &Style, depth: usize) -> Vec<Block> {
        let mut inner = Sink::default();
        self.children(node, style, None, &mut inner, depth);
        inner.flush();
        inner.blocks
    }

    fn runs(&mut self, node: &Handle, style: &Style, depth: usize) -> (Vec<Run>, Vec<Block>) {
        let mut runs = Vec::new();
        let mut rest = Vec::new();
        for b in self.nested(node, style, depth) {
            match b {
                Block::Para { runs: r, .. } => {
                    if !runs.is_empty() {
                        push_run(&mut runs, Run::plain(" "));
                    }
                    r.into_iter().for_each(|x| push_run(&mut runs, x));
                }
                b => rest.push(b),
            }
        }
        (runs, rest)
    }

    fn node(&mut self, node: &Handle, style: &Style, link: Option<&str>, out: &mut Sink, depth: usize) {
        if let NodeData::Text { contents } = &node.data {
            out.text(&contents.borrow(), style, link);
            return;
        }
        let Some(name) = tag(node) else { return };
        if depth > MAX_DEPTH {
            out.text(&text_of(node), style, link);
            return;
        }
        let css = attr(node, "style").unwrap_or_default().to_lowercase().replace(' ', "");
        if css.contains("display:none") || css.contains("visibility:hidden") || attr(node, "hidden").is_some() {
            return;
        }
        let mut style = style.clone();
        apply_css(&css, &mut style);
        match name.as_str() {
            "script" | "style" | "head" | "template" | "noscript" | "iframe" | "object" | "embed" | "svg" | "math"
            | "canvas" | "audio" | "video" | "select" | "textarea" | "input" | "button" => {
                if name == "head" {
                    self.read_title(node);
                }
                if name == "math" {
                    out.text(&text_of(node), &style, link);
                }
            }
            "html" => {
                self.language = attr(node, "lang").or_else(|| attr(node, "xml:lang")).filter(|l| !l.is_empty());
                self.children(node, &style, link, out, depth);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let (runs, rest) = self.runs(node, &style, depth);
                if !runs.is_empty() {
                    out.push(Block::Heading { level: name.as_bytes()[1] - b'0', runs });
                }
                rest.into_iter().for_each(|b| out.push(b));
            }
            "br" => push_run(&mut out.runs, Run { text: "\n".into(), style, link: None }),
            "hr" => out.push(Block::Rule),
            "img" | "image" => {
                if let Some(i) = self.image(node, &css) {
                    out.push(Block::Image(i));
                }
            }
            "ul" | "ol" | "menu" => {
                let mut items = Vec::new();
                for c in node.children.borrow().iter() {
                    match tag(c).as_deref() {
                        Some("li") => items.push(self.nested(c, &style, depth + 1)),
                        // A list placed directly inside another belongs to the item before it.
                        Some("ul" | "ol") => {
                            let mut s = Sink::default();
                            self.node(c, &style, None, &mut s, depth + 1);
                            match items.last_mut() {
                                Some(last) => last.extend(s.blocks),
                                None => items.push(s.blocks),
                            }
                        }
                        _ => {}
                    }
                }
                if !items.is_empty() {
                    let start = attr(node, "start").and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                    out.push(Block::List { ordered: name == "ol", start, items });
                }
            }
            "table" => {
                let t = self.table(node, &style, depth);
                if t.rows.iter().any(|r| !r.is_empty()) {
                    out.push(Block::Table(t));
                }
            }
            "pre" => out.push(Block::Code(text_of(node).trim_matches('\n').to_string())),
            "blockquote" => {
                let inner = self.nested(node, &style, depth);
                out.push(Block::Quote(inner));
            }
            "b" | "strong" => self.styled(node, Style { bold: true, ..style }, link, out, depth),
            "i" | "em" | "cite" | "dfn" | "var" => self.styled(node, Style { italic: true, ..style }, link, out, depth),
            "u" | "ins" => self.styled(node, Style { underline: true, ..style }, link, out, depth),
            "s" | "del" | "strike" => self.styled(node, Style { strike: true, ..style }, link, out, depth),
            "sup" => self.styled(node, Style { sup: true, ..style }, link, out, depth),
            "sub" => self.styled(node, Style { sub: true, ..style }, link, out, depth),
            "code" | "kbd" | "samp" | "tt" => self.styled(node, Style { code: true, ..style }, link, out, depth),
            "a" => {
                let href = attr(node, "href").and_then(|h| safe_link(&h));
                let href = href.filter(|h| self.o.keep_relative || h.contains(':'));
                self.children(node, &style, href.as_deref().or(link), out, depth);
            }
            "p" | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav" | "body"
            | "figure" | "figcaption" | "address" | "details" | "summary" | "dl" | "dt" | "dd" | "form"
            | "fieldset" | "center" | "tr" | "td" | "li" | "caption" => {
                out.flush();
                let before = out.align;
                let align = attr(node, "align").unwrap_or_default().to_lowercase();
                if name == "center" || align == "center" || css.contains("text-align:center") {
                    out.align = Align::Center;
                } else if align == "right" || css.contains("text-align:right") {
                    out.align = Align::End;
                } else if align == "justify" || css.contains("text-align:justify") {
                    out.align = Align::Justify;
                } else if css.contains("text-align:left") {
                    out.align = Align::Start;
                }
                if name == "dt" {
                    style.bold = true;
                }
                if name == "dd" {
                    let inner = self.nested(node, &style, depth);
                    out.push(Block::Quote(inner));
                } else {
                    if css.contains("page-break-before:always") && !out.blocks.is_empty() {
                        out.push(Block::PageBreak);
                    }
                    self.children(node, &style, link, out, depth);
                    out.flush();
                }
                out.align = before;
            }
            _ => self.children(node, &style, link, out, depth),
        }
    }

    fn styled(&mut self, node: &Handle, style: Style, link: Option<&str>, out: &mut Sink, depth: usize) {
        self.children(node, &style, link, out, depth);
    }

    fn read_title(&mut self, head: &Handle) {
        for c in head.children.borrow().iter() {
            if tag(c).as_deref() == Some("title") {
                let t = text_of(c).split_whitespace().collect::<Vec<_>>().join(" ");
                self.title = (!t.is_empty()).then_some(t);
            }
        }
    }

    fn image(&self, node: &Handle, css: &str) -> Option<Image> {
        let src = attr(node, "src").or_else(|| attr(node, "href")).or_else(|| attr(node, "xlink:href"))?;
        let src = src.trim().to_string();
        let alt = attr(node, "alt").unwrap_or_default();
        let found = if src.starts_with("data:") { data_image(&src) } else { (self.o.image)(&src) };
        let url = (found.is_none() && self.o.keep_relative && !src.starts_with("data:"))
            .then(|| safe_link(&src))
            .flatten()
            .filter(|u| u.starts_with("http"));
        // Pixels to points; the height follows from the picture itself.
        let width =
            attr(node, "width").and_then(|w| w.trim().trim_end_matches("px").parse::<f32>().ok()).map(|w| w * 0.75);
        let width = width.or_else(|| css_length(css, "width")).filter(|w| (4.0..3000.0).contains(w));
        let (data, kind) = found.map_or((None, ""), |f| (Some(f.0), f.1));
        let size = width.and_then(|w| {
            let bytes = data.as_ref()?;
            let r = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice())).with_guessed_format().ok()?;
            let (pw, ph) = r.into_dimensions().ok()?;
            (pw > 0).then(|| (w, w * ph as f32 / pw as f32))
        });
        Some(Image { data, kind, url, alt, size })
    }

    fn table(&mut self, node: &Handle, style: &Style, depth: usize) -> Table {
        let mut t = Table::default();
        let mut groups = vec![node.clone()];
        let mut trs = Vec::new();
        while let Some(g) = groups.pop() {
            for c in g.children.borrow().iter() {
                match tag(c).as_deref() {
                    Some("thead" | "tbody" | "tfoot") => {
                        for r in c.children.borrow().iter().filter(|r| tag(r).as_deref() == Some("tr")) {
                            trs.push(r.clone());
                        }
                    }
                    Some("tr") => trs.push(c.clone()),
                    _ => {}
                }
            }
        }
        for tr in trs {
            let mut row = Vec::new();
            let mut heads = 0;
            for c in tr.children.borrow().iter() {
                let name = tag(c);
                let Some("td" | "th") = name.as_deref() else { continue };
                heads += usize::from(name.as_deref() == Some("th"));
                let span =
                    |n: &str, max: u32| attr(c, n).and_then(|v| v.trim().parse().ok()).unwrap_or(1).clamp(1, max);
                row.push(Cell {
                    blocks: self.nested(c, style, depth + 1),
                    colspan: span("colspan", 60),
                    rowspan: span("rowspan", 1000),
                });
            }
            if t.rows.is_empty() && heads > 0 && heads == row.len() {
                t.header = true;
            }
            if !row.is_empty() {
                t.rows.push(row);
            }
        }
        t
    }
}

fn css_length(css: &str, name: &str) -> Option<f32> {
    let value = css.split(';').find_map(|d| d.strip_prefix(name)?.strip_prefix(':'))?;
    if let Some(v) = value.strip_suffix("pt") {
        return v.parse().ok();
    }
    value.strip_suffix("px")?.parse::<f32>().ok().map(|v| v * 0.75)
}

fn apply_css(css: &str, s: &mut Style) {
    for d in css.split(';') {
        match d.split_once(':') {
            Some(("font-weight", v)) => s.bold = v.starts_with("bold") || v.parse::<u32>().is_ok_and(|n| n >= 600),
            Some(("font-style", v)) => s.italic = v == "italic" || v.starts_with("oblique"),
            Some(("text-decoration" | "text-decoration-line", v)) => {
                s.underline |= v.contains("underline");
                s.strike |= v.contains("line-through");
            }
            Some(("vertical-align", "super")) => s.sup = true,
            Some(("vertical-align", "sub")) => s.sub = true,
            _ => {}
        }
    }
}
