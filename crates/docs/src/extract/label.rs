//! The labels printed next to the data: choosing one in the example and finding it elsewhere.
use super::page::Page;
use super::values::{fold, has, is_currency};
use crate::pdf::Rect;
use std::ops::Range;

const VOCABULARY: &str = " total subtotal importe base iva igv itbis impuesto impuestos retencion descuento fecha date \
    vencimiento vence due emision expedicion factura facture invoice recibo receipt numero number no nro num cliente customer \
    client proveedor supplier vendor seller emisor nif cif nit rfc ruc rut vat telefono tel phone email correo direccion \
    domicilio address pedido order referencia reference ref concepto descripcion description cantidad quantity qty \
    precio price amount balance saldo pagar pago payment forma moneda currency periodo period neto net bruto gross tax \
    nombre name empresa company razon social bill billed ship sold facturar cuenta account iban banco bank ciudad city \
    presupuesto cotizacion quote estimate contrato contract albaran discount shipping envio vendedor trabajador employee \
    titular matricula obra proyecto project ";

/// Labels of figures, whose plain digits are an amount and not an identifier.
pub const AMOUNTS: &str = " total subtotal importe base iva igv itbis impuesto impuestos retencion descuento amount balance \
    saldo pagar neto net bruto gross tax price precio cantidad quantity qty discount shipping envio pago payment due ";

const IDENTIFIERS: &str = " nif cif nit rfc ruc rut vat dni cc ci id identificacion documento cedula tel telefono phone \
    cuenta account iban numero number no nro num factura invoice referencia reference ref pedido order codigo code matricula ";

pub fn tokens(text: &str) -> Vec<String> {
    text.split_whitespace().map(fold).filter(|t| !t.is_empty()).collect()
}

pub fn known(text: &str) -> bool {
    let t = tokens(text);
    t.len() <= 6 && t.iter().any(|t| has(VOCABULARY, t))
}

pub fn is_amount(text: &str) -> bool {
    tokens(text).iter().any(|t| has(AMOUNTS, t))
}

pub fn is_identifier(text: &str) -> bool {
    tokens(text).iter().any(|t| has(IDENTIFIERS, t))
}

pub fn has_digit(text: &str) -> bool {
    text.bytes().any(|b| b.is_ascii_digit())
}

/// A word that belongs to a value rather than to a label.
fn value_like(text: &str) -> bool {
    has_digit(text) || is_currency(text) || text.contains('@')
}

#[derive(Debug, Clone)]
pub struct Label {
    pub words: Range<usize>,
    pub text: String,
    /// Printed as the name of the value, not merely near it.
    pub named: bool,
}

pub fn clean(text: &str) -> String {
    let out = text.trim_matches(|c: char| c.is_whitespace() || ":,;·*|-–—_=>".contains(c));
    let out = out.trim_start_matches(['.', ' ']);
    // "No." and dotted leaders, but not "S.A." or "Supply Co."
    let stem = out.trim_end_matches(['.', ' ', ':']);
    let last = fold(stem.rsplit(' ').next().unwrap_or(""));
    let short = stem.contains('.') || matches!(last.as_str(), "co" | "inc" | "ltd" | "corp" | "ltda");
    if short && !out.ends_with("..") { out.to_string() } else { stem.to_string() }
}

/// The label at the end of these words, which come right before the value.
fn before(page: &Page, words: Range<usize>) -> Option<Label> {
    let text = |i: usize| page.words[i].text.as_str();
    let mut end = words.end;
    // Currency signs, dotted leaders and the figures between the label and the value.
    while end > words.start && (value_like(text(end - 1)) || fold(text(end - 1)).is_empty()) {
        end -= 1;
    }
    let mut start = end;
    while start > words.start && !value_like(text(start - 1)) && !(start < end && text(start - 1).ends_with(':')) {
        start -= 1;
    }
    make(page, start..end)
}

fn make(page: &Page, mut words: Range<usize>) -> Option<Label> {
    while words.start < words.end && fold(&page.words[words.start].text).is_empty() {
        words.start += 1;
    }
    let text = clean(&page.text(words.clone()));
    (fold(&text).len() >= 2).then_some(Label { words, text, named: true })
}

fn overlap(a: &Rect, b: &Rect) -> f32 {
    a.x1.min(b.x1) - a.x0.max(b.x0)
}

