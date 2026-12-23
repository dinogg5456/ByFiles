//! Areas marked by the user on the pages as they see them: signing, redacting and cropping.
use super::pages::flatten;
use super::stamp::{area, draw, numbers, op};
use super::{JobCtxPart, bad_pdf, picture};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use byfiles_core::{Area, ConvertError, Result};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use lopdf::Document;
use std::io::Cursor;

fn bad(text: impl Into<String>) -> ConvertError {
    ConvertError::InvalidOption(text.into())
}

/// Checks the areas and groups them by page, from zero.
pub fn by_page(areas: &[Area], total: usize) -> Result<Vec<Vec<Area>>> {
    // Rounding in the interface may go a hair past the edge.
    const SLACK: f32 = 0.002;
    if areas.is_empty() {
        return Err(bad("no area was marked"));
    }
    let mut out = vec![Vec::new(); total];
    for a in areas {
        let page = (a.page as usize).checked_sub(1).and_then(|i| out.get_mut(i));
        let Some(page) = page else {
            return Err(bad(format!("page {}: the document has {total} page(s)", a.page)));
        };
        let starts = [a.x, a.y].iter().all(|v| (-SLACK..1.0).contains(v));
        let sizes = [a.width, a.height].iter().all(|v| *v > 0.0 && *v <= 1.0 + SLACK);
        if !starts || !sizes || a.x + a.width > 1.0 + SLACK || a.y + a.height > 1.0 + SLACK {
            return Err(bad(format!("an area of page {} is empty or leaves the page", a.page)));
        }
        let (x, y) = (a.x.max(0.0), a.y.max(0.0));
        page.push(Area { page: a.page, x, y, width: a.width.min(1.0 - x), height: a.height.min(1.0 - y) });
    }
    Ok(out)
}

fn signature(text: &str) -> Result<DynamicImage> {
    const MAX_BYTES: usize = 20 << 20;
    const MAX_SIDE: u32 = 10_000;
    let text = text.trim();
    let text = match text.strip_prefix("data:") {
        Some(rest) => rest.split_once(";base64,").ok_or_else(|| bad("the signature is not a base64 picture"))?.1,
        None => text,
    };
    if text.len() > MAX_BYTES * 4 / 3 {
        return Err(bad("the signature picture is bigger than 20 MB"));
    }
    let text: String = text.split_whitespace().collect();
    let data = BASE64_STANDARD.decode(text).map_err(|_| bad("the signature is not a base64 picture"))?;
    let mut reader = ImageReader::with_format(Cursor::new(data), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| bad(format!("the signature is not a valid PNG: {e}")))?;
    if img.color().has_alpha() && img.to_rgba8().pixels().all(|p| p[3] == 0) {
        return Err(bad("the signature is empty"));
    }
    // Far more than any printer shows for something this size on a page.
    Ok(if img.width().max(img.height()) > 3000 {
        img.resize(3000, 3000, image::imageops::FilterType::Lanczos3)
    } else {
        img
    })
}

pub fn sign(pdf: &mut Document, image: &str, areas: &[Area], ctx: &JobCtxPart) -> Result<()> {
    let pages = flatten(pdf)?;
    let areas = by_page(areas, pages.len())?;
    let img = signature(image)?;
    let shape = img.width() as f32 / img.height() as f32;
    let id = picture::embed(pdf, img, None)?;
    for (n, (page, areas)) in pages.iter().zip(areas).enumerate() {
        ctx.step(n, pages.len(), "converting")?;
        if areas.is_empty() {
            continue;
        }
        let view = area(pdf, *page, 0);
        let mut operations = vec![op("cm", numbers(&view.matrix))];
        for a in areas {
            let (w, h) = (a.width * view.width, a.height * view.height);
            let (iw, ih) = if w / h > shape { (h * shape, h) } else { (w, w / shape) };
            let x = a.x * view.width + (w - iw) / 2.0;
            let y = (1.0 - a.y - a.height) * view.height + (h - ih) / 2.0;
            operations.extend([
                op("q", vec![]),
                op("cm", numbers(&[iw, 0.0, 0.0, ih, x, y])),
                op("Do", vec!["ByfilesSign".into()]),
                op("Q", vec![]),
            ]);
        }
        draw(pdf, *page, operations, vec![("XObject", "ByfilesSign", id.into())])?;
    }
    Ok(())
}

/// Only changes what is shown: the content outside stays in the file, and anyone can bring it back.
pub fn crop(pdf: &mut Document, sides: [f32; 4], chosen: &[usize]) -> Result<()> {
    if !sides.iter().all(|s| (0.0..=0.45).contains(s)) {
        return Err(bad("each side can lose from 0 to 45 %"));
    }
    let [left, top, right, bottom] = sides;
    let pages = flatten(pdf)?;
    for &i in chosen {
        let view = area(pdf, pages[i], 0);
        let (w, h) = (view.width * (1.0 - left - right), view.height * (1.0 - top - bottom));
        // The smallest page the standard allows.
        if w < 3.0 || h < 3.0 {
            return Err(bad(format!("nothing would be left of page {}", i + 1)));
        }
        let (x, y) = (left * view.width, bottom * view.height);
        let m = view.matrix;
        let at = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        let (a, b) = (at(x, y), at(x + w, y + h));
        let page = pdf.get_dictionary_mut(pages[i]).map_err(bad_pdf)?;
        page.set("CropBox", numbers(&[a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]));
    }
    Ok(())
}
