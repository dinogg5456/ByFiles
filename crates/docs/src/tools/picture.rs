//! Pictures written into a PDF.
use super::bad_pdf;
use crate::util::failed;
use byfiles_core::Result;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageEncoder};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

fn image_dict(width: u32, height: u32) -> Dictionary {
    dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => width as i64,
        "Height" => height as i64,
        "BitsPerComponent" => 8,
    }
}

/// Lossless: the compressed data of a PNG is also valid in a PDF.
fn lossless(raw: &[u8], width: u32, height: u32, channels: u8) -> Result<Stream> {
    let color = if channels == 1 { ExtendedColorType::L8 } else { ExtendedColorType::Rgb8 };
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, FilterType::Adaptive)
        .write_image(raw, width, height, color)
        .map_err(failed)?;
    let mut data = Vec::with_capacity(png.len());
    let mut rest = png.get(8..).unwrap_or_default();
    while let Some((head, tail)) = rest.split_at_checked(8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let Some(body) = tail.get(..len) else { break };
        if &head[4..] == b"IDAT" {
            data.extend_from_slice(body);
        }
        rest = tail.get(len + 4..).unwrap_or_default();
    }
    let mut dict = image_dict(width, height);
    dict.set("ColorSpace", if channels == 1 { "DeviceGray" } else { "DeviceRGB" });
    dict.set("Filter", "FlateDecode");
    dict.set(
        "DecodeParms",
        dictionary! { "Predictor" => 15, "Colors" => channels as i64, "BitsPerComponent" => 8, "Columns" => width as i64 },
    );
    Ok(Stream::new(dict, data).with_compression(false))
}

/// The profile, if it describes this many channels.
fn profile(pdf: &mut Document, icc: Option<Vec<u8>>, channels: u8) -> Option<Object> {
    let icc = icc?;
    let space: &[u8] = match channels {
        1 => b"GRAY",
        3 => b"RGB ",
        _ => b"CMYK",
    };
    if icc.get(16..20) != Some(space) {
        return None;
    }
    let mut s = Stream::new(dictionary! { "N" => channels as i64 }, icc);
    // Failing to compress only costs space.
    let _ = s.compress();
    let id = pdf.add_object(s);
    Some(Object::Array(vec!["ICCBased".into(), id.into()]))
}

/// Keeps every pixel, and transparency as a soft mask.
pub fn embed(pdf: &mut Document, img: DynamicImage, icc: Option<Vec<u8>>) -> Result<ObjectId> {
    let (w, h) = (img.width(), img.height());
    let mask = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let alpha: Vec<u8> = rgba.pixels().map(|p| p[3]).collect();
        if alpha.iter().any(|a| *a < 255) { Some(pdf.add_object(lossless(&alpha, w, h, 1)?)) } else { None }
    } else {
        None
    };
    let rgb = img.into_rgb8();
    let gray = icc.is_none() && rgb.pixels().all(|p| p[0] == p[1] && p[1] == p[2]);
    let mut stream = if gray {
        lossless(&rgb.pixels().map(|p| p[0]).collect::<Vec<_>>(), w, h, 1)?
    } else {
        lossless(rgb.as_raw(), w, h, 3)?
    };
    if let Some(space) = profile(pdf, icc, if gray { 1 } else { 3 }) {
        stream.dict.set("ColorSpace", space);
    }
    if let Some(mask) = mask {
        stream.dict.set("SMask", mask);
    }
    Ok(pdf.add_object(stream))
}

/// For photographs, where a lossless copy would be huge.
pub fn embed_lossy(pdf: &mut Document, img: &image::RgbImage, icc: Option<Vec<u8>>, quality: u8) -> Result<ObjectId> {
    let jpeg = crate::raster::jpeg(img, quality)?;
    let info = Jpeg::read(&jpeg).ok_or_else(|| failed("the picture could not be encoded"))?;
    Ok(info.embed(pdf, icc))
}

/// A JPEG that a PDF can hold as it is.
pub struct Jpeg {
    pub width: u32,
    pub height: u32,
    channels: u8,
    /// Written by Adobe programs, which store CMYK inverted.
    adobe: bool,
    /// Without what describes the camera, the place or other pictures inside.
    data: Vec<u8>,
}

