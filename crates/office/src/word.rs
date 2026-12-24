//! The paragraphs of a Word part.
use crate::rules::{Match, Rules};
use crate::text::{Host, Para, STOP, Style, Tally};
use crate::xml::{Edits, Ev, Ns, walk};
use byfiles_core::Result;
use std::collections::BTreeSet;
use std::ops::Range;

/// Parts with text, in reading order.
pub const PARTS: [&str; 8] = [
    "wordprocessingml.document.main+xml",
    "wordprocessingml.template.main+xml",
    "ms-word.document.macroEnabled.main+xml",
    "ms-word.template.macroEnabledTemplate.main+xml",
    "wordprocessingml.header+xml",
    "wordprocessingml.footer+xml",
    "wordprocessingml.footnotes+xml",
    "wordprocessingml.endnotes+xml",
];
pub const COMMENTS: &str = "wordprocessingml.comments+xml";

#[derive(Default)]
struct Field {
    instruction: String,
    /// Everything but the visible result.
    parts: Vec<Range<usize>>,
    in_result: bool,
    ended: bool,
    nested: bool,
}

#[derive(Default)]
pub struct Story {
    pub paras: Vec<Para>,
    fields: Vec<Field>,
    /// Per content control: what makes Word put its text back.
    controls: Vec<Vec<Range<usize>>>,
}

/// Follows `mc:AlternateContent`: its first branch is the real one, and the others repeat it.
#[derive(Default)]
pub struct Branches {
    seen: Vec<u32>,
    shadows: usize,
}

impl Branches {
    /// `Some(true)` when a repeated branch starts, `Some(false)` when it ends.
    pub fn follow(&mut self, name: &str, ev: &Ev) -> Option<bool> {
        match (name, ev) {
            ("AlternateContent", Ev::Open(_)) => self.seen.push(0),
            ("AlternateContent", Ev::Close { .. }) => {
                self.seen.pop();
            }
            ("Choice" | "Fallback", Ev::Open(_)) => {
                let seen = self.seen.last_mut()?;
                *seen += 1;
                if *seen > 1 {
                    self.shadows += 1;
                    return Some(true);
                }
            }
            ("Choice" | "Fallback", Ev::Close { .. }) if self.seen.last().is_some_and(|s| *s > 1) => {
                self.shadows -= 1;
                return Some(false);
            }
            _ => {}
        }
        None
    }

    pub fn shadow(&self) -> bool {
        self.shadows > 0
    }
}

