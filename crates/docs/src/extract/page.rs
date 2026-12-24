//! Pages as words with a place, whatever they come from.
use super::values::Hints;
use crate::DocsConfig;
use crate::images::{each_frame, on_white};
use crate::model::{Block, Doc, runs_text};
use crate::ocr::Recognizer;
use crate::pdf::doc::Glyph;
use crate::pdf::flow::{OCR_DPI, ocr_words};
use crate::pdf::layout::{self, needs_space, segments, words_from_glyphs};
use crate::pdf::{PdfDoc, Rect};
use crate::util::{invalid, read_file};
use byfiles_core::{Area, ConvertError, Family, JobCtx, Result, detect_format};
use image::{GrayImage, RgbImage, imageops};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Word {
    pub text: String,
    pub r: Rect,
    pub size: f32,
    pub bold: bool,
    /// Continues the previous word.
    glue: bool,
    pub row: usize,
    pub seg: usize,
}

/// Words on one line without a wide gap or a rule between them.
#[derive(Debug, Clone)]
pub struct Seg {
    pub words: Range<usize>,
    pub r: Rect,
    pub size: f32,
    pub bold: bool,
    pub row: usize,
}

/// Recognised pages keep their picture to read a value again.
struct Scan {
    img: GrayImage,
    /// Pixels per unit.
    scale: f32,
}

/// Units are points for a PDF. In this space the text runs level: `turned` and `slope` undo it.
#[derive(Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    turned: u8,
    /// How much a scan leans: the lines fall this much per unit to the right.
    slope: f32,
    /// Radians that the recogniser already straightened, clockwise around the centre.
    lean: f32,
    pub words: Vec<Word>,
    pub segs: Vec<Seg>,
    /// Segments of each row, from the top.
    pub rows: Vec<Range<usize>>,
    pub hints: Hints,
    scan: Option<Scan>,
    has_images: bool,
}

/// Turns fractions of a page the same way as the page.
fn turn(x: f32, y: f32, quarters: u8) -> (f32, f32) {
    match quarters % 4 {
        0 => (x, y),
        1 => (1.0 - y, x),
        2 => (1.0 - x, 1.0 - y),
        _ => (y, 1.0 - x),
    }
}

fn center(r: &Rect) -> (f32, f32) {
    ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0)
}

impl Page {
    fn new(w: f32, h: f32, mut words: Vec<layout::Word>, rules: &[Rect]) -> Self {
        words.retain(|w| !w.text.trim().is_empty());
        let mut page = Page { w, h, ..Default::default() };
        let words = words.into_iter().flat_map(split_label).collect();
        for line in lines(words, |w: &layout::Word| (w.rect.x0, w.baseline, w.size)) {
            let (row, first) = (page.rows.len(), page.segs.len());
            for s in segments(line, rules) {
                let (seg, start) = (page.segs.len(), page.words.len());
                page.words.extend(s.words.iter().map(|w| Word {
                    text: w.text.clone(),
                    r: w.rect,
                    size: w.size,
                    bold: w.font.bold,
                    glue: w.glue,
                    row,
                    seg,
                }));
                let words = start..page.words.len();
                page.segs.push(Seg { words, r: s.rect, size: s.size, bold: s.is_bold(), row });
            }
            page.rows.push(first..page.segs.len());
        }
        for row in 0..page.rows.len() {
            let line: Vec<String> = page.rows[row].clone().map(|s| page.seg_text(s)).collect();
            page.hints.read(&line.join("  "));
        }
        page
    }

    /// Text without a layout: each paragraph is a row and each table cell a column.
    pub fn from_doc(doc: &Doc) -> Self {
        const MAX_ROWS: usize = 400;
        let mut lines: Vec<(Vec<String>, f32, bool)> = Vec::new();
        flatten(&doc.blocks, &mut lines);
        lines.truncate(MAX_ROWS);
        let mut words = Vec::new();
        let mut y = 0.0;
        let columns = lines.iter().map(|l| l.0.len()).max().unwrap_or(1);
        for (cells, size, bold) in &lines {
            y += size * 1.5;
            let font = Arc::new(crate::pdf::doc::FontInfo { bold: *bold, ..Default::default() });
            for (i, cell) in cells.iter().enumerate() {
                let mut x = i as f32 * 5000.0;
                for w in cell.split_whitespace() {
                    let width = w.chars().count() as f32 * size * 0.5;
                    let rect = Rect { x0: x, y0: y - size * 0.8, x1: x + width, y1: y + size * 0.2 };
                    x += width + size * 0.25;
                    words.push(layout::Word {
                        text: w.to_string(),
                        rect,
                        baseline: y,
                        size: *size,
                        font: font.clone(),
                        glue: false,
                    });
                }
            }
        }
        Page::new(columns as f32 * 5000.0, y.max(1.0), words, &[])
    }

