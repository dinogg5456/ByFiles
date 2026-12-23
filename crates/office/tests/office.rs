//! With the real programs: they create the files, and they open the results.
mod common;
use byfiles_office::*;
use common::*;
use std::fs;
use std::path::Path;
use std::process::Command;

fn run(step: &str, dir: &Path) {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/office.ps1"))
        .arg(step)
        .arg(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{step}: {}", String::from_utf8_lossy(&out.stderr));
}

fn has_office() -> bool {
    let ok = ["Word", "Excel", "PowerPoint"].iter().all(|n| {
        let key = format!("HKCR\\{n}.Application\\CLSID");
        Command::new("reg").args(["query", &key]).output().is_ok_and(|o| o.status.success())
    });
    if !ok {
        eprintln!("skipped: Microsoft Office is not installed");
    }
    ok
}

#[test]
#[ignore = "takes a minute with Word, Excel and PowerPoint"]
fn office_opens_the_results() {
    if !has_office() {
        return;
    }
    let d = dir();
    let made = d.path().join("made");
    fs::create_dir(&made).unwrap();
    run("make", &made);
    for n in ["word.docx", "word.docm", "word.dotx"] {
        bind(&made.join(n), &d.path().join(n));
    }
    for n in ["book.xlsx", "book.xlsm", "deck.pptx", "deck.pptm", "deck.ppsx"] {
        fs::copy(made.join(n), d.path().join(n)).unwrap();
    }
    let out = d.path().join("out");
    fs::create_dir(&out).unwrap();
    for name in ["word.docx", "word.docm", "word.dotx", "deck.pptx", "deck.pptm", "deck.ppsx"] {
        replace(&d.path().join(name), &[rule("juan pérez", "Ana\nLuz & <Cía>")]);
    }
    for name in ["book.xlsx", "book.xlsm"] {
        let r = [
            rule("precio", "Coste\nneto"),
            rule("2025", "2026"),
            rule("Cantidad", "Unidades"),
            rule("Juan Pérez", "Ana"),
        ];
        replace(&d.path().join(name), &r);
    }
    let v = |a: &str, b: &str| (a.to_string(), b.to_string());
    let values = [v("Juan Pérez", "Eva"), v("«Ciudad»", "Oslo")];
    for name in ["word.docx", "word.docm", "word.dotx"] {
        fill_template(&d.path().join(name), &values, &out.join(format!("fill {name}.docx"))).unwrap();
    }
    // To be sure that damage would be noticed.
    break_part(
        &d.path().join("book.xlsx"),
        "xl/tables/table1.xml",
        &out.join("bad.xlsx"),
        "name=\"Cantidad\"",
        "name=\"Precio\"",
    );
    break_part(&d.path().join("word.docx"), "word/document.xml", &out.join("bad.docx"), "</w:body>", "<w:t></w:body>");
    break_part(
        &d.path().join("deck.pptx"),
        "ppt/slides/slide1.xml",
        &out.join("bad.pptx"),
        "</a:t>",
        "</a:t></a:nada>",
    );
    // How Office reads spaces that are not marked to be kept.
    docx(
        &out.join("spaces.docx"),
        "<w:p><w:r><w:t>[</w:t></w:r><w:r><w:t> a </w:t></w:r><w:r><w:t>]</w:t></w:r></w:p>",
    );
    break_part(
        &made.join("book.xlsx"),
        "xl/sharedStrings.xml",
        &out.join("spaces.xlsx"),
        "<t>Precio 2025</t>",
        "<t> a </t>",
    );
    run("check", &out);

    let log = fs::read_to_string(out.join("log.txt")).unwrap();
    println!("{log}");
    let has = |line: &str| assert!(log.lines().any(|l| l == line), "missing: {line}");
    for bad in ["bad.docx", "bad.xlsx", "bad.pptx"] {
        has(&format!("{bad}=DAMAGED"));
    }
    assert_eq!(log.matches("DAMAGED").count(), 3);
    has("spaces.docx body=[a]/");
    has("spaces.xlsx E4=a");
    let new = "Ana/Luz & <Cía>";
    for k in ["word.docx", "word.docm", "word.dotx"] {
        word(&log, k, new, "«Ciudad»", 1);
        word(&log, &format!("fill {k}.docx"), "Eva", "Oslo", 0);
    }
    for k in ["book.xlsx", "book.xlsm"] {
        has(&format!("{k} columns=Coste/neto,Cantidad,Suma"));
        has(&format!("{k} formula==[@Cantidad]*2"));
        has(&format!("{k} A2=2025"));
        has(&format!("{k} A4=Total Coste/neto"));
        has(&format!("{k} E2=Coste/neto de Ana!"));
        has(&format!("{k} E3=Unidades"));
        has(&format!("{k} E4=Coste/neto 2026"));
        has(&format!("{k} bold=True"));
        has(&format!("{k} comment=Coste/neto segé Ana"));
        has(&format!("{k} header=&\"Arial,Bold\"&12Coste/neto"));
        has(&format!("{k} footer=Coste/neto && &P"));
        has(&format!("{k} box=Cuadro: Coste/neto"));
        has(&format!("{k} art=Arte Ana"));
        has(&format!("{k} charts=1"));
    }
    for k in ["deck.pptx", "deck.pptm", "deck.ppsx"] {
        has(&format!("{k} shape1=Hola {new}"));
        has(&format!("{k} shape2=Uno/Dos {new}"));
        has(&format!("{k} table={new}"));
        has(&format!("{k} notes=Nota de {new}"));
    }
}

fn word(log: &str, k: &str, new: &str, city: &str, fields: usize) {
    for line in [
        format!("body=Yo, {new}, {new} firmafirmo.\tFin/{city}/{new}/Contrato de {new}/Nota de {new}/{new}/celda/"),
        format!("header=Cabecera de {new}/"),
        format!("footer=Pie de {new}/"),
        format!("footnote=Al pie, {new}"),
        format!("comment=Comenta {new}"),
        format!("box=Cuadro de {new}/"),
        format!("fields={fields}"),
        // Tied to the title, which still has the old name.
        format!("control ligado=Contrato de {new} False"),
    ] {
        assert!(log.lines().any(|l| l == format!("{k} {line}")), "missing in {k}: {line}");
    }
}

fn break_part(from: &Path, name: &str, to: &Path, find: &str, put: &str) {
    let z = zip::ZipArchive::new(fs::File::open(from).unwrap()).unwrap();
    let names: Vec<String> = z.file_names().map(|n| n.unwrap().to_string()).collect();
    let parts: Vec<(&str, Vec<u8>)> = names
        .iter()
        .map(|n| {
            let data = raw(from, n).unwrap();
            if n != name {
                return (n.as_str(), data);
            }
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains(find));
            (n.as_str(), text.replace(find, put).into_bytes())
        })
        .collect();
    zip_file(to, &parts);
}

/// Ties a content control to the title of the document, as the cover pages of Word do.
fn bind(from: &Path, to: &Path) {
    let xml = part(from, "word/document.xml");
    let at = xml.find("<w:alias w:val=\"ligado\"/>").unwrap();
    let end = xml[at..].find("<w:text/>").unwrap();
    let find = &xml[at..at + end];
    let binding = "<w:dataBinding w:prefixMappings=\"xmlns:ns0='http://purl.org/dc/elements/1.1/' xmlns:ns1='http://schemas.openxmlformats.org/package/2006/metadata/core-properties' \" w:xpath=\"/ns1:coreProperties[1]/ns0:title[1]\" w:storeItemID=\"{6C3C8BC8-F283-45AE-878A-BAB7291924A1}\"/>";
    break_part(from, "word/document.xml", to, find, &format!("{find}{binding}"));
}
