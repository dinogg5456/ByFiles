use super::{Pack, image_ext, now_iso};
use crate::model::*;
use crate::util::esc;
use byfiles_core::Result;
use std::path::Path;

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Relationship ids below this belong to the fixed parts.
const FIRST_REL: usize = 10;

#[derive(Clone, Copy, Default)]
struct Ctx {
    list_level: u32,
    list: Option<u32>,
    quote: bool,
    header: bool,
    in_cell: bool,
}

struct Writer {
    body: String,
    rels: String,
    next_rel: usize,
    media: Vec<(String, std::sync::Arc<Vec<u8>>)>,
    /// (ordered, start, level) of each numbering instance.
    lists: Vec<(bool, u32, u32)>,
    /// Usable width in points.
    width: f32,
    pictures: usize,
    page_break: bool,
}

pub fn write(doc: &Doc, path: &Path) -> Result<()> {
    let (pw, ph) =
        doc.page.filter(|p| (100.0..1500.0).contains(&p.0) && (100.0..1500.0).contains(&p.1)).unwrap_or((595.3, 841.9));
    let margin = if doc.text_size.is_some() { 50.0 } else { 71.0 };
    let mut w = Writer {
        body: String::new(),
        rels: String::new(),
        next_rel: FIRST_REL,
        media: Vec::new(),
        lists: Vec::new(),
        width: pw - 2.0 * margin,
        pictures: 0,
        page_break: false,
    };
    w.blocks(&doc.blocks, Ctx::default());
    let tw = |pt: f32| (pt * 20.0).round() as i32;
    let landscape = if pw > ph { " w:orient=\"landscape\"" } else { "" };
    let m = tw(margin);
    let document = format!(
        "{HEAD}<w:document {NS}><w:body>{}<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"{landscape}/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"500\" w:footer=\"500\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        w.body,
        tw(pw),
        tw(ph)
    );
    let mut z = Pack::create(path)?;
    z.add("[Content_Types].xml", format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"tiff\" ContentType=\"image/tiff\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>"))?;
    z.add("_rels/.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>"))?;
    z.add("docProps/core.xml", format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dcterms:created xsi:type=\"dcterms:W3CDTF\">{}</dcterms:created></cp:coreProperties>", esc(doc.title.as_deref().unwrap_or("")), esc(doc.author.as_deref().unwrap_or("")), now_iso()))?;
    z.add("word/_rels/document.xml.rels", format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId2\" Type=\"{REL}/numbering\" Target=\"numbering.xml\"/>{}</Relationships>", w.rels))?;
    z.add("word/styles.xml", styles(doc.text_size.unwrap_or(11.0), doc.language.as_deref()))?;
    z.add("word/numbering.xml", numbering(&w.lists))?;
    z.add("word/document.xml", document)?;
    for (name, data) in &w.media {
        z.store(&format!("word/{name}"), data.as_slice())?;
    }
    z.finish()
}

fn styles(size: f32, lang: Option<&str>) -> String {
    let half = |pt: f32| (pt * 2.0).round() as i32;
    let sz = |pt: f32| format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(pt));
    let lang = lang.map(|l| format!("<w:lang w:val=\"{}\"/>", esc(l))).unwrap_or_default();
    let mut s = format!(
        "{HEAD}<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/>{}{lang}</w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/></w:style><w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>",
        sz(size)
    );
    for (i, k) in [1.8, 1.45, 1.25, 1.1, 1.0, 1.0].iter().enumerate() {
        let n = i + 1;
        s.push_str(&format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"240\" w:after=\"80\"/><w:outlineLvl w:val=\"{i}\"/></w:pPr><w:rPr><w:b/><w:bCs/>{}</w:rPr></w:style>", sz(size * k)));
    }
    s.push_str("<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"40\"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"10\" w:color=\"BBBBBB\"/></w:pBdr><w:ind w:left=\"400\"/></w:pPr><w:rPr><w:color w:val=\"444444\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"SourceCode\"><w:name w:val=\"Source Code\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F4F4F4\"/><w:spacing w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/></w:rPr></w:style><w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr></w:style><w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/><w:tblPr><w:tblBorders>");
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        s.push_str(&format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"999999\"/>"));
    }
    s.push_str("</w:tblBorders></w:tblPr></w:style></w:styles>");
    s
}

