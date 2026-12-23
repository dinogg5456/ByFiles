mod common;
use byfiles_core::{JobCtx, ReplaceRule};
use byfiles_office::*;
use common::*;

fn one(content: &str, rules: &[ReplaceRule]) -> String {
    let d = dir();
    let f = replace(&docx(&d.path().join("a.docx"), content), rules);
    let text = part(&f, "word/document.xml");
    text.split_once("<w:body>").unwrap().1.split_once("</w:body>").unwrap().0.to_string()
}

const KEEP: &str = " xml:space=\"preserve\"";

#[test]
fn phrase_split_across_runs_keeps_the_first_format() {
    let out = one(
        "<w:p><w:r><w:t>Don Juan</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\"> Pé</w:t></w:r><w:proofErr w:type=\"spellStart\"/><w:r><w:t>rez vive</w:t></w:r></w:p>",
        &[rule("juan pérez", "Ana & <Luz>")],
    );
    assert_eq!(
        out,
        format!(
            "<w:p><w:r><w:t{KEEP}>Don Ana &amp; &lt;Luz&gt;</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t{KEEP}></w:t></w:r><w:proofErr w:type=\"spellStart\"/><w:r><w:t{KEEP}> vive</w:t></w:r></w:p>"
        )
    );
}

#[test]
fn tabs_breaks_hyphens_and_new_lines() {
    let p = "<w:p><w:pPr><w:tabs><w:tab w:val=\"left\" w:pos=\"100\"/></w:tabs></w:pPr><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t><w:br/><w:t>co</w:t><w:softHyphen/><w:t>sa</w:t><w:noBreakHyphen/><w:t>X</w:t></w:r></w:p>";
    let out = one(p, &[rule("a\tb\r\ncosa-x", "1\n2\t3")]);
    assert!(out.contains(&format!("<w:t{KEEP}>1</w:t><w:br/><w:t{KEEP}>2</w:t><w:tab/><w:t{KEEP}>3</w:t>")), "{out}");
    assert!(out.contains("<w:tabs><w:tab w:val=\"left\" w:pos=\"100\"/></w:tabs>") && !out.contains("softHyphen"));
    let out = one(p, &[rule("\tb", "-")]);
    assert!(out.contains(&format!("<w:t>A</w:t><w:t{KEEP}>-</w:t><w:t{KEEP}></w:t><w:br/>")), "{out}");
    // A page break and a picture in line stop a match.
    let d = dir();
    let f = docx(&d.path().join("a.docx"), "<w:p><w:r><w:t>uno</w:t><w:br w:type=\"page\"/><w:t>dos</w:t></w:r></w:p>");
    assert_eq!(count(&f, &[rule("unodos", "x"), rule("uno\ndos", "x")]).count, 0);
}

#[test]
fn deleted_text_and_fields() {
    let content = "<w:p><w:del w:id=\"1\"><w:r><w:delText>viejo</w:delText></w:r></w:del><w:ins w:id=\"2\"><w:r><w:t>viejo</w:t></w:r></w:ins>\
        <w:moveFrom w:id=\"3\"><w:r><w:t>viejo</w:t></w:r></w:moveFrom>\
        <w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>HYPERLINK \"viejo\"</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>viejo</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let out = one(content, &[rule("viejo", "nuevo")]);
    assert_eq!(out.matches("nuevo").count(), 2, "{out}");
    assert!(out.contains("<w:delText>viejo") && out.contains("HYPERLINK \"viejo\""));
    assert_eq!(out.matches("<w:fldChar ").count(), 3);
}

#[test]
fn an_unfinished_field_hides_nothing() {
    let out = one(
        "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r></w:p><w:p><w:r><w:t>viejo</w:t></w:r></w:p>",
        &[rule("viejo", "nuevo")],
    );
    assert!(out.contains("nuevo"));
}

