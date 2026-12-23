//! Smaller PDFs: pictures at the resolution they are seen, no duplicates and packed objects.
use super::pages::flatten;
use super::{JobCtxPart, hash};
use byfiles_core::Result;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, GrayImage, ImageFormat, RgbImage, imageops};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;

pub fn run(pdf: &mut Document, quality: u8, ctx: &JobCtxPart) -> Result<()> {
    let pages = flatten(pdf)?;
    let target = match quality {
        0..=30 => 96.0,
        31..=50 => 120.0,
        51..=75 => 150.0,
        76..=90 => 200.0,
        _ => 300.0,
    };
    let mut sizes = HashMap::new();
    for (n, page) in pages.iter().enumerate() {
        ctx.step(n, pages.len() * 4, "reading")?;
        measure(pdf, *page, &mut sizes);
    }
    let images: Vec<ObjectId> = pdf
        .objects
        .iter()
        .filter(|(_, o)| o.as_stream().is_ok_and(|s| name_is(&s.dict, b"Subtype", b"Image")))
        .map(|(id, _)| *id)
        .collect();
    for (n, id) in images.iter().enumerate() {
        ctx.step(images.len() + n * 2, images.len() * 4, "converting")?;
        shrink(pdf, *id, sizes.get(id).copied(), target, quality);
    }
    for page in &pages {
        if let Ok(p) = pdf.get_dictionary_mut(*page) {
            p.remove(b"Thumb");
            p.remove(b"PieceInfo");
        }
    }
    unify(pdf);
    pdf.prune_objects();
    ctx.step(9, 10, "writing")?;
    pdf.compress();
    Ok(())
}

fn name_is(d: &Dictionary, key: &[u8], value: &[u8]) -> bool {
    d.get(key).and_then(Object::as_name).is_ok_and(|n| n == value)
}

type Matrix = [f32; 6];

fn product(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

/// Largest size, in points, at which each image is drawn.
fn measure(pdf: &Document, page: ObjectId, out: &mut HashMap<ObjectId, (f32, f32)>) {
    let Ok(dict) = pdf.get_dictionary(page) else { return };
    let resources = dict.get_deref(b"Resources", pdf).and_then(Object::as_dict).ok();
    walk(pdf, &pdf.get_page_content(page), resources, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], out, 0);
}

