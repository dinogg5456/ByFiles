//! Realistic invoices of several designs, with the truth of what each one says.
use super::latin;
use byfiles_core::{Area, FieldKind};
use image::RgbImage;
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};
use std::path::Path;

pub const W: f32 = 595.0;
pub const H: f32 = 842.0;

#[derive(Clone)]
pub struct Truth {
    pub name: &'static str,
    pub kind: FieldKind,
    /// Normalised; None when the invoice does not have it.
    pub value: Option<String>,
    /// Where it was drawn, in points from the top left.
    pub at: Option<(u32, [f32; 4])>,
}

impl Truth {
    /// The box a person would draw, with some margin.
    pub fn area(&self, margin: f32) -> Area {
        let (page, [x0, y0, x1, y1]) = self.at.expect("the example has every field");
        let (x0, y0) = (x0 - margin, y0 - margin * 0.6);
        // A long name may run off the sheet; nobody can draw a box there.
        let x1 = x1.min(W - margin);
        Area { page, x: x0 / W, y: y0 / H, width: (x1 + margin - x0) / W, height: (y1 + margin * 0.6 - y0) / H }
    }
}

/// Draws with Helvetica on A4 pages.
pub struct Canvas {
    pages: Vec<Vec<Operation>>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Middle,
}
use Side::*;

/// Widths of Helvetica, close enough for the letters not listed.
fn width(text: &str, size: f32) -> f32 {
    let one = |c: char| match c {
        'i' | 'j' | 'l' | 'í' | '\'' => 222,
        ' ' | '.' | ',' | ':' | ';' | 'I' | 'f' | 't' | '/' | '!' => 278,
        '(' | ')' | '-' | 'r' => 333,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' => 500,
        'w' | 'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 722,
        'm' | 'M' => 833,
        'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' => 667,
        'F' | 'T' | 'Z' => 611,
        'G' | 'O' | 'Q' => 778,
        'W' => 944,
        _ => 556,
    };
    text.chars().map(one).sum::<i32>() as f32 * size / 1000.0
}

impl Canvas {
    pub fn new() -> Self {
        Self { pages: vec![vec![]] }
    }

    pub fn page(&mut self) -> u32 {
        self.pages.push(vec![]);
        self.pages.len() as u32
    }

    /// `y` is the baseline from the top. Returns the box of the text.
    pub fn put(&mut self, side: Side, x: f32, y: f32, size: f32, bold: bool, text: &str) -> Option<(u32, [f32; 4])> {
        let w = width(text, size) * if bold { 1.06 } else { 1.0 };
        let x = match side {
            Left => x,
            Right => x - w,
            Middle => x - w / 2.0,
        };
        // WinAnsi puts the euro where Latin-1 has controls.
        let bytes = latin(&text.replace('€', "\u{80}"));
        let font = if bold { "F2" } else { "F1" };
        let page = self.pages.last_mut().unwrap();
        page.extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![font.into(), size.into()]),
            Operation::new("Td", vec![x.into(), (H - y).into()]),
            Operation::new("Tj", vec![Object::string_literal(bytes)]),
            Operation::new("ET", vec![]),
        ]);
        Some((self.pages.len() as u32, [x, y - size * 0.75, x + w, y + size * 0.22]))
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.pages.last_mut().unwrap().extend([
            Operation::new("w", vec![0.7.into()]),
            Operation::new("m", vec![x0.into(), (H - y0).into()]),
            Operation::new("l", vec![x1.into(), (H - y1).into()]),
            Operation::new("S", vec![]),
        ]);
    }

    pub fn save(self, path: &Path) {
        let mut d = Document::with_version("1.4");
        let font = |d: &mut Document, name: &str| {
            d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name, "Encoding" => "WinAnsiEncoding" })
        };
        let (f1, f2) = (font(&mut d, "Helvetica"), font(&mut d, "Helvetica-Bold"));
        let root = d.new_object_id();
        let mut kids: Vec<Object> = Vec::new();
        for operations in self.pages {
            let content = d.add_object(Stream::new(dictionary! {}, Content { operations }.encode().unwrap()));
            kids.push(d.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content }).into());
        }
        let n = kids.len() as i64;
        let fonts = dictionary! { "F1" => f1, "F2" => f2 };
        d.objects.insert(root, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n, "Resources" => dictionary! { "Font" => fonts }, "MediaBox" => vec![0.into(), 0.into(), W.into(), H.into()] }.into());
        let catalog = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        d.trailer.set("Root", catalog);
        d.save(path).unwrap();
    }
}

/// Small generator, the same on every run.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % below
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.roll(list.len())]
    }
}