pub fn read(src: &str) -> Result<Story> {
    let mut s = Story::default();
    let mut branches = Branches::default();
    // Paragraphs nest: a text box is anchored inside a run of another one.
    let mut open: Vec<usize> = Vec::new();
    let mut fields: Vec<usize> = Vec::new();
    let mut controls: Vec<usize> = Vec::new();
    // Inside deleted text, the origin of a move, a phonetic guide or a list of tab stops.
    let mut skip = 0usize;
    let mut in_text = false;
    let mut in_instruction = false;
    let mut in_properties = false;
    let mut mark = String::new();
    walk(src, |ns, name, ev, at| {
        if ns == Ns::Compat {
            match branches.follow(name, &ev) {
                Some(true) => {
                    open.push(s.paras.len());
                    s.paras.push(Para { shadow: true, flat: true, ..Default::default() });
                }
                Some(false) => {
                    open.pop();
                }
                None => {}
            }
            return Ok(());
        }
        if name.is_empty() {
            if in_text && let Some(p) = open.last() {
                s.paras[*p].feed(&ev, at);
            } else if in_instruction && let Some(f) = fields.last() {
                match ev {
                    Ev::Text(t) | Ev::CData(t) => s.fields[*f].instruction.push_str(t),
                    Ev::Ref(c) => s.fields[*f].instruction.push(c),
                    _ => {}
                }
            }
            return Ok(());
        }
        if let (true, Ev::Close { from }, Some(c)) = (in_properties, &ev, controls.last())
            && matches!(name, "showingPlcHdr" | "dataBinding")
        {
            s.controls[*c].push(*from..at.end);
            return Ok(());
        }
        if matches!((ns, name), (Ns::WordDrawing, "inline") | (Ns::Math, "oMath")) {
            if let (Ev::Open(_), Some(p)) = (&ev, open.last()) {
                s.paras[*p].stop();
            }
            return Ok(());
        }
        if ns != Ns::Word {
            return Ok(());
        }
        let host = |s: &Story, prefix: String| Host {
            prefix,
            field: fields.last().copied(),
            hidden_by: fields.iter().copied().find(|f| !s.fields[*f].in_result),
            controls: controls.clone(),
            ..Default::default()
        };
        match (name, ev) {
            ("del" | "moveFrom" | "rt" | "tabs", Ev::Open(_)) => skip += 1,
            ("del" | "moveFrom" | "rt" | "tabs", Ev::Close { .. }) => skip = skip.saturating_sub(1),
            ("p", Ev::Open(_)) => {
                open.push(s.paras.len());
                s.paras.push(Para { shadow: branches.shadow(), flat: true, ..Default::default() });
            }
            ("p", Ev::Close { .. }) => {
                open.pop();
            }
            ("sdt", Ev::Open(_)) => {
                controls.push(s.controls.len());
                s.controls.push(Vec::new());
            }
            ("sdt", Ev::Close { .. }) => {
                controls.pop();
            }
            ("sdtPr", ev) => in_properties = matches!(ev, Ev::Open(_)),
            ("t", Ev::Open(tag)) if skip == 0 => {
                if let Some(p) = open.last() {
                    let h = host(&s, String::new());
                    s.paras[*p].open(&tag, at, false, h);
                    in_text = true;
                }
            }
            ("t", Ev::Close { .. }) if in_text => {
                in_text = false;
                if let Some(p) = open.last() {
                    s.paras[*p].close();
                }
            }
            ("tab" | "br" | "cr" | "noBreakHyphen" | "softHyphen", Ev::Open(tag)) => {
                mark = tag.prefix();
                if name == "br" && tag.attr("type").is_some_and(|t| t != "textWrapping") {
                    mark = String::from("page");
                }
            }
            ("tab" | "br" | "cr" | "noBreakHyphen" | "softHyphen", Ev::Close { from }) if skip == 0 => {
                if let Some(p) = open.last() {
                    let ch = match name {
                        "tab" => '\t',
                        "noBreakHyphen" => '\u{2011}',
                        "softHyphen" => '\u{AD}',
                        _ if mark == "page" => STOP,
                        _ => '\n',
                    };
                    let h = host(&s, mark.clone());
                    s.paras[*p].element(ch, from..at.end, h);
                }
            }
            ("sym" | "ptab" | "pict" | "object" | "footnoteReference" | "endnoteReference", Ev::Open(_))
                if skip == 0 =>
            {
                if let Some(p) = open.last() {
                    s.paras[*p].stop();
                }
            }
            ("instrText", Ev::Open(_)) => in_instruction = true,
            ("instrText", Ev::Close { from }) => {
                in_instruction = false;
                if let Some(f) = fields.last() {
                    s.fields[*f].parts.push(from..at.end);
                }
            }
            ("fldChar", Ev::Open(tag)) => mark = tag.attr("fldCharType").unwrap_or_default(),
            ("fldChar", Ev::Close { from }) => {
                if mark == "begin" {
                    if let Some(f) = fields.last() {
                        s.fields[*f].nested = true;
                    }
                    fields.push(s.fields.len());
                    s.fields.push(Field::default());
                }
                if let Some(f) = fields.last().map(|f| &mut s.fields[*f]) {
                    f.parts.push(from..at.end);
                    match mark.as_str() {
                        "separate" => f.in_result = true,
                        "end" => {
                            f.ended = true;
                            fields.pop();
                        }
                        _ => {}
                    }
                }
            }
            ("fldSimple", Ev::Open(tag)) => {
                fields.push(s.fields.len());
                s.fields.push(Field {
                    instruction: tag.attr("instr").unwrap_or_default(),
                    parts: vec![at],
                    in_result: true,
                    ..Default::default()
                });
            }
            ("fldSimple", Ev::Close { .. }) => {
                if let Some(f) = fields.pop() {
                    s.fields[f].parts.push(at);
                    s.fields[f].ended = true;
                }
            }
            ("fldData", Ev::Close { from }) => {
                // The one of fldChar goes away with it.
                if let Some(f) = fields.last().map(|f| &mut s.fields[*f])
                    && f.in_result
                {
                    f.parts.push(from..at.end);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    // Without an end there is no field, and what follows its mark is ordinary text.
    for p in &mut s.paras {
        let hosts = &p.hosts;
        let hidden = |h: u32| hosts[h as usize].hidden_by.is_some_and(|f| s.fields[f].ended);
        p.units.retain(|u| !hidden(u.host));
    }
    Ok(s)
}

impl Story {
    pub fn apply(&self, rules: &Rules, filling: bool, tally: &mut Tally, edits: &mut Edits) {
        let mut unlink: BTreeSet<usize> = BTreeSet::new();
        let mut release: BTreeSet<usize> = BTreeSet::new();
        for p in &self.paras {
            let matches: Vec<Match> = rules.find(p);
            tally.add(p, &matches, rules);
            for h in p.replace(&matches, rules, Style::Word, edits) {
                let host = &p.hosts[h as usize];
                release.extend(&host.controls);
                unlink.extend(host.field);
            }
        }
        // A control bound to the document's data, or showing its hint, would not keep the new text.
        for c in release {
            self.controls[c].iter().for_each(|r| edits.cut(r.clone()));
        }
        for f in unlink.iter().map(|f| &self.fields[*f]) {
            let merge = f.instruction.trim_start().get(..10).is_some_and(|w| w.eq_ignore_ascii_case("MERGEFIELD"));
            if filling && merge && f.ended && !f.nested {
                f.parts.iter().for_each(|r| edits.cut(r.clone()));
            }
        }
    }
}

/// The data source of a mail merge: Word would ask to run its query when opening each result.
pub fn mail_merge(src: &str) -> Result<Edits> {
    let mut edits = Edits::default();
    walk(src, |ns, name, ev, at| {
        if let (Ns::Word, "mailMerge", Ev::Close { from }) = (ns, name, ev) {
            edits.cut(from..at.end);
        }
        Ok(())
    })?;
    Ok(edits)
}
