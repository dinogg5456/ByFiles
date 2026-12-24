//! Pictures to PDF, signing, cropping, metadata and passwords per file.
mod common;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use byfiles_core::*;
use common::*;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use lopdf::{Document, Object, Stream, dictionary, text_string};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const RED: Rgb<u8> = Rgb([220, 20, 20]);
const WHITE: Rgb<u8> = Rgb([255, 255, 255]);

#[track_caller]
fn near(a: Rgb<u8>, b: Rgb<u8>) {
    assert!(a.0.iter().zip(b.0).all(|(x, y)| x.abs_diff(y) < 30), "{a:?} is not {b:?}");
}

/// Pixel at a fraction of the picture.
fn at(img: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    *img.get_pixel((x * img.width() as f32) as u32, (y * img.height() as f32) as u32)
}

/// Same shape and colours, compared in a grid that avoids the borders between areas.
#[track_caller]
fn same(a: &RgbImage, b: &RgbImage) {
    let (ra, rb) = (a.width() as f32 / a.height() as f32, b.width() as f32 / b.height() as f32);
    assert!((ra / rb - 1.0).abs() < 0.02, "shapes {ra} {rb}");
    for y in 0..8 {
        for x in 0..8 {
            let (x, y) = ((x as f32 + 0.5) / 8.0, (y as f32 + 0.5) / 8.0);
            near(at(a, x, y), at(b, x, y));
        }
    }
}

/// Four different quarters, so that any turn or mirror shows.
fn quarters(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| match (x < w / 2, y < h / 2) {
        (true, true) => RED,
        (false, true) => Rgb([20, 160, 40]),
        (true, false) => Rgb([30, 60, 210]),
        (false, false) => Rgb([240, 200, 30]),
    })
}