#[test]
fn text_boxes_count_once() {
    let inner = "<w:p><w:r><w:t>Hola</w:t></w:r></w:p>";
    let content = format!(
        "<w:p><w:r><w:t>Di </w:t></w:r><w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><w:txbxContent>{inner}</w:txbxContent></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent>{inner}</w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>hola</w:t></w:r></w:p>"
    );
    let d = dir();
    let f = docx(&d.path().join("a.docx"), &content);
    let c = count(&f, &[rule("HOLA", "Adiós")]);
    assert_eq!((c.count, c.samples.len()), (2, 2));
    assert_eq!(template_text(&f).unwrap(), ["Dihola", "Hola"]);
    let out = part(&replace(&f, &[rule("HOLA", "Adiós")]), "word/document.xml");
    assert_eq!(out.matches("Adiós").count(), 3);
}

#[test]
fn every_part_and_order() {
    let d = dir();
    let f = d.path().join("a.docm");
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let wrap = |root: &str, inner: String| format!("<w:{root} xmlns:w=\"{W}\">{inner}</w:{root}>");
    let kind = |k: &str| format!("vnd.openxmlformats-officedocument.wordprocessingml.{k}+xml");
    let body = body(&format!(
        "{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl><w:sdt><w:sdtPr><w:showingPlcHdr/><w:dataBinding w:xpath=\"/a\"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt><w:p/>\
        <w:p><w:hyperlink r:id=\"rId9\"><w:r><w:t>X enlace</w:t></w:r></w:hyperlink></w:p>",
        p("X cuerpo"),
        p("X tabla"),
        p("X control")
    ));
    let (h, fo, fi, e, c) = (kind("header"), kind("footer"), kind("footnotes"), kind("endnotes"), kind("comments"));
    office(
        &f,
        &[
            ("word/document.xml", "vnd.ms-word.document.macroEnabled.main+xml", body),
            ("word/comments.xml", &c, wrap("comments", wrap("comment", p("X nota")))),
            ("word/footer1.xml", &fo, wrap("ftr", p("X pie"))),
            ("word/header1.xml", &h, wrap("hdr", p("X cabecera"))),
            ("word/footnotes.xml", &fi, wrap("footnotes", wrap("footnote", p("X al pie")))),
            ("word/endnotes.xml", &e, wrap("endnotes", wrap("endnote", p("X al final")))),
            ("word/vbaProject.bin", "vnd.ms-office.vbaProject", "X macro".into()),
            ("word/media/image1.png", "", "X png".into()),
        ],
    );
    assert_eq!(
        template_text(&f).unwrap(),
        ["X cuerpo", "X tabla", "X control", "X enlace", "X cabecera", "X pie", "X al pie", "X al final"]
    );
    let r = [rule("X", "Y")];
    assert_eq!(count(&f, &r).count, 9);
    let out = replace(&f, &r);
    assert_eq!(out.file_name().unwrap(), "a.docm");
    for n in ["document", "comments", "footer1", "header1", "footnotes", "endnotes"] {
        let t = part(&out, &format!("word/{n}.xml"));
        assert!(t.contains(">Y ") && !t.contains(">X "), "{n}: {t}");
    }
    let doc = part(&out, "word/document.xml");
    assert!(!doc.contains("showingPlcHdr") && !doc.contains("dataBinding"));
    for same in ["word/vbaProject.bin", "word/media/image1.png", "[Content_Types].xml", "_rels/.rels"] {
        assert_eq!(raw(&out, same), raw(&f, same), "{same}");
    }
    assert_eq!(replace(&f, &r).file_name().unwrap(), "a (2).docm");
}

fn t(text: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
}

#[test]
fn one_pass_and_longest_wins() {
    let out = one(
        &t("uno dos tres"),
        &[rule("uno", "dos"), rule("dos", "uno"), rule("uno dos", "[uno dos]"), rule("tres", "uno")],
    );
    assert!(out.contains(">[uno dos] uno<"), "{out}");
    let out = one(&t("aaa"), &[rule("a", "aa")]);
    assert!(out.contains(">aaaaaa<"));
}

