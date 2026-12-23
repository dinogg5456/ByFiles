pub mod docx;
pub mod epub;
pub mod html;
pub mod md;

use crate::model::{Block, Doc, Run, sniff_image};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub type ImageBytes = (Arc<Vec<u8>>, &'static str);

const MAX_IMAGE: u64 = 64 << 20;

pub fn txt(text: &str) -> Doc {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    // A form feed is the page break of plain text.
    let mut blocks = Vec::new();
    for (i, page) in text.split('\u{c}').enumerate() {
        if i > 0 {
            blocks.push(Block::PageBreak);
        }
        // Paragraphs are separated by blank lines; single line ends stay as breaks.
        for p in page.split("\n\n") {
            let p = p.trim_matches('\n').trim_end();
            if !p.trim().is_empty() {
                blocks.push(Block::Para { runs: vec![Run::plain(p)], align: Default::default() });
            }
        }
    }
    Doc { blocks, ..Default::default() }
}

/// A picture next to the document. Only files inside its folder, so a page cannot pull in private
/// files from elsewhere, and never anything remote.
pub fn local_image(folder: &Path, src: &str) -> Option<PathBuf> {
    let clean = crate::util::percent_decode(src.split(['?', '#']).next()?);
    let rel = Path::new(&clean);
    let inside = rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    // A colon could name a drive or an NTFS stream.
    if clean.is_empty() || !inside || clean.contains(':') {
        return None;
    }
    let path = folder.join(rel);
    // Links may still lead outside.
    let real = path.canonicalize().ok()?;
    if !real.starts_with(folder.canonicalize().ok()?) {
        return None;
    }
    std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_IMAGE)?;
    Some(path)
}

pub fn load_local(folder: &Path, src: &str) -> Option<ImageBytes> {
    let data = std::fs::read(local_image(folder, src)?).ok()?;
    let kind = sniff_image(&data)?;
    Some((Arc::new(data), kind))
}

/// Bytes of a `data:image/...;base64,` address.
pub fn data_image(src: &str) -> Option<ImageBytes> {
    use base64::Engine as _;
    let (head, body) = src.strip_prefix("data:")?.split_once(',')?;
    if !head.to_ascii_lowercase().contains("base64") {
        return None;
    }
    let body: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let data = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
    let kind = sniff_image(&data)?;
    Some((Arc::new(data), kind))
}
