mod common;
use byfiles_core::*;
use common::*;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tests that look at the running processes must not overlap with the others.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn running() -> HashSet<String> {
    let out = std::process::Command::new("tasklist").args(["/FO", "CSV", "/NH"]).output().unwrap().stdout;
    String::from_utf8_lossy(&out)
        .lines()
        .filter(|l| ["WINWORD", "EXCEL.EXE", "POWERPNT"].iter().any(|n| l.to_uppercase().contains(n)))
        .map(|l| l.split(',').take(2).collect())
        .collect()
}

/// Office ends a little after being told to.
#[track_caller]
fn none_left(before: &HashSet<String>) {
    let t = Instant::now();
    while running().difference(before).count() > 0 {
        assert!(t.elapsed() < Duration::from_secs(15), "still running: {:?}", running());
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn office(input: &Path, to: &str, out: &Path) -> Vec<std::path::PathBuf> {
    let r = convert(input, to, out);
    assert!(engine("office").routes().iter().any(|r| r.to == to));
    r
}

#[test]
fn word_formats() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let md = write(d.path(), "Año corazón.md", MD);
    let docx = native(&md, "docx", d.path()).remove(0);
    let pdf = office(&docx, "pdf", d.path());
    assert_eq!(pdf[0].file_name().unwrap().to_string_lossy(), "Año corazón.pdf");
    has(
        &pdf_text(&pdf[0]),
        &[
            "Año nuevo",
            "niño",
            "corazón",
            "Anidado con ñandú",
            "Café",
            "1.234,50",
            "Una cita célebre",
            "let x = a < b && c;",
        ],
    );
    let words = ["Año nuevo", "corazón", "Segundo", "Azúcar", "célebre"];
    for to in ["doc", "odt", "rtf"] {
        let there = office(&docx, to, d.path());
        let back = office(&there[0], "txt", &d.path().join(to));
        has(&fs::read_to_string(&back[0]).unwrap(), &words);
    }
    let html = office(&docx, "html", &d.path().join("h"));
    let text = fs::read_to_string(&html[0]).unwrap();
    has(&text, &["corazón"]);
    assert!(!text.contains("byfiles-") && !text.contains("file:///"), "points to the temporary folder");
    none_left(&before);
}

#[test]
fn chained_and_html() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let md = write(d.path(), "nota.md", MD);
    has(&pdf_text(&office(&md, "pdf", d.path())[0]), &["Año nuevo", "ñandú"]);
    let epub = native(&md, "epub", d.path());
    has(&pdf_text(&office(&epub[0], "pdf", &d.path().join("e"))[0]), &["Año nuevo", "Azúcar"]);
    let rtf = office(&md, "rtf", d.path());
    let back = office(&rtf[0], "md", &d.path().join("m"));
    has(&fs::read_to_string(&back[0]).unwrap(), &["# Año nuevo", "| Producto | Precio |", "**niño**"]);
    image::RgbImage::from_pixel(300, 200, image::Rgb([200, 30, 30])).save(d.path().join("roja.png")).unwrap();
    let html = write(
        d.path(),
        "p.html",
        "<html><head><meta charset=utf-8><style>h1{color:#00f}</style><script>x()</script></head><body><h1>Título</h1><p>Él comió ñoquis</p><img src='roja.png'><img src='http://127.0.0.1:9/no.png'></body></html>",
    );
    let pdf = office(&html, "pdf", &d.path().join("h"));
    has(&pdf_text(&pdf[0]), &["Título", "Él comió ñoquis"]);
    assert!(picture(&pdf[0], 600).pixels().any(|p| p[0] > 180 && p[1] < 60), "the picture is missing");
    none_left(&before);
}

