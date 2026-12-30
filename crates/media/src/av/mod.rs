mod args;
mod audio;
mod gif;
mod options;
mod probe;
mod progress;
mod video;

use crate::ffmpeg::{Ffmpeg, Tools, file_url, input_args, source_args};
use crate::process::Outcome;
use args::Args;
use byfiles_core::{
    ConvertError, ConvertJob, Engine, EngineStatus, Fidelity, JobCtx, OutputPlan, Result, Route, format_by_id,
};
use options::Settings;
use probe::Probe;
pub(crate) use progress::Progress;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use video::{Attempt, Context};

const AUDIO: &[&str] = &["mp3", "wav", "flac", "aac", "ogg"];
const VIDEO: &[&str] = &["mp4", "mkv", "mov", "webm", "avi"];

pub struct AvEngine {
    ffmpeg: Arc<Ffmpeg>,
}

impl AvEngine {
    pub fn new(ffmpeg: Arc<Ffmpeg>) -> Self {
        Self { ffmpeg }
    }
}

fn fidelity(from: &str, to: &str) -> Fidelity {
    match to {
        "wav" | "flac" => Fidelity::High,
        "gif" => Fidelity::Basic,
        // Usually only repackaged.
        "mp4" | "mkv" | "mov" if matches!(from, "mp4" | "mkv" | "mov") => Fidelity::High,
        _ if from == to => Fidelity::High,
        _ => Fidelity::Good,
    }
}

impl Engine for AvEngine {
    fn id(&self) -> &'static str {
        "ffmpeg"
    }

    fn routes(&self) -> Vec<Route> {
        let mut pairs = Vec::new();
        for from in AUDIO {
            pairs.extend(AUDIO.iter().map(|to| (*from, *to)));
        }
        for from in VIDEO {
            pairs.extend(VIDEO.iter().chain(AUDIO).map(|to| (*from, *to)));
            pairs.push((from, "gif"));
        }
        pairs.extend([("gif", "mp4"), ("gif", "webm")]);
        pairs.into_iter().map(|(from, to)| Route::new(from, to, fidelity(from, to))).collect()
    }

    fn status(&self) -> EngineStatus {
        let tools = self.ffmpeg.tools();
        EngineStatus {
            id: self.id().into(),
            label: "FFmpeg".into(),
            available: tools.is_ok(),
            detail: match tools {
                Ok(tools) => tools.version.clone(),
                Err(ConvertError::EngineUnavailable(reason)) => reason,
                Err(e) => e.to_string(),
            },
        }
    }

    fn convert(&self, job: &ConvertJob, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        if !self.routes().iter().any(|r| r.from == job.from && r.to == job.to) {
            return Err(ConvertError::Unsupported(format!("{} -> {}", job.from, job.to)));
        }
        ctx.check()?;
        ctx.progress(0.0, "reading");
        let tools = self.ffmpeg.tools()?;
        // A missing file is an I/O error, not a damaged one.
        std::fs::metadata(&job.input)?;
        let probe = Probe::read(&tools, &job.input, ctx)?;
        let settings = Settings::new(&job.options, &probe)?;
        let run = Run { tools: &tools, job, probe: &probe, settings: &settings, ctx };

        let mut plan = OutputPlan::new(&job.output_dir)?;
        let ext = format_by_id(job.to).map_or(job.to, |f| f.extensions[0]);
        let out = plan.file_for(&job.input, "", ext);
        match job.to {
            to if AUDIO.contains(&to) => run.audio(&out)?,
            "gif" => run.gif(plan.staging(), &out)?,
            _ => run.video(&out)?,
        }
        ctx.check()?;
        ctx.progress(0.99, "writing");
        let files = plan.commit()?;
        ctx.progress(1.0, "writing");
        Ok(files)
    }
}

struct Run<'a> {
    tools: &'a Tools,
    job: &'a ConvertJob,
    probe: &'a Probe,
    settings: &'a Settings,
    ctx: &'a JobCtx,
}

/// Several jobs run at once, so none takes the whole processor.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).div_ceil(2).clamp(2, 8)
}

