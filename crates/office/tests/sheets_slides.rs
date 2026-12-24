mod common;
use byfiles_core::JobCtx;
use byfiles_office::*;
use common::*;
use std::path::{Path, PathBuf};

const BOOK: &str = "vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const SHEET: &str = "vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const STRINGS: &str = "vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";

fn book(path: &Path, strings: &str, sheet: &str, more: &[(&str, &str, String)]) -> PathBuf {
    let mut parts = vec![
        (
            "xl/workbook.xml",
            BOOK,
            format!(
                "<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><sheets><sheet name=\"viejo\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "",
            rels(&[("rId1", "worksheet", "worksheets/sheet1.xml"), ("rId2", "sharedStrings", "sharedStrings.xml")]),
        ),
        ("xl/worksheets/sheet1.xml", SHEET, format!("<worksheet xmlns=\"{S}\" xmlns:r=\"{R}\">{sheet}</worksheet>")),
        (
            "xl/sharedStrings.xml",
            STRINGS,
            format!(
                "<sst xmlns=\"{S}\" count=\"9\" uniqueCount=\"{}\">{strings}</sst>",
                strings.matches("<si>").count()
            ),
        ),
    ];
    parts.extend(more.iter().cloned());
    office(path, &parts);
    path.into()
}

#[test]
fn shared_strings_count_by_cell() {
    let d = dir();
    let f = book(
        &d.path().join("a.xlsx"),
        "<si><t>viejo 2025</t></si><si><r><rPr><b/></rPr><t>vie</t></r><r><t xml:space=\"preserve\">jo </t></r><rPh sb=\"0\" eb=\"1\"><t>viejo</t></rPh></si><si><t>viejo sin usar</t></si><si><t>a_x000D_\nb_x0041_</t></si>",
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c t=\"s\"><v>0</v></c><c t=\"s\"><v>1</v></c><c><v>2025</v></c></row>\
         <row><c t=\"inlineStr\"><is><t>viejo</t></is></c><c t=\"str\"><f>\"viejo\"&amp;A1</f><v>viejo</v></c><c t=\"s\"><v>3</v></c></row></sheetData>",
        &[],
    );
    let r = [rule("viejo", "nuevo"), rule("2025", "2026"), rule("a\nba", "z _x0041_\nw")];
    assert_eq!(count(&f, &r).count, 7);
    let out = replace(&f, &r);
    let s = part(&out, "xl/sharedStrings.xml");
    assert!(s.contains(">nuevo 2026</t></si>"), "{s}");
    assert!(s.contains("<rPr><b/></rPr><t xml:space=\"preserve\">nuevo</t>") && !s.contains("rPh"), "{s}");
    assert!(s.contains("viejo sin usar") && s.contains(">z _x005F_x0041_\nw<"), "{s}");
    let sheet = part(&out, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<v>2025</v>") && sheet.contains("<f>\"viejo\"&amp;A1</f><v>viejo</v>"));
    assert!(sheet.contains(">nuevo</t></is>"));
    let wb = part(&out, "xl/workbook.xml");
    assert!(wb.contains("</sheets><calcPr fullCalcOnLoad=\"1\"/>") && wb.contains("name=\"viejo\""));
}

#[test]
fn headers_and_footers_of_the_page() {
    let d = dir();
    let long = "x".repeat(250);
    let f = book(
        &d.path().join("a.xlsx"),
        "",
        &format!(
            "<sheetData/><headerFooter><oddHeader>&amp;L&amp;\"Arial,Bold\"&amp;12Año A&amp;&amp;B &amp;P&amp;K010203viejo</oddHeader><oddFooter>&amp;Cviejo{long}</oddFooter></headerFooter>"
        ),
        &[],
    );
    let out = replace(&f, &[rule("Año", "2026"), rule("a&b", "R&D"), rule("arial", "no"), rule("viejo", "nuevos")]);
    let s = part(&out, "xl/worksheets/sheet1.xml");
    assert!(s.contains("&amp;\"Arial,Bold\"&amp;12 2026 R&amp;&amp;D &amp;P&amp;K010203nuevos<"), "{s}");
    assert!(s.contains("&amp;Cviejox"), "a longer footer would be damage");
}

