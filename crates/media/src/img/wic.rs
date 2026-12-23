//! HEIC/AVIF (and anything else Windows can read) through the Windows Imaging Component.
use super::source::check_size;
use byfiles_core::{ConvertError, Result};
use image::{DynamicImage, ImageBuffer, RgbImage, RgbaImage};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::GUID;

pub struct Decoded {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
}

struct ComGuard(bool);

impl ComGuard {
    /// If the thread already uses another apartment model, COM is usable and not ours to close.
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

/// Component not found, component failed to start, Media Foundation codec not found, class not
/// registered: all mean that a codec extension is missing, not that the file is bad.
fn is_missing_codec(code: i32) -> bool {
    matches!(code as u32, 0x8898_2F50 | 0x8898_2F8B | 0xC00D_5212 | 0x8004_0154)
}

pub fn decode(bytes: &[u8]) -> Result<Decoded> {
    let _com = ComGuard::new();
    unsafe { decode_inner(bytes) }.map_err(|e| match e {
        Failure::Convert(e) => e,
        Failure::Windows(e) if is_missing_codec(e.code().0) => ConvertError::EngineUnavailable(e.message()),
        Failure::Windows(e) => ConvertError::InvalidInput(e.message()),
    })
}

enum Failure {
    Windows(windows::core::Error),
    Convert(ConvertError),
}

impl From<windows::core::Error> for Failure {
    fn from(e: windows::core::Error) -> Self {
        Self::Windows(e)
    }
}

const ALPHA: &[GUID] = &[
    GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA,
    GUID_WICPixelFormat32bppRGBA,
    GUID_WICPixelFormat32bppPRGBA,
    GUID_WICPixelFormat64bppRGBA,
    GUID_WICPixelFormat64bppPRGBA,
];

const DEEP: &[GUID] = &[GUID_WICPixelFormat48bppRGB, GUID_WICPixelFormat64bppRGBA, GUID_WICPixelFormat64bppPRGBA];

unsafe fn decode_inner(bytes: &[u8]) -> std::result::Result<Decoded, Failure> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        check_size(w, h).map_err(Failure::Convert)?;
        let format = frame.GetPixelFormat()?;
        let alpha = ALPHA.contains(&format);
        let deep = DEEP.contains(&format);
        let (target, pixel) = if deep { (GUID_WICPixelFormat64bppRGBA, 8) } else { (GUID_WICPixelFormat32bppRGBA, 4) };
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&frame, &target, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let stride = w * pixel;
        let mut data = vec![0u8; stride as usize * h as usize];
        // In bands, because a single buffer is limited to 4 GiB.
        let band = (64 << 20) / stride.max(1);
        let band = band.clamp(1, h.max(1));
        for (n, chunk) in data.chunks_mut(band as usize * stride as usize).enumerate() {
            let rect = WICRect {
                X: 0,
                Y: (n as u32 * band) as i32,
                Width: w as i32,
                Height: (chunk.len() / stride as usize) as i32,
            };
            converter.CopyPixels(&rect, stride, chunk)?;
        }
        let icc = color_profile(&factory, &frame);
        let bad = || Failure::Convert(ConvertError::Failed("WIC buffer".into()));
        let image = if deep {
            let data: Vec<u16> = data.as_chunks().0.iter().map(|b| u16::from_ne_bytes(*b)).collect();
            let img = DynamicImage::ImageRgba16(ImageBuffer::from_raw(w, h, data).ok_or_else(bad)?);
            if alpha { img } else { DynamicImage::ImageRgb16(img.into_rgb16()) }
        } else if alpha {
            DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, data).ok_or_else(bad)?)
        } else {
            let rgb = data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            DynamicImage::ImageRgb8(RgbImage::from_raw(w, h, rgb).ok_or_else(bad)?)
        };
        Ok(Decoded { image, icc })
    }
}

unsafe fn color_profile(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<Vec<u8>> {
    unsafe {
        let mut count = 0;
        frame.GetColorContexts(&mut [], &mut count).ok()?;
        let mut contexts: Vec<Option<IWICColorContext>> =
            (0..count.min(8)).map(|_| factory.CreateColorContext().ok()).collect();
        frame.GetColorContexts(&mut contexts, &mut count).ok()?;
        for context in contexts.iter().flatten() {
            if context.GetType().ok()? != WICColorContextProfile {
                continue;
            }
            let mut len = 0;
            let _ = context.GetProfileBytes(&mut [], &mut len);
            let mut bytes = vec![0; len as usize];
            if len > 0 && context.GetProfileBytes(&mut bytes, &mut len).is_ok() {
                return Some(bytes);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_codecs_are_told_apart_from_bad_files() {
        assert!(is_missing_codec(0x88982F50u32 as i32));
        assert!(is_missing_codec(0xC00D5212u32 as i32));
        assert!(!is_missing_codec(0x88982F60u32 as i32));
        assert_eq!(decode(b"nothing").err().unwrap().code(), "engineUnavailable");
    }
}
