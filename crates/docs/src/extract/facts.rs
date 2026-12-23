//! What a document is, who issued it, when and for how much, to give its file a name.
use super::label::{clean, company, company_end, has_digit, known, tokens};
use super::page::Page;
use super::values::{Hints, find_dates, fold, parse_number};
use crate::pdf::Rect;
use byfiles_core::NameFacts;
use std::collections::BTreeSet;

pub fn has_total(kind: &str) -> bool {
    matches!(kind, "invoice" | "receipt" | "quote" | "payslip")
}

pub fn read(pages: &[&Page]) -> NameFacts {
    let Some(first) = pages.first().filter(|_| pages.iter().any(|p| !p.words.is_empty())) else {
        return NameFacts::default();
    };
    let mut hints = Hints::default();
    pages.iter().for_each(|p| hints.merge(&p.hints));
    let body = body_size(first);
    let kind = kind(first, body);
    let total = match kind {
        Some(k) if has_total(k) => total(pages, k, &hints),
        _ => None,
    };
    NameFacts {
        date: date(first, kind, &hints),
        kind: kind.map(str::to_string),
        issuer: issuer(first, kind, body),
        number: kind.filter(|k| !matches!(*k, "letter" | "report" | "payslip")).and_then(|k| number(first, k)),
        total,
        title: title(first, body),
    }
}

/// The usual size, by letters.
fn body_size(page: &Page) -> f32 {
    let mut sizes: Vec<(f32, usize)> = page.words.iter().map(|w| (w.size, w.text.len())).collect();
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sizes.iter().map(|s| s.1).sum::<usize>() / 2;
    let mut seen = 0;
    sizes
        .iter()
        .find(|s| {
            seen += s.1;
            seen > half
        })
        .map_or(10.0, |s| s.0)
}

/// `words` as whole words of `text`, both folded.
fn position(text: &[String], words: &str) -> Option<usize> {
    let want: Vec<&str> = words.split(' ').collect();
    text.windows(want.len()).position(|w| w.iter().zip(&want).all(|(a, b)| a == b))
}

const KINDS: [(&str, &[&str]); 9] = [
    (
        "payslip",
        &[
            "recibo de nomina",
            "nomina",
            "comprobante de nomina",
            "recibo de sueldo",
            "recibo de salarios",
            "desprendible de pago",
            "desprendible de nomina",
            "payslip",
            "pay slip",
            "pay stub",
            "paystub",
            "payroll",
            "recibo individual de pago de salarios",
            "recibo individual justificativo del pago de salarios",
        ],
    ),
    (
        "quote",
        &[
            "cotizacion",
            "presupuesto",
            "factura proforma",
            "proforma",
            "quotation",
            "quote",
            "estimate",
            "proforma invoice",
        ],
    ),
    ("receipt", &["recibo", "recibo de caja", "recibo de pago", "comprobante de pago", "receipt", "payment receipt"]),
    (
        "invoice",
        &[
            "factura",
            "factura electronica",
            "factura electronica de venta",
            "factura de venta",
            "factura simplificada",
            "invoice",
            "tax invoice",
            "sales invoice",
            "commercial invoice",
        ],
    ),
    (
        "statement",
        &[
            "extracto bancario",
            "extracto de cuenta",
            "extracto",
            "estado de cuenta",
            "bank statement",
            "account statement",
            "statement of account",
            "statement",
        ],
    ),
    ("contract", &["contrato", "contract", "agreement", "acuerdo", "convenio"]),
    ("certificate", &["certificado", "certificacion", "constancia", "certificate"]),
    ("report", &["informe", "report"]),
    ("letter", &["carta"]),
];

