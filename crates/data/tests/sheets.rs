mod common;

use byfiles_core::{ConvertError, ConvertOptions, JobCtx};
use calamine::{Data, Reader, Xlsx, open_workbook};
use common::Bench;
use rust_xlsxwriter::{ExcelDateTime, Format, Formula, Workbook};
use serde_json::{Value, json};
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Without the byte order mark, which must be there.
fn read_csv(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    String::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").expect("BOM").to_vec()).unwrap()
}

fn cells(path: &Path, sheet: usize) -> Vec<Vec<Data>> {
    let mut book: Xlsx<_> = open_workbook(path).unwrap();
    book.worksheet_range_at(sheet).unwrap().unwrap().rows().map(|r| r.to_vec()).collect()
}

fn s(text: &str) -> Data {
    Data::String(text.into())
}

fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Two sheets with accents, dates, booleans, a formula with its cached value and an empty sheet.
fn workbook(bench: &Bench) -> std::path::PathBuf {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Año 2024").unwrap();
    for (i, title) in ["código", "nombre", "alta", "activo", "total", "hora"].iter().enumerate() {
        sheet.write_string(0, i as u16, *title).unwrap();
    }
    sheet.write_string(1, 0, "00123").unwrap();
    sheet.write_string(1, 1, "Ñandú, S.A.").unwrap();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    sheet.write_datetime_with_format(1, 2, ExcelDateTime::from_ymd(2024, 2, 29).unwrap(), &date).unwrap();
    sheet.write_boolean(1, 3, true).unwrap();
    sheet.write_formula(1, 4, Formula::new("=2*21").set_result("42")).unwrap();
    let time = Format::new().set_num_format("hh:mm");
    sheet.write_datetime_with_format(1, 5, ExcelDateTime::from_hms(9, 30, 0).unwrap(), &time).unwrap();
    book.add_worksheet().set_name("Vacía").unwrap();
    let other = book.add_worksheet();
    other.set_name("Gastos/x".replace('/', "-")).unwrap();
    other.write_string(0, 0, "importe").unwrap();
    other.write_number(1, 0, 0.1).unwrap();
    let path = bench.path("Libro añejo.xlsx");
    book.save(&path).unwrap();
    path
}

#[test]
fn csv_to_everything() {
    let bench = Bench::new();
    let input =
        bench.put("d.csv", "id,nombre,precio,rango,nota\n007,Ñu,1.50,1-2,=1+1\n010,\"a, \"\"b\"\"\",-3,2024-01-05,\n");

    let rows = cells(&bench.run(&input, "xlsx")[0], 0);
    assert_eq!(rows[1], [s("007"), s("Ñu"), Data::Float(1.5), s("1-2"), s("=1+1")]);
    assert_eq!(rows[2], [s("010"), s("a, \"b\""), Data::Float(-3.0), s("2024-01-05"), Data::Empty]);

    let expected = json!([
        {"id": "007", "nombre": "Ñu", "precio": 1.5, "rango": "1-2", "nota": "=1+1"},
        {"id": "010", "nombre": "a, \"b\"", "precio": -3, "rango": "2024-01-05", "nota": null},
    ]);
    let made = read_json(&bench.run(&input, "json")[0]);
    assert_eq!(made.to_string(), expected.to_string(), "values and key order");
    let yaml = bench.run(&input, "yaml").remove(0);
    assert_eq!(read_json(&bench.run(&yaml, "json")[0]), expected);
    let xml = fs::read_to_string(&bench.run(&input, "xml")[0]).unwrap();
    assert!(xml.contains("<data>\n  <row>\n    <id>007</id>\n    <nombre>Ñu</nombre>"), "{xml}");
    let html = fs::read_to_string(&bench.run(&input, "html")[0]).unwrap();
    assert!(
        html.contains("<meta charset=\"utf-8\">") && html.contains("<td>Ñu</td><td class=\"n\">1.5</td>"),
        "{html}"
    );
    let md = fs::read_to_string(&bench.run(&input, "md")[0]).unwrap();
    assert!(
        md.starts_with("| id | nombre | precio | rango | nota |\n| --- | --- | --- | --- | --- |\n| 007 | Ñu | 1.5 |"),
        "{md}"
    );
}