#[test]
fn case_accents_and_words() {
    let d = dir();
    let f = docx(&d.path().join("a.docx"), &t("ÁRBOL árbol arbol árboles e\u{301}l ΣΟΦΟΣ C++ x1 x"));
    let n = |find: &str, case: bool, whole: bool| {
        count(&f, &[ReplaceRule { find: find.into(), replace: "-".into(), match_case: case, whole_word: whole }]).count
    };
    assert_eq!(n("árbol", false, false), 3);
    assert_eq!(n("árbol", true, false), 2);
    assert_eq!(n("árbol", false, true), 2);
    assert_eq!((n("Él", false, true), n("e", false, false)), (1, 1));
    assert_eq!(n("σοφος", false, true), 1);
    assert_eq!((n("c++", false, true), n("x", false, true)), (1, 1));
}

#[test]
fn quotes_spaces_and_entities() {
    let out = one(
        &t("“Año\u{A0}2025” &amp; l’eau &#x41;&lt;b"),
        &[rule("\"año 2025\" &", "ok"), rule("l'eau", "agua"), rule("a<b", "c")],
    );
    assert!(out.contains(">ok agua c<"), "{out}");
    let out = one("<w:p><w:r><w:t><![CDATA[a & viejo]]></w:t></w:r></w:p>", &[rule("viejo", "<n>")]);
    assert!(out.contains("<![CDATA[a & ]]>&lt;n&gt;<![CDATA[]]></w:t>"), "{out}");
}

#[test]
fn spaces_word_ignores_do_not_appear() {
    let out = one("<w:p><w:r><w:t>\n  viejo uno  </w:t></w:r></w:p>", &[rule("viejo", "nuevo")]);
    assert!(out.contains(&format!("<w:t{KEEP}>nuevo uno</w:t>")), "{out}");
}

#[test]
fn samples_have_context() {
    let d = dir();
    let long = "palabra ".repeat(30);
    let f = docx(&d.path().join("a.docx"), &t(&format!("{long}clave {long}clave, clave, clave")));
    let c = count(&f, &[rule("CLAVE", "llave")]);
    assert_eq!((c.count, c.samples.len()), (4, 3));
    let s = &c.samples[0];
    assert_eq!((s.found.as_str(), s.replaced.as_str()), ("clave", "llave"));
    assert!(s.before.ends_with("palabra ") && s.before.starts_with("palabra") && s.before.len() <= 40);
    assert!(s.after.starts_with(" palabra") && s.after.ends_with("palabra"));
}

#[test]
fn nothing_found_writes_nothing() {
    let d = dir();
    let f = docx(&d.path().join("a.docx"), &t("hola"));
    let out = d.path().join("out");
    assert!(replace_text(&f, &[rule("adiós", "x")], &out, &JobCtx::silent()).unwrap().is_empty());
    assert!(!out.exists());
}

