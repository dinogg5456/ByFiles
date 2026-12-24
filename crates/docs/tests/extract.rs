mod common;
use byfiles_core::*;
use byfiles_docs::{extract_fields, learn_field, name_facts};
use common::invoice::{DESIGNS, Design, HELD_OUT, Truth, worn};
use common::*;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn ready() -> bool {
    let ok = !byfiles_docs::ocr_languages().is_empty();
    if !ok {
        eprintln!("skipped: Windows has no OCR language");
    }
    ok
}

fn learn(path: &Path, area: Area) -> LearnedField {
    learn_field(&cfg(), path, area, None, &JobCtx::silent()).unwrap()
}

fn extract(path: &Path, fields: &[ExtractField]) -> Vec<ExtractedValue> {
    extract_fields(&cfg(), path, fields, None, &JobCtx::silent()).unwrap()
}

/// What the app does with the boxes drawn on the example.
fn teach(path: &Path, truths: &[Truth], margin: f32) -> Vec<ExtractField> {
    let field = |t: &Truth| {
        let area = t.area(margin);
        let l = learn(path, area);
        ExtractField { name: l.name.unwrap_or_else(|| t.name.into()), kind: l.kind, area, anchor: l.anchor }
    };
    truths.iter().map(field).collect()
}

#[derive(Default)]
struct Score {
    right: usize,
    doubt_right: usize,
    doubt_wrong: usize,
    lost: usize,
    sure_wrong: usize,
    log: String,
}

impl Score {
    fn add(&mut self, what: &str, truth: &Truth, got: &ExtractedValue) {
        let same = match &truth.value {
            Some(v) => flat(v) == flat(&got.value),
            None => got.certainty == Certainty::Missing && got.text.is_empty(),
        };
        let counter = match (got.certainty, same) {
            (Certainty::Sure, true) => &mut self.right,
            (Certainty::Missing, true) => &mut self.right,
            (Certainty::Sure, false) => &mut self.sure_wrong,
            (Certainty::Doubt, true) => &mut self.doubt_right,
            (Certainty::Doubt, false) => &mut self.doubt_wrong,
            (Certainty::Missing, false) => &mut self.lost,
        };
        *counter += 1;
        if !same || got.certainty == Certainty::Doubt {
            let _ = writeln!(
                self.log,
                "  {what} {}: {:?} {:?} <- {:?}, not {:?}",
                truth.name, got.certainty, got.value, got.text, truth.value
            );
        }
    }

    fn total(&self) -> usize {
        self.right + self.doubt_right + self.doubt_wrong + self.lost + self.sure_wrong
    }

    fn show(&self, name: &str) {
        println!(
            "{name}: {} values, sure and right {}, doubt but right {}, doubt and wrong {}, missed {}, SURE AND WRONG {}",
            self.total(),
            self.right,
            self.doubt_right,
            self.doubt_wrong,
            self.lost,
            self.sure_wrong
        );
        print!("{}", self.log);
    }
}

fn invoices(dir: &Path, design: &Design, count: usize) -> Vec<(PathBuf, Vec<Truth>)> {
    let (name, make) = design;
    (0..count)
        .map(|n| {
            let (canvas, truths) = make(n);
            let path = dir.join(format!("{name}-{n}.pdf"));
            canvas.save(&path);
            (path, truths)
        })
        .collect()
}

#[test]
fn invoices_with_text() {
    let score = with_text(&DESIGNS);
    assert!(score.right * 100 >= score.total() * 98, "only {} of {}", score.right, score.total());
}

#[test]
fn unseen_designs_with_text() {
    let score = with_text(&HELD_OUT);
    assert!(score.right * 100 >= score.total() * 90, "only {} of {}", score.right, score.total());
}

fn with_text(designs: &[Design]) -> Score {
    let d = dir();
    let mut all = Score::default();
    let mut time = 0.0f64;
    for design in designs {
        let name = design.0;
        let set = invoices(d.path(), design, 24);
        for margin in [1.0, 5.0] {
            let fields = teach(&set[0].0, &set[0].1, margin);
            for (f, t) in fields.iter().zip(&set[0].1) {
                if t.name != "contract" {
                    assert_eq!(f.kind, t.kind, "{name} {}", t.name);
                }
            }
            let mut score = Score::default();
            for (n, (path, truths)) in set.iter().enumerate() {
                let t = Instant::now();
                let got = extract(path, &fields);
                time = time.max(t.elapsed().as_secs_f64());
                for (truth, got) in truths.iter().zip(&got) {
                    score.add(&format!("{n}"), truth, got);
                    all.add("", truth, got);
                }
            }
            score.show(&format!("{name}, margin {margin}"));
        }
    }
    all.log.clear();
    all.show("TEXT");
    println!("slowest document: {:.0} ms", time * 1000.0);
    assert_eq!(all.sure_wrong, 0);
    all
}

