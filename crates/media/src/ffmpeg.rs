//! Locates FFmpeg and answers what this build can do.
use crate::process::{self, Outcome};
use byfiles_core::{ConvertError, JobCtx, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Demuxers for real media only: playlists and scripts (hls, dash, concat...) stay out.
const DEMUXERS: &str = "mov,matroska,webm,avi,mp3,aac,wav,w64,flac,ogg,gif,asf,mpegts,mpeg,\
mpegvideo,flv,h264,hevc,ac3,eac3,dts,aiff,caf,amr,ape,tta,wv,png_pipe";

/// Remembers the folder given to `engines`, because `render_preview` takes no configuration.
static CURRENT: Mutex<Option<Arc<Ffmpeg>>> = Mutex::new(None);

pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub version: String,
    nvenc: OnceLock<bool>,
    zscale: OnceLock<bool>,
}

#[derive(Default)]
pub struct Ffmpeg {
    dir: Option<PathBuf>,
    found: Mutex<Option<Arc<Tools>>>,
}

impl Ffmpeg {
    pub fn configure(dir: Option<PathBuf>) -> Arc<Self> {
        let new = Arc::new(Self { dir, found: Mutex::default() });
        *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(new.clone());
        new
    }

    pub fn current() -> Arc<Self> {
        let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
        current.get_or_insert_with(Arc::default).clone()
    }

    /// Success is cached. A failure only costs a few file checks, so it is retried and the engine
    /// comes alive as soon as FFmpeg is installed.
    pub fn tools(&self) -> Result<Arc<Tools>> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(tools) = found.as_ref().filter(|t| t.ffmpeg.is_file()) {
            return Ok(tools.clone());
        }
        let mut problem = "FFmpeg was not found (winget install Gyan.FFmpeg)".to_string();
        for dir in self.candidates() {
            let (ffmpeg, ffprobe) = (dir.join("ffmpeg.exe"), dir.join("ffprobe.exe"));
            if !ffmpeg.is_file() || !ffprobe.is_file() {
                continue;
            }
            match version(&ffmpeg) {
                Ok(version) => {
                    let tools =
                        Arc::new(Tools { ffmpeg, ffprobe, version, nvenc: OnceLock::new(), zscale: OnceLock::new() });
                    *found = Some(tools.clone());
                    return Ok(tools);
                }
                Err(e) => problem = e.to_string(),
            }
        }
        Err(ConvertError::EngineUnavailable(problem))
    }

    fn candidates(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.dir.iter().cloned().collect();
        if let Some(path) = std::env::var_os("PATH") {
            // A relative entry would run whatever sits in the current folder.
            dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let winget = PathBuf::from(local).join("Microsoft").join("WinGet");
            dirs.push(winget.join("Links"));
            let packages = subfolders(&winget.join("Packages"));
            for package in packages.iter().filter(|p| p.to_string_lossy().contains("FFmpeg")) {
                dirs.push(package.join("bin"));
                dirs.extend(subfolders(package).into_iter().map(|p| p.join("bin")));
            }
        }
        dirs
    }

    /// First picture of a HEIC/AVIF, as PNG.
    pub fn decode_still(&self, path: &Path, alpha: bool, ctx: &JobCtx) -> Result<Vec<u8>> {
        let tools = self.tools()?;
        let mut reason = String::new();
        for merge in [true, false] {
            if merge && !alpha {
                continue;
            }
            let mut args = input_args(path);
            if merge {
                args.extend(["-filter_complex", "[0:v:0][0:v:1]alphamerge"].map(OsString::from));
            }
            args.extend(["-frames:v", "1", "-c:v", "png", "-f", "image2pipe", "pipe:1"].map(OsString::from));
            let mut png = Vec::new();
            let mut too_big = false;
            let outcome = tools.run(&args, ctx, &mut |d| {
                too_big |= png.len() + d.len() > 1 << 30;
                if !too_big {
                    png.extend_from_slice(d);
                }
            })?;
            if outcome.success && !png.is_empty() && !too_big {
                return Ok(png);
            }
            reason = outcome.reason();
        }
        Err(ConvertError::Failed(reason))
    }
}

impl Tools {
    pub fn run(&self, args: &[OsString], ctx: &JobCtx, out: &mut dyn FnMut(&[u8])) -> Result<Outcome> {
        process::run(&self.ffmpeg, args, ctx, out)
    }

    /// Whether NVENC really encodes here; being compiled in says nothing about the GPU.
    pub fn has_nvenc(&self) -> bool {
        *self.nvenc.get_or_init(|| {
            let args = "-hide_banner -nostdin -v error -f lavfi -i color=size=640x360:rate=30:duration=0.2 \
                        -c:v h264_nvenc -preset p5 -tune hq -rc vbr -cq 24 -b:v 0 -pix_fmt yuv420p -f null -";
            let args: Vec<OsString> = args.split_whitespace().map(OsString::from).collect();
            self.run(&args, &JobCtx::silent(), &mut |_| {}).is_ok_and(|o| o.success)
        })
    }

    pub fn has_zscale(&self) -> bool {
        *self.zscale.get_or_init(|| {
            let mut text = Vec::new();
            let args = ["-hide_banner", "-nostdin", "-filters"].map(OsString::from);
            let _ = self.run(&args, &JobCtx::silent(), &mut |d| text.extend_from_slice(d));
            String::from_utf8_lossy(&text).contains(" zscale ")
        })
    }
}

/// Options that must come before the input, and the input itself.
pub fn input_args(path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-v", "error", "-y"].map(Into::into).into();
    args.extend(source_args(path));
    args
}

/// `file:` keeps names such as "-x.mp4" or "a:b" from being read as options or protocols.
pub fn source_args(path: &Path) -> Vec<OsString> {
    ["-protocol_whitelist", "file,pipe", "-format_whitelist", DEMUXERS, "-i"]
        .map(OsString::from)
        .into_iter()
        .chain([file_url(path)])
        .collect()
}

pub fn file_url(path: &Path) -> OsString {
    let mut url = OsString::from("file:");
    url.push(std::path::absolute(path).unwrap_or_else(|_| path.into()));
    url
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

fn version(ffmpeg: &Path) -> Result<String> {
    let mut out = Vec::new();
    let outcome = process::run(ffmpeg, &["-version".into()], &JobCtx::silent(), &mut |d| {
        out.extend_from_slice(d);
    })?;
    let text = String::from_utf8_lossy(&out);
    let version = text.strip_prefix("ffmpeg version ").and_then(|t| t.split_whitespace().next());
    match version {
        Some(v) if outcome.success => Ok(format!("FFmpeg {v}")),
        _ => Err(ConvertError::EngineUnavailable(format!("{} does not work", ffmpeg.display()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The way out when Windows lacks its codecs.
    #[test]
    fn decodes_avif_with_alpha() {
        let px: Vec<rgb::RGBA8> =
            (0..64 * 32).map(|i| rgb::RGBA8::new(200, 40, 40, if i % 64 < 32 { 255 } else { 0 })).collect();
        let avif = ravif::Encoder::new().encode_rgba(ravif::Img::new(&px, 64, 32)).unwrap().avif_file;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a ñ.avif");
        std::fs::write(&path, avif).unwrap();
        let png = Ffmpeg::default().decode_still(&path, true, &JobCtx::silent()).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (64, 32));
        assert!(img.get_pixel(8, 8).0[0] > 185 && img.get_pixel(8, 8).0[3] > 245);
        assert!(img.get_pixel(50, 8).0[3] < 10);
    }
}
