use super::path::unsafe_path;
use super::stage::{Entry, Kind, Meta, Stage, WriteProgress};
use byfiles_core::{ConvertError, Result};
use flate2::Compression;
use flate2::bufread::MultiGzDecoder;
use flate2::write::GzEncoder;
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tar::{Archive, Builder, EntryType, Header};

/// A tar has no index, so progress follows the position in the input file.
struct Counting<R> {
    inner: R,
    position: Arc<AtomicU64>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.position.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

pub fn read(input: &Path, gzip: bool, stage: &mut Stage) -> Result<()> {
    let file = File::open(input)?;
    let size = file.metadata()?.len().max(1);
    let position = Arc::new(AtomicU64::new(0));
    let source = BufReader::with_capacity(64 * 1024, Counting { inner: file, position: position.clone() });
    stage.set_fraction(move |_| position.load(Ordering::Relaxed) as f32 / size as f32);
    if gzip { read_entries(MultiGzDecoder::new(source), stage) } else { read_entries(source, stage) }
}

fn read_entries(source: impl Read, stage: &mut Stage) -> Result<()> {
    let mut archive = Archive::new(source);
    for entry in archive.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        let kind = entry.header().entry_type();
        if kind.is_pax_global_extensions() {
            continue;
        }
        let name = decode(&entry.path_bytes());
        let meta = Meta {
            mtime: entry.header().mtime().ok().and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s))),
            mode: entry.header().mode().ok().map(|m| m & 0o777),
            encrypted: false,
        };
        let link = entry.link_name_bytes().map(|l| decode(&l));
        match kind {
            EntryType::Directory => stage.dir(&name, meta)?,
            EntryType::Symlink => stage.symlink(&name, &link.ok_or_else(|| unsafe_path(&name))?, meta)?,
            EntryType::Link => stage.hardlink(&name, &link.ok_or_else(|| unsafe_path(&name))?, meta)?,
            EntryType::Char | EntryType::Block | EntryType::Fifo => {
                return Err(ConvertError::Unsupported(format!("device file inside the archive: {name}")));
            }
            // Old tar programs mark folders only with a trailing slash.
            _ if name.ends_with('/') => stage.dir(&name, meta)?,
            _ => {
                let expected = entry.size();
                if stage.file(&name, meta, &mut entry)? != expected {
                    return Err(ConvertError::InvalidInput("the archive is cut short".into()));
                }
            }
        }
    }
    check_rest(archive.into_inner())
}

/// Reading to the end makes gzip verify its checksum. Trailing garbage after a complete stream is
/// tolerated, as gzip itself does.
fn check_rest(mut rest: impl Read) -> Result<()> {
    const MAX_REST: u64 = 64 << 20;
    match io::copy(&mut (&mut rest).take(MAX_REST), &mut io::sink()) {
        Err(e) if !e.to_string().contains("header") => Err(damaged(e)),
        _ => Ok(()),
    }
}

fn damaged(e: io::Error) -> ConvertError {
    ConvertError::InvalidInput(e.to_string())
}

/// Names carry no encoding; those that are not UTF-8 usually come from old Windows programs.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => match encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0 {
            Cow::Borrowed(text) => text.to_string(),
            Cow::Owned(text) => text,
        },
    }
}

pub fn write(out: &Path, gzip: bool, entries: &[Entry], progress: &WriteProgress) -> Result<()> {
    let file = BufWriter::new(File::create(out)?);
    let mut file = if gzip {
        let encoder = write_entries(GzEncoder::new(file, Compression::default()), entries, progress)?;
        encoder.finish()?
    } else {
        write_entries(file, entries, progress)?
    };
    file.flush()?;
    Ok(())
}

fn write_entries<W: Write>(out: W, entries: &[Entry], progress: &WriteProgress) -> Result<W> {
    let mut tar = Builder::new(out);
    for entry in entries {
        progress.check()?;
        let mut header = Header::new_gnu();
        header.set_mtime(seconds(entry.mtime));
        match &entry.kind {
            Kind::Dir => {
                header.set_entry_type(EntryType::Directory);
                header.set_mode(entry.mode.unwrap_or(0o755));
                header.set_size(0);
                append(&mut tar, header, &format!("{}/", entry.path), io::empty()).map_err(|e| progress.error(e))?;
            }
            Kind::File { blob, size } => {
                header.set_entry_type(EntryType::Regular);
                header.set_mode(entry.mode.unwrap_or(0o644));
                header.set_size(*size);
                append(&mut tar, header, &entry.path, progress.open(blob)?).map_err(|e| progress.error(e))?;
            }
        }
    }
    tar.into_inner().map_err(|e| progress.error(e))
}

/// Without an explicit UTF-8 name, the tar in Windows and Explorer read accents wrong.
fn append<W: Write>(tar: &mut Builder<W>, mut header: Header, path: &str, data: impl Read) -> io::Result<()> {
    if path.is_ascii() {
        return tar.append_data(&mut header, path, data);
    }
    tar.append_pax_extensions([("path", path.as_bytes())])?;
    // Only for programs too old to know the extension.
    let fallback: String = path.chars().map(|c| if c.is_ascii() { c } else { '_' }).take(99).collect();
    header.set_path(fallback)?;
    header.set_cksum();
    tar.append(&header, data)
}

fn seconds(time: Option<SystemTime>) -> u64 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}
