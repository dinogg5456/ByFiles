//! Changes the text of Word, Excel and PowerPoint files without touching anything else in them.
mod drawing;
mod package;
mod rules;
mod sheets;
mod text;
mod word;
mod xml;

use byfiles_core::{ConvertError, JobCtx, OutputPlan, ReplaceCount, ReplaceRule, Result};
use drawing::Scope;
use package::{Kind, Package};
use rules::Rules;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use text::Tally;

/// Formats these functions read: docx, xlsx and pptx, macro versions included.
pub const FORMATS: [&str; 3] = ["docx", "xlsx", "pptx"];

const DIAGRAMS: &str = "drawingml.diagramData+xml";
/// The picture Office keeps of a diagram, with the same texts.
const DIAGRAM_COPIES: &str = "ms-office.drawingml.diagramDrawing+xml";

/// Counts what `replace_text` would change. Numeric cells of Excel, formulas and names of sheets
/// are not text: "2025" is found in "Año 2025" but not in a cell with the number 2025.
pub fn count_matches(path: &Path, rules: &[ReplaceRule], ctx: &JobCtx) -> Result<ReplaceCount> {
    ctx.progress(0.0, "reading");
    let mut pkg = Package::open(path)?;
    change(&mut pkg, &Rules::new(rules)?, false, ctx)
}

/// Writes a copy with the changes, with the same name and extension. Without matches it writes
/// nothing and returns no files.
///
/// The header of an Excel table also names its column. It changes in both places, except when a
/// formula, pivot table, slicer or query uses the old name, or when the new one is empty or taken:
/// then that cell stays as it was, and is not counted.
pub fn replace_text(path: &Path, rules: &[ReplaceRule], output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    ctx.progress(0.0, "reading");
    let rules = Rules::new(rules)?;
    let mut pkg = Package::open(path)?;
    if change(&mut pkg, &rules, false, ctx)?.count == 0 {
        return Ok(Vec::new());
    }
    ctx.progress(0.9, "writing");
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    let stem: String = path.file_stem().unwrap_or_default().to_string_lossy().chars().take(170).collect();
    let mut plan = OutputPlan::new(output_dir)?;
    let out = plan.file(&format!("{stem}.{ext}"));
    pkg.write(std::fs::File::create(out)?, ctx)?;
    ctx.check()?;
    plan.commit()
}

/// The paragraphs of a .docx as plain text, to choose which parts change: body, then headers,
/// footers and notes. Line breaks inside a paragraph are "\n" and tabs "\t".
pub fn template_text(path: &Path) -> Result<Vec<String>> {
    let mut pkg = Package::open(path)?;
    only_word(&pkg)?;
    let mut out = Vec::new();
    for part in pkg.of_kind(&word::PARTS).iter().filter(|p| !glossary(p)) {
        let Some(src) = pkg.text(part)? else { continue };
        let story = word::read(&src)?;
        out.extend(story.paras.iter().filter(|p| !p.shadow).map(text::Para::string).filter(|t| !t.trim().is_empty()));
    }
    Ok(out)
}

/// Writes `template` to `out`, which must not exist, with each `(find, value)` replaced. The value
/// of a merge field takes the place of the field, whose text is "«Name»".
pub fn fill_template(template: &Path, values: &[(String, String)], out: &Path) -> Result<()> {
    let rules: Vec<ReplaceRule> = values
        .iter()
        .map(|(find, value)| ReplaceRule {
            find: find.clone(),
            replace: value.clone(),
            match_case: true,
            whole_word: false,
        })
        .collect();
    let rules = Rules::new(&rules)?;
    let ctx = JobCtx::silent();
    let mut pkg = Package::open(template)?;
    only_word(&pkg)?;
    change(&mut pkg, &rules, true, &ctx)?;
    for part in pkg.of_kind(&["wordprocessingml.settings+xml"]) {
        if let Some(src) = pkg.text(&part)? {
            let edits = word::mail_merge(&src)?;
            pkg.edit(&part, &src, edits);
        }
    }
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")) {
        plain_document(&mut pkg)?;
    }
    let file = OpenOptions::new().write(true).create_new(true).open(out)?;
    pkg.write(file, &ctx).inspect_err(|_| {
        let _ = std::fs::remove_file(out);
    })
}

fn only_word(pkg: &Package) -> Result<()> {
    if pkg.kind == Kind::Word {
        Ok(())
    } else {
        Err(ConvertError::Unsupported("the template must be a Word file".into()))
    }
}

/// Building blocks: texts to insert, not part of the document.
fn glossary(part: &str) -> bool {
    part.to_lowercase().contains("/glossary/")
}

/// Word refuses a .docx that says it is a template or that has macros.
fn plain_document(pkg: &mut Package) -> Result<()> {
    const DOCUMENT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let main = pkg.main.to_lowercase();
    pkg.edit_types(|name, kind| (name == main && kind != DOCUMENT).then(|| DOCUMENT.to_string()))?;
    pkg.drop_parts(|n| {
        let file = n.rsplit('/').next().unwrap_or(n);
        ["vbaproject.bin", "vbaproject.bin.rels", "vbadata.xml"].contains(&file)
            || file.starts_with("vbaprojectsignature")
    })?;
    let main = pkg.main.clone();
    pkg.drop_rels(&main, &["/vbaProject"])
}

/// Replaces in every part of the package, in memory.
fn change(pkg: &mut Package, rules: &Rules, filling: bool, ctx: &JobCtx) -> Result<ReplaceCount> {
    let mut tally = Tally::default();
    match pkg.kind {
        Kind::Word => {
            let mut parts = pkg.of_kind(&word::PARTS);
            parts.extend(pkg.of_kind(&[word::COMMENTS]));
            parts.retain(|p| !glossary(p));
            for (i, part) in parts.iter().enumerate() {
                ctx.check()?;
                ctx.progress(i as f32 / parts.len() as f32 * 0.8, "converting");
                let Some(src) = pkg.text(part)? else { continue };
                let mut edits = xml::Edits::default();
                word::read(&src)?.apply(rules, filling, &mut tally, &mut edits);
                pkg.edit(part, &src, edits);
            }
        }
        Kind::Sheet => sheets::apply(pkg, rules, &mut tally, ctx)?,
        Kind::Slides => {
            let slides = pkg.of_kind(&["presentationml.slide+xml", "presentationml.notesSlide+xml"]);
            let backs = pkg.of_kind(&["presentationml.slideLayout+xml", "presentationml.slideMaster+xml"]);
            drawings(pkg, &slides, Scope::All, rules, &mut tally, ctx)?;
            drawings(pkg, &backs, Scope::NoPlaceholders, rules, &mut tally, ctx)?;
        }
    }
    for (kind, scope) in [(DIAGRAMS, Scope::All), (DIAGRAM_COPIES, Scope::Shadow)] {
        let parts = pkg.of_kind(&[kind]);
        drawings(pkg, &parts, scope, rules, &mut tally, ctx)?;
    }
    Ok(tally.finish())
}

fn drawings(
    pkg: &mut Package,
    parts: &[String],
    scope: Scope,
    rules: &Rules,
    tally: &mut Tally,
    ctx: &JobCtx,
) -> Result<()> {
    for (i, part) in parts.iter().enumerate() {
        ctx.check()?;
        ctx.progress(i as f32 / parts.len() as f32 * 0.8, "converting");
        let Some(src) = pkg.text(part)? else { continue };
        let edits = drawing::apply(&src, scope, rules, tally)?;
        pkg.edit(part, &src, edits);
    }
    Ok(())
}