/// By its heading: the biggest and highest mention that opens a line.
fn kind(page: &Page, body: f32) -> Option<&'static str> {
    let mut best: Option<(f32, &'static str)> = None;
    for s in &page.segs {
        let height = s.r.y0 / page.h;
        let text = page.text(s.words.clone());
        let t = tokens(&text);
        if height > 0.6 || t.len() > 12 {
            continue;
        }
        let big = (s.size / body - 1.0).clamp(0.0, 1.5);
        for (id, names) in KINDS {
            let Some((at, len)) =
                names.iter().filter_map(|n| position(&t, n).map(|p| (p, n.split(' ').count()))).max_by_key(|f| f.1)
            else {
                continue;
            };
            // "Contrato: 123" on an electricity bill, "report" in the middle of a phrase.
            let labelled = text.contains(':') || has_digit(&text);
            let numbered = matches!(id, "invoice" | "receipt" | "quote" | "statement" | "payslip");
            let whole = at == 0 && len == t.len();
            // "Informe anual", "Contrato de arrendamiento".
            let heads = at == 0 && (big > 0.15 || s.bold || text == text.to_uppercase() || whole);
            let score = if labelled {
                if !numbered || at > 1 {
                    continue;
                }
                1.0 + big
            } else if heads {
                2.0 + big + f32::from(u8::from(whole)) * 0.5
            } else if at <= 1 && numbered && t.len() <= 5 {
                0.8
            } else {
                continue;
            };
            // Longer names say more: "recibo de nomina" is not a receipt.
            let score = score + 0.2 * len as f32 - height;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, id));
            }
        }
    }
    if let Some((_, k)) = best {
        return Some(k);
    }
    let greets = page.segs.iter().any(|s| {
        let t = tokens(&page.text(s.words.clone()));
        let hello = t.first().is_some_and(|f| {
            matches!(
                f.as_str(),
                "estimado" | "estimada" | "estimados" | "estimadas" | "dear" | "apreciado" | "apreciada" | "apreciados"
            )
        });
        t.len() <= 8 && (hello || position(&t, "muy senor mio").or(position(&t, "muy senores mios")) == Some(0))
    });
    greets.then_some("letter")
}

/// "Number", in all its short forms.
const MARKS: [&str; 9] = ["no", "nro", "num", "numero", "number", "n", "o", "ref", "id"];

fn is_prefix(word: &str) -> bool {
    word.len() <= 5 && word.chars().all(|c| c.is_ascii_uppercase() || c == '-')
}

/// What is printed after a label, on its line and under it.
struct Pair {
    label: Vec<String>,
    colon: bool,
    after: Option<String>,
    below: Option<String>,
    /// Something else follows under `below`, as in the columns of a table.
    stacked: bool,
    row: usize,
}

fn under(page: &Page, r: &Rect, row: usize) -> Option<(usize, usize)> {
    // Columns at the sides may have lines at other heights.
    let next = page.rows.iter().enumerate().skip(row + 1).take(5);
    let (s, row) = next.flat_map(|(n, segs)| segs.clone().map(move |s| (s, n))).find(|&(s, _)| {
        let o = &page.segs[s].r;
        o.y0 > (r.y0 + r.y1) / 2.0 && (o.x0 < r.x1 && o.x1 > r.x0 || (o.x0 - r.x0).abs() < 6.0)
    })?;
    let o = &page.segs[s].r;
    // A blank as tall as two lines ends the block.
    (o.y0 - r.y1 < 2.5 * r.h().max(o.h())).then_some((s, row))
}

fn pairs(page: &Page) -> Vec<Pair> {
    let mut out = Vec::new();
    for (n, s) in page.segs.iter().enumerate() {
        let mut start = s.words.start;
        while start < s.words.end {
            // A label runs up to its colon, its figure or the end of the segment.
            let mut end = start;
            let mut colon = false;
            while end < s.words.end && !colon {
                let w = &page.words[end].text;
                let sign = w.starts_with(['$', '€', '#']) && w.len() < 4;
                if has_digit(w) || sign && !w.starts_with('#') {
                    break;
                }
                colon = w.ends_with(':');
                end += 1;
                // "No. FEV 1234": the letters belong to the number.
                let prefix = |i: usize| {
                    i + 1 < s.words.end && is_prefix(&page.words[i].text) && has_digit(&page.words[i + 1].text)
                };
                if MARKS.contains(&fold(w).as_str()) && prefix(end) {
                    break;
                }
            }
            let label = tokens(&page.text(start..end));
            // The value goes up to the next label with a colon.
            let mut stop = s.words.end;
            if let Some(c) = (end..s.words.end).find(|&i| page.words[i].text.ends_with(':')) {
                stop = (end + 1..=c).max_by(|&a, &b| page.gap(a).total_cmp(&page.gap(b))).unwrap_or(c);
            }
            if label.is_empty() || label.len() > 8 {
                if stop >= s.words.end || stop <= start {
                    break;
                }
                start = stop;
                continue;
            }
            let own = page.text(end..stop);
            let r = page.bounds(start..end);
            let right = page.rows[s.row].clone().find(|&o| o > n).map(|o| page.seg_text(o));
            let below = under(page, &r, s.row);
            let stacked = below.is_some_and(|(b, row)| {
                under(page, &page.segs[b].r, row).is_some_and(|(x, _)| has_digit(&page.seg_text(x)))
            });
            out.push(Pair {
                label,
                colon,
                after: if own.is_empty() { right } else { Some(own) },
                below: below.map(|b| page.seg_text(b.0)),
                stacked,
                row: s.row,
            });
            if stop <= start {
                break;
            }
            start = stop;
        }
    }
    out
}

