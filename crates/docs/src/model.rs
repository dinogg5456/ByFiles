//! Neutral document: every native reader produces it and every native writer consumes it.
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub title: Option<String>,
    pub author: Option<String>,
    pub language: Option<String>,
    pub blocks: Vec<Block>,
    /// Page size in points, when the source has pages.
    pub page: Option<(f32, f32)>,
    /// Usual text size in points.
    pub text_size: Option<f32>,
}

#[derive(Debug, Clone)]
pub enum Block {
    Heading { level: u8, runs: Vec<Run> },
    Para { runs: Vec<Run>, align: Align },
    List { ordered: bool, start: u32, items: Vec<Vec<Block>> },
    Table(Table),
    Image(Image),
    Quote(Vec<Block>),
    Code(String),
    Rule,
    PageBreak,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Default)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
    /// The first row is a header.
    pub header: bool,
}

#[derive(Debug, Clone)]
pub struct Cell {
    pub blocks: Vec<Block>,
    pub colspan: u32,
    pub rowspan: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub sup: bool,
    pub sub: bool,
    /// Points; only when it differs from the default text.
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
}

/// `\n` inside `text` is a hard line break.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Default::default() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Image {
    pub data: Option<Arc<Vec<u8>>>,
    /// "png", "jpeg", "gif", "svg+xml"...
    pub kind: &'static str,
    /// Remote address, when the bytes are not available.
    pub url: Option<String>,
    pub alt: String,
    /// Display size in points.
    pub size: Option<(f32, f32)>,
}

impl Block {
    pub fn is_blank(&self) -> bool {
        match self {
            Self::Heading { runs, .. } | Self::Para { runs, .. } => runs.iter().all(|r| r.text.trim().is_empty()),
            _ => false,
        }
    }
}

pub fn runs_text(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// Appends joining runs of the same style.
pub fn push_run(runs: &mut Vec<Run>, run: Run) {
    if run.text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.style == run.style && last.link == run.link => last.text.push_str(&run.text),
        _ => runs.push(run),
    }
}

/// Removes blanks at both ends of a paragraph.
pub fn trim_runs(runs: &mut Vec<Run>) {
    while let Some(first) = runs.first_mut() {
        first.text = first.text.trim_start().to_string();
        if !first.text.is_empty() {
            break;
        }
        runs.remove(0);
    }
    while let Some(last) = runs.last_mut() {
        last.text.truncate(last.text.trim_end().len());
        if !last.text.is_empty() {
            break;
        }
        runs.pop();
    }
}

/// Only schemes that cannot run code; anything else loses the link and keeps the text.
pub fn safe_link(href: &str) -> Option<String> {
    let href: String = href.trim().chars().filter(|c| !c.is_control()).collect();
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    match href.split_once(':') {
        Some((scheme, _)) if !scheme.contains(['/', '?', '#', '.']) => {
            let scheme = scheme.to_ascii_lowercase();
            ["http", "https", "mailto", "tel", "ftp"].contains(&scheme.as_str()).then_some(href)
        }
        _ => Some(href),
    }
}

/// Image kind by content, never by name.
pub fn sniff_image(data: &[u8]) -> Option<&'static str> {
    match data {
        d if d.starts_with(b"\x89PNG") => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpeg"),
        d if d.starts_with(b"GIF8") => Some("gif"),
        d if d.starts_with(b"BM") => Some("bmp"),
        d if d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WEBP") => Some("webp"),
        d if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") => Some("tiff"),
        d => {
            let head = String::from_utf8_lossy(&d[..d.len().min(1024)]);
            head.contains("<svg").then_some("svg+xml")
        }
    }
}
