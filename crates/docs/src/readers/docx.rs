use crate::model::*;
use crate::util::{Package, parse_xml, resolve_href};
use byfiles_core::Result;
use roxmltree::Node;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

const MAX_DEPTH: usize = 60;

pub fn read(path: &Path) -> Result<Doc> {
    let mut zip = Package::open(path)?;
    let main = main_part(&mut zip)?;
    let rels_path = match main.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{main}.rels"),
    };
    let rels = zip.read_text(&rels_path)?.map(|t| relations(&t)).transpose()?.unwrap_or_default();
    let part = |kind: &str| rels.values().find(|r| r.kind.ends_with(kind)).and_then(|r| resolve_href(&main, &r.target));
    let styles = match part("/styles") {
        Some(p) => zip.read_text(&p)?.map(|t| read_styles(&t)).transpose()?.unwrap_or_default(),
        None => HashMap::new(),
    };
    let numbering = match part("/numbering") {
        Some(p) => zip.read_text(&p)?.map(|t| read_numbering(&t)).transpose()?.unwrap_or_default(),
        None => HashMap::new(),
    };
    let notes = match part("/footnotes") {
        Some(p) => zip.read_text(&p)?,
        None => None,
    };
    let core = zip.read_text("docProps/core.xml")?;
    let text = zip.require_text(&main)?;
    let xml = parse_xml(&text)?;
    let mut r = Reader {
        zip: &mut zip,
        main: &main,
        rels: &rels,
        styles: &styles,
        numbering: &numbering,
        images: HashMap::new(),
        notes: Vec::new(),
    };
    let mut blocks = Vec::new();
    if let Some(body) = xml.root_element().children().find(|n| name(n) == "body") {
        blocks = r.blocks(body, 0);
    }
    let used = std::mem::take(&mut r.notes);
    if !used.is_empty()
        && let Some(notes) = notes
    {
        let xml = parse_xml(&notes)?;
        blocks.push(Block::Rule);
        for (i, id) in used.iter().enumerate() {
            let found = xml.descendants().find(|n| name(n) == "footnote" && attr(n, "id") == Some(id));
            let mut inner = found.map(|n| r.blocks(n, 0)).unwrap_or_default();
            if let Some(Block::Para { runs, .. }) = inner.first_mut() {
                runs.insert(0, Run::plain(format!("[{}] ", i + 1)));
            }
            blocks.extend(inner);
        }
    }
    let mut doc = Doc { blocks, ..Default::default() };
    if let Some(core) = core
        && let Ok(xml) = parse_xml(&core)
    {
        let get = |n: &str| {
            let t = xml.descendants().find(|x| name(x) == n)?.text()?.trim();
            (!t.is_empty()).then(|| t.to_string())
        };
        doc.title = get("title");
        doc.author = get("creator");
    }
    Ok(doc)
}

/// Local names only: strict and transitional documents use different namespaces.
fn name<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn attr<'a>(n: &Node<'a, '_>, local: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == local).map(|a| a.value())
}

fn child<'a, 'i>(n: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| name(c) == local)
}

fn on(props: Option<Node>, local: &str) -> Option<bool> {
    let n = child(props?, local)?;
    Some(!matches!(attr(&n, "val"), Some("0" | "false" | "off" | "none")))
}

fn main_part(zip: &mut Package<File>) -> Result<String> {
    let rels = zip.read_text("_rels/.rels")?.map(|t| relations(&t)).transpose()?.unwrap_or_default();
    let found = rels.values().find(|r| r.kind.ends_with("/officeDocument"));
    Ok(found.and_then(|r| resolve_href("", &r.target)).unwrap_or_else(|| "word/document.xml".into()))
}

struct Relation {
    kind: String,
    target: String,
    external: bool,
}

