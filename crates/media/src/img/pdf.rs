use super::encode::{jpeg, png};
use super::source::{Page, Source, resize, shrink_to};
use super::{color, encode_error};
use byfiles_core::{ConvertError, ConvertOptions, JobCtx, Result};
use image::metadata::Orientation;
use image::{DynamicImage, GenericImageView, GrayImage, ImageFormat};
use img_parts::{Bytes, ImageEXIF};
use pdf_writer::types::Predictor;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use std::io::Cursor;

const DEFAULT_DPI: f32 = 150.0;
const SVG_DPI: f32 = 300.0;
/// The largest page the format allows, in points.
const MAX_SIDE: f32 = 14_400.0;
const MIN_SIDE: f32 = 3.0;

enum Data {
    Jpeg(Vec<u8>),
    /// PNG-filtered zlib stream.
    Flate(Vec<u8>),
}

struct Picture {
    data: Data,
    width: u32,
    height: u32,
    gray: bool,
    alpha: Option<Vec<u8>>,
    icc: Option<Vec<u8>>,
    /// Applied by the page instead of touching the pixels.
    orientation: Orientation,
    /// Points.
    page: (f32, f32),
}

pub fn build(src: &mut Source, pages: &[usize], o: &ConvertOptions, ctx: &JobCtx) -> Result<Vec<u8>> {
    let mut pdf = Pdf::new();
    let (catalog, tree) = (Ref::new(1), Ref::new(2));
    let mut next = 3;
    let mut alloc = || {
        next += 1;
        Ref::new(next - 1)
    };
    let mut kids = Vec::new();
    for (n, &index) in pages.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.05 + 0.9 * n as f32 / pages.len() as f32, "converting");
        let pic = picture(src, index, o, ctx)?;
        ctx.check()?;
        let (page_id, content_id, image_id) = (alloc(), alloc(), alloc());
        kids.push(page_id);

        let mut page = pdf.page(page_id);
        page.parent(tree).media_box(Rect::new(0.0, 0.0, pic.page.0, pic.page.1)).contents(content_id);
        page.resources().x_objects().pair(Name(b"Im"), image_id);
        page.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform(placement(pic.orientation, pic.page.0, pic.page.1));
        content.x_object(Name(b"Im"));
        content.restore_state();
        pdf.stream(content_id, &content.finish());

        let mask_id = pic.alpha.as_ref().map(|_| alloc());
        let icc_id = pic.icc.as_ref().map(|_| alloc());
        let (bytes, flate) = match &pic.data {
            Data::Jpeg(b) => (b, false),
            Data::Flate(b) => (b, true),
        };
        let (w, h) = (pic.width as i32, pic.height as i32);
        let mut image = pdf.image_xobject(image_id, bytes);
        image.width(w).height(h).bits_per_component(8);
        match (icc_id, pic.gray) {
            (Some(id), _) => image.color_space().icc_based(id),
            (None, true) => image.color_space().device_gray(),
            (None, false) => image.color_space().device_rgb(),
        }
        if let Some(id) = mask_id {
            image.s_mask(id);
        }
        if flate {
            image.filter(Filter::FlateDecode);
            let colors = if pic.gray { 1 } else { 3 };
            image.decode_parms().predictor(Predictor::PngOptimum).colors(colors).columns(w);
        } else {
            image.filter(Filter::DctDecode);
        }
        image.finish();

        if let (Some(id), Some(alpha)) = (mask_id, &pic.alpha) {
            let mut mask = pdf.image_xobject(id, alpha);
            mask.width(w).height(h).bits_per_component(8);
            mask.color_space().device_gray();
            mask.filter(Filter::FlateDecode);
            mask.decode_parms().predictor(Predictor::PngOptimum).colors(1).columns(w);
        }
        if let (Some(id), Some(icc)) = (icc_id, &pic.icc) {
            pdf.icc_profile(id, icc).n(if pic.gray { 1 } else { 3 });
        }
    }
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).count(kids.len() as i32).kids(kids);
    Ok(pdf.finish())
}

