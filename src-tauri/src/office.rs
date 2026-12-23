//! Joins the engines for the Word and Excel tools. The window and the command line both use it.
use byfiles_core::{
    ConvertError, ConvertJob, ConvertOptions, FillField, FillOutput, JobCtx, OfficeTool, OfficeToolRequest, OutputPlan,
    Registry, Result, TextStyle, detect_format, safe_name,
};
use byfiles_data::tools;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use tempfile::TempDir;

/// Every row becomes a file; a mistaken list must not fill the disk.
const MAX_DOCUMENTS: usize = 10_000;

pub fn kind(tool: &OfficeTool) -> &'static str {
    match tool {
        OfficeTool::MergeSheets { .. } => "mergeSheets",
        OfficeTool::SplitSheet { .. } => "splitSheet",
        OfficeTool::CompareSheets { .. } => "compareSheets",
        OfficeTool::ReplaceText { .. } => "replaceText",
        OfficeTool::FillTemplate { .. } => "fillTemplate",
    }
}

/// Formats to show for the job: what goes in and what comes out.
pub fn formats(request: &OfficeToolRequest) -> (&'static str, &'static str) {
    let from = request.inputs.first().and_then(|p| detect_format(p)).map_or("xlsx", |f| f.id);
    let to = match &request.tool {
        OfficeTool::ReplaceText { .. } => from,
        OfficeTool::SplitSheet { .. } if from == "csv" => "csv",
        OfficeTool::FillTemplate { output: FillOutput::Docx, .. } => "docx",
        OfficeTool::FillTemplate { output: FillOutput::Pdf, .. } => "pdf",
        _ => "xlsx",
    };
    (from, to)
}

pub fn run(registry: &Registry, request: &OfficeToolRequest, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
    let inputs = &request.inputs;
    let count = |valid: bool| {
        let error = || ConvertError::InvalidOption(format!("{} inputs", inputs.len()));
        if valid { Ok(()) } else { Err(error()) }
    };
    match &request.tool {
        OfficeTool::MergeSheets { mode, source_column } => {
            count(!inputs.is_empty())?;
            tools::merge(inputs, *mode, *source_column, output_dir, ctx)
        }
        OfficeTool::SplitSheet { split } => {
            count(inputs.len() == 1)?;
            tools::split(&inputs[0], split, output_dir, ctx)
        }
        OfficeTool::CompareSheets { options } => {
            count(inputs.len() == 2)?;
            tools::write_comparison(&inputs[0], &inputs[1], options, output_dir, ctx)
        }
        OfficeTool::ReplaceText { rules } => {
            count(inputs.len() == 1)?;
            let outputs = byfiles_office::replace_text(&inputs[0], rules, output_dir, ctx)?;
            if outputs.is_empty() {
                return Err(ConvertError::InvalidOption("the text was not found".into()));
            }
            Ok(outputs)
        }
        OfficeTool::FillTemplate { list, sheet, fields, name_pattern, output, style } => {
            count(inputs.len() == 1)?;
            let fill = Fill { list, sheet: sheet.as_deref(), fields, name_pattern, output: *output, style: *style };
            fill.run(registry, &inputs[0], output_dir, ctx)
        }
    }
}

struct Fill<'a> {
    list: &'a Path,
    sheet: Option<&'a str>,
    fields: &'a [FillField],
    name_pattern: &'a str,
    output: FillOutput,
    style: TextStyle,
}