    pub fn is_scan(&self) -> bool {
        self.scan.is_some()
    }

    pub fn text(&self, words: impl IntoIterator<Item = usize>) -> String {
        let mut out = String::new();
        let mut last = None;
        for i in words {
            let w = &self.words[i];
            // Glue only holds next to the word it was glued to.
            let glued = w.glue && last == i.checked_sub(1) && last.is_some();
            if !glued && needs_space(&out, &w.text) {
                out.push(' ');
            }
            out.push_str(&w.text);
            last = Some(i);
        }
        out
    }

    pub fn seg_text(&self, seg: usize) -> String {
        self.text(self.segs[seg].words.clone())
    }

    pub fn bounds(&self, words: impl IntoIterator<Item = usize>) -> Rect {
        words.into_iter().map(|i| self.words[i].r).reduce(|a, b| a.union(&b)).unwrap_or_default()
    }

    /// Blank space before a word of the same segment, in letter sizes.
    pub fn gap(&self, word: usize) -> f32 {
        let (a, b) = (&self.words[word - 1], &self.words[word]);
        (b.r.x0 - a.r.x1) / b.size.max(a.size).max(1.0)
    }

    /// From fractions of the displayed page to this space.
    pub fn level(&self, a: &Area) -> Rect {
        let p = [(a.x, a.y), (a.x + a.width, a.y + a.height)].map(|(x, y)| {
            let (x, y) = turn(x, y, self.turned);
            (x * self.w, y * self.h)
        });
        let r = self.spin(&Rect::from_points(&p), -self.lean);
        let fall = center(&r).0 * self.slope;
        Rect { y0: r.y0 - fall, y1: r.y1 - fall, ..r }
    }

    /// As `level`, taking the example as upright and this copy as lying on its side.
    pub fn level_upright(&self, a: &Area) -> Rect {
        let (x, y) = (a.x * self.w, a.y * self.h);
        Rect { x0: x, y0: y, x1: x + a.width * self.w, y1: y + a.height * self.h }
    }

    pub fn is_turned(&self) -> bool {
        self.turned != 0
    }

    /// Moves a box around the centre of the page.
    fn spin(&self, r: &Rect, angle: f32) -> Rect {
        if angle == 0.0 {
            return *r;
        }
        let ((x, y), (sin, cos)) = (center(r), angle.sin_cos());
        let (dx, dy) = (x - self.w / 2.0, y - self.h / 2.0);
        let (mx, my) = (dx * cos - dy * sin - dx, dx * sin + dy * cos - dy);
        Rect { x0: r.x0 + mx, y0: r.y0 + my, x1: r.x1 + mx, y1: r.y1 + my }
    }

    fn leaning(&self, r: &Rect) -> Rect {
        let fall = center(r).0 * self.slope;
        Rect { y0: r.y0 + fall, y1: r.y1 + fall, ..*r }
    }

