//! The zip package of an Office file: parts are read within limits and copied untouched unless edited.
use crate::xml::{Edits, Ev, invalid, walk};
use byfiles_core::{ConvertError, JobCtx, Result};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;

const MAX_ENTRIES: usize = 50_000;
const MAX_ENTRY: u64 = 512 << 20;
const MAX_TOTAL: u64 = 2 << 30;
const TYPES: &str = "[Content_Types].xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Word,
    Sheet,
    Slides,
}

pub struct Part {
    pub name: String,
    pub kind: String,
}

pub struct Package {
    zip: zip::ZipArchive<BufReader<File>>,
    /// Lower case, because part names ignore case.
    index: HashMap<String, usize>,
    budget: u64,
    pub parts: Vec<Part>,
    pub kind: Kind,
    /// Name of the main part.
    pub main: String,
    utf16: HashSet<usize>,
    edited: HashMap<usize, String>,
    removed: HashSet<usize>,
}

pub struct Rel {
    pub kind: String,
    pub target: String,
    pub at: std::ops::Range<usize>,
}

fn key(name: &str) -> String {
    name.trim_start_matches('/').replace('\\', "/").to_lowercase()
}

impl Package {
    pub fn open(path: &Path) -> Result<Self> {
        if !byfiles_core::detect_format(path).is_some_and(|f| crate::FORMATS.contains(&f.id)) {
            return Err(ConvertError::Unsupported("only Word, Excel and PowerPoint files".into()));
        }
        let mut file = File::open(path)?;
        let mut magic = [0u8; 4];
        let n = file.read(&mut magic)?;
        if magic[..n] == [0xD0, 0xCF, 0x11, 0xE0] {
            return Err(compound(file));
        }
        file.rewind()?;
        let zip = zip::ZipArchive::new(BufReader::new(file)).map_err(invalid)?;
        if zip.len() > MAX_ENTRIES {
            return Err(invalid("too many entries in the package"));
        }
        let mut names = Vec::with_capacity(zip.len());
        for i in 0..zip.len() {
            names.push(zip.name_for_index(i).transpose().map_err(invalid)?.unwrap_or_default().into_owned());
        }
        let mut p = Self {
            zip,
            index: names.iter().enumerate().map(|(i, n)| (key(n), i)).collect(),
            budget: MAX_TOTAL,
            parts: Vec::new(),
            kind: Kind::Word,
            main: String::new(),
            utf16: HashSet::new(),
            edited: HashMap::new(),
            removed: HashSet::new(),
        };
        let types = p.text(TYPES)?.ok_or_else(|| invalid("not an Office file"))?;
        let mut by_ext = HashMap::new();
        let mut by_name = HashMap::new();
        walk(&types, |_, name, ev, _| {
            if let Ev::Open(tag) = ev
                && let Some(kind) = tag.attr("ContentType")
            {
                if let (true, Some(e)) = (name == "Default", tag.attr("Extension")) {
                    by_ext.insert(e.to_lowercase(), kind);
                } else if let (true, Some(n)) = (name == "Override", tag.attr("PartName")) {
                    by_name.insert(key(&n), kind);
                }
            }
            Ok(())
        })?;
        p.parts = names
            .into_iter()
            .map(|name| {
                let k = key(&name);
                let ext = k.rsplit_once('.').map_or("", |x| x.1);
                let kind = by_name.get(&k).or_else(|| by_ext.get(ext)).cloned().unwrap_or_default();
                Part { name, kind }
            })
            .collect();
        let main = p.parts.iter().find_map(|part| {
            let k = part.kind.to_lowercase();
            let kind = if !k.ends_with("main+xml") {
                return None;
            } else if k.contains("wordprocessingml") || k.contains("ms-word") {
                Kind::Word
            } else if k.contains("spreadsheetml") || k.contains("ms-excel") {
                Kind::Sheet
            } else if k.contains("presentationml") || k.contains("ms-powerpoint") {
                Kind::Slides
            } else {
                return None;
            };
            Some((kind, part.name.clone()))
        });
        (p.kind, p.main) = main.ok_or_else(|| invalid("not a Word, Excel or PowerPoint file"))?;
        Ok(p)
    }

    /// Names of the parts whose content type ends in one of `kinds`, type by type.
    pub fn of_kind(&self, kinds: &[&str]) -> Vec<String> {
        kinds
            .iter()
            .flat_map(|k| self.parts.iter().filter(move |p| p.kind.to_lowercase().ends_with(&k.to_lowercase())))
            .map(|p| p.name.clone())
            .collect()
    }

