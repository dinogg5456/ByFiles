//! Excel: shared strings, texts inside cells, headers and footers, and comments.
use crate::drawing::{self, Scope};
use crate::package::Package;
use crate::rules::{Match, Rules};
use crate::text::{Host, Para, STOP, Style, Tally, cell_text};
use crate::xml::{Edits, Ev, Ns, esc, invalid, walk};
use byfiles_core::{ConvertError, JobCtx, ReplaceSample, Result};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const MAX_CELL: usize = 32_767;
const MAX_HEADER: usize = 255;

/// Reads a rich text: `t` elements, alone or in runs, without the phonetic guides.
#[derive(Default)]
struct Rich {
    para: Para,
    phonetic: Vec<Range<usize>>,
    skip: usize,
    in_text: bool,
}

impl Rich {
    fn new() -> Self {
        Self { para: Para { escapes: true, ..Default::default() }, ..Default::default() }
    }

    fn feed(&mut self, ns: Ns, name: &str, ev: &Ev, at: Range<usize>) {
        match (name, ev) {
            ("", ev) if self.in_text => self.para.feed(ev, at),
            ("rPh", Ev::Open(_)) => self.skip += 1,
            ("rPh", Ev::Close { from }) => {
                self.skip = self.skip.saturating_sub(1);
                self.phonetic.push(*from..at.end);
            }
            ("t", Ev::Open(tag)) if ns == Ns::Sheet && self.skip == 0 => {
                self.para.open(tag, at, false, Host::default());
                self.in_text = true;
            }
            ("t", Ev::Close { .. }) if self.in_text => {
                self.para.close();
                self.in_text = false;
            }
            _ => {}
        }
    }

    fn change(self, rules: &Rules) -> Result<Option<Change>> {
        let matches = rules.find(&self.para);
        if matches.is_empty() {
            return Ok(None);
        }
        let new = self.para.replaced(&matches, rules);
        if new.encode_utf16().count() > MAX_CELL {
            return Err(ConvertError::InvalidOption("a cell would have more than 32767 characters".into()));
        }
        let mut edits = Edits::default();
        self.para.replace(&matches, rules, Style::Sheet, &mut edits);
        // They point at characters that have moved.
        self.phonetic.into_iter().for_each(|r| edits.cut(r));
        Ok(Some(Change {
            times: matches.len() as u64,
            sample: rules.sample(&self.para, &matches[0]),
            old: self.para.replaced(&[], rules),
            new,
            edits,
        }))
    }
}

#[derive(Clone)]
struct Change {
    times: u64,
    sample: ReplaceSample,
    old: String,
    new: String,
    edits: Edits,
}

struct Shared {
    changes: HashMap<usize, Change>,
    /// Place of each changed `si`.
    places: HashMap<usize, Range<usize>>,
    len: usize,
    end: usize,
    unique: Option<Range<usize>>,
}

fn shared(src: &str, rules: &Rules, ctx: &JobCtx) -> Result<Shared> {
    let mut s = Shared { changes: HashMap::new(), places: HashMap::new(), len: 0, end: src.len(), unique: None };
    let mut rich = Rich::new();
    walk(src, |ns, name, ev, at| {
        match (ns, name, &ev) {
            (Ns::Sheet, "sst", Ev::Open(tag)) => s.unique = tag.attr_at("uniqueCount").map(|a| a.1),
            (Ns::Sheet, "sst", Ev::Close { .. }) => s.end = at.start,
            (Ns::Sheet, "si", Ev::Open(_)) => rich = Rich::new(),
            (Ns::Sheet, "si", Ev::Close { from }) => {
                if s.len.is_multiple_of(4096) {
                    ctx.check()?;
                }
                if let Some(c) = std::mem::replace(&mut rich, Rich::new()).change(rules)? {
                    s.changes.insert(s.len, c);
                    s.places.insert(s.len, *from..at.end);
                }
                s.len += 1;
            }
            _ => rich.feed(ns, name, &ev, at),
        }
        Ok(())
    })?;
    Ok(s)
}

struct Column {
    name: String,
    at: Range<usize>,
    /// Text of the totals row, which repeats the one of its cell.
    label: Option<Range<usize>>,
}

struct Table {
    part: String,
    src: String,
    edits: Edits,
    columns: Vec<Column>,
    /// Rows of the sheet, 1-based.
    header: Option<u32>,
    totals: Option<u32>,
    first_column: u32,
    /// Fed by a query, whose fields have the same names.
    external: bool,
}