/// Finds the best label for the value made of `value` words inside `area`.
pub fn learn(page: &Page, area: &Rect, value: &[usize]) -> Option<Label> {
    let mut best: Option<(f32, Label)> = None;
    let mut offer = |score: f32, label: Label| {
        if score > 0.0 && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, label));
        }
    };
    let first = value.first().map(|&i| &page.words[i]);
    let line = first.map_or(10.0, |w| w.r.h()).max(4.0);
    let colon = |l: &Label| page.words[l.words.end - 1].text.ends_with(':');
    let words = |l: &Label| l.words.len();
    if let (Some(&i), Some(w)) = (value.first(), first) {
        // The same line, from the value to the left.
        let own = page.segs[w.seg].words.start..i;
        let mut left = Vec::new();
        if !own.is_empty() {
            left.push((own, w.seg));
        }
        left.extend((page.rows[w.row].start..w.seg).rev().map(|s| (page.segs[s].words.clone(), s)));
        let mut between = 0.0;
        for (range, seg) in left {
            let Some(mut l) = before(page, range.clone()) else {
                between += 0.5;
                continue;
            };
            let gap = (w.r.x0 - page.bounds(l.words.clone()).x1) / page.w;
            let sure = colon(&l) || known(&l.text);
            if !sure && (words(&l) > 4 || seg == w.seg || company(&l.text)) {
                break;
            }
            if words(&l) > 6 {
                if !colon(&l) {
                    break;
                }
                // The tail of a sentence is still a recognisable place.
                l.words.start = l.words.end - 6;
                l.text = clean(&page.text(l.words.clone()));
            }
            let score = 1.0 + f32::from(u8::from(colon(&l))) * 0.8 + f32::from(u8::from(known(&l.text)));
            let digits = if l.words.end < range.end { 0.2 } else { 0.0 };
            offer(score - 1.5 * gap.max(0.0) - between - digits, l);
            break;
        }
    }
    let rect = if value.is_empty() { *area } else { page.bounds(value.iter().copied()) };
    // Above, like the heading of a column.
    let top = value.first().map_or(area.y0, |&i| page.words[i].r.y0);
    for row in page.rows.iter().rev() {
        let segs = &page.segs[row.clone()];
        let Some(low) = segs.iter().map(|s| (s.r.y0 + s.r.y1) / 2.0).reduce(f32::max) else { continue };
        if low >= top {
            continue;
        }
        if top - low > 4.0 * line {
            break;
        }
        let Some(s) = segs
            .iter()
            .filter(|s| overlap(&s.r, &rect) > 0.0)
            .max_by(|a, b| overlap(&a.r, &rect).total_cmp(&overlap(&b.r, &rect)))
        else {
            continue;
        };
        let text = page.text(s.words.clone());
        let completed = text.trim_end_matches(':').contains(':');
        if let Some(l) = column_label(page, s.words.clone(), &rect).filter(|_| !completed && !has_digit(&text)) {
            let w = first.map(|w| (w.bold, w.size));
            let styled = w.is_some_and(|(bold, size)| s.bold && !bold || s.size < 0.93 * size);
            let (c, k) = (colon(&l), known(&l.text));
            if (c || k || styled) && words(&l) <= 6 && !company(&l.text) {
                let score =
                    0.7 + 0.8 * f32::from(u8::from(c)) + f32::from(u8::from(k)) + 0.2 * f32::from(u8::from(styled));
                offer(score - 0.1 * (top - low) / line, l);
            }
        }
        break;
    }
    if let Some((_, l)) = best {
        return Some(l);
    }
    nearby(page, &rect, value)
}

/// Any well known label close to a value without its own, such as the tax number under the name of a
/// company: it still tells where the value is.
fn nearby(page: &Page, rect: &Rect, value: &[usize]) -> Option<Label> {
    let mut best: Option<(f32, Label)> = None;
    for s in &page.segs {
        if s.words.clone().any(|i| value.contains(&i)) {
            continue;
        }
        let mut end = s.words.start;
        while end < s.words.end && !value_like(&page.words[end].text) {
            end += 1;
            if page.words[end - 1].text.ends_with(':') {
                break;
            }
        }
        let Some(mut l) = make(page, s.words.start..end) else { continue };
        l.named = false;
        let colon = page.words[l.words.end - 1].text.ends_with(':');
        if !(known(&l.text) || colon) || l.words.len() > 4 || company(&l.text) {
            continue;
        }
        let r = page.bounds(l.words.clone());
        let dx = (r.x0 - rect.x1).max(rect.x0 - r.x1).max(0.0) / page.w;
        let dy = (r.y0 - rect.y1).max(rect.y0 - r.y1).max(0.0) / page.h;
        let far = 0.6 * dx + dy;
        if dy < 0.25 && best.as_ref().is_none_or(|b| far < b.0) && find(page, &l.text).len() == 1 {
            best = Some((far, l));
        }
    }
    best.map(|b| b.1)
}

/// Words of a heading that stand over the value, when narrow columns run together.
fn column_label(page: &Page, seg: Range<usize>, rect: &Rect) -> Option<Label> {
    let over = |i: usize| overlap(&page.words[i].r, rect) > 0.0;
    let mut start = seg.clone().find(|&i| over(i))?;
    let mut end = start + 1;
    while end < seg.end && (over(end) || page.gap(end) < 0.5) {
        end += 1;
    }
    while start > seg.start && page.gap(start) < 0.5 {
        start -= 1;
    }
    make(page, start..end)
}