#[test]
fn errors() {
    let d = dir();
    let ctx = JobCtx::silent();
    let f = docx(&d.path().join("a.docx"), &t("hola"));
    for empty in ["", "\u{AD}", "\u{1}"] {
        assert_eq!(code(count_matches(&f, &[rule(empty, "x")], &ctx)), "invalidOption");
    }
    let make = |name: &str, data: &[u8]| {
        let p = d.path().join(name);
        std::fs::write(&p, data).unwrap();
        p
    };
    let good = std::fs::read(&f).unwrap();
    let ole = [&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1][..], &[0; 600]].concat();
    let r = [rule("a", "b")];
    assert_eq!(code(count_matches(&make("e.docx", &ole), &r, &ctx)), "password");
    let mut old = vec![0u8; 1024];
    old[..4].copy_from_slice(&ole[..4]);
    for (i, b) in "WordDocument".encode_utf16().enumerate() {
        old[640 + i * 2] = b as u8;
    }
    assert_eq!(code(count_matches(&make("old.docx", &old), &r, &ctx)), "invalidInput");
    for (name, data) in [("x.docx", &b"nada"[..]), ("y.docx", b""), ("z.docx", &good[..good.len() / 2])] {
        assert_eq!(code(count_matches(&make(name, data), &r, &ctx)), "invalidInput", "{name}");
    }
    assert_eq!(code(count_matches(&make("a.odt", &good), &r, &ctx)), "unsupported");
    for bad in ["<w:p>", "<w:p></w:r>", "<w:p>&nada;</w:p>"] {
        let f = docx(&d.path().join("bad.docx"), bad);
        assert_eq!(code(count_matches(&f, &r, &ctx)), "invalidInput", "{bad}");
    }
    office(
        &d.path().join("dtd.docx"),
        &[("word/document.xml", DOCX, format!("<!DOCTYPE x [<!ENTITY a \"b\">]>{}", body("")))],
    );
    assert_eq!(code(count_matches(&d.path().join("dtd.docx"), &r, &ctx)), "invalidInput");
    let ctx = JobCtx::new(std::sync::Arc::new(true.into()), |_, _| {});
    assert_eq!(code(replace_text(&f, &[rule("hola", "x")], &d.path().join("c"), &ctx)), "cancelled");
}

#[test]
fn damaged_bytes_never_panic() {
    let d = dir();
    let f = docx(&d.path().join("a.docx"), &t("hola a todos &amp; más"));
    let good = std::fs::read(&f).unwrap();
    let bad = d.path().join("b.docx");
    for i in (0..good.len()).step_by(4) {
        let mut data = good.clone();
        data[i] ^= 0x55;
        std::fs::write(&bad, data).unwrap();
        let _ = count_matches(&bad, &[rule("a", "b")], &JobCtx::silent());
    }
    // The same, on the XML instead of the package.
    let xml = body(&t("hola a todos &amp; más"));
    for i in (0..xml.len()).filter(|i| xml.is_char_boundary(*i)).step_by(4) {
        office(&bad, &[("word/document.xml", DOCX, xml[..i].to_string())]);
        let _ = count_matches(&bad, &[rule("a", "b")], &JobCtx::silent());
        office(&bad, &[("word/document.xml", DOCX, format!("{}<{}", &xml[..i], &xml[i..]))]);
        let _ = count_matches(&bad, &[rule("a", "b")], &JobCtx::silent());
    }
}

#[test]
fn bomb_stops() {
    let d = dir();
    let f = d.path().join("bomb.docx");
    let types =
        format!("<Types xmlns=\"x\"><Override PartName=\"/w.xml\" ContentType=\"application/{DOCX}\"/></Types>");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("[Content_Types].xml", o).unwrap();
    std::io::Write::write_all(&mut z, types.as_bytes()).unwrap();
    z.start_file("w.xml", o).unwrap();
    let mb = vec![b' '; 1 << 20];
    for _ in 0..600 {
        std::io::Write::write_all(&mut z, &mb).unwrap();
    }
    z.finish().unwrap();
    assert!(f.metadata().unwrap().len() < 2 << 20);
    assert_eq!(code(template_text(&f)), "invalidInput");
}

#[test]
fn utf16_and_other_prefixes() {
    let d = dir();
    let f = d.path().join("a.docx");
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><d xmlns=\"http://purl.oclc.org/ooxml/wordprocessingml/main\"><body><p><r><t>viejo ñ</t></r></p></body></d>";
    let mut data = vec![0xFF, 0xFE];
    data.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    let types =
        format!("<Types xmlns=\"x\"><Override PartName=\"/w.xml\" ContentType=\"application/{DOCX}\"/></Types>");
    zip_file(&f, &[("[Content_Types].xml", types.into_bytes()), ("w.xml", data)]);
    let out = raw(&replace(&f, &[rule("viejo", "a\nb")]), "w.xml").unwrap();
    let units: Vec<u16> = out.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let text = String::from_utf16(&units).unwrap();
    assert!(text.contains(&format!("<t{KEEP}>a</t><br/><t{KEEP}>b ñ</t>")), "{text}");
}

