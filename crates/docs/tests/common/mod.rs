#![allow(dead_code)]
pub mod invoice;

use byfiles_core::*;
use byfiles_docs::{DocsConfig, engines, run_pdf_tool};
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, ObjectId, Stream, dictionary};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub fn cfg() -> DocsConfig {
    DocsConfig { pdfium_dll: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/pdfium.dll") }
}

pub fn registry() -> Registry {
    let mut r = Registry::default();
    engines(cfg()).into_iter().for_each(|e| r.add(e));
    r
}

pub fn engine(id: &str) -> std::sync::Arc<dyn Engine> {
    engines(cfg()).into_iter().find(|e| e.id() == id).expect("engine")
}

pub fn has_office() -> bool {
    let ok = engine("office").status().available;
    if !ok {
        eprintln!("skipped: Microsoft Office is not installed");
    }
    ok
}

pub fn dir() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("byfiles test ñ ").tempdir().unwrap()
}

pub fn job(input: &Path, to: &str, out: &Path) -> ConvertJob {
    ConvertJob {
        input: input.into(),
        from: detect_format(input).expect("format").id,
        to: format_by_id(to).expect("format").id,
        output_dir: out.into(),
        options: Default::default(),
    }
}

/// With the first available engine.
pub fn convert(input: &Path, to: &str, out: &Path) -> Vec<PathBuf> {
    convert_with(input, to, out, |_| {})
}

pub fn convert_with(input: &Path, to: &str, out: &Path, set: impl FnOnce(&mut ConvertOptions)) -> Vec<PathBuf> {
    let mut j = job(input, to, out);
    set(&mut j.options);
    timed(&j, |j| registry().convert(j, &JobCtx::silent()))
}

pub fn native(input: &Path, to: &str, out: &Path) -> Vec<PathBuf> {
    timed(&job(input, to, out), |j| engine("docsNative").convert(j, &JobCtx::silent()))
}

fn timed(j: &ConvertJob, f: impl FnOnce(&ConvertJob) -> Result<Vec<PathBuf>>) -> Vec<PathBuf> {
    let before = fs::read(&j.input).unwrap();
    let t = Instant::now();
    let r = f(j);
    println!("{} -> {}: {:.2} s", j.from, j.to, t.elapsed().as_secs_f32());
    let r = r.unwrap_or_else(|e| panic!("{} -> {}: {e}", j.from, j.to));
    assert!(!r.is_empty() && r.iter().all(|p| p.exists()));
    assert!(fs::read(&j.input).unwrap() == before, "the input changed");
    assert_clean(&j.output_dir);
    r
}

/// No staging folders left behind.
pub fn assert_clean(dir: &Path) {
    for e in fs::read_dir(dir).unwrap() {
        let name = e.unwrap().file_name();
        assert!(!name.to_string_lossy().starts_with(".byfiles-"), "left behind: {name:?}");
    }
}

pub fn tool(input: &Path, tool: PdfTool, out: &Path) -> Result<Vec<PathBuf>> {
    tool_with(&[input], tool, out, None)
}

pub fn tool_with(inputs: &[&Path], tool: PdfTool, out: &Path, password: Option<&str>) -> Result<Vec<PathBuf>> {
    let req = PdfToolRequest {
        inputs: inputs.iter().map(|p| p.to_path_buf()).collect(),
        tool,
        password: password.map(str::to_owned),
        passwords: vec![],
    };
    let r = run_pdf_tool(&cfg(), &req, out, &JobCtx::silent());
    if out.exists() {
        assert_clean(out);
    }
    r
}

/// Text of a PDF as this crate reads it, through Pdfium.
pub fn pdf_text(pdf: &Path) -> String {
    pdf_text_with(pdf, None)
}

pub fn pdf_text_with(pdf: &Path, password: Option<&str>) -> String {
    let out = tempfile::tempdir().unwrap();
    let mut j = job(pdf, "txt", out.path());
    j.options.ocr = OcrMode::Never;
    j.options.password = password.map(str::to_owned);
    match engine("docsNative").convert(&j, &JobCtx::silent()) {
        Ok(f) => fs::read_to_string(&f[0]).unwrap(),
        Err(ConvertError::NoText) => String::new(),
        Err(ConvertError::InvalidInput(e)) if e.contains("no text") => String::new(),
        Err(e) => panic!("{e}"),
    }
}

