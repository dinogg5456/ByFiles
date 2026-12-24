//! Unpacked entries, waiting on disk to be written in the target format.
use super::path;
use byfiles_core::{ConvertError, JobCtx, Result};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Protection against archive bombs. High enough for any real archive.
#[derive(Clone, Copy)]
pub struct Limits {
    pub entries: usize,
    pub total: u64,
    /// Expansion ratio, only enforced once `ratio_floor` bytes have been unpacked.
    pub ratio: u64,
    pub ratio_floor: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { entries: 500_000, total: 256 << 30, ratio: 1000, ratio_floor: 1 << 30 }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Meta {
    pub mtime: Option<SystemTime>,
    /// Unix permission bits, when the source has them.
    pub mode: Option<u32>,
    pub encrypted: bool,
}

#[derive(Clone)]
pub enum Kind {
    Dir,
    /// Several entries can share a blob when the archive had links.
    File {
        blob: PathBuf,
        size: u64,
    },
}

#[derive(Clone)]
pub struct Entry {
    pub path: String,
    pub kind: Kind,
    pub mtime: Option<SystemTime>,
    pub mode: Option<u32>,
}

struct Link {
    path: String,
    target: String,
    mtime: Option<SystemTime>,
}

/// A file being unpacked.
pub struct Blob {
    file: File,
    path: PathBuf,
    size: u64,
}

pub struct Stage<'a> {
    dir: PathBuf,
    input_size: u64,
    limits: Limits,
    ctx: &'a JobCtx,
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    links: Vec<Link>,
    blobs: u64,
    written: u64,
    seen: usize,
    /// 0-1, from the bytes unpacked so far.
    fraction: Box<dyn Fn(u64) -> f32 + 'a>,
}

const BUFFER: usize = 128 * 1024;
const MAX_LINK_TARGET: u64 = 32 * 1024;

impl<'a> Stage<'a> {
    pub fn new(dir: PathBuf, input_size: u64, limits: Limits, ctx: &'a JobCtx) -> Self {
        Self {
            dir,
            input_size,
            limits,
            ctx,
            entries: Vec::new(),
            index: HashMap::new(),
            links: Vec::new(),
            blobs: 0,
            written: 0,
            seen: 0,
            fraction: Box::new(|_| 0.0),
        }
    }

    pub fn set_fraction(&mut self, fraction: impl Fn(u64) -> f32 + 'a) {
        self.fraction = Box::new(fraction);
    }

    /// Checks what the archive claims to hold before unpacking anything.
    pub fn declare(&mut self, entries: usize, bytes: u64) -> Result<()> {
        self.check_entries(entries)?;
        self.check_size(bytes)?;
        self.set_fraction(move |done| done as f32 / bytes.max(1) as f32);
        Ok(())
    }

    fn check_entries(&self, count: usize) -> Result<()> {
        if count > self.limits.entries {
            return Err(ConvertError::InvalidInput(format!(
                "too many files inside the archive (over {})",
                self.limits.entries
            )));
        }
        Ok(())
    }

    fn check_size(&self, bytes: u64) -> Result<()> {
        let bomb = bytes > self.limits.ratio_floor && bytes / self.input_size.max(1) > self.limits.ratio;
        if bytes > self.limits.total || bomb {
            return Err(ConvertError::InvalidInput("the archive expands to a suspicious size".into()));
        }
        Ok(())
    }

    fn count_entry(&mut self) -> Result<()> {
        self.ctx.check()?;
        self.seen += 1;
        self.check_entries(self.seen)
    }

    pub fn dir(&mut self, name: &str, meta: Meta) -> Result<()> {
        self.count_entry()?;
        if let Some(path) = path::clean(name)? {
            self.put(Entry { path, kind: Kind::Dir, mtime: meta.mtime, mode: meta.mode });
        }
        Ok(())
    }

