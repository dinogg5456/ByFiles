use super::args::Args;
use super::audio;
use super::options::Settings;
use super::probe::{Probe, Stream};

/// How much a conversion attempt may take from the original as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attempt {
    pub copy: bool,
    /// The quicker encoder for large jobs: NVENC for H.264, AV1 instead of VP9.
    pub fast: bool,
    /// Subtitles, covers and attachments.
    pub extras: bool,
}

pub struct Context<'a> {
    pub probe: &'a Probe,
    pub video: &'a Stream,
    pub from: &'a str,
    pub to: &'a str,
    pub settings: &'a Settings,
    pub threads: usize,
    pub zscale: bool,
}

const TEXT_SUBTITLES: &[&str] = &["subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text"];

fn video_fits(from: &str, to: &str, codec: &str) -> bool {
    let same_family = matches!(from, "mp4" | "mov");
    match to {
        // VP9 and AV1 are legal here, but someone leaving WebM wants a file that plays anywhere.
        "mp4" => matches!(codec, "h264" | "hevc" | "mpeg4") || (same_family && matches!(codec, "av1" | "vp9")),
        "mov" => {
            matches!(codec, "h264" | "hevc" | "mpeg4" | "prores" | "dnxhd" | "mjpeg") || (same_family && codec == "av1")
        }
        "mkv" => matches!(
            codec,
            "h264"
                | "hevc"
                | "av1"
                | "vp8"
                | "vp9"
                | "mpeg4"
                | "mpeg2video"
                | "mpeg1video"
                | "prores"
                | "ffv1"
                | "theora"
                | "mjpeg"
        ),
        "webm" => matches!(codec, "vp8" | "vp9" | "av1"),
        "avi" => matches!(codec, "mpeg4" | "mjpeg" | "msmpeg4v3") || (from == "avi" && codec == "h264"),
        _ => false,
    }
}

fn audio_fits(from: &str, to: &str, codec: &str) -> bool {
    match to {
        "mp4" => {
            matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac")
                || (matches!(from, "mp4" | "mov") && matches!(codec, "opus" | "flac"))
        }
        "mov" => matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac") || codec.starts_with("pcm_s"),
        "mkv" => {
            matches!(
                codec,
                "aac" | "mp3" | "mp2" | "ac3" | "eac3" | "dts" | "truehd" | "flac" | "opus" | "vorbis" | "alac"
            ) || matches!(codec, "pcm_s16le" | "pcm_s24le" | "pcm_s32le" | "pcm_f32le" | "pcm_u8")
        }
        "webm" => matches!(codec, "opus" | "vorbis"),
        "avi" => matches!(codec, "mp3" | "ac3" | "pcm_s16le" | "pcm_u8"),
        _ => false,
    }
}

