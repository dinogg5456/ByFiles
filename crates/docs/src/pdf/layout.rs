//! From loose words to reading order: rows, columns, tables and paragraphs.
use super::doc::{FontInfo, Glyph, Picture, RawPage, Rect};
use super::tables::{Grid, aligned_tables, ruled_tables};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
    pub baseline: f32,
    pub size: f32,
    pub font: Arc<FontInfo>,
    /// Continues the previous word (only the style changes).
    pub glue: bool,
}

/// Words on one line without a wide gap between them.
#[derive(Debug, Clone)]
pub struct Seg {
    pub words: Vec<Word>,
    pub rect: Rect,
    pub baseline: f32,
    pub size: f32,
}

impl Seg {
    pub fn new(words: Vec<Word>) -> Self {
        let rect = words.iter().skip(1).fold(words[0].rect, |r, w| r.union(&w.rect));
        // The size of most characters, so an initial or an exponent does not rule the line.
        let mut sizes: Vec<(f32, usize)> = words.iter().map(|w| (w.size, w.text.len())).collect();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = sizes.iter().map(|s| s.1).sum::<usize>() / 2;
        let mut seen = 0;
        let size = sizes.iter().find(|s| {
            seen += s.1;
            seen > half
        });
        let size = size.or(sizes.last()).map_or(10.0, |s| s.0);
        let baseline = words.iter().find(|w| w.size >= size * 0.9).unwrap_or(&words[0]).baseline;
        Self { words, rect, baseline, size }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for w in &self.words {
            if !w.glue && needs_space(&out, &w.text) {
                out.push(' ');
            }
            out.push_str(&w.text);
        }
        out
    }

    pub fn is_bold(&self) -> bool {
        self.words.iter().all(|w| w.font.bold)
    }
}