fn encoded(img: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.into().write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// JPEG with the EXIF mark a phone leaves.
fn turned_jpeg(img: &RgbImage, orientation: u8) -> Vec<u8> {
    let jpeg = encoded(img.clone(), ImageFormat::Jpeg);
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    exif.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend((exif.len() as u16 + 2).to_be_bytes());
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

/// Uncompressed TIFF, a page per picture with its orientation.
fn tiff(frames: &[(RgbImage, u16)]) -> Vec<u8> {
    let mut out = b"II*\0\0\0\0\0".to_vec();
    let mut link = 4;
    for (img, turn) in frames {
        let pixels = out.len() as u32;
        out.extend(img.as_raw());
        let bits = out.len() as u32;
        out.extend([8, 0, 8, 0, 8, 0]);
        if out.len() % 2 == 1 {
            out.push(0);
        }
        let start = out.len() as u32;
        out[link..link + 4].copy_from_slice(&start.to_le_bytes());
        let tags = [
            (256, 4, 1, img.width()),
            (257, 4, 1, img.height()),
            (258, 3, 3, bits),
            (259, 3, 1, 1),
            (262, 3, 1, 2),
            (273, 4, 1, pixels),
            (274, 3, 1, u32::from(*turn)),
            (277, 3, 1, 3),
            (278, 4, 1, img.height()),
            (279, 4, 1, img.as_raw().len() as u32),
        ];
        out.extend((tags.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in tags {
            out.extend((tag as u16).to_le_bytes());
            out.extend((kind as u16).to_le_bytes());
            out.extend((count as u32).to_le_bytes());
            out.extend(value.to_le_bytes());
        }
        link = out.len();
        out.extend([0; 4]);
    }
    out
}

fn pictures(inputs: &[&Path], page_size: PageSize, margin: f32, out: &Path) -> PathBuf {
    tool_with(inputs, PdfTool::FromImages { page_size, margin }, out, None).unwrap().remove(0)
}

fn sizes(pdf: &Path) -> Vec<(i32, i32)> {
    let d = Document::load(pdf).unwrap();
    let side = |p, i: usize| {
        d.get_dictionary(p).unwrap().get(b"MediaBox").unwrap().as_array().unwrap()[i].as_float().unwrap().round() as i32
    };
    d.page_iter().map(|p| (side(p, 2), side(p, 3))).collect()
}

fn images(d: &Document) -> Vec<&Stream> {
    let all = d.objects.values().filter_map(|o| o.as_stream().ok());
    all.filter(|s| s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Image")).collect()
}

#[test]
fn pictures_in_every_orientation() {
    let d = dir();
    let img = quarters(320, 200);
    for n in 1..=8u8 {
        let mut upright = DynamicImage::ImageRgb8(img.clone());
        upright.apply_orientation(Orientation::from_exif(n).unwrap());
        let upright = upright.into_rgb8();
        let jpg = write(d.path(), &format!("foto {n} ñ.jpg"), turned_jpeg(&img, n));
        let tif = write(d.path(), &format!("escaneo {n}.tif"), tiff(&[(img.clone(), u16::from(n))]));
        for input in [jpg, tif] {
            let pdf = pictures(&[&input], PageSize::Fit, 0.0, &d.path().join("out"));
            same(&picture(&pdf, 400), &upright);
        }
    }
}

#[test]
fn pictures_keep_their_data() {
    let d = dir();
    let photo = quarters(300, 200);
    let jpeg = encoded(photo.clone(), ImageFormat::Jpeg);
    let mut logo = RgbaImage::from_pixel(120, 80, Rgba([220, 20, 20, 255]));
    for (x, _, p) in logo.enumerate_pixels_mut() {
        p[3] = if x < 40 {
            0
        } else if x < 80 {
            128
        } else {
            255
        };
    }
    let a = write(d.path(), "foto.jpg", &jpeg);
    let b = write(d.path(), "logo.png", encoded(logo, ImageFormat::Png));
    let c = write(d.path(), "libro.tiff", tiff(&[(photo.clone(), 1), (quarters(200, 300), 1), (photo.clone(), 1)]));
    let e = write(d.path(), "otra.bmp", encoded(photo.clone(), ImageFormat::Bmp));
    let f = write(d.path(), "web.webp", encoded(photo.clone(), ImageFormat::WebP));
    let g = write(d.path(), "anim.gif", encoded(photo.clone(), ImageFormat::Gif));
    let pdf = pictures(&[&a, &b, &c, &e, &f, &g], PageSize::Fit, 0.0, d.path());
    assert_eq!(pdf.file_name().unwrap(), "foto-images.pdf");
    assert_eq!(pages(&pdf), 8);

    let doc = Document::load(&pdf).unwrap();
    let all = images(&doc);
    // Same pixels as the original JPEG, not another generation.
    let kept =
        all.iter().find(|s| s.dict.get(b"Filter").and_then(Object::as_name).is_ok_and(|n| n == b"DCTDecode")).unwrap();
    assert!(kept.content.len() <= jpeg.len());
    assert!(image::load_from_memory(&kept.content).unwrap() == image::load_from_memory(&jpeg).unwrap());
    assert_eq!(all.iter().filter(|s| s.dict.has(b"SMask")).count(), 1);
    let shown = picture_of(&pdf, 2, 300);
    near(at(&shown, 0.15, 0.5), WHITE);
    near(at(&shown, 0.5, 0.5), Rgb([237, 137, 137]));
    near(at(&shown, 0.85, 0.5), RED);
    for page in [3, 5, 6, 7, 8] {
        same(&picture_of(&pdf, page, 300), &photo);
    }
    same(&picture_of(&pdf, 4, 300), &quarters(200, 300));
}

#[test]
fn paper_sizes_and_margins() {
    let d = dir();
    let wide = write(d.path(), "ancha.png", encoded(quarters(1600, 900), ImageFormat::Png));
    let tall = write(d.path(), "alta.png", encoded(quarters(900, 1600), ImageFormat::Png));
    let run = |size, margin| pictures(&[&wide, &tall], size, margin, &d.path().join("out"));
    let a4 = run(PageSize::A4, 20.0);
    assert_eq!(sizes(&a4), [(842, 595), (595, 842)]);
    assert_eq!(sizes(&run(PageSize::Letter, 0.0)), [(792, 612), (612, 792)]);
    let shown = picture(&a4, 842);
    // 20 mm are 57 points.
    near(*shown.get_pixel(50, 297), WHITE);
    near(*shown.get_pixel(64, 290), RED);
    let fit = sizes(&run(PageSize::Fit, 10.0));
    assert!((fit[0].0 - 57) * 9 / 16 - (fit[0].1 - 57) < 2, "{fit:?}");

    let bad = |size, margin| tool(&wide, PdfTool::FromImages { page_size: size, margin }, d.path());
    for m in [-1.0, f32::NAN, f32::INFINITY, 101.0] {
        assert!(matches!(bad(PageSize::Fit, m), Err(ConvertError::InvalidOption(_))), "{m}");
    }
    assert!(matches!(bad(PageSize::A4, 100.0), Err(ConvertError::InvalidOption(_))));
    let broken = write(d.path(), "rota.png", b"\x89PNG\r\n\x1a\nnada");
    let text = write(d.path(), "texto.txt", b"hola");
    for input in [broken, text] {
        assert!(tool(&input, PdfTool::FromImages { page_size: PageSize::Fit, margin: 0.0 }, d.path()).is_err());
    }
}

/// A page whose visible area is not at the origin, with content that leaves its state dirty.
fn page(path: &Path, rotate: i64, unit: f32, extra: &str) {
    let mut d = Document::with_version("1.6");
    let mut content = String::new();
    // Visible: x from 100 to 400, y from 40 to 300.
    for (x, y, c) in [
        (100, 170, "0.86 0.08 0.08"),
        (250, 170, "0.08 0.63 0.16"),
        (100, 40, "0.12 0.24 0.82"),
        (250, 40, "0.94 0.78 0.12"),
    ] {
        content += &format!("{c} rg {x} {y} 150 130 re f\n");
    }
    content += extra;
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let content = d.add_object(Stream::new(dictionary! {}, content.into_bytes()));
    let root = d.new_object_id();
    let boxed = |v: [i64; 4]| v.map(Object::from).to_vec();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content });
    d.objects.insert(
        root,
        dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()], "Rotate" => rotate,
            "MediaBox" => boxed([50, 20, 450, 320]), "CropBox" => boxed([100, 40, 400, 300]),
            "Resources" => dictionary! { "Font" => dictionary! { "F" => font } },
        }
        .into(),
    );
    if unit != 1.0 {
        d.get_dictionary_mut(page).unwrap().set("UserUnit", unit);
    }
    let catalog = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    d.trailer.set("Root", catalog);
    d.save(path).unwrap();
}

fn mark(page: u32, x: f32, y: f32, width: f32, height: f32) -> Area {
    Area { page, x, y, width, height }
}

fn signature(w: u32, h: u32) -> String {
    // Black, with the left half transparent.
    let img = RgbaImage::from_fn(w, h, |x, _| Rgba([0, 0, 0, if x < w / 2 { 0 } else { 255 }]));
    BASE64_STANDARD.encode(encoded(img, ImageFormat::Png))
}

#[test]
fn signatures_go_where_they_were_put() {
    let d = dir();
    // Unbalanced state, a tiny scale, a clip and an open text object.
    let dirty = "q 0.01 0 0 0.01 9 9 cm 0 0 1 1 re W n /F 1 Tf BT 3 Tr";
    for (rotate, unit, extra) in [(0, 1.0, ""), (90, 1.0, dirty), (180, 2.0, "Q Q"), (270, 1.0, dirty), (-90, 1.5, "")]
    {
        let pdf = d.path().join(format!("girado {rotate} {unit}.pdf"));
        page(&pdf, rotate, unit, extra);
        let before = picture(&pdf, 600);
        let image = format!("data:image/png;base64,{}", signature(200, 100));
        // The second area is square: the picture keeps its shape, in the middle.
        let side = 0.3;
        let square = side * before.width() as f32 / before.height() as f32;
        let areas = vec![mark(1, 0.05, 0.05, 0.2, 0.1), mark(1, 0.6, 0.5, side, square)];
        let out = tool(&pdf, PdfTool::Sign { image, areas }, d.path()).unwrap();
        let after = picture(&out[0], 600);
        assert_eq!(after.dimensions(), before.dimensions());
        near(at(&after, 0.6 + side * 0.75, 0.5 + square * 0.5), Rgb([0, 0, 0]));
        for (x, y) in [
            (side * 0.25, square * 0.5),
            (side * 0.75, square * 0.15),
            (side * 0.75, square * 0.85),
            (side * 1.1, square * 0.5),
        ] {
            near(at(&after, 0.6 + x, 0.5 + y), at(&before, 0.6 + x, 0.5 + y));
        }
        near(at(&after, 0.05 + 0.2 * 0.6, 0.1), Rgb([0, 0, 0]));
        let doc = Document::load(&out[0]).unwrap();
        // The picture and its mask, however many times it is placed.
        assert_eq!(images(&doc).len(), 2);
    }
}

#[test]
fn wrong_signatures_and_areas() {
    let d = dir();
    let pdf = d.path().join("a.pdf");
    make_pdf(&pdf, &["Uno"]);
    let good = signature(20, 10);
    let blank = BASE64_STANDARD.encode(encoded(RgbaImage::new(9, 9), ImageFormat::Png));
    let jpeg = BASE64_STANDARD.encode(encoded(quarters(9, 9), ImageFormat::Jpeg));
    let one = vec![mark(1, 0.1, 0.1, 0.2, 0.2)];
    let out = d.path().join("out");
    for image in ["", "%%%", "data:image/png,abc", &good[..40], &blank, &jpeg] {
        let r = tool(&pdf, PdfTool::Sign { image: image.into(), areas: one.clone() }, &out);
        assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
    }
    let wrong = [
        vec![],
        vec![mark(0, 0.1, 0.1, 0.2, 0.2)],
        vec![mark(2, 0.1, 0.1, 0.2, 0.2)],
        vec![mark(1, -0.1, 0.1, 0.2, 0.2)],
        vec![mark(1, 0.1, 0.9, 0.2, 0.2)],
        vec![mark(1, 0.1, 0.1, 0.0, 0.2)],
        vec![mark(1, 0.1, 0.1, 0.2, -0.2)],
        vec![mark(1, f32::NAN, 0.1, 0.2, 0.2)],
        vec![mark(1, 0.1, 0.1, f32::INFINITY, 0.2)],
    ];
    for areas in wrong {
        for t in [PdfTool::Sign { image: good.clone(), areas: areas.clone() }, PdfTool::Redact { areas }] {
            let r = tool(&pdf, t, &out);
            assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
        }
    }
    assert_eq!(fs::read_dir(&out).map_or(0, |r| r.count()), 0);
}

#[test]
fn cropping_follows_what_is_seen() {
    let d = dir();
    for (rotate, unit) in [(0, 1.0), (90, 1.0), (180, 2.0), (270, 1.0)] {
        let pdf = d.path().join(format!("girado {rotate}.pdf"));
        page(&pdf, rotate, unit, "");
        let crop = |p: &Path, left, top, right, bottom| {
            tool(p, PdfTool::Crop { left, top, right, bottom, pages: None }, &d.path().join("out")).unwrap().remove(0)
        };
        let expected = |img: &RgbImage, l: f32, t: f32, r: f32, b: f32| {
            let (w, h) = (img.width() as f32, img.height() as f32);
            image::imageops::crop_imm(
                img,
                (l * w) as u32,
                (t * h) as u32,
                ((1.0 - l - r) * w) as u32,
                ((1.0 - t - b) * h) as u32,
            )
            .to_image()
        };
        let once = crop(&pdf, 0.4, 0.1, 0.0, 0.3);
        let whole = expected(&picture(&pdf, 900), 0.4, 0.1, 0.0, 0.3);
        same(&picture(&once, 500), &whole);
        // Again, relative to what is left.
        same(&picture(&crop(&once, 0.0, 0.3, 0.2, 0.0), 500), &expected(&whole, 0.0, 0.3, 0.2, 0.0));
    }
    let pdf = d.path().join("texto.pdf");
    make_pdf(&pdf, &["Uno", "Dos", "Tres"]);
    let out =
        tool(&pdf, PdfTool::Crop { left: 0.1, top: 0.0, right: 0.1, bottom: 0.2, pages: Some("2".into()) }, d.path())
            .unwrap();
    let doc = Document::load(&out[0]).unwrap();
    let cropped: Vec<bool> = doc.page_iter().map(|p| doc.get_dictionary(p).unwrap().has(b"CropBox")).collect();
    assert_eq!(cropped, [false, true, false]);
    for v in [-0.1, 0.46, f32::NAN] {
        let r = tool(&pdf, PdfTool::Crop { left: v, top: 0.0, right: 0.0, bottom: 0.0, pages: None }, d.path());
        assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
    }
    let r =
        tool(&pdf, PdfTool::Crop { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0, pages: Some("9".into()) }, d.path());
    assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
}

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:p="http://ns.adobe.com/pdf/1.3/" p:Keywords="viejas" xmp:CreatorTool="Editor X"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Titulo viejo</rdf:li></rdf:Alt></dc:title><dc:creator><rdf:Seq><rdf:li>Autora vieja</rdf:li></rdf:Seq></dc:creator></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#;

fn with_metadata(path: &Path) {
    make_pdf(path, &["Uno", "Dos"]);
    let mut d = Document::load(path).unwrap();
    let info = d.add_object(dictionary! {
        "Title" => text_string("Titulo viejo"), "Author" => text_string("Autora vieja"),
        "Creator" => text_string("Editor X"), "Producer" => text_string("Motor Y"), "CreationDate" => text_string("D:20200101000000Z"),
    });
    d.trailer.set("Info", info);
    let xmp =
        d.add_object(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, XMP.as_bytes().to_vec()));
    let page = d.page_iter().next().unwrap();
    let private = dictionary! { "Editor" => dictionary! { "Private" => text_string("cosa privada") } };
    d.get_dictionary_mut(page).unwrap().set("PieceInfo", private);
    d.get_dictionary_mut(page).unwrap().set("Metadata", xmp);
    d.catalog_mut().unwrap().set("Metadata", xmp);
    d.save(path).unwrap();
}