fn with_table(d: &Path, name: &str, formula: &str) -> PathBuf {
    book(
        &d.join(name),
        "<si><t>Precio</t></si><si><t>Cantidad</t></si><si><t>Total Precio</t></si>",
        &format!(
            "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row><row r=\"2\"><c r=\"A2\" t=\"s\"><v>0</v></c><c r=\"B2\"><v>1</v></c></row><row r=\"3\"><c r=\"A3\" t=\"s\"><v>2</v></c></row><row r=\"5\"><c r=\"A5\"><f>{formula}</f><v>1</v></c></row></sheetData><tableParts count=\"1\"><tablePart r:id=\"rId1\"/></tableParts>"
        ),
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", "", rels(&[("rId1", "table", "../tables/table1.xml")])),
            (
                "xl/tables/table1.xml",
                "vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
                format!(
                    "<table xmlns=\"{S}\" id=\"1\" name=\"T\" displayName=\"T\" ref=\"A1:B3\" totalsRowCount=\"1\"><autoFilter ref=\"A1:B2\"/><tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Precio\" totalsRowLabel=\"Total Precio\"/><tableColumn id=\"2\" name=\"Cantidad\"/></tableColumns></table>"
                ),
            ),
        ],
    )
}

#[test]
fn table_headers_stay_in_step() {
    let d = dir();
    let f = with_table(d.path(), "a.xlsx", "SUM(T[Cantidad])");
    let r = [rule("precio", "Coste\n\"neto\"")];
    assert_eq!(count(&f, &r).count, 3);
    let out = replace(&f, &r);
    let t = part(&out, "xl/tables/table1.xml");
    assert!(
        t.contains("name=\"Coste_x000a_&quot;neto&quot;\" totalsRowLabel=\"Total Coste_x000a_&quot;neto&quot;\""),
        "{t}"
    );
    // Used by a formula, taken by another column, or left empty: the header stays, the other cells change.
    let g = with_table(d.path(), "b.xlsx", "SUM(T[[#This Row],[PRECIO]])");
    for (f, new) in [(&g, "Coste"), (&f, "Cantidad"), (&f, "")] {
        let r = [rule("precio", new)];
        assert_eq!(count(f, &r).count, 2);
        let out = replace(f, &r);
        assert!(part(&out, "xl/tables/table1.xml").contains("name=\"Precio\" totalsRowLabel=\"Total"));
        let s = part(&out, "xl/sharedStrings.xml");
        assert!(s.contains("uniqueCount=\"4\"") && s.contains("<si><t>Precio</t></si></sst>"), "{s}");
        let s = part(&out, "xl/worksheets/sheet1.xml");
        assert!(s.contains("<c r=\"A1\" t=\"s\"><v>3</v>") && s.contains("<c r=\"A2\" t=\"s\"><v>0</v>"), "{s}");
    }
}

#[test]
fn comments_count_once() {
    let d = dir();
    let c = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
    let f = book(
        &d.path().join("a.xlsm"),
        "",
        "<sheetData/>",
        &[
            (
                "xl/comments1.xml",
                "vnd.openxmlformats-officedocument.spreadsheetml.comments+xml",
                format!(
                    "<comments xmlns=\"{S}\"><authors><author>viejo</author><author>tc={{1}}</author></authors><commentList><comment ref=\"A1\" authorId=\"0\"><text><r><t>vie</t></r><r><t>jo</t></r></text></comment><comment ref=\"A2\" authorId=\"1\"><text><t>Comment: viejo</t></text></comment></commentList></comments>"
                ),
            ),
            (
                "xl/threadedComments/threadedComment1.xml",
                "vnd.ms-excel.threadedcomments+xml",
                format!(
                    "<ThreadedComments xmlns=\"{c}\"><threadedComment ref=\"A2\"><text>viejo</text></threadedComment></ThreadedComments>"
                ),
            ),
            (
                "xl/drawings/drawing1.xml",
                "vnd.openxmlformats-officedocument.drawing+xml",
                format!("<d xmlns:a=\"{A}\"><a:p><a:r><a:t>viejo</a:t></a:r></a:p></d>"),
            ),
        ],
    );
    let r = [rule("viejo", "n\n1")];
    assert_eq!(count(&f, &r).count, 3);
    let out = replace(&f, &r);
    assert!(part(&out, "xl/threadedComments/threadedComment1.xml").contains("<text>n\n1</text>"));
    let c = part(&out, "xl/comments1.xml");
    assert!(c.contains("<author>viejo</author>") && c.contains("Comment: n\n1"));
    assert!(part(&out, "xl/drawings/drawing1.xml").contains("<a:t>n</a:t></a:r><a:br></a:br><a:r><a:t>1</a:t>"));
}

#[test]
fn a_cell_has_a_limit() {
    let d = dir();
    let f = book(
        &d.path().join("a.xlsx"),
        "<si><t>a</t></si>",
        "<sheetData><row><c t=\"s\"><v>0</v></c></row></sheetData>",
        &[],
    );
    let r = replace_text(&f, &[rule("a", &"b".repeat(32_768))], d.path(), &JobCtx::silent());
    assert_eq!(code(r), "invalidOption");
}