fn numbering(lists: &[(bool, u32, u32)]) -> String {
    let mut s = format!("{HEAD}<w:numbering {NS}>");
    for (id, ordered) in [(0, false), (1, true)] {
        s.push_str(&format!("<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"));
        for l in 0..9 {
            let (fmt, text) = if ordered {
                (["decimal", "lowerLetter", "lowerRoman"][l % 3], format!("%{}.", l + 1))
            } else {
                ("bullet", ["•", "◦", "▪"][l % 3].to_string())
            };
            s.push_str(&format!("<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", 720 + 360 * l));
        }
        s.push_str("</w:abstractNum>");
    }
    for (i, (ordered, start, level)) in lists.iter().enumerate() {
        s.push_str(&format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/><w:lvlOverride w:ilvl=\"{level}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>", i + 1, u8::from(*ordered)));
    }
    s.push_str("</w:numbering>");
    s
}

impl Writer {
    fn blocks(&mut self, blocks: &[Block], ctx: Ctx) {
        let mut list_first = ctx.list;
        for b in blocks {
            // Only the first paragraph of an item carries the marker; the rest just align with it.
            let ctx = Ctx { list: list_first, ..ctx };
            match b {
                Block::Heading { level, runs } => {
                    self.para(runs, Some(&format!("Heading{}", level.clamp(&1, &6))), Align::Start, ctx)
                }
                Block::Para { runs, align } => self.para(runs, None, *align, ctx),
                Block::List { ordered, start, items } => {
                    let level = ctx.list_level.min(8);
                    self.lists.push((*ordered, *start, level));
                    let id = self.lists.len() as u32;
                    for item in items {
                        let inner = Ctx { list: Some(id), list_level: level + 1, ..ctx };
                        if item.is_empty() {
                            self.para(&[], None, Align::Start, inner);
                        }
                        self.blocks(item, inner);
                    }
                }
                Block::Table(t) => self.table(t, ctx),
                Block::Image(i) => self.image(i, ctx),
                Block::Quote(b) => self.blocks(b, Ctx { quote: true, ..ctx }),
                Block::Code(t) => {
                    let run = Run::plain(t.trim_end_matches('\n'));
                    self.para(&[run], Some("SourceCode"), Align::Start, ctx);
                }
                Block::Rule => {
                    self.settle_break();
                    self.body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"999999\"/></w:pBdr></w:pPr></w:p>");
                }
                Block::PageBreak => {
                    if self.page_break {
                        self.settle_break();
                    }
                    self.page_break = !ctx.in_cell && !self.body.is_empty();
                }
            }
            list_first = None;
        }
    }

    /// For content that cannot carry "page break before" itself.
    fn settle_break(&mut self) {
        if std::mem::take(&mut self.page_break) {
            self.body.push_str("<w:p><w:pPr><w:pageBreakBefore/><w:spacing w:after=\"0\"/></w:pPr></w:p>");
        }
    }

    fn open_para(&mut self, style: Option<&str>, align: Align, ctx: Ctx) {
        self.body.push_str("<w:p><w:pPr>");
        let in_list = ctx.list_level > 0;
        let style = style.or(if in_list {
            Some("ListParagraph")
        } else if ctx.quote {
            Some("Quote")
        } else {
            None
        });
        if let Some(s) = style {
            self.body.push_str(&format!("<w:pStyle w:val=\"{s}\"/>"));
        }
        if !ctx.in_cell && std::mem::take(&mut self.page_break) {
            self.body.push_str("<w:pageBreakBefore/>");
        }
        if let Some(id) = ctx.list {
            let level = (ctx.list_level - 1).min(8);
            self.body.push_str(&format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>"));
        }
        if ctx.in_cell {
            self.body.push_str("<w:spacing w:before=\"20\" w:after=\"20\"/>");
        }
        if in_list && ctx.list.is_none() {
            self.body.push_str(&format!("<w:ind w:left=\"{}\"/>", 360 + 360 * ctx.list_level.min(9)));
        }
        let jc = match align {
            Align::Start => "",
            Align::Center => "<w:jc w:val=\"center\"/>",
            Align::End => "<w:jc w:val=\"right\"/>",
            Align::Justify => "<w:jc w:val=\"both\"/>",
        };
        self.body.push_str(jc);
        self.body.push_str("</w:pPr>");
    }

    fn para(&mut self, runs: &[Run], style: Option<&str>, align: Align, ctx: Ctx) {
        self.open_para(style, align, ctx);
        for r in runs {
            let target = r.link.as_deref().and_then(safe_link).filter(|l| l.contains(':'));
            if let Some(l) = &target {
                let id = self.next_rel;
                self.next_rel += 1;
                self.rels.push_str(&format!(
                    "<Relationship Id=\"rId{id}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
                    esc(&l.replace(' ', "%20"))
                ));
                self.body.push_str(&format!("<w:hyperlink r:id=\"rId{id}\">"));
            }
            self.run(r, target.is_some(), ctx.header);
            if target.is_some() {
                self.body.push_str("</w:hyperlink>");
            }
        }
        self.body.push_str("</w:p>");
    }

    fn run(&mut self, r: &Run, link: bool, header: bool) {
        let s = &r.style;
        let mut p = String::new();
        if link {
            p.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if s.code {
            p.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        }
        if s.bold || header {
            p.push_str("<w:b/><w:bCs/>");
        }
        if s.italic {
            p.push_str("<w:i/><w:iCs/>");
        }
        if s.strike {
            p.push_str("<w:strike/>");
        }
        if let Some([r, g, b]) = s.color {
            p.push_str(&format!("<w:color w:val=\"{r:02X}{g:02X}{b:02X}\"/>"));
        }
        if let Some(pt) = s.size {
            let half = (pt * 2.0).round().clamp(2.0, 3000.0) as i32;
            p.push_str(&format!("<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/>"));
        }
        if s.underline {
            p.push_str("<w:u w:val=\"single\"/>");
        }
        if s.sup || s.sub {
            p.push_str(&format!("<w:vertAlign w:val=\"{}\"/>", if s.sup { "superscript" } else { "subscript" }));
        }
        self.body.push_str("<w:r>");
        if !p.is_empty() {
            self.body.push_str(&format!("<w:rPr>{p}</w:rPr>"));
        }
        for (i, line) in r.text.replace('\r', "").split('\n').enumerate() {
            if i > 0 {
                self.body.push_str("<w:br/>");
            }
            for (j, part) in line.split('\t').enumerate() {
                if j > 0 {
                    self.body.push_str("<w:tab/>");
                }
                if !part.is_empty() {
                    self.body.push_str(&format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(part)));
                }
            }
        }
        self.body.push_str("</w:r>");
    }

    fn table(&mut self, t: &Table, ctx: Ctx) {
        // Lay cells on a grid first: Word wants every column of every row, merged ones included.
        let mut taken: Vec<Vec<Option<(usize, usize, bool)>>> = vec![Vec::new(); t.rows.len()];
        for (r, row) in t.rows.iter().enumerate() {
            let mut c = 0;
            for (n, cell) in row.iter().enumerate() {
                while taken[r].get(c).is_some_and(Option::is_some) {
                    c += 1;
                }
                let span = cell.colspan.clamp(1, 60) as usize;
                for (k, target) in taken.iter_mut().enumerate().skip(r).take(cell.rowspan.clamp(1, 5000) as usize) {
                    if target.len() < c + span {
                        target.resize(c + span, None);
                    }
                    for slot in &mut target[c..c + span] {
                        *slot = Some((r, n, k == r));
                    }
                }
                c += span;
            }
        }
        let cols = taken.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        self.settle_break();
        let width = (self.width * 20.0) as usize / cols;
        self.body.push_str(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid>",
        );
        self.body.push_str(&format!("<w:gridCol w:w=\"{width}\"/>").repeat(cols));
        self.body.push_str("</w:tblGrid>");
        for (r, slots) in taken.iter_mut().enumerate() {
            slots.resize(cols, None);
            let header = r == 0 && t.header;
            self.body.push_str("<w:tr>");
            if header {
                self.body.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            let mut c = 0;
            while c < cols {
                let slot = slots[c];
                let span = slots[c..].iter().take_while(|s| **s == slot && slot.is_some()).count().max(1);
                self.body.push_str(&format!("<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", width * span));
                if span > 1 {
                    self.body.push_str(&format!("<w:gridSpan w:val=\"{span}\"/>"));
                }
                let cell = slot.map(|(r, n, first)| (&t.rows[r][n], first));
                if let Some((cell, first)) = cell
                    && cell.rowspan > 1
                {
                    self.body.push_str(if first { "<w:vMerge w:val=\"restart\"/>" } else { "<w:vMerge/>" });
                }
                self.body.push_str("</w:tcPr>");
                let inner = Ctx { header, in_cell: true, ..Ctx::default() };
                match cell {
                    Some((cell, true)) if !cell.blocks.is_empty() => {
                        let full = std::mem::replace(&mut self.width, (width * span) as f32 / 20.0 - 11.0);
                        self.blocks(&cell.blocks, inner);
                        self.width = full;
                        // A cell must end with a paragraph.
                        if !matches!(cell.blocks.last(), Some(Block::Para { .. } | Block::Heading { .. })) {
                            self.body.push_str("<w:p/>");
                        }
                    }
                    _ => self.body.push_str("<w:p/>"),
                }
                self.body.push_str("</w:tc>");
                c += span;
            }
            self.body.push_str("</w:tr>");
        }
        self.body.push_str("</w:tbl>");
        // Keeps two tables in a row from merging into one.
        if !ctx.in_cell {
            self.body.push_str("<w:p><w:pPr><w:spacing w:after=\"0\"/></w:pPr></w:p>");
        }
    }

    fn image(&mut self, i: &Image, ctx: Ctx) {
        let Some((data, kind, (pw, ph))) = usable(i) else {
            let alt = i.alt.trim();
            if !alt.is_empty() {
                let run = Run { text: alt.into(), link: i.url.clone(), ..Default::default() };
                self.para(&[run], None, Align::Start, ctx);
            }
            return;
        };
        let (mut w, mut h) = i.size.unwrap_or((pw as f32 * 0.75, ph as f32 * 0.75));
        let fit = (self.width / w).min(640.0 / h).min(1.0);
        w *= fit;
        h *= fit;
        let id = self.next_rel;
        self.next_rel += 1;
        self.pictures += 1;
        let n = self.pictures;
        let name = format!("media/image{n}.{}", image_ext(kind));
        self.rels.push_str(&format!("<Relationship Id=\"rId{id}\" Type=\"{REL}/image\" Target=\"{name}\"/>"));
        self.media.push((name, data));
        let (cx, cy) = ((w * 12700.0) as i64, (h * 12700.0) as i64);
        let alt = esc(&i.alt);
        self.open_para(None, Align::Start, ctx);
        self.body.push_str(&format!("<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Image {n}\" descr=\"{alt}\"/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Image {n}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rId{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"));
    }
}

pub type Usable = (std::sync::Arc<Vec<u8>>, &'static str, (u32, u32));

/// Word shows PNG, JPEG, GIF, BMP and TIFF; anything else is redrawn as PNG.
pub fn usable(i: &Image) -> Option<Usable> {
    let data = i.data.clone()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(data.as_slice())).with_guessed_format().ok()?;
    if ["png", "jpeg", "gif", "bmp", "tiff"].contains(&i.kind) {
        let size = reader.into_dimensions().ok().filter(|s| s.0 > 0 && s.1 > 0)?;
        return Some((data, i.kind, size));
    }
    let img = reader.decode().ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some((std::sync::Arc::new(out.into_inner()), "png", (img.width().max(1), img.height().max(1))))
}