fn relations(text: &str) -> Result<HashMap<String, Relation>> {
    Ok(parse_xml(text)?
        .descendants()
        .filter(|n| name(n) == "Relationship")
        .filter_map(|n| {
            Some((
                attr(&n, "Id")?.to_string(),
                Relation {
                    kind: attr(&n, "Type")?.into(),
                    target: attr(&n, "Target")?.into(),
                    external: attr(&n, "TargetMode") == Some("External"),
                },
            ))
        })
        .collect())
}

#[derive(Debug, Clone, Default)]
struct StyleInfo {
    level: Option<u8>,
    bold: Option<bool>,
    italic: Option<bool>,
    list: Option<(String, u32)>,
    code: bool,
    quote: bool,
}

fn read_styles(text: &str) -> Result<HashMap<String, StyleInfo>> {
    let xml = parse_xml(text)?;
    let mut raw: HashMap<String, (StyleInfo, Option<String>)> = HashMap::new();
    for s in xml.descendants().filter(|n| name(n) == "style") {
        let Some(id) = attr(&s, "styleId") else { continue };
        let title = child(s, "name").and_then(|n| attr(&n, "val")).unwrap_or("").to_lowercase();
        let (ppr, rpr) = (child(s, "pPr"), child(s, "rPr"));
        let outline = ppr.and_then(|p| child(p, "outlineLvl")).and_then(|n| attr(&n, "val")?.parse::<u8>().ok());
        let named = title.strip_prefix("heading ").and_then(|n| n.parse::<u8>().ok());
        let level = named.or(outline.filter(|l| *l < 9).map(|l| l + 1)).or((title == "title").then_some(1));
        let info = StyleInfo {
            level: level.map(|l| l.min(6)),
            bold: on(rpr, "b"),
            italic: on(rpr, "i"),
            list: ppr.and_then(num_of),
            code: ["source code", "html preformatted", "code"].contains(&title.as_str()),
            quote: ["quote", "intense quote"].contains(&title.as_str()),
        };
        let base = child(s, "basedOn").and_then(|n| attr(&n, "val")).map(str::to_owned);
        raw.insert(id.to_string(), (info, base));
    }
    let mut out = HashMap::new();
    for id in raw.keys() {
        let mut info = raw[id].0.clone();
        let mut base = raw[id].1.clone();
        // Bounded, since a broken file may chain styles in a circle.
        for _ in 0..12 {
            let Some((b, next)) = base.as_ref().and_then(|b| raw.get(b)) else { break };
            info.level = info.level.or(b.level);
            info.bold = info.bold.or(b.bold);
            info.italic = info.italic.or(b.italic);
            info.list = info.list.or(b.list.clone());
            info.code |= b.code;
            base = next.clone();
        }
        out.insert(id.clone(), info);
    }
    Ok(out)
}

fn num_of(ppr: Node) -> Option<(String, u32)> {
    let n = child(ppr, "numPr")?;
    let id = attr(&child(n, "numId")?, "val")?.to_string();
    let level = child(n, "ilvl").and_then(|l| attr(&l, "val")?.parse().ok()).unwrap_or(0);
    Some((id, level))
}

/// (numId, level) -> (ordered, first number)
type Numbering = HashMap<(String, u32), (bool, u32)>;

fn read_numbering(text: &str) -> Result<Numbering> {
    let xml = parse_xml(text)?;
    let mut out = HashMap::new();
    let level_of = |l: &Node| attr(l, "ilvl").and_then(|v| v.parse::<u32>().ok());
    for num in xml.descendants().filter(|n| name(n) == "num") {
        let (Some(id), Some(abs)) = (attr(&num, "numId"), child(num, "abstractNumId").and_then(|a| attr(&a, "val")))
        else {
            continue;
        };
        let def = xml.descendants().find(|n| name(n) == "abstractNum" && attr(n, "abstractNumId") == Some(abs));
        for l in def.iter().flat_map(|d| d.children()).filter(|n| name(n) == "lvl") {
            let Some(at) = level_of(&l) else { continue };
            let fmt = child(l, "numFmt").and_then(|f| attr(&f, "val")).unwrap_or("decimal");
            let start = child(l, "start").and_then(|s| attr(&s, "val")?.parse().ok()).unwrap_or(1);
            out.insert((id.to_string(), at), (!matches!(fmt, "bullet" | "none"), start));
        }
        for o in num.children().filter(|n| name(n) == "lvlOverride") {
            let start = child(o, "startOverride").and_then(|s| attr(&s, "val")?.parse().ok());
            if let (Some(at), Some(start)) = (level_of(&o), start)
                && let Some(e) = out.get_mut(&(id.to_string(), at))
            {
                e.1 = start;
            }
        }
    }
    Ok(out)
}

