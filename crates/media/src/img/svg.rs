use super::source::MAX_PIXELS;
use byfiles_core::{ConvertError, Result};
use image::{DynamicImage, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::sync::LazyLock;

static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        db.set_sans_serif_family("Segoe UI");
        db.set_serif_family("Times New Roman");
        db.set_monospace_family("Consolas");
        db
    })
});

pub fn parse(bytes: &[u8]) -> Result<usvg::Tree> {
    let bad = |e: String| ConvertError::InvalidInput(e);
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            // Never touch files or addresses the drawing refers to.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &*FONTS,
    };
    let options = usvg::Options { font_family: "Segoe UI".into(), ..Default::default() };
    let utf16 = |read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|c| read(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        utf16(u16::from_le_bytes)
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        utf16(u16::from_be_bytes)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned()
    };
    usvg::Tree::from_str(&text, &options, &resolvers).map_err(|e| bad(e.to_string()))
}

/// Renders at `scale` pixels per SVG unit, reduced if the result would be unreasonably large.
pub fn render(tree: &usvg::Tree, scale: f32) -> Result<DynamicImage> {
    let (w, h) = (tree.size().width(), tree.size().height());
    let side = 16_000.0_f32;
    let budget = (MAX_PIXELS as f32 / 4.0 / (w * h)).sqrt();
    let scale = scale.min(side / w).min(side / h).min(budget);
    let (pw, ph) = ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
    let mut pixmap =
        tiny_skia::Pixmap::new(pw, ph).ok_or_else(|| ConvertError::InvalidInput("the drawing has no size".into()))?;
    let transform = tiny_skia::Transform::from_scale(pw as f32 / w, ph as f32 / h);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let mut data = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        data.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    let img = RgbaImage::from_raw(pw, ph, data).ok_or_else(|| ConvertError::Failed("SVG buffer".into()))?;
    Ok(DynamicImage::ImageRgba8(img))
}