impl Run<'_> {
    fn audio(&self, out: &Path) -> Result<()> {
        let tracks = self.probe.audio();
        let Some(track) = tracks.first() else {
            return Err(ConvertError::Unsupported("the file has no audio track".into()));
        };
        let commands = [true, false].map(|copy| {
            let mut args = Args(input_args(&self.job.input));
            audio::build(&mut args, self.probe, track, self.job.to, self.settings, copy);
            args
        });
        self.first_success(commands, out, false)
    }

    fn video(&self, out: &Path) -> Result<()> {
        let Some(video) = self.probe.video() else {
            return Err(ConvertError::Unsupported("the file has no video track".into()));
        };
        let hdr = matches!(video.color_transfer.as_str(), "smpte2084" | "arib-std-b67");
        let context = Context {
            probe: self.probe,
            video,
            from: self.job.from,
            to: self.job.to,
            settings: self.settings,
            threads: threads(),
            zscale: hdr && self.tools.has_zscale(),
        };
        let work = if context.copies_video() { 0.0 } else { context.workload() };
        let fast = match self.job.to {
            // VP9 plays in more places, but it is several times slower than AV1.
            "webm" => work > 10.0,
            _ => context.uses_h264() && work > 60.0 && self.tools.has_nvenc(),
        };
        // From the best result to the most tolerant one.
        let attempts = [
            Attempt { copy: true, fast, extras: true },
            Attempt { copy: false, fast: false, extras: true },
            Attempt { copy: false, fast: false, extras: false },
        ];
        let commands = attempts.map(|attempt| {
            let mut args = Args(["-hide_banner", "-nostdin", "-v", "error", "-y"].map(Into::into).into());
            // Files recorded without timestamps, such as many AVI, need them to be repackaged.
            args.add("-fflags +genpts");
            if let Some(start) = self.settings.start {
                args.push("-ss").push(format!("{start:.6}"));
            }
            if let Some(length) = self.settings.length {
                args.push("-t").push(format!("{length:.6}"));
            }
            args.0.extend(source_args(&self.job.input));
            context.build(&mut args, attempt);
            args
        });
        self.first_success(commands, out, true)
    }

    fn gif(&self, staging: &Path, out: &Path) -> Result<()> {
        let Some(video) = self.probe.video() else {
            return Err(ConvertError::Unsupported("the file has no video track".into()));
        };
        let palette = staging.join("palette.png");
        let frames = gif::frames_filter(video, self.settings);
        let input = |args: &mut Args| {
            if let Some(start) = self.settings.start {
                args.push("-ss").push(format!("{start:.6}"));
            }
            if let Some(length) = self.settings.length {
                args.push("-t").push(format!("{length:.6}"));
            }
            args.0.extend(source_args(&self.job.input));
        };
        let quiet = || Args(["-hide_banner", "-nostdin", "-v", "error", "-y"].map(Into::into).into());

        let mut first = quiet();
        input(&mut first);
        first.map(video).add("-vf").push(gif::palette_filter(&frames, self.settings));
        first.add("-frames:v 1 -update 1 -c:v png -f image2");
        self.run(first, &palette, (0.02, 0.45))?.ok_or_fail()?;

        let mut second = quiet();
        input(&mut second);
        second.add("-i").push(file_url(&palette));
        second.add("-filter_complex").push(gif::paint_filter(&frames, video));
        second.add("-an -loop 0 -map_metadata -1 -f gif");
        self.run(second, out, (0.45, 0.97))?.ok_or_fail()?;
        self.verify(out, true)
    }

    /// Tries each different command until one gives a valid file.
    fn first_success<const N: usize>(&self, commands: [Args; N], out: &Path, video: bool) -> Result<()> {
        let mut tried: Vec<Args> = Vec::new();
        let mut failure = None;
        for args in commands {
            if tried.contains(&args) {
                continue;
            }
            tried.push(args.clone());
            let result = match self.run(args, out, (0.02, 0.97)) {
                Ok(outcome) => outcome.ok_or_fail().and_then(|()| self.verify(out, video)),
                Err(e) => Err(e),
            };
            match result {
                Ok(()) => return Ok(()),
                Err(e @ (ConvertError::Cancelled | ConvertError::EngineUnavailable(_))) => return Err(e),
                // The first attempt is the one that tells most about the file.
                Err(e) => failure = failure.or(Some(e)),
            }
        }
        Err(failure.unwrap_or_else(|| ConvertError::Failed("nothing to run".into())))
    }

    fn run(&self, mut args: Args, out: &Path, span: (f32, f32)) -> Result<Outcome> {
        args.add("-progress pipe:1 -nostats").push(file_url(out));
        let mut progress = Progress::new(self.ctx, self.settings.duration, span);
        self.tools.run(&args.0, self.ctx, &mut |data| progress.feed(data))
    }

    /// FFmpeg may report success for a file without a single frame.
    fn verify(&self, out: &Path, video: bool) -> Result<()> {
        let empty = || ConvertError::InvalidInput("nothing could be read from the file".into());
        if std::fs::metadata(out).map_or(0, |m| m.len()) == 0 {
            return Err(empty());
        }
        let probe = match Probe::read(self.tools, out, self.ctx) {
            Ok(probe) => probe,
            Err(ConvertError::Cancelled) => return Err(ConvertError::Cancelled),
            Err(_) => return Err(empty()),
        };
        let found = if video { probe.video().is_some() } else { !probe.audio().is_empty() };
        if found && probe.duration().is_some() { Ok(()) } else { Err(empty()) }
    }
}

trait OkOrFail {
    fn ok_or_fail(self) -> Result<()>;
}

impl OkOrFail for Outcome {
    fn ok_or_fail(self) -> Result<()> {
        if self.success { Ok(()) } else { Err(ConvertError::Failed(self.reason())) }
    }
}
