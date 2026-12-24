//! Reads the value at a place of a page, which may be longer or shorter than the one in the example.
use super::label::{Hit, known};
use super::page::Page;
use super::values::{Hints, find_dates, fold, is_currency, parse_number};
use crate::pdf::Rect;
use byfiles_core::FieldKind;
use std::ops::Range;

#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub words: Vec<usize>,
    pub text: String,
    pub value: String,
    /// It is of the kind expected.
    pub fits: bool,
    pub sure: bool,
    /// It starts right after its label.
    pub after_label: bool,
    /// Other figures in its line or its column could be taken for it.
    pub crowded: bool,
}

/// Share of the shorter one that both have in common.
fn shared(a: (f32, f32), b: (f32, f32)) -> f32 {
    let common = a.1.min(b.1) - a.0.max(b.0);
    common / (a.1 - a.0).min(b.1 - b.0).max(0.1)
}

fn across(a: &Rect, b: &Rect) -> f32 {
    shared((a.x0, a.x1), (b.x0, b.x1))
}

/// The value keeps one side, or its middle, where the example had it.
fn aligned(page: &Page, r: &Rect, place: &Rect) -> bool {
    let slack = 0.03 * page.w;
    r.x0 >= place.x0 - slack && r.x0 <= place.x1
        || r.x1 <= place.x1 + slack && r.x1 >= place.x0
        || ((r.x0 + r.x1) - (place.x0 + place.x1)).abs() < 2.0 * slack
}

pub fn value(page: &Page, label: Option<&Hit>, place: &Rect, kind: FieldKind, hints: &Hints) -> Reading {
    // Segments of each row, without the label and what comes before it.
    let mut rows: Vec<Vec<Range<usize>>> = Vec::new();
    let beside = label.filter(|l| {
        let middle = (l.r.y0 + l.r.y1) / 2.0;
        let slack = 0.4 * l.r.h();
        (place.y0 - slack..=place.y1 + slack).contains(&middle) && place.x1 > l.r.x1
    });
    let line = |s: &Rect, slack: f32| {
        let middle = (s.y0 + s.y1) / 2.0;
        (place.y0 - slack * s.h()..=place.y1 + slack * s.h()).contains(&middle)
    };
    let collect = |slack: f32| {
        let mut rows: Vec<Vec<Range<usize>>> = Vec::new();
        for row in &page.rows {
            let mut list = Vec::new();
            for s in &page.segs[row.clone()] {
                let mut words = s.words.clone();
                let own = beside.is_some_and(|l| shared((s.r.y0, s.r.y1), (l.r.y0, l.r.y1)) > 0.5);
                if !own && (beside.is_some() && kind != FieldKind::Text || !line(&s.r, slack)) {
                    continue;
                }
                if let Some(l) = label {
                    if own && s.r.x1 <= l.r.x0 {
                        continue;
                    }
                    if words.contains(&(l.words.end - 1)) {
                        if beside.is_none() {
                            continue;
                        }
                        words.start = l.words.end;
                    } else if words.contains(&l.words.start) {
                        continue;
                    }
                }
                while words.start < words.end && fold(&page.words[words.start].text).is_empty() && {
                    let t = page.words[words.start].text.as_str();
                    !is_currency(t) && !matches!(t, "-" | "−" | "(")
                } {
                    words.start += 1;
                }
                if !words.is_empty() {
                    list.push(words);
                }
            }
            if !list.is_empty() {
                rows.push(list);
            }
        }
        rows
    };
    for slack in [0.0, 0.5] {
        rows = collect(slack);
        if !rows.is_empty() {
            break;
        }
    }
    let middle = (place.y0 + place.y1) / 2.0;
    let far = |row: &Vec<Range<usize>>| {
        let r = page.bounds(row[0].clone());
        ((r.y0 + r.y1) / 2.0 - middle).abs()
    };
    let mut out = match kind {
        FieldKind::Text => text(page, &rows, place, label, beside.is_some()),
        _ => {
            rows.sort_by(|a, b| far(a).total_cmp(&far(b)));
            let found = rows.iter().map(|row| figure(page, row, place, kind, hints, beside.is_some()));
            let mut found: Vec<Reading> = found.filter(|r| !r.words.is_empty()).collect();
            let fit = found.iter().position(|r| r.fits).unwrap_or(0);
            if found.is_empty() { Reading::default() } else { found.swap_remove(fit) }
        }
    };
    out.after_label = beside.is_some_and(|l| out.words.first().is_some_and(|w| *w == l.words.end));
    // A currency without cents where the rest have them: recognition may have lost the point.
    if page.is_scan() && kind == FieldKind::Number && hints.has_cents() {
        out.sure &= parse_number(&out.text, hints).is_some_and(|n| n.cents);
    }
    out
}

