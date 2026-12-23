//! Reads XML with the exact place of everything, so an edit changes only the bytes it means to.
use byfiles_core::{ConvertError, Result};
use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::ResolveResult;
use std::ops::Range;

pub fn invalid(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::InvalidInput(e.to_string())
}

/// Namespaces that matter here, in their transitional and strict spellings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ns {
    Word,
    Drawing,
    WordDrawing,
    Sheet,
    Slides,
    Math,
    Compat,
    Threaded,
    Other,
}

fn namespace(uri: &str) -> Ns {
    match uri {
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        | "http://purl.oclc.org/ooxml/wordprocessingml/main" => Ns::Word,
        "http://schemas.openxmlformats.org/drawingml/2006/main" | "http://purl.oclc.org/ooxml/drawingml/main" => {
            Ns::Drawing
        }
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
        | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing" => Ns::WordDrawing,
        "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
        | "http://purl.oclc.org/ooxml/spreadsheetml/main" => Ns::Sheet,
        "http://schemas.openxmlformats.org/presentationml/2006/main"
        | "http://purl.oclc.org/ooxml/presentationml/main" => Ns::Slides,
        "http://schemas.openxmlformats.org/officeDocument/2006/math"
        | "http://purl.oclc.org/ooxml/officeDocument/math" => Ns::Math,
        "http://schemas.openxmlformats.org/markup-compatibility/2006" => Ns::Compat,
        "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" => Ns::Threaded,
        _ => Ns::Other,
    }
}

pub struct Tag<'a> {
    src: &'a str,
    start: BytesStart<'a>,
}

impl Tag<'_> {
    /// Value and its place in the source, quotes excluded. `name` is the local name, or "xml:space".
    pub fn attr_at(&self, name: &str) -> Option<(String, Range<usize>)> {
        for a in self.start.attributes().flatten() {
            let key = a.key.into_inner();
            if key != name && (key.starts_with("xml") || a.key.local_name().into_inner() != name) {
                continue;
            }
            let at = (a.value.as_ptr() as usize).checked_sub(self.src.as_ptr() as usize)?;
            let range = at..at + a.value.len();
            self.src.get(range.clone())?;
            return Some((a.normalized_value(quick_xml::XmlVersion::Explicit1_0).ok()?.into_owned(), range));
        }
        None
    }

    pub fn attr(&self, name: &str) -> Option<String> {
        self.attr_at(name).map(|a| a.0)
    }

    /// "w:" for `<w:t>`, empty without one.
    pub fn prefix(&self) -> String {
        self.start.name().prefix().map(|p| format!("{}:", p.into_inner())).unwrap_or_default()
    }
}

pub enum Ev<'a> {
    Open(Tag<'a>),
    /// `from` is where the element starts; the range covers the closing tag, or nothing if it has none.
    Close {
        from: usize,
    },
    Text(&'a str),
    CData(&'a str),
    Ref(char),
}

/// Calls `f` with the namespace and local name (empty for text), the event and its place.
pub fn walk<'a>(src: &'a str, mut f: impl FnMut(Ns, &str, Ev<'a>, Range<usize>) -> Result<()>) -> Result<()> {
    let mut reader = NsReader::from_str(src);
    reader.resolver_mut().set_max_namespace_bindings(1024);
    let mut open: Vec<usize> = Vec::new();
    let mut from = 0;
    let mut root = false;
    loop {
        let (ns, event) = reader.read_resolved_event().map_err(invalid)?;
        let ns = match ns {
            ResolveResult::Bound(n) => namespace(n.into_inner()),
            _ => Ns::Other,
        };
        let to = usize::try_from(reader.buffer_position()).map_err(invalid)?;
        let range = from..to;
        from = to;
        match event {
            Event::Start(start) => {
                root = true;
                open.push(range.start);
                let name = start.clone();
                f(ns, name.local_name().into_inner(), Ev::Open(Tag { src, start }), range)?;
            }
            Event::Empty(start) => {
                root = true;
                let name = start.clone();
                let name = name.local_name().into_inner();
                let place = range.clone();
                f(ns, name, Ev::Open(Tag { src, start }), place)?;
                f(ns, name, Ev::Close { from: range.start }, to..to)?;
            }
            Event::End(end) => {
                let at = open.pop().ok_or_else(|| invalid("a closing tag without its opening one"))?;
                f(ns, end.local_name().into_inner(), Ev::Close { from: at }, range)?;
            }
            Event::Text(_) => f(Ns::Other, "", Ev::Text(&src[range.clone()]), range)?,
            Event::CData(_) => {
                let inner = range.start + 9..(range.end.saturating_sub(3)).max(range.start + 9);
                f(Ns::Other, "", Ev::CData(src.get(inner.clone()).unwrap_or("")), inner)?;
            }
            Event::GeneralRef(r) => {
                let c = match r.resolve_char_ref().map_err(invalid)? {
                    Some(c) => c,
                    None => match &*r.into_inner() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        _ => return Err(invalid("unknown entity")),
                    },
                };
                f(Ns::Other, "", Ev::Ref(c), range)?;
            }
            // Office refuses these too, and they are the door to entity expansion.
            Event::DocType(_) => return Err(invalid("document type declarations are not allowed")),
            Event::Eof => break,
            _ => {}
        }
    }
    if !root || !open.is_empty() {
        return Err(invalid("the XML is incomplete"));
    }
    Ok(())
}

/// Escapes text and attribute values, dropping characters XML 1.0 forbids.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(c),
            c if (c as u32) < 0x20 || matches!(c as u32, 0xFFFE | 0xFFFF) => {}
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    pub fn put(&mut self, at: Range<usize>, text: impl Into<String>) {
        self.0.push((at, text.into()));
    }

    pub fn cut(&mut self, at: Range<usize>) {
        self.put(at, "");
    }

    pub fn add(&mut self, other: &Edits) {
        self.0.extend_from_slice(&other.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn apply(self, src: &str) -> String {
        self.apply_to(src, 0..src.len())
    }

    /// The text of `part` after the edits, which must lie inside it.
    pub fn apply_to(mut self, src: &str, part: Range<usize>) -> String {
        self.0.sort_by_key(|(r, _)| (r.start, r.end));
        let mut out = String::with_capacity(part.len() + 256);
        let mut at = part.start;
        for (r, text) in self.0 {
            if r.start < at || r.end > part.end {
                continue;
            }
            out.push_str(&src[at..r.start]);
            out.push_str(&text);
            at = r.end;
        }
        out.push_str(&src[at..part.end]);
        out
    }
}
