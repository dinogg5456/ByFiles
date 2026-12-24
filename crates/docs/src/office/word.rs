use super::com::{Arg, ComError, ComResult, Obj};
use crate::util::failed;
use byfiles_core::{ConvertError, Result};
use std::path::Path;

/// Given to every file so that Word fails instead of asking.
pub const NO_PASSWORD: &str = "\u{b7}byfiles\u{b7}";

const PDF: i32 = 17;

fn format_id(to: &str) -> Option<i32> {
    Some(match to {
        "doc" => 0,
        "rtf" => 6,
        "txt" => 7, // Unicode text; the encoding argument makes it UTF-8
        "html" => 10,
        "docx" => 16,
        "odt" => 23,
        "pdf" => PDF,
        _ => return None,
    })
}

pub fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Opens `input` and saves it as `output`. Both are short paths of ours.
pub fn convert(word: &Obj, input: &Path, output: &Path, from: &str, to: &str, password: Option<&str>) -> Result<()> {
    let format = format_id(to).ok_or_else(|| ConvertError::Unsupported(to.into()))?;
    let _reflow = (from == "pdf").then(super::reflow::Reflow::watch);
    let doc = open(word, input, password).map_err(|e| {
        const WRONG_PASSWORD: u32 = 0x800A_1520;
        if e.code == WRONG_PASSWORD { ConvertError::Password } else { ConvertError::InvalidInput(e.to_string()) }
    })?;
    if from == "pdf" && starts_as_code(&doc) {
        let _ = doc.call("Close", &[Arg::I(0)]);
        return Err(ConvertError::InvalidInput("Word could not read the PDF".into()));
    }
    let result = save(&doc, output, from, format);
    // Never saved: the input is a throwaway copy.
    let _ = doc.call("Close", &[Arg::I(0)]);
    result.map_err(failed)
}

/// When the conversion fails Word opens the file as plain text, without any error.
fn starts_as_code(doc: &Obj) -> bool {
    let start =
        doc.get("Paragraphs").and_then(|p| p.get("First")).and_then(|p| p.get("Range")).and_then(|r| r.text("Text"));
    start.is_ok_and(|t| t.starts_with("%PDF-"))
}

fn open(word: &Obj, input: &Path, password: Option<&str>) -> ComResult<Obj> {
    let path = text(input);
    let password = password.filter(|p| !p.is_empty()).unwrap_or(NO_PASSWORD);
    let doc = word.get("Documents")?.call_named(
        "Open",
        &[
            ("FileName", Arg::S(&path)),
            ("ConfirmConversions", Arg::B(false)),
            ("ReadOnly", Arg::B(true)),
            ("AddToRecentFiles", Arg::B(false)),
            ("PasswordDocument", Arg::S(password)),
            ("PasswordTemplate", Arg::S(password)),
            ("WritePasswordDocument", Arg::S(password)),
            ("WritePasswordTemplate", Arg::S(password)),
            ("Visible", Arg::B(false)),
            ("OpenAndRepair", Arg::B(false)),
            ("NoEncodingDialog", Arg::B(true)),
        ],
    )?;
    doc.ok_or_else(|| ComError { code: 0, text: "Word did not open the document".into() })
}

fn save(doc: &Obj, output: &Path, from: &str, format: i32) -> ComResult<()> {
    let path = text(output);
    if from == "html" {
        embed_pictures(doc);
    }
    if format == PDF {
        const HEADING_BOOKMARKS: i32 = 1;
        doc.call_named(
            "ExportAsFixedFormat",
            &[
                ("OutputFileName", Arg::S(&path)),
                ("ExportFormat", Arg::I(PDF)),
                ("OpenAfterExport", Arg::B(false)),
                ("OptimizeFor", Arg::I(0)),
                ("CreateBookmarks", Arg::I(HEADING_BOOKMARKS)),
            ],
        )?;
        return Ok(());
    }
    const UTF8: i32 = 65001;
    if format == 10 {
        doc.get("WebOptions")?.put("Encoding", Arg::I(UTF8))?;
    }
    doc.call_named(
        "SaveAs2",
        &[
            ("FileName", Arg::S(&path)),
            ("FileFormat", Arg::I(format)),
            ("AddToRecentFiles", Arg::B(false)),
            ("Encoding", Arg::I(UTF8)),
        ],
    )?;
    Ok(())
}

/// Pictures of a web page are linked: without this the result would point to our temporary folder.
fn embed_pictures(doc: &Obj) {
    let Ok(shapes) = doc.get("InlineShapes") else { return };
    let count = shapes.number("Count").unwrap_or(0.0) as i32;
    for i in 1..=count {
        if let Ok(link) = shapes.get_with("Item", &[Arg::I(i)]).and_then(|s| s.get("LinkFormat")) {
            let _ = link.put("SavePictureWithDocument", Arg::B(true));
            let _ = link.call("BreakLink", &[]);
        }
    }
}
