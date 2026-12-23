//! A paragraph as the characters a person sees, each one knowing which bytes of the XML it came from.
use crate::rules::{Match, Rules};
use crate::xml::{Edits, Ev, Tag, esc};
use byfiles_core::{ReplaceCount, ReplaceSample};
use std::collections::BTreeSet;
use std::ops::Range;
use unicode_normalization::char::compose;

/// Something that is not text, such as a picture: no match goes through it.
pub const STOP: char = '\0';

#[derive(Debug, Clone, Copy)]
pub struct Unit {
    pub ch: char,
    pub start: u32,
    pub end: u32,
    pub host: u32,
    cdata: bool,
}

/// The element that holds some characters: a `t`, or a tab or line break that is one itself.
#[derive(Debug, Clone, Default)]
pub struct Host {
    pub prefix: String,
    /// The element is the character, instead of containing it.
    pub element: bool,
    /// Needed when anything in it changes, so that the spaces left at its ends survive.
    pub fix: Edits,
    /// Character properties of a DrawingML run, copied when a line break splits it.
    pub props: String,
    /// Word: innermost field, the field whose instruction hides this text, and content controls.
    pub field: Option<usize>,
    pub hidden_by: Option<usize>,
    pub controls: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Para {
    pub units: Vec<Unit>,
    pub hosts: Vec<Host>,
    /// The other copy of something already counted, such as the fallback of a text box.
    pub shadow: bool,
    /// Excel writes some characters as _x000A_.
    pub escapes: bool,
    /// Word shows a line break of the XML as a space.
    pub flat: bool,
    pub first: usize,
    pub keep_spaces: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Word,
    Drawing,
    Sheet,
    /// Header and footer codes: "&" is written "&&".
    SheetHeader,
}

impl Para {
    pub fn push(&mut self, ch: char, at: Range<usize>, cdata: bool) {
        let host = self.hosts.len().saturating_sub(1) as u32;
        // A letter and its accent as one character, as people type it.
        if let Some(last) = self.units.last_mut()
            && last.host == host
            && last.end as usize == at.start
            && let Some(c) = compose(last.ch, ch)
        {
            last.ch = c;
            last.end = at.end as u32;
            return;
        }
        // Parts are at most 512 MB, so 32 bits are enough.
        self.units.push(Unit { ch, start: at.start as u32, end: at.end as u32, host, cdata });
    }

    pub fn stop(&mut self) {
        self.hosts.push(Host::default());
        self.push(STOP, 0..0, false);
    }

    pub fn element(&mut self, ch: char, at: Range<usize>, host: Host) {
        self.hosts.push(Host { element: true, ..host });
        self.push(ch, at, false);
    }

    /// Starts a text element. `spaces` is whether the ones at its ends count without saying so.
    pub fn open(&mut self, tag: &Tag, at: Range<usize>, spaces: bool, mut host: Host) {
        let space = tag.attr_at("xml:space");
        self.keep_spaces = spaces || space.as_ref().is_some_and(|s| s.0 == "preserve");
        if !self.keep_spaces {
            match space {
                Some((_, place)) => host.fix.put(place, "preserve"),
                None => host.fix.put(at.end - 1..at.end - 1, " xml:space=\"preserve\""),
            }
        }
        host.prefix = tag.prefix();
        self.hosts.push(host);
        self.first = self.units.len();
    }

    pub fn feed(&mut self, ev: &Ev, at: Range<usize>) {
        let (text, cdata) = match ev {
            Ev::Text(t) => (*t, false),
            Ev::CData(t) => (*t, true),
            Ev::Ref(c) => return self.push(*c, at, false),
            _ => return,
        };
        let mut i = 0;
        while let Some(c) = text[i..].chars().next() {
            let (ch, len) = match (self.escapes && c == '_').then(|| escaped(&text[i..])).flatten() {
                Some(c) => (c, 7),
                None if self.flat && c == '\n' => (' ', 1),
                None => (c, c.len_utf8()),
            };
            self.push(ch, at.start + i..at.start + i + len, cdata);
            i += len;
        }
    }

    /// Ends a text element. Spaces that Office ignores must stay ignored once it is marked to keep them.
    pub fn close(&mut self) {
        if self.keep_spaces {
            return;
        }
        let blank = |u: &Unit| matches!(u.ch, ' ' | '\t' | '\n' | '\r');
        let text = &self.units[self.first..];
        let lead = text.iter().take_while(|u| blank(u)).count();
        let trail = text[lead..].iter().rev().take_while(|u| blank(u)).count();
        let end = self.units.len() - trail;
        if let Some(host) = self.hosts.last_mut() {
            for u in self.units[self.first..self.first + lead].iter().chain(&self.units[end..]) {
                host.fix.cut(u.start as usize..u.end as usize);
            }
        }
        self.units.truncate(end);
        self.units.drain(self.first..self.first + lead);
    }

