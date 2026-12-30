//! Downloads one video and leaves it as a file that opens anywhere.
use super::look::{common_args, text};
use super::site::{Site, check, explain};
use super::tools::LinkTools;
use crate::av::Progress;
use crate::ffmpeg::{Ffmpeg, Tools, file_url, input_args, source_args};
use crate::process;
use byfiles_core::{ConvertError, JobCtx, OutputPlan, Result};
use serde::Deserialize;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Target {
    /// Largest shorter side, as in "1080p". None takes the best there is, in whatever codec.
    Mp4 {
        height: Option<u32>,
    },
    Mp3 {
        kbps: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRequest {
    pub url: String,
    pub index: Option<u32>,
    /// As shown before downloading; it names the job.
    pub title: String,
    pub target: Target,
    /// Seconds.
    pub start: Option<f64>,
    pub end: Option<f64>,
}

impl LinkRequest {
    pub fn format(&self) -> &'static str {
        match self.target {
            Target::Mp4 { .. } => "mp4",
            Target::Mp3 { .. } => "mp3",
        }
    }

    fn check(&self) -> Result<()> {
        let bad = |what: String| Err(ConvertError::InvalidOption(what));
        match self.target {
            Target::Mp4 { height: Some(h) } if !(144..=4320).contains(&h) => return bad(format!("height {h}")),
            Target::Mp3 { kbps } if !(64..=320).contains(&kbps) => return bad(format!("kbps {kbps}")),
            _ => {}
        }
        let times = [self.start, self.end];
        if times.iter().flatten().any(|t| !t.is_finite() || *t < 0.0)
            || self.end.is_some_and(|e| e <= self.start.unwrap_or(0.0))
        {
            return bad(format!("from {:?} to {:?}", self.start, self.end));
        }
        Ok(())
    }

    fn cuts(&self) -> bool {
        self.start.is_some_and(|s| s > 0.0) || self.end.is_some()
    }
}

/// Which of the versions of the video to take.
fn choice(site: Site, target: &Target) -> Vec<OsString> {
    let args = match target {
        // H.264 and AAC open everywhere, but above 1080p the sites do not have them.
        Target::Mp4 { height: Some(h) } => format!("-f bv*+ba/b -S vcodec:h264,res:{h},acodec:aac"),
        Target::Mp4 { height: None } => "-f bv*+ba/b -S res,vcodec:h264,fps,acodec:aac".into(),
        // The separate audio of TikTok is the song used, without what is said over it.
        Target::Mp3 { .. } if site == Site::TikTok => "-f b[acodec!=none][vcodec!=none]/b -S vcodec:h264,+res".into(),
        Target::Mp3 { .. } => "-f ba/b".into(),
    };
    args.split(' ').map(OsString::from).collect()
}

pub fn grab(tools: &LinkTools, request: &LinkRequest, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let (site, url) = check(&request.url)?;
    request.check()?;
    let ready = tools.ready()?;
    let ffmpeg = Ffmpeg::current().tools()?;
    ctx.progress(0.0, "reading");
    let mut plan = OutputPlan::new(output_dir)?;
    let folder = plan.staging().to_path_buf();

    let mut args = common_args(&ready);
    args.push("--ffmpeg-location".into());
    args.push(ffmpeg.ffmpeg.parent().unwrap_or(Path::new("")).into());
    args.extend(choice(site, &request.target));
    let fixed = "--no-playlist --newline --progress --no-mtime --concurrent-fragments 4 --merge-output-format mp4/mkv \
                 -o media.%(ext)s --progress-template download:BY|%(progress._percent)s|%(info.vcodec)s \
                 --print-to-file before_dl:%(.{title,channel,uploader,duration,acodec,vcodec,upload_date})j info.json";
    args.extend(fixed.split_whitespace().map(OsString::from));
    if matches!(request.target, Target::Mp3 { .. }) {
        args.extend(["--write-thumbnail", "--convert-thumbnails", "png"].map(OsString::from));
    }
    // Only one, even if the link turns out to be a list.
    args.extend(["-I".into(), request.index.unwrap_or(1).to_string().into(), "--".into(), url.clone().into()]);

    let mut lines = Lines::default();
    let result = process::run_in(Some(&folder), &ready.ytdlp, &args, ctx, &mut |data| {
        if let Some(done) = lines.feed(data) {
            ctx.progress(0.85 * done, "downloading");
        }
    })?;
    ctx.check()?;
    let info: Value = std::fs::read(folder.join("info.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let is_media = |p: &PathBuf| {
        let extension = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        p.file_stem().is_some_and(|s| s == "media") && !["png", "jpg", "webp", "image", "part"].contains(&&*extension)
    };
    let media = std::fs::read_dir(&folder)?.flatten().map(|e| e.path()).find(is_media);
    // A picture that could not be converted is no reason to lose the audio.
    let Some(media) = media.filter(|_| result.success || matches!(request.target, Target::Mp3 { .. })) else {
        return Err(explain(&result.errors));
    };
    let missing = |key: &str| info[key] == "none";
    if missing("acodec") && matches!(request.target, Target::Mp3 { .. }) {
        return Err(ConvertError::Link("linkNoAudio", "the video has no sound".into()));
    }
    if missing("vcodec") && matches!(request.target, Target::Mp4 { .. }) {
        return Err(ConvertError::Link("linkNoVideo", "there is only audio".into()));
    }

    let duration = info["duration"].as_f64();
    if let (Some(start), Some(total)) = (request.start, duration)
        && start >= total
    {
        return Err(ConvertError::InvalidOption(format!("the video lasts {total} s")));
    }
    let title = text(&info, "title").unwrap_or_else(|| request.title.clone());
    let short: String = title.chars().take(140).collect();
    let out = plan.file(&format!("{}{}.{}", short.trim_end_matches(['.', '…', ' ']), piece(request), request.format()));
    let last = Last { ffmpeg: &ffmpeg, request, media: &media, info: &info, title: &title, url: &url, duration, ctx };
    match request.target {
        Target::Mp4 { .. } => last.video(&out)?,
        Target::Mp3 { kbps } => last.audio(&out, kbps, &folder.join("media.png"))?,
    }
    ctx.check()?;
    ctx.progress(0.99, "writing");
    let files = plan.commit()?;
    ctx.progress(1.0, "writing");
    Ok(files)
}

/// " (1.05-2.30)" in the name of a cut.
fn piece(request: &LinkRequest) -> String {
    if !request.cuts() {
        return String::new();
    }
    let time = |s: f64| {
        let s = s as u64;
        if s >= 3600 {
            format!("{}.{:02}.{:02}", s / 3600, s / 60 % 60, s % 60)
        } else {
            format!("{}.{:02}", s / 60, s % 60)
        }
    };
    let end = request.end.map(time).unwrap_or_default();
    format!(" ({}-{end})", time(request.start.unwrap_or(0.0)))
}

/// Reads the progress of yt-dlp, which starts again from zero with the audio.
#[derive(Default)]
struct Lines {
    pending: Vec<u8>,
    best: f32,
    video: bool,
}

impl Lines {
    fn feed(&mut self, data: &[u8]) -> Option<f32> {
        self.pending.extend_from_slice(data);
        let before = self.best;
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let mut parts = line.trim().split('|');
            if parts.next() != Some("BY") {
                continue;
            }
            let part = parts.next().and_then(|p| p.trim().parse::<f32>().ok()).unwrap_or(0.0) / 100.0;
            let audio = parts.next() == Some("none");
            self.video |= !audio;
            let done = if audio && self.video { 0.9 + 0.1 * part } else { part * if audio { 1.0 } else { 0.9 } };
            self.best = self.best.max(done.clamp(0.0, 1.0));
        }
        (self.best > before).then_some(self.best)
    }
}

/// The last step, always here and not in yt-dlp: some sites refuse to send only a piece.
struct Last<'a> {
    ffmpeg: &'a Tools,
    request: &'a LinkRequest,
    media: &'a Path,
    info: &'a Value,
    title: &'a str,
    url: &'a str,
    duration: Option<f64>,
    ctx: &'a JobCtx,
}

