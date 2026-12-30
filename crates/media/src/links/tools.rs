//! yt-dlp and Deno, which it needs for YouTube. They are downloaded when the person asks for it, from
//! their official pages on GitHub, and checked before anything runs.
use crate::process;
use byfiles_core::{ConvertError, JobCtx, Result};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases";
/// Starts three times faster than the single .exe, and leaves no second process behind.
const YTDLP_ZIP: &str = "yt-dlp_win.zip";
const YTDLP_SIZE: u64 = 23_971_608;
/// Unlike yt-dlp, it does not follow the changes of any site, so the version is fixed.
const DENO: &str = "2.9.10";
const DENO_URL: &str = "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-pc-windows-msvc.zip";
const DENO_SHA256: &str = "a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d";
const DENO_SIZE: u64 = 44_231_544;
/// Far above any real size, so that nothing can fill the disk.
const MAX_SIZE: u64 = 300 << 20;

pub struct LinkTools {
    dir: PathBuf,
    installing: Mutex<()>,
}

pub(super) struct Ready {
    pub ytdlp: PathBuf,
    pub deno: PathBuf,
    pub cache: PathBuf,
}

impl LinkTools {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, installing: Mutex::new(()) }
    }

    /// Version of yt-dlp, if everything is in place.
    pub fn version(&self) -> Option<String> {
        self.deno().is_file().then(|| self.newest()).flatten()
    }

    pub(super) fn ready(&self) -> Result<Ready> {
        let version = self.version().ok_or_else(|| ConvertError::Link("linkTools", "yt-dlp is missing".into()))?;
        Ok(Ready { ytdlp: self.folder(&version).join("yt-dlp.exe"), deno: self.deno(), cache: self.dir.join("cache") })
    }

    fn folder(&self, version: &str) -> PathBuf {
        self.dir.join(format!("yt-dlp-{version}"))
    }

    fn deno(&self) -> PathBuf {
        self.dir.join(format!("deno-{DENO}")).join("deno.exe")
    }

    fn versions(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        let names = entries.flatten().filter(|e| e.path().join("yt-dlp.exe").is_file());
        names
            .filter_map(|e| e.file_name().to_str()?.strip_prefix("yt-dlp-").map(String::from))
            .filter(|v| is_version(v))
            .collect()
    }

    /// Versions are dates, so they sort as text.
    fn newest(&self) -> Option<String> {
        self.versions().into_iter().max()
    }

    /// Installs what is missing and brings yt-dlp up to date. Returns its version.
    pub fn install(&self, ctx: &JobCtx) -> Result<String> {
        let _one = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        ctx.progress(0.0, "downloading");
        fs::create_dir_all(&self.dir)?;
        // Left behind only if the app was closed in the middle of this.
        for entry in fs::read_dir(&self.dir)?.flatten() {
            let name = entry.file_name();
            if ["new-", "old-"].iter().any(|p| name.to_string_lossy().starts_with(p)) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let latest = latest(ctx)?;
        let current = self.newest();
        let need_ytdlp = current.as_ref().is_none_or(|v| *v < latest);
        let need_deno = !self.deno().is_file();
        let total = if need_ytdlp { YTDLP_SIZE } else { 0 } + if need_deno { DENO_SIZE } else { 0 };
        let mut done = 0;
        if need_ytdlp {
            let base = format!("{YTDLP}/download/{latest}");
            let mut sums = Vec::new();
            fetch(&format!("{base}/SHA2-256SUMS"), ctx, 1 << 20, &mut |d| {
                sums.extend_from_slice(d);
                Ok(())
            })?;
            let sum = sum_of(&String::from_utf8_lossy(&sums), YTDLP_ZIP)
                .ok_or_else(|| ConvertError::Link("linkTools", "the checksum is missing".into()))?;
            self.unpack(&format!("{base}/{YTDLP_ZIP}"), &sum, &self.folder(&latest), "yt-dlp.exe", ctx, &mut |n| {
                ctx.progress(n as f32 / total as f32, "downloading");
            })?;
            done = YTDLP_SIZE;
        }
        if need_deno {
            let to = self.dir.join(format!("deno-{DENO}"));
            self.unpack(DENO_URL, DENO_SHA256, &to, "deno.exe", ctx, &mut |n| {
                ctx.progress((done + n) as f32 / total as f32, "downloading");
            })?;
        }
        let version = self.newest().unwrap_or(latest);
        for old in self.versions().into_iter().filter(|v| *v < version) {
            // Windows refuses to rename the folder while a download still uses it; next time, then.
            let aside = self.dir.join(format!("old-{old}"));
            if fs::rename(self.folder(&old), &aside).is_ok() {
                let _ = fs::remove_dir_all(aside);
            }
        }
        ctx.progress(1.0, "writing");
        Ok(version)
    }

    fn unpack(
        &self,
        url: &str,
        sha256: &str,
        to: &Path,
        program: &str,
        ctx: &JobCtx,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        // Inside our folder, so that moving it at the end is a single step.
        let temp = tempfile::Builder::new().prefix("new-").tempdir_in(&self.dir)?;
        let zip = temp.path().join("download.zip");
        let mut file = File::create(&zip)?;
        let (mut hash, mut size) = (Sha256::new(), 0);
        fetch(url, ctx, MAX_SIZE, &mut |data| {
            hash.update(data);
            size += data.len() as u64;
            progress(size);
            Ok(file.write_all(data)?)
        })?;
        file.flush()?;
        drop(file);
        let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !found.eq_ignore_ascii_case(sha256) {
            return Err(ConvertError::Link("linkTools", format!("wrong checksum: {found}")));
        }
        let out = temp.path().join("files");
        fs::create_dir(&out)?;
        let args = ["-xf".into(), zip.into_os_string(), "-C".into(), out.clone().into_os_string()];
        let result = process::run(&system("tar.exe"), &args, ctx, &mut |_| {})?;
        if !result.success || !out.join(program).is_file() {
            return Err(ConvertError::Link("linkTools", format!("could not unpack: {}", result.errors.join("\n"))));
        }
        if to.exists() {
            fs::remove_dir_all(to)?;
        }
        Ok(fs::rename(out, to)?)
    }
}

