//! Reads chosen data from documents that look like an example, and facts to name files.
mod facts;
mod label;
mod page;
mod read;
mod values;

use crate::DocsConfig;
use crate::native;
use byfiles_core::{
    Anchor, Area, Certainty, ConvertError, ConvertOptions, ExtractField, ExtractedValue, Family, FieldKind, JobCtx,
    LearnedField, NameFacts, Result, detect_format,
};
use label::Label;
use page::{Page, Source};
use read::Reading;
use std::path::Path;
use values::{Hints, find_dates, parse_number};

/// `path` is a PDF or a picture; scans go through OCR.
pub fn learn_field(
    cfg: &DocsConfig,
    path: &Path,
    area: Area,
    password: Option<&str>,
    ctx: &JobCtx,
) -> Result<LearnedField> {
    let mut src = Source::open(cfg, path, password, ctx)?;
    let number = check_area(&area, src.pages)?;
    src.load(number, true)?;
    if src.get(number).is_some_and(|p| p.inside(&p.level(&area)).is_empty()) {
        src.force_ocr(number)?;
    }
    ctx.check()?;
    let Some(page) = src.get(number) else { return Ok(LearnedField::default()) };
    let rect = page.level(&area);
    let mut value = page.inside(&rect);
    // The box may take the label in: "Total: 1.234".
    let inner = inner_label(page, &value);
    if let Some(l) = &inner {
        value.retain(|i| !l.words.contains(i));
    }
    let text = paragraph(page, &value);
    if text.is_empty() {
        return Ok(LearnedField::default());
    }
    let label = inner.or_else(|| label::learn(page, &rect, &value));
    let anchor = label.as_ref().map(|l| {
        let r = page.bounds(l.words.clone());
        Anchor { text: l.text.clone(), dx: (rect.x0 - r.x0) / page.w, dy: (rect.y0 - r.y0) / page.h }
    });
    let name = label.filter(|l| l.named).map(|l| l.text);
    let mut text = text;
    let mut kind = kind_of(&text, name.as_deref(), &page.hints);
    if page.is_scan() && kind == FieldKind::Text && label::has_digit(&text) {
        // "06/1112027" was a date: a second look may tell.
        let again = src.read_again(number, &page.bounds(value.iter().copied()))?.unwrap_or_default();
        let other = kind_of(&again, name.as_deref(), &page.hints);
        if other != FieldKind::Text {
            (text, kind) = (again, other);
        } else if [&text, &again].iter().any(|t| misread_date(t)) {
            kind = FieldKind::Date;
        }
    }
    Ok(LearnedField { text, kind, anchor, name })
}

/// One value per field, in order. `path` is a PDF or a picture.
pub fn extract_fields(
    cfg: &DocsConfig,
    path: &Path,
    fields: &[ExtractField],
    password: Option<&str>,
    ctx: &JobCtx,
) -> Result<Vec<ExtractedValue>> {
    let mut src = Source::open(cfg, path, password, ctx)?;
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let pages = src.pages;
    let home = |f: &ExtractField| (f.area.page.max(1) as usize - 1).min(pages - 1);
    for f in fields {
        src.load(home(f), true)?;
    }
    // Text costs little, and another "Total" further on would make the first one doubtful.
    for p in (0..pages).take(40) {
        src.load(p, false)?;
    }
    let mut out = Vec::new();
    for (n, f) in fields.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.5 + 0.5 * n as f32 / fields.len() as f32, "reading");
        out.push(extract(&mut src, f, home(f), ctx)?);
    }
    Ok(out)
}

