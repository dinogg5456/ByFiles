mod common;
use byfiles_core::*;
use common::*;
use std::fs;
use std::io::Read;

const ALL: [&str; 10] = [
    "Año nuevo",
    "niño",
    "corazón",
    "Primero",
    "Segundo",
    "Anidado con ñandú",
    "Café",
    "1.234,50",
    "Una cita célebre",
    "let x = a < b && c;",
];

fn zip_text(path: &std::path::Path, name: &str) -> String {
    let mut z = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn markdown_round_trips_through_every_format() {
    let d = dir();
    let md = write(d.path(), "Año.md", MD);
    for middle in ["docx", "html", "epub"] {
        let out = d.path().join(middle);
        let made = native(&md, middle, &out);
        assert_eq!(made[0].file_name().unwrap().to_string_lossy(), format!("Año.{middle}"));
        for last in ["txt", "md", "html", "docx", "epub"] {
            if last == middle {
                continue;
            }
            let end = native(&made[0], last, &out.join(last));
            let text = if matches!(last, "docx" | "epub") {
                native(&end[0], "txt", &out.join("t"))[0].clone()
            } else {
                end[0].clone()
            };
            let text = fs::read_to_string(text).unwrap();
            match last {
                "html" => has(&text.replace("&lt;", "<").replace("&amp;", "&"), &ALL),
                "md" => {
                    has(
                        &text,
                        &[
                            "# Año nuevo",
                            "**niño**",
                            "*corazón*",
                            "## Lista de tareas",
                            "1. Primero",
                            "3. Tercero",
                            "- Anidado",
                            "| Producto | Precio |",
                            "> Una cita",
                            "```",
                            "https://example.com/a?b=1&c=2",
                        ],
                    );
                }
                _ => has(&text, &ALL),
            }
        }
    }
}

#[test]
fn html_is_sanitised_and_never_leaves_its_folder() {
    let d = dir();
    fs::create_dir(d.path().join("web")).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(20, 10, image::Rgb([200, 0, 0])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    write(d.path(), "secret.png", png.get_ref());
    write(&d.path().join("web"), "foto 1.png", png.get_ref());
    let page = "<html><head><title>T</title><script>alert(1)</script></head><body onload='x()'>\
        <p onclick='evil()'>Hola <b>niño</b></p><img src='foto%201.png' alt='foto'><img src='../secret.png' alt='fuera'>\
        <a href='javascript:evil()'>malo</a> <a href='https://ok.example/'>bueno</a><iframe src='http://x'></iframe>\
        <table><tr><th>A</th><th>B</th></tr><tr><td colspan=2>junto</td></tr></table></body></html>";
    let page = write(&d.path().join("web"), "a.html", page);
    let docx = native(&page, "docx", &d.path().join("1"));
    let mut z = zip::ZipArchive::new(fs::File::open(&docx[0]).unwrap()).unwrap();
    let media = z.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.contains("media/"))).count();
    assert_eq!(media, 1, "only the picture inside the folder");
    let _ = &mut z;
    let back = native(&docx[0], "html", &d.path().join("2"));
    let html = fs::read_to_string(&back[0]).unwrap();
    assert!(!html.contains("evil") && !html.contains("<script") && !html.contains("javascript"));
    has(
        &html,
        &["<strong>niño</strong>", "https://ok.example/", "data:image/png;base64,", "colspan=\"2\"", "malo", "fuera"],
    );
    // Markdown puts pictures in a folder next to it.
    let md = native(&page, "md", &d.path().join("3"));
    assert_eq!(md.len(), 2);
    assert!(md[1].join("1.png").is_file());
    has(&fs::read_to_string(&md[0]).unwrap(), &["![foto](a_img/1.png)"]);
}

#[test]
fn epub_is_valid() {
    let d = dir();
    let text = format!("{MD}\n# Capítulo dos & más\n\nOtro texto.\n");
    let epub = native(&write(d.path(), "libro.md", text), "epub", d.path());
    let mut raw = [0u8; 58];
    fs::File::open(&epub[0]).unwrap().read_exact(&mut raw).unwrap();
    // First entry, uncompressed, without extra field: readers sniff it at a fixed place.
    assert_eq!(&raw[30..58], b"mimetypeapplication/epub+zip");
    let opf = zip_text(&epub[0], "OEBPS/content.opf");
    let xml = roxmltree::Document::parse(&opf).unwrap();
    has(&opf, &["version=\"3.0\"", "dcterms:modified", "properties=\"nav\"", "<dc:title>Informe anual</dc:title>"]);
    let mut pages = 0;
    for item in xml.descendants().filter(|n| n.has_tag_name(("http://www.idpf.org/2007/opf", "item"))) {
        let href = item.attribute("href").unwrap();
        let text = zip_text(&epub[0], &format!("OEBPS/{href}"));
        if href.ends_with("xhtml") {
            let o = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
            roxmltree::Document::parse_with_options(&text, o).unwrap_or_else(|e| panic!("{href}: {e}\n{text}"));
            // EPUB does not allow remote pictures.
            assert!(!text.contains("pixel.png"));
            pages += 1;
        }
    }
    assert!(pages >= 3, "nav and two chapters");
    has(&zip_text(&epub[0], "OEBPS/nav.xhtml"), &["Año nuevo", "Capítulo dos &amp; más"]);
}

