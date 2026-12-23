mod common;
use byfiles_core::*;
use common::*;
use image::{Rgb, RgbImage};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use std::fs;
use std::path::Path;

fn edit(path: &Path, f: impl FnOnce(&mut Document)) {
    let mut d = Document::load(path).unwrap();
    f(&mut d);
    d.save(path).unwrap();
}

fn noise(w: u32, h: u32) -> RgbImage {
    let mut s = 7u32;
    RgbImage::from_fn(w, h, |x, y| {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let n = (s >> 28) as u8;
        Rgb([(x * 255 / w) as u8 / 2 + n, (y * 255 / h) as u8 / 2 + n, 90 + n])
    })
}

fn titles(pdf: &Path) -> Vec<(String, u32)> {
    // Through the raw objects: (title, page), depth first.
    let d = Document::load(pdf).unwrap();
    let pages: Vec<_> = d.page_iter().collect();
    fn walk(d: &Document, parent: &Dictionary, pages: &[lopdf::ObjectId], out: &mut Vec<(String, u32)>) {
        let mut next = parent.get(b"First").and_then(Object::as_reference).ok();
        while let Some(id) = next {
            let i = d.get_dictionary(id).unwrap();
            let page = i.get(b"Dest").unwrap().as_array().unwrap()[0].as_reference().unwrap();
            let n = pages.iter().position(|p| *p == page).expect("bookmark to a missing page") as u32 + 1;
            out.push((lopdf::decode_text_string(i.get(b"Title").unwrap()).unwrap(), n));
            walk(d, i, pages, out);
            next = i.get(b"Next").and_then(Object::as_reference).ok();
        }
    }
    let mut out = Vec::new();
    if let Ok(root) = d.catalog().unwrap().get_deref(b"Outlines", &d) {
        walk(&d, root.as_dict().unwrap(), &pages, &mut out);
    }
    out
}

/// Adds bookmarks through named destinations, the hard case.
fn bookmark(path: &Path, marks: &[(&str, usize)]) {
    edit(path, |d| {
        let pages: Vec<_> = d.page_iter().collect();
        let root = d.new_object_id();
        let ids: Vec<_> = marks.iter().map(|_| d.new_object_id()).collect();
        let mut dests = Dictionary::new();
        for (i, (title, page)) in marks.iter().enumerate() {
            dests.set(format!("n{i}"), vec![pages[*page].into(), "Fit".into()]);
            let mut item = dictionary! { "Title" => lopdf::text_string(title), "Parent" => root, "Dest" => Object::Name(format!("n{i}").into_bytes()) };
            if i + 1 < ids.len() {
                item.set("Next", ids[i + 1]);
            }
            d.objects.insert(ids[i], item.into());
        }
        d.objects.insert(root, dictionary! { "First" => ids[0], "Last" => ids[ids.len() - 1] }.into());
        let c = d.catalog_mut().unwrap();
        c.set("Outlines", root);
        c.set("Dests", dests);
    });
}

#[test]
fn merge_split_reorder_rotate() {
    let d = dir();
    let (a, b) = (d.path().join("primero ñ.pdf"), d.path().join("segundo.pdf"));
    make_pdf(&a, &["Uno año", "Dos"]);
    make_pdf(&b, &["Tres", "Cuatro", "Cinco"]);
    bookmark(&b, &[("Índice", 0), ("Final", 2)]);
    let m = tool_with(&[&a, &b], PdfTool::Merge, d.path(), None).unwrap();
    assert_eq!(pages(&m[0]), 5);
    let text = pdf_text(&m[0]);
    has(&text, &["Uno año", "Dos", "Tres", "Cuatro", "Cinco"]);
    assert_eq!(
        titles(&m[0]),
        [("primero ñ".into(), 1), ("segundo".into(), 3), ("Índice".into(), 3), ("Final".into(), 5)]
    );

    let s = tool(&m[0], PdfTool::Split { ranges: vec!["1-2".into(), "5".into()] }, d.path()).unwrap();
    assert_eq!(s.len(), 2);
    has(&pdf_text(&s[0]), &["Uno año", "Dos"]);
    assert_eq!(flat(&pdf_text(&s[1])), "Cinco");
    assert_eq!(titles(&s[1]), [("segundo".into(), 1), ("Final".into(), 1)]);
    // Pages left out must not travel hidden inside.
    let raw = Document::load(&s[1]).unwrap();
    assert_eq!(raw.objects.values().filter(|o| o.as_dict().is_ok_and(|d| d.has_type(b"Page"))).count(), 1);
    let each = tool(&b, PdfTool::Split { ranges: vec![] }, &d.path().join("each")).unwrap();
    assert_eq!(each.iter().map(|p| flat(&pdf_text(p))).collect::<Vec<_>>(), ["Tres", "Cuatro", "Cinco"]);

    let r = tool(&b, PdfTool::Reorder { order: vec![3, 1] }, d.path()).unwrap();
    let text = flat(&pdf_text(&r[0]));
    assert!(text.starts_with("Cinco") && text.ends_with("Tres") && !text.contains("Cuatro"), "{text}");
    for bad in [vec![1, 1], vec![4], vec![0], vec![]] {
        assert!(matches!(tool(&b, PdfTool::Reorder { order: bad }, d.path()), Err(ConvertError::InvalidOption(_))));
    }

    let t = tool(&b, PdfTool::Rotate { degrees: -90, pages: Some("1".into()) }, d.path()).unwrap();
    let p = byfiles_docs::render_preview(&cfg(), &t[0], 1, 842, None).unwrap();
    assert_eq!((p.width, p.height), (842, 595));
    let p = byfiles_docs::render_preview(&cfg(), &t[0], 2, 595, None).unwrap();
    assert_eq!((p.width, p.height), (595, 842));
    assert!(matches!(
        tool(&b, PdfTool::Rotate { degrees: 45, pages: None }, d.path()),
        Err(ConvertError::InvalidOption(_))
    ));
}

