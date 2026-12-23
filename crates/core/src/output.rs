use crate::{Result, detect_format};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Safe output: work happens in a private staging folder inside the output folder, and `commit`
/// moves the results to names that do not exist yet. Dropping it uncommitted removes everything.
pub struct OutputPlan {
    output_dir: PathBuf,
    staging: PathBuf,
    items: Vec<(PathBuf, String)>,
}

impl OutputPlan {
    pub fn new(output_dir: &Path) -> Result<Self> {
        fs::create_dir_all(output_dir)?;
        loop {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let staging = output_dir.join(format!(".byfiles-{}-{n}", std::process::id()));
            match fs::create_dir(&staging) {
                Ok(()) => {
                    return Ok(Self { output_dir: output_dir.into(), staging, items: Vec::new() });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Scratch space for intermediate files; never committed.
    pub fn staging(&self) -> &Path {
        &self.staging
    }

    /// Registers a file (or folder) named `name`, such as "report.docx", and returns the staging
    /// path to write it to. Names are sanitised; path separators cannot escape the output folder.
    pub fn file(&mut self, name: &str) -> PathBuf {
        let name = safe_name(name);
        let dir = self.staging.join(format!("o{}", self.items.len()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join(&name);
        self.items.push((path.clone(), name));
        path
    }

    /// Input's stem (with compound extensions removed) plus `suffix` and the extension.
    pub fn file_for(&mut self, input: &Path, suffix: &str, ext: &str) -> PathBuf {
        let stem = Self::stem(input);
        let name = if ext.is_empty() { format!("{stem}{suffix}") } else { format!("{stem}{suffix}.{ext}") };
        self.file(&name)
    }

    pub fn stem(input: &Path) -> String {
        let name = input.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(info) = detect_format(input) {
            let lower = name.to_lowercase();
            let longest = info.extensions.iter().filter(|e| lower.ends_with(&format!(".{e}"))).map(|e| e.len()).max();
            if let Some(cut) = longest.and_then(|l| name.get(..name.len() - l - 1)) {
                return cut.to_string();
            }
        }
        input.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Moves everything to its final name, adding " (2)" and so on when taken.
    pub fn commit(mut self) -> Result<Vec<PathBuf>> {
        let items = std::mem::take(&mut self.items);
        let mut done: Vec<PathBuf> = Vec::with_capacity(items.len());
        for (from, name) in items {
            match place(&from, &self.output_dir, &name) {
                Ok(p) => done.push(p),
                Err(e) => {
                    for p in done {
                        let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
                    }
                    return Err(e.into());
                }
            }
        }
        Ok(done)
    }
}

impl Drop for OutputPlan {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.staging);
    }
}

fn place(from: &Path, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let is_dir = fs::metadata(from)?.is_dir();
    let as_path = Path::new(name);
    let (stem, ext) = if is_dir {
        (name.to_string(), String::new())
    } else if let Some(s) = name.strip_suffix(".tar.gz") {
        (s.to_string(), ".tar.gz".into())
    } else {
        (
            as_path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            as_path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(),
        )
    };
    for n in 1.. {
        let target = if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}){ext}")) };
        // Atomically reserve the name so parallel jobs cannot pick the same one.
        if is_dir {
            match fs::create_dir(&target) {
                Ok(()) => {
                    fs::remove_dir(&target)?;
                    fs::rename(from, &target)?;
                    return Ok(target);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(_) => {
                if let Err(e) = fs::rename(from, &target) {
                    let _ = fs::remove_file(&target);
                    return Err(e);
                }
                return Ok(target);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// A file name Windows accepts, without path separators.
pub fn safe_name(name: &str) -> String {
    let clean: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(180).collect();
    let clean = clean.trim_end_matches(['.', ' ']).to_string();
    // Windows keeps these for devices, whatever the extension.
    let base = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p| base.strip_prefix(p).is_some_and(|n: &str| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if clean.is_empty() {
        "output".into()
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str()) || numbered("COM") || numbered("LPT") {
        format!("_{clean}")
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overwrites_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("byfiles-core-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), "original").unwrap();
        let mut p = OutputPlan::new(&dir).unwrap();
        fs::write(p.file("a.txt"), "new").unwrap();
        let out = p.commit().unwrap();
        assert_eq!(out[0].file_name().unwrap(), "a (2).txt");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "original");
        let mut p = OutputPlan::new(&dir).unwrap();
        fs::write(p.file("../evil.txt"), "x").unwrap();
        drop(p);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(OutputPlan::stem(Path::new("x/Copia.TAR.GZ")), "Copia");
        fs::remove_dir_all(&dir).unwrap();
    }
}
