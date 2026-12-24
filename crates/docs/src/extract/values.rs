//! Numbers and dates as people write them in Spanish and English.
use std::collections::BTreeSet;
use std::ops::Range;

/// Lower case letters and digits only, without accents: what is compared between documents.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        out.push(match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ª' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'º' | '°' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => continue,
        });
    }
    out
}

/// What the whole document says about how it writes numbers and dates.
#[derive(Debug, Clone, Default)]
pub struct Hints {
    /// Numbers where the comma, or the point, certainly marks the decimals.
    decimal: [usize; 2],
    /// The same for thousands.
    thousands: [usize; 2],
    /// Different numbers such as "1.234", that could be either.
    either: [BTreeSet<String>; 2],
    /// Prices in a currency without cents.
    no_cents: bool,
    day_first: usize,
    month_first: usize,
    spanish: usize,
    english: usize,
}

const SPANISH: &str = " factura fecha cliente importe iva cantidad descripcion precio de el la los las del para por con \
    numero direccion telefono vencimiento pagar recibo contrato nit cif nif ";
const ENGLISH: &str = " invoice date customer amount tax quantity qty description price the of and for to with bill due \
    number address phone receipt payment ship sold balance ";

impl Hints {
    pub fn read(&mut self, line: &str) {
        for w in line.split_whitespace() {
            let f = fold(w);
            self.spanish += usize::from(has(SPANISH, &f));
            self.english += usize::from(has(ENGLISH, &f));
            self.no_cents |= matches!(f.as_str(), "cop" | "clp" | "pyg") && w.chars().any(char::is_uppercase);
            let w = w.trim_matches(|c: char| "$€£+-()%:;".contains(c)).trim_end_matches(['.', ',']);
            match shape(w) {
                Some(Shape::Decimal(sep, 2)) => self.decimal[sep] += 1,
                Some(Shape::Thousands(sep)) => self.thousands[sep] += 1,
                Some(Shape::Both(sep)) => {
                    self.decimal[sep] += 1;
                    self.thousands[1 - sep] += 1;
                }
                Some(Shape::Either(sep)) => {
                    self.either[sep].insert(w.to_string());
                }
                _ => {}
            }
        }
        for (_, d) in find_dates(line) {
            if let Order::Numeric(a, b) = d.order {
                self.day_first += usize::from(a > 12);
                self.month_first += usize::from(b > 12);
            }
        }
    }

    pub fn has_spanish(&self) -> bool {
        self.spanish > 0
    }

    pub fn merge(&mut self, o: &Hints) {
        for i in 0..2 {
            self.decimal[i] += o.decimal[i];
            self.thousands[i] += o.thousands[i];
            self.either[i].extend(o.either[i].iter().cloned());
        }
        self.no_cents |= o.no_cents;
        self.day_first += o.day_first;
        self.month_first += o.month_first;
        self.spanish += o.spanish;
        self.english += o.english;
    }

    /// For "1.234": whether the mark separates thousands, and whether that is certain.
    fn is_thousands(&self, sep: usize, money: bool) -> (bool, bool) {
        let yes = self.thousands[sep] + self.decimal[1 - sep];
        let no = self.decimal[sep] + self.thousands[1 - sep];
        match (yes, no) {
            (0, 0) => {
                let same = self.either[sep].len() >= 3 && self.either[1 - sep].is_empty();
                (true, money || self.no_cents || same)
            }
            (0, _) => (false, false),
            _ => (yes >= no, yes >= 4 * no),
        }
    }

    /// The document has prices with cents, so one without them may have lost its mark.
    pub fn has_cents(&self) -> bool {
        self.decimal[0] + self.decimal[1] > 0
    }
}

pub fn has(list: &str, word: &str) -> bool {
    !word.is_empty() && list.split(' ').any(|w| w == word)
}

const MARKS: [char; 2] = [',', '.'];

enum Shape {
    Plain,
    /// Which mark, and how many decimals.
    Decimal(usize, usize),
    Thousands(usize),
    /// Thousands and decimals; the index is that of the decimals.
    Both(usize),
    Either(usize),
}