fn is_label(label: &[String], names: &[&str]) -> bool {
    let joined = label.join(" ");
    names.contains(&joined.as_str())
}

fn date(page: &Page, kind: Option<&str>, hints: &Hints) -> Option<String> {
    const ISSUE: [&str; 24] = [
        "fecha de emision",
        "fecha emision",
        "fecha de expedicion",
        "fecha expedicion",
        "fecha de factura",
        "fecha factura",
        "fecha de la factura",
        "fecha de facturacion",
        "invoice date",
        "issue date",
        "date of issue",
        "date issued",
        "issued",
        "issued on",
        "bill date",
        "receipt date",
        "quote date",
        "fecha del recibo",
        "statement date",
        "fecha del extracto",
        "fecha y hora de emision",
        "fecha de generacion",
        "fecha documento",
        "emision",
    ];
    const OTHER: &str = " vencimiento vence pagar pago limite entrega periodo nacimiento inicio fin operacion due payment \
        delivery birth from hasta desde until valid valido validez vigencia ingreso antiguedad corte resolucion \
        autorizacion envio start end expiry expires caducidad ";
    let single = |t: &str| {
        let d = find_dates(t);
        (d.len() == 1).then(|| d[0].1.resolve(hints))
    };
    let pairs = pairs(page);
    let labelled = |names: &[&str]| {
        let mut found = BTreeSet::new();
        for p in pairs.iter().filter(|p| is_label(&p.label, names)) {
            // Under the label only a bare date is its value: "Vencimiento: 15/03/2026" is another pair.
            let bare = |t: &&str| !t.contains(": ") && t.split_whitespace().count() <= 6;
            let value = match &p.after {
                Some(t) if has_digit(t) => single(t),
                _ => p.below.as_deref().filter(bare).and_then(single),
            };
            if let Some(d) = value {
                found.insert(d);
            }
        }
        found
    };
    // One certain date, or none at all.
    let only = |found: BTreeSet<(String, bool)>| {
        (found.len() == 1).then(|| found.into_iter().next()).flatten().filter(|d| d.1).map(|d| d.0)
    };
    for names in [&ISSUE[..], &["fecha", "date", "fecha y hora", "fecha hora"][..]] {
        let found = labelled(names);
        if !found.is_empty() {
            return only(found);
        }
    }
    // "Madrid, 12 de marzo de 2026" on its own line.
    let mut dated = BTreeSet::new();
    let mut loose = BTreeSet::new();
    for s in &page.segs {
        let text = page.text(s.words.clone());
        let near = page.segs.iter().any(|o| {
            let above = o.r.y0 < s.r.y0 && s.r.y0 - o.r.y1 < 1.5 * s.r.h() && o.r.x0 < s.r.x1 && o.r.x1 > s.r.x0;
            let label = o.row == s.row || above && text.split_whitespace().count() < 8;
            label && tokens(&page.text(o.words.clone())).iter().any(|t| super::values::has(OTHER, t))
        });
        for (place, d) in find_dates(&text) {
            // Another date of the document: when it is due, a period, a birthday...
            let other = near;
            let head = &text[..place.start];
            let city = clean(head);
            let place_first = city.chars().next().is_none_or(char::is_uppercase)
                && !has_digit(&city)
                && city.split_whitespace().count() <= 5
                && (city.is_empty() || head.trim_end().ends_with(',') || head.trim_end().ends_with(" a"));
            if place_first && !other && text[place.end..].chars().filter(|c| c.is_alphanumeric()).count() == 0 {
                dated.insert(d.resolve(hints));
            }
            loose.insert((d.resolve(hints), other));
        }
    }
    if matches!(kind, None | Some("letter" | "contract" | "certificate" | "report")) && !dated.is_empty() {
        return only(dated);
    }
    let all: Vec<_> = loose.into_iter().collect();
    match &all[..] {
        [((d, true), false)] => Some(d.clone()),
        _ => None,
    }
}

