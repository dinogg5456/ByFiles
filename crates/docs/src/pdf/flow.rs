//! Reads a PDF into pages in reading order, with OCR where it is needed, and turns them into the
//! neutral document.
use super::doc::{PdfDoc, Rect};
use super::layout::{Flow, Seg, Word, list_marker, needs_space, page_flow, words_from_glyphs};
use super::tables::Grid;
use crate::DocsConfig;
use crate::model::*;
use crate::ocr::{OcrResult, Recognizer};
use crate::pages::parse_pages;
use byfiles_core::{ConvertOptions, JobCtx, OcrMode, Result};
use image::RgbImage;
use std::path::Path;
use std::sync::Arc;

pub struct PageContent {
    /// 1-based number in the source.
    pub number: usize,
    pub width: f32,
    pub height: f32,
    pub flow: Vec<Flow>,
}

pub struct PdfContent {
    pub pages: Vec<PageContent>,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Some page went through OCR, where text sizes are only estimates.
    pub estimated: bool,
}

pub const OCR_DPI: f32 = 300.0;

pub fn read_pdf(cfg: &DocsConfig, path: &Path, o: &ConvertOptions, pictures: bool, ctx: &JobCtx) -> Result<PdfContent> {
    ctx.progress(0.0, "reading");
    let doc = PdfDoc::open(&cfg.pdfium_dll, path, o.password.as_deref())?;
    doc.require_copy()?;
    let selected = parse_pages(o.pages.as_deref(), doc.pages)?;
    let mut ocr: Option<Recognizer> = None;
    let mut out =
        PdfContent { pages: Vec::new(), title: doc.meta("Title"), author: doc.meta("Author"), estimated: false };
    for (n, &index) in selected.iter().enumerate() {
        ctx.check()?;
        let mut raw = doc.read_page(index, pictures)?;
        let wanted = match o.ocr {
            OcrMode::Never => false,
            OcrMode::Auto => raw.needs_ocr(),
            OcrMode::Always => true,
        };
        let done = n as f32 / selected.len() as f32;
        ctx.progress(done * 0.8, if wanted { "ocr" } else { "reading" });
        let mut words = None;
        if wanted {
            if ocr.is_none() {
                ocr = Some(Recognizer::new(o.ocr_language.as_deref())?);
            }
            let img = doc.render_dpi(index, OCR_DPI)?;
            ctx.check()?;
            let result = ocr.as_ref().map(|r| r.recognize(&img)).transpose()?.unwrap_or_default();
            if !result.lines.is_empty() {
                let k = 72.0 / OCR_DPI;
                (raw.width, raw.height) = (result.width as f32 * k, result.height as f32 * k);
                words = Some(ocr_words(&result, k));
                // The scan itself is now text; its rules and position no longer match.
                raw.pictures.clear();
                raw.rules.clear();
                raw.sideways.clear();
                out.estimated = true;
            }
        }
        let words = words.unwrap_or_else(|| words_from_glyphs(&raw.glyphs));
        let flow = page_flow(&raw, words);
        out.pages.push(PageContent { number: index + 1, width: raw.width, height: raw.height, flow });
    }
    Ok(out)
}

/// OCR of a standalone image. `dpi` only sets how big the text is taken to be.
pub fn read_image(img: &RgbImage, language: Option<&str>) -> Result<PdfContent> {
    let result = Recognizer::new(language)?.recognize(img)?;
    // As if the image filled an A4 page.
    let k = (595.0 / result.width as f32).min(842.0 / result.height as f32);
    let (width, height) = (result.width as f32 * k, result.height as f32 * k);
    let raw = super::RawPage { width, height, ..Default::default() };
    let flow = page_flow(&raw, ocr_words(&result, k));
    Ok(PdfContent {
        pages: vec![PageContent { number: 1, width, height, flow }],
        title: None,
        author: None,
        estimated: true,
    })
}

/// Text size and baseline from the box of a word, given which letters reach up or down.
pub fn metrics(text: &str, r: &Rect) -> (f32, f32) {
    let up = text.chars().any(|c| c.is_uppercase() || c.is_numeric() || "bdfhijklt()/|áéíóúñü¿¡".contains(c));
    let down = text.chars().any(|c| "gjpqy,;()/|".contains(c));
    let (top, bottom) = (if up { 0.72 } else { 0.5 }, if down { 0.21 } else { 0.0 });
    let size = r.h() / (top + bottom);
    (size, r.y1 - size * bottom)
}