#[test]
fn invoices_scanned() {
    if ready() {
        scanned(&DESIGNS);
    }
}

#[test]
fn unseen_designs_scanned() {
    if ready() {
        scanned(&HELD_OUT);
    }
}

fn scanned(designs: &[Design]) {
    // Slow without optimisations: the whole measure is for BYFILES_LONG=1.
    let count = if std::env::var_os("BYFILES_LONG").is_some() { 8 } else { 2 };
    let d = dir();
    let mut all = Score::default();
    for design in designs {
        let name = design.0;
        let set = invoices(d.path(), design, count);
        // The example is a PDF with text, and then another scan.
        let scans: Vec<PathBuf> = set
            .iter()
            .enumerate()
            .map(|(n, (path, _))| {
                let images: Vec<_> = (1..=pages(path))
                    .map(|p| worn(&picture_of(path, p, 1654), [0.0, 0.6, -0.9, 0.3][n % 4], n as u64 + 1))
                    .collect();
                let out = d
                    .path()
                    .join(format!("scan-{name}-{n}.{}", if n % 2 == 1 && images.len() == 1 { "png" } else { "pdf" }));
                if out.extension().unwrap() == "png" {
                    images[0].save(&out).unwrap()
                } else {
                    make_scan(&out, &images)
                }
                out
            })
            .collect();
        for (from, example) in [("text", &set[0].0), ("scan", &scans[0])] {
            let fields = teach(example, &set[0].1, 4.0);
            let mut score = Score::default();
            for (n, (path, (_, truths))) in scans.iter().zip(&set).enumerate() {
                for (truth, got) in truths.iter().zip(&extract(path, &fields)) {
                    score.add(&format!("{n}"), truth, got);
                    all.add("", truth, got);
                }
            }
            score.show(&format!("{name}, learned from {from}"));
        }
    }
    all.log.clear();
    all.show("SCANS");
    assert_eq!(all.sure_wrong, 0);
}

#[test]
fn facts_of_invoices() {
    let d = dir();
    let mut wrong = 0;
    for (i, design) in DESIGNS.iter().chain(&HELD_OUT).enumerate() {
        let name = design.0;
        let mut none = 0;
        let mut count = 0;
        for (path, truths) in invoices(d.path(), design, 12) {
            let f = name_facts(&cfg(), &path, None, &JobCtx::silent()).unwrap();
            let kind = [
                "invoice", "invoice", "invoice", "quote", "invoice", "receipt", "invoice", "invoice", "other",
                "invoice",
            ][i];
            let truth = |n: &str| truths.iter().find(|t| t.name == n).and_then(|t| t.value.clone());
            let total = truth("total").map(|t| match t.split_once('.') {
                Some((_, b)) if b.len() == 1 => format!("{t}0"),
                Some(_) => t,
                None => format!("{t}.00"),
            });
            for (what, got, want) in [
                ("kind", f.kind, Some(kind.to_string())),
                ("date", f.date, truth("date")),
                ("number", f.number, truth("number")),
                ("issuer", f.issuer, truth("supplier")),
                ("total", f.total, total),
            ] {
                count += 1;
                none += usize::from(got.is_none());
                if got.is_some() && got != want {
                    wrong += 1;
                    println!("{}: {what} {got:?}, not {want:?}", path.display());
                }
            }
            if path.to_string_lossy().ends_with("-0.pdf") {
                println!("{name}: title {:?}", f.title);
            }
        }
        println!("{name}: {count} facts, {none} not found");
    }
    println!("FACTS wrong: {wrong}");
    assert_eq!(wrong, 0);
}

