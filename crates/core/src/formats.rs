use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Document,
    Sheet,
    Slides,
    Image,
    Audio,
    Video,
    Archive,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub family: Family,
    /// Lower case, without the dot; the first one is used for output.
    pub extensions: &'static [&'static str],
}

const fn f(id: &'static str, label: &'static str, family: Family, extensions: &'static [&'static str]) -> FormatInfo {
    FormatInfo { id, label, family, extensions }
}

use Family::*;
pub static FORMATS: &[FormatInfo] = &[
    f("pdf", "PDF", Document, &["pdf"]),
    f("docx", "Word", Document, &["docx", "docm", "dotx"]),
    f("doc", "Word 97-2003", Document, &["doc", "dot"]),
    f("odt", "OpenDocument", Document, &["odt"]),
    f("rtf", "RTF", Document, &["rtf"]),
    f("txt", "TXT", Document, &["txt", "log"]),
    f("html", "HTML", Document, &["html", "htm", "xhtml"]),
    f("md", "Markdown", Document, &["md", "markdown"]),
    f("epub", "EPUB", Document, &["epub"]),
    f("xlsx", "Excel", Sheet, &["xlsx", "xlsm"]),
    f("xls", "Excel 97-2003", Sheet, &["xls"]),
    f("ods", "OpenDocument Calc", Sheet, &["ods"]),
    f("csv", "CSV", Sheet, &["csv", "tsv"]),
    f("json", "JSON", Sheet, &["json"]),
    f("xml", "XML", Sheet, &["xml"]),
    f("yaml", "YAML", Sheet, &["yaml", "yml"]),
    f("pptx", "PowerPoint", Slides, &["pptx", "pptm", "ppsx"]),
    f("ppt", "PowerPoint 97-2003", Slides, &["ppt", "pps"]),
    f("odp", "OpenDocument Impress", Slides, &["odp"]),
    f("jpg", "JPG", Image, &["jpg", "jpeg", "jfif"]),
    f("png", "PNG", Image, &["png"]),
    f("webp", "WebP", Image, &["webp"]),
    f("avif", "AVIF", Image, &["avif"]),
    f("heic", "HEIC", Image, &["heic", "heif"]),
    f("tiff", "TIFF", Image, &["tiff", "tif"]),
    f("bmp", "BMP", Image, &["bmp"]),
    f("gif", "GIF", Image, &["gif"]),
    f("ico", "ICO", Image, &["ico"]),
    f("svg", "SVG", Image, &["svg"]),
    f("mp3", "MP3", Audio, &["mp3"]),
    f("wav", "WAV", Audio, &["wav"]),
    f("flac", "FLAC", Audio, &["flac"]),
    f("aac", "AAC (M4A)", Audio, &["m4a", "aac"]),
    f("ogg", "OGG", Audio, &["ogg", "oga", "opus"]),
    f("mp4", "MP4", Video, &["mp4", "m4v"]),
    f("mkv", "MKV", Video, &["mkv"]),
    f("mov", "MOV", Video, &["mov"]),
    f("webm", "WebM", Video, &["webm"]),
    f("avi", "AVI", Video, &["avi"]),
    f("zip", "ZIP", Archive, &["zip"]),
    f("7z", "7Z", Archive, &["7z"]),
    f("tar", "TAR", Archive, &["tar"]),
    f("targz", "TAR.GZ", Archive, &["tar.gz", "tgz"]),
    f("rar", "RAR", Archive, &["rar"]),
    // Target only: "extract to a folder".
    f("folder", "Folder", Archive, &[]),
];

pub fn format_by_id(id: &str) -> Option<&'static FormatInfo> {
    FORMATS.iter().find(|x| x.id == id)
}

/// By file name. Compound extensions (tar.gz) win over simple ones.
pub fn detect_format(path: &Path) -> Option<&'static FormatInfo> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let mut best: Option<(&FormatInfo, usize)> = None;
    for info in FORMATS {
        for ext in info.extensions {
            let matches = name.strip_suffix(ext).is_some_and(|s| s.len() > 1 && s.ends_with('.'));
            if matches && best.is_none_or(|(_, l)| ext.len() > l) {
                best = Some((info, ext.len()));
            }
        }
    }
    best.map(|b| b.0)
}