fn table(part: String, src: String) -> Result<Table> {
    let mut t = Table {
        part,
        src: String::new(),
        edits: Edits::default(),
        columns: Vec::new(),
        header: None,
        totals: None,
        first_column: 1,
        external: false,
    };
    walk(&src, |ns, name, ev, _| {
        let Ev::Open(tag) = ev else { return Ok(()) };
        match (ns, name) {
            (Ns::Sheet, "table") => {
                let area = tag.attr("ref").unwrap_or_default();
                let (from, to) = area.split_once(':').unwrap_or((&area, &area));
                let (Some((row, col)), Some((last, _))) = (cell_ref(from), cell_ref(to)) else { return Ok(()) };
                let count = |name, default| tag.attr(name).and_then(|v| v.parse().ok()).unwrap_or(default);
                t.header = (count("headerRowCount", 1u32) > 0).then_some(row);
                t.totals = (count("totalsRowCount", 0) > 0).then_some(last);
                t.first_column = col;
                t.external = tag.attr("tableType").is_some_and(|k| k != "worksheet");
            }
            (Ns::Sheet, "tableColumn") => {
                if let Some((name, at)) = tag.attr_at("name") {
                    t.columns.push(Column { name, at, label: tag.attr_at("totalsRowLabel").map(|a| a.1) });
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    t.src = src;
    Ok(t)
}

/// "B3" as (3, 2).
fn cell_ref(s: &str) -> Option<(u32, u32)> {
    let s = s.replace('$', "");
    let cut = s.find(|c: char| c.is_ascii_digit())?;
    let mut col = 0u32;
    for b in s[..cut].bytes() {
        if !b.is_ascii_alphabetic() || col > 20_000 {
            return None;
        }
        col = col * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1;
    }
    Some((s[cut..].parse().ok()?, col))
}

enum Source {
    /// Index of the shared string and place of that number.
    Shared(usize, Range<usize>),
    Inline(Box<Change>),
}

/// A changed cell that names a column of a table.
struct Header {
    sheet: usize,
    table: usize,
    column: usize,
    source: Source,
    ok: bool,
}

struct Sheet {
    part: String,
    src: String,
    edits: Edits,
}

struct Found {
    sheets: Vec<Sheet>,
    headers: Vec<Header>,
    tables: Vec<Table>,
    /// How many cells use each changed shared string.
    uses: HashMap<usize, u64>,
    inline: Vec<(u64, ReplaceSample)>,
    formulas: bool,
}

fn sheet(
    f: &mut Found,
    part: String,
    src: String,
    tables: Range<usize>,
    shared: &Shared,
    rules: &Rules,
    ctx: &JobCtx,
) -> Result<()> {
    let mut special = HashMap::new();
    for t in tables {
        let table = &f.tables[t];
        for (c, column) in table.columns.iter().enumerate() {
            let col = table.first_column.saturating_add(c as u32);
            if let Some(row) = table.header {
                special.insert((row, col), (t, c, true));
            }
            if let (Some(row), Some(_)) = (table.totals, &column.label) {
                special.insert((row, col), (t, c, false));
            }
        }
    }
    let index = f.sheets.len();
    let (mut row, mut col) = (0u32, 0u32);
    let mut kind = String::new();
    let mut value: Option<(String, Range<usize>)> = None;
    let mut rich: Option<Rich> = None;
    let mut in_value = false;
    let mut header: Option<Para> = None;
    let mut edits = Edits::default();
    walk(&src, |ns, name, ev, at| {
        if name.is_empty() {
            if let Some(r) = &mut rich {
                r.feed(ns, name, &ev, at);
            } else if let Some(p) = &mut header {
                p.feed(&ev, at);
            } else if let (true, Ev::Text(t)) = (in_value, ev) {
                value = Some((t.to_string(), at));
            }
            return Ok(());
        }
        if ns != Ns::Sheet {
            return Ok(());
        }
        match (name, &ev) {
            ("row", Ev::Open(tag)) => {
                row = tag.attr("r").and_then(|r| r.parse().ok()).unwrap_or(row.saturating_add(1));
                col = 0;
                if row % 1024 == 0 {
                    ctx.check()?;
                }
            }
            ("c", Ev::Open(tag)) => {
                col = tag.attr("r").and_then(|r| cell_ref(&r)).map_or(col.saturating_add(1), |r| r.1);
                kind = tag.attr("t").unwrap_or_default();
                value = None;
            }
            ("f", Ev::Open(_)) => f.formulas = true,
            ("v", Ev::Open(_)) => in_value = true,
            ("v", Ev::Close { .. }) => in_value = false,
            ("is", Ev::Open(_)) => rich = Some(Rich::new()),
            ("c", Ev::Close { .. }) => {
                let source = match (kind.as_str(), value.take(), rich.take()) {
                    ("s", Some((v, at)), _) => {
                        let Some(i) = v.trim().parse().ok().filter(|i| shared.changes.contains_key(i)) else {
                            return Ok(());
                        };
                        Source::Shared(i, at)
                    }
                    ("inlineStr", _, Some(r)) => match r.change(rules)? {
                        Some(c) => Source::Inline(Box::new(c)),
                        None => return Ok(()),
                    },
                    _ => return Ok(()),
                };
                let change = match &source {
                    Source::Shared(i, _) => &shared.changes[i],
                    Source::Inline(c) => c,
                };
                if let Some(&(table, column, is_header)) = special.get(&(row, col)) {
                    if is_header {
                        f.headers.push(Header { sheet: index, table, column, source, ok: true });
                        return Ok(());
                    }
                    let t = &mut f.tables[table];
                    if let Some(at) = &t.columns[column].label {
                        t.edits.put(at.clone(), attribute(&change.new));
                    }
                }
                match source {
                    Source::Shared(i, _) => *f.uses.entry(i).or_default() += 1,
                    Source::Inline(c) => {
                        f.inline.push((c.times, c.sample));
                        edits.add(&c.edits);
                    }
                }
            }
            ("oddHeader" | "oddFooter" | "evenHeader" | "evenFooter" | "firstHeader" | "firstFooter", Ev::Open(_)) => {
                header = Some(Para::default());
            }
            (
                "oddHeader" | "oddFooter" | "evenHeader" | "evenFooter" | "firstHeader" | "firstFooter",
                Ev::Close { .. },
            ) => {
                if let Some(p) = header.take() {
                    header_text(p, rules, &mut edits, &mut f.inline);
                }
            }
            _ => {
                if let Some(r) = &mut rich {
                    r.feed(ns, name, &ev, at);
                }
            }
        }
        Ok(())
    })?;
    f.sheets.push(Sheet { part, src, edits });
    Ok(())
}

fn attribute(text: &str) -> String {
    cell_text(text).replace('\n', "_x000a_").replace('\t', "_x0009_")
}

/// "&L&"Arial,Bold"&12Text &P": the codes stop matches and "&&" is a plain "&".
fn header_text(mut p: Para, rules: &Rules, edits: &mut Edits, found: &mut Vec<(u64, ReplaceSample)>) {
    let raw = std::mem::take(&mut p.units);
    p.hosts.push(Host::default());
    let length: usize = raw.iter().map(|u| u.ch.len_utf16()).sum();
    let digit = |i: usize| raw.get(i).is_some_and(|u| u.ch.is_ascii_digit());
    let mut sizes = HashSet::new();
    let mut i = 0;
    while i < raw.len() {
        let mut unit = raw[i];
        let mut next = i + 1;
        if unit.ch == '&' && next < raw.len() {
            match raw[next].ch {
                '&' => {
                    unit.end = raw[next].end;
                    next += 1;
                }
                code => {
                    unit.ch = STOP;
                    next += 1;
                    if code == '"' {
                        next += raw[next..].iter().position(|u| u.ch == '"').map_or(0, |n| n + 1);
                    } else if code == 'K' {
                        next = (next + 6).min(raw.len());
                    } else if code.is_ascii_digit() {
                        while digit(next) {
                            next += 1;
                        }
                        sizes.insert(p.units.len());
                    }
                }
            }
        }
        p.units.push(unit);
        i = next;
    }
    let units = |c: char| if c == '&' { 2 } else { c.len_utf16() };
    let mut left = length;
    for m in rules.find(&p) {
        let gone: usize = p.units[m.from..m.to].iter().map(|u| units(u.ch)).sum();
        let new = rules.replacement(&m);
        let added: usize = new.chars().map(units).sum();
        // Excel takes a longer one for damage.
        if left - gone + added + 1 > MAX_HEADER {
            continue;
        }
        left = left - gone + added;
        let one: [Match; 1] = [m];
        // After a font size a digit would become part of it.
        let follows = new.chars().next().or_else(|| p.units.get(m.to).map(|u| u.ch));
        if m.from > 0 && sizes.contains(&(m.from - 1)) && follows.is_some_and(|c| c.is_ascii_digit()) {
            let at = p.units[m.from].start as usize;
            edits.put(at..at, " ");
            left += 1;
        }
        p.replace(&one, rules, Style::SheetHeader, edits);
        found.push((1, rules.sample(&p, &m)));
    }
}

/// Whether other parts name the columns `names`: formulas such as Table1[Price], pivot tables,
/// slicers and queries. Renaming one of those would need changes in formulas.
fn mentioned(pkg: &mut Package, names: &HashSet<String>, ctx: &JobCtx) -> Result<HashSet<String>> {
    let simple = |s: &str| s.replace(['\n', '\r'], "").to_lowercase();
    let wanted: Vec<(String, String, String)> = names
        .iter()
        .map(|n| {
            let mut quoted = String::from("[");
            for c in simple(n).chars() {
                if "[]#'@".contains(c) {
                    quoted.push('\'');
                }
                quoted.push(c);
            }
            quoted.push(']');
            (n.clone(), simple(n), quoted)
        })
        .collect();
    let mut out = HashSet::new();
    let parts: Vec<String> = pkg
        .parts
        .iter()
        .filter(|p| p.kind.ends_with("xml") && !p.kind.ends_with("relationships+xml"))
        .filter(|p| !["sharedStrings+xml", "styles+xml", "theme+xml"].iter().any(|k| p.kind.ends_with(k)))
        .map(|p| p.name.clone())
        .collect();
    for part in parts {
        ctx.check()?;
        let Some(src) = pkg.text(&part)? else { continue };
        let mut formula: Option<String> = None;
        let mut look = |text: &str, whole: bool| {
            let text = simple(text);
            for (name, plain, quoted) in &wanted {
                if if whole { text == *plain } else { text.contains(quoted.as_str()) } {
                    out.insert(name.clone());
                }
            }
        };
        let read = walk(&src, |_, name, ev, _| {
            let is_formula = matches!(
                name,
                "f" | "formula"
                    | "formula1"
                    | "formula2"
                    | "definedName"
                    | "calculatedColumnFormula"
                    | "totalsRowFormula"
            );
            match ev {
                Ev::Open(_) if is_formula => formula = Some(String::new()),
                Ev::Close { .. } if is_formula => {
                    if let Some(f) = formula.take().filter(|f| f.contains('[')) {
                        look(&f, false);
                    }
                }
                Ev::Open(tag) => {
                    let names = match name {
                        "cacheField" | "queryTableField" => tag.attr("name"),
                        "slicerCacheDefinition" => tag.attr("sourceName"),
                        _ => None,
                    };
                    if let Some(n) = names {
                        look(&n, true);
                    }
                }
                Ev::Text(t) | Ev::CData(t) => {
                    if let Some(f) = &mut formula {
                        f.push_str(t);
                    }
                }
                Ev::Ref(c) => {
                    if let Some(f) = &mut formula {
                        f.push(c);
                    }
                }
                _ => {}
            }
            Ok(())
        });
        // Parts such as old drawings are not always proper XML, and hold no formulas.
        if !part.to_lowercase().ends_with(".vml") {
            read?;
        }
    }
    Ok(out)
}

/// Decides which headers can change: the column keeps a valid name of its own, and nothing uses the old one.
fn settle(pkg: &mut Package, f: &mut Found, shared: &Shared, ctx: &JobCtx) -> Result<()> {
    if f.headers.is_empty() {
        return Ok(());
    }
    let old: HashSet<String> = f.headers.iter().map(|h| h.change(shared).old.clone()).collect();
    let used = mentioned(pkg, &old, ctx)?;
    let taken = |s: &str| s.to_lowercase();
    for h in &mut f.headers {
        let new = &h.change(shared).new;
        let bad = new.trim().is_empty() || new.encode_utf16().count() > MAX_HEADER || new.contains('\t');
        h.ok = !bad && !f.tables[h.table].external && !used.contains(&h.change(shared).old);
    }
    loop {
        let mut names: HashMap<(usize, String), u32> = HashMap::new();
        for (t, table) in f.tables.iter().enumerate() {
            for (c, column) in table.columns.iter().enumerate() {
                let changed = f.headers.iter().find(|h| h.ok && h.table == t && h.column == c);
                let name = changed.map_or(taken(&column.name), |h| taken(&attribute(&h.change(shared).new)));
                *names.entry((t, name)).or_default() += 1;
            }
        }
        let mut again = false;
        for h in f.headers.iter_mut().filter(|h| h.ok) {
            let name = taken(&attribute(&h.change(shared).new));
            if names.get(&(h.table, name)).is_some_and(|n| *n > 1) {
                h.ok = false;
                again = true;
            }
        }
        if !again {
            return Ok(());
        }
    }
}

impl Header {
    fn change<'a>(&'a self, shared: &'a Shared) -> &'a Change {
        match &self.source {
            Source::Shared(i, _) => &shared.changes[i],
            Source::Inline(c) => c,
        }
    }
}

pub fn apply(pkg: &mut Package, rules: &Rules, tally: &mut Tally, ctx: &JobCtx) -> Result<()> {
    let strings = pkg.of_kind(&["spreadsheetml.sharedStrings+xml"]).into_iter().next();
    let src = match &strings {
        Some(name) => pkg.text(name)?.unwrap_or_default(),
        None => String::new(),
    };
    let shared = if src.is_empty() {
        Shared { changes: HashMap::new(), places: HashMap::new(), len: 0, end: 0, unique: None }
    } else {
        shared(&src, rules, ctx)?
    };
    let mut f = Found {
        sheets: Vec::new(),
        headers: Vec::new(),
        tables: Vec::new(),
        uses: HashMap::new(),
        inline: Vec::new(),
        formulas: false,
    };
    let parts = pkg.of_kind(&["spreadsheetml.worksheet+xml", "spreadsheetml.chartsheet+xml"]);
    for (i, part) in parts.iter().enumerate() {
        ctx.check()?;
        ctx.progress(i as f32 / parts.len() as f32 * 0.8, "converting");
        let first = f.tables.len();
        for r in pkg.rels(part)?.into_iter().filter(|r| r.kind.ends_with("/table")) {
            if let Some(src) = pkg.text(&r.target)? {
                f.tables.push(table(r.target, src)?);
            }
        }
        let Some(src) = pkg.text(part)? else { continue };
        let tables = first..f.tables.len();
        sheet(&mut f, part.clone(), src, tables, &shared, rules, ctx)?;
    }
    settle(pkg, &mut f, &shared, ctx)?;

    // Headers first: whether a shared string can change in place depends on all its cells.
    let mut edits = Edits::default();
    let mut copies = String::new();
    let mut len = shared.len;
    for h in f.headers.iter().filter(|h| h.ok) {
        let change = h.change(&shared);
        let t = &mut f.tables[h.table];
        t.edits.put(t.columns[h.column].at.clone(), attribute(&change.new));
        match &h.source {
            Source::Shared(i, _) => *f.uses.entry(*i).or_default() += 1,
            Source::Inline(c) => {
                f.inline.push((c.times, c.sample.clone()));
                f.sheets[h.sheet].edits.add(&c.edits);
            }
        }
    }
    let mut moved: HashMap<usize, usize> = HashMap::new();
    for h in f.headers.iter().filter(|h| !h.ok) {
        if let Source::Shared(i, at) = &h.source
            && f.uses.contains_key(i)
        {
            let to = *moved.entry(*i).or_insert_with(|| {
                copies.push_str(&src[shared.places[i].clone()]);
                len += 1;
                len - 1
            });
            f.sheets[h.sheet].edits.put(at.clone(), to.to_string());
        }
    }
    let mut used: Vec<_> = f.uses.iter().collect();
    used.sort();
    for (i, uses) in used {
        let c = &shared.changes[i];
        edits.add(&c.edits);
        tally.add_sample(c.times * uses, false, || c.sample.clone());
    }
    if !copies.is_empty() {
        edits.put(shared.end..shared.end, copies);
        if let Some(at) = shared.unique {
            edits.put(at, len.to_string());
        }
    }
    for (times, sample) in f.inline {
        tally.add_sample(times, false, || sample);
    }
    if let Some(name) = &strings {
        pkg.edit(name, &src, edits);
    }
    for t in f.tables {
        pkg.edit(&t.part, &t.src, t.edits);
    }
    for s in f.sheets {
        pkg.edit(&s.part, &s.src, s.edits);
    }
    for part in pkg.of_kind(&["spreadsheetml.comments+xml"]) {
        let Some(src) = pkg.text(&part)? else { continue };
        let edits = comments(&src, rules, tally)?;
        pkg.edit(&part, &src, edits);
    }
    for part in pkg.of_kind(&["ms-excel.threadedcomments+xml"]) {
        let Some(src) = pkg.text(&part)? else { continue };
        let edits = threads(&src, rules, tally)?;
        pkg.edit(&part, &src, edits);
    }
    for part in pkg.of_kind(&["officedocument.drawing+xml"]) {
        let Some(src) = pkg.text(&part)? else { continue };
        let edits = drawing::apply(&src, Scope::All, rules, tally)?;
        pkg.edit(&part, &src, edits);
    }
    if f.formulas {
        recalculate(pkg)?;
    }
    Ok(())
}

fn comments(src: &str, rules: &Rules, tally: &mut Tally) -> Result<Edits> {
    let mut edits = Edits::default();
    let mut authors: Vec<String> = Vec::new();
    let mut in_author = false;
    let mut shadow = false;
    let mut rich: Option<Rich> = None;
    walk(src, |ns, name, ev, at| {
        match (name, &ev) {
            ("author", Ev::Open(_)) => {
                authors.push(String::new());
                in_author = true;
            }
            ("author", Ev::Close { .. }) => in_author = false,
            ("", Ev::Text(t)) if in_author => {
                if let Some(a) = authors.last_mut() {
                    a.push_str(t);
                }
            }
            ("comment", Ev::Open(tag)) => {
                // Old programs see threaded comments through a copy signed "tc={id}".
                let author = tag.attr("authorId").and_then(|i| i.parse::<usize>().ok()).and_then(|i| authors.get(i));
                shadow = author.is_some_and(|a| a.starts_with("tc="));
            }
            ("text", Ev::Open(_)) => {
                let mut r = Rich::new();
                r.para.shadow = shadow;
                rich = Some(r);
            }
            ("text", Ev::Close { .. }) => {
                if let Some(c) = rich.take().map(|r| r.change(rules)).transpose()?.flatten() {
                    edits.add(&c.edits);
                    tally.add_sample(c.times, shadow, || c.sample);
                }
            }
            _ => {
                if let Some(r) = &mut rich {
                    r.feed(ns, name, &ev, at);
                }
            }
        }
        Ok(())
    })?;
    Ok(edits)
}

fn threads(src: &str, rules: &Rules, tally: &mut Tally) -> Result<Edits> {
    let mut edits = Edits::default();
    let mut para: Option<Para> = None;
    let mut mentions = false;
    walk(src, |ns, name, ev, at| {
        match (ns, name, &ev) {
            (Ns::Threaded, "threadedComment", Ev::Open(_)) => (para, mentions) = (None, false),
            (Ns::Threaded, "text", Ev::Open(_)) => {
                para = Some(Para { hosts: vec![Host::default()], ..Default::default() });
            }
            // They point at positions of the text.
            (Ns::Threaded, "mention", Ev::Open(_)) => mentions = true,
            (Ns::Threaded, "threadedComment", Ev::Close { .. }) => {
                if let Some(p) = para.take().filter(|_| !mentions) {
                    let matches = rules.find(&p);
                    tally.add(&p, &matches, rules);
                    p.replace(&matches, rules, Style::Sheet, &mut edits);
                }
            }
            (_, "", ev) => {
                if let Some(p) = para.as_mut().filter(|_| !mentions) {
                    p.feed(ev, at);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(edits)
}

/// Formulas may show the old text, so Excel must work them out again when opening.
fn recalculate(pkg: &mut Package) -> Result<()> {
    let main = pkg.main.clone();
    let Some(src) = pkg.text(&main)? else { return Ok(()) };
    let mut edits = Edits::default();
    let mut found = false;
    let mut after = None;
    walk(&src, |ns, name, ev, at| {
        match (ns, name, ev) {
            (Ns::Sheet, "calcPr", Ev::Open(tag)) => {
                found = true;
                match tag.attr_at("fullCalcOnLoad") {
                    Some((_, place)) => edits.put(place, "1"),
                    None => {
                        let start = at.start + 1 + tag.prefix().len() + "calcPr".len();
                        edits.put(start..start, " fullCalcOnLoad=\"1\"");
                    }
                }
            }
            (Ns::Sheet, "sheets" | "functionGroups" | "externalReferences" | "definedNames", Ev::Close { from }) => {
                let prefix = src[from + 1..].split_once(name).map(|x| x.0.to_string()).unwrap_or_default();
                after = Some((at.end, prefix));
            }
            _ => {}
        }
        Ok(())
    })?;
    if !found {
        let (at, prefix) = after.ok_or_else(|| invalid("the workbook has no sheets"))?;
        edits.put(at..at, format!("<{}calcPr fullCalcOnLoad=\"1\"/>", esc(&prefix)));
    }
    pkg.edit(&main, &src, edits);
    Ok(())
}
