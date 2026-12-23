//! Safe wrapper over libwebp's encoder, which adds the lossy mode the pure Rust encoder lacks.
use byfiles_core::{ConvertError, Result};
use image::{DynamicImage, RgbaImage};
use libwebp_sys::*;
use std::ptr;

const MAX_SIDE: u32 = 16_383;

fn failed(what: &str) -> ConvertError {
    ConvertError::Failed(format!("WebP: {what}"))
}

pub fn check_side(w: u32, h: u32) -> Result<()> {
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(ConvertError::Unsupported(format!(
            "WebP is limited to {MAX_SIDE} pixels per side and the image is {w} x {h}"
        )));
    }
    Ok(())
}

/// `quality` None means lossless.
fn config(quality: Option<u8>) -> Result<WebPConfig> {
    let mut config = WebPConfig::new().map_err(|()| failed("configuration"))?;
    match quality {
        Some(q) => {
            config.quality = f32::from(q);
            config.method = 4;
        }
        None => {
            if unsafe { WebPConfigLosslessPreset(&mut config, 6) } == 0 {
                return Err(failed("configuration"));
            }
        }
    }
    Ok(config)
}

struct Picture(WebPPicture);

impl Picture {
    fn new(w: u32, h: u32, data: &[u8], channels: u32) -> Result<Self> {
        check_side(w, h)?;
        assert_eq!(data.len(), w as usize * h as usize * channels as usize);
        let mut pic = Picture(WebPPicture::new().map_err(|()| failed("picture"))?);
        pic.0.width = w as i32;
        pic.0.height = h as i32;
        pic.0.use_argb = 1;
        let stride = (w * channels) as i32;
        let ok = unsafe {
            if channels == 4 {
                WebPPictureImportRGBA(&mut pic.0, data.as_ptr(), stride)
            } else {
                WebPPictureImportRGB(&mut pic.0, data.as_ptr(), stride)
            }
        };
        if ok == 0 { Err(failed("out of memory")) } else { Ok(pic) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { WebPPictureFree(&mut self.0) }
    }
}

pub fn encode(img: &DynamicImage, quality: Option<u8>) -> Result<Vec<u8>> {
    let config = config(quality)?;
    let (w, h) = (img.width(), img.height());
    let mut pic = if img.color().has_alpha() {
        Picture::new(w, h, img.to_rgba8().as_raw(), 4)?
    } else {
        Picture::new(w, h, img.to_rgb8().as_raw(), 3)?
    };
    unsafe {
        let mut writer = std::mem::MaybeUninit::<WebPMemoryWriter>::uninit();
        WebPMemoryWriterInit(writer.as_mut_ptr());
        let mut writer = writer.assume_init();
        pic.0.writer = Some(WebPMemoryWrite);
        pic.0.custom_ptr = ptr::from_mut(&mut writer).cast();
        let ok = WebPEncode(&config, &mut pic.0) != 0;
        let out = if ok && !writer.mem.is_null() {
            Ok(std::slice::from_raw_parts(writer.mem, writer.size).to_vec())
        } else {
            Err(failed("the image could not be encoded"))
        };
        WebPMemoryWriterClear(&mut writer);
        out
    }
}

pub struct Animation {
    encoder: *mut WebPAnimEncoder,
    config: WebPConfig,
    size: (u32, u32),
    time: i32,
}

impl Animation {
    /// `loops` 0 means forever.
    pub fn new(w: u32, h: u32, quality: Option<u8>, loops: u32) -> Result<Self> {
        check_side(w, h)?;
        let config = config(quality)?;
        let encoder = unsafe {
            let mut options = std::mem::MaybeUninit::<WebPAnimEncoderOptions>::uninit();
            if WebPAnimEncoderOptionsInitInternal(options.as_mut_ptr(), WEBP_MUX_ABI_VERSION as i32) == 0 {
                return Err(failed("version mismatch"));
            }
            let mut options = options.assume_init();
            options.anim_params.loop_count = loops.min(65_535) as i32;
            WebPAnimEncoderNewInternal(w as i32, h as i32, &options, WEBP_MUX_ABI_VERSION as i32)
        };
        if encoder.is_null() {
            return Err(failed("out of memory"));
        }
        Ok(Self { encoder, config, size: (w, h), time: 0 })
    }

    pub fn add(&mut self, frame: &RgbaImage, millis: u32) -> Result<()> {
        if frame.dimensions() != self.size {
            return Err(failed("frames of different sizes"));
        }
        let mut pic = Picture::new(self.size.0, self.size.1, frame.as_raw(), 4)?;
        let ok = unsafe { WebPAnimEncoderAdd(self.encoder, &mut pic.0, self.time, &self.config) };
        self.time = self.time.saturating_add(millis.min(600_000) as i32);
        if ok == 0 { Err(failed("a frame could not be encoded")) } else { Ok(()) }
    }

    pub fn finish(self) -> Result<Vec<u8>> {
        unsafe {
            // A null frame sets how long the last one stays.
            WebPAnimEncoderAdd(self.encoder, ptr::null_mut(), self.time, ptr::null());
            let mut data = WebPData::default();
            let ok = WebPAnimEncoderAssemble(self.encoder, &mut data) != 0;
            let out = if ok && !data.bytes.is_null() {
                Ok(std::slice::from_raw_parts(data.bytes, data.size).to_vec())
            } else {
                Err(failed("the animation could not be assembled"))
            };
            WebPDataClear(&mut data);
            out
        }
    }
}

impl Drop for Animation {
    fn drop(&mut self) {
        unsafe { WebPAnimEncoderDelete(self.encoder) }
    }
}