#[test]
fn pdf_to_word() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let docx = native(&write(d.path(), "informe.md", MD), "docx", d.path()).remove(0);
    let pdf = office(&docx, "pdf", d.path()).remove(0);
    let back = office(&pdf, "docx", &d.path().join("b"));
    let text = fs::read_to_string(&native(&back[0], "txt", &d.path().join("t"))[0]).unwrap();
    has(&text, &["Año nuevo", "niño", "corazón", "Café", "1.234,50"]);
    let md = fs::read_to_string(&native(&pdf, "md", &d.path().join("n"))[0]).unwrap();
    assert!(
        md.contains("2. Segundo\n   - Anidado con ñandú\n3. Tercero") && md.contains("| Café | 1.234,50 |"),
        "{md}"
    );
    // Protected, and only some pages.
    let two = d.path().join("dos.pdf");
    make_pdf(&two, &["Primera página", "Segunda página"]);
    let locked = tool(&two, PdfTool::Protect { password: "clave".into() }, d.path()).unwrap().remove(0);
    let out = convert_with(&locked, "docx", &d.path().join("c"), |o| {
        o.password = Some("clave".into());
        o.pages = Some("2".into());
    });
    assert_eq!(flat(&fs::read_to_string(&native(&out[0], "txt", &d.path().join("t2"))[0]).unwrap()), "Segunda página");
    // A scan gives text that can be edited, not a picture.
    if byfiles_docs::ocr_languages().iter().any(|l| l.starts_with("es")) {
        let scan = d.path().join("escaneo.pdf");
        make_scan(&scan, &[picture(&two, 1654)]);
        for to in ["docx", "rtf"] {
            let out = office(&scan, to, &d.path().join("s"));
            let txt = if to == "docx" {
                native(&out[0], "txt", &d.path().join("t3"))
            } else {
                office(&out[0], "txt", &d.path().join("t4"))
            };
            has(&fs::read_to_string(&txt[0]).unwrap(), &["Primera página"]);
        }
        // Mixed: two pages with text and a scanned one.
        let mixed = tool_with(&[&two, &scan], PdfTool::Merge, d.path(), None).unwrap();
        let out = office(&mixed[0], "docx", &d.path().join("x"));
        let text = fs::read_to_string(&native(&out[0], "txt", &d.path().join("t5"))[0]).unwrap();
        has(&text, &["Segunda página"]);
        assert_eq!(flat(&text).matches("Primera página").count(), 2, "{text}");
    }
    none_left(&before);
}

fn workbook(path: &Path) {
    let mut b = rust_xlsxwriter::Workbook::new();
    let s = b.add_worksheet().set_name("Ventas año").unwrap();
    s.write(0, 0, "Categoría").unwrap();
    s.write(0, 1, "Importe").unwrap();
    s.write(1, 0, "Café con leche").unwrap();
    s.write(1, 1, 1234.5).unwrap();
    s.write_formula(2, 1, "=B2*2").unwrap();
    b.add_worksheet().write(0, 0, "Segunda hoja").unwrap();
    b.save(path).unwrap();
}

#[test]
fn excel_formats() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let xlsx = d.path().join("libro ñ.xlsx");
    workbook(&xlsx);
    let words = ["Categoría", "Café con leche", "2469", "Segunda hoja"];
    let pdf = office(&xlsx, "pdf", d.path());
    has(&pdf_text(&pdf[0]), &words);
    for to in ["xls", "ods"] {
        let there = office(&xlsx, to, d.path());
        has(&pdf_text(&office(&there[0], "pdf", &d.path().join(to))[0]), &words);
        let back = office(&there[0], "xlsx", &d.path().join(to));
        has(&pdf_text(&office(&back[0], "pdf", &d.path().join(format!("{to}2")))[0]), &words);
    }
    let csv = write(d.path(), "datos.csv", "Código;Nombre;Total\n00123;Peña;1.234,50\n00456;Núñez;7\n");
    has(&pdf_text(&office(&csv, "pdf", d.path())[0]), &["Código", "00123", "Peña", "Núñez"]);
    // And the way back, from the drawing of a table to cells.
    let table = convert(&pdf[0], "csv", &d.path().join("csv"));
    has(&fs::read_to_string(&table[0]).unwrap(), &["Café con leche"]);
    none_left(&before);
}

#[test]
fn powerpoint_formats() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let pdf = d.path().join("origen.pdf");
    make_pdf(&pdf, &["Diapositiva uno", "Diapositiva dos"]);
    // Our own presentation must open without repairs.
    let pptx = native(&pdf, "pptx", d.path()).remove(0);
    let back = office(&pptx, "pdf", &d.path().join("p"));
    assert_eq!(pages(&back[0]), 2);
    assert!(picture(&back[0], 500).pixels().any(|p| p[0] < 90));
    for to in ["png", "jpg"] {
        let out = office(&pptx, to, &d.path().join(to));
        assert_eq!(out.len(), 2);
        assert!(image::open(&out[1]).unwrap().into_rgb8().pixels().any(|p| p[0] < 90));
    }
    for to in ["ppt", "odp"] {
        let there = office(&pptx, to, d.path());
        let again = office(&there[0], "pptx", &d.path().join(to));
        assert_eq!(pages(&office(&again[0], "pdf", &d.path().join(to))[0]), 2);
    }
    none_left(&before);
}