impl Jpeg {
    pub fn read(s: &[u8]) -> Option<Self> {
        let mut out = Self { width: 0, height: 0, channels: 0, adobe: false, data: vec![0xFF, 0xD8] };
        if !s.starts_with(&[0xFF, 0xD8]) {
            return None;
        }
        let mut i = 2;
        loop {
            if *s.get(i)? != 0xFF {
                return None;
            }
            let marker = *s.get(i + 1)?;
            if marker == 0xFF {
                i += 1;
                continue;
            }
            if marker == 0xD9 {
                break;
            }
            let len = u16::from_be_bytes([*s.get(i + 2)?, *s.get(i + 3)?]) as usize;
            let body = s.get(i + 4..i + 2 + len.max(2))?;
            match marker {
                0xC0..=0xC2 => {
                    let n = |k: usize| Some(u16::from_be_bytes([*body.get(k)?, *body.get(k + 1)?]) as u32);
                    (out.height, out.width, out.channels) = (n(1)?, n(3)?, *body.get(5)?);
                    let ids: Vec<u8> = body.get(6..)?.chunks(3).map(|c| c[0]).collect();
                    if body[0] != 8 || ids == *b"RGB" {
                        return None;
                    }
                }
                // Lossless, arithmetic and hierarchical variants.
                0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
                0xEE => out.adobe |= body.starts_with(b"Adobe"),
                _ => {}
            }
            let mut end = i + 2 + len.max(2);
            if marker == 0xDA {
                // The picture itself, up to a marker that is not part of it.
                while end < s.len() && !(s[end] == 0xFF && !matches!(s.get(end + 1), Some(0 | 0xD0..=0xD7) | None)) {
                    end += 1;
                }
            }
            if !matches!(marker, 0xE1..=0xED | 0xEF | 0xFE) {
                out.data.extend_from_slice(&s[i..end]);
            }
            i = end;
            // Cut short: readers show what there is.
            if marker == 0xDA && i >= s.len() {
                break;
            }
        }
        out.data.extend([0xFF, 0xD9]);
        (out.width > 0 && out.height > 0 && matches!(out.channels, 1 | 3 | 4)).then_some(out)
    }

    pub fn embed(self, pdf: &mut Document, icc: Option<Vec<u8>>) -> ObjectId {
        let mut dict = image_dict(self.width, self.height);
        let device = match self.channels {
            1 => "DeviceGray",
            3 => "DeviceRGB",
            _ => "DeviceCMYK",
        };
        dict.set("ColorSpace", profile(pdf, icc, self.channels).unwrap_or_else(|| device.into()));
        dict.set("Filter", "DCTDecode");
        if self.channels == 4 && self.adobe {
            dict.set("Decode", [1, 0].repeat(4).into_iter().map(Object::from).collect::<Vec<_>>());
        }
        pdf.add_object(Stream::new(dict, self.data).with_compression(false))
    }
}

/// Matrix that shows an image, stored with this orientation, upright in the rectangle.
pub fn placement(turn: Orientation, x: f32, y: f32, w: f32, h: f32) -> [f32; 6] {
    let m: [f32; 6] = match turn {
        Orientation::NoTransforms => [1., 0., 0., 1., 0., 0.],
        Orientation::FlipHorizontal => [-1., 0., 0., 1., 1., 0.],
        Orientation::Rotate180 => [-1., 0., 0., -1., 1., 1.],
        Orientation::FlipVertical => [1., 0., 0., -1., 0., 1.],
        Orientation::Rotate90 => [0., -1., 1., 0., 0., 1.],
        Orientation::Rotate270 => [0., 1., -1., 0., 1., 0.],
        Orientation::Rotate90FlipH => [0., -1., -1., 0., 1., 1.],
        Orientation::Rotate270FlipH => [0., 1., 1., 0., 0., 0.],
    };
    [m[0] * w, m[1] * h, m[2] * w, m[3] * h, m[4] * w + x, m[5] * h + y]
}

/// The smaller of a lossless and a JPEG copy.
pub fn embed_smallest(pdf: &mut Document, img: image::RgbImage) -> Result<ObjectId> {
    let lossy = embed_lossy(pdf, &img, None, 90)?;
    let exact = embed(pdf, DynamicImage::ImageRgb8(img), None)?;
    let size = |id| pdf.get_object(id).and_then(Object::as_stream).map(|s| s.content.len()).map_err(bad_pdf);
    let (keep, drop) = if size(exact)? <= size(lossy)? { (exact, lossy) } else { (lossy, exact) };
    pdf.objects.remove(&drop);
    Ok(keep)
}
