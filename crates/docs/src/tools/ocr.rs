use super::font::{Font, encode_invisible, invisible};
use super::pages::flatten;
use super::stamp::{area, draw, numbers, op};
use super::{JobCtxPart, bad_pdf};
use crate::ocr::{OcrResult, Recognizer};
use crate::pdf::flow::{OCR_DPI, metrics};
use crate::pdf::{PdfDoc, Rect};
use crate::util::{failed, invalid};
use byfiles_core::{ConvertError, JobCtx, Result};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

const K: f32 = 72.0 / OCR_DPI;

/// Invisible text over each page that has none.
pub fn add_layer(doc: &PdfDoc, pdf: &mut Document, language: Option<&str>, ctx: &JobCtxPart) -> Result<()> {
    let engine = Recognizer::new(language)?;
    let pages = flatten(pdf)?;
    let mut font = None;
    let mut done = 0;
    let mut wanted = 0;
    for (i, page) in pages.iter().enumerate() {
        ctx.step(i, pages.len(), "ocr")?;
        if !doc.read_page(i, false)?.needs_ocr() {
            continue;
        }
        wanted += 1;
        let found = engine.recognize(&doc.render_dpi(i, OCR_DPI)?)?;
        if found.lines.is_empty() {
            continue;
        }
        done += 1;
        let font = match font {
            Some(f) => f,
            None => *font.insert(invisible(pdf)?),
        };
        let a = area(pdf, *page, found.turns);
        let mut operations = vec![op("cm", numbers(&a.matrix)), op("BT", vec![]), op("Tr", vec![3.into()])];
        // Pixels to the visible area; both cover the same page.
        let (kx, ky) = (a.width / found.width as f32, a.height / found.height as f32);
        for line in &found.lines {
            for w in line {
                let chars = w.text.chars().filter(|c| c.len_utf16() == 1).count() as f32;
                if chars == 0.0 || w.rect.w() <= 0.0 || w.rect.h() <= 0.0 {
                    continue;
                }
                let (size, baseline) = metrics(&w.text, &w.rect);
                let size = size * ky;
                let stretch = w.rect.w() * kx / (chars * 0.5 * size) * 100.0;
                operations.extend([
                    op("Tf", vec!["ByfilesOcr".into(), size.into()]),
                    op("Tz", vec![stretch.into()]),
                    op("Tm", numbers(&[1.0, 0.0, 0.0, 1.0, w.rect.x0 * kx, a.height - baseline * ky])),
                    // The blank separates words when copying.
                    op("Tj", vec![encode_invisible(&format!("{} ", w.text))]),
                ]);
            }
        }
        operations.push(op("ET", vec![]));
        draw(pdf, *page, operations, vec![("Font", "ByfilesOcr", font.into())])?;
    }
    if wanted == 0 {
        return Err(invalid("every page already has text"));
    }
    if done == 0 { Err(ConvertError::NoText) } else { Ok(()) }
}

/// Changes scanned pages for others with the recognised text, visible and in place, so that Word
/// makes editable paragraphs of them. Pages where nothing is read stay as they are.
pub fn replace_scans(
    doc: &PdfDoc,
    pdf: &mut Document,
    scans: &[usize],
    language: Option<&str>,
    ctx: &JobCtx,
) -> Result<()> {
    let engine = Recognizer::new(language)?;
    let pages = flatten(pdf)?;
    for (n, &i) in scans.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.1 * n as f32 / scans.len() as f32, "ocr");
        let found = engine.recognize(&doc.render_dpi(i, OCR_DPI)?)?;
        if found.lines.is_empty() {
            continue;
        }
        let (font, operations) = visible(pdf, &found)?;
        let data = Content { operations }.encode().map_err(failed)?;
        let content = pdf.add_object(Stream::new(Dictionary::new(), data));
        let page = pdf.get_dictionary_mut(pages[i]).map_err(bad_pdf)?;
        for key in ["Annots", "CropBox", "Rotate", "StructParents", "Group"] {
            page.remove(key.as_bytes());
        }
        let size = [0.0, 0.0, found.width as f32 * K, found.height as f32 * K];
        page.set("MediaBox", numbers(&size));
        page.set("Contents", content);
        page.set("Resources", dictionary! { "Font" => dictionary! { "F" => font } });
    }
    Ok(())
}

fn visible(pdf: &mut Document, found: &OcrResult) -> Result<(Object, Vec<Operation>)> {
    let lines: Vec<(String, Rect)> = found
        .lines
        .iter()
        .map(|l| {
            let text = l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            (text, l.iter().skip(1).fold(l[0].rect, |r, w| r.union(&w.rect)))
        })
        .collect();
    let all: String = lines.iter().map(|l| l.0.as_str()).collect();
    let font = Font::embed(pdf, &all)?;
    let mut out = vec![op("BT", vec![])];
    let height = found.height as f32 * K;
    for (text, r) in &lines {
        let (size, baseline) = metrics(text, r);
        // Whole half points, so that neighbouring lines share a size.
        let size = ((size * K * 2.0).round() / 2.0).max(4.0);
        let stretch = (r.w() * K / font.width(text, size).max(0.1) * 100.0).clamp(50.0, 200.0);
        out.extend([
            op("Tf", vec!["F".into(), size.into()]),
            op("Tz", vec![stretch.into()]),
            op("Tm", numbers(&[1.0, 0.0, 0.0, 1.0, r.x0 * K, height - baseline * K])),
            op("Tj", vec![font.encode(text)]),
        ]);
    }
    out.push(op("ET", vec![]));
    Ok((font.id.into(), out))
}