fn picture(src: &mut Source, index: usize, o: &ConvertOptions, ctx: &JobCtx) -> Result<Picture> {
    if src.is_svg() {
        let (w, h) = src.svg_size()?;
        let dpi = o.dpi.map_or(SVG_DPI, |d| d as f32);
        let opts = ConvertOptions { dpi: Some(dpi as u32), ..o.clone() };
        let page = src.page(index, &opts, false, ctx)?;
        return encode(page, false, o, page_size(w, h, 96.0));
    }
    let page = src.load(index, ctx)?;
    // A stored 72 or 96 is a placeholder in most photos, not a real measure.
    let stored = page.dpi.filter(|d| (100.0..=1200.0).contains(d));
    let dpi = o.dpi.map(|d| d as f32).or(stored).unwrap_or(DEFAULT_DPI);
    let turned = page.orientation.to_exif() >= 5;
    let (w, h) = page.image.dimensions();
    let (w, h) = if turned { (h, w) } else { (w, h) };
    let shrink = shrink_to(w, h, o);
    let (w, h) = shrink.unwrap_or((w, h));
    let size = page_size(w as f32, h as f32, dpi);

    if src.is_jpeg() && shrink.is_none() && o.quality.is_none() && jpeg_channels(src.bytes()) != Some(4) {
        let mut data = src.bytes().to_vec();
        if o.strip_metadata {
            let mut parts = img_parts::jpeg::Jpeg::from_bytes(Bytes::from(data))
                .map_err(|e| ConvertError::InvalidInput(e.to_string()))?;
            parts.set_exif(None);
            // XMP, IPTC and comments. ICC (APP2) and Adobe (APP14) define the colours.
            for marker in [0xE1, 0xED, 0xFE] {
                parts.remove_segments_by_marker(marker);
            }
            data = parts.encoder().bytes().to_vec();
        }
        let gray = jpeg_channels(&data) == Some(1);
        return Ok(Picture {
            data: Data::Jpeg(data),
            width: page.image.width(),
            height: page.image.height(),
            icc: page.icc.filter(|_| gray != page.image.color().has_color()),
            gray,
            alpha: None,
            orientation: page.orientation,
            page: size,
        });
    }

    let mut page = page;
    page.image.apply_orientation(page.orientation);
    page.orientation = Orientation::NoTransforms;
    if let Some((w, h)) = shrink {
        page.image = resize(&page.image, w, h)?;
    }
    encode(page, src.is_lossy(), o, size)
}

fn encode(mut page: Page, lossy: bool, o: &ConvertOptions, size: (f32, f32)) -> Result<Picture> {
    page.exif = None;
    let (width, height) = page.image.dimensions();
    let alpha = if page.image.color().has_alpha() {
        let a: Vec<u8> = page.image.to_rgba8().pixels().map(|p| p.0[3]).collect();
        if a.iter().all(|&a| a == 255) {
            None
        } else {
            let mask = GrayImage::from_raw(width, height, a).ok_or_else(|| ConvertError::Failed("mask".into()))?;
            Some(png_stream(&mask.into())?)
        }
    } else {
        None
    };
    let gray = !page.image.color().has_color();
    // The mask carries the transparency, so colours must stay as they are, not on white.
    page.image = if gray { page.image.into_luma8().into() } else { page.image.into_rgb8().into() };
    if page.icc.as_ref().is_some_and(|_| gray) {
        page = color::into_srgb(page);
        page.image = page.image.into_luma8().into();
    }
    let icc = page.icc.clone();
    let quality = o.quality.filter(|q| *q < 100).or((lossy && o.quality.is_none()).then_some(92));
    let data = match quality {
        Some(q) if width <= 65_535 && height <= 65_535 => {
            let mut out = Vec::new();
            jpeg(Page { icc: None, ..page }, q, &mut out)?;
            Data::Jpeg(out)
        }
        _ => Data::Flate(png_stream(&page.image)?),
    };
    Ok(Picture { data, width, height, gray, alpha, icc, orientation: Orientation::NoTransforms, page: size })
}