    pub fn area(&self, r: &Rect, number: usize) -> Area {
        let r = self.spin(&self.leaning(r), self.lean);
        let p = [(r.x0, r.y0), (r.x1, r.y1)].map(|(x, y)| {
            let (x, y) = turn(x / self.w, y / self.h, (4 - self.turned) % 4);
            (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
        });
        let r = Rect::from_points(&p);
        Area { page: number as u32 + 1, x: r.x0, y: r.y0, width: r.w(), height: r.h() }
    }

    /// Words mostly inside, in reading order.
    pub fn inside(&self, r: &Rect) -> Vec<usize> {
        (0..self.words.len())
            .filter(|&i| {
                let (x, y) = center(&self.words[i].r);
                (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y)
            })
            .collect()
    }
}

/// Words that share a baseline, from the top. Only neighbours are compared, so that a big heading does
/// not pull in the small lines at its side.
fn lines<T>(mut items: Vec<T>, key: impl Fn(&T) -> (f32, f32, f32)) -> Vec<Vec<T>> {
    items.sort_by(|a, b| key(a).0.total_cmp(&key(b).0));
    let mut rows: Vec<Vec<T>> = Vec::new();
    for item in items {
        let (_, y, size) = key(&item);
        let off = |r: &Vec<T>| {
            let (_, y2, size2) = key(&r[r.len() - 1]);
            ((y - y2).abs(), 0.4 * size.min(size2))
        };
        let near = rows.iter_mut().filter(|r| off(r).0 <= off(r).1).min_by(|a, b| off(a).0.total_cmp(&off(b).0));
        match near {
            Some(r) => r.push(item),
            None => rows.push(vec![item]),
        }
    }
    let middle = |r: &Vec<T>| r.iter().map(|i| key(i).1).sum::<f32>() / r.len() as f32;
    rows.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    rows
}

/// "Total:1.234" and "Nº:12" are a label and a value, unlike "10:30" and "https://".
fn split_label(w: layout::Word) -> Vec<layout::Word> {
    let cut = w.text.char_indices().find(|&(i, c)| {
        let before = w.text[..i].chars().next_back();
        c == ':'
            && before.is_some_and(|b| b.is_alphabetic() || "º°).#".contains(b))
            && !w.text[i + 1..].is_empty()
            && !w.text[i + 1..].starts_with(['/', '\\'])
    });
    let Some((i, _)) = cut else { return vec![w] };
    let (a, b) = w.text.split_at(i + 1);
    let share = a.chars().count() as f32 / w.text.chars().count() as f32;
    let x = w.rect.x0 + w.rect.w() * share;
    let first = layout::Word { text: a.into(), rect: Rect { x1: x, ..w.rect }, ..w.clone() };
    let second = layout::Word { text: b.into(), rect: Rect { x0: x, ..w.rect }, glue: true, ..w.clone() };
    vec![first, second]
}

fn flatten(blocks: &[Block], out: &mut Vec<(Vec<String>, f32, bool)>) {
    for b in blocks {
        match b {
            Block::Heading { level, runs } => {
                let size = 20.0 - 1.5 * f32::from((*level).min(6));
                out.extend(runs_text(runs).lines().map(|l| (vec![l.to_string()], size, true)));
            }
            Block::Para { runs, .. } => {
                let bold = runs.iter().all(|r| r.style.bold || r.text.trim().is_empty());
                let size =
                    runs.iter().filter(|r| !r.text.trim().is_empty()).filter_map(|r| r.style.size).reduce(f32::min);
                let size = size.unwrap_or(10.0).clamp(4.0, 60.0);
                // Tabs line things up as columns do.
                let cells = |l: &str| l.split('\t').map(str::to_string).collect();
                out.extend(runs_text(runs).lines().map(|l| (cells(l), size, bold)));
            }
            Block::List { items, .. } => items.iter().for_each(|i| flatten(i, out)),
            Block::Quote(b) => flatten(b, out),
            Block::Code(t) => out.extend(t.lines().map(|l| (vec![l.to_string()], 10.0, false))),
            Block::Table(t) => {
                for row in &t.rows {
                    // Cells may hold several lines, as in tables used to lay out a page.
                    let mut columns: Vec<Vec<(Vec<String>, f32, bool)>> = Vec::new();
                    for c in row {
                        let mut lines = Vec::new();
                        flatten(&c.blocks, &mut lines);
                        columns.push(lines);
                        columns.extend((1..c.colspan.min(50)).map(|_| Vec::new()));
                    }
                    let height = columns.iter().map(Vec::len).max().unwrap_or(0);
                    for n in 0..height {
                        let line = columns.iter().map(|c| c.get(n).map_or(String::new(), |l| l.0.join(" ")));
                        let style = columns.iter().find_map(|c| c.get(n));
                        let (size, bold) = style.map_or((10.0, false), |s| (s.1, s.2));
                        out.push((line.collect(), size, bold));
                    }
                }
            }
            Block::Image(_) | Block::Rule | Block::PageBreak => {}
        }
    }
}

enum Kind {
    Pdf(PdfDoc),
    Picture { path: PathBuf, format: &'static str },
}

pub struct Source<'a> {
    kind: Kind,
    pub pages: usize,
    done: Vec<Option<Page>>,
    ocr: Option<Recognizer>,
    ctx: &'a JobCtx,
}

impl<'a> Source<'a> {
    pub fn open(cfg: &DocsConfig, path: &Path, password: Option<&str>, ctx: &'a JobCtx) -> Result<Self> {
        ctx.check()?;
        ctx.progress(0.0, "reading");
        let format = detect_format(path).ok_or_else(|| ConvertError::Unsupported("unknown format".into()))?;
        let (kind, pages) = if format.id == "pdf" {
            let doc = PdfDoc::open(&cfg.pdfium_dll, path, password)?;
            doc.require_copy()?;
            let pages = doc.pages;
            (Kind::Pdf(doc), pages)
        } else if format.family == Family::Image && format.id != "svg" {
            // Photos are often renamed, and the preview goes by content too.
            let real = match image::guess_format(&read_file(path)?) {
                Ok(image::ImageFormat::Jpeg) => "jpg",
                Ok(image::ImageFormat::Png) => "png",
                Ok(image::ImageFormat::WebP) => "webp",
                Ok(image::ImageFormat::Bmp) => "bmp",
                Ok(image::ImageFormat::Gif) => "gif",
                Ok(image::ImageFormat::Tiff) => "tiff",
                _ => format.id,
            };
            let mut pages = 1;
            if real == "tiff" {
                pages = 0;
                each_frame(path, real, &mut |f| {
                    ctx.check()?;
                    pages += usize::from(!f.reduced);
                    Ok(())
                })?;
            }
            (Kind::Picture { path: path.into(), format: real }, pages)
        } else {
            return Err(ConvertError::Unsupported(format!("{}: not a PDF or a picture", format.id)));
        };
        if pages == 0 {
            return Err(invalid("the file has no pages"));
        }
        Ok(Self { kind, pages, done: (0..pages).map(|_| None).collect(), ocr: None, ctx })
    }

