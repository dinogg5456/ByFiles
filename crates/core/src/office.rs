//! Tools for Word, Excel and PowerPoint, and for teaching the app with one example.
use crate::Area;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeMode {
    /// One table: rows under each other, columns matched by name.
    #[default]
    Stack,
    /// One workbook that keeps every sheet apart.
    Tabs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SplitBy {
    /// One file per sheet.
    Sheets,
    /// Files of at most `count` rows, each with the header. `sheet` None means the first.
    Rows { count: u32, sheet: Option<String> },
    /// One file per different value of `column`, each with the header.
    Column { column: String, sheet: Option<String> },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplaceRule {
    pub find: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateStyle {
    /// 31/12/2026
    #[default]
    Dmy,
    /// 12/31/2026
    Mdy,
    /// 2026-12-31
    Iso,
    /// 31 de diciembre de 2026, or December 31, 2026 without `decimal_comma`.
    Long,
}

/// How a cell is written as text inside a document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextStyle {
    pub date: DateStyle,
    /// 1234,5 instead of 1234.5. No thousands separator either way.
    pub decimal_comma: bool,
}

/// Every occurrence of `find` in the template becomes the value of `column`. `find` is any text of
/// the document: "{{Nombre}}" or the name in a finished contract used as an example.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillField {
    pub find: String,
    pub column: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FillOutput {
    #[default]
    Docx,
    Pdf,
}

/// JSON shape: {"kind":"splitSheet","split":{"by":"sheets"}}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OfficeTool {
    /// Every input, in order. `source_column` adds a first column with the file each row came from (Stack only).
    MergeSheets { mode: MergeMode, source_column: bool },
    /// One input.
    SplitSheet { split: SplitBy },
    /// Two inputs, before and after. Writes a workbook with the differences coloured.
    CompareSheets { options: CompareOptions },
    /// One input. Writes a copy with the text replaced; rules apply in one pass, never on each other's results.
    ReplaceText { rules: Vec<ReplaceRule> },
    /// One input, the .docx used as template. One document per row of `list`.
    FillTemplate {
        list: PathBuf,
        /// None means the first.
        sheet: Option<String>,
        fields: Vec<FillField>,
        /// Such as "Contrato {Nombre}", with column names between braces. Empty numbers the files.
        name_pattern: String,
        output: FillOutput,
        style: TextStyle,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeToolRequest {
    pub inputs: Vec<PathBuf>,
    pub tool: OfficeTool,
}

/// What the interface needs to know about a sheet before using it. The first row holds the names.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetInfo {
    pub name: String,
    pub columns: Vec<String>,
    /// Without the header.
    pub rows: u32,
    /// The first rows as text, at most 5. Dates as 2026-12-31 and decimals with a point.
    pub sample: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareOptions {
    /// Column that identifies a row, such as an invoice number. None aligns rows by content.
    pub key: Option<String>,
    pub ignore_case: bool,
    /// Leading, trailing and repeated spaces.
    pub ignore_spaces: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

/// A changed cell, or a whole row when `column` is None (then the text is a summary of the row).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: ChangeKind,
    pub sheet: String,
    /// 1-based row as Excel numbers it: in the second file, or in the first when removed.
    pub row: u32,
    pub column: Option<String>,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareReport {
    pub added_rows: u32,
    pub removed_rows: u32,
    pub changed_cells: u32,
    /// Sheets and columns that exist in one file only, as "Sheet" or "Sheet: Column".
    pub only_before: Vec<String>,
    pub only_after: Vec<String>,
    /// The first 500.
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceCount {
    pub count: u32,
    /// At most 3 matches with some words around them.
    pub samples: Vec<ReplaceSample>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceSample {
    pub before: String,
    pub found: String,
    pub replaced: String,
    pub after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    #[default]
    Text,
    Number,
    Date,
}

/// A label printed next to the value, such as "Total". It moves with the value when a document has
/// more lines than the example. Offsets go from the label's top left to the area's, in page fractions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Anchor {
    pub text: String,
    pub dx: f32,
    pub dy: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractField {
    pub name: String,
    pub kind: FieldKind,
    pub area: Area,
    #[serde(default)]
    pub anchor: Option<Anchor>,
}

/// What the app understood from an area the person drew on the example.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnedField {
    pub text: String,
    pub kind: FieldKind,
    pub anchor: Option<Anchor>,
    /// Suggested name, normally the label.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Certainty {
    Sure,
    /// Read, but worth a look: doubtful OCR, label not found, or not the expected kind.
    Doubt,
    #[default]
    Missing,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtractedValue {
    /// As printed.
    pub text: String,
    /// Normalised: "1234.5" for numbers, "2026-12-31" for dates, else the text.
    pub value: String,
    pub certainty: Certainty,
    /// Where it was read, to show the person that piece of the page.
    pub area: Option<Area>,
}

/// Facts found in a document to build a file name. Missing ones are None, never guessed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NameFacts {
    /// "2026-12-31"
    pub date: Option<String>,
    /// "invoice" | "receipt" | "contract" | "quote" | "payslip" | "statement" | "letter" | "certificate" | "report"
    pub kind: Option<String>,
    /// Who issued it.
    pub issuer: Option<String>,
    /// Invoice or document number.
    pub number: Option<String>,
    /// "1234.50"
    pub total: Option<String>,
    /// The main heading, or the first meaningful line.
    pub title: Option<String>,
}