/// Boxes learned from one supplier, used by mistake on another: most labels are the same words.
#[test]
fn other_designs_are_not_misread() {
    let d = dir();
    let all: Vec<Design> = DESIGNS.iter().chain(&HELD_OUT).copied().collect();
    let sets: Vec<_> = all.iter().map(|x| invoices(d.path(), x, 4)).collect();
    let mut score = Score::default();
    for (i, set) in sets.iter().enumerate() {
        let fields = teach(&set[0].0, &set[0].1, 4.0);
        for (j, other) in sets.iter().enumerate().filter(|(j, _)| *j != i) {
            for (path, truths) in other {
                for (t, got) in set[0].1.iter().zip(extract(path, &fields)) {
                    if let Some(truth) = truths.iter().find(|o| o.name == t.name) {
                        score.add(&format!("{} on {}", all[i].0, all[j].0), truth, &got);
                    }
                }
            }
        }
    }
    score.log.clear();
    score.show("OTHER DESIGNS");
    assert_eq!(score.sure_wrong, 0);
}

fn first(dir: &Path, design: usize) -> (PathBuf, Vec<Truth>) {
    invoices(dir, &DESIGNS[design], 1).remove(0)
}

/// Where the value was drawn, after turning the sheet `degrees` clockwise around its centre.
fn near(got: &ExtractedValue, truth: &Truth, degrees: f32) {
    let r = truth.at.unwrap().1;
    let (x, y) = ((r[0] + r[2]) / 2.0 - 297.5, (r[1] + r[3]) / 2.0 - 421.0);
    let (s, c) = degrees.to_radians().sin_cos();
    let a = got.area.expect("an area");
    let (dx, dy) =
        ((a.x + a.width / 2.0) * 595.0 - 297.5 - x * c + y * s, (a.y + a.height / 2.0) * 842.0 - 421.0 - x * s - y * c);
    assert!(dx.abs() < 4.0 && dy.abs() < 4.0, "{}: {dx} {dy} away at {degrees} degrees", truth.name);
}

#[test]
fn tilted_scans_keep_their_places() {
    if !ready() {
        return;
    }
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let fields = teach(&pdf, &truths, 4.0);
    let page = picture_of(&pdf, 1, 1654);
    for degrees in [0.6, 1.5, -2.5] {
        let png = d.path().join("tilted.png");
        worn(&page, degrees, 1).save(&png).unwrap();
        for (t, g) in truths.iter().zip(extract(&png, &fields)) {
            near(&g, t, degrees);
        }
    }
}

#[test]
fn turned_and_cropped_pages() {
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let fields = teach(&pdf, &truths, 4.0);
    let right = |got: &[ExtractedValue]| {
        for (t, g) in truths.iter().zip(got) {
            assert_eq!(g.certainty, Certainty::Sure, "{}: {g:?}", t.name);
            assert_eq!(Some(&g.value), t.value.as_ref());
        }
    };
    for degrees in [90, 180, 270] {
        let turned = tool(&pdf, PdfTool::Rotate { degrees, pages: None }, d.path()).unwrap().remove(0);
        // Learned from an upright one.
        let got = extract(&turned, &fields);
        right(&got);
        // The box of the answer is on the page as displayed, and works as an example there.
        let again: Vec<ExtractField> = got
            .iter()
            .zip(&truths)
            .map(|(g, t)| {
                let area = g.area.unwrap();
                let l = learn(&turned, area);
                assert_eq!(l.kind, t.kind);
                ExtractField { name: t.name.into(), kind: l.kind, area, anchor: l.anchor }
            })
            .collect();
        right(&extract(&turned, &again));
        if degrees == 90 {
            let a = got[0].area.unwrap();
            assert!(a.x > 0.9 && a.height > a.width, "{a:?}");
        }
    }
    let cropped = tool(&pdf, PdfTool::Crop { left: 0.03, top: 0.03, right: 0.03, bottom: 0.1, pages: None }, d.path());
    right(&extract(&cropped.unwrap()[0], &fields));
}

#[test]
fn photos_are_read_as_the_preview_shows_them() {
    if !ready() {
        return;
    }
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let fields = teach(&pdf, &truths, 4.0);
    let page = picture_of(&pdf, 1, 1654);
    // Taken with the phone on its side: the pixels are turned and EXIF says how to put them right.
    let side = image::imageops::rotate270(&page);
    let mut jpeg = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92);
    let exif = [b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".as_slice()].concat();
    image::ImageEncoder::set_exif_metadata(&mut enc, exif).unwrap();
    enc.encode_image(&side).unwrap();
    // The second page of a fax, after a thumbnail that viewers skip.
    let blank = image::RgbImage::from_pixel(200, 280, image::Rgb([255; 3]));
    let tiff = tiff(&[(&page, 0), (&blank, 1), (&page, 0)]);
    for (name, data, on) in [("foto.jpg", &jpeg, 1), ("foto.heic", &jpeg, 1), ("fax.tif", &tiff, 2)] {
        let path = write(d.path(), name, data);
        for (t, g) in truths.iter().zip(extract(&path, &fields)) {
            near(&g, t, 0.0);
            if t.name == "total" {
                assert_eq!(Some(&g.value), t.value.as_ref(), "{name}");
            }
        }
        let mut area = truths[7].area(4.0);
        area.page = on;
        assert_eq!(learn(&path, area).kind, FieldKind::Number, "{name}");
        area.page = on + 1;
        let e = learn_field(&cfg(), &path, area, None, &JobCtx::silent()).unwrap_err();
        assert!(matches!(e, ConvertError::InvalidOption(_)), "{name}: {e}");
    }
}