    /// A part as text, with the edits made so far. `None` when there is no such part.
    pub fn text(&mut self, name: &str) -> Result<Option<String>> {
        let Some(&i) = self.index.get(&key(name)) else { return Ok(None) };
        if self.removed.contains(&i) {
            return Ok(None);
        }
        if let Some(t) = self.edited.get(&i) {
            return Ok(Some(t.clone()));
        }
        let limit = MAX_ENTRY.min(self.budget);
        let mut data = Vec::new();
        // The declared size may lie: count what really comes out.
        self.zip.by_index(i).map_err(invalid)?.take(limit + 1).read_to_end(&mut data).map_err(invalid)?;
        if data.len() as u64 > limit {
            return Err(invalid("the package expands to an unreasonable size"));
        }
        self.budget -= data.len() as u64;
        let little = data.starts_with(&[0xFF, 0xFE]);
        if little || data.starts_with(&[0xFE, 0xFF]) {
            let units = data[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| if little { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
            self.utf16.insert(i);
            return char::decode_utf16(units).collect::<std::result::Result<_, _>>().map(Some).map_err(invalid);
        }
        if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
            data.drain(..3);
        }
        String::from_utf8(data).map(Some).map_err(invalid)
    }

    pub fn set(&mut self, name: &str, text: String) {
        if let Some(&i) = self.index.get(&key(name)) {
            self.edited.insert(i, text);
        }
    }

    pub fn edit(&mut self, name: &str, src: &str, edits: Edits) {
        if !edits.is_empty() {
            self.set(name, edits.apply(src));
        }
    }

    /// Relationships of a part, or of the package when `part` is empty.
    pub fn rels(&mut self, part: &str) -> Result<Vec<Rel>> {
        let Some(src) = self.text(&rels_name(part))? else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        walk(&src, |_, name, ev, at| {
            if name != "Relationship" {
                return Ok(());
            }
            match ev {
                Ev::Open(tag) => out.push(Rel {
                    kind: tag.attr("Type").unwrap_or_default(),
                    target: resolve(part, &tag.attr("Target").unwrap_or_default()),
                    at,
                }),
                Ev::Close { from } => {
                    if let Some(r) = out.last_mut() {
                        r.at = from..at.end;
                    }
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// Takes out the relationships of `part` whose type ends in one of `kinds`.
    pub fn drop_rels(&mut self, part: &str, kinds: &[&str]) -> Result<()> {
        let mut edits = Edits::default();
        for r in self.rels(part)? {
            if kinds.iter().any(|k| r.kind.ends_with(k)) {
                edits.cut(r.at);
            }
        }
        let name = rels_name(part);
        if let Some(src) = self.text(&name)? {
            self.edit(&name, &src, edits);
        }
        Ok(())
    }

    /// Takes out the parts `which` accepts (given in lower case) and their content types.
    pub fn drop_parts(&mut self, which: impl Fn(&str) -> bool) -> Result<()> {
        let gone: Vec<usize> = self.index.iter().filter(|(n, _)| which(n)).map(|(_, i)| *i).collect();
        if gone.is_empty() {
            return Ok(());
        }
        self.removed.extend(gone);
        self.edit_types(|name, _| which(name).then(String::new))
    }

    /// Changes the declared type of parts; an empty type removes the declaration.
    pub fn edit_types(&mut self, change: impl Fn(&str, &str) -> Option<String>) -> Result<()> {
        let src = self.text(TYPES)?.unwrap_or_default();
        let mut edits = Edits::default();
        let mut cut = false;
        walk(&src, |_, name, ev, at| {
            match ev {
                Ev::Open(tag) if name == "Override" => {
                    if let (Some(part), Some((kind, place))) = (tag.attr("PartName"), tag.attr_at("ContentType"))
                        && let Some(new) = change(&key(&part), &kind)
                    {
                        cut = new.is_empty();
                        if !cut {
                            edits.put(place, crate::xml::esc(&new));
                        }
                    }
                }
                Ev::Close { from } if name == "Override" && cut => {
                    edits.cut(from..at.end);
                    cut = false;
                }
                _ => {}
            }
            Ok(())
        })?;
        self.edit(TYPES, &src, edits);
        Ok(())
    }

    /// A signature covers the exact bytes, so after an edit it could only say the file was tampered with.
    fn drop_signatures(&mut self) -> Result<()> {
        self.drop_parts(|n| n.starts_with("_xmlsignatures/"))?;
        self.drop_rels("", &["/digital-signature/origin"])
    }

    pub fn write(mut self, out: File, ctx: &JobCtx) -> Result<()> {
        self.drop_signatures()?;
        let failed = |e: zip::result::ZipError| ConvertError::Failed(e.to_string());
        let mut w = zip::ZipWriter::new(BufWriter::new(out));
        for i in 0..self.zip.len() {
            ctx.check()?;
            if self.removed.contains(&i) {
                continue;
            }
            let entry = self.zip.by_index_raw(i).map_err(invalid)?;
            let Some(text) = self.edited.get(&i) else {
                w.raw_copy_file(entry).map_err(failed)?;
                continue;
            };
            let mut options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            if let Some(t) = entry.last_modified() {
                options = options.last_modified_time(t);
            }
            drop(entry);
            w.start_file(self.parts[i].name.as_str(), options).map_err(failed)?;
            if self.utf16.contains(&i) {
                let bytes: Vec<u8> =
                    std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
                w.write_all(&bytes)?;
            } else {
                w.write_all(text.as_bytes())?;
            }
        }
        w.finish().map_err(failed)?.flush()?;
        Ok(())
    }
}

/// Encrypted files are wrapped in a compound file. So are the ones of Office 97-2003, which may
/// carry a new extension by mistake.
fn compound(mut file: File) -> ConvertError {
    let mut data = Vec::new();
    if file.rewind().is_err() || file.take(MAX_ENTRY).read_to_end(&mut data).is_err() {
        return invalid("unreadable");
    }
    let has = |name: &str| {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        data.chunks(128).any(|entry| entry.starts_with(&name))
    };
    let old = ["WordDocument", "Workbook", "PowerPoint Document"].iter().any(|n| has(n));
    if old && !has("EncryptedPackage") {
        return invalid("an Office 97-2003 file with the wrong extension");
    }
    ConvertError::Password
}

fn rels_name(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let sep = if dir.is_empty() { "" } else { "/" };
    format!("{dir}{sep}_rels/{file}.rels")
}

fn resolve(base: &str, target: &str) -> String {
    let mut parts: Vec<&str> = match base.rsplit_once('/') {
        Some((dir, _)) if !target.starts_with('/') => dir.split('/').collect(),
        _ => Vec::new(),
    };
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}