    /// Unpacks a file and returns how many bytes it had.
    pub fn file(&mut self, name: &str, meta: Meta, reader: &mut dyn Read) -> Result<u64> {
        path::clean(name)?;
        let mut blob = self.begin()?;
        let mut buffer = vec![0; BUFFER];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => self.write(&mut blob, &buffer[..n])?,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // A wrong password that passes the header check only shows up as damaged data.
                Err(_) if meta.encrypted => return Err(ConvertError::Password),
                Err(e) => return Err(ConvertError::InvalidInput(e.to_string())),
            }
        }
        let size = blob.size;
        self.end(name, meta, blob)?;
        Ok(size)
    }

    pub fn begin(&mut self) -> Result<Blob> {
        self.count_entry()?;
        self.blobs += 1;
        let path = self.dir.join(self.blobs.to_string());
        Ok(Blob { file: File::create_new(&path)?, path, size: 0 })
    }

    pub fn write(&mut self, blob: &mut Blob, data: &[u8]) -> Result<()> {
        self.ctx.check()?;
        blob.size += data.len() as u64;
        self.written += data.len() as u64;
        self.check_size(self.written)?;
        blob.file.write_all(data)?;
        self.ctx.progress((self.fraction)(self.written).clamp(0.0, 1.0) * 0.5, "reading");
        Ok(())
    }

    pub fn end(&mut self, name: &str, meta: Meta, blob: Blob) -> Result<()> {
        let path = path::clean(name)?.ok_or_else(|| path::unsafe_path(name))?;
        let kind = Kind::File { blob: blob.path, size: blob.size };
        self.put(Entry { path, kind, mtime: meta.mtime, mode: meta.mode });
        Ok(())
    }

    /// `target` is relative to the link, as symbolic links are.
    pub fn symlink(&mut self, name: &str, target: &str, meta: Meta) -> Result<()> {
        self.count_entry()?;
        let path = path::clean(name)?.ok_or_else(|| path::unsafe_path(name))?;
        let target = path::link_target(&path, target)?;
        self.links.push(Link { path, target, mtime: meta.mtime });
        Ok(())
    }

    /// `target` is relative to the archive root, as hard links are.
    pub fn hardlink(&mut self, name: &str, target: &str, meta: Meta) -> Result<()> {
        self.count_entry()?;
        let path = path::clean(name)?.ok_or_else(|| path::unsafe_path(name))?;
        let target = path::clean(target)?.ok_or_else(|| path::unsafe_path(target))?;
        self.links.push(Link { path, target, mtime: meta.mtime });
        Ok(())
    }

    /// For formats that store the target of a link as the content of the entry.
    pub fn symlink_from(&mut self, name: &str, meta: Meta, reader: &mut dyn Read) -> Result<()> {
        let mut target = Vec::new();
        if let Err(e) = reader.take(MAX_LINK_TARGET).read_to_end(&mut target) {
            return Err(if meta.encrypted {
                ConvertError::Password
            } else {
                ConvertError::InvalidInput(e.to_string())
            });
        }
        self.symlink(name, &String::from_utf8_lossy(&target), meta)
    }

    /// The last entry with a given path wins, as in tar.
    fn put(&mut self, entry: Entry) {
        match self.index.get(&entry.path) {
            Some(&i) => self.entries[i] = entry,
            None => {
                self.index.insert(entry.path.clone(), self.entries.len());
                self.entries.push(entry);
            }
        }
    }

    pub fn finish(mut self) -> Result<Vec<Entry>> {
        self.resolve_links()?;
        self.check_tree()?;
        Ok(self.entries)
    }

    /// Creating links on Windows needs privileges, so each one becomes a copy of its target.
    fn resolve_links(&mut self) -> Result<()> {
        let mut pending = std::mem::take(&mut self.links);
        while !pending.is_empty() {
            let before = pending.len();
            let mut waiting = Vec::new();
            for link in pending {
                self.ctx.check()?;
                if !self.resolve(&link)? {
                    waiting.push(link);
                }
            }
            if waiting.len() == before {
                let Link { path, target, .. } = &waiting[0];
                return Err(ConvertError::InvalidInput(format!("link to something missing: {path} -> {target}")));
            }
            pending = waiting;
        }
        Ok(())
    }

    fn resolve(&mut self, link: &Link) -> Result<bool> {
        if let Some(&i) = self.index.get(&link.target)
            && let Kind::File { size, .. } = self.entries[i].kind
        {
            self.written += size;
            self.check_size(self.written)?;
            let copy = Entry { path: link.path.clone(), mtime: link.mtime, ..self.entries[i].clone() };
            self.put(copy);
            return Ok(true);
        }
        let inside = format!("{}/", link.target);
        if link.target.is_empty() || link.path == link.target || link.path.starts_with(&inside) {
            return Err(ConvertError::InvalidInput(format!("link that contains itself: {}", link.path)));
        }
        let children: Vec<Entry> = self.entries.iter().filter(|e| e.path.starts_with(&inside)).cloned().collect();
        if children.is_empty() && !self.index.contains_key(&link.target) {
            return Ok(false);
        }
        self.put(Entry { path: link.path.clone(), kind: Kind::Dir, mtime: link.mtime, mode: None });
        for mut child in children {
            self.count_entry()?;
            if let Kind::File { size, .. } = child.kind {
                self.written += size;
                self.check_size(self.written)?;
            }
            child.path = format!("{}/{}", link.path, &child.path[inside.len()..]);
            self.put(child);
        }
        Ok(true)
    }

    /// The same name cannot be both a file and a folder.
    fn check_tree(&self) -> Result<()> {
        let files: HashSet<&str> =
            self.entries.iter().filter(|e| matches!(e.kind, Kind::File { .. })).map(|e| e.path.as_str()).collect();
        for entry in &self.entries {
            let conflict = entry.path.match_indices('/').any(|(i, _)| files.contains(&entry.path[..i]));
            if conflict {
                return Err(path::unsafe_path(&entry.path));
            }
        }
        Ok(())
    }
}

