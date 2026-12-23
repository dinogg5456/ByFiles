use super::anim::{binarize_alpha, over_white};
use super::heif;
use super::source::{Page, Source, resize};
use super::{color, encode_error, webp};
use byfiles_core::{ConvertError, ConvertOptions, JobCtx, Result};
use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageEncoder, Rgba, RgbaImage, imageops};
use img_parts::{Bytes, ImageEXIF, ImageICC};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use tiff::encoder::{Compression, DeflateLevel, TiffEncoder, colortype};
use tiff::tags::Tag;

/// A JPEG segment holds at most 64 KiB.
const MAX_JPEG_EXIF: usize = 65_000;
const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

pub fn check_u16(w: u32, h: u32, name: &str) -> Result<()> {
    if w > 65_535 || h > 65_535 {
        return Err(ConvertError::Unsupported(format!(
            "{name} is limited to 65535 pixels per side and the image is {w} x {h}"
        )));
    }
    Ok(())
}

/// None is lossless: chosen explicitly with 100, or by default when nothing was lost before.
pub fn webp_quality(requested: Option<u8>, lossy_source: bool) -> Option<u8> {
    match requested {
        Some(100) => None,
        Some(q) => Some(q),
        None => lossy_source.then_some(85),
    }
}

pub fn jpeg(page: Page, quality: u8, w: impl Write) -> Result<()> {
    let page = Page { image: flatten(page.image), ..page };
    check_u16(page.image.width(), page.image.height(), "JPG")?;
    let mut enc = JpegEncoder::new_with_quality(w, quality);
    if let Some(icc) = page.icc {
        let _ = enc.set_icc_profile(icc);
    }
    if let Some(exif) = page.exif.filter(|e| e.len() <= MAX_JPEG_EXIF) {
        let _ = enc.set_exif_metadata(exif);
    }
    page.image.write_with_encoder(enc).map_err(encode_error)
}

pub fn png(page: &Page, w: impl Write) -> Result<()> {
    let mut enc = PngEncoder::new_with_quality(w, CompressionType::Default, FilterType::Adaptive);
    if let Some(icc) = &page.icc {
        let _ = enc.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &page.exif {
        let _ = enc.set_exif_metadata(exif.clone());
    }
    page.image.write_with_encoder(enc).map_err(encode_error)
}

pub fn still(page: Page, to: &str, o: &ConvertOptions, lossy: bool, out: &Path) -> Result<()> {
    let mut file = BufWriter::new(File::create(out)?);
    match to {
        "jpg" => jpeg(page, o.quality.unwrap_or(90), &mut file)?,
        "png" => png(&page, &mut file)?,
        "webp" => {
            let data = webp::encode(&page.image, webp_quality(o.quality, lossy))?;
            file.write_all(&with_webp_metadata(data, &page)?)?;
        }
        "avif" => file.write_all(&avif(page, o.quality.unwrap_or(75))?)?,
        "bmp" => {
            let img = flatten(color::into_srgb(page).image);
            img.write_with_encoder(BmpEncoder::new(&mut file)).map_err(encode_error)?;
        }
        "gif" => {
            check_u16(page.image.width(), page.image.height(), "GIF")?;
            let mut img = color::into_srgb(page).image.into_rgba8();
            binarize_alpha(&mut img);
            let (w, h) = img.dimensions();
            let mut enc = GifEncoder::new_with_speed(&mut file, 10);
            enc.encode(img.as_raw(), w, h, ExtendedColorType::Rgba8).map_err(encode_error)?;
        }
        "ico" => icon(page, &mut file)?,
        other => return Err(ConvertError::Unsupported(format!("writing {other}"))),
    }
    file.flush()?;
    Ok(())
}

/// Opaque RGB or gray with 8 bits, on white where it was transparent.
fn flatten(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return if img.color().has_color() { img.into_rgb8().into() } else { img.into_luma8().into() };
    }
    let mut rgba = img.into_rgba8();
    for p in rgba.pixels_mut() {
        let [r, g, b, a] = p.0;
        p.0 = [over_white(r, a), over_white(g, a), over_white(b, a), 255];
    }
    DynamicImage::ImageRgba8(rgba).into_rgb8().into()
}

fn with_webp_metadata(data: Vec<u8>, page: &Page) -> Result<Vec<u8>> {
    if page.icc.is_none() && page.exif.is_none() {
        return Ok(data);
    }
    let mut webp =
        img_parts::webp::WebP::from_bytes(Bytes::from(data)).map_err(|e| ConvertError::Failed(e.to_string()))?;
    webp.set_icc_profile(page.icc.clone().map(Bytes::from));
    webp.set_exif(page.exif.clone().map(Bytes::from));
    Ok(webp.encoder().bytes().to_vec())
}

