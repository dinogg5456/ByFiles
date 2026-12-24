//! EPUB 3, with the NCX that older readers still want.
use super::docx::usable;
use super::{Pack, html, image_ext, now_iso};
use crate::model::*;
use crate::util::esc;
use byfiles_core::Result;
use std::path::Path;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const CSS: &str = "body{line-height:1.45;margin:0 4%}img{max-width:100%;height:auto}h1,h2,h3{line-height:1.2;page-break-after:avoid}table{border-collapse:collapse}td,th{border:1px solid #999;padding:.2em .5em;vertical-align:top}pre{white-space:pre-wrap}blockquote{margin:1em 1.5em}";

pub fn write(doc: &Doc, fallback_title: &str, path: &Path) -> Result<()> {
    let title = doc.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(fallback_title);
    let title = esc(title);
    let lang = esc(doc.language.as_deref().unwrap_or("und"));
    let mut files: Vec<(String, Vec<u8>, String)> = Vec::new();
    let mut pages = Vec::new();
    let mut names = Vec::new();
    let chapters = chapters(&doc.blocks);
    for (n, chapter) in chapters.iter().enumerate() {
        let mut sink = |i: &Image| {
            let (data, kind) = if ["png", "jpeg", "gif", "svg+xml"].contains(&i.kind) {
                (i.data.clone()?, i.kind)
            } else {
                let (d, k, _) = usable(i)?;
                (d, k)
            };
            // The same picture on many pages is stored once.
            if let Some(f) = files.iter().find(|f| f.1 == *data) {
                return Some(f.0.clone());
            }
            let name = format!("images/{}.{}", files.len() + 1, image_ext(kind));
            files.push((name.clone(), data.to_vec(), format!("image/{kind}")));
            Some(name)
        };
        let body = html::body(chapter, &mut sink);
        let heading = chapter.iter().find_map(|b| match b {
            Block::Heading { runs, .. } => Some(runs_text(runs).split_whitespace().collect::<Vec<_>>().join(" ")),
            _ => None,
        });
        let name = match heading.filter(|h| !h.is_empty()) {
            Some(h) => esc(&h),
            None if chapters.len() == 1 => title.clone(),
            None => format!("{}", n + 1),
        };
        let body = if body.is_empty() { "<p></p>\n".into() } else { body };
        pages.push(format!("{HEAD}<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><title>{name}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body>\n{body}</body>\n</html>\n"));
        names.push(name);
    }

    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(crate::util::failed)?;
    id[6] = id[6] & 0x0F | 0x40;
    id[8] = id[8] & 0x3F | 0x80;
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    let uid = format!("urn:uuid:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]);

    let mut manifest = String::new();
    let (mut spine, mut nav, mut ncx) = (String::new(), String::new(), String::new());
    for (i, name) in names.iter().enumerate() {
        let n = i + 1;
        manifest.push_str(&format!("<item id=\"c{n}\" href=\"c{n}.xhtml\" media-type=\"application/xhtml+xml\"/>\n"));
        spine.push_str(&format!("<itemref idref=\"c{n}\"/>\n"));
        nav.push_str(&format!("<li><a href=\"c{n}.xhtml\">{name}</a></li>\n"));
        ncx.push_str(&format!("<navPoint id=\"n{n}\" playOrder=\"{n}\"><navLabel><text>{name}</text></navLabel><content src=\"c{n}.xhtml\"/></navPoint>\n"));
    }
    for (i, (name, _, mime)) in files.iter().enumerate() {
        manifest.push_str(&format!("<item id=\"i{}\" href=\"{name}\" media-type=\"{mime}\"/>\n", i + 1));
    }
    let author = doc.author.as_deref().map(|a| format!("<dc:creator>{}</dc:creator>\n", esc(a))).unwrap_or_default();

    let mut z = Pack::create(path)?;
    z.store("mimetype", "application/epub+zip")?;
    z.add("META-INF/container.xml", format!("{HEAD}<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>"))?;
    z.add("OEBPS/content.opf", format!("{HEAD}<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"uid\">{uid}</dc:identifier>\n<dc:title>{title}</dc:title>\n<dc:language>{lang}</dc:language>\n{author}<meta property=\"dcterms:modified\">{}</meta>\n</metadata>\n<manifest>\n<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n{manifest}</manifest>\n<spine toc=\"ncx\">\n{spine}</spine>\n</package>\n", now_iso()))?;
    z.add("OEBPS/nav.xhtml", format!("{HEAD}<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><title>{title}</title></head>\n<body><nav epub:type=\"toc\"><h1>{title}</h1><ol>\n{nav}</ol></nav></body>\n</html>\n"))?;
    z.add("OEBPS/toc.ncx", format!("{HEAD}<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"{uid}\"/></head><docTitle><text>{title}</text></docTitle><navMap>\n{ncx}</navMap></ncx>\n"))?;
    z.add("OEBPS/style.css", CSS)?;
    for (i, page) in pages.iter().enumerate() {
        z.add(&format!("OEBPS/c{}.xhtml", i + 1), page)?;
    }
    for (name, data, _) in &files {
        z.store(&format!("OEBPS/{name}"), data)?;
    }
    z.finish()
}

/// A chapter per main heading; without headings, one every few pages.
fn chapters(blocks: &[Block]) -> Vec<&[Block]> {
    let level = |b: &Block| if let Block::Heading { level, .. } = b { Some(*level) } else { None };
    let count = |l: u8| blocks.iter().filter(|b| level(b) == Some(l)).count();
    // A lone top heading is the title of the book: split by the next level.
    let top = (1..=6).find(|&l| count(l) > 1);
    let mut cuts = vec![0];
    let mut pages = 0;
    for (i, b) in blocks.iter().enumerate().skip(1) {
        pages += usize::from(matches!(b, Block::PageBreak));
        let cut = match top {
            Some(top) => level(b).is_some_and(|l| l <= top),
            None => matches!(b, Block::PageBreak) && pages % 10 == 0,
        };
        if cut {
            cuts.push(i);
        }
    }
    cuts.push(blocks.len());
    let parts: Vec<&[Block]> = cuts.windows(2).map(|w| &blocks[w[0]..w[1]]).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() { vec![blocks] } else { parts }
}
