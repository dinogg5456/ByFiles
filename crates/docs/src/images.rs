//! Pictures as input: decoding, through Windows when the Rust decoders do not reach.
use crate::util::{failed, invalid, read_file};
use byfiles_core::{ConvertError, Family, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage, RgbaImage};
use std::io::Cursor;
use std::path::Path;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Variant::{VT_UI2, VT_UI4};
use windows::core::{PCWSTR, w};

/// A picture as it comes from the file.
pub struct Source {
    pub image: DynamicImage,
    /// How to turn `image` to see it upright.
    pub turn: Orientation,
    pub icc: Option<Vec<u8>>,
    /// The file itself, when it is a JPEG.
    pub jpeg: Option<Vec<u8>>,
    /// Compressed with losses, so another copy may be too.
    pub lossy: bool,
    /// A small copy of another page, which viewers do not count as one.
    pub reduced: bool,
}

type Each<'a> = &'a mut (dyn FnMut(Source) -> Result<()> + Send);

/// Every page of the picture, upright (only TIFF has more than one).
pub fn load(path: &Path, format: &str) -> Result<Vec<RgbImage>> {
    let mut out = Vec::new();
    each_frame(path, format, &mut |mut f| {
        f.image.apply_orientation(f.turn);
        out.push(on_white(f.image));
        Ok(())
    })?;
    Ok(out)
}

/// One at a time, since a scanned book may not fit in memory.
pub fn each_frame(path: &Path, format: &str, each: Each) -> Result<()> {
    if !byfiles_core::format_by_id(format).is_some_and(|f| f.family == Family::Image) || format == "svg" {
        return Err(ConvertError::Unsupported(format!("{format}: not a picture that can be read")));
    }
    let data = read_file(path)?;
    if matches!(format, "heic" | "avif" | "tiff" | "ico") {
        return std::thread::scope(|s| {
            s.spawn(|| wic(&data, format, each)).join().unwrap_or_else(|_| Err(failed("the image decoder crashed")))
        });
    }
    let mut reader = ImageReader::new(Cursor::new(&data)).with_guessed_format()?;
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut limits = Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(invalid)?;
    let turn = decoder.orientation().map_err(invalid)?;
    let icc = decoder.icc_profile().ok().flatten();
    let image = DynamicImage::from_decoder(decoder).map_err(invalid)?;
    let lossy = jpeg || (format == "webp" && !data.windows(4).take(4096).any(|w| w == b"VP8L"));
    each(Source { image, turn, icc, jpeg: jpeg.then_some(data), lossy, reduced: false })
}

/// Transparency becomes white, as on paper.
pub fn on_white(img: DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    let rgba = img.into_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let a = p[3] as u32;
        image::Rgb([0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a)) / 255) as u8))
    })
}

/// Runs on its own thread, which owns its COM apartment.
fn wic(data: &[u8], format: &str, each: Each) -> Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: balances the initialisation below on the same thread.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: plain COM calls on interfaces kept alive by their wrappers; buffers match strides.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(failed)?;
        let _com = Apartment;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        let stream = factory.CreateStream().map_err(failed)?;
        stream.InitializeFromMemory(data).map_err(failed)?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| no_codec(e, format))?;
        let frames = decoder.GetFrameCount().map_err(invalid)?.min(5000);
        let read = |i: u32| -> windows::core::Result<Option<Source>> {
            let frame = decoder.GetFrame(i)?;
            let conv = factory.CreateFormatConverter()?;
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let (mut w, mut h) = (0, 0);
            conv.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w as u64 * h as u64 > 250_000_000 {
                return Ok(None);
            }
            let mut buf = vec![0u8; w as usize * h as usize * 4];
            conv.CopyPixels(std::ptr::null(), w * 4, &mut buf)?;
            buf.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
            let opaque = buf.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
            // Windows turns HEIC and AVIF pictures itself, but not TIFF.
            let turn = if format == "tiff" { orientation(&frame) } else { Orientation::NoTransforms };
            let reduced = format == "tiff" && tag(&frame, w!("/ifd/{ushort=254}")).is_some_and(|t| t & 1 == 1);
            Ok(RgbaImage::from_raw(w, h, buf).map(|img| {
                let img = DynamicImage::ImageRgba8(img);
                let image = if opaque { DynamicImage::ImageRgb8(img.into_rgb8()) } else { img };
                Source { image, turn, icc: None, jpeg: None, lossy: matches!(format, "heic" | "avif"), reduced }
            }))
        };
        let mut any = false;
        // An icon holds the same picture in several sizes: the biggest is enough.
        let wanted = if format == "ico" { biggest(&decoder, frames)..biggest(&decoder, frames) + 1 } else { 0..frames };
        for i in wanted {
            if let Some(frame) = read(i).map_err(|e| no_codec(e, format))? {
                any = true;
                each(frame)?;
            }
        }
        if any { Ok(()) } else { Err(invalid("the image has no readable pages")) }
    }
}

fn no_codec(e: windows::core::Error, format: &str) -> ConvertError {
    const NO_CODEC: [u32; 2] = [0x88982F50, 0xC00D5212];
    let extension = match format {
        "heic" => "HEIF Image Extensions",
        "avif" => "AV1 Video Extension",
        _ => return invalid(e),
    };
    if NO_CODEC.contains(&(e.code().0 as u32)) {
        ConvertError::EngineUnavailable(format!(
            "install \"{extension}\" from the Microsoft Store to read {}",
            format.to_uppercase()
        ))
    } else {
        invalid(e)
    }
}

unsafe fn biggest(decoder: &IWICBitmapDecoder, frames: u32) -> u32 {
    let width = |i: u32| {
        let (mut w, mut h) = (0, 0);
        // SAFETY: plain COM calls; the pointers live through them.
        let _ = unsafe { decoder.GetFrame(i).and_then(|f| f.GetSize(&mut w, &mut h)) };
        w
    };
    (0..frames).max_by_key(|i| width(*i)).unwrap_or(0)
}

fn orientation(frame: &IWICBitmapFrameDecode) -> Orientation {
    let tag = tag(frame, w!("/ifd/{ushort=274}")).unwrap_or(1);
    Orientation::from_exif(tag as u8).unwrap_or(Orientation::NoTransforms)
}

fn tag(frame: &IWICBitmapFrameDecode, name: PCWSTR) -> Option<u32> {
    // SAFETY: the type of the variant is checked before reading it.
    unsafe {
        let mut v = PROPVARIANT::default();
        frame.GetMetadataQueryReader().and_then(|r| r.GetMetadataByName(name, &mut v)).ok()?;
        let v = &v.Anonymous.Anonymous;
        match v.vt {
            VT_UI2 => Some(v.Anonymous.uiVal.into()),
            VT_UI4 => Some(v.Anonymous.ulVal),
            _ => None,
        }
    }
}