#[test]
fn signatures_are_removed() {
    let d = dir();
    let f = d.path().join("a.docx");
    let origin = "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin";
    office(
        &f,
        &[
            ("word/document.xml", DOCX, body(&t("viejo"))),
            ("_xmlsignatures/sig1.xml", "vnd.openxmlformats-package.digital-signature-xmlsignature+xml", "<a/>".into()),
            ("_xmlsignatures/origin.sigs", "vnd.openxmlformats-package.digital-signature-origin", String::new()),
            ("_xmlsignatures/_rels/origin.sigs.rels", "", rels(&[])),
            (
                "_rels/.rels",
                "",
                rels(&[
                    ("rId1", "officeDocument", "word/document.xml"),
                    ("rId2", origin, "_xmlsignatures/origin.sigs"),
                ]),
            ),
        ],
    );
    let out = replace(&f, &[rule("viejo", "nuevo")]);
    assert!(raw(&out, "_xmlsignatures/sig1.xml").is_none() && raw(&out, "_xmlsignatures/origin.sigs").is_none());
    assert!(
        !part(&out, "[Content_Types].xml").contains("signature") && !part(&out, "_rels/.rels").contains("signature")
    );
    assert!(part(&out, "_rels/.rels").contains("word/document.xml"));
}

#[test]
fn fills_a_template() {
    let d = dir();
    let f = d.path().join("plantilla.dotx");
    let field = |c: &str| format!("<w:r><w:fldChar w:fldCharType=\"{c}\"/></w:r>");
    let content = format!(
        "{}<w:p>{}<w:r><w:instrText xml:space=\"preserve\"> MERGEFIELD Nombre \\* MERGEFORMAT </w:instrText></w:r>{}<w:r><w:rPr><w:b/></w:rPr><w:t>«Nombre»</w:t></w:r>{}<w:fldSimple w:instr=\" MERGEFIELD Total \"><w:r><w:t>«Total»</w:t></w:r></w:fldSimple></w:p>",
        t("Yo, {{Nombre}}, {{nombre}}"),
        field("begin"),
        field("separate"),
        field("end"),
    );
    office(
        &f,
        &[
            (
                "word/document.xml",
                "vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
                body(&content),
            ),
            (
                "word/settings.xml",
                "vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
                format!(
                    "<w:settings xmlns:w=\"{W}\"><w:mailMerge><w:query w:val=\"x\"/></w:mailMerge><w:zoom w:percent=\"100\"/></w:settings>"
                ),
            ),
        ],
    );
    let v = |a: &str, b: &str| (a.to_string(), b.to_string());
    let out = d.path().join("uno.docx");
    let values = [v("{{Nombre}}", "<w:b/>&amp; {{nombre}}\u{1}"), v("«Nombre»", "Ana"), v("«Total»", "10")];
    fill_template(&f, &values, &out).unwrap();
    let doc = part(&out, "word/document.xml");
    assert!(doc.contains("Yo, &lt;w:b/&gt;&amp;amp; {{nombre}}, {{nombre}}<"), "{doc}");
    assert!(!doc.contains("fldChar") && !doc.contains("fldSimple") && !doc.contains("instrText"), "{doc}");
    assert_eq!(template_text(&out).unwrap()[1], "Ana10");
    assert!(part(&out, "[Content_Types].xml").contains("document.main+xml"));
    assert!(!part(&out, "word/settings.xml").contains("mailMerge"));
    // It never writes over a file.
    assert_eq!(code(fill_template(&f, &values, &out)), "io");
    assert_eq!(code(fill_template(&f, &[v("", "x")], &d.path().join("dos.docx"))), "invalidOption");
    // Replacing leaves the field alone.
    assert_eq!(part(&replace(&f, &[rule("«Nombre»", "Ana")]), "word/document.xml").matches("<w:fldChar ").count(), 3);
}