fn shape(t: &str) -> Option<Shape> {
    if !t.starts_with(|c: char| c.is_ascii_digit()) || !t.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if !t.chars().all(|c| c.is_ascii_digit() || MARKS.contains(&c)) {
        return None;
    }
    let count = MARKS.map(|m| t.matches(m).count());
    let groups = |s: &str, m: char| {
        let mut p = s.split(m);
        let first = p.next().unwrap_or("");
        (1..=3).contains(&first.len()) && !first.starts_with('0') && p.all(|g| g.len() == 3)
    };
    match count {
        [0, 0] => Some(Shape::Plain),
        [a, b] if a > 0 && b > 0 => {
            let dec = usize::from(t.rfind('.') > t.rfind(','));
            let (int, _) = t.rsplit_once(MARKS[dec])?;
            (count[dec] == 1 && groups(int, MARKS[1 - dec])).then_some(Shape::Both(dec))
        }
        _ => {
            let sep = usize::from(count[1] > 0);
            let (int, frac) = t.rsplit_once(MARKS[sep])?;
            if count[sep] > 1 {
                return groups(t, MARKS[sep]).then_some(Shape::Thousands(sep));
            }
            let either = frac.len() == 3 && int.len() <= 3 && !int.starts_with('0');
            Some(if either { Shape::Either(sep) } else { Shape::Decimal(sep, frac.len()) })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    /// "1234.5"
    pub value: String,
    pub sure: bool,
    /// Has a currency or a percent sign.
    pub unit: bool,
    /// Only digits, as an identifier could be.
    pub plain: bool,
    pub cents: bool,
}

pub fn is_currency(word: &str) -> bool {
    let w = word.trim_matches(|c: char| "().:".contains(c));
    let code = has(" EUR USD COP MXN ARS CLP PEN GBP BRL UYU PYG BOB CRC DOP GTQ CAD AUD CHF ", w);
    code || matches!(
        w,
        "€" | "$" | "£" | "¥" | "US$" | "U$S" | "S/" | "Bs" | "RD$" | "R$" | "COL$" | "MX$" | "Q" | "euros"
    )
}

pub fn parse_number(text: &str, hints: &Hints) -> Option<Number> {
    let mut t: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let mut unit = false;
    // The sign may be inside or outside the currency: "-$5", "$ -5", "(5 €)".
    let mut negative = false;
    loop {
        let before = t.len();
        t = t.trim().to_string();
        if let Some(inner) = t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            t = inner.to_string();
            negative = true;
            continue;
        }
        let first = t.find(|c: char| c.is_ascii_digit() || "-−–(".contains(c)).unwrap_or(0);
        if first > 0 {
            if !t[..first].split_whitespace().all(is_currency) {
                return None;
            }
            t.drain(..first);
            unit = true;
        }
        let last = t
            .rfind(|c: char| c.is_ascii_digit() || "-−–),.;".contains(c))
            .map_or(0, |i| i + t[i..].chars().next().map_or(0, char::len_utf8));
        if last > 0 && last < t.len() {
            let tail = t[last..].trim();
            if tail != "%" && !tail.split_whitespace().all(is_currency) {
                return None;
            }
            t.truncate(last);
            unit = true;
        }
        for sign in ['-', '−', '–'] {
            let cut = t.strip_prefix(sign).or_else(|| t.strip_suffix(sign));
            if let Some(cut) = cut {
                if negative {
                    return None;
                }
                negative = true;
                t = cut.to_string();
                break;
            }
        }
        t = t.trim_end_matches(['.', ',', ';']).to_string();
        if t.len() == before {
            break;
        }
    }
    let mut sure = true;
    if t.contains(['\'', '’']) {
        let whole = t.split(['.', ',']).next().unwrap_or("");
        if !whole.split(['\'', '’']).skip(1).all(|g| g.len() == 3) {
            return None;
        }
        t = t.replace(['\'', '’'], "");
    }
    let mut spaced = false;
    if t.contains(' ') {
        // Recognition sometimes puts blanks around the marks.
        for m in MARKS {
            for bad in [format!(" {m}"), format!("{m} ")] {
                if t.contains(&bad) {
                    t = t.replace(&bad, &m.to_string());
                    sure = false;
                }
            }
        }
        let parts: Vec<&str> = t.split_whitespace().collect();
        let (last, rest) = parts.split_last()?;
        if !rest.is_empty() {
            let whole = last.split(MARKS).next()?;
            let ok = (1..=3).contains(&rest[0].len())
                && rest[1..].iter().chain([&whole]).all(|g| g.len() == 3)
                && rest.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()));
            if !ok || last.matches(MARKS).count() > 1 {
                return None;
            }
            // "5 100" may well be a quantity and a price.
            sure &= unit || last.contains(MARKS);
            spaced = true;
            t = t.replace(' ', "");
        }
    }
    let shape = shape(&t)?;
    let plain = !unit && !spaced && matches!(shape, Shape::Plain);
    // Quetzales, but "Q-118" is a code.
    if text.trim_start().starts_with('Q') && (negative || matches!(shape, Shape::Plain)) {
        return None;
    }
    let (int, frac) = match shape {
        Shape::Plain => (t.clone(), ""),
        Shape::Decimal(sep, _) => t.split_once(MARKS[sep]).map(|(a, b)| (a.to_string(), b))?,
        Shape::Thousands(sep) => (t.replace(MARKS[sep], ""), ""),
        Shape::Both(sep) => t.split_once(MARKS[sep]).map(|(a, b)| (a.replace(MARKS[1 - sep], ""), b))?,
        Shape::Either(sep) => {
            let (thousands, certain) = if spaced { (false, true) } else { hints.is_thousands(sep, unit) };
            sure &= certain;
            let (a, b) = t.split_once(MARKS[sep])?;
            if thousands { (format!("{a}{b}"), "") } else { (a.to_string(), b) }
        }
    };
    let cents = frac.len() == 2;
    let (int, frac) = (int.trim_start_matches('0'), frac.trim_end_matches('0'));
    let mut value = String::new();
    if negative && !(int.is_empty() && frac.is_empty()) {
        value.push('-');
    }
    value.push_str(if int.is_empty() { "0" } else { int });
    if !frac.is_empty() {
        value.push('.');
        value.push_str(frac);
    }
    Some(Number { value, sure, unit, plain, cents })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Order {
    /// Year first or the month written out.
    Known(u32, u32),
    /// As printed: day and month, or the other way round.
    Numeric(u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Date {
    year: u32,
    order: Order,
}

impl Date {
    /// ISO, and whether the order of day and month is certain.
    pub fn resolve(&self, h: &Hints) -> (String, bool) {
        let (month, day, sure) = match self.order {
            Order::Known(m, d) => (m, d, true),
            Order::Numeric(a, b) if a > 12 || a == b => (b, a, true),
            Order::Numeric(a, b) if b > 12 => (a, b, true),
            Order::Numeric(a, b) => match (h.day_first, h.month_first) {
                (0, 0) => (b, a, h.english <= h.spanish),
                (_, 0) => (b, a, true),
                (0, _) => (a, b, true),
                _ => (b, a, false),
            },
        };
        (format!("{:04}-{month:02}-{day:02}", self.year), sure)
    }
}

const MONTHS: [&[&str]; 12] = [
    &["enero", "ene", "january", "jan"],
    &["febrero", "feb", "february"],
    &["marzo", "mar", "march"],
    &["abril", "abr", "april", "apr"],
    &["mayo", "may"],
    &["junio", "jun", "june"],
    &["julio", "jul", "july"],
    &["agosto", "ago", "august", "aug"],
    &["septiembre", "setiembre", "sep", "sept", "set", "september"],
    &["octubre", "oct", "october"],
    &["noviembre", "nov", "november"],
    &["diciembre", "dic", "december", "dec"],
];

fn valid(year: u32, month: u32, day: u32) -> bool {
    let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1900..=2100).contains(&year) && (1..=days).contains(&day)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(u32, usize),
    Word(String),
    Mark(char),
    Blank,
}

fn tokens(text: &str) -> Vec<(Tok, Range<usize>)> {
    let kind = |c: char| match c {
        c if c.is_ascii_digit() => 0,
        c if c.is_alphabetic() || matches!(c, 'º' | 'ª' | '°') => 1,
        c if c.is_whitespace() => 2,
        _ => 3,
    };
    let mut out: Vec<(Tok, Range<usize>)> = Vec::new();
    let mut it = text.char_indices().peekable();
    while let Some((at, c)) = it.next() {
        let k = kind(c);
        let mut end = at + c.len_utf8();
        while k != 3
            && let Some(&(i, n)) = it.peek()
            && kind(n) == k
        {
            end = i + n.len_utf8();
            it.next();
        }
        let s = &text[at..end];
        let tok = match k {
            0 => Tok::Num(s.parse().unwrap_or(u32::MAX), s.len()),
            1 => Tok::Word(fold(s)),
            2 => Tok::Blank,
            _ => Tok::Mark(c),
        };
        out.push((tok, at..end));
    }
    out
}

/// Every real date in the text with its place, in order.
pub fn find_dates(text: &str) -> Vec<(Range<usize>, Date)> {
    let toks = tokens(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let hit = numeric(&toks, i).or_else(|| written(&toks, i));
        match hit {
            Some((end, date)) => {
                out.push((toks[i].1.start..toks[end - 1].1.end, date));
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

fn full_year(n: u32, digits: usize) -> Option<u32> {
    match digits {
        4 => Some(n),
        2 => Some(if n < 70 { 2000 + n } else { 1900 + n }),
        _ => None,
    }
}

type Toks = [(Tok, Range<usize>)];

fn numeric(t: &Toks, at: usize) -> Option<(usize, Date)> {
    let get = |i: usize| t.get(i).map(|t| &t.0);
    // Part of a longer code, such as "A-12-03-2026-7".
    let joined = |mark: Option<&Tok>, beyond: Option<&Tok>| match mark {
        Some(Tok::Word(_)) => true,
        Some(Tok::Mark(m)) => "-/.,_".contains(*m) && matches!(beyond, Some(Tok::Num(..) | Tok::Word(_))),
        _ => false,
    };
    if at > 0 && joined(get(at - 1), at.checked_sub(2).and_then(get)) {
        return None;
    }
    let mut i = at;
    let mut nums = Vec::new();
    let mut mark = None;
    loop {
        let Some(Tok::Num(n, len)) = get(i) else { return None };
        nums.push((*n, *len));
        i += 1;
        if nums.len() == 3 {
            break;
        }
        let skip = |i: usize| i + usize::from(get(i) == Some(&Tok::Blank));
        i = skip(i);
        let Some(Tok::Mark(m @ ('/' | '-' | '.'))) = get(i) else { return None };
        if mark.is_some_and(|k| k != *m) {
            return None;
        }
        mark = Some(*m);
        i = skip(i + 1);
    }
    // "2026-03-12T10:30" is fine.
    let time = matches!(get(i), Some(Tok::Word(w)) if w == "t") && matches!(get(i + 1), Some(Tok::Num(..)));
    if !time && joined(get(i), get(i + 1)) {
        return None;
    }
    let [(a, la), (b, lb), (c, lc)] = nums[..] else { return None };
    if la == 4 && lb <= 2 && lc <= 2 {
        return valid(a, b, c).then_some((i, Date { year: a, order: Order::Known(b, c) }));
    }
    if la > 2 || lb > 2 {
        return None;
    }
    let year = full_year(c, lc)?;
    (valid(year, b, a) || valid(year, a, b)).then_some((i, Date { year, order: Order::Numeric(a, b) }))
}

/// "12 de marzo de 2026", "12-mar-26", "March 12th, 2026".
fn written(t: &Toks, at: usize) -> Option<(usize, Date)> {
    let get = |i: usize| t.get(i).map(|t| &t.0);
    if at > 0 && matches!(get(at - 1), Some(Tok::Num(..) | Tok::Word(_))) {
        return None;
    }
    let month = |i: usize| match get(i) {
        Some(Tok::Word(w)) => MONTHS.iter().position(|m| m.contains(&w.as_str())).map(|m| m as u32 + 1),
        _ => None,
    };
    let day = |i: usize| match get(i) {
        Some(Tok::Num(n, 1 | 2)) => Some(*n),
        _ => None,
    };
    let skip = |mut i: usize, words: &str| {
        while match get(i) {
            Some(Tok::Blank) => true,
            Some(Tok::Mark(m)) => "-/.,'’".contains(*m),
            Some(Tok::Word(w)) => has(words, w),
            _ => false,
        } {
            i += 1;
        }
        i
    };
    const JOIN: &str = " de del of o st nd rd th ro er the year ";
    let (m, d, i) = if let Some(d) = day(at) {
        let i = skip(at + 1, JOIN);
        (month(i)?, d, i + 1)
    } else {
        let m = month(at)?;
        let i = skip(at + 1, " ");
        (m, day(i)?, i + 1)
    };
    let i = skip(i, JOIN);
    let Some(Tok::Num(y, len)) = get(i) else { return None };
    let year = full_year(*y, *len)?;
    valid(year, m, d).then_some((i + 1, Date { year, order: Order::Known(m, d) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(t: &str, doc: &str) -> Option<(String, bool)> {
        let mut h = Hints::default();
        h.read(doc);
        parse_number(t, &h).map(|n| (n.value, n.sure))
    }

    #[test]
    fn numbers() {
        for (text, value) in [
            ("1.234,50 €", "1234.5"),
            ("1,234.50", "1234.5"),
            ("$ 1.234.567", "1234567"),
            ("(12,00)", "-12"),
            ("1 234,5", "1234.5"),
            ("1\u{a0}234\u{a0}567,89 EUR", "1234567.89"),
            ("-$5.20", "-5.2"),
            ("$ -5,20", "-5.2"),
            ("5,20-", "-5.2"),
            ("($1,234.00)", "-1234"),
            ("21 %", "21"),
            ("0,125", "0.125"),
            ("1'234.50", "1234.5"),
            ("$ 45.000", "45000"),
            ("0,00", "0"),
            ("EUR 12.50", "12.5"),
            ("US$ 1,000,000.00", "1000000"),
            ("150000", "150000"),
            ("Q1,234.50", "1234.5"),
        ] {
            assert_eq!(num(text, ""), Some((value.into(), true)), "{text}");
        }
        for bad in [
            "12.34.56",
            "1.23,456,7",
            "abc",
            "12 unidades",
            "",
            "€",
            "3 1.234,50",
            "12/03/2026",
            "1.2O4,50",
            "--5",
            "Q-118",
        ] {
            assert_eq!(num(bad, ""), None, "{bad}");
        }
    }

    #[test]
    fn ambiguous_numbers_need_evidence() {
        assert_eq!(num("1.234", ""), Some(("1234".into(), false)));
        assert_eq!(num("1.234", "12,50 3,20"), Some(("1234".into(), true)));
        assert_eq!(num("1,234", "12.50"), Some(("1234".into(), true)));
        assert_eq!(num("1.234", "12.50"), Some(("1.234".into(), false)));
        assert_eq!(num("1.234", "Valores en COP"), Some(("1234".into(), true)));
        assert_eq!(num("15.000", "2.300 4.500 8.200"), Some(("15000".into(), true)));
        assert_eq!(num("5 100", ""), Some(("5100".into(), false)));
        assert_eq!(num("$ 1.234", "12.50 9.99"), Some(("1.234".into(), false)));
    }

    fn date(t: &str, doc: &str) -> Vec<(String, bool)> {
        let mut h = Hints::default();
        h.read(doc);
        find_dates(t).iter().map(|d| d.1.resolve(&h)).collect()
    }

    #[test]
    fn dates() {
        for text in [
            "12/03/2026",
            "12-3-2026",
            "12.03.2026",
            "12 de marzo de 2026",
            "12 marzo 2026",
            "marzo 12 de 2026",
            "March 12, 2026",
            "Mar. 12, 2026",
            "12th of March, 2026",
            "12-mar-26",
            "12/MAR/2026",
            "2026-03-12",
            "2026-03-12T10:30:00",
            "Bogotá, 12 de marzo del 2026.",
            "12/03/2026 10:30",
            "12 / 03 / 26",
        ] {
            assert_eq!(date(text, ""), [("2026-03-12".to_string(), true)], "{text}");
        }
        for bad in [
            "31/02/2026",
            "13/13/2026",
            "12/03",
            "2026",
            "30 de febrero de 2026",
            "A-12-03-2026-7",
            "1.234.567",
            "00/03/2026",
            "12/03/20267",
            "marzo de 2026",
            "12-03/2026",
            "900.123.456-7",
        ] {
            assert_eq!(date(bad, ""), [], "{bad}");
        }
        assert_eq!(date("29/02/2024", "").len(), 1);
    }

    #[test]
    fn order_of_day_and_month() {
        assert_eq!(date("03/25/2026", ""), [("2026-03-25".into(), true)]);
        assert_eq!(date("03/04/2026", "due 03/25/2026"), [("2026-03-04".into(), true)]);
        assert_eq!(date("03/04/2026", "vence 25/04/2026"), [("2026-04-03".into(), true)]);
        assert_eq!(date("03/04/2026", "Invoice date and amount due"), [("2026-04-03".into(), false)]);
        assert_eq!(date("03/04/2026", "25/04/2026 04/25/2026"), [("2026-04-03".into(), false)]);
    }
}