/// Chinese and Japanese do not put blanks between words.
pub fn needs_space(before: &str, after: &str) -> bool {
    let cjk = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF);
    match (before.chars().next_back(), after.chars().next()) {
        (Some(a), Some(b)) => !(a.is_whitespace() || cjk(a) && cjk(b)),
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub enum Flow {
    /// Lines of one paragraph, and the horizontal limits of its column.
    Para {
        lines: Vec<Seg>,
        column: (f32, f32),
    },
    Table(Grid),
    Picture(Picture),
}

#[derive(Debug, Clone)]
enum Item {
    Seg(Seg),
    Table(Grid),
    Picture(Picture),
}

impl Item {
    fn rect(&self) -> Rect {
        match self {
            Item::Seg(s) => s.rect,
            Item::Table(t) => t.rect,
            Item::Picture(p) => p.rect,
        }
    }
}

pub fn words_from_glyphs(glyphs: &[Glyph]) -> Vec<Word> {
    let mut out = Vec::new();
    for mut row in rows_by(glyphs.to_vec(), |g| (g.baseline, g.size)) {
        row.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
        // Some programs fake bold by drawing the same letter twice.
        row.dedup_by(|b, a| b.c == a.c && (b.rect.x0 - a.rect.x0).abs() < 0.12 * a.size);
        let line = row.iter().map(|g| g.size).fold(0.0, f32::max);
        let mut prev: Option<Glyph> = None;
        for g in row {
            let gap = prev.as_ref().map(|p| g.rect.x0 - p.rect.x1);
            let spaced = gap.is_none_or(|gap| gap > 0.25 * g.size || (g.space_before && gap > -0.1 * g.size));
            let same = prev.as_ref().is_some_and(|p| p.font == g.font && (p.size - g.size).abs() < 0.5);
            match out.last_mut() {
                Some(w) if !spaced && same => {
                    let w: &mut Word = w;
                    w.text.push(g.c);
                    w.rect = w.rect.union(&g.rect);
                }
                _ => out.push(Word {
                    text: g.c.to_string(),
                    rect: g.rect,
                    baseline: g.baseline,
                    size: if g.size < 0.3 * line { line } else { g.size },
                    font: g.font.clone(),
                    glue: !spaced,
                }),
            }
            prev = Some(g);
        }
    }
    for w in &mut out {
        if w.text.chars().any(is_rtl) {
            w.text = w.text.chars().rev().collect();
        }
    }
    out
}

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Groups whatever shares a baseline, top to bottom.
fn rows_by<T>(mut items: Vec<T>, key: impl Fn(&T) -> (f32, f32)) -> Vec<Vec<T>> {
    items.sort_by(|a, b| key(a).0.total_cmp(&key(b).0));
    let mut rows: Vec<Vec<T>> = Vec::new();
    let mut anchor = (0.0f32, 0.0f32);
    for it in items {
        let (y, size) = key(&it);
        match rows.last_mut() {
            Some(row) if y - anchor.0 <= 0.45 * anchor.1.max(size) => {
                // The biggest text of the row sets the reference.
                if size > anchor.1 * 1.05 {
                    anchor = (y, size);
                }
                row.push(it);
            }
            _ => {
                anchor = (y, size);
                rows.push(vec![it]);
            }
        }
    }
    rows
}

pub fn segments(words: Vec<Word>, rules: &[Rect]) -> Vec<Seg> {
    let mut out = Vec::new();
    for mut row in rows_by(words, |w| (w.baseline, w.size)) {
        row.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
        let mut seg: Vec<Word> = Vec::new();
        for w in row {
            if let Some(p) = seg.last() {
                let (a, b) = (p.rect.x1, w.rect.x0);
                let y = w.baseline - 0.3 * w.size;
                let wall =
                    rules.iter().any(|r| r.x0 == r.x1 && r.x0 >= a - 1.0 && r.x0 <= b + 1.0 && r.y0 <= y && r.y1 >= y);
                if b - a > w.size.max(p.size) || (wall && b > a) {
                    out.push(finish(std::mem::take(&mut seg)));
                }
            }
            seg.push(w);
        }
        if !seg.is_empty() {
            out.push(finish(seg));
        }
    }
    out
}

fn finish(mut words: Vec<Word>) -> Seg {
    let letters = |f: &dyn Fn(char) -> bool| words.iter().flat_map(|w| w.text.chars()).filter(|c| f(*c)).count();
    if letters(&is_rtl) * 2 > letters(&|c| c.is_alphabetic()) && letters(&is_rtl) > 0 {
        words.reverse();
    }
    words[0].glue = false;
    Seg::new(words)
}

/// Reading order of a page.
pub fn page_flow(page: &RawPage, words: Vec<Word>) -> Vec<Flow> {
    let (tables, words) = ruled_tables(&page.rules, words);
    let mut items: Vec<Item> = segments(words, &page.rules).into_iter().map(Item::Seg).collect();
    items.extend(tables.into_iter().map(Item::Table));
    items.extend(page.pictures.iter().cloned().map(Item::Picture));
    let mut out = Vec::new();
    arrange(items, &mut out, 0);
    for text in &page.sideways {
        let word = Word {
            text: text.clone(),
            rect: Rect { x0: 0.0, y0: page.height, x1: page.width, y1: page.height + 10.0 },
            baseline: page.height,
            size: 10.0,
            font: Arc::default(),
            glue: false,
        };
        out.push(Flow::Para { lines: vec![Seg::new(vec![word])], column: (0.0, page.width) });
    }
    out
}

fn arrange(mut items: Vec<Item>, out: &mut Vec<Flow>, depth: u8) {
    if items.is_empty() {
        return;
    }
    items.sort_by(|a, b| a.rect().y0.total_cmp(&b.rect().y0));
    if depth < 12
        && let Some((from, to, x)) = find_gutter(&items)
    {
        let below = items.split_off(to);
        let columns = items.split_off(from);
        arrange(items, out, depth + 1);
        let (left, right) = columns.into_iter().partition(|i: &Item| i.rect().x1 <= x);
        arrange(left, out, depth + 1);
        arrange(right, out, depth + 1);
        arrange(below, out, depth + 1);
        return;
    }
    emit(items, out);
}

/// Finds the longest run of items (sorted by y) split by a blank vertical strip into two columns
/// of prose. Returns the run and the position of the strip.
fn find_gutter(items: &[Item]) -> Option<(usize, usize, f32)> {
    if items.len() < 6 {
        return None;
    }
    let all = items.iter().skip(1).fold(items[0].rect(), |r, i| r.union(&i.rect()));
    let mut best: Option<(f32, usize, usize, f32)> = None;
    let mut x = all.x0 + 0.15 * all.w();
    while x < all.x0 + 0.85 * all.w() {
        let crosses = |i: &Item| i.rect().x0 < x + 4.0 && i.rect().x1 > x - 4.0;
        let mut from = 0;
        while from < items.len() {
            if crosses(&items[from]) {
                from += 1;
                continue;
            }
            let to = (from..items.len()).find(|&i| crosses(&items[i])).unwrap_or(items.len());
            let (l, r): (Vec<&Item>, Vec<&Item>) = items[from..to].iter().partition(|i| i.rect().x1 <= x);
            if prose(&l) && prose(&r) {
                let span = |v: &[&Item]| v.iter().skip(1).fold(v[0].rect(), |a, i| a.union(&i.rect()));
                let (a, b) = (span(&l), span(&r));
                let shared = a.y1.min(b.y1) - a.y0.max(b.y0);
                if shared > 24.0 && best.is_none_or(|b| shared > b.0 + 1.0) {
                    best = Some((shared, from, to, x));
                }
            }
            from = to;
        }
        x += 3.0;
    }
    best.map(|b| (b.1, b.2, b.3))
}

/// At least three lines that look like sentences rather than table cells.
fn prose(items: &[&Item]) -> bool {
    let mut words = Vec::new();
    let mut chars = 0;
    for i in items {
        if let Item::Seg(s) = i {
            words.push(s.words.len());
            chars += s.words.iter().map(|w| w.text.chars().count()).sum::<usize>();
        }
    }
    words.sort_unstable();
    words.len() >= 3 && words[words.len() / 2] >= 3 && chars / words.len() >= 14
}

fn emit(items: Vec<Item>, out: &mut Vec<Flow>) {
    let mut segs: Vec<Seg> = Vec::new();
    let mut others: Vec<Item> = Vec::new();
    for i in items {
        match i {
            Item::Seg(s) => segs.push(s),
            o => others.push(o),
        }
    }
    let column = segs.iter().fold((f32::MAX, f32::MIN), |c, s| (c.0.min(s.rect.x0), c.1.max(s.rect.x1)));
    let (tables, lines) = aligned_tables(segs);
    let mut all: Vec<Item> = lines.into_iter().map(Item::Seg).collect();
    all.extend(tables.into_iter().map(Item::Table));
    all.extend(others);
    all.sort_by(|a, b| a.rect().y0.total_cmp(&b.rect().y0));
    let leading = usual_leading(&all);
    let mut para: Vec<Seg> = Vec::new();
    let flush = |p: &mut Vec<Seg>, out: &mut Vec<Flow>| {
        if !p.is_empty() {
            out.push(Flow::Para { lines: std::mem::take(p), column });
        }
    };
    for i in all {
        match i {
            Item::Seg(s) => {
                if para.last().is_some_and(|last| !continues(last, &s, para.len(), column, leading)) {
                    flush(&mut para, out);
                }
                para.push(s);
            }
            Item::Table(t) => {
                flush(&mut para, out);
                out.push(Flow::Table(t));
            }
            Item::Picture(p) => {
                flush(&mut para, out);
                out.push(Flow::Picture(p));
            }
        }
    }
    flush(&mut para, out);
}

/// Usual distance between baselines, relative to the text size.
fn usual_leading(items: &[Item]) -> f32 {
    let segs: Vec<&Seg> = items.iter().filter_map(|i| if let Item::Seg(s) = i { Some(s) } else { None }).collect();
    let mut d: Vec<f32> = segs
        .windows(2)
        .map(|w| (w[1].baseline - w[0].baseline) / w[0].size.max(1.0))
        .filter(|d| (0.8..2.2).contains(d))
        .collect();
    d.sort_by(f32::total_cmp);
    d.get(d.len() / 3).copied().unwrap_or(1.25)
}

fn continues(last: &Seg, next: &Seg, lines: usize, column: (f32, f32), leading: f32) -> bool {
    let delta = (next.baseline - last.baseline) / last.size.max(1.0);
    if delta <= 0.0 || delta > (leading * 1.22).min(2.2) {
        return false;
    }
    if (next.size / last.size - 1.0).abs() > 0.12 || last.is_bold() != next.is_bold() {
        return false;
    }
    if list_marker(&next.text()).is_some() {
        return false;
    }
    // The next word would have fitted: the author ended the paragraph there.
    if last.rect.x1 + next.words[0].rect.w() + 0.4 * last.size < column.1 {
        return false;
    }
    // An indented line starts a paragraph, except the hanging indent of a list item.
    !(next.rect.x0 > last.rect.x0 + 0.9 * last.size && !(lines == 1 && list_marker(&last.text()).is_some()))
}

/// Splits "• text" or "3. text" into its marker (`None` for bullets) and the rest.
pub fn list_marker(text: &str) -> Option<(Option<u32>, &str)> {
    let first = text.chars().next()?;
    let rest = &text[first.len_utf8()..];
    if "•◦▪●○■□‣⁃∙·\u{f0b7}\u{f0a7}\u{f0d8}".contains(first) && !rest.trim().is_empty() {
        return Some((None, rest.trim_start()));
    }
    if "-–*".contains(first) && rest.starts_with(' ') {
        return Some((None, rest.trim_start()));
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        let after = &text[digits..];
        if let Some(r) = after.strip_prefix(['.', ')'])
            && r.starts_with(' ')
            && !r.trim().is_empty()
        {
            return Some((Some(text[..digits].parse().ok()?), r.trim_start()));
        }
    }
    None
}
