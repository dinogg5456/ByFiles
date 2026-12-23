//! ICC handling: profiles are kept where the target can hold them, otherwise pixels go to sRGB.
use super::source::Page;
use image::{ColorType, DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, RgbImage, RgbaImage};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};

/// Drops profiles that do not describe the decoded pixels (CMYK, damaged, gray for RGB).
pub fn sanitize(mut page: Page) -> Page {
    let Some(profile) = page.icc.as_deref().and_then(|b| ColorProfile::new_from_slice(b).ok()) else {
        page.icc = None;
        return page;
    };
    match (profile.color_space, page.image.color().has_color()) {
        (DataColorSpace::Rgb, true) | (DataColorSpace::Gray, false) => {}
        (DataColorSpace::Rgb, false) => {
            page.image = match page.image.color() {
                ColorType::La8 => DynamicImage::ImageRgba8(page.image.into_rgba8()),
                ColorType::L16 => DynamicImage::ImageRgb16(page.image.into_rgb16()),
                ColorType::La16 => DynamicImage::ImageRgba16(page.image.into_rgba16()),
                _ => DynamicImage::ImageRgb8(page.image.into_rgb8()),
            }
        }
        _ => page.icc = None,
    }
    page
}

pub fn into_srgb(mut page: Page) -> Page {
    let Some(icc) = page.icc.take() else { return page };
    let Ok(profile) = ColorProfile::new_from_slice(&icc) else { return page };
    if profile.color_space == DataColorSpace::Rgb && is_srgb(&profile) {
        return page;
    }
    if let Some(img) = convert(&page.image, &profile) {
        page.image = img;
    }
    page
}

/// Most files embed some flavour of sRGB; leaving those pixels alone avoids rounding noise.
fn is_srgb(profile: &ColorProfile) -> bool {
    let steps = (0..=255u8).step_by(51);
    let grid: Vec<u8> = steps
        .clone()
        .flat_map(|r| steps.clone().flat_map(move |g| (0..=255u8).step_by(51).flat_map(move |b| [r, g, b])))
        .collect();
    let mut out = vec![0; grid.len()];
    profile
        .create_transform_8bit(Layout::Rgb, &ColorProfile::new_srgb(), Layout::Rgb, TransformOptions::default())
        .is_ok_and(|t| t.transform(&grid, &mut out).is_ok())
        && grid.iter().zip(&out).all(|(a, b)| a.abs_diff(*b) <= 2)
}

fn convert(img: &DynamicImage, profile: &ColorProfile) -> Option<DynamicImage> {
    let srgb = ColorProfile::new_srgb();
    let opts = TransformOptions::default();
    let (w, h) = (img.width(), img.height());
    let size = |n: usize| w as usize * h as usize * n;
    macro_rules! run {
        ($make:ident, $src:expr, $zero:expr, $from:expr, $to:expr, $channels:expr) => {{
            let mut out = vec![$zero; size($channels)];
            profile.$make($from, &srgb, $to, opts).ok()?.transform($src, &mut out).ok()?;
            out
        }};
    }
    Some(match img {
        DynamicImage::ImageLuma8(i) => {
            let i: &GrayImage = i;
            let out = run!(create_transform_8bit, i.as_raw(), 0u8, Layout::Gray, Layout::Rgb, 3);
            DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, out)?)
        }
        DynamicImage::ImageLumaA8(i) => {
            let i: &GrayAlphaImage = i;
            let out = run!(create_transform_8bit, i.as_raw(), 0u8, Layout::GrayAlpha, Layout::Rgba, 4);
            DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, out)?)
        }
        DynamicImage::ImageLuma16(i) => {
            let out = run!(create_transform_16bit, i.as_raw(), 0u16, Layout::Gray, Layout::Rgb, 3);
            DynamicImage::ImageRgb16(ImageBuffer::from_raw(w, h, out)?)
        }
        DynamicImage::ImageLumaA16(i) => {
            let out = run!(create_transform_16bit, i.as_raw(), 0u16, Layout::GrayAlpha, Layout::Rgba, 4);
            DynamicImage::ImageRgba16(ImageBuffer::from_raw(w, h, out)?)
        }
        DynamicImage::ImageRgb8(i) => {
            let out = run!(create_transform_8bit, i.as_raw(), 0u8, Layout::Rgb, Layout::Rgb, 3);
            DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, out)?)
        }
        DynamicImage::ImageRgba8(i) => {
            let out = run!(create_transform_8bit, i.as_raw(), 0u8, Layout::Rgba, Layout::Rgba, 4);
            DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, out)?)
        }
        DynamicImage::ImageRgb16(i) => {
            let out = run!(create_transform_16bit, i.as_raw(), 0u16, Layout::Rgb, Layout::Rgb, 3);
            DynamicImage::ImageRgb16(ImageBuffer::from_raw(w, h, out)?)
        }
        DynamicImage::ImageRgba16(i) => {
            let out = run!(create_transform_16bit, i.as_raw(), 0u16, Layout::Rgba, Layout::Rgba, 4);
            DynamicImage::ImageRgba16(ImageBuffer::from_raw(w, h, out)?)
        }
        _ => return None,
    })
}