const PEOPLE: [&str; 10] = [
    "Ana Ruiz",
    "Comercializadora Internacional de Alimentos del Norte S.A.S.",
    "Pérez e Hijos S.L.",
    "Luz Ltda.",
    "Construcciones y Reformas Integrales Hermanos Fernández S.L.",
    "Juan Carlos Ñáñez Ibarra",
    "Ferretería El Tornillo",
    "Northwind Traders Inc.",
    "Bob Li",
    "The Very Long Company Name Holdings LLC",
];
const ITEMS: [&str; 8] = [
    "Servicio de limpieza",
    "Tornillos 5 mm",
    "Consultoría",
    "Caja de papel A4",
    "Hosting anual",
    "Mantenimiento total",
    "Paint, white",
    "Monitor 27",
];
const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Cents to text with these marks.
fn money(cents: i64, thousands: char, decimal: Option<char>) -> String {
    let (int, frac) = (cents.abs() / 100, cents.abs() % 100);
    let digits = int.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(thousands);
        }
        out.push(c);
    }
    if let Some(d) = decimal {
        out.push(d);
        out.push_str(&format!("{frac:02}"));
    }
    if cents < 0 { format!("-{out}") } else { out }
}

fn canon(cents: i64) -> String {
    let s = format!("{}{}.{:02}", if cents < 0 { "-" } else { "" }, cents.abs() / 100, cents.abs() % 100);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct Data {
    customer: String,
    date: (usize, usize, usize),
    due: (usize, usize, usize),
    number: usize,
    rows: Vec<(String, i64, i64)>,
    net: i64,
    tax: i64,
}

fn data(seed: usize, whole: bool, rate: i64) -> Data {
    let mut d = Dice(seed as u64 * 7919 + 13);
    for _ in 0..3 {
        d.roll(2);
    }
    let count = [4, 1, 9, 17, 2, 13, 6, 22][seed % 8];
    let scale = [90_000, 4_000, 1_500_000, 300][d.roll(4)];
    let rows: Vec<_> = (0..count)
        .map(|_| {
            let q = 1 + d.roll(12) as i64;
            let mut p = 50 + d.roll(scale) as i64;
            if whole {
                p = p * 100 + 50_000;
            }
            (d.pick(&ITEMS).to_string(), q, p)
        })
        .collect();
    let net: i64 = rows.iter().map(|r| r.1 * r.2).sum();
    let mut tax = net * rate / 100;
    if whole {
        tax -= tax % 100;
    }
    let date = (2025 + d.roll(2), 1 + d.roll(12), 1 + d.roll(28));
    let due = (date.0 + 1, 1 + d.roll(12), 1 + d.roll(28));
    Data { customer: d.pick(&PEOPLE).to_string(), date, due, number: 1 + d.roll(9000), rows, net, tax }
}

fn iso(d: (usize, usize, usize)) -> Option<String> {
    Some(format!("{:04}-{:02}-{:02}", d.0, d.1, d.2))
}

type At = Option<(u32, [f32; 4])>;

fn truth(name: &'static str, kind: FieldKind, value: Option<String>, at: At) -> Truth {
    Truth { name, kind, value: value.filter(|_| at.is_some()), at }
}

pub type Design = (&'static str, fn(usize) -> (Canvas, Vec<Truth>));

pub const DESIGNS: [Design; 6] = [
    ("spanish", spanish),
    ("english", english),
    ("colombian", colombian),
    ("compact", compact),
    ("stacked", stacked),
    ("ticket", ticket),
];

use FieldKind::{Date, Number, Text};

/// Labels to the left, amounts aligned to the right under a table that grows.
fn spanish(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n, false, 21);
    let m = |c| format!("{} €", money(c, '.', Some(',')));
    let mut c = Canvas::new();
    let supplier = c.put(Left, 40.0, 60.0, 18.0, true, "Talleres Mediterráneo S.L.");
    c.put(Left, 40.0, 76.0, 9.0, false, "Calle Mayor 14, 46001 Valencia");
    c.put(Left, 40.0, 88.0, 9.0, false, "NIF: B12345678");
    c.put(Right, 555.0, 60.0, 20.0, true, "FACTURA");
    c.put(Left, 400.0, 100.0, 10.0, true, "Nº factura:");
    let code = format!("F-{}/{:04}", d.date.0, d.number);
    let number = c.put(Left, 480.0, 100.0, 10.0, false, &code);
    c.put(Left, 400.0, 115.0, 10.0, true, "Fecha:");
    let date = c.put(Left, 480.0, 115.0, 10.0, false, &format!("{:02}/{:02}/{}", d.date.2, d.date.1, d.date.0));
    c.put(Left, 400.0, 130.0, 10.0, true, "Vencimiento:");
    c.put(Left, 480.0, 130.0, 10.0, false, &format!("{:02}/{:02}/{}", d.due.2, d.due.1, d.due.0));
    // One in four has no order number.
    c.put(Left, 400.0, 145.0, 10.0, true, "Pedido:");
    let order = (n % 4 != 3).then(|| format!("P{}", d.number * 3));
    let order_at = order.as_ref().and_then(|o| c.put(Left, 480.0, 145.0, 10.0, false, o));
    c.put(Left, 40.0, 130.0, 10.0, true, "Cliente:");
    let customer = c.put(Left, 90.0, 130.0, 10.0, false, &d.customer);
    c.put(Left, 90.0, 143.0, 10.0, false, "Avenida del Puerto 233, 4º B");
    let mut y = 190.0;
    let head = |c: &mut Canvas, y: f32| {
        c.put(Left, 40.0, y, 10.0, true, "Concepto");
        c.put(Right, 360.0, y, 10.0, true, "Cantidad");
        c.put(Right, 450.0, y, 10.0, true, "Precio");
        c.put(Right, 555.0, y, 10.0, true, "Total");
        c.line(40.0, y + 5.0, 555.0, y + 5.0);
    };
    head(&mut c, y);
    for (name, q, p) in &d.rows {
        y += 18.0;
        c.put(Left, 40.0, y, 10.0, false, name);
        c.put(Right, 360.0, y, 10.0, false, &q.to_string());
        c.put(Right, 450.0, y, 10.0, false, &m(*p));
        c.put(Right, 555.0, y, 10.0, false, &m(q * p));
    }
    // The longest ones leave the totals for a second page.
    if d.rows.len() > 20 {
        c.page();
        y = 40.0;
        head(&mut c, y);
    }
    y += 40.0;
    c.put(Left, 380.0, y, 10.0, false, "Subtotal");
    let net = c.put(Right, 555.0, y, 10.0, false, &m(d.net));
    c.put(Left, 380.0, y + 16.0, 10.0, false, "IVA 21%");
    let tax = c.put(Right, 555.0, y + 16.0, 10.0, false, &m(d.tax));
    c.put(Left, 380.0, y + 36.0, 12.0, true, "Total");
    let total = c.put(Right, 555.0, y + 36.0, 12.0, true, &m(d.net + d.tax));
    c.put(
        Left,
        40.0,
        y + 70.0,
        8.0,
        false,
        "Forma de pago: transferencia. Total de páginas y condiciones en el dorso.",
    );
    let list = vec![
        truth("supplier", Text, Some("Talleres Mediterráneo S.L.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("order", Text, order, order_at),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// A row of headings over the values.
fn english(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 100, false, 8);
    let m = |c| format!("${}", money(c, ',', Some('.')));
    let mut c = Canvas::new();
    c.put(Left, 50.0, 60.0, 26.0, true, "INVOICE");
    let supplier = c.put(Right, 545.0, 52.0, 12.0, true, "Blue Harbor Design LLC");
    c.put(Right, 545.0, 66.0, 9.0, false, "120 Main Street, Springfield, IL 62701");
    for (x, t) in [(50.0, "Invoice No."), (180.0, "Invoice date"), (310.0, "Due date"), (440.0, "Terms")] {
        c.put(Left, x, 110.0, 9.0, true, t);
    }
    let code = format!("{}", 10000 + d.number);
    let number = c.put(Left, 50.0, 124.0, 10.0, false, &code);
    let text = |d: (usize, usize, usize)| format!("{} {}, {}", MONTHS_EN[d.1 - 1], d.2, d.0);
    let date = c.put(Left, 180.0, 124.0, 10.0, false, &text(d.date));
    let due = c.put(Left, 310.0, 124.0, 10.0, false, &text(d.due));
    c.put(Left, 440.0, 124.0, 10.0, false, "Net 30");
    c.put(Left, 50.0, 160.0, 9.0, true, "Bill to");
    let customer = c.put(Left, 50.0, 174.0, 10.0, false, &d.customer);
    c.put(Left, 50.0, 187.0, 10.0, false, "45 Oak Avenue, Suite 300");
    let mut y = 225.0;
    for (s, x, t) in
        [(Left, 50.0, "Description"), (Right, 350.0, "Qty"), (Right, 440.0, "Unit price"), (Right, 545.0, "Amount")]
    {
        c.put(s, x, y, 9.0, true, t);
    }
    for (name, q, p) in &d.rows {
        y += 16.0;
        c.put(Left, 50.0, y, 10.0, false, name);
        c.put(Right, 350.0, y, 10.0, false, &q.to_string());
        c.put(Right, 440.0, y, 10.0, false, &m(*p));
        c.put(Right, 545.0, y, 10.0, false, &m(q * p));
    }
    y += 30.0;
    c.put(Right, 440.0, y, 10.0, false, "Subtotal");
    let net = c.put(Right, 545.0, y, 10.0, false, &m(d.net));
    c.put(Right, 440.0, y + 15.0, 10.0, false, "Sales tax (8%)");
    let tax = c.put(Right, 545.0, y + 15.0, 10.0, false, &m(d.tax));
    // Some also have a discount in the middle.
    let mut z = y + 30.0;
    let off = if n % 3 == 1 { d.net / 10 } else { 0 };
    if off > 0 {
        c.put(Right, 440.0, z, 10.0, false, "Discount");
        c.put(Right, 545.0, z, 10.0, false, &format!("({})", m(off)));
        z += 15.0;
    }
    c.put(Right, 440.0, z, 10.0, true, "Total");
    let total = c.put(Right, 545.0, z, 10.0, true, &m(d.net + d.tax - off));
    c.put(Right, 440.0, z + 15.0, 10.0, true, "Total paid");
    c.put(Right, 545.0, z + 15.0, 10.0, false, &m(0));
    let list = vec![
        truth("supplier", Text, Some("Blue Harbor Design LLC".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("due", Date, iso(d.due), due),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax - off)), total),
    ];
    (c, list)
}

/// Pesos without cents, dates in words, a ruled table.
fn colombian(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 200, true, 19);
    let m = |c| format!("$ {}", money(c, '.', None));
    let mut c = Canvas::new();
    let supplier = c.put(Middle, 297.0, 50.0, 15.0, true, "Distribuidora Andina S.A.S.");
    c.put(Middle, 297.0, 64.0, 9.0, false, "NIT 900.123.456-7 - Régimen común");
    c.put(Middle, 297.0, 88.0, 12.0, true, "FACTURA ELECTRÓNICA DE VENTA");
    let code = format!("FEV {}", d.number);
    c.put(Left, 400.0, 110.0, 10.0, true, "No.");
    let number = c.put(Left, 425.0, 110.0, 10.0, false, &code);
    c.put(Left, 45.0, 110.0, 10.0, true, "Fecha de expedición:");
    let words = |d: (usize, usize, usize)| format!("{} de {} de {}", d.2, MONTHS[d.1 - 1], d.0);
    let date = c.put(Left, 155.0, 110.0, 10.0, false, &words(d.date));
    c.put(Left, 45.0, 125.0, 10.0, true, "Fecha de vencimiento:");
    let due = c.put(Left, 160.0, 125.0, 10.0, false, &words(d.due));
    c.put(Left, 45.0, 145.0, 10.0, true, "Señor(es):");
    let customer = c.put(Left, 105.0, 145.0, 10.0, false, &d.customer);
    c.put(Left, 45.0, 160.0, 10.0, true, "NIT / C.C.:");
    let tax_id = format!("{}.{:03}.{:03}", 10 + d.number % 80, d.number % 1000, 999 - d.number % 900);
    let id = c.put(Left, 105.0, 160.0, 10.0, false, &tax_id);
    let (top, cols) = (180.0, [45.0, 300.0, 350.0, 450.0, 550.0]);
    let mut y = top + 13.0;
    for (i, t) in ["Descripción", "Cant.", "Vr. unitario", "Vr. total"].iter().enumerate() {
        c.put(Left, cols[i] + 4.0, y, 9.0, true, t);
    }
    for (name, q, p) in &d.rows {
        y += 16.0;
        c.put(Left, 49.0, y, 9.0, false, name);
        c.put(Right, 346.0, y, 9.0, false, &q.to_string());
        c.put(Right, 446.0, y, 9.0, false, &m(*p));
        c.put(Right, 546.0, y, 9.0, false, &m(q * p));
    }
    let bottom = y + 5.0;
    for i in 0..=d.rows.len() + 1 {
        c.line(45.0, top + 2.0 + 16.0 * i as f32, 550.0, top + 2.0 + 16.0 * i as f32);
    }
    cols.iter().for_each(|x| c.line(*x, top + 2.0, *x, bottom));
    let mut row = |label: &str, value: i64, y: f32, bold: bool| {
        c.put(Left, 354.0, y, 9.0, bold, label);
        c.put(Right, 546.0, y, 9.0, bold, &m(value))
    };
    let net = row("SUBTOTAL", d.net, bottom + 14.0, false);
    let tax = row("IVA 19%", d.tax, bottom + 28.0, false);
    row("TOTAL IVA", d.tax, bottom + 42.0, false);
    let total = row("TOTAL A PAGAR", d.net + d.tax, bottom + 56.0, true);
    let list = vec![
        truth("supplier", Text, Some("Distribuidora Andina S.A.S.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("due", Date, iso(d.due), due),
        truth("customer", Text, Some(d.customer), customer),
        truth("id", Text, Some(tax_id), id),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// Label and value in one run of text, several pairs per line.
fn compact(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 300, false, 10);
    let m = |c| money(c, '.', Some(','));
    let mut c = Canvas::new();
    let pair = |c: &mut Canvas, x: f32, y: f32, label: &str, value: &str| {
        let start = x + width(&format!("{label} "), 10.0);
        c.put(Left, x, y, 10.0, false, &format!("{label} {value}"));
        Some((1, [start, y - 7.5, start + width(value, 10.0), y + 2.2]))
    };
    c.put(Left, 40.0, 50.0, 14.0, true, "Presupuesto");
    let supplier = pair(&mut c, 40.0, 70.0, "Emisor:", "Jardines Rosalía");
    let code = format!("{}-{}", d.date.0, d.number);
    let number = pair(&mut c, 300.0, 70.0, "Número:", &code);
    let short = |d: (usize, usize, usize)| format!("{}-{}-{:02}", d.2, &MONTHS[d.1 - 1][..3], d.0 % 100);
    let date = pair(&mut c, 40.0, 85.0, "Fecha:", &short(d.date));
    pair(&mut c, 140.0, 85.0, "Válido hasta:", &short(d.due));
    let customer = pair(&mut c, 40.0, 100.0, "Cliente:", &d.customer);
    let mut y = 130.0;
    for (name, q, p) in &d.rows {
        c.put(Left, 40.0, y, 10.0, false, &format!("{q} x {name}"));
        c.put(Right, 500.0, y, 10.0, false, &m(q * p));
        y += 14.0;
    }
    y += 10.0;
    let net = pair(&mut c, 40.0, y, "Base:", &m(d.net));
    let tax = pair(&mut c, 40.0, y + 14.0, "IVA (10%):", &m(d.tax));
    let total = pair(&mut c, 40.0, y + 28.0, "Total presupuesto:", &format!("{} EUR", m(d.net + d.tax)));
    let list = vec![
        truth("supplier", Text, Some("Jardines Rosalía".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// Totals in a row of headings at the foot, dates with dots and refunds with a minus sign.
fn stacked(n: usize) -> (Canvas, Vec<Truth>) {
    let mut d = data(n + 400, false, 21);
    if n % 5 == 2 {
        (d.net, d.tax) = (-d.net, -d.tax);
    }
    let m = |c| money(c, ' ', Some(','));
    let mut c = Canvas::new();
    let supplier = c.put(Left, 40.0, 50.0, 13.0, true, "Imprenta Quevedo e Hijos, S.A.");
    c.put(Left, 40.0, 64.0, 8.0, false, "CIF A-28000001 · Tel. 910 000 000");
    c.put(Left, 330.0, 100.0, 9.0, false, "CLIENTE");
    let customer = c.put(Left, 330.0, 113.0, 11.0, true, &d.customer);
    c.put(Left, 330.0, 126.0, 9.0, false, "Paseo de la Habana 8");
    c.put(Left, 40.0, 100.0, 9.0, false, "FACTURA");
    let code = format!("{:06}", d.number);
    let number = c.put(Left, 40.0, 113.0, 11.0, true, &code);
    c.put(Left, 130.0, 100.0, 9.0, false, "FECHA");
    let date = c.put(Left, 130.0, 113.0, 11.0, true, &format!("{:02}.{:02}.{}", d.date.2, d.date.1, d.date.0));
    let mut y = 160.0;
    for (s, x, t) in [(Left, 40.0, "Trabajo"), (Right, 555.0, "Importe")] {
        c.put(s, x, y, 9.0, true, t);
    }
    for (name, q, p) in &d.rows {
        y += 15.0;
        c.put(Left, 40.0, y, 10.0, false, &format!("{name} ({q} uds.)"));
        c.put(Right, 555.0, y, 10.0, false, &m(q * p));
    }
    // Printed at the foot, but lower when the list is long.
    let y = if d.rows.len() > 15 { 760.0 } else { 700.0 };
    for (x, t) in [(200.0, "Base imponible"), (300.0, "IVA"), (400.0, "Recargo"), (555.0, "TOTAL EUR")] {
        c.put(Right, x, y, 9.0, false, t);
    }
    let net = c.put(Right, 200.0, y + 14.0, 10.0, false, &m(d.net));
    let tax = c.put(Right, 300.0, y + 14.0, 10.0, false, &m(d.tax));
    c.put(Right, 400.0, y + 14.0, 10.0, false, "0,00");
    let total = c.put(Right, 555.0, y + 14.0, 11.0, true, &m(d.net + d.tax));
    let list = vec![
        truth("supplier", Text, Some("Imprenta Quevedo e Hijos, S.A.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// Everything centred or in two columns close together, with American dates.
fn ticket(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 500, false, 7);
    let m = |c| money(c, ',', Some('.'));
    let mut c = Canvas::new();
    c.put(Middle, 297.0, 50.0, 16.0, true, "Sales Receipt");
    let supplier = c.put(Middle, 297.0, 68.0, 11.0, false, "Corner Hardware");
    c.put(Middle, 297.0, 82.0, 9.0, false, "Phone: 555-0100");
    let code = format!("R{:05}", d.number);
    c.put(Left, 180.0, 110.0, 10.0, false, "Receipt #");
    let number = c.put(Right, 415.0, 110.0, 10.0, false, &code);
    c.put(Left, 180.0, 124.0, 10.0, false, "Date");
    let american = |d: (usize, usize, usize)| format!("{:02}/{:02}/{}", d.1, d.2, d.0);
    let date = c.put(Right, 415.0, 124.0, 10.0, false, &american(d.date));
    // Proves the order of day and month in every copy.
    c.put(Left, 180.0, 138.0, 10.0, false, "Return by");
    c.put(Right, 415.0, 138.0, 10.0, false, "12/31/2027");
    let mut y = 160.0;
    for (name, q, p) in &d.rows {
        c.put(Left, 180.0, y, 10.0, false, &format!("{q} {name}"));
        c.put(Right, 415.0, y, 10.0, false, &m(q * p));
        y += 14.0;
    }
    c.line(180.0, y, 415.0, y);
    c.put(Left, 180.0, y + 16.0, 10.0, false, "Sub-total");
    let net = c.put(Right, 415.0, y + 16.0, 10.0, false, &m(d.net));
    c.put(Left, 180.0, y + 30.0, 10.0, false, "Tax");
    let tax = c.put(Right, 415.0, y + 30.0, 10.0, false, &m(d.tax));
    c.put(Left, 180.0, y + 46.0, 13.0, true, "TOTAL");
    let total = c.put(Right, 415.0, y + 46.0, 13.0, true, &format!("USD {}", m(d.net + d.tax)));
    c.put(Left, 180.0, y + 62.0, 10.0, false, "Total items");
    c.put(Right, 415.0, y + 62.0, 10.0, false, &d.rows.len().to_string());
    let list = vec![
        truth("supplier", Text, Some("Corner Hardware".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// As a scanner leaves it: a little turned, greyish and with specks.
pub fn worn(img: &RgbImage, degrees: f32, seed: u64) -> RgbImage {
    let (w, h) = img.dimensions();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut d = Dice(seed);
    RgbImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let (sx, sy) = (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos);
        let v = image::imageops::interpolate_bilinear(img, sx.max(0.0), sy.max(0.0)).map_or(255, |p| p[0]);
        let noise = d.roll(24) as i32 - 12;
        let speck = if d.roll(6000) == 0 { 120 } else { 0 };
        let v = (30.0 + f32::from(v) * 0.85) as i32 + noise - speck;
        image::Rgb([v.clamp(0, 255) as u8; 3])
    })
}

/// Written after the reader worked on the ones above, to measure it on designs it was not made for.
pub const HELD_OUT: [Design; 4] =
    [("utility", utility), ("american", american), ("wordy", wordy), ("bilingual", bilingual)];

/// An electricity bill: the amount twice, periods, contract numbers and boxes side by side.
fn utility(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 600, false, 21);
    let m = |c| format!("{}€", money(c, '.', Some(',')));
    let mut c = Canvas::new();
    let supplier = c.put(Left, 45.0, 55.0, 16.0, true, "Energía Clara, S.A.U.");
    c.put(Left, 45.0, 70.0, 8.0, false, "Pl. de la Luz 1, 28013 Madrid. CIF A81948077");
    c.line(45.0, 85.0, 290.0, 85.0);
    c.put(Left, 45.0, 100.0, 9.0, true, "DATOS DE LA FACTURA");
    c.put(Left, 45.0, 116.0, 9.0, false, "Importe total:");
    c.put(Left, 160.0, 116.0, 9.0, true, &m(d.net + d.tax));
    c.put(Left, 45.0, 129.0, 9.0, false, "Nº de factura:");
    let code = format!("PMR{}N{:07}", d.date.0 % 100, d.number * 37);
    let number = c.put(Left, 160.0, 129.0, 9.0, false, &code);
    c.put(Left, 45.0, 142.0, 9.0, false, "Fecha de emisión:");
    let words = |d: (usize, usize, usize)| format!("{:02} de {} de {}", d.2, MONTHS[d.1 - 1], d.0);
    let date = c.put(Left, 160.0, 142.0, 9.0, false, &words(d.date));
    c.put(Left, 45.0, 155.0, 9.0, false, "Periodo de consumo:");
    c.put(Left, 160.0, 155.0, 9.0, false, "01/02/2026 a 28/02/2026");
    c.put(Left, 45.0, 168.0, 9.0, false, "Fecha de cargo:");
    let due = c.put(Left, 160.0, 168.0, 9.0, false, &words(d.due));
    c.put(Left, 330.0, 100.0, 9.0, true, "DATOS DEL CONTRATO");
    c.put(Left, 330.0, 116.0, 9.0, false, "Titular:");
    let customer = c.put(Left, 370.0, 116.0, 9.0, false, &d.customer);
    c.put(Left, 330.0, 129.0, 9.0, false, "Contrato:");
    let contract_code = format!("{:09}", 100_000_000 + d.number * 7);
    let contract = c.put(Left, 370.0 + 5.0, 129.0, 9.0, false, &contract_code);
    let mut y = 210.0;
    c.put(Left, 45.0, y, 10.0, true, "DETALLE DE LA FACTURA");
    for (name, _, p) in &d.rows {
        y += 14.0;
        c.put(Left, 45.0, y, 9.0, false, &format!("{name} 28 días x 0,104229 €/kW día"));
        c.put(Right, 550.0, y, 9.0, false, &m(*p));
    }
    c.put(Left, 45.0, y + 20.0, 9.0, false, "Base imponible");
    let net = c.put(Right, 550.0, y + 20.0, 9.0, false, &m(d.net));
    c.put(Left, 45.0, y + 34.0, 9.0, false, "IVA");
    c.put(Left, 300.0, y + 34.0, 9.0, false, &format!("21% s/ {}", m(d.net)));
    let tax = c.put(Right, 550.0, y + 34.0, 9.0, false, &m(d.tax));
    c.put(Left, 45.0, y + 52.0, 11.0, true, "TOTAL IMPORTE FACTURA");
    let total = c.put(Right, 550.0, y + 52.0, 11.0, true, &m(d.net + d.tax));
    let list = vec![
        truth("supplier", Text, Some("Energía Clara, S.A.U.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("due", Date, iso(d.due), due),
        truth("customer", Text, Some(d.customer), customer),
        truth("contract", Text, Some(contract_code), contract),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// Labels aligned to the right, a total of units beside that of money, payments, and rows that come and go.
fn american(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 700, false, 6);
    let m = |c| money(c, ',', Some('.'));
    let mut c = Canvas::new();
    let supplier = c.put(Left, 50.0, 50.0, 14.0, false, "Granite Peak Supply Co.");
    c.put(Left, 50.0, 64.0, 9.0, false, "900 Quarry Road, Denver, CO 80202");
    c.put(Right, 545.0, 50.0, 14.0, false, "Invoice");
    let mut y = 80.0;
    let mut side = |c: &mut Canvas, label: &str, value: &str| {
        c.put(Right, 450.0, y, 9.0, true, label);
        let at = c.put(Left, 458.0, y, 9.0, false, value);
        y += 12.0;
        at
    };
    let code = format!("INV-{}", 1000 + d.number);
    let number = side(&mut c, "Invoice #:", &code);
    let slashes = |d: (usize, usize, usize)| format!("{}/{}/{}", d.1, d.2, d.0);
    let date = side(&mut c, "Date:", &slashes(d.date));
    if n % 3 == 1 {
        side(&mut c, "Ship date:", &slashes(d.due));
    }
    let po = (n % 3 != 2).then(|| format!("PO {}", d.number + 5));
    let po_at = po.as_ref().and_then(|p| side(&mut c, "P.O. number:", p));
    side(&mut c, "Return policy until:", "12/31/2027");
    c.put(Left, 50.0, 100.0, 9.0, true, "Customer:");
    let customer = c.put(Left, 50.0, 112.0, 9.0, false, &d.customer);
    c.put(Left, 50.0, 124.0, 9.0, false, "77 Sunset Blvd");
    let mut y = 170.0;
    for (s, x, t) in [(Left, 50.0, "Item"), (Right, 400.0, "Units"), (Right, 545.0, "Total")] {
        c.put(s, x, y, 9.0, true, t);
    }
    let mut units = 0;
    for (name, q, p) in &d.rows {
        y += 13.0;
        units += q;
        c.put(Left, 50.0, y, 9.0, false, name);
        c.put(Right, 400.0, y, 9.0, false, &q.to_string());
        c.put(Right, 545.0, y, 9.0, false, &m(q * p));
    }
    c.line(50.0, y + 5.0, 545.0, y + 5.0);
    c.put(Left, 300.0, y + 18.0, 9.0, false, "Sub Total");
    c.put(Right, 400.0, y + 18.0, 9.0, false, &units.to_string());
    let net = c.put(Right, 545.0, y + 18.0, 9.0, false, &m(d.net));
    let mut z = y + 31.0;
    // Freight only on some, and tax not always.
    if n % 2 == 1 {
        c.put(Left, 300.0, z, 9.0, false, "Freight");
        c.put(Right, 545.0, z, 9.0, false, &m(0));
        z += 13.0;
    }
    let taxed = n % 4 != 2;
    let mut tax = None;
    if taxed {
        c.put(Left, 300.0, z, 9.0, false, "Tax");
        tax = c.put(Right, 545.0, z, 9.0, false, &m(d.tax));
        z += 13.0;
    }
    let sum = d.net + if taxed { d.tax } else { 0 };
    c.put(Left, 300.0, z, 9.0, true, "Total");
    let total = c.put(Right, 545.0, z, 9.0, true, &m(sum));
    c.put(Left, 300.0, z + 13.0, 9.0, false, "Payments");
    c.put(Right, 545.0, z + 13.0, 9.0, false, &format!("-{}", m(sum / 2)));
    c.put(Left, 300.0, z + 26.0, 9.0, true, "Balance due");
    let due = c.put(Right, 545.0, z + 26.0, 9.0, true, &format!("${}", m(sum - sum / 2)));
    c.put(
        Left,
        50.0,
        z + 60.0,
        8.0,
        false,
        "Total due within 30 days. A fee of 1.5% applies to late payments. Thank you!",
    );
    let list = vec![
        truth("supplier", Text, Some("Granite Peak Supply Co.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("po", Text, po, po_at),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(sum)), total),
        truth("balance", Number, Some(canon(sum - sum / 2)), due),
    ];
    (c, list)
}

/// Prose of any length between the data, and no colons.
fn wordy(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 800, true, 19);
    let m = |c| money(c, '.', None);
    let mut c = Canvas::new();
    let supplier = c.put(Right, 550.0, 50.0, 13.0, true, "Consultores Asociados Ltda");
    c.put(Right, 550.0, 63.0, 9.0, false, "Carrera 7 # 71-21, Bogotá D.C.");
    let words = |d: (usize, usize, usize)| format!("{} {} de {}", MONTHS[d.1 - 1], d.2, d.0);
    c.put(Left, 45.0, 95.0, 11.0, true, "Cuenta de cobro");
    let code = format!("{}", d.number);
    let number = c.put(Left, 140.0, 95.0, 11.0, false, &code);
    c.put(Left, 45.0, 112.0, 10.0, false, "Fecha");
    let date = c.put(Left, 100.0, 112.0, 10.0, false, &words(d.date));
    c.put(Left, 45.0, 126.0, 10.0, false, "Cliente");
    let customer = c.put(Left, 100.0, 126.0, 10.0, false, &d.customer);
    let mut y = 160.0;
    for (name, q, _) in &d.rows {
        c.put(
            Left,
            45.0,
            y,
            10.0,
            false,
            &format!(
                "Por concepto de {} durante {q} días del total contratado, según lo pactado.",
                name.to_lowercase()
            ),
        );
        y += 14.0;
    }
    y += 16.0;
    c.put(Left, 45.0, y, 10.0, false, "Valor de los servicios");
    let net = c.put(Right, 300.0, y, 10.0, false, &m(d.net));
    c.put(Left, 45.0, y + 14.0, 10.0, false, "IVA del 19%");
    let tax = c.put(Right, 300.0, y + 14.0, 10.0, false, &m(d.tax));
    c.put(Left, 45.0, y + 28.0, 10.0, true, "Valor total");
    let total = c.put(Right, 300.0, y + 28.0, 10.0, true, &m(d.net + d.tax));
    c.put(Left, 45.0, y + 60.0, 10.0, false, "Favor consignar el valor total en la cuenta de ahorros 123-456789-01.");
    let list = vec![
        truth("supplier", Text, Some("Consultores Asociados Ltda".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}

/// Two languages per label, narrow boxes, and data that some copies leave blank.
fn bilingual(n: usize) -> (Canvas, Vec<Truth>) {
    let d = data(n + 900, false, 21);
    let m = |c| money(c, '.', Some(','));
    let mut c = Canvas::new();
    c.put(Left, 40.0, 45.0, 15.0, true, "Factura / Invoice");
    let supplier = c.put(Left, 40.0, 62.0, 10.0, true, "Frutas Levante Export S.L.");
    let xs = [40.0, 160.0, 290.0, 420.0, 555.0];
    for (i, t) in ["Número / Number", "Fecha / Date", "Vencimiento / Due", "Incoterm"].iter().enumerate() {
        c.put(Left, xs[i] + 3.0, 90.0, 8.0, false, t);
    }
    let code = format!("EXP{:05}", d.number);
    let number = c.put(Left, xs[0] + 3.0, 102.0, 10.0, true, &code);
    let slashes = |d: (usize, usize, usize)| format!("{:02}/{:02}/{}", d.2, d.1, d.0);
    let date = c.put(Left, xs[1] + 3.0, 102.0, 10.0, true, &slashes(d.date));
    let has_due = n % 3 != 1;
    let due = if has_due { c.put(Left, xs[2] + 3.0, 102.0, 10.0, true, &slashes(d.due)) } else { None };
    c.put(Left, xs[3] + 3.0, 102.0, 10.0, true, "FOB");
    for x in xs {
        c.line(x, 80.0, x, 108.0);
    }
    for y in [80.0, 108.0] {
        c.line(40.0, y, 555.0, y);
    }
    c.put(Left, 43.0, 125.0, 8.0, false, "Comprador / Buyer");
    let customer = c.put(Left, 43.0, 137.0, 10.0, true, &d.customer);
    let mut y = 170.0;
    for (s, x, t) in [(Left, 43.0, "Producto / Item"), (Right, 420.0, "Peso kg / Weight"), (Right, 550.0, "Total EUR")]
    {
        c.put(s, x, y, 8.0, false, t);
    }
    let mut weight = 0;
    for (name, q, p) in &d.rows {
        y += 14.0;
        weight += q * 137;
        c.put(Left, 43.0, y, 10.0, false, name);
        c.put(Right, 420.0, y, 10.0, false, &m(q * 13700));
        c.put(Right, 550.0, y, 10.0, false, &m(q * p));
    }
    y += 24.0;
    c.put(Left, 300.0, y, 9.0, false, "Peso total / Total weight");
    c.put(Right, 550.0, y, 10.0, false, &m(weight * 100));
    c.put(Left, 300.0, y + 14.0, 9.0, false, "Neto / Net");
    let net = c.put(Right, 550.0, y + 14.0, 10.0, false, &m(d.net));
    c.put(Left, 300.0, y + 28.0, 9.0, false, "IVA / VAT 21%");
    let tax = c.put(Right, 550.0, y + 28.0, 10.0, false, &m(d.tax));
    c.put(Left, 300.0, y + 42.0, 9.0, true, "Total a pagar / Total due");
    let total = c.put(Right, 550.0, y + 42.0, 10.0, true, &m(d.net + d.tax));
    let list = vec![
        truth("supplier", Text, Some("Frutas Levante Export S.L.".into()), supplier),
        truth("number", Text, Some(code), number),
        truth("date", Date, iso(d.date), date),
        truth("due", Date, iso(d.due).filter(|_| has_due), due),
        truth("customer", Text, Some(d.customer), customer),
        truth("net", Number, Some(canon(d.net)), net),
        truth("tax", Number, Some(canon(d.tax)), tax),
        truth("total", Number, Some(canon(d.net + d.tax)), total),
    ];
    (c, list)
}