    pub fn get(&self, page: usize) -> Option<&Page> {
        self.done.get(page)?.as_ref()
    }

    /// Whether the page is ready. Without `ocr`, one that needs it stays unread.
    pub fn load(&mut self, page: usize, ocr: bool) -> Result<bool> {
        if self.done[page].is_some() {
            return Ok(true);
        }
        self.ctx.check()?;
        let img = match &self.kind {
            Kind::Pdf(doc) => {
                let raw = doc.read_page(page, false)?;
                // Scanning apps stamp their name on every page, and that is not its text.
                if !(raw.needs_ocr() || raw.has_images && raw.glyphs.len() < 60) {
                    let rows = lines(raw.glyphs, |g: &Glyph| (g.rect.x0, g.baseline, g.size));
                    let words = rows.iter().flat_map(|r| words_from_glyphs(r)).collect();
                    let mut p = Page::new(raw.width, raw.height, words, &raw.rules);
                    p.turned = raw.turned;
                    p.has_images = raw.has_images;
                    self.done[page] = Some(p);
                    return Ok(true);
                }
                if !ocr {
                    return Ok(false);
                }
                doc.render_dpi(page, OCR_DPI)?
            }
            Kind::Picture { .. } if !ocr => return Ok(false),
            Kind::Picture { path, format } => frame(path, format, page, self.ctx)?,
        };
        self.done[page] = Some(self.recognize(&img)?);
        Ok(true)
    }

    /// Reads as a picture a page whose text does not reach the place wanted.
    pub fn force_ocr(&mut self, page: usize) -> Result<()> {
        let wanted = self.get(page).is_some_and(|p| p.has_images);
        if let Kind::Pdf(doc) = &self.kind
            && wanted
        {
            let img = doc.render_dpi(page, OCR_DPI)?;
            self.done[page] = Some(self.recognize(&img)?);
        }
        Ok(())
    }

    fn recognize(&mut self, img: &RgbImage) -> Result<Page> {
        self.ctx.check()?;
        self.ctx.progress(0.3, "ocr");
        if self.ocr.is_none() {
            self.ocr = Some(Recognizer::new(None)?);
        }
        let found = self.ocr.as_ref().map(|o| o.recognize(img)).transpose()?.unwrap_or_default();
        self.ctx.check()?;
        let (w, h) = if found.lines.is_empty() { img.dimensions() } else { (found.width, found.height) };
        // As wide as a sheet of paper, so that sizes compare with those of a PDF.
        let k = 595.0 / w.min(h).max(1) as f32;
        let mut words = if found.lines.is_empty() { Vec::new() } else { ocr_words(&found, k) };
        let slope = lean(&found.lines);
        for w in &mut words {
            let fall = center(&w.rect).0 * slope;
            w.rect.y0 -= fall;
            w.rect.y1 -= fall;
            w.baseline -= fall;
        }
        let mut page = Page::new(w as f32 * k, h as f32 * k, words, &[]);
        (page.turned, page.slope, page.lean) = (found.turns, slope, found.lean);
        let gray = imageops::grayscale(img);
        let img = match found.turns % 4 {
            1 => imageops::rotate90(&gray),
            2 => imageops::rotate180(&gray),
            3 => imageops::rotate270(&gray),
            _ => gray,
        };
        let img = if found.lean == 0.0 { img } else { straighten(&img, found.lean) };
        page.scan = Some(Scan { img, scale: 1.0 / k });
        Ok(page)
    }

