use super::tiff_pages::{self, TiffPage};
use super::{color, decode_error, heif, svg, wic};
use crate::ffmpeg::Ffmpeg;
use byfiles_core::{ConvertError, ConvertOptions, JobCtx, Result};
use fast_image_resize::{ResizeOptions, Resizer};
use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Enough for any camera; stops decompression bombs before they allocate.
pub const MAX_PIXELS: u64 = 300_000_000;
const MAX_SIDE: u32 = 100_000;
const MAX_ALLOC: u64 = 3 << 30;
const MAX_FILE: u64 = 2 << 30;

pub fn check_size(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 {
        return Err(ConvertError::InvalidInput("the image has no pixels".into()));
    }
    if w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(ConvertError::InvalidInput(format!("the image is too large ({w} x {h})")));
    }
    Ok(())
}

pub fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    limits
}

/// What the bytes really are; the extension is only trusted for SVG.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Raster(ImageFormat),
    Heic,
    Avif,
    Svg,
}

pub struct Page {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    /// Still to be applied to `image`.
    pub orientation: Orientation,
    pub dpi: Option<f32>,
}

impl Page {
    fn plain(image: DynamicImage) -> Self {
        Self { image, icc: None, exif: None, orientation: Orientation::NoTransforms, dpi: None }
    }
}

pub struct Source {
    path: PathBuf,
    bytes: Vec<u8>,
    kind: Kind,
    tiff: Vec<TiffPage>,
    ffmpeg: Arc<Ffmpeg>,
}