impl Fill<'_> {
    fn run(&self, registry: &Registry, template: &Path, output_dir: &Path, ctx: &JobCtx) -> Result<Vec<PathBuf>> {
        if self.fields.is_empty() {
            return Err(ConvertError::InvalidOption("no fields".into()));
        }
        ctx.progress(0.0, "reading");
        let table = tools::read_text(self.list, self.sheet, self.style, ctx)?;
        if table.rows.is_empty() || table.rows.len() > MAX_DOCUMENTS {
            return Err(ConvertError::InvalidOption(format!("{} rows", table.rows.len())));
        }
        let column = |name: &str| {
            let same = |c: &String| c.trim().to_lowercase() == name.trim().to_lowercase();
            let found = table.columns.iter().position(|c| c == name).or_else(|| table.columns.iter().position(same));
            found.ok_or_else(|| ConvertError::InvalidOption(format!("unknown column {name}")))
        };
        let fields: Vec<(&str, usize)> =
            self.fields.iter().map(|f| Ok((f.find.as_str(), column(&f.column)?))).collect::<Result<_>>()?;

        let stem = OutputPlan::stem(template);
        let names = names(self.name_pattern, &stem, &table.columns, &table.rows);
        let ext = detect_format(template).and(template.extension()).map_or("docx".into(), |e| e.to_string_lossy());
        // A template (.dotx) would open as a new document each time.
        let ext = if ext.eq_ignore_ascii_case("docm") { "docm" } else { "docx" };
        let work = tempfile::Builder::new().prefix("byfiles-").tempdir()?;
        let mut plan = OutputPlan::new(output_dir)?;
        // Many documents go together in a folder instead of among the person's files.
        let folder = (names.len() > 1).then(|| plan.file(&stem));
        if let Some(folder) = &folder {
            fs::create_dir(folder)?;
        }
        for (i, (row, name)) in table.rows.iter().zip(&names).enumerate() {
            ctx.check()?;
            ctx.progress(i as f32 / names.len() as f32, "writing");
            let values: Vec<(String, String)> = fields
                .iter()
                .map(|(find, column)| (find.to_string(), row.get(*column).cloned().unwrap_or_default()))
                .collect();
            let mut place = |ext: &str| match &folder {
                Some(folder) => folder.join(format!("{name}.{ext}")),
                None => plan.file(&format!("{name}.{ext}")),
            };
            match self.output {
                FillOutput::Docx => byfiles_office::fill_template(template, &values, &place(ext))?,
                FillOutput::Pdf => {
                    // Short fixed names: the final ones could be too long for a temporary path.
                    let filled = work.path().join(format!("{i}.{ext}"));
                    byfiles_office::fill_template(template, &values, &filled)?;
                    let pdf = to_pdf(registry, &filled, "docx", None, work.path(), ctx)?;
                    fs::copy(&pdf, place("pdf"))?;
                    fs::remove_file(pdf)?;
                    fs::remove_file(filled)?;
                }
            }
        }
        ctx.check()?;
        let done = plan.commit()?;
        ctx.progress(1.0, "writing");
        Ok(done)
    }
}

/// One valid and different name per row, without extension.
fn names(pattern: &str, stem: &str, columns: &[String], rows: &[Vec<String>]) -> Vec<String> {
    let digits = rows.len().to_string().len();
    let mut taken = HashSet::new();
    let mut unique = |base: String| {
        let mut name = base.clone();
        let mut n = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{base} ({n})");
            n += 1;
        }
        name
    };
    let numbered = |i: usize| format!("{stem} {:0digits$}", i + 1);
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            let filled = fill_pattern(pattern, columns, row);
            let filled = filled.split_whitespace().collect::<Vec<_>>().join(" ");
            let blank = !filled.chars().any(char::is_alphanumeric);
            // Leaves room for the extension and a number within the 255 characters of Windows.
            let short: String = if blank { numbered(i) } else { filled }.chars().take(120).collect();
            unique(safe_name(&short))
        })
        .collect()
}