/// Plain grey pages; the number is the subfile type, 1 for a reduced copy.
fn tiff(pages: &[(&image::RgbImage, u32)]) -> Vec<u8> {
    let mut out = b"II*\0".to_vec();
    let mut link = out.len();
    out.extend([0; 4]);
    for (img, reduced) in pages {
        let gray = image::imageops::grayscale(*img);
        let data = out.len() as u32;
        out.extend(gray.as_raw());
        out.resize(out.len().next_multiple_of(2), 0);
        let at = out.len() as u32;
        out[link..link + 4].copy_from_slice(&at.to_le_bytes());
        let (w, h) = gray.dimensions();
        let tags: [(u16, u32); 10] = [
            (254, *reduced),
            (256, w),
            (257, h),
            (258, 8),
            (259, 1),
            (262, 1),
            (273, data),
            (277, 1),
            (278, h),
            (279, w * h),
        ];
        out.extend((tags.len() as u16).to_le_bytes());
        for (tag, value) in tags {
            out.extend(tag.to_le_bytes());
            out.extend(4u16.to_le_bytes());
            out.extend(1u32.to_le_bytes());
            out.extend(value.to_le_bytes());
        }
        link = out.len();
        out.extend([0; 4]);
    }
    out
}

#[test]
fn learning() {
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let at = |name: &str| truths.iter().find(|t| t.name == name).unwrap().area(2.0);
    let total = learn(&pdf, at("total"));
    assert_eq!((total.kind, total.name.as_deref()), (FieldKind::Number, Some("Total")));
    assert_eq!(learn(&pdf, at("date")).name.as_deref(), Some("Fecha"));
    // The box takes the label in.
    let mut wide = at("total");
    (wide.width, wide.x) = (wide.x + wide.width - 0.62, 0.62);
    let l = learn(&pdf, wide);
    assert_eq!((l.text.as_str(), l.name.as_deref(), l.kind), (total.text.as_str(), Some("Total"), FieldKind::Number));
    let field = ExtractField { name: "t".into(), kind: l.kind, area: wide, anchor: l.anchor };
    let got = extract(&pdf, &[field]);
    assert_eq!((got[0].text.as_str(), got[0].certainty), (total.text.as_str(), Certainty::Sure));
    // Two lines of an address stay apart.
    let block = Area { page: 1, x: 0.14, y: 0.14, width: 0.4, height: 0.035 };
    assert!(learn(&pdf, block).text.ends_with("\nAvenida del Puerto 233, 4º B"), "{:?}", learn(&pdf, block));
    // Nothing there is not an error.
    let empty = Area { page: 1, x: 0.1, y: 0.95, width: 0.2, height: 0.03 };
    assert_eq!(learn(&pdf, empty), LearnedField::default());
    let field = ExtractField { name: "x".into(), kind: FieldKind::Text, area: empty, anchor: None };
    assert_eq!(extract(&pdf, &[field]), [ExtractedValue::default()]);
    // A label that this document does not have.
    let anchor = Some(Anchor { text: "Matrícula".into(), dx: 0.1, dy: 0.0 });
    let lost = ExtractField { name: "x".into(), kind: FieldKind::Number, area: at("total"), anchor };
    assert_eq!(extract(&pdf, &[lost])[0].certainty, Certainty::Doubt);
}