#[test]
fn pdf_to_text_formats_and_pictures() {
    let d = dir();
    let pdf = d.path().join("Prueba de corazón.pdf");
    make_pdf(&pdf, &["Año, niño, corazón\nSegunda línea del texto", "Página dos", "Página tres"]);
    for to in ["txt", "html", "md", "epub", "docx"] {
        let out = native(&pdf, to, &d.path().join(to));
        let txt = if matches!(to, "epub" | "docx") {
            native(&out[0], "txt", &d.path().join("t"))[0].clone()
        } else {
            out[0].clone()
        };
        has(
            &fs::read_to_string(txt).unwrap(),
            &["Año, niño, corazón", "Segunda línea del texto", "Página dos", "Página tres"],
        );
    }
    for to in ["jpg", "png", "webp", "tiff"] {
        let out = convert_with(&pdf, to, &d.path().join(to), |o| {
            o.pages = Some("3,1".into());
            o.dpi = Some(72);
        });
        let names: Vec<String> = out.iter().map(|p| p.file_name().unwrap().to_string_lossy().into()).collect();
        assert_eq!(names, [format!("Prueba de corazón-03.{to}"), format!("Prueba de corazón-01.{to}")]);
        let img = image::open(&out[0]).unwrap().into_rgb8();
        assert_eq!(img.dimensions(), (595, 842));
        assert!(img.pixels().any(|p| p[0] < 80), "the page is blank");
    }
    let out = convert_with(&pdf, "png", &d.path().join("max"), |o| o.max_width = Some(200));
    assert_eq!(image::image_dimensions(&out[0]).unwrap().0, 200);
    let slides = native(&pdf, "pptx", &d.path().join("p"));
    assert!(zip_text(&slides[0], "ppt/presentation.xml").contains("rId5"));
    let p = byfiles_docs::render_preview(&cfg(), &pdf, 2, 300, None).unwrap();
    assert_eq!((p.width, p.pages), (300, 3));
    assert!(matches!(byfiles_docs::render_preview(&cfg(), &pdf, 4, 300, None), Err(ConvertError::InvalidOption(_))));
}

#[test]
fn bad_input_gives_errors_and_no_files() {
    let d = dir();
    let out = d.path().join("out");
    let garbage = [b"%PDF-1.7\n".to_vec(), vec![0xAB; 3000]].concat();
    for (name, data) in
        [("a.pdf", garbage.clone()), ("b.pdf", vec![]), ("c.docx", garbage.clone()), ("d.epub", garbage)]
    {
        let p = write(d.path(), name, data);
        let r = engine("docsNative").convert(&job(&p, "txt", &out), &JobCtx::silent());
        assert!(matches!(r, Err(ConvertError::InvalidInput(_))), "{name}: {r:?}");
    }
    // A package with an entry that expands without end must stop early.
    let bomb = d.path().join("bomb.docx");
    let mut z = zip::ZipWriter::new(fs::File::create(&bomb).unwrap());
    z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    let zeros = vec![b' '; 1 << 20];
    for _ in 0..600 {
        std::io::Write::write_all(&mut z, &zeros).unwrap();
    }
    z.finish().unwrap();
    let r = engine("docsNative").convert(&job(&bomb, "txt", &out), &JobCtx::silent());
    assert!(matches!(r, Err(ConvertError::InvalidInput(ref e)) if e.contains("size")), "{r:?}");
    assert!(!out.exists() || fs::read_dir(&out).unwrap().count() == 0);
    // Absurd nesting must not overflow the stack.
    let deep = write(d.path(), "deep.html", format!("{}fondo", "<div><b>".repeat(20_000)));
    has(&fs::read_to_string(&native(&deep, "txt", &out)[0]).unwrap(), &["fondo"]);
}

#[test]
fn legacy_encodings_and_long_paths() {
    let d = dir();
    let ansi = write(d.path(), "ansi.txt", b"El ni\xF1o comi\xF3 en Espa\xF1a. Ma\xF1ana ser\xE1 otro d\xEDa.");
    has(
        &fs::read_to_string(&native(&ansi, "html", d.path())[0]).unwrap(),
        &["El niño comió en España. Mañana será otro día."],
    );
    let mut long = d.path().to_path_buf();
    while long.as_os_str().len() < 300 {
        long.push("carpeta con nombre bastante largo ñ");
    }
    fs::create_dir_all(&long).unwrap();
    let pdf = long.join("largo.pdf");
    make_pdf(&pdf, &["Ruta larga"]);
    let out = native(&pdf, "txt", &long.join("salida"));
    has(&fs::read_to_string(&out[0]).unwrap(), &["Ruta larga"]);
}