impl Source {
    pub fn open(path: &Path, ffmpeg: Arc<Ffmpeg>) -> Result<Self> {
        let len = std::fs::metadata(path)?.len();
        if len > MAX_FILE {
            return Err(ConvertError::InvalidInput("the file is too large".into()));
        }
        let bytes = std::fs::read(path)?;
        let kind = sniff(&bytes, path)?;
        let tiff = match kind {
            Kind::Raster(ImageFormat::Tiff) => tiff_pages::scan(&bytes),
            _ => Vec::new(),
        };
        Ok(Self { path: path.into(), bytes, kind, tiff, ffmpeg })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn pages(&self) -> usize {
        self.tiff.len().max(1)
    }

    pub fn is_svg(&self) -> bool {
        self.kind == Kind::Svg
    }

    pub fn is_jpeg(&self) -> bool {
        self.kind == Kind::Raster(ImageFormat::Jpeg)
    }

    /// Whether the pixels already went through lossy compression.
    pub fn is_lossy(&self) -> bool {
        match self.kind {
            Kind::Heic | Kind::Avif | Kind::Raster(ImageFormat::Jpeg) => true,
            Kind::Raster(ImageFormat::WebP) => {
                !self.bytes[..self.bytes.len().min(4096)].windows(4).any(|w| w == b"VP8L")
            }
            _ => false,
        }
    }

    pub fn gif(&self) -> Option<Result<GifDecoder<Cursor<&[u8]>>>> {
        (self.kind == Kind::Raster(ImageFormat::Gif)).then(|| {
            let mut d = GifDecoder::new(Cursor::new(&self.bytes[..])).map_err(decode_error)?;
            check_size(d.dimensions().0, d.dimensions().1)?;
            d.set_limits(limits()).map_err(decode_error)?;
            Ok(d)
        })
    }

    pub fn webp(&self) -> Option<Result<WebPDecoder<Cursor<&[u8]>>>> {
        (self.kind == Kind::Raster(ImageFormat::WebP)).then(|| {
            let d = WebPDecoder::new(Cursor::new(&self.bytes[..])).map_err(decode_error)?;
            check_size(d.dimensions().0, d.dimensions().1)?;
            Ok(d)
        })
    }

    pub fn is_animated(&self) -> bool {
        match (self.gif(), self.webp()) {
            (Some(Ok(gif)), _) => gif.into_frames().take(2).filter(|f| f.is_ok()).count() == 2,
            (_, Some(Ok(webp))) => webp.has_animation(),
            _ => false,
        }
    }

    /// The page as stored, before orientation and resizing.
    pub fn load(&mut self, index: usize, ctx: &JobCtx) -> Result<Page> {
        let page = match self.kind {
            Kind::Svg => Page::plain(svg::render(&svg::parse(&self.bytes)?, 1.0)?),
            Kind::Heic | Kind::Avif => self.load_heif(ctx)?,
            Kind::Raster(format) => {
                if let Some(page) = self.tiff.get(index) {
                    tiff_pages::point_header_at(&mut self.bytes, page);
                }
                let mut page = match load_raster(&self.bytes, format) {
                    // CMYK or unusual TIFFs and the like, which Windows may still read.
                    Err(e @ ConvertError::Unsupported(_)) if self.tiff.len() <= 1 => match wic::decode(&self.bytes) {
                        Ok(d) => Page { icc: d.icc, ..Page::plain(d.image) },
                        Err(_) => return Err(e),
                    },
                    other => other?,
                };
                page.dpi = match self.tiff.get(index) {
                    Some(tiff) => tiff.dpi,
                    None => stored_dpi(&self.bytes, format),
                };
                page
            }
        };
        Ok(color::sanitize(page))
    }

    /// Ready to encode: upright and within the requested size.
    pub fn page(&mut self, index: usize, o: &ConvertOptions, icon: bool, ctx: &JobCtx) -> Result<Page> {
        if self.kind == Kind::Svg {
            let tree = svg::parse(&self.bytes)?;
            let (w, h) = (tree.size().width(), tree.size().height());
            let mut scale = o.dpi.unwrap_or(96) as f32 / 96.0;
            if icon {
                scale = 256.0 / w.max(h);
            }
            let limit = |max: Option<u32>, side: f32| max.map_or(f32::MAX, |m| m as f32 / side);
            let scale = scale.min(limit(o.max_width, w)).min(limit(o.max_height, h));
            return Ok(Page::plain(svg::render(&tree, scale)?));
        }
        let mut page = self.load(index, ctx)?;
        ctx.check()?;
        page.image.apply_orientation(page.orientation);
        page.orientation = Orientation::NoTransforms;
        if let Some((w, h)) = shrink_to(page.image.width(), page.image.height(), o) {
            page.image = resize(&page.image, w, h)?;
        }
        if o.strip_metadata {
            page = color::into_srgb(page);
            page.exif = None;
        }
        Ok(page)
    }

    pub fn svg_at_width(&self, width: u32) -> Result<Page> {
        let tree = svg::parse(&self.bytes)?;
        Ok(Page::plain(svg::render(&tree, width as f32 / tree.size().width())?))
    }

    pub fn svg_size(&self) -> Result<(f32, f32)> {
        let tree = svg::parse(&self.bytes)?;
        Ok((tree.size().width(), tree.size().height()))
    }

    fn heif_through_ffmpeg(&self, alpha: bool, ctx: &JobCtx) -> Result<Vec<u8>> {
        let Some(joined) = heif::join_extents(&self.bytes) else {
            return self.ffmpeg.decode_still(&self.path, alpha, ctx);
        };
        let dir = tempfile::Builder::new().prefix("byfiles-").tempdir()?;
        let copy = dir.path().join("image.heif");
        std::fs::write(&copy, joined)?;
        self.ffmpeg.decode_still(&copy, alpha, ctx)
    }

    fn load_heif(&self, ctx: &JobCtx) -> Result<Page> {
        let exif = exif::Reader::new().read_from_container(&mut Cursor::new(&self.bytes)).ok().map(|e| {
            let mut raw = e.buf().to_vec();
            // The container's own rotation is what counts and the decoder has applied it.
            let _ = Orientation::remove_from_exif_chunk(&mut raw);
            raw
        });
        let alpha_only = heif::with_alpha_as_primary(&self.bytes);
        let (image, icc) = match wic::decode(&self.bytes) {
            Ok(d) => {
                // Windows ignores the transparency, which is stored as a second picture.
                let image = match alpha_only.and_then(|bytes| wic::decode(&bytes).ok()) {
                    Some(alpha) => heif::merge(&d.image, &alpha.image),
                    None => d.image,
                };
                (image, d.icc)
            }
            Err(wic_error) => match self.heif_through_ffmpeg(alpha_only.is_some(), ctx) {
                Ok(png) => {
                    let page = load_raster(&png, ImageFormat::Png)?;
                    (page.image, page.icc)
                }
                Err(ConvertError::Cancelled) => return Err(ConvertError::Cancelled),
                Err(ConvertError::InvalidInput(e)) => return Err(ConvertError::InvalidInput(e)),
                Err(_) if matches!(wic_error, ConvertError::EngineUnavailable(_)) => {
                    return Err(ConvertError::EngineUnavailable(missing_codec(self.kind).into()));
                }
                Err(_) => return Err(wic_error),
            },
        };
        Ok(Page { icc, exif, ..Page::plain(image) })
    }
}

fn missing_codec(kind: Kind) -> &'static str {
    if kind == Kind::Avif {
        "install \"AV1 Video Extension\" and \"HEIF Image Extensions\" from Microsoft Store to open AVIF"
    } else {
        "install \"HEIF Image Extensions\" and \"HEVC Video Extensions\" from Microsoft Store to open HEIC"
    }
}