#[test]
fn errors_and_cancelling() {
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let area = truths[7].area(2.0);
    let run = |path: &Path, area: Area, password: Option<&str>| {
        learn_field(&cfg(), path, area, password, &JobCtx::silent()).map(|l| l.text)
    };
    let protect = PdfTool::Protect { password: "clave".into() };
    let locked = tool(&pdf, protect, d.path()).unwrap().remove(0);
    assert!(matches!(run(&locked, area, None), Err(ConvertError::Password)));
    assert!(matches!(run(&locked, area, Some("otra")), Err(ConvertError::Password)));
    assert!(!run(&locked, area, Some("clave")).unwrap().is_empty());
    let broken = write(d.path(), "roto.pdf", "no es un PDF");
    assert!(matches!(run(&broken, area, None), Err(ConvertError::InvalidInput(_))));
    let text = write(d.path(), "nota.txt", "Total 5");
    assert!(matches!(run(&text, area, None), Err(ConvertError::Unsupported(_))));
    for bad in [
        Area { page: 0, ..area },
        Area { page: 9, ..area },
        Area { width: 0.0, ..area },
        Area { x: 0.9, width: 0.5, ..area },
    ] {
        assert!(matches!(run(&pdf, bad, None), Err(ConvertError::InvalidOption(_))), "{bad:?}");
    }
    let stop = JobCtx::new(std::sync::Arc::new(true.into()), |_, _| {});
    assert!(matches!(learn_field(&cfg(), &pdf, area, None, &stop), Err(ConvertError::Cancelled)));
    assert!(matches!(extract_fields(&cfg(), &pdf, &[], None, &stop), Err(ConvertError::Cancelled)));
    assert!(matches!(name_facts(&cfg(), &pdf, None, &stop), Err(ConvertError::Cancelled)));
    let sheet = write(d.path(), "a.csv", "a,b");
    assert!(matches!(name_facts(&cfg(), &sheet, None, &JobCtx::silent()), Err(ConvertError::Unsupported(_))));
}

/// Kind, date, issuer, number, total and title.
type Facts<'a> = [Option<&'a str>; 6];