#[test]
fn slides_notes_and_layouts() {
    let d = dir();
    let f = d.path().join("a.ppsx");
    let sp = |ph: &str, text: &str| {
        format!("<p:sp><p:nvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:txBody><a:p>{text}</a:p></p:txBody></p:sp>")
    };
    let root = |name: &str, inner: String| {
        format!("<p:{name} xmlns:p=\"{P}\" xmlns:a=\"{A}\"><p:cSld><p:spTree>{inner}</p:spTree></p:cSld></p:{name}>")
    };
    let kind = |k: &str| format!("vnd.openxmlformats-officedocument.presentationml.{k}+xml");
    let slide = sp(
        "<p:ph type=\"title\"/>",
        "<a:r><a:rPr b=\"1\"/><a:t>Hola </a:t></a:r><a:r><a:rPr i=\"1\"/><a:t>mun</a:t></a:r><a:r><a:t>do</a:t></a:r><a:br><a:rPr sz=\"9\"/></a:br><a:r><a:t>fin</a:t></a:r><a:fld type=\"slidenum\"><a:t>mundo</a:t></a:fld>",
    );
    let layout = format!(
        "{}{}",
        sp("<p:ph type=\"title\"/>", "<a:r><a:t>Mundo</a:t></a:r>"),
        sp("", "<a:r><a:t>Mundo</a:t></a:r>")
    );
    let (s, n, l) = (kind("slide"), kind("notesSlide"), kind("slideLayout"));
    office(
        &f,
        &[
            (
                "ppt/presentation.xml",
                "vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
                format!("<p:presentation xmlns:p=\"{P}\"/>"),
            ),
            ("ppt/slides/slide1.xml", &s, root("sld", slide)),
            ("ppt/slideLayouts/slideLayout1.xml", &l, root("sldLayout", layout)),
            ("ppt/notesSlides/notesSlide1.xml", &n, root("notes", sp("", "<a:r><a:t>mundo</a:t></a:r>"))),
        ],
    );
    let r = [rule("mundo", "A\nB")];
    assert_eq!(count(&f, &r).count, 3);
    let out = replace(&f, &r);
    let s = part(&out, "ppt/slides/slide1.xml");
    assert!(s.contains("<a:rPr i=\"1\"/><a:t>A</a:t></a:r><a:br><a:rPr i=\"1\"/></a:br><a:r><a:rPr i=\"1\"/><a:t>B</a:t></a:r><a:r><a:t></a:t></a:r><a:br>"), "{s}");
    assert!(part(&out, "ppt/slideLayouts/slideLayout1.xml").contains("<a:t>Mundo</a:t>"));
    let s = part(&replace(&f, &[rule("mundo\nfin", "ya"), rule("\nfin", "no")]), "ppt/slides/slide1.xml");
    assert!(s.contains("<a:t>ya</a:t>") && !s.contains("<a:br>"), "{s}");
    let s = part(&replace(&f, &[rule("\nfin", " ya")]), "ppt/slides/slide1.xml");
    assert!(s.contains("<a:r><a:rPr sz=\"9\"/><a:t> ya</a:t></a:r><a:r><a:t></a:t></a:r>"), "{s}");
    assert_eq!(code(template_text(&f)), "unsupported");
}

#[test]
fn damaged_xml_never_panics() {
    let d = dir();
    let f = with_table(d.path(), "a.xlsx", "T[Precio]");
    let names = [
        "xl/worksheets/sheet1.xml",
        "xl/sharedStrings.xml",
        "xl/tables/table1.xml",
        "xl/workbook.xml",
        "[Content_Types].xml",
    ];
    let all: Vec<&str> = [&names[..], &["_rels/.rels", "xl/worksheets/_rels/sheet1.xml.rels"]].concat();
    let parts: Vec<(&str, Vec<u8>)> = all.iter().map(|n| (*n, raw(&f, n).unwrap())).collect();
    let bad = d.path().join("bad.xlsx");
    for n in 0..names.len() {
        for i in (0..parts[n].1.len()).step_by(61) {
            for put in [&b"<"[..], b"&", b"9", b"\xFF", b"_x0009_"] {
                let mut p = parts.clone();
                p[n].1.splice(i..i + 1, put.iter().copied());
                zip_file(&bad, &p);
                let _ = replace_text(&bad, &[rule("precio", "a\tb")], &d.path().join("o"), &JobCtx::silent());
            }
        }
    }
}