    pub fn string(&self) -> String {
        self.units.iter().map(|u| u.ch).filter(|c| !matches!(*c, STOP | '\r' | '\u{AD}')).collect()
    }

    /// The text once the matches are replaced.
    pub fn replaced(&self, matches: &[Match], rules: &Rules) -> String {
        let mut out = String::new();
        let mut at = 0;
        for m in matches {
            out.extend(self.units[at..m.from].iter().map(|u| u.ch));
            out.push_str(rules.replacement(m));
            at = m.to;
        }
        out.extend(self.units[at..].iter().map(|u| u.ch));
        out
    }

    /// Puts each replacement where its match starts, with the format of that run, and takes the
    /// rest of the match out of the runs it went through. Returns the hosts it changed.
    pub fn replace(&self, matches: &[Match], rules: &Rules, style: Style, edits: &mut Edits) -> BTreeSet<u32> {
        let mut touched = BTreeSet::new();
        for m in matches {
            let first = self.units[m.from];
            let mut text = write(rules.replacement(m), &self.hosts[first.host as usize], style);
            if first.cdata {
                text = format!("]]>{text}<![CDATA[");
            }
            edits.put(first.start as usize..first.end as usize, text);
            touched.insert(first.host);
            for u in &self.units[m.from + 1..m.to] {
                edits.cut(u.start as usize..u.end as usize);
                touched.insert(u.host);
            }
        }
        for h in &touched {
            edits.add(&self.hosts[*h as usize].fix);
        }
        touched
    }
}

/// "_x000A_" at the start of `s`.
fn escaped(s: &str) -> Option<char> {
    let hex = s.strip_prefix("_x")?.get(..5)?.strip_suffix('_')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}

/// Escapes for a cell: a literal "_x0041_" would otherwise be read as "A".
pub fn cell_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        if c == '_' && escaped(&s[i..]).is_some() {
            out.push_str("_x005F_");
        } else {
            out.push(c);
        }
    }
    esc(&out)
}

fn write(text: &str, host: &Host, style: Style) -> String {
    let p = &host.prefix;
    match style {
        Style::Sheet => cell_text(text),
        Style::SheetHeader => esc(&text.replace('&', "&&")),
        Style::Word => {
            let (open, close) = (format!("<{p}t xml:space=\"preserve\">"), format!("</{p}t>"));
            let mut out = String::new();
            for piece in text.split_inclusive(['\n', '\t']) {
                let body = piece.trim_end_matches(['\n', '\t']);
                out.push_str(&esc(body));
                if body.len() < piece.len() {
                    let mark = if piece.ends_with('\n') { "br" } else { "tab" };
                    out.push_str(&format!("{close}<{p}{mark}/>{open}"));
                }
            }
            if host.element && !text.is_empty() { format!("{open}{out}{close}") } else { out }
        }
        Style::Drawing => {
            let r = &host.props;
            let (open, close) = (format!("<{p}r>{r}<{p}t>"), format!("</{p}t></{p}r>"));
            let out = esc(text).replace('\n', &format!("{close}<{p}br>{r}</{p}br>{open}"));
            if host.element && !text.is_empty() { format!("{open}{out}{close}") } else { out }
        }
    }
}

/// Adds up what was found.
#[derive(Default)]
pub struct Tally {
    count: u64,
    samples: Vec<ReplaceSample>,
    shadows: u64,
    shadow_samples: Vec<ReplaceSample>,
}

impl Tally {
    pub fn add(&mut self, para: &Para, matches: &[Match], rules: &Rules) {
        for m in matches {
            self.add_sample(1, para.shadow, || rules.sample(para, m));
        }
    }

    pub fn add_sample(&mut self, times: u64, shadow: bool, sample: impl FnOnce() -> ReplaceSample) {
        let (count, samples) =
            if shadow { (&mut self.shadows, &mut self.shadow_samples) } else { (&mut self.count, &mut self.samples) };
        *count += times;
        if times > 0 && samples.len() < 3 {
            samples.push(sample());
        }
    }

    pub fn finish(self) -> ReplaceCount {
        // Text that only its second copy has still counts.
        let (count, samples) =
            if self.count > 0 { (self.count, self.samples) } else { (self.shadows, self.shadow_samples) };
        ReplaceCount { count: count.min(u32::MAX.into()) as u32, samples }
    }
}