fn xmp_of(pdf: &Path) -> Option<String> {
    let d = Document::load(pdf).unwrap();
    let s = d.catalog().unwrap().get_deref(b"Metadata", &d).ok()?.as_stream().ok()?;
    Some(String::from_utf8(s.get_plain_content().unwrap()).unwrap())
}

#[test]
fn metadata_in_both_places() {
    let d = dir();
    let pdf = d.path().join("doc.pdf");
    with_metadata(&pdf);
    let old = byfiles_docs::pdf_info(&cfg(), &pdf, None).unwrap();
    assert_eq!(
        (old.pages, old.title.as_deref(), old.creator.as_deref(), old.encrypted),
        (2, Some("Titulo viejo"), Some("Editor X"), false)
    );

    let set = |title: Option<&str>, author: Option<&str>, keywords: Option<&str>, clear| PdfTool::Metadata {
        title: title.map(Into::into),
        author: author.map(Into::into),
        subject: None,
        keywords: keywords.map(Into::into),
        clear,
    };
    let title = "Año <nuevo> & 日本語 😀";
    let out = tool(&pdf, set(Some(title), None, Some("uno, dos"), false), d.path()).unwrap();
    let new = byfiles_docs::pdf_info(&cfg(), &out[0], None).unwrap();
    assert_eq!(new.title.as_deref(), Some(title));
    assert_eq!(
        (new.author.as_deref(), new.keywords.as_deref(), new.creator.as_deref()),
        (Some("Autora vieja"), Some("uno, dos"), Some("Editor X"))
    );
    let xmp = xmp_of(&out[0]).unwrap();
    has(&xmp, &["Año &lt;nuevo&gt; &amp; 日本語 😀", "Autora vieja", "uno, dos", "<rdf:li>dos</rdf:li>", "Editor X"]);
    assert!(!xmp.contains("Titulo viejo") && !xmp.contains("viejas"), "{xmp}");
    has(&pdf_text(&out[0]), &["Uno", "Dos"]);

    let out = tool(&pdf, set(None, Some(""), None, false), d.path()).unwrap();
    let new = byfiles_docs::pdf_info(&cfg(), &out[0], None).unwrap();
    assert_eq!((new.title.as_deref(), new.author), (Some("Titulo viejo"), None));
    assert!(!xmp_of(&out[0]).unwrap().contains("Autora"));

    let out = tool(&pdf, set(Some("Limpio"), None, None, true), d.path()).unwrap();
    let new = byfiles_docs::pdf_info(&cfg(), &out[0], None).unwrap();
    assert_eq!((new.title.as_deref(), new.author, new.creator), (Some("Limpio"), None, None));
    assert_eq!(xmp_of(&out[0]), None);
    let doc = Document::load(&out[0]).unwrap();
    assert_eq!(doc.trailer.get_deref(b"Info", &doc).unwrap().as_dict().unwrap().len(), 1);
    let dump = format!("{:?}", doc.objects);
    assert!(!dump.contains("PieceInfo") && !dump.contains("cosa privada"));

    let r = tool(&pdf, set(None, None, None, false), d.path());
    assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
}

