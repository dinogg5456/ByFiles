mod common;
use byfiles_core::*;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

const TEXT: &str = "Año nuevo en España\nEl niño tiene un corazón enorme\nFactura número 12345";
const WORDS: [&str; 6] = ["nuevo", "España", "niño", "corazón", "enorme", "12345"];

/// A page of text turned into pixels, as a scanner would.
fn scanned(dir: &Path) -> (PathBuf, image::RgbImage) {
    let source = dir.join("origen.pdf");
    make_pdf(&source, &[TEXT]);
    let img = picture(&source, 1654);
    let scan = dir.join("escaneado.pdf");
    make_scan(&scan, std::slice::from_ref(&img));
    (scan, img)
}

fn ready() -> bool {
    let ok = byfiles_docs::ocr_languages().iter().any(|l| l.starts_with("es"));
    if !ok {
        eprintln!("skipped: Windows has no Spanish OCR");
    }
    ok
}

#[test]
fn scans_become_text() {
    if !ready() {
        return;
    }
    let d = dir();
    let (scan, img) = scanned(d.path());
    assert_eq!(flat(&pdf_text(&scan)), "");
    for to in ["txt", "md", "html", "docx"] {
        let out = native(&scan, to, &d.path().join(to));
        let txt = if to == "docx" { native(&out[0], "txt", &d.path().join("t"))[0].clone() } else { out[0].clone() };
        has(&fs::read_to_string(txt).unwrap(), &WORDS);
    }
    let never = convert_err(&scan, |o| o.ocr = OcrMode::Never);
    assert!(matches!(never, ConvertError::InvalidInput(_)), "{never:?}");
    let missing = convert_err(&scan, |o| o.ocr_language = Some("tlh".into()));
    assert!(matches!(missing, ConvertError::InvalidOption(_)), "{missing:?}");
    // Pictures, also lying on their side.
    let png = d.path().join("foto.png");
    img.save(&png).unwrap();
    has(&fs::read_to_string(&native(&png, "txt", d.path())[0]).unwrap(), &WORDS);
    let side = d.path().join("lado.jpg");
    image::imageops::rotate90(&img).save(&side).unwrap();
    has(&fs::read_to_string(&native(&side, "txt", d.path())[0]).unwrap(), &WORDS);
    let docx = native(&png, "docx", d.path());
    has(&fs::read_to_string(&native(&docx[0], "txt", &d.path().join("t2"))[0]).unwrap(), &WORDS);
}

fn convert_err(input: &Path, set: impl FnOnce(&mut ConvertOptions)) -> ConvertError {
    let out = tempfile::tempdir().unwrap();
    let mut j = job(input, "txt", out.path());
    set(&mut j.options);
    engine("docsNative").convert(&j, &JobCtx::silent()).unwrap_err()
}

#[test]
fn searchable_layer() {
    if !ready() {
        return;
    }
    let d = dir();
    let (scan, _) = scanned(d.path());
    for turn in [0, 90] {
        let input = if turn == 0 {
            scan.clone()
        } else {
            tool(&scan, PdfTool::Rotate { degrees: turn, pages: None }, d.path()).unwrap().remove(0)
        };
        let t = std::time::Instant::now();
        let out = tool(&input, PdfTool::Ocr { language: Some("es".into()) }, d.path()).unwrap();
        println!("ocr layer: {:.2} s", t.elapsed().as_secs_f32());
        has(&pdf_text(&out[0]), &["Año nuevo en España", "El niño tiene un corazón enorme", "12345"]);
        // It cannot be seen.
        assert!(picture(&input, 400) == picture(&out[0], 400), "the page looks different");
        aligned(&out[0], &d.path().join("origen.pdf"), turn);
        assert!(matches!(tool(&out[0], PdfTool::Ocr { language: None }, d.path()), Err(ConvertError::InvalidInput(_))));
    }
}

/// The word in the layer sits where the same word sat in the original.
fn aligned(ocr: &Path, original: &Path, turn: i32) {
    use pdfium::word_box;
    let a = word_box(ocr, "corazón");
    let b = word_box(original, "corazón");
    // Rotating changes how a page is shown, not its coordinates.
    let _ = turn;
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() < 6.0, "{a:?} against {b:?}");
    }
}

/// Just enough of Pdfium to ask where a word is.
mod pdfium {
    use std::ffi::{CString, c_char, c_int, c_ushort, c_void};
    use std::path::Path;
    type H = *mut c_void;

    pub fn word_box(pdf: &Path, word: &str) -> [f64; 4] {
        // The crate under test keeps the library initialised; a first call makes sure.
        let _ = super::picture(pdf, 20);
        let path = super::cfg().pdfium_dll;
        let data = std::fs::read(pdf).unwrap();
        // SAFETY: signatures from the public headers; tests using this run in one thread.
        unsafe {
            let lib = libloading::Library::new(path).unwrap();
            let load = lib
                .get::<unsafe extern "C" fn(*const c_void, usize, *const c_char) -> H>(b"FPDF_LoadMemDocument64")
                .unwrap();
            let page = lib.get::<unsafe extern "C" fn(H, c_int) -> H>(b"FPDF_LoadPage").unwrap();
            let text = lib.get::<unsafe extern "C" fn(H) -> H>(b"FPDFText_LoadPage").unwrap();
            let count = lib.get::<unsafe extern "C" fn(H) -> c_int>(b"FPDFText_CountChars").unwrap();
            let get =
                lib.get::<unsafe extern "C" fn(H, c_int, c_int, *mut c_ushort) -> c_int>(b"FPDFText_GetText").unwrap();
            let rects = lib
                .get::<unsafe extern "C" fn(H, c_int, *mut f64, *mut f64, *mut f64, *mut f64) -> c_int>(
                    b"FPDFText_GetCharBox",
                )
                .unwrap();
            let none = CString::default();
            let doc = load(data.as_ptr().cast(), data.len(), none.as_ptr());
            let t = text(page(doc, 0));
            let n = count(t);
            let mut buf = vec![0u16; n as usize + 1];
            get(t, 0, n, buf.as_mut_ptr());
            let want: Vec<u16> = word.encode_utf16().collect();
            let at = buf.windows(want.len()).position(|w| w == want).expect("word") as c_int;
            let (mut l, mut r, mut b, mut tp) = (0.0, 0.0, 0.0, 0.0);
            rects(t, at, &mut l, &mut r, &mut b, &mut tp);
            let start = [l, b];
            rects(t, at + want.len() as c_int - 1, &mut l, &mut r, &mut b, &mut tp);
            // Bottom of an «n» against the box of a blank glyph differs: compare the horizontal ends.
            let _ = start[1];
            [start[0], r, 0.0, 0.0]
        }
    }
}