/// The page of the latest version redirects to its number. The API of GitHub limits how often it is asked.
fn latest(ctx: &JobCtx) -> Result<String> {
    let mut args = curl_args();
    args.extend(["-I", "-o", "NUL", "-w", "%{url_effective}"].map(OsString::from));
    args.push(format!("{YTDLP}/latest").into());
    let mut out = Vec::new();
    let result = process::run(&system("curl.exe"), &args, ctx, &mut |d| out.extend_from_slice(d))?;
    let address = String::from_utf8_lossy(&out).into_owned();
    match address.trim().rsplit_once("/tag/") {
        Some((_, version)) if result.success && is_version(version) => Ok(version.into()),
        _ => Err(ConvertError::Link("offline", format!("{address} {}", result.errors.join("\n")))),
    }
}

/// Such as "2026.12.12". It becomes part of a path, so nothing else is accepted.
fn is_version(text: &str) -> bool {
    text.len() >= 10 && text.len() <= 24 && text.split('.').count() >= 3 && {
        text.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    }
}

fn sum_of(sums: &str, file: &str) -> Option<String> {
    let mut lines = sums.lines().filter_map(|l| l.split_once(char::is_whitespace));
    let (sum, _) = lines.find(|(_, name)| name.trim().trim_start_matches('*') == file)?;
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.into())
}

fn system(program: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join(program)
}

fn curl_args() -> Vec<OsString> {
    let args = "-q -sSfL --proto =https --proto-redir =https --connect-timeout 20 --speed-limit 500 --speed-time 45";
    args.split(' ').map(OsString::from).collect()
}

/// Downloads with the curl that comes with Windows.
pub(super) fn fetch(url: &str, ctx: &JobCtx, max: u64, out: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut args = curl_args();
    args.extend(["--".into(), url.into()]);
    let (mut size, mut problem) = (0, None);
    let result = process::run(&system("curl.exe"), &args, ctx, &mut |data| {
        size += data.len() as u64;
        if problem.is_none() && size <= max {
            problem = out(data).err();
        }
    })?;
    match problem {
        Some(e) => Err(e),
        None if size > max => Err(ConvertError::Link("linkTools", "the download is too big".into())),
        None if !result.success => Err(ConvertError::Link("offline", result.errors.join("\n"))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_sums() {
        for v in ["2026.12.12", "2026.12.12.232959"] {
            assert!(is_version(v), "{v}");
        }
        for v in ["", "..", "2026.12", r"2026.12.12\..", "2026..12.12", "nightly-2026.12.12"] {
            assert!(!is_version(v), "{v}");
        }
        let hash = "a".repeat(64);
        let sums = format!("{}  yt-dlp.exe\n{hash}  yt-dlp_win.zip\nbad  other.zip\n", "b".repeat(64));
        assert_eq!(sum_of(&sums, "yt-dlp_win.zip"), Some(hash));
        assert_eq!(sum_of(&sums, "other.zip"), None);
        assert_eq!(sum_of(&sums, "zip"), None);
    }

    #[test]
    fn needs_both_programs() {
        let dir = tempfile::tempdir().unwrap();
        let tools = LinkTools::new(dir.path().into());
        assert_eq!(tools.version(), None);
        assert_eq!(tools.ready().err().unwrap().code(), "linkTools");
        for v in ["2026.11.23", "2026.12.12"] {
            fs::create_dir(tools.folder(v)).unwrap();
            fs::write(tools.folder(v).join("yt-dlp.exe"), "").unwrap();
        }
        assert_eq!(tools.version(), None);
        fs::create_dir(tools.deno().parent().unwrap()).unwrap();
        fs::write(tools.deno(), "").unwrap();
        assert_eq!(tools.version().as_deref(), Some("2026.12.12"));
    }
}