fn protect(input: &Path, password: &str, out: &Path) -> PathBuf {
    tool(input, PdfTool::Protect { password: password.into() }, out).unwrap().remove(0)
}

#[test]
fn a_password_for_each_file() {
    let d = dir();
    let mut inputs = Vec::new();
    for (name, text) in [("a", "Primero"), ("b", "Segundo"), ("c", "Tercero")] {
        let p = d.path().join(format!("{name}.pdf"));
        make_pdf(&p, &[text]);
        inputs.push(p);
    }
    let a = protect(&inputs[0], "clave á", d.path());
    let c = protect(&inputs[2], "otra", d.path());
    let run = |passwords: &[Option<&str>]| {
        let req = PdfToolRequest {
            inputs: vec![a.clone(), inputs[1].clone(), c.clone()],
            tool: PdfTool::Merge,
            password: None,
            passwords: passwords.iter().map(|p| p.map(Into::into)).collect(),
        };
        byfiles_docs::run_pdf_tool(&cfg(), &req, &d.path().join("out"), &JobCtx::silent())
    };
    let out = run(&[Some("clave á"), None, Some("otra")]).unwrap();
    has(&pdf_text_with(&out[0], Some("clave á")), &["Primero", "Segundo", "Tercero"]);
    for wrong in [&[Some("clave á")][..], &[Some("otra"), None, Some("clave á")]] {
        let r = run(wrong);
        assert!(matches!(r, Err(ConvertError::Password)), "{r:?}");
    }
    let info = |p| byfiles_docs::pdf_info(&cfg(), &a, p);
    assert!(info(Some("clave á")).unwrap().encrypted);
    assert!(matches!(info(None), Err(ConvertError::Password)));
}