pub fn ocr_words(result: &OcrResult, k: f32) -> Vec<Word> {
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let mut out = Vec::new();
    for line in &result.lines {
        let m: Vec<(f32, f32)> = line.iter().map(|w| metrics(&w.text, &w.rect)).collect();
        let size = (median(m.iter().map(|x| x.0).collect()) * k).clamp(4.0, 200.0);
        let baseline = median(m.iter().map(|x| x.1).collect()) * k;
        for w in line {
            let r = Rect { x0: w.rect.x0 * k, y0: w.rect.y0 * k, x1: w.rect.x1 * k, y1: w.rect.y1 * k };
            out.push(Word { text: w.text.clone(), rect: r, baseline, size, font: Arc::default(), glue: false });
        }
    }
    out
}

impl PdfContent {
    pub fn is_blank(&self) -> bool {
        self.pages.iter().all(|p| p.flow.is_empty())
    }

    pub fn into_doc(self) -> Doc {
        let sizes = Sizes::new(&self);
        let mut blocks: Vec<Block> = Vec::new();
        let page = self.pages.first().map(|p| (p.width, p.height));
        for (i, p) in self.pages.into_iter().enumerate() {
            if i > 0 {
                blocks.push(Block::PageBreak);
            }
            page_blocks(p.flow, &sizes, &mut blocks);
        }
        Doc { title: self.title, author: self.author, language: None, blocks, page, text_size: Some(sizes.body) }
    }
}

struct Sizes {
    body: f32,
    /// Heading sizes, biggest first.
    headings: Vec<f32>,
    /// OCR sizes are too noisy to copy.
    estimated: bool,
}

impl Sizes {
    fn new(content: &PdfContent) -> Self {
        let mut count: Vec<(i32, usize, usize)> = Vec::new();
        for seg in content.pages.iter().flat_map(|p| &p.flow).flat_map(|f| match f {
            Flow::Para { lines, .. } => lines.iter().collect::<Vec<_>>(),
            _ => Vec::new(),
        }) {
            let key = (seg.size * 2.0).round() as i32;
            let chars = seg.words.iter().map(|w| w.text.len()).sum();
            match count.iter_mut().find(|c| c.0 == key) {
                Some(c) => {
                    c.1 += chars;
                    c.2 += 1;
                }
                None => count.push((key, chars, 1)),
            }
        }
        let body = count.iter().max_by_key(|c| c.1).map_or(11.0, |c| c.0 as f32 / 2.0);
        let factor = if content.estimated { 1.35 } else { 1.13 };
        let mut headings: Vec<f32> = count.iter().map(|c| c.0 as f32 / 2.0).filter(|s| *s >= body * factor).collect();
        headings.sort_by(|a, b| b.total_cmp(a));
        headings.dedup_by(|b, a| *b > *a * 0.93);
        Self { body, headings, estimated: content.estimated }
    }

    fn level(&self, size: f32) -> Option<u8> {
        let smallest = self.headings.last()?;
        if size < smallest * 0.97 {
            return None;
        }
        let at = self.headings.iter().position(|h| size >= h * 0.93).unwrap_or(self.headings.len() - 1);
        Some(at.min(3) as u8 + 1)
    }
}

fn runs_of(lines: &[Seg], sizes: Option<&Sizes>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for line in lines {
        for (i, w) in line.words.iter().enumerate() {
            let before = runs.last().map_or("", |r| r.text.as_str()).to_string();
            let hyphenated = i == 0
                && before.ends_with('-')
                && before.chars().rev().nth(1).is_some_and(char::is_alphabetic)
                && w.text.starts_with(char::is_lowercase);
            if hyphenated {
                if let Some(last) = runs.last_mut() {
                    last.text.pop();
                }
            } else if !(w.glue && i > 0)
                && needs_space(&before, &w.text)
                && let Some(last) = runs.last_mut()
            {
                last.text.push(' ');
            }
            let raised = w.size < 0.8 * line.size && line.baseline - w.baseline > 0.15 * line.size;
            let size = sizes.filter(|s| !s.estimated && !raised && (w.size / s.body - 1.0).abs() > 0.08);
            let style = Style {
                bold: w.font.bold,
                italic: w.font.italic,
                code: w.font.mono,
                sup: raised,
                size: size.map(|_| (w.size * 2.0).round() / 2.0),
                color: w.font.color,
                ..Default::default()
            };
            push_run(&mut runs, Run { text: w.text.clone(), style, link: None });
        }
    }
    runs
}

fn grid_table(grid: Grid) -> Table {
    let header = grid.rows.first().is_some_and(|r| {
        let mut segs = r.iter().flat_map(|c| &c.1.lines).peekable();
        segs.peek().is_some() && segs.all(Seg::is_bold)
    });
    let cell = |c: super::tables::GridCell| Cell {
        blocks: vec![Block::Para { runs: runs_of(&c.lines, None), align: Align::Start }],
        colspan: c.colspan,
        rowspan: c.rowspan,
    };
    Table { rows: grid.rows.into_iter().map(|r| r.into_iter().map(|c| cell(c.1)).collect()).collect(), header }
}