fn walk(
    pdf: &Document,
    content: &[u8],
    resources: Option<&Dictionary>,
    start: Matrix,
    out: &mut HashMap<ObjectId, (f32, f32)>,
    depth: u8,
) {
    let Ok(content) = Content::decode(content) else { return };
    let objects = resources.and_then(|r| r.get_deref(b"XObject", pdf).and_then(Object::as_dict).ok());
    let mut now = start;
    let mut saved = Vec::new();
    for o in &content.operations {
        match o.operator.as_str() {
            "q" => saved.push(now),
            "Q" => now = saved.pop().unwrap_or(now),
            "cm" => {
                let v: Vec<f32> = o.operands.iter().filter_map(|x| x.as_float().ok()).collect();
                if let Ok(m) = Matrix::try_from(v) {
                    now = product(&m, &now);
                }
            }
            "Do" => {
                let name = o.operands.first().and_then(|n| n.as_name().ok());
                let Some(id) = name.and_then(|n| objects?.get(n).ok()?.as_reference().ok()) else { continue };
                let Ok(s) = pdf.get_object(id).and_then(Object::as_stream) else { continue };
                if name_is(&s.dict, b"Subtype", b"Image") {
                    let (w, h) = (now[0].hypot(now[1]), now[2].hypot(now[3]));
                    let e = out.entry(id).or_insert((0.0, 0.0));
                    *e = (e.0.max(w), e.1.max(h));
                } else if name_is(&s.dict, b"Subtype", b"Form") && depth < 6 {
                    let m = s.dict.get_deref(b"Matrix", pdf).and_then(Object::as_array).ok();
                    let m: Vec<f32> = m.into_iter().flatten().filter_map(|x| x.as_float().ok()).collect();
                    let m = Matrix::try_from(m).map_or(now, |m| product(&m, &now));
                    let own = s.dict.get_deref(b"Resources", pdf).and_then(Object::as_dict).ok();
                    if let Ok(data) = s.get_plain_content() {
                        walk(pdf, &data, own.or(resources), m, out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Components per pixel of the colour spaces that JPEG can hold unchanged.
fn channels(pdf: &Document, d: &Dictionary) -> Option<u8> {
    match d.get_deref(b"ColorSpace", pdf).ok()? {
        Object::Name(n) => match n.as_slice() {
            b"DeviceRGB" | b"CalRGB" => Some(3),
            b"DeviceGray" | b"CalGray" => Some(1),
            _ => None,
        },
        Object::Array(a) => match a.first()?.as_name().ok()? {
            b"ICCBased" => {
                let n = pdf.dereference(a.get(1)?).ok()?.1.as_stream().ok()?.dict.get(b"N").ok()?.as_i64().ok()?;
                [1, 3].contains(&n).then_some(n as u8)
            }
            b"CalRGB" => Some(3),
            b"CalGray" => Some(1),
            _ => None,
        },
        _ => None,
    }
}

fn decode(pdf: &Document, s: &Stream) -> Option<DynamicImage> {
    let d = &s.dict;
    let int = |k: &[u8]| d.get_deref(k, pdf).and_then(Object::as_i64).ok();
    let (w, h) = (u32::try_from(int(b"Width")?).ok()?, u32::try_from(int(b"Height")?).ok()?);
    if w as u64 * h as u64 > 200_000_000 || int(b"BitsPerComponent") != Some(8) {
        return None;
    }
    // Colour keys and remapped values would not survive the losses.
    if d.has(b"Decode") || d.has(b"ImageMask") || d.get_deref(b"Mask", pdf).is_ok_and(|m| m.as_array().is_ok()) {
        return None;
    }
    let n = channels(pdf, d)?;
    let filters = s.filters().unwrap_or_default();
    if filters.as_slice() == [b"DCTDecode"] {
        let img = image::load_from_memory_with_format(&s.content, ImageFormat::Jpeg).ok()?;
        let same = img.color().channel_count() == n && (img.width(), img.height()) == (w, h);
        return same.then_some(img);
    }
    if !filters.iter().all(|f| [&b"FlateDecode"[..], b"LZWDecode"].contains(f)) {
        return None;
    }
    let limit = w as usize * h as usize * n as usize;
    let mut data = s.get_plain_content_with_limit(limit + (64 << 10) + limit / 8).ok()?;
    if data.len() < limit {
        return None;
    }
    data.truncate(limit);
    if n == 1 {
        GrayImage::from_raw(w, h, data).map(DynamicImage::ImageLuma8)
    } else {
        RgbImage::from_raw(w, h, data).map(DynamicImage::ImageRgb8)
    }
}

fn shrink(pdf: &mut Document, id: ObjectId, shown: Option<(f32, f32)>, target: f32, quality: u8) {
    let Ok(stream) = pdf.get_object(id).and_then(Object::as_stream) else { return };
    // Masks are handled together with their image.
    let Some(img) = decode(pdf, stream) else { return };
    let old = stream.content.len();
    let mask = stream.dict.get(b"SMask").and_then(Object::as_reference).ok();
    let (w, h) = (img.width(), img.height());
    // Unknown when it is not drawn by a page directly: leave its size alone.
    let scale = shown.filter(|s| s.0 > 0.0 && s.1 > 0.0).map_or(1.0, |s| {
        let dpi = (w as f32 / (s.0 / 72.0)).min(h as f32 / (s.1 / 72.0));
        if dpi > target * 1.15 { target / dpi } else { 1.0 }
    });
    let to = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let small = if scale < 1.0 { img.resize_exact(to(w), to(h), imageops::FilterType::Lanczos3) } else { img };
    let mut data = Vec::new();
    if small.write_with_encoder(JpegEncoder::new_with_quality(&mut data, quality.max(8))).is_err()
        || data.len() * 10 > old * 9
    {
        return;
    }
    if let Ok(s) = pdf.get_object_mut(id).and_then(Object::as_stream_mut) {
        s.dict.set("Width", small.width() as i64);
        s.dict.set("Height", small.height() as i64);
        s.dict.set("Filter", "DCTDecode");
        s.dict.remove(b"DecodeParms");
        s.set_content(data);
        s.allows_compression = false;
    }
    if scale < 1.0
        && let Some(mask) = mask
        && let Ok(s) = pdf.get_object(mask).and_then(Object::as_stream)
        && let Some(DynamicImage::ImageLuma8(m)) = decode(pdf, s)
    {
        let old = s.content.len();
        let (mw, mh) = (to(m.width()), to(m.height()));
        let m = imageops::resize(&m, mw, mh, imageops::FilterType::Triangle);
        let mut new = Stream::new(s.dict.clone(), m.into_raw());
        for key in [&b"Filter"[..], b"DecodeParms"] {
            new.dict.remove(key);
        }
        new.dict.set("Width", mw as i64);
        new.dict.set("Height", mh as i64);
        if new.compress().is_ok() && new.content.len() < old {
            pdf.objects.insert(mask, Object::Stream(new));
        }
    }
}

/// Identical streams (fonts and pictures of merged files) become one.
fn unify(pdf: &mut Document) {
    let mut first: HashMap<(u64, usize), Vec<ObjectId>> = HashMap::new();
    let mut same: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (id, o) in &pdf.objects {
        let Object::Stream(s) = o else { continue };
        if s.content.len() < 256 {
            continue;
        }
        let known = first.entry(hash(&s.content)).or_default();
        let twin = known.iter().find(|k| {
            pdf.get_object(**k).and_then(Object::as_stream).is_ok_and(|t| t.dict == s.dict && t.content == s.content)
        });
        match twin {
            Some(t) => {
                same.insert(*id, *t);
            }
            None => known.push(*id),
        }
    }
    if same.is_empty() {
        return;
    }
    let mut visit = |o: &mut Object| {
        let mut stack = vec![o];
        while let Some(o) = stack.pop() {
            match o {
                Object::Reference(id) => {
                    if let Some(t) = same.get(id) {
                        *id = *t;
                    }
                }
                Object::Array(a) => stack.extend(a),
                Object::Dictionary(d) => stack.extend(d.iter_mut().map(|x| x.1)),
                Object::Stream(s) => stack.extend(s.dict.iter_mut().map(|x| x.1)),
                _ => {}
            }
        }
    };
    pdf.objects.values_mut().for_each(&mut visit);
}