/// A PNG's compressed data is exactly what FlateDecode with a PNG predictor expects.
fn png_stream(img: &DynamicImage) -> Result<Vec<u8>> {
    let mut file = Vec::new();
    let page = Page { image: img.clone(), icc: None, exif: None, orientation: Orientation::NoTransforms, dpi: None };
    png(&page, Cursor::new(&mut file))?;
    debug_assert_eq!(image::guess_format(&file).map_err(encode_error)?, ImageFormat::Png);
    let mut stream = Vec::with_capacity(file.len());
    let mut at = 8;
    while let Some(head) = file.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if &head[4..] == b"IDAT" {
            stream.extend_from_slice(&file[at + 8..at + 8 + len]);
        }
        at += len + 12;
    }
    Ok(stream)
}

fn page_size(w: f32, h: f32, dpi: f32) -> (f32, f32) {
    let (w, h) = (w * 72.0 / dpi, h * 72.0 / dpi);
    let scale = (MAX_SIDE / w.max(h)).min(1.0);
    ((w * scale).max(MIN_SIDE), (h * scale).max(MIN_SIDE))
}

/// Matrix that draws the unit square image over the page, turned as EXIF asks.
fn placement(orientation: Orientation, w: f32, h: f32) -> [f32; 6] {
    match orientation.to_exif() {
        2 => [-w, 0.0, 0.0, h, w, 0.0],
        3 => [-w, 0.0, 0.0, -h, w, h],
        4 => [w, 0.0, 0.0, -h, 0.0, h],
        5 => [0.0, -h, -w, 0.0, w, h],
        6 => [0.0, -h, w, 0.0, 0.0, h],
        7 => [0.0, h, w, 0.0, 0.0, 0.0],
        8 => [0.0, h, -w, 0.0, w, 0.0],
        _ => [w, 0.0, 0.0, h, 0.0, 0.0],
    }
}

/// Number of colour channels in the frame header.
fn jpeg_channels(bytes: &[u8]) -> Option<u8> {
    let mut at = 2;
    loop {
        while bytes.get(at)? != &0xff {
            at += 1;
        }
        while bytes.get(at)? == &0xff {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return bytes.get(at + 7).copied(),
            0x01 | 0xd0..=0xd8 => {}
            0xd9 | 0xda => return None,
            _ => at += usize::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a corner of the stored image (PDF image space has its origin at the bottom left)
    /// lands on the page must match what turning the pixels gives.
    #[test]
    fn placement_matches_pixel_orientation() {
        for exif in 1..=8 {
            let orientation = Orientation::from_exif(exif).unwrap();
            let mut img = DynamicImage::new_luma8(3, 2);
            // Marks the stored top left corner.
            img.as_mut_luma8().unwrap().put_pixel(0, 0, image::Luma([255]));
            img.as_mut_luma8().unwrap().put_pixel(2, 0, image::Luma([100]));
            img.apply_orientation(orientation);
            let (w, h) = (img.width() as f32, img.height() as f32);
            let m = placement(orientation, w, h);
            for (value, x, y) in [(255, 0.5 / 3.0, 0.75), (100, 2.5 / 3.0, 0.75)] {
                let px = m[0] * x + m[2] * y + m[4];
                let py = m[1] * x + m[3] * y + m[5];
                let found = img.to_luma8().get_pixel(px as u32, (h - py) as u32).0[0];
                assert_eq!(found, value, "orientation {exif}");
            }
        }
    }

    #[test]
    fn huge_pages_are_capped() {
        let (w, h) = page_size(100_000.0, 50_000.0, 72.0);
        assert!((w - 14_400.0).abs() < 0.01 && (h - 7_200.0).abs() < 0.01);
        assert_eq!(page_size(150.0, 300.0, 150.0), (72.0, 144.0));
    }
}