#[test]
fn protection_and_cancelling() {
    let d = dir();
    let plain = d.path().join("a.pdf");
    make_pdf(&plain, &["Uno", "Dos", "Tres", "Cuatro"]);
    let locked = protect(&plain, "clave", d.path());
    let photo = write(d.path(), "f.png", encoded(quarters(90, 60), ImageFormat::Png));
    let areas = vec![mark(1, 0.1, 0.1, 0.2, 0.2), mark(4, 0.1, 0.1, 0.2, 0.2)];
    let sign = PdfTool::Sign { image: signature(20, 10), areas: areas.clone() };
    let redact = PdfTool::Redact { areas };
    let crop = PdfTool::Crop { left: 0.1, top: 0.0, right: 0.0, bottom: 0.0, pages: None };
    let metadata =
        PdfTool::Metadata { title: Some("T".into()), author: None, subject: None, keywords: None, clear: false };
    for t in [sign.clone(), redact.clone(), crop, metadata] {
        assert!(matches!(tool(&locked, t.clone(), d.path()), Err(ConvertError::Password)));
        let out = tool_with(&[&locked], t, d.path(), Some("clave")).unwrap();
        assert!(matches!(byfiles_docs::pdf_info(&cfg(), &out[0], None), Err(ConvertError::Password)));
        has(&pdf_text_with(&out[0], Some("clave")), &["Dos", "Tres"]);
    }
    let from = PdfTool::FromImages { page_size: PageSize::Fit, margin: 0.0 };
    for (input, t) in [(&plain, sign), (&plain, redact), (&photo, from)] {
        let out = d.path().join("cancelado");
        let flag = Arc::new(AtomicBool::new(false));
        let stop = flag.clone();
        // Midway, at the first progress of the work itself.
        let ctx = JobCtx::new(flag, move |f, _| stop.store(f > 0.0, Ordering::Relaxed));
        let req = PdfToolRequest { inputs: vec![input.clone(); 3], tool: t, password: None, passwords: vec![] };
        let r = byfiles_docs::run_pdf_tool(&cfg(), &req, &out, &ctx);
        assert!(matches!(r, Err(ConvertError::Cancelled)), "{r:?}");
        assert_eq!(fs::read_dir(&out).map_or(0, |r| r.count()), 0);
    }
}

#[test]
fn a_mark_does_not_replace_another() {
    // Two tools in a row use the same resource names.
    let d = dir();
    let pdf = d.path().join("a.pdf");
    make_pdf(&pdf, &["Uno"]);
    let sign = |p: &Path, y| {
        tool(p, PdfTool::Sign { image: signature(20, 10), areas: vec![mark(1, 0.1, y, 0.4, 0.1)] }, d.path())
            .unwrap()
            .remove(0)
    };
    let twice = sign(&sign(&pdf, 0.3), 0.6);
    let shown = picture(&twice, 600);
    near(at(&shown, 0.35, 0.35), Rgb([0, 0, 0]));
    near(at(&shown, 0.35, 0.65), Rgb([0, 0, 0]));
}
