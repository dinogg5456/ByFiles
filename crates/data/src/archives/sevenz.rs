use super::stage::{BlobReader, Entry, Kind, Meta, Stage, WriteProgress, from_windows_time};
use byfiles_core::{ConvertError, Result};
use sevenz_rust2::encoder_options::Lzma2Options;
use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, Error, NtTime, Password, SourceReader};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

/// Dictionaries above this would exhaust memory; 7-Zip's own maximum preset uses 64 MiB.
const MAX_MEMORY_KB: usize = 2 << 20;
/// Small files are compressed together, which is both smaller and much faster.
const BLOCK_BYTES: u64 = 32 << 20;
const BLOCK_FILES: usize = 2000;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// The high half of the attributes then holds a Unix mode.
const UNIX_EXTENSION: u32 = 0x8000;

pub fn read(input: &Path, password: Option<&str>, stage: &mut Stage) -> Result<()> {
    let source = BufReader::new(File::open(input)?);
    let secret = password.map_or_else(Password::empty, Password::new);
    let given = password.is_some();
    let mut reader =
        ArchiveReader::new_with_memory_limit(source, secret, MAX_MEMORY_KB).map_err(|e| read_error(e, given))?;
    let archive = reader.archive();
    let total = archive.files.iter().fold(0u64, |sum, f| sum.saturating_add(f.size));
    stage.declare(archive.files.len(), total)?;
    let encrypted = (0..archive.files.len()).any(|i| archive.is_file_encrypted(i));
    if encrypted && !given {
        return Err(ConvertError::Password);
    }
    // The library only carries its own error type through the callback.
    let mut failure = None;
    let result = reader.for_each_entries(|entry, data| match unpack(entry, data, encrypted, stage) {
        Ok(()) => Ok(true),
        Err(e) => {
            failure = Some(e);
            Err(Error::Other("stopped".into()))
        }
    });
    match failure {
        Some(e) => Err(e),
        None => result.map_err(|e| read_error(e, encrypted)),
    }
}

fn unpack(entry: &ArchiveEntry, data: &mut dyn std::io::Read, encrypted: bool, stage: &mut Stage) -> Result<()> {
    if entry.is_anti_item {
        return Ok(());
    }
    let attributes = if entry.has_windows_attributes { entry.windows_attributes } else { 0 };
    let unix = (attributes & UNIX_EXTENSION != 0).then_some(attributes >> 16);
    let meta = Meta {
        mtime: entry.has_last_modified_date.then(|| from_windows_time(entry.last_modified_date.into())).flatten(),
        mode: unix.map(|m| m & 0o777).filter(|m| *m != 0),
        encrypted,
    };
    if unix.is_some_and(|m| m & 0o170000 == 0o120000) || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        stage.symlink_from(&entry.name, meta, data)
    } else if entry.is_directory {
        stage.dir(&entry.name, meta)
    } else {
        stage.file(&entry.name, meta, data).map(|_| ())
    }
}

fn read_error(e: Error, encrypted: bool) -> ConvertError {
    match e {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => ConvertError::Password,
        Error::UnsupportedCompressionMethod(m) => ConvertError::Unsupported(format!("7z compression method {m}")),
        Error::Unsupported(m) => ConvertError::Unsupported(m.into()),
        Error::MaxMemLimited { .. } => ConvertError::Unsupported("the 7z file needs too much memory".into()),
        // With a wrong password the data decrypts to noise.
        _ if encrypted => ConvertError::Password,
        Error::Io(e, _) => ConvertError::InvalidInput(e.to_string()),
        e => ConvertError::InvalidInput(e.to_string()),
    }
}

pub fn write(out: &Path, entries: &[Entry], progress: &WriteProgress) -> Result<()> {
    let mut writer = ArchiveWriter::new(BufWriter::new(File::create(out)?)).map_err(|e| progress.error(e))?;
    let mut block: Vec<(ArchiveEntry, SourceReader<BlobReader>)> = Vec::new();
    let mut block_bytes = 0;
    for entry in entries {
        progress.check()?;
        match &entry.kind {
            Kind::File { blob, size } if *size > 0 => {
                if block_bytes + size > BLOCK_BYTES || block.len() >= BLOCK_FILES {
                    flush(&mut writer, &mut block, block_bytes, progress)?;
                    block_bytes = 0;
                }
                block.push((describe(entry), SourceReader::new(progress.open(blob)?)));
                block_bytes += size;
            }
            _ => {
                writer.push_archive_entry::<BlobReader>(describe(entry), None).map_err(|e| progress.error(e))?;
            }
        }
    }
    flush(&mut writer, &mut block, block_bytes, progress)?;
    let file = writer.finish().map_err(|e| progress.error(e))?;
    file.into_inner().map_err(|e| ConvertError::Io(e.into_error()))?;
    Ok(())
}

fn flush<W: std::io::Write + std::io::Seek>(
    writer: &mut ArchiveWriter<W>,
    block: &mut Vec<(ArchiveEntry, SourceReader<BlobReader>)>,
    bytes: u64,
    progress: &WriteProgress,
) -> Result<()> {
    if block.is_empty() {
        return Ok(());
    }
    // Splitting the work costs a little compression, so only big blocks use several threads.
    let threads =
        if bytes > BLOCK_BYTES { std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) } else { 1 };
    let options = Lzma2Options::from_level_mt(5, threads as u32, 32 << 20);
    writer.set_content_methods(vec![options.into()]);
    let (entries, readers) = block.drain(..).unzip();
    writer.push_archive_entries(entries, readers).map_err(|e| progress.error(e))?;
    Ok(())
}

fn describe(entry: &Entry) -> ArchiveEntry {
    let mut out = match entry.kind {
        Kind::Dir => ArchiveEntry::new_directory(&entry.path),
        Kind::File { .. } => ArchiveEntry::new_file(&entry.path),
    };
    if let Some(time) = entry.mtime.and_then(|t| NtTime::try_from(t).ok()) {
        out.has_last_modified_date = true;
        out.last_modified_date = time;
    }
    out
}
