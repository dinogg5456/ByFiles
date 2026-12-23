use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatermarkPosition {
    #[default]
    Diagonal,
    Center,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageSize {
    /// The page takes the shape of the picture.
    #[default]
    Fit,
    A4,
    Letter,
}

/// Fractions (0-1) of the page as the user sees it: after CropBox and rotation, from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    /// 1-based.
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// JSON shape: {"kind":"rotate","degrees":90,"pages":"1-3"}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PdfTool {
    /// Uses every input, in order.
    Merge,
    /// One output per range, such as ["1-3","4-9"]; an empty list makes one file per page.
    Split {
        ranges: Vec<String>,
    },
    /// 1-based new order. Leaving a page out deletes it.
    Reorder {
        order: Vec<u32>,
    },
    /// Multiples of 90, clockwise. `pages` None means all.
    Rotate {
        degrees: i32,
        pages: Option<String>,
    },
    /// quality 1-100: lower is smaller.
    Compress {
        quality: u8,
    },
    Protect {
        password: String,
    },
    /// Only removes a password the user knows.
    Unlock {
        password: String,
    },
    Watermark {
        text: String,
        opacity: f32,
        position: WatermarkPosition,
    },
    /// `format` such as "{n}" or "{n} / {total}".
    Number {
        start: u32,
        format: String,
    },
    ExtractImages,
    /// Adds an invisible text layer so the PDF can be searched.
    Ocr {
        language: Option<String>,
    },
    /// Pictures (any readable image format), in order, into one PDF. `margin` in millimetres.
    FromImages {
        page_size: PageSize,
        margin: f32,
    },
    /// Places a picture of a signature. This is not a certified digital signature.
    /// `image` is a PNG as base64, with or without the data URL prefix; its aspect ratio is kept inside each area.
    Sign {
        image: String,
        areas: Vec<Area>,
    },
    /// Destroys what is under the areas. Affected pages become pictures so nothing can be recovered.
    Redact {
        areas: Vec<Area>,
    },
    /// Fractions (0-0.45) to cut from each visible side. `pages` None means all.
    Crop {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        pages: Option<String>,
    },
    /// None keeps the current value, "" removes it. `clear` first drops all metadata, XMP included.
    Metadata {
        title: Option<String>,
        author: Option<String>,
        subject: Option<String>,
        keywords: Option<String>,
        clear: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfToolRequest {
    pub inputs: Vec<PathBuf>,
    pub tool: PdfTool,
    /// To open protected inputs.
    #[serde(default)]
    pub password: Option<String>,
    /// One per input, for merging files with different passwords; missing or null uses `password`.
    #[serde(default)]
    pub passwords: Vec<Option<String>>,
}

impl PdfToolRequest {
    pub fn password_for(&self, input: usize) -> Option<&str> {
        self.passwords.get(input).and_then(|p| p.as_deref()).or(self.password.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInfo {
    pub pages: u32,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    /// The program that made it.
    pub creator: Option<String>,
    pub encrypted: bool,
}

#[derive(Debug, Clone)]
pub struct PreviewImage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Total pages in the document (1 for images).
    pub pages: u32,
}
