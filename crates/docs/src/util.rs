use byfiles_core::{ConvertError, Result};
use std::fs;
use std::io::{Read, Seek};
use std::path::Path;

pub fn failed(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::Failed(e.to_string())
}

pub fn invalid(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::InvalidInput(e.to_string())
}

/// Short private folder, so Office never meets a path over 260 characters or a file in use.
pub fn temp_dir() -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().prefix("byfiles-").tempdir()?)
}

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let data = fs::read(path)?;
    if data.is_empty() {
        return Err(invalid("the file is empty"));
    }
    Ok(data)
}

/// Decodes text of unknown encoding: BOM, then a declared charset, then UTF-8, then a guess.
pub fn decode_text(data: &[u8], declared: Option<&str>) -> String {
    if let Some((enc, skip)) = encoding_rs::Encoding::for_bom(data) {
        return enc.decode_without_bom_handling(&data[skip..]).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return s.to_owned();
    }
    if let Some(enc) = declared.and_then(|d| encoding_rs::Encoding::for_label(d.as_bytes())) {
        return enc.decode_without_bom_handling(data).0.into_owned();
    }
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    det.feed(data, true);
    let enc = det.guess(None, chardetng::Utf8Detection::Allow);
    enc.decode_without_bom_handling(data).0.into_owned()
}

/// Charset named in the first bytes of an HTML document.
pub fn html_charset(data: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&data[..data.len().min(2048)]).to_lowercase();
    let at = head.find("charset=")? + 8;
    let name: String = head[at..]
        .trim_start_matches(['"', '\'', ' '])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "-_:".contains(*c))
        .collect();
    (!name.is_empty()).then_some(name)
}

const MAX_ENTRIES: usize = 50_000;
const MAX_ENTRY: u64 = 512 << 20;
const MAX_TOTAL: u64 = 2 << 30;

/// Read-only zip package (docx, epub). Entries are only ever read into memory, within limits, so
/// hostile names cannot escape to disk and bombs stop early.
pub struct Package<R: Read + Seek> {
    zip: zip::ZipArchive<R>,
    budget: u64,
}

impl Package<fs::File> {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = fs::File::open(path)?;
        let mut magic = [0u8; 8];
        let n = file.read(&mut magic)?;
        file.rewind()?;
        if magic[..n].starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            // Encrypted OOXML is wrapped in a compound file instead of a zip.
            return Err(ConvertError::Password);
        }
        let zip = zip::ZipArchive::new(file).map_err(invalid)?;
        if zip.len() > MAX_ENTRIES {
            return Err(invalid("too many entries in the package"));
        }
        Ok(Self { zip, budget: MAX_TOTAL })
    }
}

impl<R: Read + Seek> Package<R> {
    /// `Ok(None)` when there is no such entry.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let entry = match self.zip.by_name(name) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(invalid(e)),
        };
        let limit = MAX_ENTRY.min(self.budget);
        let mut data = Vec::new();
        // The declared size may lie: count what really comes out.
        entry.take(limit + 1).read_to_end(&mut data).map_err(invalid)?;
        if data.len() as u64 > limit {
            return Err(invalid("the package expands to an unreasonable size"));
        }
        self.budget -= data.len() as u64;
        Ok(Some(data))
    }

    pub fn read_text(&mut self, name: &str) -> Result<Option<String>> {
        Ok(self.read(name)?.map(|d| decode_text(&d, None)))
    }

    pub fn require_text(&mut self, name: &str) -> Result<String> {
        self.read_text(name)?.ok_or_else(|| invalid(format!("missing {name}")))
    }
}

/// Resolves `href` against the folder of `base` inside a package. `None` if it leaves the package.
pub fn resolve_href(base: &str, href: &str) -> Option<String> {
    let href = href.split(['#', '?']).next().unwrap_or("");
    let href = percent_decode(href);
    if href.is_empty() || href.contains("://") {
        return None;
    }
    let mut parts: Vec<&str> = match base.rsplit_once('/') {
        Some((dir, _)) if !href.starts_with('/') => dir.split('/').filter(|p| !p.is_empty()).collect(),
        _ => Vec::new(),
    };
    for p in href.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (b.get(i + 1).and_then(|c| hex(*c)), b.get(i + 2).and_then(|c| hex(*c)))
        {
            out.push(h * 16 + l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Escapes for XML and HTML, dropping characters XML 1.0 forbids.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || matches!(c as u32, 0xFFFE | 0xFFFF) => {}
            c => out.push(c),
        }
    }
    out
}

pub fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>> {
    // DTDs stay disabled, which also rules out entity expansion attacks. EPUB pages may carry a
    // harmless doctype, but those go through the HTML parser.
    roxmltree::Document::parse_with_options(
        text.trim_start_matches('\u{feff}'),
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 20_000_000, ..Default::default() },
    )
    .map_err(invalid)
}
