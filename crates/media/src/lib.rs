//! ByFiles media engines: images (native) and audio/video (FFmpeg as an external process).
mod av;
mod ffmpeg;
mod img;
pub mod links;
mod process;

use byfiles_core::{Engine, PreviewImage, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct MediaConfig {
    /// Folder that holds ffmpeg.exe and ffprobe.exe; looked up before anything else.
    pub ffmpeg_dir: Option<PathBuf>,
}

pub fn engines(cfg: MediaConfig) -> Vec<Arc<dyn Engine>> {
    let ffmpeg = ffmpeg::Ffmpeg::configure(cfg.ffmpeg_dir);
    vec![Arc::new(img::ImageEngine::new(ffmpeg.clone())), Arc::new(av::AvEngine::new(ffmpeg))]
}

/// PNG no wider than `width`, with the EXIF orientation applied. Only SVG is ever enlarged.
pub fn render_preview(path: &Path, width: u32) -> Result<PreviewImage> {
    img::guard(|| img::preview(path, width))
}
