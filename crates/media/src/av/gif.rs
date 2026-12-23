//! Video to GIF in two passes: a palette made for the clip, then the frames. A single pass would
//! hold every frame in memory until the palette is ready.
use super::options::Settings;
use super::probe::Stream;

const DEFAULT_WIDTH: u32 = 480;
const DEFAULT_FPS: f64 = 12.0;

pub fn frames_filter(video: &Stream, s: &Settings) -> String {
    let source_fps = video.fps().unwrap_or(25.0);
    // GIF delays are hundredths of a second and viewers slow down anything under 2.
    let fps = s.fps.map_or(DEFAULT_FPS, f64::from).min(source_fps).clamp(1.0, 50.0);
    let (w, h) = video.display_size();
    let limit = match (s.max_width, s.height) {
        (None, None) => w.min(DEFAULT_WIDTH),
        (max_w, max_h) => {
            let by_height = max_h.map_or(w, |m| (u64::from(w) * u64::from(m) / u64::from(h.max(1))) as u32);
            w.min(max_w.unwrap_or(w)).min(by_height)
        }
    };
    format!("fps={fps:.3},scale={}:-1:flags=lanczos", limit.max(1))
}

pub fn palette_filter(frames: &str, s: &Settings) -> String {
    let colors = s.quality.map_or(256, |q| 32 + u32::from(q) * 224 / 100);
    format!("{frames},palettegen=max_colors={colors}:stats_mode=diff")
}

pub fn paint_filter(frames: &str, video: &Stream) -> String {
    format!("[0:{}]{frames}[f];[f][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle", video.index)
}
