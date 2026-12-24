mod common;
use byfiles_core::*;
use common::*;
use lopdf::{Document, Object, Stream, dictionary};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A page with drawing instructions of its own; `F1` is Helvetica.
fn page(path: &Path, content: &str) {
    make_pdf(path, &[""]);
    let mut d = Document::load(path).unwrap();
    let id = d.page_iter().next().unwrap();
    let bytes = content.chars().map(|c| c as u32 as u8).collect();
    let stream = d.add_object(Stream::new(dictionary! {}, bytes));
    d.get_dictionary_mut(id).unwrap().set("Contents", stream);
    d.save(path).unwrap();
}

fn at(x: i32, y: i32, text: &str) -> String {
    format!("BT /F1 10 Tf {x} {y} Td ({text}) Tj ET\n")
}

fn sheets(xlsx: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(fs::File::open(xlsx).unwrap()).unwrap();
    let mut names: Vec<String> =
        z.file_names().map(|n| n.unwrap().into_owned()).filter(|n| n.starts_with("xl/worksheets/sheet")).collect();
    names.sort();
    names.iter().map(|n| std::io::read_to_string(z.by_name(n).unwrap()).unwrap()).collect()
}

#[test]
fn ruled_and_aligned_tables_become_cells() {
    let d = dir();
    let rows = [["Producto", "Unidades", "Importe"], ["Café molido", "12", "1.234,50"], ["Azúcar", "7", "18,00"]];
    let mut ruled = String::new();
    let mut plain = at(60, 780, "Ventas del año");
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let (x, y) = (60 + 150 * c as i32, 700 - 25 * r as i32);
            ruled += &format!("{x} {} 150 25 re S\n", y - 8);
            ruled += &at(x + 6, y, cell);
            plain += &at(x, y, cell);
        }
    }
    for (name, content) in [("reglas.pdf", ruled), ("alineada.pdf", plain)] {
        let pdf = d.path().join(name);
        page(&pdf, &content);
        let csv = fs::read_to_string(&native(&pdf, "csv", d.path())[0]).unwrap();
        println!("{csv}");
        let csv = csv.replace([';', '"', '\t'], ",").replace(",,", ",");
        has(&csv, &["Producto,Unidades,Importe", "Azúcar,7,"]);
        assert!(csv.contains("Café molido"));
        let xlsx = native(&pdf, "xlsx", d.path());
        let xml = sheets(&xlsx[0]).concat();
        // Numbers, not text that looks like them.
        assert!(xml.contains("<v>1234.5</v>") && xml.contains("<v>12</v>"), "{xml}");
        let html = fs::read_to_string(&native(&pdf, "html", d.path())[0]).unwrap();
        assert!(html.contains("<table"), "{html}");
        // The way back through Excel, when it is there.
        if name == "reglas.pdf" && has_office() {
            has(&pdf_text(&convert(&xlsx[0], "pdf", &d.path().join("x"))[0]), &["Café molido", "Azúcar"]);
        }
    }
}

#[test]
fn columns_read_in_order_with_headings() {
    let d = dir();
    let pdf = d.path().join("columnas.pdf");
    let mut c = String::from("BT /F1 22 Tf 60 780 Td (Título principal) Tj ET\n");
    for i in 0..12 {
        c += &at(60, 730 - 14 * i, &format!("izquierda línea {i} con bastante texto"));
        c += &at(320, 730 - 14 * i, &format!("derecha línea {i} con bastante texto"));
    }
    page(&pdf, &c);
    let md = fs::read_to_string(&native(&pdf, "md", d.path())[0]).unwrap();
    assert!(md.contains("# Título principal"), "{md}");
    assert!(md.find("izquierda línea 11").unwrap() < md.find("derecha línea 0").unwrap(), "columns are mixed: {md}");
    // A paragraph, not one per line.
    has(&md, &["texto izquierda línea 5 con bastante texto izquierda línea 6"]);
}