/// A list being read, at the position of its markers.
struct OpenList {
    x: f32,
    ordered: bool,
    start: u32,
    items: Vec<Vec<Block>>,
}

/// Open lists, each inside the last item of the previous one.
type Lists = Vec<OpenList>;

fn page_blocks(flow: Vec<Flow>, sizes: &Sizes, out: &mut Vec<Block>) {
    let mut list = Lists::new();
    for f in flow {
        let (lines, column) = match f {
            Flow::Para { lines, column } => (lines, column),
            other => {
                flush_list(&mut list, out);
                out.push(match other {
                    Flow::Table(g) => Block::Table(grid_table(g)),
                    Flow::Picture(p) => Block::Image(Image {
                        size: Some((p.rect.w(), p.rect.h())),
                        data: Some(p.data),
                        kind: p.kind,
                        ..Default::default()
                    }),
                    Flow::Para { .. } => continue,
                });
                continue;
            }
        };
        let first = &lines[0];
        let text = lines.iter().map(Seg::text).collect::<Vec<_>>().join(" ");
        if let Some(level) = sizes.level(first.size)
            && lines.len() <= 4
            && text.chars().count() <= 240
            && text.chars().any(char::is_alphanumeric)
        {
            flush_list(&mut list, out);
            let mut runs = runs_of(&lines, None);
            runs.iter_mut().for_each(|r| r.style.bold = false);
            out.push(Block::Heading { level, runs });
            continue;
        }
        let mut runs = runs_of(&lines, Some(sizes));
        if let Some((number, rest)) = list_marker(&text) {
            let x = first.rect.x0;
            const SLACK: f32 = 6.0;
            while list.last().is_some_and(|l| l.x > x + SLACK) {
                close_last(&mut list, out);
            }
            let same = list.last().is_some_and(|l| (l.x - x).abs() <= SLACK);
            let follows = same
                && list.last().is_some_and(|l| match number {
                    Some(n) => l.ordered && n == l.start + l.items.len() as u32,
                    None => !l.ordered,
                });
            if same && !follows {
                close_last(&mut list, out);
            }
            drop_prefix(&mut runs, text.len() - rest.len());
            let item = vec![Block::Para { runs, align: Align::Start }];
            match list.last_mut().filter(|_| follows) {
                Some(l) => l.items.push(item),
                None => {
                    list.push(OpenList { x, ordered: number.is_some(), start: number.unwrap_or(1), items: vec![item] })
                }
            }
            continue;
        }
        flush_list(&mut list, out);
        out.push(Block::Para { runs, align: alignment(&lines, column) });
    }
    flush_list(&mut list, out);
}

fn flush_list(list: &mut Lists, out: &mut Vec<Block>) {
    while !list.is_empty() {
        close_last(list, out);
    }
}

fn close_last(list: &mut Lists, out: &mut Vec<Block>) {
    let Some(OpenList { ordered, start, mut items, .. }) = list.pop() else { return };
    let out = match list.last_mut().and_then(|parent| parent.items.last_mut()) {
        Some(item) => item,
        None => out,
    };
    // A single "3. Something" is more likely a numbered title: leave it as written.
    if ordered && items.len() == 1 {
        let mut blocks = items.remove(0);
        if let Some(Block::Para { runs, .. }) = blocks.first_mut() {
            match runs.first_mut() {
                Some(r) => r.text.insert_str(0, &format!("{start}. ")),
                None => runs.push(Run::plain(format!("{start}."))),
            }
        }
        out.extend(blocks);
    } else {
        out.push(Block::List { ordered, start, items });
    }
}

fn drop_prefix(runs: &mut Vec<Run>, mut bytes: usize) {
    while bytes > 0 && !runs.is_empty() {
        let n = runs[0].text.len();
        if n > bytes && runs[0].text.is_char_boundary(bytes) {
            runs[0].text.drain(..bytes);
            break;
        }
        bytes = bytes.saturating_sub(n);
        runs.remove(0);
    }
    if let Some(r) = runs.first_mut() {
        r.text = r.text.trim_start().to_string();
    }
}

fn alignment(lines: &[Seg], column: (f32, f32)) -> Align {
    let width = column.1 - column.0;
    let (left, right) = (lines[0].rect.x0 - column.0, column.1 - lines[0].rect.x1);
    if width < 100.0 || left < 0.08 * width {
        Align::Start
    } else if (left - right).abs() < 0.04 * width {
        Align::Center
    } else if right < 0.01 * width {
        Align::End
    } else {
        Align::Start
    }
}
