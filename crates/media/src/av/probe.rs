use crate::ffmpeg::{Tools, source_args};
use crate::process;
use byfiles_core::{ConvertError, JobCtx, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;

type Tags = HashMap<String, String>;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Probe {
    pub format: Format,
    pub streams: Vec<Stream>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Format {
    duration: Option<String>,
    pub tags: Tags,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Stream {
    pub index: usize,
    codec_type: String,
    #[serde(rename = "codec_name")]
    pub codec: String,
    pub width: u32,
    pub height: u32,
    avg_frame_rate: String,
    r_frame_rate: String,
    pub color_transfer: String,
    pub channels: u32,
    sample_rate: String,
    bits_per_raw_sample: Option<String>,
    bits_per_sample: u32,
    duration: Option<String>,
    disposition: HashMap<String, u8>,
    pub tags: Tags,
    side_data_list: Vec<SideData>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SideData {
    rotation: Option<f64>,
}

fn seconds(text: &Option<String>) -> Option<f64> {
    text.as_deref()?.parse().ok().filter(|d: &f64| d.is_finite() && *d > 0.0)
}

fn ratio(text: &str) -> Option<f64> {
    let (n, d) = text.split_once('/')?;
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (n > 0.0 && d > 0.0).then_some(n / d)
}

impl Stream {
    fn is(&self, disposition: &str) -> bool {
        self.disposition.get(disposition).is_some_and(|&v| v == 1)
    }

    pub fn is_cover(&self) -> bool {
        self.codec_type == "video" && self.is("attached_pic")
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.parse().unwrap_or(0)
    }

    /// Bits per sample of lossless audio; 16 when unknown or lossy.
    pub fn bits(&self) -> u32 {
        let raw = self.bits_per_raw_sample.as_deref().and_then(|b| b.parse().ok()).unwrap_or(0);
        raw.max(self.bits_per_sample).max(16)
    }

    pub fn fps(&self) -> Option<f64> {
        ratio(&self.avg_frame_rate).or_else(|| ratio(&self.r_frame_rate))
    }

    pub fn is_rotated(&self) -> bool {
        self.side_data_list.iter().any(|s| s.rotation.is_some_and(|r| r.abs() > 0.5))
    }

    /// Width and height as shown, after the rotation phones store.
    pub fn display_size(&self) -> (u32, u32) {
        let quarter =
            self.side_data_list.iter().find_map(|s| s.rotation).is_some_and(|r| (r.abs() % 180.0 - 90.0).abs() < 1.0);
        if quarter { (self.height, self.width) } else { (self.width, self.height) }
    }
}

impl Probe {
    pub fn read(tools: &Tools, path: &Path, ctx: &JobCtx) -> Result<Self> {
        let mut args: Vec<OsString> =
            ["-hide_banner", "-v", "error", "-print_format", "json", "-show_format", "-show_streams"]
                .map(Into::into)
                .into();
        args.extend(source_args(path));
        let mut json = Vec::new();
        let outcome = process::run(&tools.ffprobe, &args, ctx, &mut |d| {
            if json.len() < 16 << 20 {
                json.extend_from_slice(d);
            }
        })?;
        if !outcome.success {
            return Err(ConvertError::InvalidInput(outcome.reason()));
        }
        serde_json::from_slice(&json).map_err(|e| ConvertError::InvalidInput(e.to_string()))
    }

    pub fn duration(&self) -> Option<f64> {
        seconds(&self.format.duration)
            .or_else(|| self.streams.iter().filter_map(|s| seconds(&s.duration)).reduce(f64::max))
    }

    pub fn video(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.codec_type == "video" && !s.is_cover() && s.width > 0)
    }

    pub fn cover(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.is_cover() && matches!(s.codec.as_str(), "mjpeg" | "png"))
    }

    /// Tracks this FFmpeg can identify, the default one first.
    pub fn audio(&self) -> Vec<&Stream> {
        let known = |s: &&Stream| s.codec_type == "audio" && !s.codec.is_empty() && s.channels > 0;
        let mut tracks: Vec<&Stream> = self.streams.iter().filter(known).collect();
        tracks.sort_by_key(|s| !s.is("default"));
        tracks
    }

    pub fn subtitles(&self) -> impl Iterator<Item = &Stream> {
        self.streams.iter().filter(|s| s.codec_type == "subtitle")
    }

    pub fn attachments(&self) -> impl Iterator<Item = &Stream> {
        self.streams.iter().filter(|s| s.codec_type == "attachment" && s.tags.contains_key("filename"))
    }
}