#[test]
fn passwords() {
    let d = dir();
    let a = d.path().join("a.pdf");
    make_pdf(&a, &["Secreto del niño", "Otra"]);
    let p = tool(&a, PdfTool::Protect { password: "contraseña".into() }, d.path()).unwrap().remove(0);
    let raw = fs::read(&p).unwrap();
    assert!(raw.windows(5).any(|w| w == b"AESV3"), "not AES-256");
    for wrong in [None, Some("otra"), Some("contrasena")] {
        let mut j = job(&p, "txt", d.path());
        j.options.password = wrong.map(str::to_owned);
        assert!(matches!(registry().convert(&j, &JobCtx::silent()), Err(ConvertError::Password)));
        assert!(matches!(byfiles_docs::render_preview(&cfg(), &p, 1, 50, wrong), Err(ConvertError::Password)));
        assert!(matches!(tool_with(&[&p], PdfTool::ExtractImages, d.path(), wrong), Err(ConvertError::Password)));
    }
    has(&pdf_text_with(&p, Some("contraseña")), &["Secreto del niño"]);
    for wrong in ["", "x"] {
        assert!(matches!(tool(&p, PdfTool::Unlock { password: wrong.into() }, d.path()), Err(ConvertError::Password)));
    }
    let u = tool(&p, PdfTool::Unlock { password: "contraseña".into() }, d.path()).unwrap();
    has(&pdf_text(&u[0]), &["Secreto del niño", "Otra"]);
    // What comes out of a protected file stays protected with the same password.
    let r = tool_with(&[&p], PdfTool::Reorder { order: vec![2] }, d.path(), Some("contraseña")).unwrap();
    assert!(matches!(byfiles_docs::render_preview(&cfg(), &r[0], 1, 50, None), Err(ConvertError::Password)));
    assert_eq!(flat(&pdf_text_with(&r[0], Some("contraseña"))), "Otra");
    assert!(matches!(tool(&a, PdfTool::Unlock { password: "x".into() }, d.path()), Err(ConvertError::InvalidInput(_))));
    assert!(matches!(
        tool(&a, PdfTool::Protect { password: "".into() }, d.path()),
        Err(ConvertError::InvalidOption(_))
    ));
}

fn darkest(img: &RgbImage) -> Option<(u32, u32)> {
    // Centre of everything drawn.
    let dark: Vec<_> = img.enumerate_pixels().filter(|p| p.2[0] < 235).map(|p| (p.0, p.1)).collect();
    let n = dark.len() as u32;
    (n > 0).then(|| (dark.iter().map(|p| p.0).sum::<u32>() / n, dark.iter().map(|p| p.1).sum::<u32>() / n))
}

