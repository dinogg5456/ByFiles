use super::stage::{Entry, Kind, WriteProgress};
use byfiles_core::Result;
use std::collections::{HashMap, HashSet};
use std::fs::{self, FileTimes};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Recreates the tree under `root`. Paths were validated when they were read.
pub fn write(root: &Path, entries: Vec<Entry>, progress: &WriteProgress) -> Result<()> {
    fs::create_dir_all(root)?;
    let mut names = Names::default();
    let mut dirs: Vec<(PathBuf, SystemTime)> = Vec::new();
    let mut uses: HashMap<PathBuf, usize> = HashMap::new();
    for entry in &entries {
        if let Kind::File { blob, .. } = &entry.kind {
            *uses.entry(blob.clone()).or_default() += 1;
        }
    }
    // Folders first: on a file system that ignores case they keep their name and files give way.
    let (folders, files): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| matches!(e.kind, Kind::Dir));
    for entry in &files {
        if let Some((parent, _)) = entry.path.rsplit_once('/') {
            fs::create_dir_all(root.join(names.dir(parent)))?;
        }
    }
    for entry in folders {
        progress.check()?;
        let path = root.join(names.dir(&entry.path));
        fs::create_dir_all(&path)?;
        dirs.extend(entry.mtime.map(|t| (path, t)));
    }
    for entry in files {
        progress.check()?;
        let Kind::File { blob, size } = &entry.kind else { continue };
        let path = root.join(names.file(&entry.path));
        let left = uses.entry(blob.clone()).or_default();
        *left = left.saturating_sub(1);
        if *left == 0 {
            fs::rename(blob, &path)?;
        } else {
            fs::copy(blob, &path)?;
        }
        if let Some(time) = entry.mtime {
            set_time(&path, time);
        }
        progress.advance(*size);
    }
    // Last, because creating files inside changes the date of a folder.
    dirs.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
    for (path, time) in dirs {
        set_time(&path, time);
    }
    Ok(())
}

/// A date outside what NTFS can hold is not worth failing for.
fn set_time(path: &Path, time: SystemTime) {
    let _ = fs::set_times(path, FileTimes::new().set_modified(time));
}

/// Maps archive paths to names Windows accepts, without two entries landing on the same file.
#[derive(Default)]
struct Names {
    taken: HashSet<String>,
}

impl Names {
    fn dir(&mut self, path: &str) -> String {
        let fixed = path.split('/').map(windows_name).collect::<Vec<_>>().join("/");
        let mut key = fixed.to_lowercase();
        loop {
            self.taken.insert(key.clone());
            match key.rfind('/') {
                Some(i) => key.truncate(i),
                None => return fixed,
            }
        }
    }

    fn file(&mut self, path: &str) -> String {
        let fixed = path.split('/').map(windows_name).collect::<Vec<_>>().join("/");
        let (parent, name) = fixed.rsplit_once('/').map_or(("", fixed.as_str()), |(p, n)| (p, n));
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => name.split_at(i),
            _ => (name, ""),
        };
        for n in 1.. {
            let candidate = if n == 1 { name.to_string() } else { format!("{stem} ({n}){ext}") };
            let full = if parent.is_empty() { candidate } else { format!("{parent}/{candidate}") };
            if self.taken.insert(full.to_lowercase()) {
                return full;
            }
        }
        unreachable!()
    }
}

fn windows_name(part: &str) -> String {
    let mut name: String = part.chars().map(|c| if r#"<>"|?*"#.contains(c) { '_' } else { c }).collect();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    name
}