    /// Whether the text went through recognition for another language, which makes up the accents:
    /// "Ferreteria" and "Fern\u{e5}ndez", the same way every time.
    pub fn loses_accents(&self, page: usize, hints: &Hints) -> bool {
        let scan = self.get(page).is_some_and(Page::is_scan);
        scan && hints.has_spanish() && self.ocr.as_ref().is_some_and(|o| !o.spanish)
    }

    /// Words found when recognising again only this part of a scan, at another size. A wrong digit
    /// seldom comes out the same twice.
    pub fn read_again(&self, page: usize, r: &Rect) -> Result<Option<String>> {
        let Some((p, scan, ocr)) = self.get(page).and_then(|p| Some((p, p.scan.as_ref()?, self.ocr.as_ref()?))) else {
            return Ok(None);
        };
        self.ctx.check()?;
        let r = p.leaning(r);
        let (iw, ih) = scan.img.dimensions();
        let (dx, dy) = (r.h() * 2.0, r.h() * 0.6);
        let px = |v: f32, max: u32| ((v * scan.scale).max(0.0) as u32).min(max);
        let (x0, y0) = (px(r.x0 - dx, iw), px(r.y0 - dy, ih));
        let (x1, y1) = (px(r.x1 + dx, iw), px(r.y1 + dy, ih));
        if x1 <= x0 || y1 <= y0 {
            return Ok(None);
        }
        let cut = imageops::crop_imm(&scan.img, x0, y0, x1 - x0, y1 - y0).to_image();
        let found = ocr.recognize_upright(&cut)?;
        let mut words = Vec::new();
        for w in found.lines.iter().flatten() {
            let (x, y) = center(&w.rect);
            let (x, y) = ((x + x0 as f32) / scan.scale, (y + y0 as f32) / scan.scale);
            if (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y) {
                words.push(w.text.as_str());
            }
        }
        Ok(Some(words.join(" ")))
    }
}

fn frame(path: &Path, format: &str, wanted: usize, ctx: &JobCtx) -> Result<RgbImage> {
    let (mut at, mut out) = (0, None);
    let found = each_frame(path, format, &mut |mut f| {
        ctx.check()?;
        if f.reduced {
            return Ok(());
        }
        if at == wanted {
            f.image.apply_orientation(f.turn);
            out = Some(on_white(f.image));
            // Enough: the rest of the pages are not decoded.
            return Err(ConvertError::Failed("stop".into()));
        }
        at += 1;
        Ok(())
    });
    match (out, found) {
        (Some(img), _) => Ok(img),
        (None, Err(e)) => Err(e),
        (None, Ok(())) => Err(invalid("the page is missing")),
    }
}

/// Undoes a clockwise lean around the centre.
fn straighten(img: &GrayImage, lean: f32) -> GrayImage {
    let (w, h) = img.dimensions();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (sin, cos) = lean.sin_cos();
    GrayImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let (x, y) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        imageops::interpolate_bilinear(img, x, y).unwrap_or(image::Luma([255]))
    })
}

/// Median slope of the long lines.
fn lean(lines: &[Vec<crate::ocr::OcrWord>]) -> f32 {
    let mut slopes: Vec<f32> = lines
        .iter()
        .filter_map(|l| {
            let base = |w: &crate::ocr::OcrWord| crate::pdf::flow::metrics(&w.text, &w.rect).1;
            let (a, b) = (l.first()?, l.last()?);
            let dx = center(&b.rect).0 - center(&a.rect).0;
            (dx > 12.0 * a.rect.h()).then(|| (base(b) - base(a)) / dx)
        })
        .collect();
    slopes.sort_by(f32::total_cmp);
    let m = slopes.get(slopes.len() / 2).copied().unwrap_or(0.0);
    // Less than this is only noise of the boxes; more, a photo in perspective.
    if slopes.len() >= 3 && (0.002..0.12).contains(&m.abs()) { m } else { 0.0 }
}