fn number(page: &Page, kind: &str) -> Option<String> {
    let names: &[&str] = match kind {
        "invoice" => &[
            "factura",
            "invoice",
            "factura electronica de venta",
            "factura de venta",
            "factura electronica",
            "factura simplificada",
            "tax invoice",
        ],
        "receipt" => {
            &["recibo", "receipt", "recibo de caja", "recibo de pago", "comprobante", "comprobante de pago", "ticket"]
        }
        "quote" => &["cotizacion", "presupuesto", "quote", "quotation", "estimate", "proforma", "factura proforma"],
        "contract" => &["contrato", "contract"],
        "statement" => &["extracto", "statement"],
        _ => &["certificado", "certificate", "constancia"],
    };
    let mut strong = BTreeSet::new();
    let mut weak = BTreeSet::new();
    for p in pairs(page) {
        // "Factura Nº", "Número de factura", "Invoice #", "Invoice".
        let rest: Vec<&str> =
            p.label.iter().map(String::as_str).filter(|t| !matches!(*t, "de" | "la" | "of" | "del")).collect();
        let bare: Vec<&str> = rest.iter().copied().filter(|t| !MARKS.contains(t)).collect();
        let named = names.iter().any(|n| {
            let n: Vec<&str> = n.split(' ').filter(|t| *t != "de").collect();
            n == bare
        });
        let marked = bare.len() < rest.len();
        if !named && !(marked && bare.is_empty()) {
            continue;
        }
        let near = p.after.as_deref().and_then(code);
        let Some(c) = near.or_else(|| {
            p.below.as_deref().and_then(|b| code(b).filter(|c| marked || c.len() == b.trim().len() && c.len() >= 3))
        }) else {
            continue;
        };
        if named {
            strong.insert(c)
        } else {
            weak.insert(c)
        };
    }
    let list = if strong.is_empty() { weak } else { strong };
    (list.len() == 1).then(|| list.into_iter().next()).flatten()
}

/// "FV-1234", "2026/001", "A 1234", at the start of the text and alone.
fn code(text: &str) -> Option<String> {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || "#:.º°".contains(c));
    let words: Vec<&str> = text.split_whitespace().take(3).collect();
    let good = |w: &str| {
        let ok = w.chars().all(|c| c.is_ascii_alphanumeric() || "-/._".contains(c));
        ok && has_digit(w) && (1..=30).contains(&w.len()) && w.starts_with(|c: char| c.is_ascii_alphanumeric())
    };
    let first = words.first()?.trim_end_matches(['.', ',', ';']);
    let picked = if good(first) {
        first.to_string()
    } else {
        let second = words.get(1)?.trim_end_matches(['.', ',', ';']);
        let prefix = is_prefix(first);
        if !(prefix && good(second) && second.starts_with(|c: char| c.is_ascii_digit())) {
            return None;
        }
        format!("{first} {second}")
    };
    // A date or an amount is something else.
    let money = parse_number(&picked, &Hints::default()).is_some_and(|n| !n.plain);
    (find_dates(text).is_empty() && !money).then_some(picked)
}