#[test]
fn damaged_files_and_passwords_do_not_hang() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let out = d.path().join("out");
    let mut garbage = b"PK\x03\x04".to_vec();
    garbage.extend(vec![7u8; 5000]);
    for name in ["a.docx", "b.xlsx", "c.pptx", "d.doc", "e.xls", "f.ppt"] {
        let p = write(d.path(), name, &garbage);
        let t = Instant::now();
        let r = engine("office").convert(&job(&p, "pdf", &out), &JobCtx::silent());
        println!("{name}: {r:?} in {:.1} s", t.elapsed().as_secs_f32());
        assert!(r.is_err(), "{name}");
        assert!(t.elapsed() < Duration::from_secs(25), "{name}: a dialog was waiting");
    }
    // A web page under an old extension, as many sites export.
    let page = "<html><meta charset=utf-8><table><tr><td>Señal</td><td>12</td></tr></table></html>";
    let web = write(d.path(), "web.xls", page);
    has(&pdf_text(&convert(&web, "pdf", &out)[0]), &["Señal", "12"]);
    // Real encryption, made by Word itself.
    let docx = native(&write(d.path(), "s.md", "Secreto ñ"), "docx", d.path()).remove(0);
    let locked = d.path().join("cerrado.docx");
    lock_with_word(&docx, &locked, "clave");
    for (password, to) in [(None, "pdf"), (Some("mala"), "pdf"), (None, "txt")] {
        let mut j = job(&locked, to, &out);
        j.options.password = password.map(str::to_owned);
        let t = Instant::now();
        let r = registry().convert(&j, &JobCtx::silent());
        assert!(matches!(r, Err(ConvertError::Password)), "{password:?}: {r:?}");
        assert!(t.elapsed() < Duration::from_secs(20));
    }
    assert!(!out.exists() || fs::read_dir(&out).unwrap().all(|e| e.unwrap().file_name() != "cerrado.pdf"));
    let ok = convert_with(&locked, "pdf", &out, |o| o.password = Some("clave".into()));
    has(&pdf_text(&ok[0]), &["Secreto ñ"]);
    none_left(&before);
}

/// Through a script, so that the fixture does not depend on the code under test.
fn lock_with_word(from: &Path, to: &Path, password: &str) {
    let script = "$w = New-Object -ComObject Word.Application; $w.DisplayAlerts = 0; \
        $d = $w.Documents.Open($env:BYFILES_FROM); $d.Password = $env:BYFILES_PW; $d.SaveAs2($env:BYFILES_TO, 16); $d.Close(0); $w.Quit()";
    let s = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("BYFILES_FROM", from)
        .env("BYFILES_TO", to)
        .env("BYFILES_PW", password)
        .status()
        .unwrap();
    assert!(s.success() && to.is_file());
}

#[test]
fn cancelling_leaves_nothing() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    let d = dir();
    let long = MD.repeat(400);
    let docx = native(&write(d.path(), "largo.md", long), "docx", d.path()).remove(0);
    for wait in [300, 2500] {
        let out = d.path().join("out");
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ctx = JobCtx::new(flag.clone(), |_, _| {});
        let j = job(&docx, "pdf", &out);
        let t = Instant::now();
        let worker = std::thread::spawn(move || engine("office").convert(&j, &ctx));
        std::thread::sleep(Duration::from_millis(wait));
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        let r = worker.join().unwrap();
        println!("cancelled after {:.2} s", t.elapsed().as_secs_f32());
        assert!(matches!(r, Err(ConvertError::Cancelled)), "{r:?}");
        assert!(!out.exists() || fs::read_dir(&out).unwrap().count() == 0);
        none_left(&before);
    }
}

#[test]
fn several_jobs_at_once_with_the_users_word_open() {
    if !has_office() {
        return;
    }
    let _one = alone();
    let before = running();
    // Plays the part of the user: a Word of their own, with a document they are writing.
    let mut user = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "$w = New-Object -ComObject Word.Application; $w.DisplayAlerts = 0; $d = $w.Documents.Add(); $d.Content.Text = 'mio'; \
             [Console]::Out.WriteLine('ready'); [Console]::In.ReadLine() | Out-Null; \
             [Console]::Out.WriteLine($w.Documents.Count.ToString() + $w.ActiveDocument.Content.Text.Trim()); $d.Close(0); $w.Quit()"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = std::io::BufRead::lines(std::io::BufReader::new(user.stdout.take().unwrap()));
    assert_eq!(said.next().unwrap().unwrap(), "ready");
    let theirs = running();

    let d = dir();
    let docx = native(&write(d.path(), "n.md", MD), "docx", d.path()).remove(0);
    let xlsx = d.path().join("l.xlsx");
    workbook(&xlsx);
    let scan = d.path().join("o.pdf");
    make_pdf(&scan, &["Hola", "Adiós"]);
    let t = Instant::now();
    std::thread::scope(|s| {
        for (n, input, to) in [
            (0, &docx, "pdf"),
            (1, &docx, "odt"),
            (2, &xlsx, "pdf"),
            (3, &scan, "docx"),
            (4, &scan, "png"),
            (5, &docx, "epub"),
        ] {
            let out = d.path().join(n.to_string());
            s.spawn(move || {
                let _ = convert(input, to, &out);
            });
        }
    });
    println!("six at once: {:.1} s", t.elapsed().as_secs_f32());
    none_left(&theirs);
    std::io::Write::write_all(user.stdin.as_mut().unwrap(), b"\n").unwrap();
    assert_eq!(said.next().unwrap().unwrap(), "1mio", "the user's document was touched");
    user.wait().unwrap();
    none_left(&before);
}
