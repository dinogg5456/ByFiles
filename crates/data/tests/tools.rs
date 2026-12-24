use byfiles_core::{
    ChangeKind, CompareOptions, CompareReport, ConvertError, DateStyle, FieldKind, JobCtx, MergeMode, SplitBy,
    TextStyle,
};
use byfiles_data::tools::*;
use calamine::{Data, Reader, Xlsx, open_workbook};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tempfile::TempDir;

struct Bench(TempDir);

impl Bench {
    fn new() -> Self {
        Self(tempfile::Builder::new().prefix("Año nuevo ").tempdir().unwrap())
    }

    fn put(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }

    fn book(&self, name: &str, sheets: &[(&str, &[&[V]])]) -> PathBuf {
        let mut book = Workbook::new();
        for (name, rows) in sheets {
            let page = book.add_worksheet();
            page.set_name(*name).unwrap();
            for (r, row) in rows.iter().enumerate() {
                row.iter().enumerate().for_each(|(c, v)| v.write(page, r as u32, c as u16));
            }
        }
        let path = self.0.path().join(name);
        book.save(&path).unwrap();
        path
    }

    fn out(&self) -> PathBuf {
        self.0.path().join("salida ñ")
    }

    fn files(&self) -> Vec<String> {
        let Ok(dir) = fs::read_dir(self.out()) else { return Vec::new() };
        let mut names: Vec<String> = dir.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

#[derive(Clone, Copy)]
enum V {
    S(&'static str),
    N(f64),
    F(f64, &'static str),
    D(u16, u8, u8, &'static str),
    B(bool),
    E,
}
use V::*;

impl V {
    fn write(&self, page: &mut Worksheet, r: u32, c: u16) {
        let format = |code: &str| Format::new().set_num_format(code);
        match *self {
            S(text) => page.write_string(r, c, text),
            N(n) => page.write_number(r, c, n),
            F(n, code) => page.write_number_with_format(r, c, n, &format(code)),
            D(y, m, d, code) => {
                page.write_datetime_with_format(r, c, ExcelDateTime::from_ymd(y, m, d).unwrap(), &format(code))
            }
            B(b) => page.write_boolean(r, c, b),
            E => return,
        }
        .unwrap();
    }
}

fn quiet() -> JobCtx {
    JobCtx::silent()
}

fn sheet_names(path: &Path) -> Vec<String> {
    open_workbook::<Xlsx<_>, _>(path).unwrap().sheet_names()
}

fn cells(path: &Path, sheet: usize) -> Vec<Vec<Data>> {
    let mut book: Xlsx<_> = open_workbook(path).unwrap();
    book.worksheet_range_at(sheet).unwrap().unwrap().rows().map(<[Data]>::to_vec).collect()
}

fn texts(path: &Path, sheet: usize) -> Vec<Vec<String>> {
    cells(path, sheet).iter().map(|r| r.iter().map(ToString::to_string).collect()).collect()
}

fn formats(path: &Path, sheet: &str, row: u32, column: u32) -> String {
    let mut book: Xlsx<_> = open_workbook(path).unwrap();
    let styles = book.worksheet_style(sheet).unwrap();
    styles.get((row, column)).and_then(|s| s.number_format.clone()).map(|f| f.format_code).unwrap_or_default()
}

fn fill(path: &Path, sheet: &str, row: u32, column: u32) -> Option<u32> {
    let mut book: Xlsx<_> = open_workbook(path).unwrap();
    let styles = book.worksheet_style(sheet).unwrap();
    let color = styles.get((row, column))?.fill.as_ref()?.get_color()?;
    Some(color.to_argb() & 0xFF_FFFF)
}

const GREEN: Option<u32> = Some(0xC6EFCE);
const RED: Option<u32> = Some(0xFFC7CE);
const AMBER: Option<u32> = Some(0xFFEB9C);

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    std::io::read_to_string(zip.by_name(name).unwrap()).unwrap()
}

fn stack(bench: &Bench, inputs: &[PathBuf], source: bool) -> PathBuf {
    merge(inputs, MergeMode::Stack, source, &bench.out(), &quiet()).unwrap().remove(0)
}

fn check(before: &Path, after: &Path, key: Option<&str>) -> CompareReport {
    let options = CompareOptions { key: key.map(Into::into), ..Default::default() };
    compare(before, after, &options, &quiet()).unwrap()
}

fn counts(r: &CompareReport) -> (u32, u32, u32) {
    (r.added_rows, r.removed_rows, r.changed_cells)
}

fn invalid<T: std::fmt::Debug>(result: byfiles_core::Result<T>) {
    assert!(matches!(result, Err(ConvertError::InvalidOption(_))), "{result:?}");
}

#[test]
fn stack_matches_columns_and_keeps_types() {
    let b = Bench::new();
    let one = b.book(
        "enero.xlsx",
        &[
            (
                "Ventas",
                &[
                    &[S("Código"), S("Fecha"), S("Importe"), S("Pagado"), S("CP"), S("IVA")],
                    &[
                        S("007"),
                        D(2026, 1, 31, "dd/mm/yyyy"),
                        F(1234.5, "#,##0.00 \"€\""),
                        B(true),
                        F(812.0, "00000"),
                        F(0.21, "0%"),
                    ],
                    &[E, E],
                    &[S("=1+1"), E, N(3.0), B(false)],
                    &[S("Código"), S("Fecha"), S("Importe"), S("Pagado"), S("CP"), S("IVA")],
                    &[S("009"), E, N(4.0)],
                ],
            ),
            ("Vacía", &[]),
            ("Más", &[&[S("importe "), S("Nota")], &[N(5.0), S("ñ")]]),
        ],
    );
    let two = b.put(
        "febrero.csv",
        "CODIGO;Fecha;importe;Nota\r\n00012;2026-02-28;1.234,50;x\r\n;;;\r\n1234567890123456789;;7,00;\r\n",
    );
    let out = stack(&b, &[one, two], true);
    assert_eq!(out.file_name().unwrap(), "enero + 1.xlsx");
    let rows = cells(&out, 0);
    assert_eq!(texts(&out, 0)[0], ["Archivo", "Código", "Fecha", "Importe", "Pagado", "CP", "IVA", "Nota"]);
    assert_eq!(rows.len(), 7, "{rows:?}");
    assert_eq!(rows[1][0], Data::String("enero.xlsx".into()));
    assert_eq!(rows[1][1], Data::String("007".into()));
    assert!(matches!(&rows[1][2], Data::DateTime(d) if d.to_ymd_hms_milli().0 == 2026));
    assert_eq!((&rows[1][3], &rows[1][4]), (&Data::Float(1234.5), &Data::Bool(true)));
    assert_eq!(rows[2][1], Data::String("=1+1".into()));
    assert_eq!((&rows[4][3], &rows[4][7]), (&Data::Float(5.0), &Data::String("ñ".into())));
    assert_eq!(rows[5][1], Data::String("00012".into()));
    assert_eq!((&rows[5][3], &rows[5][7]), (&Data::Float(1234.5), &Data::String("x".into())));
    assert!(matches!(&rows[5][2], Data::DateTime(_)));
    assert_eq!(rows[6][1], Data::String("1234567890123456789".into()));

    let sheet = "enero + 1";
    assert_eq!(formats(&out, sheet, 1, 2), "dd/mm/yyyy");
    assert_eq!(formats(&out, sheet, 1, 3), "#,##0.00 \"€\"");
    assert_eq!(formats(&out, sheet, 1, 5), "00000");
    assert_eq!(formats(&out, sheet, 1, 6), "0%");
    assert_eq!(formats(&out, sheet, 5, 3), "0.00");
    let xml = part(&out, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<autoFilter ref=\"A1:H7\"") && xml.contains("state=\"frozen\"") && !xml.contains("<f>"));
}

#[test]
fn stack_handles_repeated_and_taken_names() {
    let b = Bench::new();
    let one = b.put("a/datos.csv", "Archivo,Total,total,\n1,2,3,4\n");
    let two = b.put("b/datos.csv", "TOTAL,Total,archivo\n20,30,10\n");
    let out = stack(&b, &[one, two], true);
    assert_eq!(
        texts(&out, 0),
        [
            ["Archivo (2)", "Archivo", "Total", "total (2)", "Columna D"],
            ["a\\datos.csv", "1", "2", "3", "4"],
            ["b\\datos.csv", "10", "20", "30", ""],
        ]
    );
}

#[test]
fn stack_goes_on_in_another_sheet() {
    let b = Bench::new();
    let mut text = String::from("n\n");
    (0..600_000).for_each(|i| writeln!(text, "{i}").unwrap());
    let input = b.put("n.csv", text);
    let out = stack(&b, &[input.clone(), input], false);
    assert_eq!(sheet_names(&out), ["n + 1", "n + 1 (2)"]);
    assert_eq!((cells(&out, 0).len(), cells(&out, 1).len()), (1_048_576, 1_200_002 - 1_048_576));
    assert_eq!(texts(&out, 1)[0], ["n"]);
}

#[test]
fn tabs_have_valid_unique_names() {
    let b = Bench::new();
    let rows: &[&[V]] = &[&[S("a")], &[N(1.0)]];
    let long = "Ventas de la sucursal del centro 2026";
    let one = b.book(&format!("{long}.xlsx"), &[("Hoja1", rows), ("Hoja2", rows), ("Vacía", &[])]);
    let two = b.book("[x].xlsx", &[("Hoja1", rows)]);
    let three = b.put("otra/_x_.csv", "a\n1\n");
    let out = merge(&[one, two, three], MergeMode::Tabs, true, &b.out(), &quiet()).unwrap();
    let names = ["Ventas de la sucursal d - Hoja1", "Ventas de la sucursal d - Hoja2", "_x_", "_x_ (2)"];
    assert_eq!(sheet_names(&out[0]), names);
    assert_eq!(texts(&out[0], 3), [["a"], ["1"]]);
}

#[test]
fn split_by_sheets_and_rows() {
    let b = Bench::new();
    let input = b.book(
        "libro.xlsx",
        &[("Uno", &[&[S("a")], &[F(0.5, "0%")]]), ("Dos", &[&[S("b")], &[N(1.0)], &[E], &[N(2.0)], &[N(3.0)]])],
    );
    let out = split(&input, &SplitBy::Sheets, &b.out(), &quiet()).unwrap();
    assert_eq!(b.files(), ["libro - Dos.xlsx", "libro - Uno.xlsx"]);
    assert_eq!((sheet_names(&out[0]), formats(&out[0], "Uno", 1, 0)), (vec!["Uno".to_string()], "0%".into()));

    let by = |count, sheet: &str| SplitBy::Rows { count, sheet: Some(sheet.into()) };
    let out = split(&input, &by(2, "dos"), &b.out(), &quiet()).unwrap();
    assert_eq!(out[1].file_name().unwrap(), "libro-02.xlsx");
    assert_eq!(
        (texts(&out[0], 0), texts(&out[1], 0)),
        (vec![vec!["b".to_string()], vec!["1".into()], vec!["2".into()]], vec![vec!["b".into()], vec!["3".into()]])
    );
    let before = b.files();
    invalid(split(&input, &by(0, "Dos"), &b.out(), &quiet()));
    invalid(split(&input, &by(1, "Tres"), &b.out(), &quiet()));
    assert_eq!(b.files(), before);
}

#[test]
fn split_by_column() {
    let b = Bench::new();
    let input = b.put("ventas.csv", "Ciudad;Importe\nMadrid;1,50\nA/B;2,00\n;3,00\nmadrid ;4,00\n");
    let by = |column: &str| SplitBy::Column { column: column.into(), sheet: None };
    let out = split(&input, &by("CIUDAD"), &b.out(), &quiet()).unwrap();
    assert_eq!(b.files(), ["ventas - (vacío).csv", "ventas - A_B.csv", "ventas - Madrid.csv"]);
    assert_eq!(fs::read_to_string(&out[0]).unwrap(), "\u{feff}Ciudad;Importe\r\nMadrid;1,50\r\nmadrid ;4,00\r\n");

    let head: &[V] = &[S("Fecha"), S("n")];
    let day = |n| [D(2026, 3, 1, "dd/mm/yyyy"), N(n)];
    let book = b.book("días.xlsx", &[("H", &[head, &day(1.0), &day(2.0), &[D(2026, 3, 2, "dd/mm/yyyy")]])]);
    let out = split(&book, &by("Fecha"), &b.out(), &quiet()).unwrap();
    assert_eq!(out[0].file_name().unwrap(), "días - 2026-03-01.xlsx");
    assert_eq!((out.len(), cells(&out[0], 0).len()), (2, 3));

    let before = b.files();
    invalid(split(&input, &by("Nada"), &b.out(), &quiet()));
    let many = b.put("m.csv", (0..1002).map(|i| format!("v{i}\n")).collect::<String>());
    invalid(split(&many, &by("v0"), &b.out(), &quiet()));
    invalid(split(&many, &SplitBy::Rows { count: 1, sheet: None }, &b.out(), &quiet()));
    assert_eq!(b.files(), before);
}

#[test]
fn compare_without_key_aligns_rows() {
    let b = Bench::new();
    let line = |i: usize, price: usize| format!("Cliente {i},Calle {},{price},España\n", i * 7);
    let head = "Nombre,Calle,Precio,País\n";
    let old: String = (0..200).map(|i| line(i, i % 13)).collect();
    let mut new: Vec<String> = (0..200).map(|i| line(i, i % 13)).collect();
    new[50] = line(50, 999);
    new.remove(120);
    new.insert(10, line(500, 1));
    let (one, two) = (b.put("a.csv", format!("{head}{old}")), b.put("b.csv", format!("{head}{}", new.concat())));
    let r = check(&one, &two, None);
    assert_eq!(counts(&r), (1, 1, 1), "{r:?}");
    let seen: Vec<_> = r.changes.iter().map(|c| (c.kind, c.row, c.column.as_deref(), c.before.as_str())).collect();
    assert_eq!(seen[0], (ChangeKind::Added, 12, None, ""));
    assert_eq!(seen[1], (ChangeKind::Changed, 53, Some("Precio"), "11"));
    assert_eq!(seen[2], (ChangeKind::Removed, 122, None, "Cliente 120 · Calle 840 · 3 · España"));
    assert_eq!(r.changes[1].after, "999");

    // Every price changed and a row was added: still the same rows.
    let raised: String = (0..200).map(|i| line(i, 1000 + i)).collect();
    let three = b.put("c.csv", format!("{head}{}{raised}", line(700, 5)));
    assert_eq!(counts(&check(&one, &three, None)), (1, 0, 200));
    // Another order is not a difference.
    let sorted: String = (0..200).rev().map(|i| line(i, i % 13)).collect();
    assert_eq!(counts(&check(&one, &b.put("d.csv", format!("{head}{sorted}")), None)), (0, 0, 0));
}

#[test]
fn compare_two_columns_with_an_inserted_row() {
    let b = Bench::new();
    let rows = |from: usize, extra: usize| (from..900).map(|i| format!("n{i},{}\n", i % 5 + extra)).collect::<String>();
    let old = b.put("a.csv", format!("nombre,unidades\n{}", rows(1, 0)));
    let new = b.put("b.csv", format!("nombre,unidades\n{}", rows(0, 50)));
    assert_eq!(counts(&check(&old, &new, None)), (1, 0, 899));
}

#[test]
fn compare_by_key() {
    let b = Bench::new();
    let old = b.put("a.csv", "Factura,Total\nF1,10\nF2,20\nF2,21\nF3,30\n,5\n");
    let new = b.put("b.csv", "total,factura\n30,F3\n21,F2\n20,F2\n11, F1\n5,\n9,F9\n");
    let r = check(&old, &new, Some("factura"));
    // F2 is repeated and pairs in order, so its two totals differ.
    assert_eq!(counts(&r), (1, 0, 4), "{r:?}");
    assert!(r.changes.iter().any(|c| c.kind == ChangeKind::Added && c.after == "9 · F9" && c.row == 7));
    invalid(compare(&old, &new, &CompareOptions { key: Some("x".into()), ..Default::default() }, &quiet()));
}

#[test]
fn compare_ignores_what_is_the_same() {
    let b = Bench::new();
    let old = b.book(
        "a.xlsx",
        &[(
            "H",
            &[
                &[S("n"), S("t"), S("d"), S("b")],
                &[N(0.1 + 0.2), S("Hola  Ana"), D(2026, 1, 2, "d/m/yy"), B(true)],
                &[N(1.0)],
            ],
        )],
    );
    let new = b.put("b.csv", "N,T,D,B\n0.3,hola ana ,2026-01-02,VERDADERO\n1,,,\n");
    let run = |ignore_case, ignore_spaces| {
        let options = CompareOptions { key: Some("n".into()), ignore_case, ignore_spaces };
        counts(&compare(&old, &new, &options, &quiet()).unwrap())
    };
    assert_eq!((run(true, true), run(true, false), run(false, true)), ((0, 0, 0), (0, 0, 1), (0, 0, 1)));
    // Thirteen digits are a code, not noise.
    let codes = [b.put("c.csv", "ean,x\n8412345678901,1\n"), b.put("d.csv", "ean,x\n8412345678902,1\n")];
    assert_eq!(counts(&check(&codes[0], &codes[1], None)), (0, 0, 1));
}

#[test]
fn compare_reports_sheets_columns_and_rows_as_excel() {
    let b = Bench::new();
    let old =
        b.book("a.xlsx", &[("Uno", &[&[E], &[E, S("k"), S("viejo")], &[E, S("a"), N(1.0)]]), ("Se va", &[&[S("x")]])]);
    let new =
        b.book("b.xlsx", &[("UNO ", &[&[E], &[E, S("K"), S("nuevo")], &[E, S("b"), N(1.0)]]), ("Llega", &[&[S("x")]])]);
    let r = check(&old, &new, None);
    assert_eq!(
        (r.only_before.clone(), r.only_after.clone()),
        (vec!["Se va".into(), "UNO : viejo".into()], vec!["Llega".into(), "UNO : nuevo".to_string()])
    );
    assert_eq!(r.changes.iter().map(|c| c.row).collect::<Vec<_>>(), [3, 3]);
    // Blank lines and line breaks inside a value count as in Excel.
    let one = b.put("c.csv", "k,v\r\n\r\n\"a\r\nb\",1\r\n\r\n\r\nc,2\r\n");
    let two = b.put("d.csv", "k,v\n\"a\r\nb\",1\n\nc,3\n");
    let r = check(&one, &two, Some("k"));
    assert_eq!((counts(&r), r.changes[0].row), ((0, 0, 1), 4));
    assert_eq!(check(&one, &b.put("e.csv", "k,v\n"), None).changes.iter().map(|c| c.row).collect::<Vec<_>>(), [3, 6]);
}

#[test]
fn comparison_is_a_coloured_workbook() {
    let b = Bench::new();
    let old = b.put("enero.csv", "id,nombre,precio,baja\n1,Ana,10,x\n2,Luis,20,x\n3,Eva,30,x\n");
    let new = b.put("febrero.csv", "id,nombre,precio,alta\n1,Ana,15,y\n3,Eva,30,y\n4,=cmd,40,y\n");
    let options = CompareOptions { key: Some("id".into()), ..Default::default() };
    let out = write_comparison(&old, &new, &options, &b.out(), &quiet()).unwrap().remove(0);
    assert_eq!(out.file_name().unwrap(), "enero vs febrero.xlsx");
    assert_eq!(sheet_names(&out), ["Resumen", "febrero"]);
    let sheet = "febrero";
    let rows = texts(&out, 1);
    assert_eq!(rows[0], ["Estado", "Fila", "Antes", "id", "nombre", "precio", "alta", "baja"]);
    assert_eq!(rows[1], ["Cambiada", "2", "precio: 10", "1", "Ana", "15", "y", "x"]);
    assert_eq!(rows[2], ["Eliminada", "3", "", "2", "Luis", "20", "", "x"]);
    assert_eq!(rows[3][0], "");
    assert_eq!(rows[4], ["Añadida", "4", "", "4", "=cmd", "40", "y", ""]);
    let at = |r, c| fill(&out, sheet, r, c);
    assert_eq!((at(1, 5), at(1, 4), at(2, 4), at(4, 4), at(3, 5)), (AMBER, None, RED, GREEN, None));
    assert_eq!((at(0, 6), at(0, 7)), (GREEN, RED));
    assert!(part(&out, "xl/comments1.xml").contains("Antes: 10"));
    let summary = texts(&out, 0).concat().join("|");
    for text in ["enero.csv", "Filas añadidas", "febrero|1|1|1|1", "febrero: baja", "febrero: alta", "Columna id"] {
        assert!(summary.contains(text), "{text}: {summary}");
    }
    let same = write_comparison(&old, &old, &options, &b.out(), &quiet()).unwrap().remove(0);
    assert!(texts(&same, 0).concat().contains(&"No hay diferencias.".to_string()));
}

/// 100 000 rows by 20 columns, the size an office can really bring.
fn large(b: &Bench, name: &str, rows: impl Iterator<Item = usize>, edit: impl Fn(usize) -> usize) -> PathBuf {
    let mut text = String::from("id");
    (1..20).for_each(|c| write!(text, ",col{c}").unwrap());
    for i in rows {
        write!(text, "\nF{i},{}.25,Cliente {},Madrid,{}", i * 3, i % 5000, edit(i)).unwrap();
        (5..20).for_each(|c| write!(text, ",{}", (i * c) % 97).unwrap());
    }
    b.put(name, text)
}

#[test]
fn large_tables_compare_in_seconds() {
    let b = Bench::new();
    let old = large(&b, "a.csv", 0..100_000, |i| i % 10);
    let new = large(&b, "b.csv", (0..100_000).filter(|i| i % 1000 != 5).chain(200_000..200_100), |i| {
        if i % 100 == 7 { 50 } else { i % 10 }
    });
    let all = large(&b, "c.csv", 1..100_000, |i| i % 10 + 100);
    let timed = |old: &Path, new: &Path, key: Option<&str>| {
        let start = Instant::now();
        let report = check(old, new, key);
        println!("{key:?}: {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
        assert!(report.changes.len() <= 500);
        counts(&report)
    };
    assert_eq!(timed(&old, &new, None), (100, 100, 1000));
    assert_eq!(timed(&old, &all, None), (0, 1, 99_999));

    // Few values in common, repeated everywhere.
    let small = large(&b, "d.csv", 0..20_000, |i| i % 10);
    let other = large(&b, "e.csv", 300_000..320_000, |i| i % 10 + 100);
    let (added, removed, _) = timed(&small, &other, None);
    assert_eq!(added, removed);
    let raised = large(&b, "f.csv", 1..20_000, |i| i % 10 + 100);
    assert_eq!(timed(&small, &raised, Some("id")), (0, 1, 19_999));
    let start = Instant::now();
    let out = write_comparison(&small, &raised, &CompareOptions::default(), &b.out(), &quiet()).unwrap();
    println!("workbook: {:?}", start.elapsed());
    assert_eq!(cells(&out[0], 1).len(), 20_001);
}

#[test]
fn info_and_text() {
    let b = Bench::new();
    let head: &[V] = &[S("Nombre"), S("Fecha"), S("Total"), S("IVA"), S("CP"), E, S("Nombre")];
    let row: &[V] = &[
        S("Ana"),
        D(2026, 12, 31, "dd/mm/yyyy"),
        F(1234.5, "#,##0.00 \"€\""),
        F(0.21, "0%"),
        F(812.0, "00000"),
        N(0.1 + 0.2),
        N(3.0),
    ];
    let book = b.book("libro.xlsx", &[("Uno", &[head, row, &[E], row, row, row, row, row]), ("Dos", &[&[S("x")]])]);
    let info = sheet_info(&book, &quiet()).unwrap();
    assert_eq!((info.len(), info[0].rows, info[0].sample.len(), info[1].rows), (2, 6, 5, 0));
    assert_eq!(info[0].columns, ["Nombre", "Fecha", "Total", "IVA", "CP", "Columna F", "Nombre (2)"]);
    assert_eq!(info[0].sample[0], ["Ana", "2026-12-31", "1234.50", "21%", "00812", "0.3", "3"]);

    let read = |date, decimal_comma| read_text(&book, None, TextStyle { date, decimal_comma }, &quiet()).unwrap();
    let table = read(DateStyle::Long, true);
    assert_eq!(
        (table.rows.len(), &table.rows[0][1..3]),
        (6, &["31 de diciembre de 2026".to_string(), "1234,50".into()][..])
    );
    assert_eq!(read(DateStyle::Long, false).rows[0][1], "December 31, 2026");
    assert_eq!(read(DateStyle::Iso, false).rows[0][1], "2026-12-31");
    assert_eq!(read(DateStyle::Mdy, false).rows[0][1], "12/31/2026");
    assert_eq!(read_text(&book, Some("dos"), TextStyle::default(), &quiet()).unwrap().columns, ["x"]);
    invalid(read_text(&book, Some("tres"), TextStyle::default(), &quiet()));

    let csv = b.put("c.csv", "a;b;c\n1,50;2026-01-05;007\n;;\n2;x;8\n");
    let style = TextStyle { date: DateStyle::Long, decimal_comma: true };
    let table = read_text(&csv, None, style, &quiet()).unwrap();
    assert_eq!(table.rows, [["1,50", "5 de enero de 2026", "007"], ["2", "x", "8"]]);
    let blank = b.put("nada.csv", "");
    assert_eq!(read_text(&blank, None, style, &quiet()).unwrap(), TextTable::default());
    assert_eq!(sheet_info(&blank, &quiet()).unwrap()[0].columns.len(), 0);
}

#[test]
fn extracted_data_is_typed() {
    let b = Bench::new();
    let columns = [("Nº", FieldKind::Text), ("Total", FieldKind::Number), ("Fecha", FieldKind::Date)];
    let columns = columns.map(|(n, k)| (n.to_string(), k));
    let rows = [["0012", "1234.5", "2026-12-31"], ["=A1", "7", "ayer"], ["", "doce", "2026-02-30"]]
        .map(|r| r.map(String::from).to_vec());
    let out = write_table("Facturas: 2026", &columns, &rows, &b.out(), &quiet()).unwrap().remove(0);
    assert_eq!(out.file_name().unwrap(), "Facturas_ 2026.xlsx");
    let cells = cells(&out, 0);
    assert_eq!((&cells[1][0], &cells[1][1]), (&Data::String("0012".into()), &Data::Float(1234.5)));
    assert!(matches!(cells[1][2], Data::DateTime(_)));
    assert_eq!((&cells[2][0], &cells[2][2]), (&Data::String("=A1".into()), &Data::String("ayer".into())));
    assert_eq!((&cells[3][1], &cells[3][2]), (&Data::String("doce".into()), &Data::String("2026-02-30".into())));
    assert_eq!(formats(&out, "Facturas_ 2026", 2, 1), "#,##0.00");
}

#[test]
fn failures_leave_nothing() {
    let b = Bench::new();
    let good = b.put("a.csv", "a,b\n1,2\n");
    let bad = b.put("b.xlsx", "esto no es un libro");
    let result = merge(&[good.clone(), bad], MergeMode::Stack, false, &b.out(), &quiet());
    assert!(matches!(result, Err(ConvertError::InvalidInput(_))), "{result:?}");
    let other = b.put("c.txt", "a");
    assert!(matches!(sheet_info(&other, &quiet()), Err(ConvertError::Unsupported(_))));
    invalid(merge(&[], MergeMode::Stack, false, &b.out(), &quiet()));
    let long = b.put("largo.csv", format!("a,b\n1,{}\n", "x".repeat(40_000)));
    assert!(merge(&[long], MergeMode::Tabs, false, &b.out(), &quiet()).is_err());

    // Cancelled as soon as it starts to write.
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let ctx = JobCtx::new(cancelled, move |_, stage| flag.store(stage == "writing", Ordering::Relaxed));
    let by = SplitBy::Column { column: "a".into(), sheet: None };
    assert!(matches!(split(&good, &by, &b.out(), &ctx), Err(ConvertError::Cancelled)));
    assert_eq!(b.files(), [""; 0]);

    // Never over an existing file.
    for name in ["a.xlsx", "a (2).xlsx"] {
        let out = merge(std::slice::from_ref(&good), MergeMode::Stack, false, &b.out(), &quiet()).unwrap();
        assert_eq!(out[0].file_name().unwrap(), name);
    }
}
