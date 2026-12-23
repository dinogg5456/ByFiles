use super::com::{Arg, ComError, ComResult, Obj};
use super::word::{NO_PASSWORD, text};
use crate::pages::parse_pages;
use crate::raster::{pixels, suffix};
use crate::util::failed;
use byfiles_core::{ConvertError, ConvertOptions, Result};
use std::path::{Path, PathBuf};

const YES: Arg = Arg::I(-1);
const NO: Arg = Arg::I(0);

/// Returns what was written in `folder`, with the suffix for the final name.
pub fn convert(
    app: &Obj,
    input: &Path,
    folder: &Path,
    to: &str,
    o: &ConvertOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(PathBuf, String)>> {
    // There is no password argument: it goes after the name. With a wrong one it fails, silently.
    let password = o.password.as_deref().filter(|p| !p.is_empty()).unwrap_or(NO_PASSWORD);
    let path = format!("{}::{password}::{password}", text(input));
    let show = app
        .get("Presentations")
        .and_then(|p| {
            p.call_named(
                "Open",
                &[("FileName", Arg::S(&path)), ("ReadOnly", YES), ("Untitled", NO), ("WithWindow", NO)],
            )
        })
        .and_then(|d| d.ok_or_else(|| ComError { code: 0, text: "PowerPoint did not open the file".into() }))
        .map_err(|e| ConvertError::InvalidInput(e.to_string()))?;
    let result = export(&show, folder, to, o, cancelled);
    let _ = show.put("Saved", YES);
    let _ = show.call("Close", &[]);
    result
}

fn export(
    show: &Obj,
    folder: &Path,
    to: &str,
    o: &ConvertOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(PathBuf, String)>> {
    let format = match to {
        "ppt" => 1,
        "pptx" => 24,
        "pdf" => 32,
        "odp" => 35,
        _ => return slides(show, folder, to, o, cancelled),
    };
    let out = folder.join(format!("out.{to}"));
    show.call("SaveAs", &[Arg::S(&text(&out)), Arg::I(format), NO]).map_err(failed)?;
    Ok(vec![(out, String::new())])
}

fn slides(
    show: &Obj,
    folder: &Path,
    to: &str,
    o: &ConvertOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(PathBuf, String)>> {
    let measure = || -> ComResult<(Obj, usize, f32, f32)> {
        let setup = show.get("PageSetup")?;
        let list = show.get("Slides")?;
        let count = list.number("Count")? as usize;
        Ok((list, count, setup.number("SlideWidth")? as f32, setup.number("SlideHeight")? as f32))
    };
    let (list, count, w, h) = measure().map_err(failed)?;
    if count == 0 {
        return Err(ConvertError::InvalidInput("the presentation has no slides".into()));
    }
    let (w, h, _) = pixels((w, h), o);
    let chosen = parse_pages(o.pages.as_deref(), count)?;
    let mut out = Vec::new();
    for &i in &chosen {
        if cancelled() {
            return Err(ConvertError::Cancelled);
        }
        let file = folder.join(format!("s{}.png", i + 1));
        // Always PNG: its own JPEG export has a fixed, low quality.
        let args = [Arg::S(&text(&file)), Arg::S("PNG"), Arg::I(w as i32), Arg::I(h as i32)];
        list.get_with("Item", &[Arg::I(i as i32 + 1)]).and_then(|s| s.call("Export", &args)).map_err(failed)?;
        out.push((file, suffix(i + 1, count, chosen.len())));
    }
    debug_assert!(matches!(to, "png" | "jpg"));
    Ok(out)
}