/// "Acme S.L.", "Widgets Inc." Where the legal form ends, in words.
pub fn company_end(words: &[&str]) -> Option<usize> {
    const FORMS: &str = " sas sasu sl slu sa sau sac srl eirl ltda limitada inc llc ltd plc gmbh corp corporation sapi \
        sadecv sapidecv srldecv spa bv ag slp scoop ";
    let mut found = None;
    for (i, w) in words.iter().enumerate().skip(1) {
        let f = fold(w);
        // "S.A." always, but "sa" only in capitals: "SA", never the word "sa".
        let shouted = w.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
        let long =
            matches!(f.as_str(), "ltda" | "limitada" | "inc" | "llc" | "ltd" | "gmbh" | "corp" | "corporation" | "plc");
        if has(FORMS, &f) && (shouted || w.matches('.').count() >= 2 || long && w.starts_with(char::is_uppercase)) {
            found = Some(i + 1);
            // "S.A. de C.V."
            if words.get(i + 1).is_some_and(|d| fold(d) == "de") && words.get(i + 2).is_some_and(|d| fold(d) == "cv") {
                found = Some(i + 3);
            }
            break;
        }
        // "S. A. S."
        let spaced: String = words[i..].iter().take_while(|w| fold(w).len() == 1).map(|w| fold(w)).collect();
        if spaced.len() >= 2 && has(FORMS, &spaced) {
            found = Some(i + spaced.len());
            break;
        }
    }
    found
}

pub fn company(text: &str) -> bool {
    company_end(&text.split_whitespace().collect::<Vec<_>>()).is_some()
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub words: Range<usize>,
    pub r: Rect,
    pub exact: bool,
    /// Nothing else in the phrase: "Total", but not the one in "Total IVA".
    pub alone: bool,
}

/// Letters that recognition mixes up become one.
fn blur(text: &str) -> String {
    let t: String = text
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' | 'j' | '|' => 'l',
            '5' => 's',
            '8' => 'b',
            '6' => 'g',
            c => c,
        })
        .collect();
    t.replace("rn", "m").replace("vv", "w")
}

pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let cost = prev + usize::from(x != *y);
            prev = row[j + 1];
            row[j + 1] = cost.min(prev + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

fn digits(t: &str) -> String {
    t.chars().filter(char::is_ascii_digit).collect()
}

/// Every place of the page where the label is printed; the exact ones when there are any.
pub fn find(page: &Page, label: &str) -> Vec<Hit> {
    let want = fold(label);
    if want.is_empty() {
        return Vec::new();
    }
    let (want_blur, want_len) = (blur(&want), want.chars().count());
    let allowed = match want_len {
        0..=5 => 0,
        6..=12 => 1,
        _ => 2,
    };
    let folded: Vec<String> = page.words.iter().map(|w| fold(&w.text)).collect();
    let mut out: Vec<Hit> = Vec::new();
    for start in 0..folded.len() {
        if folded[start].is_empty() {
            continue;
        }
        let row = page.words[start].row;
        let mut joined = String::new();
        let mut match_at = None;
        for (end, text) in folded.iter().enumerate().skip(start) {
            if page.words[end].row != row || end > start && page.gap(end) > 2.5 {
                break;
            }
            if text.is_empty() {
                continue;
            }
            joined.push_str(text);
            let len = joined.chars().count();
            if len > want_len + allowed {
                break;
            }
            if joined == want {
                match_at = Some((end + 1, 0));
                break;
            }
            if len + allowed < want_len || len < 4 {
                continue;
            }
            let d = if blur(&joined) == want_blur {
                1
            } else if digits(&joined) == digits(&want) && !has(VOCABULARY, &joined) {
                1 + distance(&joined, &want)
            } else {
                usize::MAX
            };
            if d <= 1 + allowed && match_at.is_none_or(|m| d < m.1) {
                match_at = Some((end + 1, d));
            }
        }
        if let Some((end, d)) = match_at {
            let words = start..end;
            out.push(Hit { r: page.bounds(words.clone()), exact: d == 0, alone: alone(page, &words), words });
        }
    }
    if out.iter().any(|h| h.exact) {
        out.retain(|h| h.exact);
    }
    out
}

fn alone(page: &Page, words: &Range<usize>) -> bool {
    let seg = &page.segs[page.words[words.start].seg].words;
    let text = |i: usize| page.words[i].text.as_str();
    let before = (seg.start..words.start).rev().find(|&i| !fold(text(i)).is_empty());
    let left = before.is_none_or(|i| value_like(text(i)) || text(i).ends_with([':', '|']));
    if text(words.end - 1).ends_with(':') {
        return left;
    }
    let last = &page.segs[page.words[words.end - 1].seg].words;
    // Up to the value or the colon, whichever comes first.
    let right = (words.end..last.end).find(|&i| !fold(text(i)).is_empty() || text(i) == ":");
    left && right.is_none_or(|i| value_like(text(i)) || text(i) == ":" || text(i).starts_with('('))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companies() {
        for t in
            ["Acme S.L.", "Aceros del Sur S.A.S.", "Widgets Inc.", "Grupo Uno S.A. de C.V.", "Luz S. A. S.", "ACME SAS"]
        {
            assert!(company(t), "{t}");
        }
        for t in ["S.L.", "María sa", "Total a pagar", "Carlos Slim"] {
            assert!(!company(t), "{t}");
        }
    }

    #[test]
    fn distances() {
        assert_eq!(distance("total", "tota1"), 1);
        assert_eq!(distance("factura", "facturas"), 1);
        assert_eq!(blur("tota1"), blur("total"));
    }
}