pub fn pages(pdf: &Path) -> u32 {
    byfiles_docs::render_preview(&cfg(), pdf, 1, 60, None).unwrap().pages
}

pub fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
pub fn has(text: &str, all: &[&str]) {
    let text = flat(text);
    for w in all {
        assert!(text.contains(w), "missing {w:?} in: {}", text.chars().take(1500).collect::<String>());
    }
}

pub fn latin(s: &str) -> Vec<u8> {
    s.chars().map(|c| u32::from(c).min(255) as u8).collect()
}

/// PDF whose fonts and page size are inherited from two levels of parents. One entry per page.
pub fn make_pdf(path: &Path, texts: &[&str]) {
    let mut d = Document::with_version("1.4");
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let (root, middle) = (d.new_object_id(), d.new_object_id());
    let mut kids: Vec<Object> = Vec::new();
    for t in texts {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 14.into()]),
            Operation::new("TL", vec![22.into()]),
            Operation::new("Td", vec![60.into(), 700.into()]),
        ];
        for line in t.lines() {
            ops.push(Operation::new("Tj", vec![Object::string_literal(latin(line))]));
            ops.push(Operation::new("T*", vec![]));
        }
        ops.push(Operation::new("ET", vec![]));
        let content = d.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
        kids.push(d.add_object(dictionary! { "Type" => "Page", "Parent" => middle, "Contents" => content }).into());
    }
    let n = texts.len() as i64;
    d.objects.insert(middle, dictionary! { "Type" => "Pages", "Parent" => root, "Kids" => kids, "Count" => n, "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } } }.into());
    d.objects.insert(root, dictionary! { "Type" => "Pages", "Kids" => vec![middle.into()], "Count" => n, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()] }.into());
    let catalog = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    d.trailer.set("Root", catalog);
    d.save(path).unwrap();
}

/// PDF made only of pictures, one per page, like a scanner writes.
pub fn make_scan(path: &Path, images: &[image::RgbImage]) {
    let mut d = Document::with_version("1.5");
    let root: ObjectId = d.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for i in images {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        i.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let img = d.add_object(
            Stream::new(
                dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => i.width() as i64, "Height" => i.height() as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
                jpeg.into_inner(),
            )
            .with_compression(false),
        );
        let (w, h) = (595.0, 595.0 * i.height() as f32 / i.width() as f32);
        let content = d.add_object(Stream::new(dictionary! {}, format!("q {w} 0 0 {h} 0 0 cm /I Do Q").into_bytes()));
        let page = dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()], "Contents" => content, "Resources" => dictionary! { "XObject" => dictionary! { "I" => img } } };
        kids.push(d.add_object(page).into());
    }
    d.objects.insert(root, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
    let catalog = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    d.trailer.set("Root", catalog);
    d.save(path).unwrap();
}

/// First page of a PDF as a picture.
pub fn picture(pdf: &Path, width: u32) -> image::RgbImage {
    picture_of(pdf, 1, width)
}

pub fn picture_of(pdf: &Path, page: u32, width: u32) -> image::RgbImage {
    let p = byfiles_docs::render_preview(&cfg(), pdf, page, width, None).unwrap();
    image::load_from_memory(&p.png).unwrap().into_rgb8()
}

pub const MD: &str = "---\ntitle: Informe anual\n---\n# Año nuevo\n\nEl **niño** tiene un *corazón* enorme y visita [la web](https://example.com/a?b=1&c=2).\n\n## Lista de tareas\n\n1. Primero\n2. Segundo\n   - Anidado con ñandú\n3. Tercero\n\n| Producto | Precio |\n| --- | ---: |\n| Café | 1.234,50 |\n| Azúcar | 12,00 |\n\n> Una cita célebre\n\n```\nlet x = a < b && c;\n```\n\n![remota](https://example.com/pixel.png)\n\nFin del documento.\n";

pub fn write(dir: &Path, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, data).unwrap();
    p
}