fn load_raster(bytes: &[u8], format: ImageFormat) -> Result<Page> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (w, h) = decoder.dimensions();
    check_size(w, h)?;
    if decoder.total_bytes() > MAX_ALLOC {
        return Err(ConvertError::InvalidInput("the image is too large".into()));
    }
    let icc = if format == ImageFormat::Tiff {
        // The size limits `image` sets make it lose the profile of small pictures.
        tiff::decoder::Decoder::new(Cursor::new(bytes))
            .and_then(|mut d| d.get_tag_u8_vec(tiff::tags::Tag::IccProfile))
            .ok()
    } else {
        decoder.icc_profile().ok().flatten()
    };
    let mut exif = decoder.exif_metadata().ok().flatten();
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    if let Some(raw) = &mut exif {
        let _ = Orientation::remove_from_exif_chunk(raw);
    }
    let image = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    let image = match image {
        // No target here stores floating point.
        DynamicImage::ImageRgb32F(_) => DynamicImage::ImageRgb16(image.into_rgb16()),
        DynamicImage::ImageRgba32F(_) => DynamicImage::ImageRgba16(image.into_rgba16()),
        other => other,
    };
    Ok(Page { image, icc, exif, orientation, dpi: None })
}

fn sniff(bytes: &[u8], path: &Path) -> Result<Kind> {
    if bytes.get(4..8) == Some(b"ftyp") {
        let len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let brands = bytes.get(8..len.min(bytes.len())).unwrap_or_default();
        let has = |b: &[u8]| brands.chunks(4).any(|c| c == b);
        if has(b"avif") || has(b"avis") {
            return Ok(Kind::Avif);
        }
        if [b"heic", b"heix", b"heim", b"heis", b"hevc", b"mif1", b"msf1"].iter().any(|b| has(*b)) {
            return Ok(Kind::Heic);
        }
    }
    if let Ok(format) = image::guess_format(bytes)
        && matches!(
            format,
            ImageFormat::Jpeg
                | ImageFormat::Png
                | ImageFormat::Gif
                | ImageFormat::WebP
                | ImageFormat::Tiff
                | ImageFormat::Bmp
                | ImageFormat::Ico
        )
    {
        return Ok(Kind::Raster(format));
    }
    let svg_name = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if svg_name || bytes[..bytes.len().min(65536)].windows(4).any(|w| w == b"<svg") {
        return Ok(Kind::Svg);
    }
    Err(ConvertError::InvalidInput("it is not a known image".into()))
}

/// Resolution written in the file. Cameras write a meaningless 72, so low values are ignored.
fn stored_dpi(bytes: &[u8], format: ImageFormat) -> Option<f32> {
    let be = |at: usize, len: usize| Some(bytes.get(at..at + len)?.iter().fold(0u32, |a, b| a << 8 | u32::from(*b)));
    let dpi = match format {
        ImageFormat::Jpeg if bytes.get(6..11) == Some(b"JFIF\0") => match bytes.get(13)? {
            1 => be(14, 2)? as f32,
            2 => be(14, 2)? as f32 * 2.54,
            _ => return None,
        },
        ImageFormat::Png => {
            let at = bytes[..bytes.len().min(65536)].windows(4).position(|w| w == b"pHYs")? + 4;
            (bytes.get(at + 8)? == &1).then_some(be(at, 4)? as f32 * 0.0254)?
        }
        _ => return None,
    };
    Some(dpi)
}

/// The smaller size that satisfies the limits, or None when it already fits.
pub fn shrink_to(w: u32, h: u32, o: &ConvertOptions) -> Option<(u32, u32)> {
    let ratio = |max: Option<u32>, side: u32| max.map_or(1.0, |m| f64::from(m) / f64::from(side));
    let scale = ratio(o.max_width, w).min(ratio(o.max_height, h));
    let to = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (scale < 1.0).then(|| (to(w), to(h)))
}

pub fn resize(img: &DynamicImage, w: u32, h: u32) -> Result<DynamicImage> {
    let mut out = DynamicImage::new(w, h, img.color());
    // The default options premultiply alpha, which avoids dark halos.
    Resizer::new().resize(img, &mut out, &ResizeOptions::new()).map_err(|e| ConvertError::Failed(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_without_enlarging() {
        let o = |w, h| ConvertOptions { max_width: w, max_height: h, ..Default::default() };
        assert_eq!(shrink_to(400, 200, &o(Some(100), None)), Some((100, 50)));
        assert_eq!(shrink_to(400, 200, &o(Some(100), Some(20))), Some((40, 20)));
        assert_eq!(shrink_to(400, 200, &o(Some(4000), Some(200))), None);
        assert_eq!(shrink_to(4000, 1, &o(Some(10), None)), Some((10, 1)));
    }

    #[test]
    fn bombs_are_rejected() {
        assert!(check_size(90_000, 90_000).is_err());
        assert!(check_size(0, 1).is_err());
        assert!(check_size(12_000, 9_000).is_ok());
    }
}