struct Figure {
    words: Range<usize>,
    text: String,
    value: String,
    sure: bool,
}

fn numbers(page: &Page, seg: Range<usize>, hints: &Hints, out: &mut Vec<Figure>) {
    const LONGEST: usize = 8;
    let mut i = seg.start;
    while i < seg.end {
        let mut hit = None;
        let mut digits = false;
        for end in i + 1..=(i + LONGEST).min(seg.end) {
            let w = &page.words[end - 1].text;
            let digit = w.contains(|c: char| c.is_ascii_digit());
            // Two figures with a wide blank are two values.
            if end - 1 > i && page.gap(end - 1) > 0.45 && digit && digits {
                break;
            }
            digits |= digit;
            let text = page.text(i..end);
            if let Some(n) = parse_number(&text, hints) {
                hit = Some(Figure { words: i..end, text, value: n.value, sure: n.sure });
            }
        }
        match hit {
            Some(f) => {
                i = f.words.end;
                out.push(f);
            }
            None => i += 1,
        }
    }
}

fn dates(page: &Page, seg: Range<usize>, hints: &Hints, out: &mut Vec<Figure>) {
    let text = page.text(seg.clone());
    for (place, date) in find_dates(&text) {
        // Where each word falls in the text.
        let ends: Vec<usize> = seg.clone().map(|i| page.text(seg.start..i + 1).len()).collect();
        let first = ends.iter().position(|e| *e > place.start).unwrap_or(0);
        let last = ends.iter().position(|e| *e >= place.end).unwrap_or(ends.len() - 1);
        let (value, sure) = date.resolve(hints);
        let words = seg.start + first..seg.start + last + 1;
        out.push(Figure { words, text: text[place].to_string(), value, sure });
    }
}

/// The number or date of a row that sits at `place`.
fn figure(page: &Page, row: &[Range<usize>], place: &Rect, kind: FieldKind, hints: &Hints, beside: bool) -> Reading {
    let mut all = Vec::new();
    for seg in row {
        match kind {
            FieldKind::Date => dates(page, seg.clone(), hints, &mut all),
            _ => numbers(page, seg.clone(), hints, &mut all),
        }
    }
    let rect = |f: &Figure| page.bounds(f.words.clone());
    let here: Vec<usize> = (0..all.len()).filter(|&i| across(&rect(&all[i]), place) > 0.3).collect();
    let middle = (place.x0 + place.x1) / 2.0;
    let far = |i: &usize| {
        let r = rect(&all[*i]);
        ((r.x0 + r.x1) / 2.0 - middle).abs().min((r.x1 - place.x1).abs())
    };
    let nearest = |list: &[usize]| list.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
    let everything: Vec<usize> = (0..all.len()).collect();
    // A word that breaks the kind, such as "1.2O4,50", covers the place better than a figure aside.
    let covered = row.iter().flat_map(|s| s.clone()).any(|i| {
        let w = &page.words[i];
        across(&w.r, place) > 0.3
            && w.text.contains(|c: char| c.is_ascii_digit())
            && !all.iter().any(|f| f.words.contains(&i))
    });
    let (chosen, placed) = match nearest(&here) {
        Some(i) => (Some(i), here.len() == 1 && !covered),
        None if beside && !covered => (nearest(&everything), false),
        None => (None, false),
    };
    if let Some(i) = chosen {
        let r = rect(&all[i]);
        let crowded = if beside { all.len() > 1 } else { figure_under(page, &r) };
        let f = all.swap_remove(i);
        let sure = f.sure && placed && aligned(page, &r, place) && whole(page, &f.words);
        return Reading {
            words: f.words.collect(),
            text: f.text,
            value: f.value,
            fits: true,
            sure,
            crowded,
            ..Default::default()
        };
    }
    // Something else is printed there.
    let words = row.iter().flat_map(|s| {
        let touch = s.clone().any(|i| across(&page.words[i].r, place) > 0.3);
        if touch { s.clone() } else { 0..0 }
    });
    let words: Vec<usize> = words.collect();
    let text = page.text(words.iter().copied());
    if text.ends_with(':') {
        return Reading::default();
    }
    Reading { value: text.clone(), text, words, ..Default::default() }
}