impl Last<'_> {
    fn run(&self, mut args: Vec<OsString>, out: &Path) -> Result<()> {
        args.extend(["-progress", "pipe:1"].map(OsString::from));
        args.push(file_url(out));
        let start = self.request.start.unwrap_or(0.0);
        let length = self.request.end.or(self.duration).map(|end| end - start);
        let mut progress = Progress::new(self.ctx, length, (0.86, 0.98));
        let result = self.ffmpeg.run(&args, self.ctx, &mut |d| progress.feed(d))?;
        if result.success { Ok(()) } else { Err(ConvertError::Failed(result.reason())) }
    }

    fn input(&self) -> Vec<OsString> {
        let mut args = input_args(self.media);
        if let Some(start) = self.request.start.filter(|s| *s > 0.0) {
            // Before the input it goes straight there.
            let at = args.iter().position(|a| a == "-protocol_whitelist").unwrap_or(0);
            args.splice(at..at, ["-ss".into(), start.to_string().into()]);
        }
        args
    }

    /// What goes after every input.
    fn length(&self) -> Vec<OsString> {
        let end = self.request.end.map(|e| (e - self.request.start.unwrap_or(0.0)).to_string());
        end.map(|t| vec!["-t".into(), t.into()]).unwrap_or_default()
    }

    fn tags(&self) -> Vec<OsString> {
        let mut args = vec!["-map_metadata".into(), "-1".into()];
        let author = text(self.info, "channel").or_else(|| text(self.info, "uploader"));
        let year = text(self.info, "upload_date").and_then(|d| d.get(..4).map(String::from));
        let tags = [
            ("title", Some(self.title.to_string())),
            ("artist", author),
            ("date", year),
            ("comment", Some(self.url.into())),
        ];
        for (key, value) in tags {
            if let Some(value) = value {
                args.extend(["-metadata".into(), format!("{key}={value}").into()]);
            }
        }
        args
    }

    fn video(&self, out: &Path) -> Result<()> {
        let make = |codecs: &str| {
            let mut args = self.input();
            args.extend(self.length());
            args.extend(["-map", "0:v:0", "-map", "0:a:0?"].map(OsString::from));
            args.extend(self.tags());
            args.extend(codecs.split(' ').map(OsString::from));
            args.extend(["-movflags", "+faststart"].map(OsString::from));
            self.run(args, out)
        };
        // A cut that is not at a key frame needs encoding again; the rest is only repackaged.
        let encode = "-c:v libx264 -preset veryfast -crf 19 -pix_fmt yuv420p -c:a aac -b:a 192k";
        if self.request.cuts() {
            return make(encode);
        }
        match make("-c copy") {
            Err(ConvertError::Failed(_)) => make(encode),
            other => other,
        }
    }

    fn audio(&self, out: &Path, kbps: u32, cover: &Path) -> Result<()> {
        let make = |cover: Option<&Path>| {
            let mut args = self.input();
            if let Some(cover) = cover {
                args.extend(["-f", "png_pipe"].map(OsString::from));
                args.extend(source_args(cover));
            }
            args.extend(self.length());
            args.extend(["-map", "0:a:0", "-c:a", "libmp3lame", "-b:a"].map(OsString::from));
            args.push(format!("{kbps}k").into());
            args.extend(self.tags());
            args.extend(["-id3v2_version", "3"].map(OsString::from));
            if cover.is_some() {
                let picture = "-map 1:v:0 -c:v mjpeg -q:v 3 -pix_fmt yuvj420p -vf scale='min(1000,iw)':-2 \
                               -disposition:v:0 attached_pic -metadata:s:v:0 title=Cover";
                args.extend(picture.split_whitespace().map(OsString::from));
            }
            self.run(args, out)
        };
        if cover.is_file() {
            match make(Some(cover)) {
                Err(ConvertError::Failed(_)) => {}
                other => return other,
            }
        }
        make(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(start: Option<f64>, end: Option<f64>) -> LinkRequest {
        let target = Target::Mp3 { kbps: 192 };
        LinkRequest { url: "youtu.be/x".into(), index: None, title: "x".into(), target, start, end }
    }

    #[test]
    fn progress_never_goes_back() {
        let mut lines = Lines::default();
        assert_eq!(lines.feed(b"[info] x\nBY|50.0|avc1"), None);
        assert_eq!(lines.feed(b".64\n"), Some(0.45));
        assert_eq!(lines.feed(b"BY|100.0|avc1\nBY|0.1|none\n").map(|p| (p * 100.0) as i32), Some(90));
        assert_eq!(lines.feed(b"BY|N/A|none\n"), None);
        assert_eq!(lines.feed(b"BY|100|none\n"), Some(1.0));
        assert_eq!(Lines::default().feed(b"BY|50|none\n"), Some(0.5));
    }

    #[test]
    fn cuts() {
        assert_eq!(piece(&request(None, None)), "");
        assert_eq!(piece(&request(Some(0.0), None)), "");
        assert_eq!(piece(&request(Some(65.0), Some(3750.0))), " (1.05-1.02.30)");
        assert_eq!(piece(&request(None, Some(9.5))), " (0.00-0.09)");
        for (start, end) in [(Some(5.0), Some(5.0)), (None, Some(0.0)), (Some(-1.0), None), (Some(f64::NAN), None)] {
            assert_eq!(request(start, end).check().unwrap_err().code(), "invalidOption");
        }
    }

    #[test]
    fn reads_the_request_of_the_interface() {
        let json = r#"{"url":"u","index":2,"title":"t","target":{"kind":"mp4","height":1080},"start":null,"end":3.5}"#;
        let r: LinkRequest = serde_json::from_str(json).unwrap();
        assert_eq!((r.index, r.target, r.end), (Some(2), Target::Mp4 { height: Some(1080) }, Some(3.5)));
    }
}