/// Reads PDF, pictures, docx, txt, html, md and epub; other formats are `Unsupported`.
pub fn name_facts(cfg: &DocsConfig, path: &Path, password: Option<&str>, ctx: &JobCtx) -> Result<NameFacts> {
    const PAGES: usize = 3;
    let format = detect_format(path).ok_or_else(|| ConvertError::Unsupported("unknown format".into()))?;
    if format.id == "pdf" || format.family == Family::Image && format.id != "svg" {
        let mut src = Source::open(cfg, path, password, ctx)?;
        src.load(0, true)?;
        for p in 1..src.pages.min(PAGES) {
            src.load(p, false)?;
        }
        let mut facts = read_facts(&src);
        // An invoice in several scanned pages has its total on a later one.
        for p in 1..src.pages.min(PAGES) {
            if facts.total.is_none() && src.get(p).is_none() && facts.kind.as_deref().is_some_and(facts::has_total) {
                src.load(p, true)?;
                facts = read_facts(&src);
            }
        }
        return Ok(facts);
    }
    if !matches!(format.id, "docx" | "txt" | "html" | "md" | "epub") {
        return Err(ConvertError::Unsupported(format!("{}: its text cannot be read", format.id)));
    }
    let doc = native::load(cfg, path, format.id, &ConvertOptions::default(), false, ctx)?;
    ctx.check()?;
    let mut facts = facts::read(&[&Page::from_doc(&doc)]);
    if let Some(t) = doc.title.filter(|t| format.id != "docx" && !t.trim().is_empty())
        && (facts.title.is_none() || format.id == "epub")
    {
        facts.title = Some(t.trim().to_string());
    }
    Ok(facts)
}

fn read_facts(src: &Source) -> NameFacts {
    let mut facts = facts::read(&(0..src.pages.min(3)).filter_map(|p| src.get(p)).collect::<Vec<_>>());
    if src.get(0).is_some_and(|p| src.loses_accents(0, &p.hints)) {
        // A misspelt name in a file is worse than none.
        facts.issuer = facts.issuer.filter(|t| !has_name(t));
        facts.title = facts.title.filter(|t| !has_name(t));
    }
    facts
}

/// The page of the area, from zero.
fn check_area(a: &Area, pages: usize) -> Result<usize> {
    // Rounding in the interface may go a hair past the edge.
    let edge = -0.002..1.002;
    let ends = [a.x, a.y, a.x + a.width, a.y + a.height];
    if !ends.iter().all(|v| edge.contains(v)) || a.width <= 0.0 || a.height <= 0.0 {
        return Err(ConvertError::InvalidOption("the area is empty or leaves the page".into()));
    }
    (a.page as usize)
        .checked_sub(1)
        .filter(|p| *p < pages)
        .ok_or_else(|| ConvertError::InvalidOption(format!("page {}: the document has {pages} page(s)", a.page)))
}

fn inner_label(page: &Page, value: &[usize]) -> Option<Label> {
    let row = page.words[*value.first()?].row;
    let line: Vec<usize> = value.iter().copied().filter(|&i| page.words[i].row == row).collect();
    let text = |i: usize| page.words[i].text.as_str();
    let colon = line.iter().position(|&i| text(i).ends_with(':'));
    let end = match colon {
        Some(c) if c < 6 => c + 1,
        _ => {
            // Without a colon only a known label before a figure is clear enough.
            let n = line.iter().position(|&i| label::has_digit(text(i)) || values::is_currency(text(i)))?;
            let words = page.text(line[..n].iter().copied());
            if n == 0 || !label::known(&words) || find_dates(&page.text(line.iter().copied())).len() == 1 && n > 3 {
                return None;
            }
            n
        }
    };
    if end >= value.len() || line[end - 1] + 1 - line[0] != end {
        return None;
    }
    let words = line[0]..line[end - 1] + 1;
    let text = label::clean(&page.text(words.clone()));
    (values::fold(&text).len() >= 2).then_some(Label { words, text, named: true })
}

/// Lines stay apart, as in an address, unless the text clearly goes on.
fn paragraph(page: &Page, words: &[usize]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < words.len() {
        let row = page.words[words[at]].row;
        let end = at + words[at..].iter().take_while(|&&i| page.words[i].row == row).count();
        let line = page.text(words[at..end].iter().copied());
        if !out.is_empty() {
            let goes_on = line.starts_with(char::is_lowercase) || out.ends_with([',', '-']);
            out.push(if goes_on { ' ' } else { '\n' });
        }
        out.push_str(&line);
        at = end;
    }
    out
}