/// In one pass, so that a value with braces is not taken for a column.
fn fill_pattern(pattern: &str, columns: &[String], row: &[String]) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        // The longest name wins: a column may be called "a}b".
        let found = columns
            .iter()
            .enumerate()
            .filter(|(_, c)| tail[1..].strip_prefix(c.as_str()).is_some_and(|after| after.starts_with('}')));
        match found.max_by_key(|(_, c)| c.len()) {
            Some((i, column)) => {
                out.push_str(row.get(i).map_or("", String::as_str));
                rest = &tail[column.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out + rest
}

fn to_pdf(
    registry: &Registry,
    input: &Path,
    from: &'static str,
    password: Option<&str>,
    output_dir: &Path,
    ctx: &JobCtx,
) -> Result<PathBuf> {
    // The progress of one document would make the whole job go back and forth.
    let quiet = ctx.quiet();
    let options = ConvertOptions { password: password.map(String::from), ..Default::default() };
    let job = ConvertJob { input: input.into(), from, to: "pdf", output_dir: output_dir.into(), options };
    let made = registry.convert(&job, &quiet)?;
    made.into_iter().next().ok_or_else(|| ConvertError::Failed("no PDF was made".into()))
}

/// Path, date and size: a file edited in the meantime is converted again.
type Version = (PathBuf, Option<SystemTime>, u64);

/// PDFs of Word files and others, made once to be seen and read. They are private copies: they go
/// away with the app.
#[derive(Default)]
pub struct Viewables {
    dir: Mutex<Option<TempDir>>,
    made: Mutex<HashMap<Version, PathBuf>>,
}

impl Viewables {
    /// PDFs and pictures are already viewable.
    pub fn get(&self, registry: &Registry, path: &Path, password: Option<&str>, ctx: &JobCtx) -> Result<PathBuf> {
        let format = detect_format(path).ok_or_else(|| ConvertError::Unsupported("unknown file type".into()))?;
        if format.id == "pdf" || format.family == byfiles_core::Family::Image {
            return Ok(path.into());
        }
        let meta = fs::metadata(path)?;
        let key = (path.to_path_buf(), meta.modified().ok(), meta.len());
        if let Some(pdf) = self.made.lock().unwrap_or_else(|e| e.into_inner()).get(&key).filter(|p| p.exists()) {
            return Ok(pdf.clone());
        }
        let dir = {
            let mut dir = self.dir.lock().unwrap_or_else(|e| e.into_inner());
            if dir.is_none() {
                *dir = Some(tempfile::Builder::new().prefix("byfiles-view-").tempdir()?);
            }
            dir.as_ref().expect("just set").path().to_path_buf()
        };
        let pdf = to_pdf(registry, path, format.id, password, &dir, ctx)?;
        self.made.lock().unwrap_or_else(|e| e.into_inner()).insert(key, pdf.clone());
        Ok(pdf)
    }

    /// The process ends without running destructors.
    pub fn clear(&self) {
        self.made.lock().unwrap_or_else(|e| e.into_inner()).clear();
        drop(self.dir.lock().unwrap_or_else(|e| e.into_inner()).take());
    }
}

#[derive(Debug, Deserialize)]
pub struct Rename {
    pub path: PathBuf,
    /// Without extension.
    pub name: String,
}

/// Gives a file another name in its folder. Never replaces another file.
pub fn rename(item: &Rename) -> Result<PathBuf> {
    let from = &item.path;
    if !fs::metadata(from)?.is_file() || !from.is_absolute() {
        return Err(ConvertError::InvalidOption("not a file".into()));
    }
    let dir = from.parent().ok_or_else(|| ConvertError::InvalidOption("no folder".into()))?;
    let old = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let ext = old.strip_prefix(&OutputPlan::stem(from)).unwrap_or_default().to_string();
    if !item.name.chars().any(char::is_alphanumeric) {
        return Err(ConvertError::InvalidOption("empty name".into()));
    }
    let stem = safe_name(item.name.trim());
    for n in 1.. {
        let name = if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") };
        let to = dir.join(&name);
        // The same file, perhaps with other capitals: there is nobody to replace.
        if name.to_lowercase() == old.to_lowercase() {
            fs::rename(from, &to)?;
            return Ok(to);
        }
        match OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(_) => {
                if let Err(e) = fs::rename(from, &to) {
                    let _ = fs::remove_file(&to);
                    return Err(e.into());
                }
                return Ok(to);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}

#[derive(Debug, Serialize)]
pub struct Renamed<E> {
    pub from: PathBuf,
    pub to: Option<PathBuf>,
    pub error: Option<E>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_are_valid_and_different() {
        let columns = text(&["Nombre", "N.º", "a}b"]);
        let rows = [
            text(&["Ana/Luis", "1", "x"]),
            text(&["ana_luis", "1", "x"]),
            text(&["{N.º}", "3", "y"]),
            text(&["", "", ""]),
            text(&["CON", "", ""]),
        ];
        assert_eq!(
            names("{Nombre}", "Contrato", &columns, &rows),
            ["Ana_Luis", "ana_luis (2)", "{N.º}", "Contrato 4", "_CON"]
        );
        assert_eq!(names("", "Contrato", &columns, &rows)[..2], ["Contrato 1", "Contrato 2"]);
        assert_eq!(names("C {N.º} {a}b} {otra", "x", &columns, &rows)[2], "C 3 y {otra");
        let long = [text(&[&"ñ".repeat(400), "", ""])];
        assert_eq!(names("{Nombre}", "x", &columns, &long)[0].chars().count(), 120);
    }

    #[test]
    fn renaming_never_replaces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str| {
            let path = dir.path().join(name);
            fs::write(&path, name).unwrap();
            path
        };
        let go = |path: &Path, name: &str| rename(&Rename { path: path.into(), name: name.into() });
        let (a, b) = (put("a.pdf"), put("b.pdf"));
        let moved = go(&a, "b").unwrap();
        assert_eq!(moved, dir.path().join("b (2).pdf"));
        assert_eq!((fs::read(&moved).unwrap(), fs::read(&b).unwrap()), (b"a.pdf".to_vec(), b"b.pdf".to_vec()));
        // Undo.
        assert_eq!(go(&moved, "a").unwrap(), a);
        // Only the capitals change.
        assert_eq!(go(&a, "A").unwrap(), dir.path().join("A.pdf"));
        assert_eq!(go(&b, r"..\fuera: 1").unwrap(), dir.path().join(".._fuera_ 1.pdf"));
        assert_eq!(go(&put("copia.tar.gz"), "respaldo").unwrap(), dir.path().join("respaldo.tar.gz"));
        assert_eq!(go(&put("x.txt"), " . ").unwrap_err().code(), "invalidOption");
        assert_eq!(go(&dir.path().join("no.txt"), "y").unwrap_err().code(), "io");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
    }
}