fn avif(page: Page, quality: u8) -> Result<Vec<u8>> {
    let page = color::into_srgb(page);
    let (w, h) = (page.image.width() as usize, page.image.height() as usize);
    let speed = match w * h {
        0..1_000_000 => 6,
        1_000_000..5_000_000 => 8,
        _ => 9,
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).div_ceil(2);
    let mut enc = ravif::Encoder::new()
        .with_quality(f32::from(quality))
        .with_alpha_quality(f32::from(quality).max(80.0))
        .with_speed(speed)
        .with_num_threads(Some(threads));
    if let Some(exif) = page.exif {
        enc = enc.with_exif(exif);
    }
    let failed = |e: ravif::Error| ConvertError::Failed(format!("AVIF: {e}"));
    let encoded = if page.image.color().has_alpha() {
        let img = page.image.into_rgba8();
        let px: Vec<rgb::RGBA8> = img.pixels().map(|p| p.0.into()).collect();
        enc.encode_rgba(ravif::Img::new(&px, w, h)).map_err(failed)?
    } else {
        let img = page.image.into_rgb8();
        let px: Vec<rgb::RGB8> = img.pixels().map(|p| p.0.into()).collect();
        enc.encode_rgb(ravif::Img::new(&px, w, h)).map_err(failed)?
    };
    Ok(heif::join_extents(&encoded.avif_file).unwrap_or(encoded.avif_file))
}

/// Square icon with the usual sizes, up to the first one that holds the whole image.
fn icon(page: Page, w: impl Write) -> Result<()> {
    let img = color::into_srgb(page).image.into_rgba8();
    let side = img.width().max(img.height());
    let last = ICON_SIZES.iter().position(|&s| s >= side).unwrap_or(ICON_SIZES.len() - 1);
    let img = DynamicImage::ImageRgba8(img);
    let mut frames = Vec::new();
    for &size in &ICON_SIZES[..=last] {
        let fit = |s: u32| ((f64::from(s) * f64::from(size) / f64::from(side)).round() as u32).max(1);
        let scaled = resize(&img, fit(img.width()), fit(img.height()))?.into_rgba8();
        let mut canvas = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
        let (x, y) = ((size - scaled.width()) / 2, (size - scaled.height()) / 2);
        imageops::replace(&mut canvas, &scaled, i64::from(x), i64::from(y));
        let frame = IcoFrame::as_png(canvas.as_raw(), size, size, ExtendedColorType::Rgba8);
        frames.push(frame.map_err(encode_error)?);
    }
    IcoEncoder::new(w).encode_images(&frames).map_err(encode_error)
}

fn tiff_error(e: tiff::TiffError) -> ConvertError {
    match e {
        tiff::TiffError::IoError(e) => ConvertError::Io(e),
        e => ConvertError::Failed(e.to_string()),
    }
}

/// One TIFF with every selected page.
pub fn tiff(src: &mut Source, pages: &[usize], o: &ConvertOptions, out: &Path, ctx: &JobCtx) -> Result<()> {
    let mut enc = TiffEncoder::new(BufWriter::new(File::create(out)?))
        .map_err(tiff_error)?
        .with_compression(Compression::Deflate(DeflateLevel::Balanced));
    for (n, &index) in pages.iter().enumerate() {
        ctx.check()?;
        let page = src.page(index, o, false, ctx)?;
        ctx.check()?;
        ctx.progress(0.05 + 0.9 * n as f32 / pages.len() as f32, "converting");
        let (w, h) = (page.image.width(), page.image.height());
        macro_rules! write {
            ($color:ty, $data:expr) => {{
                let mut image = enc.new_image::<$color>(w, h).map_err(tiff_error)?;
                if let Some(dpi) = page.dpi.filter(|d| (1.0..20_000.0).contains(d)) {
                    let value = tiff::encoder::Rational { n: (dpi * 100.0).round() as u32, d: 100 };
                    image.resolution(tiff::tags::ResolutionUnit::Inch, value);
                }
                if let Some(icc) = &page.icc {
                    image.encoder().write_tag(Tag::IccProfile, &icc[..]).map_err(tiff_error)?;
                }
                image.write_data($data).map_err(tiff_error)?;
            }};
        }
        match &page.image {
            DynamicImage::ImageLuma8(i) => write!(colortype::Gray8, i.as_raw()),
            DynamicImage::ImageLuma16(i) => write!(colortype::Gray16, i.as_raw()),
            DynamicImage::ImageRgb8(i) => write!(colortype::RGB8, i.as_raw()),
            DynamicImage::ImageRgb16(i) => write!(colortype::RGB16, i.as_raw()),
            DynamicImage::ImageRgba16(i) => write!(colortype::RGBA16, i.as_raw()),
            DynamicImage::ImageLumaA16(i) => {
                let i = DynamicImage::ImageLumaA16(i.clone()).into_rgba16();
                write!(colortype::RGBA16, i.as_raw());
            }
            other => write!(colortype::RGBA8, other.to_rgba8().as_raw()),
        }
    }
    Ok(())
}