fn kind_of(text: &str, name: Option<&str>, hints: &Hints) -> FieldKind {
    if let [(place, _)] = &find_dates(text)[..] {
        let rest = text[..place.start].chars().chain(text[place.end..].chars());
        if rest.filter(|c| c.is_alphabetic()).count() <= 20 {
            return FieldKind::Date;
        }
    }
    let amount = name.is_some_and(label::is_amount);
    match parse_number(text, hints) {
        // Only digits, or "12.345.678" after "NIT", is an identifier unless the label says it is an amount.
        Some(n) if amount || n.unit || !n.plain && !name.is_some_and(label::is_identifier) => FieldKind::Number,
        _ => FieldKind::Text,
    }
}

struct Candidate {
    page: usize,
    cost: f32,
    /// The label is complete and certain.
    clear: bool,
    reading: Reading,
}

fn candidates(src: &Source, f: &ExtractField, home: usize, hints: &Hints) -> Vec<Candidate> {
    let Some(anchor) = &f.anchor else { return Vec::new() };
    let mut out = Vec::new();
    for n in 0..src.pages {
        let Some(page) = src.get(n) else { continue };
        // A copy on its side may come from an example that was not.
        let mut areas = vec![page.level(&f.area)];
        if page.is_turned() {
            areas.push(page.level_upright(&f.area));
        }
        for hit in label::find(page, &anchor.text) {
            let far = |a: &crate::pdf::Rect| {
                let dx = (a.x0 - hit.r.x0) / page.w - anchor.dx;
                let dy = (a.y0 - hit.r.y0) / page.h - anchor.dy;
                3.0 * dx.abs() + dy.abs()
            };
            let Some(area) = areas.iter().min_by(|a, b| far(a).total_cmp(&far(b))) else { continue };
            let (x, y) = (hit.r.x0 + anchor.dx * page.w, hit.r.y0 + anchor.dy * page.h);
            let moved = crate::pdf::Rect { x0: x, y0: y, x1: x + area.w(), y1: y + area.h() };
            let reading = read::value(page, Some(&hit), &moved, f.kind, hints);
            let across = ((area.x0 - hit.r.x0) / page.w - anchor.dx).abs();
            let down = ((area.y0 - hit.r.y0) / page.h - anchor.dy).abs();
            // Among several figures only the place tells which one it is, so the label must not have moved
            // sideways; nor down when the value is under it.
            let beside = anchor.dy.abs() < 0.8 * hit.r.h() / page.h;
            let lost = reading.crowded && (across > 0.03 || !beside && down > 0.03);
            let mut cost = far(area) + 0.15 * n.abs_diff(home).min(2) as f32;
            cost += if hit.alone { 0.0 } else { 0.6 } + if hit.exact { 0.0 } else { 0.3 };
            cost += match (reading.words.is_empty(), reading.fits) {
                (true, _) => 1.2,
                (_, false) => 1.0,
                _ => 0.0,
            };
            // What follows the label of a name is the name itself.
            let clear = (hit.alone || f.kind == FieldKind::Text && reading.after_label) && !lost;
            out.push(Candidate { page: n, cost, clear, reading });
        }
    }
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    out
}