/// Whether the column goes on with another figure, as in the lines of a table.
fn figure_under(page: &Page, r: &Rect) -> bool {
    page.words.iter().any(|w| {
        let down = w.r.y0 - r.y1;
        across(&w.r, r) > 0.3
            && down > -0.3 * r.h()
            && down < 1.5 * r.h()
            && w.text.contains(|c: char| c.is_ascii_digit())
    })
}

/// Not a piece of something longer: "12-34 567,00", "A 12".
fn whole(page: &Page, words: &Range<usize>) -> bool {
    let seg = &page.segs[page.words[words.start].seg].words;
    let odd = |i: usize| {
        let t = &page.words[i].text;
        t.contains(|c: char| c.is_ascii_digit()) && t.contains(char::is_alphabetic)
            || matches!(t.as_str(), "-" | "/" | "." | ",")
    };
    !(words.start > seg.start && page.gap(words.start) < 0.45 && odd(words.start - 1)
        || words.end < seg.end && page.gap(words.end) < 0.45 && odd(words.end))
}

fn text(page: &Page, rows: &[Vec<Range<usize>>], place: &Rect, label: Option<&Hit>, beside: bool) -> Reading {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut sure = true;
    for row in rows {
        let rect = |s: &Range<usize>| page.bounds(s.clone());
        let inside = |s: &Range<usize>| {
            let r = rect(s);
            (place.x0..=place.x1).contains(&((r.x0 + r.x1) / 2.0)) && across(&r, place) > 0.5
        };
        let mut chosen: Vec<Range<usize>> = row.iter().filter(|s| inside(s)).cloned().collect();
        if chosen.is_empty() {
            let touch = |s: &&Range<usize>| across(&rect(s), place) > 0.3;
            let best =
                row.iter().filter(touch).max_by(|a, b| across(&rect(a), place).total_cmp(&across(&rect(b), place)));
            chosen.extend(best.cloned());
        }
        for s in chosen {
            let (words, certain) = phrase(page, s, place);
            let Some(words) = words else { continue };
            let r = rect(&words);
            // Cut by the edge of the sheet.
            sure &= r.x0 > 0.01 * page.w && r.x1 < 0.985 * page.w;
            let touching = label.is_some_and(|l| beside && words.start == l.words.end);
            sure &= certain && (touching || aligned(page, &r, place));
            // The next label, when the value is not there: "Fecha 12/03/2026".
            let first = page.text(words.start..(words.start + 1));
            sure &= !(known(&first) && words.len() <= 4);
            // Something printed against it may be the rest of the value.
            let last = &page.words[words.end - 1];
            sure &= !page.words.iter().any(|w| {
                let gap = w.r.x0 - r.x1;
                w.seg != last.seg
                    && shared((w.r.y0, w.r.y1), (r.y0, r.y1)) > 0.5
                    && (-w.r.w()..0.7 * last.size).contains(&gap)
            });
            lines.push(words.collect());
        }
    }
    let words: Vec<usize> = lines.into_iter().flatten().collect();
    let text = super::paragraph(page, &words);
    let text = text.trim().to_string();
    let empty = fold(&text).is_empty();
    if empty {
        return Reading::default();
    }
    Reading { value: text.clone(), text, words, fits: true, sure, ..Default::default() }
}

/// The part of a segment that is the value at `place`: up to the next label, "Ana Ruiz  Fecha: ...".
fn phrase(page: &Page, seg: Range<usize>, place: &Rect) -> (Option<Range<usize>>, bool) {
    let Some(seed) = seg.clone().find(|&i| across(&page.words[i].r, place) > 0.3) else { return (None, false) };
    let ends_label = |i: usize| page.words[i].text.ends_with(':') && page.words[i].text.chars().count() > 1;
    if ends_label(seg.end - 1) && seg.len() <= 4 && known(&page.text(seg.clone())) {
        return (None, false);
    }
    let start = (seg.start..seed).rev().find(|&i| ends_label(i)).map_or(seg.start, |i| i + 1);
    let Some(colon) = (seed..seg.end).find(|&i| ends_label(i)) else {
        return (Some(start..seg.end), start == seg.start);
    };
    if colon == seed {
        // The place falls on another label.
        return (None, false);
    }
    // Where the label starts is only a guess: at its known words, or after the widest blank.
    let known_from = (seed + 1..=colon).rev().take_while(|&i| known(&page.words[i].text)).last();
    let widest = (seed + 1..=colon).max_by(|&a, &b| page.gap(a).total_cmp(&page.gap(b)));
    let cut = known_from.or(widest).unwrap_or(colon);
    (Some(start..cut), false)
}
