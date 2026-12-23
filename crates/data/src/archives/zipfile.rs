use super::stage::{Entry, Kind, Meta, Stage, WriteProgress};
use byfiles_core::{ConvertError, Result};
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use std::fs::File;
use std::io::{self, BufReader, BufWriter};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zip::result::ZipError;
use zip::write::{ExtendedFileOptions, FileOptions};
use zip::{ExtraField, System, ZipArchive, ZipWriter};

pub fn read(input: &Path, password: Option<&str>, stage: &mut Stage) -> Result<()> {
    let mut archive = ZipArchive::new(BufReader::new(File::open(input)?)).map_err(|e| read_error(e, false))?;
    let mut total = 0u64;
    let mut encrypted = false;
    for i in 0..archive.len() {
        let entry = archive.by_index_data(i).map_err(|e| read_error(e, false))?;
        total = total.saturating_add(entry.size());
        encrypted |= entry.encrypted();
    }
    if encrypted && password.is_none() {
        return Err(ConvertError::Password);
    }
    stage.declare(archive.len(), total)?;
    for i in 0..archive.len() {
        let protected = archive.by_index_data(i).map_err(|e| read_error(e, false))?.encrypted();
        let mut file = match password.filter(|_| protected) {
            Some(p) => archive.by_index_decrypt(i, p.as_bytes()),
            None => archive.by_index(i),
        }
        .map_err(|e| read_error(e, protected))?;
        let name = file.name().map_err(|e| read_error(e, false))?.into_owned();
        let meta = Meta {
            mtime: modified(&file),
            // For other systems the library makes one up.
            mode: file.unix_mode().filter(|_| file.system() == System::Unix).map(|m| m & 0o777).filter(|m| *m != 0),
            encrypted: protected,
        };
        if file.is_symlink() {
            stage.symlink_from(&name, meta, &mut file)?;
        } else if file.is_dir() {
            stage.dir(&name, meta)?;
        } else {
            stage.file(&name, meta, &mut file)?;
        }
    }
    Ok(())
}

/// The plain zip date is local time with two second steps; the extra fields are exact.
fn modified<R: io::Read>(file: &zip::read::ZipFile<'_, R>) -> Option<SystemTime> {
    for field in file.extra_data_fields() {
        match field {
            ExtraField::ExtendedTimestamp(t) => {
                if let Some(seconds) = t.mod_time() {
                    return Some(UNIX_EPOCH + Duration::from_secs(seconds.into()));
                }
            }
            ExtraField::Ntfs(t) if t.mtime() != 0 => return super::stage::from_windows_time(t.mtime()),
            _ => {}
        }
    }
    let t = file.last_modified()?;
    let (h, m, s) = (t.hour().into(), t.minute().into(), t.second().into());
    let local = Local.with_ymd_and_hms(t.year().into(), t.month().into(), t.day().into(), h, m, s).earliest()?;
    Some(local.into())
}

fn read_error(e: ZipError, encrypted: bool) -> ConvertError {
    match e {
        ZipError::InvalidPassword => ConvertError::Password,
        _ if encrypted => ConvertError::Password,
        ZipError::UnsupportedArchive(text) => ConvertError::Unsupported(text.into()),
        ZipError::CompressionMethodNotSupported(n) => ConvertError::Unsupported(format!("zip compression method {n}")),
        e => ConvertError::InvalidInput(e.to_string()),
    }
}

pub fn write(out: &Path, entries: &[Entry], progress: &WriteProgress) -> Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(out)?));
    for entry in entries {
        progress.check()?;
        let mut options = options(entry).map_err(|e| progress.error(e))?;
        match &entry.kind {
            Kind::Dir => zip.add_directory(entry.path.as_str(), options).map_err(|e| progress.error(e))?,
            Kind::File { blob, size } => {
                // Deflate can grow incompressible data slightly, hence the margin under 4 GiB.
                options = options.large_file(*size > 0xF000_0000);
                zip.start_file(entry.path.as_str(), options).map_err(|e| progress.error(e))?;
                io::copy(&mut progress.open(blob)?, &mut zip).map_err(|e| progress.error(e))?;
            }
        }
    }
    let file = zip.finish().map_err(|e| progress.error(e))?;
    file.into_inner().map_err(|e| ConvertError::Io(e.into_error()))?;
    Ok(())
}

fn options(entry: &Entry) -> zip::result::ZipResult<FileOptions<'static, 'static, ExtendedFileOptions>> {
    let mut options =
        FileOptions::<ExtendedFileOptions>::default().last_modified_time(zip::DateTime::default()).system(System::Unix);
    if let Some(mode) = entry.mode {
        options = options.unix_permissions(mode);
    }
    let Some(time) = entry.mtime else { return Ok(options) };
    let local = DateTime::<Local>::from(time);
    let parts =
        (local.month() as u8, local.day() as u8, local.hour() as u8, local.minute() as u8, local.second() as u8);
    if let Ok(year) = u16::try_from(local.year())
        && let Ok(dos) = zip::DateTime::from_date_and_time(year, parts.0, parts.1, parts.2, parts.3, parts.4)
    {
        options = options.last_modified_time(dos);
    }
    // The field is a signed 32-bit number for most readers.
    if let Ok(seconds) = i32::try_from(local.timestamp())
        && let Ok(seconds) = u32::try_from(seconds)
    {
        options = options.with_extended_timestamp(Some(seconds), None, None)?;
    }
    Ok(options)
}