/// Second half of the job. Hands out readers that report progress and stop on cancellation.
#[derive(Clone)]
pub struct WriteProgress {
    ctx: JobCtx,
    total: u64,
    done: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl WriteProgress {
    pub fn new(ctx: &JobCtx, entries: &[Entry]) -> Self {
        let total = entries.iter().map(|e| if let Kind::File { size, .. } = e.kind { size } else { 0 }).sum();
        Self { ctx: ctx.clone(), total, done: Default::default() }
    }

    pub fn check(&self) -> Result<()> {
        self.ctx.check()
    }

    pub fn advance(&self, bytes: u64) {
        let done = self.done.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed) + bytes;
        self.ctx.progress(0.5 + 0.5 * (done as f32 / self.total.max(1) as f32).min(1.0), "writing");
    }

    pub fn open(&self, blob: &Path) -> Result<BlobReader> {
        self.check()?;
        Ok(BlobReader::new(blob, self.clone()))
    }

    /// An error caused by cancelling inside a library comes back as something else.
    pub fn error(&self, e: impl std::fmt::Display) -> ConvertError {
        self.check().err().unwrap_or_else(|| ConvertError::Failed(e.to_string()))
    }
}

/// Opens the file on first use, so thousands can be queued without running out of handles.
pub struct BlobReader {
    state: State,
    progress: WriteProgress,
}

enum State {
    Waiting(PathBuf),
    Open(File),
    Finished,
}

impl BlobReader {
    fn new(path: &Path, progress: WriteProgress) -> Self {
        Self { state: State::Waiting(path.into()), progress }
    }
}

impl Read for BlobReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.progress.check().map_err(|e| io::Error::other(e.to_string()))?;
        if let State::Waiting(path) = &self.state {
            self.state = State::Open(File::open(path)?);
        }
        let State::Open(file) = &mut self.state else { return Ok(0) };
        let n = file.read(buf)?;
        self.progress.advance(n as u64);
        if n == 0 && !buf.is_empty() {
            self.state = State::Finished;
        }
        Ok(n)
    }
}

/// From 100 ns steps since 1601.
pub fn from_windows_time(ticks: u64) -> Option<SystemTime> {
    const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let since_unix = i128::from(ticks) - UNIX_EPOCH_TICKS;
    let nanos = u64::try_from(since_unix.unsigned_abs()).ok()?;
    let gap = std::time::Duration::new(nanos / 10_000_000, (nanos % 10_000_000) as u32 * 100);
    if since_unix >= 0 { SystemTime::UNIX_EPOCH.checked_add(gap) } else { SystemTime::UNIX_EPOCH.checked_sub(gap) }
}
