//! GIF and WebP animations, frame by frame so memory does not grow with their length.
use super::source::{Source, resize, shrink_to};
use super::{decode_error, encode_error, webp};
use byfiles_core::{ConvertError, ConvertOptions, JobCtx, Result};
use image::codecs::gif::{GifEncoder, Repeat};
use image::metadata::LoopCount;
use image::{AnimationDecoder, Delay, DynamicImage, Frame, Frames, RgbaImage};
use std::io::{BufWriter, Write};
use std::path::Path;

/// Stops an endless file; an hour at 25 fps.
const MAX_FRAMES: usize = 90_000;

enum Output {
    Webp(webp::Animation),
    Gif(Box<GifEncoder<BufWriter<std::fs::File>>>),
}

pub fn convert(src: &Source, to: &str, o: &ConvertOptions, out: &Path, ctx: &JobCtx) -> Result<()> {
    let (frames, plays): (Frames, u32) = match (src.gif(), src.webp()) {
        (Some(gif), _) => {
            let gif = gif?;
            // Without this block a GIF plays once, but the decoder reports it as endless.
            let has_loop = src.bytes().windows(11).any(|w| w == b"NETSCAPE2.0" || w == b"ANIMEXTS1.0");
            let plays = match gif.loop_count() {
                _ if !has_loop => 1,
                LoopCount::Finite(n) => n.get().saturating_add(1),
                LoopCount::Infinite => 0,
            };
            (gif.into_frames(), plays)
        }
        (_, Some(webp)) => {
            let webp = webp?;
            let plays = match webp.loop_count() {
                LoopCount::Finite(n) => n.get(),
                LoopCount::Infinite => 0,
            };
            (webp.into_frames(), plays)
        }
        _ => return Err(ConvertError::Unsupported("the image is not animated".into())),
    };

    let mut output: Option<Output> = None;
    for (n, frame) in frames.enumerate().take(MAX_FRAMES) {
        ctx.check()?;
        let frame = match frame {
            Ok(frame) => frame,
            // A truncated animation keeps the frames that could be read.
            Err(_) if n > 0 => break,
            Err(e) => return Err(decode_error(e)),
        };
        // The number of frames is unknown while streaming.
        ctx.progress(0.05 + 0.85 * (1.0 - 1.0 / (1.0 + n as f32 / 40.0)), "converting");
        let (num, den) = frame.delay().numer_denom_ms();
        // Like browsers do with delays that are too short to be real.
        let millis = match num / den.max(1) {
            0..=10 => 100,
            ms => ms,
        };
        let mut image = frame.into_buffer();
        if let Some((w, h)) = shrink_to(image.width(), image.height(), o) {
            image = resize(&DynamicImage::ImageRgba8(image), w, h)?.into_rgba8();
        }
        if output.is_none() {
            output = Some(start(to, &image, o, src.is_lossy(), plays, out)?);
        }
        match output.as_mut() {
            Some(Output::Webp(webp)) => webp.add(&image, millis)?,
            Some(Output::Gif(gif)) => {
                binarize_alpha(&mut image);
                let delay = Delay::from_numer_denom_ms(millis, 1);
                gif.encode_frame(Frame::from_parts(image, 0, 0, delay)).map_err(encode_error)?;
            }
            None => {}
        }
    }
    ctx.progress(0.95, "writing");
    match output {
        Some(Output::Webp(webp)) => std::fs::File::create(out)?.write_all(&webp.finish()?)?,
        Some(Output::Gif(gif)) => drop(gif),
        None => return Err(ConvertError::InvalidInput("the animation has no frames".into())),
    }
    Ok(())
}

fn start(to: &str, first: &RgbaImage, o: &ConvertOptions, lossy: bool, plays: u32, out: &Path) -> Result<Output> {
    if to == "webp" {
        let quality = super::encode::webp_quality(o.quality, lossy);
        return Ok(Output::Webp(webp::Animation::new(first.width(), first.height(), quality, plays)?));
    }
    super::encode::check_u16(first.width(), first.height(), "GIF")?;
    let file = BufWriter::new(std::fs::File::create(out)?);
    let mut gif = GifEncoder::new_with_speed(file, 10);
    match plays {
        0 => gif.set_repeat(Repeat::Infinite).map_err(encode_error)?,
        1 => {}
        n => gif.set_repeat(Repeat::Finite((n - 1).min(65_535) as u16)).map_err(encode_error)?,
    }
    Ok(Output::Gif(Box::new(gif)))
}

/// GIF pixels are either opaque or fully transparent.
pub fn binarize_alpha(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let [r, g, b, a] = p.0;
        p.0 = if a < 128 { [0, 0, 0, 0] } else { [over_white(r, a), over_white(g, a), over_white(b, a), 255] };
    }
}

pub fn over_white(c: u8, a: u8) -> u8 {
    let (c, a) = (u32::from(c), u32::from(a));
    ((c * a + 255 * (255 - a) + 127) / 255) as u8
}
