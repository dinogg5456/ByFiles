use super::probe::Probe;
use byfiles_core::{ConvertError, ConvertOptions, Result};

/// Options already checked against the file.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub start: Option<f64>,
    pub length: Option<f64>,
    /// Length of the result, when it can be known.
    pub duration: Option<f64>,
    pub quality: Option<u8>,
    pub bitrate: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub max_width: Option<u32>,
    pub strip: bool,
}

impl Settings {
    pub fn new(o: &ConvertOptions, probe: &Probe) -> Result<Self> {
        let bad = |m: String| Err(ConvertError::InvalidOption(m));
        if o.quality.is_some_and(|q| !(1..=100).contains(&q)) {
            return bad("quality must be 1-100".into());
        }
        if o.audio_bitrate_kbps.is_some_and(|b| !(8..=640).contains(&b)) {
            return bad("the audio bitrate must be 8-640 kbps".into());
        }
        if o.fps.is_some_and(|f| !(1..=240).contains(&f)) {
            return bad("fps must be 1-240".into());
        }
        if o.video_height.is_some_and(|h| !(16..=8192).contains(&h)) {
            return bad("the video height must be 16-8192".into());
        }
        if o.max_width == Some(0) || o.max_height == Some(0) {
            return bad("the maximum size must be greater than 0".into());
        }
        let total = probe.duration();
        for t in [o.trim_start, o.trim_end].into_iter().flatten() {
            if !t.is_finite() || t < 0.0 {
                return bad("trim times must be positive".into());
            }
        }
        let start = o.trim_start.filter(|s| *s > 0.0);
        let from = start.unwrap_or(0.0);
        if let Some(total) = total.filter(|t| from >= *t) {
            return bad(format!("the trim starts at {from} s and the file lasts {total:.2} s"));
        }
        if o.trim_end.is_some_and(|end| end - from < 0.01) {
            return bad("the trim must end after it starts".into());
        }
        // An end past the real one is not a cut.
        let length = o.trim_end.filter(|e| total.is_none_or(|t| *e < t)).map(|e| e - from);
        Ok(Self {
            start,
            length,
            duration: length.or(total.map(|t| t - from)),
            quality: o.quality,
            bitrate: o.audio_bitrate_kbps,
            height: match (o.video_height, o.max_height) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
            fps: o.fps,
            max_width: o.max_width,
            strip: o.strip_metadata,
        })
    }

    pub fn is_trimmed(&self) -> bool {
        self.start.is_some() || self.length.is_some()
    }

    /// Filter that cuts exactly, where seeking would be approximate.
    pub fn trim_filter(&self, audio: bool) -> Option<String> {
        if !self.is_trimmed() {
            return None;
        }
        let p = if audio { "a" } else { "" };
        let mut f = format!("{p}trim=start={:.6}", self.start.unwrap_or(0.0));
        if let Some(length) = self.length {
            f += &format!(":duration={length:.6}");
        }
        Some(format!("{f},{p}setpts=PTS-STARTPTS"))
    }
}