fn extract(src: &mut Source, f: &ExtractField, home: usize, ctx: &JobCtx) -> Result<ExtractedValue> {
    const MAX_OCR: usize = 6;
    let mut hints = Hints::default();
    (0..src.pages).filter_map(|p| src.get(p)).for_each(|p| hints.merge(&p.hints));
    let mut found = candidates(src, f, home, &hints);
    let good = |c: &[Candidate]| c.first().is_some_and(|c| c.cost < 0.6 && c.reading.fits);
    // Other scanned pages: the last one first, where totals are.
    if f.anchor.is_some() {
        let mut others: Vec<usize> = (0..src.pages).filter(|p| src.get(*p).is_none()).collect();
        others.sort_by_key(|p| if *p == src.pages - 1 { 0 } else { p.abs_diff(home) });
        for p in others.into_iter().take(MAX_OCR) {
            let last_amount = f.kind == FieldKind::Number && p == src.pages - 1;
            if good(&found) && !last_amount {
                break;
            }
            src.load(p, true)?;
            if let Some(p) = src.get(p) {
                hints.merge(&p.hints);
            }
            found = candidates(src, f, home, &hints);
        }
    }
    ctx.check()?;
    let Some(best) = found.first() else {
        // Nothing to hold on to: the same place as in the example, and never certain.
        let Some(page) = src.get(home) else { return Ok(ExtractedValue::default()) };
        let mut r = read::value(page, None, &page.level(&f.area), f.kind, &hints);
        if !r.fits && page.is_scan() {
            second_look(src, home, &mut r, f.kind, &hints)?;
        }
        return Ok(finish(page, home, r, Certainty::Doubt));
    };
    let Some(page) = src.get(best.page) else { return Ok(ExtractedValue::default()) };
    let mut reading = best.reading.clone();
    if reading.words.is_empty() {
        return Ok(ExtractedValue::default());
    }
    // The same label with another value, about as likely.
    let rival = found[1..].iter().any(|c| {
        let close = c.cost - best.cost < 0.25 && best.cost > 0.02 || c.page != best.page && f.kind == FieldKind::Number;
        c.clear && c.reading.fits && c.reading.value != reading.value && close
    });
    if !reading.fits && page.is_scan() {
        second_look(src, best.page, &mut reading, f.kind, &hints)?;
    }
    let mut sure = best.clear && best.cost < 0.75 && !rival && reading.fits && reading.sure;
    if sure && page.is_scan() {
        let misspelt = f.kind == FieldKind::Text && has_name(&reading.text) && src.loses_accents(best.page, &hints);
        sure = !misspelt && confirmed(src, best.page, &reading, f.kind, &hints)?;
    }
    Ok(finish(page, best.page, reading, if sure { Certainty::Sure } else { Certainty::Doubt }))
}

/// Whether the text has words that could carry accents, unlike "FEV 7592".
fn has_name(text: &str) -> bool {
    let word = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count() >= 4 && !label::has_digit(w);
    !label::has_digit(text) || text.split_whitespace().any(word)
}

#[test]
fn names_and_codes() {
    for t in ["Ferreteria El Tornillo", "Luz Gil", "Hotel 5 Estrellas"] {
        assert!(has_name(t), "{t}");
    }
    for t in ["FEV 7592", "2026-0457", "B-12345678"] {
        assert!(!has_name(t), "{t}");
    }
}

/// Whether recognising only the value gives the same.
fn confirmed(src: &Source, page: usize, r: &Reading, kind: FieldKind, hints: &Hints) -> Result<bool> {
    let Some(p) = src.get(page) else { return Ok(false) };
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for &i in &r.words {
        match rows.last_mut() {
            Some(row) if p.words[row[0]].row == p.words[i].row => row.push(i),
            _ => rows.push(vec![i]),
        }
    }
    let mut again = Vec::new();
    for row in rows {
        match src.read_again(page, &p.bounds(row.iter().copied()))? {
            Some(t) => again.push(t),
            None => return Ok(false),
        }
    }
    let again = again.join(" ");
    Ok(match kind {
        FieldKind::Number => parse_number(&again, hints).is_some_and(|n| n.value == r.value),
        FieldKind::Date => find_dates(&again).iter().any(|d| d.1.resolve(hints).0 == r.value),
        FieldKind::Text => again.split_whitespace().eq(r.text.split_whitespace()) && !confusable(&r.text),
    })
}