/// A file that opens without a password but forbids copying and changing.
fn restricted(path: &Path) {
    use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
    use lopdf::{EncryptionState, EncryptionVersion, Permissions};
    make_pdf(path, &["Prohibido copiar"]);
    let mut d = Document::load(path).unwrap();
    d.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"), Object::string_literal("0123456789abcdef")]);
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V4 {
        document: &d,
        encrypt_metadata: true,
        crypt_filters: [(b"StdCF".to_vec(), filter)].into(),
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: "dueño",
        user_password: "",
        permissions: Permissions::PRINTABLE,
    })
    .unwrap();
    d.encrypt(&state).unwrap();
    d.save(path).unwrap();
}

#[test]
fn restrictions_need_the_owner_password() {
    let d = dir();
    let pdf = d.path().join("r.pdf");
    restricted(&pdf);
    // Looking at it is allowed.
    assert_eq!(pages(&pdf), 1);
    let mut j = job(&pdf, "txt", d.path());
    let r = engine("docsNative").convert(&j, &JobCtx::silent());
    assert!(matches!(r, Err(ConvertError::Password)), "{r:?}");
    let turn = || PdfTool::Rotate { degrees: 90, pages: None };
    assert!(matches!(tool(&pdf, turn(), d.path()), Err(ConvertError::Password)));
    j.options.password = Some("dueño".into());
    let t = engine("docsNative").convert(&j, &JobCtx::silent()).unwrap();
    has(&fs::read_to_string(&t[0]).unwrap(), &["Prohibido copiar"]);
    let out = tool_with(&[&pdf], turn(), d.path(), Some("dueño")).unwrap();
    assert_eq!(pages(&out[0]), 1);
    // Still restricted afterwards.
    assert!(matches!(tool(&out[0], turn(), d.path()), Err(ConvertError::Password)));
}

#[test]
fn cancelling_midway_leaves_no_files() {
    let d = dir();
    let pdf = d.path().join("largo.pdf");
    make_pdf(&pdf, &["Texto de la página"; 60]);
    let ctx = || {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        JobCtx::new(flag, move |p, _| {
            if p > 0.3 {
                f.store(true, Ordering::SeqCst);
            }
        })
    };
    let out = d.path().join("out");
    for to in ["png", "txt", "xlsx", "pptx"] {
        let r = engine("docsNative").convert(&job(&pdf, to, &out), &ctx());
        assert!(matches!(r, Err(ConvertError::Cancelled)), "{to}: {r:?}");
        assert_eq!(fs::read_dir(&out).map_or(0, |r| r.count()), 0);
    }
    let req = PdfToolRequest {
        inputs: vec![pdf],
        tool: PdfTool::Split { ranges: vec![] },
        password: None,
        passwords: vec![],
    };
    let r = byfiles_docs::run_pdf_tool(&cfg(), &req, &out, &ctx());
    assert!(matches!(r, Err(ConvertError::Cancelled)), "{r:?}");
    assert_eq!(fs::read_dir(&out).map_or(0, |r| r.count()), 0);
}

#[test]
fn many_threads_share_pdfium() {
    let d = dir();
    std::thread::scope(|s| {
        for n in 0..4 {
            let base = d.path();
            s.spawn(move || {
                let dir = &base.join(format!("d{n}"));
                fs::create_dir(dir).unwrap();
                let pdf = dir.join(format!("{n}.pdf"));
                make_pdf(&pdf, &[&format!("Documento {n}"), "Otra"]);
                for _ in 0..3 {
                    has(&fs::read_to_string(&native(&pdf, "txt", dir)[0]).unwrap(), &[&format!("Documento {n}")]);
                    native(&pdf, "jpg", dir);
                    tool(&pdf, PdfTool::Number { start: 1, format: "{n}".into() }, dir).unwrap();
                }
            });
        }
    });
}