/// Content and kind.
type Picture = (Arc<Vec<u8>>, &'static str);

struct Reader<'a> {
    zip: &'a mut Package<File>,
    main: &'a str,
    rels: &'a HashMap<String, Relation>,
    styles: &'a HashMap<String, StyleInfo>,
    numbering: &'a Numbering,
    images: HashMap<String, Option<Picture>>,
    /// Ids of the footnotes met, in order.
    notes: Vec<String>,
}

/// What a paragraph gathers on its way.
#[derive(Default)]
struct Para {
    runs: Vec<Run>,
    /// Pictures and text boxes, placed after the text before them.
    split: Vec<(Vec<Run>, Vec<Block>)>,
    page_break: bool,
}

/// A list paragraph before nesting.
struct Item {
    level: u32,
    id: String,
    ordered: bool,
    start: u32,
    blocks: Vec<Block>,
}

impl Reader<'_> {
    fn blocks(&mut self, node: Node, depth: usize) -> Vec<Block> {
        let mut out = Vec::new();
        let mut list: Vec<Item> = Vec::new();
        self.walk(node, depth, &mut out, &mut list);
        end_list(&mut list, &mut out);
        out
    }

    fn walk(&mut self, node: Node, depth: usize, out: &mut Vec<Block>, list: &mut Vec<Item>) {
        if depth > MAX_DEPTH {
            return;
        }
        for n in node.children().filter(Node::is_element) {
            match name(&n) {
                "p" => self.paragraph(n, depth, out, list),
                "tbl" => {
                    end_list(list, out);
                    let t = self.table(n, depth);
                    out.push(Block::Table(t));
                }
                "sdt" => {
                    if let Some(c) = child(n, "sdtContent") {
                        self.walk(c, depth + 1, out, list);
                    }
                }
                "customXml" | "ins" | "moveTo" | "smartTag" => self.walk(n, depth + 1, out, list),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, p: Node, depth: usize, out: &mut Vec<Block>, list: &mut Vec<Item>) {
        let ppr = child(p, "pPr");
        let style = ppr.and_then(|n| child(n, "pStyle")).and_then(|n| attr(&n, "val")).and_then(|s| self.styles.get(s));
        let style = style.cloned().unwrap_or_default();
        let direct = ppr.and_then(|n| child(n, "outlineLvl")).and_then(|n| attr(&n, "val")?.parse::<u8>().ok());
        let level = style.level.or(direct.filter(|l| *l < 9).map(|l| (l + 1).min(6)));
        let base = Style {
            bold: level.is_none() && style.bold == Some(true),
            italic: level.is_none() && style.italic == Some(true),
            ..Default::default()
        };
        let mut para = Para::default();
        self.inline(p, &base, None, &mut para, depth);
        let align = match ppr.and_then(|n| child(n, "jc")).and_then(|n| attr(&n, "val")) {
            Some("center") => Align::Center,
            Some("right" | "end") => Align::End,
            Some("both" | "distribute") => Align::Justify,
            _ => Align::Start,
        };
        let break_before = on(ppr, "pageBreakBefore") == Some(true);
        let mut made = Vec::new();
        let wrap = |mut runs: Vec<Run>| -> Option<Block> {
            if style.code {
                return Some(Block::Code(runs_text(&runs)));
            }
            trim_runs(&mut runs);
            if runs.is_empty() {
                return None;
            }
            Some(match level {
                Some(level) => {
                    runs.iter_mut().for_each(|r| r.style.bold = false);
                    Block::Heading { level, runs }
                }
                None => Block::Para { runs, align },
            })
        };
        for (runs, extra) in para.split {
            made.extend(wrap(runs));
            made.extend(extra);
        }
        made.extend(wrap(para.runs));
        if style.quote && !made.is_empty() {
            made = vec![Block::Quote(made)];
        }
        let num = ppr.and_then(num_of).or(style.list).filter(|n| n.0 != "0" && level.is_none());
        if let Some((id, lvl)) = num.filter(|_| !made.is_empty()) {
            let (ordered, start) = self.numbering.get(&(id.clone(), lvl)).copied().unwrap_or((false, 1));
            list.push(Item { level: lvl.min(8), id, ordered, start, blocks: made });
            return;
        }
        if made.is_empty() && !break_before && !para.page_break {
            return;
        }
        end_list(list, out);
        if break_before && !out.is_empty() {
            out.push(Block::PageBreak);
        }
        // Consecutive lines of code form one block.
        if let ([Block::Code(new)], Some(Block::Code(last))) = (made.as_slice(), out.last_mut()) {
            last.push('\n');
            last.push_str(new);
        } else {
            out.extend(made);
        }
        if para.page_break {
            out.push(Block::PageBreak);
        }
    }

    fn inline(&mut self, node: Node, base: &Style, link: Option<&str>, out: &mut Para, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for n in node.children().filter(Node::is_element) {
            match name(&n) {
                "r" => self.run(n, base, link, out, depth),
                "hyperlink" => {
                    let target = attr(&n, "id").and_then(|id| self.rels.get(id)).filter(|r| r.external);
                    let target = target.and_then(|r| safe_link(&r.target));
                    self.inline(n, base, target.as_deref().or(link), out, depth + 1);
                }
                "ins" | "moveTo" | "smartTag" | "fldSimple" | "customXml" | "dir" | "bdo" => {
                    self.inline(n, base, link, out, depth + 1);
                }
                "sdt" => {
                    if let Some(c) = child(n, "sdtContent") {
                        self.inline(c, base, link, out, depth + 1);
                    }
                }
                "oMath" | "oMathPara" => {
                    let text: String = n.descendants().filter(|x| name(x) == "t").filter_map(|x| x.text()).collect();
                    push_run(&mut out.runs, Run { text, style: base.clone(), link: None });
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, r: Node, base: &Style, link: Option<&str>, out: &mut Para, depth: usize) {
        let rpr = child(r, "rPr");
        if on(rpr, "vanish") == Some(true) {
            return;
        }
        let mut s = base.clone();
        if let Some(cs) =
            rpr.and_then(|p| child(p, "rStyle")).and_then(|n| attr(&n, "val")).and_then(|i| self.styles.get(i))
        {
            s.bold = cs.bold.unwrap_or(s.bold);
            s.italic = cs.italic.unwrap_or(s.italic);
        }
        s.bold = on(rpr, "b").unwrap_or(s.bold);
        s.italic = on(rpr, "i").unwrap_or(s.italic);
        s.strike = on(rpr, "strike") == Some(true);
        s.underline = on(rpr, "u") == Some(true) && link.is_none();
        let val = |n: &str| rpr.and_then(|p| child(p, n)).and_then(|n| attr(&n, "val"));
        s.sup = val("vertAlign") == Some("superscript");
        s.sub = val("vertAlign") == Some("subscript");
        let font = rpr.and_then(|p| child(p, "rFonts")).and_then(|n| attr(&n, "ascii")).unwrap_or("");
        s.code = ["Consolas", "Courier New", "Cascadia Code"].contains(&font);
        self.run_content(r, &s, link, out, depth);
    }

    fn run_content(&mut self, r: Node, s: &Style, link: Option<&str>, out: &mut Para, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let mut push = |text: &str| {
            push_run(&mut out.runs, Run { text: text.into(), style: s.clone(), link: link.map(str::to_owned) })
        };
        for n in r.children().filter(Node::is_element) {
            match name(&n) {
                "t" => push(n.text().unwrap_or("")),
                "tab" => push("\t"),
                "noBreakHyphen" => push("-"),
                "sym" => push("•"),
                "br" | "cr" if attr(&n, "type") == Some("page") => out.page_break = true,
                "br" | "cr" => push("\n"),
                "footnoteReference" => {
                    if let Some(id) = attr(&n, "id") {
                        self.notes.push(id.to_string());
                        push(&format!("[{}]", self.notes.len()));
                    }
                }
                "drawing" | "pict" | "object" | "AlternateContent" => {
                    let extra = self.graphics(n, depth + 1);
                    if !extra.is_empty() {
                        let before = std::mem::take(&mut out.runs);
                        out.split.push((before, extra));
                        return self.rest_of_run(n, s, link, out, depth);
                    }
                }
                _ => {}
            }
        }
    }

    /// Continues after a picture in the middle of a run.
    fn rest_of_run(&mut self, after: Node, s: &Style, link: Option<&str>, out: &mut Para, depth: usize) {
        for n in after.next_siblings().skip(1).filter(Node::is_element) {
            match name(&n) {
                "t" => push_run(
                    &mut out.runs,
                    Run { text: n.text().unwrap_or("").into(), style: s.clone(), link: link.map(str::to_owned) },
                ),
                "drawing" | "pict" | "object" | "AlternateContent" => {
                    let extra = self.graphics(n, depth + 1);
                    let before = std::mem::take(&mut out.runs);
                    out.split.push((before, extra));
                }
                _ => {}
            }
        }
    }

    /// Pictures and text boxes inside a drawing.
    fn graphics(&mut self, n: Node, depth: usize) -> Vec<Block> {
        if depth > MAX_DEPTH {
            return Vec::new();
        }
        if name(&n) == "AlternateContent" {
            // Both branches hold the same content: the first that gives something wins.
            for branch in ["Choice", "Fallback"] {
                let found: Vec<Block> = n
                    .children()
                    .filter(|c| name(c) == branch)
                    .flat_map(|c| c.children().filter(Node::is_element).collect::<Vec<_>>())
                    .flat_map(|c| self.graphics(c, depth + 1))
                    .collect();
                if !found.is_empty() {
                    return found;
                }
            }
            return Vec::new();
        }
        if name(&n) == "txbxContent" {
            return self.blocks(n, depth + 1);
        }
        let mut out = Vec::new();
        let reference = match name(&n) {
            "blip" => attr(&n, "embed"),
            "imagedata" => attr(&n, "id"),
            _ => None,
        };
        if let Some((data, kind)) = reference.and_then(|id| self.picture(id)) {
            let frame = n.ancestors().find(|a| matches!(name(a), "inline" | "anchor"));
            let emu = |n: &Node, a: &str| attr(n, a).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 12700.0);
            let size = frame.and_then(|f| child(f, "extent")).and_then(|e| Some((emu(&e, "cx")?, emu(&e, "cy")?)));
            let alt = frame.and_then(|f| child(f, "docPr")).and_then(|d| attr(&d, "descr")).unwrap_or("");
            out.push(Block::Image(Image {
                data: Some(data),
                kind,
                url: None,
                alt: alt.into(),
                size: size.filter(|s| s.0 > 1.0 && s.1 > 1.0),
            }));
        }
        for c in n.children().filter(Node::is_element) {
            out.extend(self.graphics(c, depth + 1));
        }
        out
    }

    fn picture(&mut self, id: &str) -> Option<(Arc<Vec<u8>>, &'static str)> {
        if let Some(found) = self.images.get(id) {
            return found.clone();
        }
        // A linked picture lives outside the file and is never fetched.
        let target = self.rels.get(id).filter(|r| !r.external).and_then(|r| resolve_href(self.main, &r.target));
        let data = target.and_then(|t| self.zip.read(&t).ok().flatten());
        let found = data.and_then(|d| sniff_image(&d).map(|k| (Arc::new(d), k)));
        self.images.insert(id.to_string(), found.clone());
        found
    }

    fn table(&mut self, t: Node, depth: usize) -> Table {
        let mut table = Table::default();
        // Cell that each grid column belongs to, to follow vertical merges.
        let mut open: HashMap<u32, (usize, usize)> = HashMap::new();
        let mut rows = Vec::new();
        gather(t, "tr", &mut rows, 0);
        for tr in rows {
            let r = table.rows.len();
            let mut row = Vec::new();
            let mut col = child(tr, "trPr")
                .and_then(|p| child(p, "gridBefore"))
                .and_then(|g| attr(&g, "val")?.parse().ok())
                .unwrap_or(0u32);
            let mut cells = Vec::new();
            gather(tr, "tc", &mut cells, 0);
            for tc in cells {
                let pr = child(tc, "tcPr");
                let span = pr
                    .and_then(|p| child(p, "gridSpan"))
                    .and_then(|g| attr(&g, "val")?.parse().ok())
                    .unwrap_or(1u32)
                    .clamp(1, 60);
                let merge = pr.and_then(|p| child(p, "vMerge")).map(|m| attr(&m, "val") == Some("restart"));
                if merge == Some(false)
                    && let Some(&(pr, pc)) = open.get(&col)
                {
                    let above: &mut Vec<Cell> = if pr == r { &mut row } else { &mut table.rows[pr] };
                    above[pc].rowspan += 1;
                } else {
                    row.push(Cell { blocks: self.blocks(tc, depth + 1), colspan: span, rowspan: 1 });
                    if merge.is_some() {
                        open.insert(col, (r, row.len() - 1));
                    } else {
                        open.remove(&col);
                    }
                }
                col += span;
            }
            if r == 0 {
                table.header = on(child(tr, "trPr"), "tblHeader") == Some(true);
            }
            table.rows.push(row);
        }
        table
    }
}

/// Rows or cells, which may sit inside content controls.
fn gather<'a, 'i>(n: Node<'a, 'i>, what: &str, out: &mut Vec<Node<'a, 'i>>, depth: usize) {
    for c in n.children().filter(Node::is_element) {
        if name(&c) == what {
            out.push(c);
        } else if depth < 8 && matches!(name(&c), "sdt" | "sdtContent" | "customXml" | "ins") {
            gather(c, what, out, depth + 1);
        }
    }
}

fn end_list(list: &mut Vec<Item>, out: &mut Vec<Block>) {
    let mut items = std::mem::take(list).into_iter().peekable();
    while let Some(level) = items.peek().map(|i| i.level) {
        out.push(nest(&mut items, level));
    }
}

fn nest(items: &mut std::iter::Peekable<std::vec::IntoIter<Item>>, level: u32) -> Block {
    let (mut ordered, mut start, mut id) = (false, 1, None::<String>);
    let mut made: Vec<Vec<Block>> = Vec::new();
    while let Some(next) = items.peek() {
        if next.level < level {
            break;
        }
        let deeper = next.level;
        if deeper > level {
            let inner = nest(items, deeper);
            match made.last_mut() {
                Some(last) => last.push(inner),
                None => made.push(vec![inner]),
            }
            continue;
        }
        // Another numbering at the same level is another list.
        if id.as_ref().is_some_and(|i| *i != next.id) {
            break;
        }
        let Some(item) = items.next() else { break };
        if id.is_none() {
            (ordered, start, id) = (item.ordered, item.start, Some(item.id));
        }
        made.push(item.blocks);
    }
    Block::List { ordered, start, items: made }
}