fn total(pages: &[&Page], kind: &str, hints: &Hints) -> Option<String> {
    const FULL: [&str; 21] = [
        "total a pagar",
        "importe total",
        "total factura",
        "total general",
        "gran total",
        "grand total",
        "invoice total",
        "total con iva",
        "total iva incluido",
        "total amount",
        "valor total a pagar",
        "total recibo",
        "total a cobrar",
        "importe total a pagar",
        "total invoice",
        "total con impuestos",
        "total presupuesto",
        "total cotizacion",
        "total de la factura",
        "neto a pagar",
        "total documento",
    ];
    const PAY: [&str; 9] = [
        "liquido a percibir",
        "liquido total a percibir",
        "neto a pagar",
        "net pay",
        "total a percibir",
        "neto a recibir",
        "sueldo neto",
        "neto pagado",
        "total neto a pagar",
    ];
    const DUE: [&str; 5] = ["amount due", "total due", "balance due", "total amount due", "saldo a pagar"];
    let groups: Vec<&[&str]> = if kind == "payslip" { vec![&PAY] } else { vec![&FULL, &["total"], &DUE] };
    let money = |t: &str| {
        let n = parse_number(t, hints)?;
        n.sure.then_some(n.value)
    };
    let currency = |t: &String| {
        matches!(t.as_str(), "eur" | "usd" | "cop" | "mxn" | "euros" | "us" | "gbp" | "clp" | "ars" | "pen")
    };
    let mut beside: Vec<BTreeSet<Option<String>>> = vec![BTreeSet::new(); groups.len()];
    let mut under = beside.clone();
    for page in pages {
        for p in pairs(page) {
            let mut label = p.label.clone();
            while label.last().is_some_and(currency) {
                label.pop();
            }
            let Some(g) = groups.iter().position(|names| is_label(&label, names)) else { continue };
            // In a row of several figures the last one is the total.
            let row: Vec<String> = page.rows[p.row].clone().map(|s| page.seg_text(s)).collect();
            if let Some(after) = p.after.as_deref().filter(|a| has_digit(a)) {
                let last = row.last().filter(|_| page.rows[p.row].len() > 2).and_then(|l| money(l));
                let value = money(after);
                beside[g].insert(if last.is_some() && last != value && !p.colon { None } else { value });
            } else if let Some(b) = p.below.as_deref().filter(|b| has_digit(b) && !p.stacked) {
                const ITEMS: &str = " cantidad cant precio qty quantity price descripcion description concepto item unit unidad articulo producto ";
                let items = row.iter().flat_map(|c| tokens(c)).any(|t| super::values::has(ITEMS, &t));
                if !items {
                    under[g].insert(money(b));
                }
            }
        }
    }
    let found = beside.into_iter().chain(under).find(|s| !s.is_empty())?;
    let value = (found.len() == 1).then(|| found.into_iter().next()).flatten().flatten()?;
    Some(match value.split_once('.') {
        Some((a, b)) if b.len() < 2 => format!("{a}.{b:0<2}"),
        Some(_) => value,
        None => format!("{value}.00"),
    })
}

const CUSTOMER: [&str; 30] = [
    "cliente",
    "facturar a",
    "facturado a",
    "bill to",
    "billed to",
    "sold to",
    "ship to",
    "senor",
    "senores",
    "destinatario",
    "adquirente",
    "adquiriente",
    "comprador",
    "customer",
    "client",
    "datos del cliente",
    "enviar a",
    "receptor",
    "deudor",
    "invoice to",
    "deliver to",
    "senor es",
    "recibi de",
    "recibido de",
    "received from",
    "titular",
    "trabajador",
    "employee",
    "datos del adquirente",
    "para",
];

fn issuer(page: &Page, kind: Option<&str>, body: f32) -> Option<String> {
    const SELLER: [&str; 16] = [
        "proveedor",
        "emisor",
        "empresa",
        "supplier",
        "seller",
        "vendor",
        "from",
        "issued by",
        "emitido por",
        "emitida por",
        "razon social del emisor",
        "datos del emisor",
        "company",
        "employer",
        "vendedor",
        "expedido por",
    ];
    let pairs = pairs(page);
    let mut named = BTreeSet::new();
    for p in pairs.iter().filter(|p| is_label(&p.label, &SELLER)) {
        let text = p.after.as_deref().filter(|_| p.colon).or(p.below.as_deref());
        if let Some(t) = text.map(clean).filter(|t| !known(t) && plausible_name(t)) {
            named.insert(company_name(&t).unwrap_or(t));
        }
    }
    if !named.is_empty() {
        return (named.len() == 1).then(|| named.into_iter().next()).flatten();
    }
    // Everything beside and under "Cliente" is about somebody else.
    let mut theirs: BTreeSet<usize> = BTreeSet::new();
    for (n, s) in page.segs.iter().enumerate() {
        let text = page.text(s.words.clone());
        let head = text.split(':').next().unwrap_or("");
        let start = tokens(head);
        let joined = start.join(" ");
        let is = CUSTOMER
            .iter()
            .any(|c| joined == *c || joined.starts_with(&format!("{c} ")) && !company(&text) && start.len() <= 4);
        if !is && !(text.contains(':') && CUSTOMER.contains(&joined.as_str())) {
            continue;
        }
        theirs.insert(n);
        if let Some(o) = page.rows[s.row].clone().find(|&o| o > n) {
            theirs.insert(o);
        }
        for row in page.rows.iter().skip(s.row + 1).take(14) {
            for o in row.clone() {
                let r = &page.segs[o].r;
                if r.y0 > s.r.y1 + 9.0 * s.r.h() {
                    continue;
                }
                if r.x0 < s.r.x1 && r.x1 > s.r.x0 || (r.x0 - s.r.x0).abs() < 6.0 {
                    theirs.insert(o);
                }
            }
        }
    }
    let ours = |n: &usize| !theirs.contains(n) && page.segs[*n].r.y0 < 0.45 * page.h.max(1.0);
    let short = page.rows.len() < 25;
    let mut found: Vec<(f32, String)> = Vec::new();
    for n in (0..page.segs.len()).filter(|n| ours(n) || short && !theirs.contains(n) && page.segs[*n].row < 6) {
        if let Some(name) = company_name(&page.seg_text(n))
            && !found.iter().any(|f| fold(&f.1) == fold(&name))
        {
            found.push((page.segs[n].size, name));
        }
    }
    // The parties of a contract are both companies.
    if found.len() > 1 {
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let clear = found[0].0 > 1.15 * found[1].0 && kind != Some("contract");
        found.truncate(usize::from(clear));
    }
    if let Some((_, name)) = found.pop() {
        return Some(name);
    }
    if !matches!(kind, Some("invoice" | "receipt" | "quote" | "statement" | "payslip")) {
        return None;
    }
    // Without a legal form, only a name printed clearly bigger than the rest at the top.
    let mut heads: Vec<(f32, String)> = Vec::new();
    for (n, s) in page.segs.iter().enumerate().filter(|(_, s)| s.r.y0 < 0.25 * page.h) {
        let text = page.seg_text(n);
        let t = tokens(&text);
        let kind_name = KINDS.iter().any(|(_, names)| names.iter().any(|k| position(&t, k).is_some()));
        if s.size >= 1.3 * body && !theirs.contains(&n) && !kind_name && !known(&text) && plausible_name(&text) {
            heads.push((s.size, clean(&text)));
        }
    }
    (heads.len() == 1).then(|| heads.pop()).flatten().map(|h| h.1)
}