#[test]
fn watermark_and_numbers_follow_rotation_and_crop() {
    let d = dir();
    for turn in [0i64, 90, 180, 270] {
        let a = d.path().join(format!("r{turn}.pdf"));
        make_pdf(&a, &["", ""]);
        edit(&a, |d| {
            for p in d.page_iter().collect::<Vec<_>>() {
                let content = d.add_object(Stream::new(dictionary! {}, b"q 3 0 0 3 50 50 cm".to_vec()));
                let p = d.get_dictionary_mut(p).unwrap();
                p.set("Rotate", turn);
                p.set("CropBox", vec![100.into(), 200.into(), 500.into(), 800.into()]);
                p.set("Contents", content);
            }
        });
        let w = tool(
            &a,
            PdfTool::Watermark { text: "Edición de año".into(), opacity: 0.9, position: WatermarkPosition::Top },
            d.path(),
        )
        .unwrap();
        has(&pdf_text(&w[0]), &["Edición de año"]);
        let img = picture(&w[0], 400);
        let (x, y) = darkest(&img).expect("nothing drawn");
        assert!(x.abs_diff(200) < 12 && y < img.height() / 8, "turn {turn}: {x},{y} of {:?}", img.dimensions());
        let n = tool(&a, PdfTool::Number { start: 5, format: "Página {n} / {total}".into() }, d.path()).unwrap();
        has(&pdf_text(&n[0]), &["Página 5 / 6", "Página 6 / 6"]);
        let img = picture(&n[0], 400);
        let (x, y) = darkest(&img).expect("nothing drawn");
        assert!(x.abs_diff(200) < 12 && y > img.height() * 9 / 10, "turn {turn}: {x},{y} of {:?}", img.dimensions());
        let c = tool(
            &a,
            PdfTool::Watermark { text: "BORRADOR".into(), opacity: 0.3, position: WatermarkPosition::Diagonal },
            d.path(),
        )
        .unwrap();
        let img = picture(&c[0], 400);
        let (x, y) = darkest(&img).expect("nothing drawn");
        assert!(x.abs_diff(200) < 15 && y.abs_diff(img.height() / 2) < 15, "turn {turn}: {x},{y}");
        has(&pdf_text(&c[0]), &["BORRADOR"]);
    }
    let a = d.path().join("r0.pdf");
    for (text, opacity) in [("  ", 0.5), ("x", 0.0), ("x", 1.5), ("x", f32::NAN)] {
        let t = PdfTool::Watermark { text: text.into(), opacity, position: WatermarkPosition::Center };
        assert!(matches!(tool(&a, t, d.path()), Err(ConvertError::InvalidOption(_))));
    }
}

#[test]
fn compress_shrinks_and_never_grows() {
    let d = dir();
    let a = d.path().join("fotos.pdf");
    make_scan(&a, &[noise(2400, 1800), noise(2400, 1800)]);
    let before = picture(&a, 300);
    let t = std::time::Instant::now();
    let c = tool(&a, PdfTool::Compress { quality: 60 }, d.path()).unwrap();
    let (old, new) = (fs::metadata(&a).unwrap().len(), fs::metadata(&c[0]).unwrap().len());
    println!("compress: {old} -> {new} in {:.2} s", t.elapsed().as_secs_f32());
    assert!(new * 3 < old);
    assert_eq!(pages(&c[0]), 2);
    let after = picture(&c[0], 300);
    let diff: u64 = before.as_raw().iter().zip(after.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
    assert!(diff / (before.as_raw().len() as u64) < 8, "the picture changed");
    // Already as small as it gets: the same bytes.
    let again = tool(&c[0], PdfTool::Compress { quality: 100 }, &d.path().join("2")).unwrap();
    assert!(fs::metadata(&again[0]).unwrap().len() <= new);
    let text = d.path().join("texto.pdf");
    make_pdf(&text, &["Hola"]);
    let c = tool(&text, PdfTool::Compress { quality: 50 }, d.path()).unwrap();
    has(&pdf_text(&c[0]), &["Hola"]);
}

#[test]
fn extract_images() {
    let d = dir();
    let a = d.path().join("fotos.pdf");
    let photo = noise(300, 200);
    make_scan(&a, &[photo.clone(), noise(100, 80), photo]);
    let out = tool(&a, PdfTool::ExtractImages, d.path()).unwrap();
    let sizes: Vec<_> = out.iter().map(|p| image::image_dimensions(p).unwrap()).collect();
    assert_eq!(sizes, [(300, 200), (100, 80)], "the repeated one comes out once");
    let text = d.path().join("t.pdf");
    make_pdf(&text, &["Hola"]);
    let empty = d.path().join("none");
    assert!(matches!(tool(&text, PdfTool::ExtractImages, &empty), Err(ConvertError::InvalidInput(_))));
    assert_eq!(fs::read_dir(&empty).map_or(0, |r| r.count()), 0);
}

#[test]
fn damaged_and_odd_files() {
    let d = dir();
    let a = d.path().join("a.pdf");
    make_pdf(&a, &["Reparado", "Dos"]);
    // Without its cross reference table Pdfium rebuilds it.
    let mut raw = fs::read(&a).unwrap();
    let at = raw.windows(9).rposition(|w| w == b"startxref").unwrap();
    raw.truncate(at);
    let broken = write(d.path(), "roto.pdf", &raw);
    let r = tool(&broken, PdfTool::Reorder { order: vec![2, 1] }, d.path()).unwrap();
    has(&pdf_text(&r[0]), &["Dos Reparado"]);
    for cut in (0..raw.len()).step_by(raw.len() / 12) {
        let half = write(d.path(), "medio.pdf", &raw[..cut]);
        for t in
            [PdfTool::Compress { quality: 50 }, PdfTool::Rotate { degrees: 90, pages: None }, PdfTool::ExtractImages]
        {
            let _ = tool(&half, t, &d.path().join("x"));
        }
    }
}
