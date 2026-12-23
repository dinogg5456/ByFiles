pub mod docx;
pub mod epub;
pub mod html;
pub mod md;
pub mod pptx;
pub mod sheet;
pub mod txt;

use crate::util::failed;
use byfiles_core::Result;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Minimal zip writer for docx, epub and pptx.
pub struct Pack {
    zip: ZipWriter<BufWriter<File>>,
}

impl Pack {
    pub fn create(path: &Path) -> Result<Self> {
        Ok(Self { zip: ZipWriter::new(BufWriter::new(File::create(path)?)) })
    }

    pub fn add(&mut self, name: &str, data: impl AsRef<[u8]>) -> Result<()> {
        self.entry(name, data.as_ref(), CompressionMethod::Deflated)
    }

    /// Without compression: already compressed images, and the mimetype of an EPUB.
    pub fn store(&mut self, name: &str, data: impl AsRef<[u8]>) -> Result<()> {
        self.entry(name, data.as_ref(), CompressionMethod::Stored)
    }

    fn entry(&mut self, name: &str, data: &[u8], method: CompressionMethod) -> Result<()> {
        self.zip.start_file(name, SimpleFileOptions::default().compression_method(method)).map_err(failed)?;
        Ok(self.zip.write_all(data)?)
    }

    pub fn finish(self) -> Result<()> {
        self.zip.finish().map_err(failed)?.flush()?;
        Ok(())
    }
}

/// UTC time as `2026-01-31T10:20:30Z`.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = ((secs / 86400) as i64, secs % 86400);
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

pub fn image_ext(kind: &str) -> &str {
    match kind {
        "jpeg" => "jpg",
        "svg+xml" => "svg",
        k => k,
    }
}