#[test]
fn formulas_are_never_created() {
    let bench = Bench::new();
    let input = bench.put("f.csv", "a\n=cmd|' /C calc'!A0\n+1+1\n@SUM(A1)\n{=1}\nhttp://x.es\n");
    let out = bench.run(&input, "xlsx").remove(0);
    let mut zip = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let sheet = std::io::read_to_string(zip.by_name("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(!sheet.contains("<f>") && !sheet.contains("<f "), "{sheet}");
    assert!(sheet.contains("frozen") && sheet.contains("<cols>"), "{sheet}");
    assert_eq!(cells(&out, 0)[1], [s("=cmd|' /C calc'!A0")]);
}

#[test]
fn spanish_excel_csv_in_every_encoding() {
    let bench = Bench::new();
    let text = "Código;Descripción;Importe\r\n00012;Año «señal» – 5 €;1234,56\r\n00013;Camión;1.234.567,89\r\n";
    let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let variants: [(&str, Vec<u8>); 6] = [
        ("utf8", text.into()),
        ("bom", [b"\xEF\xBB\xBF", text.as_bytes()].concat()),
        ("1252", encoding_rs::WINDOWS_1252.encode(text).0.into()),
        ("utf16 bom", [&[0xFF, 0xFE], &utf16[..]].concat()),
        ("utf16", utf16),
        ("utf16 be", [vec![0xFE, 0xFF], text.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat()),
    ];
    let expected = json!([
        {"Código": "00012", "Descripción": "Año «señal» – 5 €", "Importe": 1234.56},
        {"Código": "00013", "Descripción": "Camión", "Importe": 1234567.89},
    ]);
    for (name, bytes) in variants {
        let input = bench.put(&format!("{name}.csv"), bytes);
        assert_eq!(read_json(&bench.run(&input, "json")[0]), expected, "{name}");
    }
}

#[test]
fn delimiters() {
    let bench = Bench::new();
    for (name, text) in [("a.csv", "a|b\n1|x,y\n"), ("a.tsv", "a\tb\n1\tx,y\n"), ("s.csv", "sep=;\na;b\n1;x,y\n")] {
        assert_eq!(read_json(&bench.run(&bench.put(name, text), "json")[0]), json!([{"a": 1, "b": "x,y"}]), "{name}");
    }
    let forced = |d: &str| ConvertOptions { csv_delimiter: Some(d.into()), ..Default::default() };
    let input = bench.put("f.csv", "a;b,c\n1;2,3\n");
    let out = bench.run_with(&input, "json", forced(","), &JobCtx::silent()).unwrap();
    assert_eq!(read_json(&out[0]), json!([{"a;b": "1;2", "c": 3}]));
    let bad = bench.run_with(&input, "json", forced("ab"), &JobCtx::silent());
    assert!(matches!(bad, Err(ConvertError::InvalidOption(_))));
    let out = bench.run_with(&workbook(&bench), "csv", forced("\t"), &JobCtx::silent()).unwrap();
    assert!(read_csv(&out[0]).starts_with("código\tnombre\t"));
}

#[test]
fn workbook_to_everything() {
    let bench = Bench::new();
    let input = workbook(&bench);

    let files = bench.run(&input, "csv");
    let names: Vec<_> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["Libro añejo - Año 2024.csv", "Libro añejo - Gastos-x.csv"]);
    let expected = "código,nombre,alta,activo,total,hora\r\n00123,\"Ñandú, S.A.\",2024-02-29,true,42,09:30:00\r\n";
    assert_eq!(read_csv(&files[0]), expected);
    assert_eq!(read_csv(&files[1]), "importe\r\n0.1\r\n");

    let expected = json!({
        "Año 2024": [{"código": "00123", "nombre": "Ñandú, S.A.", "alta": "2024-02-29", "activo": true, "total": 42, "hora": "09:30:00"}],
        "Gastos-x": [{"importe": 0.1}],
    });
    let json = bench.run(&input, "json").remove(0);
    assert_eq!(read_json(&json), expected);
    assert_eq!(read_json(&bench.run(&bench.run(&input, "yaml")[0], "json")[0]), expected);

    // Back from structured data: one sheet per list again.
    let back = bench.run(&json, "xlsx").remove(0);
    let book: Xlsx<_> = open_workbook(&back).unwrap();
    assert_eq!(book.sheet_names(), ["Año 2024", "Gastos-x"]);
    assert_eq!(cells(&back, 1), [[s("importe")], [Data::Float(0.1)]]);
    let xml = bench.run(&input, "xml").remove(0);
    let from_xml = bench.run(&xml, "csv");
    assert_eq!(from_xml.len(), 2);
    assert!(read_csv(&from_xml[0]).contains("00123,\"Ñandú, S.A.\",2024-02-29,true,42,"));

    let html = fs::read_to_string(&bench.run(&input, "html")[0]).unwrap();
    assert!(html.contains("<h2>Año 2024</h2>") && html.contains("<h2>Gastos-x</h2>") && html.contains("2024-02-29"));
    let md = fs::read_to_string(&bench.run(&input, "md")[0]).unwrap();
    assert!(md.contains("## Año 2024\n") && md.contains("| 00123 | Ñandú, S.A. | 2024-02-29 |"), "{md}");
}

fn ods(bench: &Bench) -> std::path::PathBuf {
    let content = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet>
<table:table table:name="Señal"><table:table-row><table:table-cell office:value-type="string"><text:p>día</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>valor</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>hora</text:p></table:table-cell></table:table-row>
<table:table-row><table:table-cell office:value-type="date" office:date-value="2024-02-29"><text:p>29/02/24</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="1.5"><text:p>1,5</text:p></table:table-cell><table:table-cell office:value-type="time" office:time-value="PT26H30M00S"><text:p>26:30</text:p></table:table-cell></table:table-row></table:table>
</office:spreadsheet></office:body></office:document-content>"#;
    let manifest = r#"<?xml version="1.0"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>"#;
    let mime = b"application/vnd.oasis.opendocument.spreadsheet";
    bench.put(
        "h.ods",
        zip_bytes(&[
            ("mimetype", mime),
            ("content.xml", content.as_bytes()),
            ("META-INF/manifest.xml", manifest.as_bytes()),
        ]),
    )
}

/// The smallest BIFF8 workbook: one sheet with text, a number and a date.
fn xls(bench: &Bench) -> std::path::PathBuf {
    fn record(out: &mut Vec<u8>, id: u16, data: &[u8]) {
        out.extend(id.to_le_bytes());
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
    }
    fn unicode(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }
    let bof = |kind: u16| [&0x0600u16.to_le_bytes()[..], &kind.to_le_bytes(), &[0; 12]].concat();
    let build = |sheet_position: u32| {
        let mut out = Vec::new();
        record(&mut out, 0x809, &bof(5));
        record(&mut out, 0x42, &1200u16.to_le_bytes());
        for format in [0u16, 14] {
            record(&mut out, 0xE0, &[&[0, 0][..], &format.to_le_bytes(), &[0; 16]].concat());
        }
        let name = "Año";
        record(&mut out, 0x85, &[&sheet_position.to_le_bytes()[..], &[0, 0, 3, 1], &unicode(name)].concat());
        record(&mut out, 0x0A, &[]);
        let start = out.len() as u32;
        record(&mut out, 0x809, &bof(0x10));
        let place = |row: u16, column: u16, format: u16| [row, column, format].map(u16::to_le_bytes).concat();
        for (column, text) in ["día", "valor"].iter().enumerate() {
            let label = [
                place(0, column as u16, 0),
                (text.chars().count() as u16).to_le_bytes().into(),
                vec![1],
                unicode(text),
            ];
            record(&mut out, 0x204, &label.concat());
        }
        record(&mut out, 0x203, &[place(1, 0, 1), 45351f64.to_le_bytes().into()].concat());
        record(&mut out, 0x203, &[place(1, 1, 0), 1.5f64.to_le_bytes().into()].concat());
        record(&mut out, 0x0A, &[]);
        (out, start)
    };
    let (stream, _) = build(build(0).1);
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    file.create_stream("/Workbook").unwrap().write_all(&stream).unwrap();
    file.flush().unwrap();
    bench.put("viejo.xls", file.into_inner().into_inner())
}

#[test]
fn xls_and_ods_to_everything() {
    let bench = Bench::new();
    for (input, first) in
        [(xls(&bench), "día,valor\r\n2024-02-29,1.5"), (ods(&bench), "día,valor,hora\r\n2024-02-29,1.5,26:30:00")]
    {
        assert_eq!(read_csv(&bench.run(&input, "csv")[0]).trim_end(), first);
        let xlsx = bench.run(&input, "xlsx").remove(0);
        // As a real date in Excel, not as text.
        assert!(matches!(cells(&xlsx, 0)[1][0], Data::DateTime(d) if d.as_f64() == 45351.0));
        assert_eq!(read_csv(&bench.run(&xlsx, "csv")[0]).trim_end(), first);
        let json = read_json(&bench.run(&input, "json")[0]);
        assert_eq!((&json[0]["día"], &json[0]["valor"]), (&json!("2024-02-29"), &json!(1.5)));
        for to in ["yaml", "xml", "html", "md"] {
            let text = fs::read_to_string(&bench.run(&input, to)[0]).unwrap();
            assert!(text.contains("2024-02-29") && text.contains("día"), "{to}: {text}");
        }
    }
}

#[test]
fn structured_formats_keep_their_shape() {
    let bench = Bench::new();
    let value = json!({"z": {"lista": [1, [2, "007"], {"ñ": null}], "texto": "línea\notra: «sí»"}, "a": 1.5, "b": false, "grande": 12345678901u64});
    let input = bench.put("c.json", format!("\u{feff}{value}"));
    let yaml = bench.run(&input, "yaml").remove(0);
    let back = read_json(&bench.run(&yaml, "json")[0]);
    assert_eq!(back.to_string(), value.to_string());

    let xml = bench.run(&input, "xml").remove(0);
    let from_xml = read_json(&bench.run(&xml, "json")[0]);
    assert_eq!(from_xml["root"]["z"]["texto"], "línea\notra: «sí»");
    assert_eq!(from_xml["root"]["a"], "1.5");
    let xml_from_yaml = bench.run(&yaml, "xml").remove(0);
    assert_eq!(fs::read(&xml_from_yaml).unwrap(), fs::read(&xml).unwrap());
    let yaml_from_xml = bench.run(&xml, "yaml").remove(0);
    assert_eq!(read_json(&bench.run(&yaml_from_xml, "json")[0]), from_xml);
}

#[test]
fn structured_to_tables() {
    let bench = Bench::new();
    let json = bench.put("p.json", r#"[{"id":"01","tags":["a","b"]},{"id":"02","dir":{"calle":"Mayor"},"n":2}]"#);
    let expected = "id,tags,dir,n\r\n01,\"[\"\"a\"\",\"\"b\"\"]\",,\r\n02,,\"{\"\"calle\"\":\"\"Mayor\"\"}\",2\r\n";
    assert_eq!(read_csv(&bench.run(&json, "csv")[0]), expected);
    let yaml = bench.run(&json, "yaml").remove(0);
    assert_eq!(read_csv(&bench.run(&yaml, "csv")[0]), expected);
    assert_eq!(cells(&bench.run(&yaml, "xlsx")[0], 0)[2][3], Data::Float(2.0));

    let xml = bench.put(
        "l.xml",
        b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><libros><libro isbn=\"001\"><t>A\xF1o</t><p>9.5</p></libro><libro isbn=\"002\"><t>B</t></libro></libros>",
    );
    assert_eq!(read_csv(&bench.run(&xml, "csv")[0]), "@isbn,t,p\r\n001,Año,9.5\r\n002,B,\r\n");
    assert_eq!(cells(&bench.run(&xml, "xlsx")[0], 0)[1], [s("001"), s("Año"), Data::Float(9.5)]);
}

#[test]
fn bad_input_is_reported() {
    let bench = Bench::new();
    let bomb = format!("a: &a [{}]\n", vec!["x"; 100].join(","))
        + &(1..9)
            .map(|i| {
                format!(
                    "b{i}: &b{i} [{}]\n",
                    vec![if i == 1 { "*a".into() } else { format!("*b{}", i - 1) }; 50].join(",")
                )
            })
            .collect::<String>();
    let cases: [(&str, Vec<u8>); 9] = [
        ("a.json", b"{\"a\": ".to_vec()),
        ("b.json", "[".repeat(100_000).into()),
        ("a.yaml", b"a: [1, 2\nb: }".to_vec()),
        ("bomba.yaml", bomb.into()),
        ("a.xml", b"<a><b></a>".to_vec()),
        ("xxe.xml", b"<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///C:/Windows/win.ini\">]><a>&x;</a>".to_vec()),
        ("a.xlsx", b"no es un libro".to_vec()),
        ("a.xls", b"no es un libro".to_vec()),
        ("a.ods", zip_bytes(&[("mimetype", b"x")])),
    ];
    for (name, data) in cases {
        let to = if name.ends_with("json") { "yaml" } else { "json" };
        let error = bench.fail(&bench.put(name, data), to);
        assert!(matches!(error, ConvertError::InvalidInput(_) | ConvertError::Unsupported(_)), "{name}: {error}");
    }
    let good = fs::read(workbook(&bench)).unwrap();
    bench.fail(&bench.put("cortado.xlsx", &good[..good.len() / 2]), "csv");
}

#[test]
fn a_few_cells_far_apart_do_not_exhaust_memory() {
    let bench = Bench::new();
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.write_number(0, 0, 1).unwrap();
    sheet.write_number(1_048_575, 16_383, 1).unwrap();
    let path = bench.path("lejos.xlsx");
    book.save(&path).unwrap();
    assert!(matches!(bench.fail(&path, "csv"), ConvertError::InvalidInput(_)));
}

#[test]
fn excel_limits() {
    let bench = Bench::new();
    let long = bench.put("l.csv", format!("a,b\n1,{}\n", "ñ".repeat(32_768)));
    assert!(matches!(bench.fail(&long, "xlsx"), ConvertError::Unsupported(m) if m.starts_with("B2")));
    let fits = bench.put("m.csv", format!("a,b\n1,{}\n", "ñ".repeat(32_767)));
    bench.run(&fits, "xlsx");
    let wide = bench.put("w.csv", ",".repeat(16_384));
    assert!(matches!(bench.fail(&wide, "xlsx"), ConvertError::Unsupported(_)));
}

#[test]
fn empty_files() {
    let bench = Bench::new();
    let csv = bench.put("v.csv", "");
    for to in ["xlsx", "json", "yaml", "xml", "html", "md"] {
        assert_eq!(bench.run(&csv, to).len(), 1, "{to}");
    }
    let json = bench.put("v.json", "[]");
    for to in ["xlsx", "csv", "yaml", "xml"] {
        assert_eq!(bench.run(&json, to).len(), 1, "{to}");
    }
    let path = bench.path("nada.xlsx");
    let mut book = Workbook::new();
    book.add_worksheet();
    book.save(&path).unwrap();
    assert_eq!(bench.run(&path, "csv").len(), 1);
}

#[test]
fn encrypted_workbook_asks_for_a_password() {
    let bench = Bench::new();
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for name in ["/EncryptionInfo", "/EncryptedPackage"] {
        file.create_stream(name).unwrap().write_all(&[0; 5000]).unwrap();
    }
    file.flush().unwrap();
    let path = bench.put("p.xlsx", file.into_inner().into_inner());
    let error = bench.fail(&path, "csv");
    assert!(matches!(error, ConvertError::Password), "{error}");
}

#[test]
fn cancelling_leaves_nothing() {
    let bench = Bench::new();
    let input = bench.put("g.csv", (0..200_000).map(|i| format!("{i},texto {i},x\n")).collect::<String>());
    for to in ["xlsx", "json", "xml", "yaml", "html"] {
        for limit in [0.0, 0.3, 0.5] {
            let flag = Arc::new(AtomicBool::new(false));
            let trigger = flag.clone();
            let ctx = JobCtx::new(flag, move |f, _| {
                if f >= limit {
                    trigger.store(true, Ordering::Relaxed);
                }
            });
            let result = bench.run_with(&input, to, ConvertOptions::default(), &ctx);
            assert!(matches!(result, Err(ConvertError::Cancelled)), "{to} at {limit}: {result:?}");
            assert_eq!(bench.count(), 0);
        }
    }
}

#[test]
fn every_route_is_declared_once_and_never_to_itself() {
    let routes: Vec<_> = byfiles_data::engines().iter().flat_map(|e| e.routes()).collect();
    let mut pairs: Vec<_> = routes.iter().map(|r| (r.from, r.to)).collect();
    assert!(pairs.iter().all(|(a, b)| a != b));
    let total = pairs.len();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs.len(), total);
}
