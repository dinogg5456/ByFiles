#![allow(dead_code)]
use byfiles_core::{ConvertError, JobCtx, ReplaceCount, ReplaceRule};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
pub const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006";

pub fn dir() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("byfiles test ñ ").tempdir().unwrap()
}

pub fn zip_file(path: &Path, parts: &[(&str, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, data) in parts {
        z.start_file(*name, SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

/// `parts`: name, content type and content. The first one is the main part. Relationships are
/// given as parts with an empty content type.
pub fn office(path: &Path, parts: &[(&str, &str, String)]) {
    let mut types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"bin\" ContentType=\"application/octet-stream\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>"
    );
    for (name, kind, _) in parts.iter().filter(|p| !p.1.is_empty()) {
        types.push_str(&format!("<Override PartName=\"/{name}\" ContentType=\"application/{kind}\"/>"));
    }
    types.push_str("</Types>");
    let mut all = vec![("[Content_Types].xml", types.into_bytes())];
    if !parts.iter().any(|p| p.0 == "_rels/.rels") {
        all.push(("_rels/.rels", rels(&[("rId1", "officeDocument", parts[0].0)]).into_bytes()));
    }
    all.extend(parts.iter().map(|(n, _, c)| (*n, c.clone().into_bytes())));
    zip_file(path, &all);
}

pub fn rels(list: &[(&str, &str, &str)]) -> String {
    let mut out = format!("<Relationships xmlns=\"{PKG}/relationships\">");
    for (id, kind, target) in list {
        let kind = if kind.contains("://") { kind.to_string() } else { format!("{R}/{kind}") };
        out.push_str(&format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>"));
    }
    out + "</Relationships>"
}

pub const DOCX: &str = "vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

pub fn body(content: &str) -> String {
    format!("<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:mc=\"{MC}\"><w:body>{content}</w:body></w:document>")
}

pub fn docx(path: &Path, content: &str) -> PathBuf {
    office(path, &[("word/document.xml", DOCX, body(content))]);
    path.into()
}

pub fn raw(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut out).unwrap();
    Some(out)
}

pub fn part(path: &Path, name: &str) -> String {
    String::from_utf8(raw(path, name).unwrap_or_else(|| panic!("no {name}"))).unwrap()
}

pub fn rule(find: &str, replace: &str) -> ReplaceRule {
    ReplaceRule { find: find.into(), replace: replace.into(), ..Default::default() }
}

pub fn count(path: &Path, rules: &[ReplaceRule]) -> ReplaceCount {
    byfiles_office::count_matches(path, rules, &JobCtx::silent()).unwrap()
}

/// Replaces, checks that as many as counted, and returns the new file.
pub fn replace(path: &Path, rules: &[ReplaceRule]) -> PathBuf {
    let out = path.parent().unwrap().join("out");
    let mut files = byfiles_office::replace_text(path, rules, &out, &JobCtx::silent()).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].extension(), path.extension());
    files.remove(0)
}

pub fn code<T: std::fmt::Debug>(r: Result<T, ConvertError>) -> &'static str {
    r.unwrap_err().code()
}