impl Context<'_> {
    /// Height to scale to, when the request is smaller than the original.
    fn target_height(&self) -> Option<u32> {
        let (w, h) = self.video.display_size();
        let by_width = self
            .settings
            .max_width
            .filter(|m| *m < w)
            .map(|m| (f64::from(h) * f64::from(m) / f64::from(w)).round() as u32);
        let by_height = self.settings.height.filter(|t| *t < h);
        by_width.into_iter().chain(by_height).min().map(|h| (h & !1).max(2))
    }

    fn changes_fps(&self) -> bool {
        let Some(wanted) = self.settings.fps else { return false };
        self.video.fps().is_none_or(|fps| (fps - f64::from(wanted)).abs() > 0.05)
    }

    pub fn copies_video(&self) -> bool {
        let s = self.settings;
        s.quality.is_none()
            && !s.is_trimmed()
            && !self.changes_fps()
            && self.target_height().is_none()
            && !(self.video.is_rotated() && matches!(self.to, "avi" | "webm"))
            && video_fits(self.from, self.to, &self.video.codec)
    }

    fn copies_audio(&self, track: &Stream) -> bool {
        self.settings.bitrate.is_none() && !self.settings.is_trimmed() && audio_fits(self.from, self.to, &track.codec)
    }

    fn filters(&self) -> String {
        let mut filters = Vec::new();
        if let (true, Some(fps)) = (self.changes_fps(), self.settings.fps) {
            filters.push(format!("fps={fps}"));
        }
        let (w, h) = self.video.display_size();
        if let Some(height) = self.target_height() {
            filters.push(format!("scale=-2:{height}:flags=lanczos"));
        } else if w % 2 == 1 || h % 2 == 1 {
            // 4:2:0 needs even sides.
            filters.push("scale=max(2\\,trunc(iw/2)*2):max(2\\,trunc(ih/2)*2)".into());
        }
        let hdr = matches!(self.video.color_transfer.as_str(), "smpte2084" | "arib-std-b67");
        if hdr && self.zscale {
            filters.push(
                "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,\
                 zscale=t=bt709:m=bt709:r=tv"
                    .into(),
            );
        }
        filters.push("format=yuv420p".into());
        filters.join(",")
    }

    /// Amount of work, in seconds of 1080p at 30 fps.
    pub fn workload(&self) -> f64 {
        let (w, h) = self.video.display_size();
        let height = self.target_height().unwrap_or(h);
        let width = u64::from(w) * u64::from(height) / u64::from(h.max(1));
        let fps = self.settings.fps.map_or(self.video.fps().unwrap_or(30.0), f64::from).min(240.0);
        let seconds = self.settings.duration.unwrap_or(0.0);
        (width * u64::from(height)) as f64 * fps * seconds / (1920.0 * 1080.0 * 30.0)
    }

    pub fn uses_h264(&self) -> bool {
        matches!(self.to, "mp4" | "mov" | "mkv")
    }

    pub fn build(&self, args: &mut Args, attempt: Attempt) {
        let s = self.settings;
        args.map(self.video);
        let tracks = self.probe.audio();
        for track in &tracks {
            args.map(track);
        }
        let extras = self.extras(args, attempt.extras);

        if attempt.copy && self.copies_video() {
            args.add("-c:v:0 copy");
            if self.video.codec == "hevc" && matches!(self.to, "mp4" | "mov") {
                // The tag Apple players need.
                args.add("-tag:v:0 hvc1");
            }
            if self.from == "avi" && self.video.codec == "mpeg4" && self.to != "avi" {
                args.add("-bsf:v:0 mpeg4_unpack_bframes");
            }
        } else {
            self.video_encoder(args, attempt.fast);
        }
        for (n, track) in tracks.iter().enumerate() {
            if attempt.copy && self.copies_audio(track) {
                args.push(format!("-c:a:{n}")).push("copy");
            } else {
                let codec = match self.to {
                    "webm" => "opus",
                    "avi" => "mp3",
                    _ => "aac",
                };
                audio::encoder(args, &format!("a:{n}"), codec, track, s.bitrate);
            }
        }
        args.0.extend(extras.0);
        args.metadata(s.strip);
        args.add(match self.to {
            "mp4" => "-movflags +faststart -f mp4",
            "mov" => "-movflags +faststart -f mov",
            "mkv" => "-f matroska",
            "webm" => "-f webm",
            _ => "-f avi",
        });
    }

    /// Maps what the container accepts and returns the matching codec options. The rest is left
    /// out: a picture-based subtitle must not make a whole film fail.
    fn extras(&self, args: &mut Args, wanted: bool) -> Args {
        let mut codecs = Args::default();
        if !wanted {
            return codecs;
        }
        let mut n = 0;
        for sub in self.probe.subtitles() {
            let text = TEXT_SUBTITLES.contains(&sub.codec.as_str());
            let codec = match (self.to, sub.codec.as_str()) {
                ("mp4" | "mov", _) if text => "mov_text",
                ("webm", _) if text => "webvtt",
                ("mkv", "mov_text" | "text") => "srt",
                ("mkv", _) if text => "copy",
                ("mkv", "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle") => "copy",
                _ => continue,
            };
            args.map(sub);
            codecs.push(format!("-c:s:{n}")).push(codec);
            n += 1;
        }
        if self.to == "mkv" {
            for (n, file) in self.probe.attachments().enumerate() {
                args.map(file);
                codecs.push(format!("-c:t:{n}")).push("copy");
            }
        }
        if let Some(cover) = self.probe.cover().filter(|_| self.to == "mp4" && !self.settings.strip) {
            args.map(cover);
            codecs.add("-c:v:1 copy -disposition:v:1 attached_pic");
        }
        codecs
    }

    fn video_encoder(&self, args: &mut Args, fast: bool) {
        let quality = self.settings.quality.map(f64::from);
        args.add("-filter:v:0").push(self.filters());
        args.push("-threads:v:0").push(self.threads.to_string());
        let value = |x: f64| format!("{x:.0}");
        match self.to {
            "webm" if fast => {
                let crf = quality.map_or(35.0, |q| 55.0 - q * 0.3);
                args.add("-c:v:0 libsvtav1 -preset 8 -g 240").push("-crf:v:0").push(value(crf));
                args.push("-svtav1-params").push(format!("lp={}", self.threads.min(6)));
            }
            "webm" => {
                let crf = quality.map_or(32.0, |q| 52.0 - q * 0.3);
                args.add("-c:v:0 libvpx-vp9 -b:v:0 0 -deadline good -row-mt 1 -tile-columns 2 -g 240");
                let (w, h) = self.video.display_size();
                let speed = if w.min(h) > 720 { "5" } else { "4" };
                args.push("-cpu-used").push(speed).push("-crf:v:0").push(value(crf));
            }
            "avi" => {
                let q = quality.map_or(3.0, |q| 2.0 + (100.0 - q) / 8.0);
                args.add("-c:v:0 mpeg4 -vtag xvid -g 240").push("-q:v:0").push(value(q));
                // AVI has no timestamps, only a fixed rate.
                let fps = self.settings.fps.map_or(self.video.fps().unwrap_or(25.0), f64::from);
                args.push("-r:v:0").push(format!("{:.3}", fps.clamp(1.0, 60.0)));
            }
            _ => {
                let crf = quality.map_or(21.0, |q| 40.0 - q * 0.24);
                if fast {
                    args.add("-c:v:0 h264_nvenc -preset p5 -tune hq -rc vbr -b:v:0 0");
                    args.push("-cq").push(value(crf));
                } else {
                    args.add("-c:v:0 libx264 -preset fast").push("-crf").push(value(crf));
                }
                args.add("-pix_fmt:v:0 yuv420p");
            }
        }
    }
}
