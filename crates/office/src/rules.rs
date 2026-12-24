//! Finds the texts of the rules in one pass: at each place the longest one wins, and what a rule
//! writes is never searched again.
use crate::text::{Para, STOP};
use byfiles_core::{ConvertError, ReplaceRule, ReplaceSample, Result};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

struct Rule {
    find: Vec<char>,
    replace: String,
    whole: bool,
}

pub struct Rules {
    rules: Vec<Rule>,
    /// Rules by first character, longest first: the ones that respect case, and the others.
    exact: HashMap<char, Vec<usize>>,
    folded: HashMap<char, Vec<usize>>,
}

/// Units `from..to` of a paragraph.
#[derive(Debug, Clone, Copy)]
pub struct Match {
    pub from: usize,
    pub to: usize,
    pub rule: usize,
}

/// What people type and what Office stores differ in these.
fn plain(c: char) -> char {
    match c {
        '\u{A0}' | '\u{202F}' => ' ',
        '\u{2011}' => '-',
        '\u{2018}'..='\u{201B}' => '\'',
        '\u{201C}'..='\u{201F}' => '"',
        c => c,
    }
}

fn fold(c: char) -> char {
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some('ς'), None) => 'σ',
        (Some(l), None) => l,
        _ => c,
    }
}

fn hidden(c: char) -> bool {
    c == '\r' || c == '\u{AD}'
}

fn lines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

impl Rules {
    pub fn new(rules: &[ReplaceRule]) -> Result<Self> {
        let mut out = Self { rules: Vec::new(), exact: HashMap::new(), folded: HashMap::new() };
        for r in rules {
            let find: Vec<char> = lines(&r.find)
                .nfc()
                .filter(|c| !hidden(*c) && (*c >= ' ' || matches!(c, '\n' | '\t')))
                .map(plain)
                .map(|c| if r.match_case { c } else { fold(c) })
                .collect();
            let Some(&first) = find.first() else {
                return Err(ConvertError::InvalidOption("the text to find is empty".into()));
            };
            let map = if r.match_case { &mut out.exact } else { &mut out.folded };
            map.entry(first).or_default().push(out.rules.len());
            let replace = lines(&r.replace)
                .chars()
                .filter(|c| (*c >= ' ' || matches!(c, '\n' | '\t')) && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
                .collect();
            out.rules.push(Rule { find, replace, whole: r.whole_word });
        }
        for list in out.exact.values_mut().chain(out.folded.values_mut()) {
            list.sort_by_key(|i| std::cmp::Reverse(out.rules[*i].find.len()));
        }
        Ok(out)
    }

    pub fn replacement(&self, m: &Match) -> &str {
        &self.rules[m.rule].replace
    }

    pub fn find(&self, para: &Para) -> Vec<Match> {
        let seen: Vec<usize> = (0..para.units.len()).filter(|i| !hidden(para.units[*i].ch)).collect();
        let exact: Vec<char> = seen.iter().map(|i| plain(para.units[*i].ch)).collect();
        let folded: Vec<char> = exact.iter().map(|c| fold(*c)).collect();
        let mut out = Vec::new();
        let mut at = 0;
        while at < seen.len() {
            let hit = |map: &HashMap<char, Vec<usize>>, text: &[char]| {
                let list = map.get(&text[at])?;
                list.iter().copied().find(|r| {
                    let r = &self.rules[*r];
                    text[at..].starts_with(&r.find) && (!r.whole || whole(text, at, at + r.find.len()))
                })
            };
            let best = match (hit(&self.exact, &exact), hit(&self.folded, &folded)) {
                (Some(a), Some(b)) => {
                    let (x, y) = (self.rules[a].find.len(), self.rules[b].find.len());
                    Some(if x > y || (x == y && a < b) { a } else { b })
                }
                (a, b) => a.or(b),
            };
            let Some(rule) = best else {
                at += 1;
                continue;
            };
            let end = at + self.rules[rule].find.len();
            out.push(Match { from: seen[at], to: seen[end - 1] + 1, rule });
            at = end;
        }
        out
    }

    /// The match with some words around it.
    pub fn sample(&self, para: &Para, m: &Match) -> ReplaceSample {
        const AROUND: usize = 40;
        let text = |from: usize, to: usize| -> String {
            para.units[from..to].iter().map(|u| u.ch).filter(|c| !hidden(*c)).collect()
        };
        let flat = |s: String| s.replace(['\n', '\t', STOP], " ");
        let start = m.from.saturating_sub(AROUND);
        let mut before = flat(text(start, m.from));
        if start > 0
            && let Some(cut) = before.find(' ')
        {
            before.drain(..=cut);
        }
        let end = (m.to + AROUND).min(para.units.len());
        let mut after = flat(text(m.to, end));
        if end < para.units.len()
            && let Some(cut) = after.rfind(' ')
        {
            after.truncate(cut);
        }
        ReplaceSample { before, found: text(m.from, m.to), replaced: self.replacement(m).into(), after }
    }
}

/// No letter or digit goes on past either end. An end that is a symbol needs no limit: "C++".
fn whole(text: &[char], from: usize, to: usize) -> bool {
    let word = |i: usize| text.get(i).is_some_and(|c| c.is_alphanumeric());
    !(from > 0 && word(from) && word(from - 1)) && !(word(to - 1) && word(to))
}