#[test]
fn facts_of_other_documents() {
    let d = dir();
    let cases: [(&str, &str, Facts); 13] = [
        (
            "carta.txt",
            "Madrid, 12 de marzo de 2026\n\nEstimada Sra. Ruiz:\n\nLe escribimos para informarle de que su solicitud del 3 de febrero de 2026 ha sido aceptada por Seguros Norte S.A. en todos sus puntos.\n\nAtentamente,\n\nPedro Gil",
            [Some("letter"), Some("2026-03-12"), None, None, None, Some("Madrid, 12 de marzo de 2026")],
        ),
        (
            "contrato.md",
            "# Contrato de arrendamiento\n\nEn Sevilla, a 1 de julio de 2025, reunidos de una parte Inmuebles Giralda S.L. y de otra Ana Ruiz, acuerdan que el arrendamiento empieza el 15 de julio de 2025 y dura un año.\n\nLa renta total es de 9.600,00 € al año.",
            [Some("contract"), None, None, None, None, Some("Contrato de arrendamiento")],
        ),
        (
            "invoice.html",
            "<h1>Invoice</h1><p>Acme Widgets Inc.</p><table><tr><td>Invoice number</td><td>INV-0042</td></tr><tr><td>Invoice date</td><td>March 3, 2026</td></tr><tr><td>Due date</td><td>April 2, 2026</td></tr></table><p>Bill to:</p><p>Globex Corp</p><table><tr><th>Item</th><th>Qty</th><th>Total</th></tr><tr><td>Bolt</td><td>3</td><td>$30.00</td></tr></table><table><tr><td>Subtotal</td><td>$30.00</td></tr><tr><td>Tax</td><td>$2.40</td></tr><tr><td>Total</td><td>$32.40</td></tr></table>",
            [
                Some("invoice"),
                Some("2026-03-03"),
                Some("Acme Widgets Inc."),
                Some("INV-0042"),
                Some("32.40"),
                Some("Invoice"),
            ],
        ),
        (
            "nomina.md",
            "# Recibo de nómina\n\nEmpresa: Transportes Duero S.A.\n\nTrabajador: Luis Pardo\n\nPeriodo: 01/05/2026 a 31/05/2026\n\n| Concepto | Importe |\n| --- | --- |\n| Salario base | 1.500,00 |\n| Total devengado | 1.800,00 |\n| Total deducciones | 300,00 |\n| Líquido a percibir | 1.500,00 |",
            [Some("payslip"), None, Some("Transportes Duero S.A."), None, Some("1500.00"), Some("Recibo de nómina")],
        ),
        (
            "extracto.txt",
            "Banco Atlántico S.A.\n\nExtracto bancario\n\nTitular: Ana Ruiz\n\nFecha de emisión: 05/06/2026\n\nSaldo inicial 1.200,00\n\nSaldo final 800,00",
            [
                Some("statement"),
                Some("2026-06-05"),
                Some("Banco Atlántico S.A."),
                None,
                None,
                Some("Banco Atlántico S.A."),
            ],
        ),
        (
            "recibo.txt",
            "RECIBO DE CAJA No. 0815\n\nFecha: 5 de marzo de 2026\n\nRecibido de: Constructora Andes S.A.S.\n\nValor: $ 250.000\n\nTotal: $ 250.000",
            [
                Some("receipt"),
                Some("2026-03-05"),
                None,
                Some("0815"),
                Some("250000.00"),
                Some("RECIBO DE CAJA No. 0815"),
            ],
        ),
        (
            "quote.txt",
            "QUOTATION\n\nQuote number: Q-118\n\nFrom: Bright Signs Ltd\n\nTo: Harbour Cafe\n\nDate: 14 May 2026\n\nValid until: 14 June 2026\n\nTotal: £1,250.00",
            [
                Some("quote"),
                Some("2026-05-14"),
                Some("Bright Signs Ltd"),
                Some("Q-118"),
                Some("1250.00"),
                Some("QUOTATION"),
            ],
        ),
        (
            "certificado.txt",
            "CERTIFICADO DE ASISTENCIA\n\nSe certifica que Ana Ruiz asistió al curso celebrado el 2 de abril de 2026.\n\nBilbao, 10 de abril de 2026",
            [Some("certificate"), Some("2026-04-10"), None, None, None, Some("CERTIFICADO DE ASISTENCIA")],
        ),
        (
            "informe.md",
            "# Informe anual de ventas\n\nLas ventas crecieron un 12 % y el total fue de 3.400.000 €.\n\nLa factura media subió.",
            [Some("report"), None, None, None, None, Some("Informe anual de ventas")],
        ),
        // Two totals, two suppliers and an ambiguous date: nothing certain to say.
        (
            "dudas.txt",
            "Invoice\n\nDate: 03/04/2026\n\nAlpha LLC\n\nBeta LLC\n\nTotal: 100.00\n\nTotal: 200.00\n\nInvoice number: see the attached list",
            [Some("invoice"), None, None, None, None, Some("Invoice")],
        ),
        (
            "cliente.txt",
            "FACTURA\n\nCliente: Hoteles del Sur S.A.\n\nFecha: 31/02/2026\n\nVencimiento: 15/03/2026\n\nSubtotal: 100,00 €\n\nTotal IVA: 21,00 €",
            [Some("invoice"), None, None, None, None, Some("FACTURA")],
        ),
        (
            "lista.txt",
            "Comprar pan y leche\n\nLlamar a Ana el 3 de mayo",
            [None, None, None, None, None, Some("Comprar pan y leche")],
        ),
        ("vacio.txt", "\n\n   \n", [None; 6]),
    ];
    let mut bad = Vec::new();
    let mut check = |name: &str, f: NameFacts, want: &Facts| {
        let got = [f.kind, f.date, f.issuer, f.number, f.total, f.title];
        for (what, (got, want)) in
            ["kind", "date", "issuer", "number", "total", "title"].iter().zip(got.iter().zip(want))
        {
            if got.as_deref() != *want {
                bad.push(format!("{name}: {what} is {got:?}, not {want:?}"));
            }
        }
    };
    for (name, text, want) in &cases {
        let path = write(d.path(), name, text);
        let f = name_facts(&cfg(), &path, None, &JobCtx::silent()).unwrap();
        check(name, f, want);
        if !name.starts_with("vacio") {
            let docx = native(&path, "docx", d.path()).remove(0);
            check(&format!("{name} as docx"), name_facts(&cfg(), &docx, None, &JobCtx::silent()).unwrap(), want);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn facts_of_a_scan() {
    if !ready() {
        return;
    }
    let d = dir();
    let (pdf, truths) = first(d.path(), 0);
    let png = d.path().join("factura.png");
    worn(&picture_of(&pdf, 1, 1654), 0.4, 3).save(&png).unwrap();
    let f = name_facts(&cfg(), &png, None, &JobCtx::silent()).unwrap();
    assert_eq!(f.kind.as_deref(), Some("invoice"));
    assert_eq!(f.date, truths[2].value);
    // Without Spanish the accents come out wrong, and a misspelt name is worse than none.
    let spanish = byfiles_docs::ocr_languages().iter().any(|l| l.starts_with("es"));
    assert_eq!(f.issuer, truths[0].value.clone().filter(|_| spanish));
}