/// Recognition failed to give a number or a date: at another size it may come out right. It stays in doubt.
fn second_look(src: &Source, page: usize, r: &mut Reading, kind: FieldKind, hints: &Hints) -> Result<()> {
    let Some(p) = src.get(page).filter(|_| !r.words.is_empty()) else { return Ok(()) };
    let again = src.read_again(page, &p.bounds(r.words.iter().copied()))?.unwrap_or_default();
    let value = match kind {
        FieldKind::Number => parse_number(&again, hints).map(|n| n.value),
        FieldKind::Date => find_dates(&again).first().map(|d| d.1.resolve(hints).0),
        FieldKind::Text => None,
    };
    if let Some(v) = value {
        (r.text, r.value) = (again, v);
    }
    Ok(())
}

/// "24/0112027" and "1310712027": a slash read as a one.
fn misread_date(text: &str) -> bool {
    let mut c: Vec<char> = text.trim().chars().collect();
    if c.len() != 10
        || !c.iter().all(|c| c.is_ascii_digit() || *c == '/')
        || ![2, 5].iter().all(|&i| "1/".contains(c[i]))
    {
        return false;
    }
    if (c[2], c[5]) == ('/', '/') {
        return false;
    }
    (c[2], c[5]) = ('/', '/');
    let year: String = c[6..].iter().collect();
    ("1950".."2100").contains(&year.as_str()) && !find_dates(&c.iter().collect::<String>()).is_empty()
}

/// Codes where a letter and a digit that look the same touch the other class, as in "P1523" for "PI523":
/// recognition makes the same mistake twice. Neither is a lone letter to be trusted, as in "p 1523" for "P1523".
fn confusable(text: &str) -> bool {
    // "SA.S." for "S.A.S."
    let odd_dots = |w: &str| {
        let w = w.trim_end_matches(',');
        w.matches('.').count() >= 2
            && w.chars().all(|c| c == '.' || c.is_uppercase())
            && w.split('.').any(|p| p.chars().count() > 1)
    };
    let code = |w: &&str| label::has_digit(w) || w.len() <= 5 && w.chars().all(char::is_uppercase);
    let c: Vec<char> =
        text.split_whitespace().filter(code).flat_map(str::chars).filter(|c| c.is_alphanumeric()).collect();
    if !c.iter().any(|c| c.is_ascii_digit()) {
        return text.split_whitespace().any(odd_dots);
    }
    let lone = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count() == 1 && w.contains(char::is_alphabetic);
    if text.split_whitespace().any(lone) {
        return true;
    }
    // "16+1-25" for "16-7-25".
    if text.trim_start().chars().skip(1).any(|c| c == '+') {
        return true;
    }
    // "1 1324" for "11324".
    let words: Vec<&str> = text.split_whitespace().collect();
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    if words.windows(2).any(|w| digit(w[0].chars().last()) && digit(w[1].chars().next())) {
        return true;
    }
    // "po 7944" for "PO 7944".
    if misread_date(text) || text.trim_start().starts_with(char::is_lowercase) {
        return true;
    }
    let touch = |p: &[char]| p[0].is_numeric() != p[1].is_numeric() && p.iter().any(|c| "01OIlQ".contains(*c));
    c.iter().any(|c| c.is_lowercase()) || c.windows(2).any(touch)
}

#[test]
fn codes_easily_misread() {
    for t in [
        "p 16857",
        "P 16857",
        "PI 5237",
        "P1523",
        "1 1324",
        "po 7944",
        "Norte SA.S.",
        "24/0112027",
        "1310712027",
        "16+1-25",
    ] {
        assert!(confusable(t), "{t}");
    }
    for t in [
        "FEV 7592",
        "2026-0457",
        "Energía Clara S.A.",
        "Ana y Luis",
        "Sol S.A.S.",
        "Luz, S.A.",
        "Sur S.L",
        "24/01/2027",
        "1234567890",
        "+576025551234",
    ] {
        assert!(!confusable(t), "{t}");
    }
}

fn finish(page: &Page, number: usize, r: Reading, certainty: Certainty) -> ExtractedValue {
    if r.words.is_empty() {
        return ExtractedValue::default();
    }
    let area = Some(page.area(&page.bounds(r.words.iter().copied()), number));
    ExtractedValue { text: r.text, value: r.value, certainty, area }
}