fn plausible_name(text: &str) -> bool {
    let words = text.split_whitespace().count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    (1..=8).contains(&words)
        && letters >= 3
        && digits * 3 <= letters
        && text.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && !text.contains(['@', ':'])
        && !text.contains("www.")
}

/// The company in a text that is little more than its name.
fn company_name(text: &str) -> Option<String> {
    let text = text.rsplit_once(": ").map_or(text, |t| t.1);
    let words: Vec<&str> = text.split_whitespace().collect();
    let end = company_end(&words)?;
    let name = words[..end].join(" ");
    let name = name.trim_end_matches([',', ';', '-']).to_string();
    // A sentence that mentions a company does not say who wrote it.
    (words.len() <= end + 5 && plausible_name(&name)).then_some(name)
}

/// The main heading, or the first line that says something.
fn title(page: &Page, body: f32) -> Option<String> {
    let says = |t: &str| {
        let letters = t.chars().filter(|c| c.is_alphabetic()).count();
        let digits = t.chars().filter(char::is_ascii_digit).count();
        letters >= 4 && letters > digits && !t.contains('@')
    };
    let top: Vec<usize> =
        (0..page.segs.len()).filter(|&n| page.segs[n].r.y0 < 0.5 * page.h || page.segs[n].row < 5).collect();
    let texts: Vec<(usize, String)> = top.iter().map(|&n| (n, page.seg_text(n))).filter(|t| says(&t.1)).collect();
    let biggest = texts.iter().map(|t| page.segs[t.0].size).fold(0.0, f32::max);
    let mut out = String::new();
    if biggest >= 1.2 * body {
        let mut last: Option<usize> = None;
        for (n, t) in &texts {
            let s = &page.segs[*n];
            if s.size < 0.95 * biggest || last.is_some_and(|l| s.row != page.segs[l].row + 1) {
                if last.is_some() { break } else { continue }
            }
            out.push_str(if out.is_empty() { "" } else { " " });
            out.push_str(t);
            last = Some(*n);
        }
    } else {
        out = texts.first()?.1.clone();
    }
    let out = out.trim_matches(|c: char| c.is_whitespace() || ":,;-–—|_".contains(c));
    let short: String = out.chars().take(120).collect();
    // Never half a word.
    let short = if out.chars().count() > 120 {
        short.rsplit_once(' ').map_or(short.clone(), |s| s.0.to_string())
    } else {
        short
    };
    (!short.is_empty()).then_some(short)
}
