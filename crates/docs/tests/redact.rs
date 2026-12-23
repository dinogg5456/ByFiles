//! What is redacted must not be anywhere in the file.
mod common;
use byfiles_core::*;
use common::*;
use image::Rgb;
use lopdf::{Document, Object, ObjectId, Stream, dictionary, text_string};
use std::fs;
use std::path::Path;

const SECRET: &str = "ZAFIRO7788";

/// Every way the text could be written in these bytes.
fn finds(data: &[u8], secret: &str) -> bool {
    let plain = secret.as_bytes().to_vec();
    let wide: Vec<u8> = secret.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let little: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let hex = |v: &[u8]| v.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
    let lower = data.to_ascii_lowercase();
    let holds = |all: &[u8], what: &[u8]| all.windows(what.len()).any(|w| w == what);
    holds(&lower, &hex(&plain)) || holds(&lower, &hex(&wide)) || [plain, wide, little].iter().any(|w| holds(data, w))
}

/// Raw file, every object, and every stream decompressed.
fn leaks(pdf: &Path, secret: &str) -> Vec<String> {
    let raw = fs::read(pdf).unwrap();
    let mut out = Vec::new();
    if finds(&raw, secret) {
        out.push("raw file".to_string());
    }
    fn strings(o: &Object, out: &mut Vec<Vec<u8>>) {
        match o {
            Object::String(s, _) | Object::Name(s) => out.push(s.clone()),
            Object::Array(a) => a.iter().for_each(|o| strings(o, out)),
            Object::Dictionary(d) => d.iter().for_each(|(k, v)| {
                out.push(k.clone());
                strings(v, out);
            }),
            Object::Stream(s) => {
                out.push(s.get_plain_content().unwrap_or_else(|_| s.content.clone()));
                strings(&Object::Dictionary(s.dict.clone()), out);
            }
            _ => {}
        }
    }
    let doc = Document::load_mem(&raw).unwrap();
    for (id, o) in &doc.objects {
        let mut all = Vec::new();
        strings(o, &mut all);
        if all.iter().any(|s| finds(s, secret)) {
            out.push(format!("object {id:?}: {o:?}"));
        }
    }
    let mut all = Vec::new();
    strings(&Object::Dictionary(doc.trailer.clone()), &mut all);
    if all.iter().any(|s| finds(s, secret)) {
        out.push("trailer".into());
    }
    out
}

fn form(d: &mut Document, font: ObjectId, text: &str) -> ObjectId {
    let dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 30.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    };
    d.add_object(Stream::new(
        dict,
        format!("0.8 1 0.8 rg 0 0 200 30 re f 0 g BT /F1 14 Tf 5 8 Td ({text}) Tj ET").into_bytes(),
    ))
}

/// Page 1 has the secret in every corner of the format; page 2 is linked to it in every way.
fn full_of_secrets(path: &Path, rotate: i64) {
    make_pdf(path, &[&format!("Clave {SECRET} fin"), "Pagina limpia", "Tercera"]);
    let mut d = Document::load(path).unwrap();
    let pages: Vec<ObjectId> = d.page_iter().collect();
    let font = d.objects.iter().find(|o| o.1.as_dict().is_ok_and(|d| d.has(b"BaseFont"))).map(|o| *o.0).unwrap();
    let secret = || text_string(SECRET);
    let boxed = |v: [i64; 4]| v.map(Object::from).to_vec();
    let stream = |d: &mut Document, text: String| d.add_object(Stream::new(dictionary! {}, text.into_bytes()));

    // One field shown on two pages, another only on the first, and a note.
    let (field, w1, w2, own) = (d.new_object_id(), d.new_object_id(), d.new_object_id(), d.new_object_id());
    let shown = form(&mut d, font, SECRET);
    let other = form(&mut d, font, "campo dos");
    let ap = |id: ObjectId| dictionary! { "N" => id };
    d.objects.insert(field, dictionary! { "FT" => "Tx", "T" => text_string("compartido"), "V" => secret(), "DV" => secret(), "Kids" => vec![w1.into(), w2.into()] }.into());
    d.objects.insert(w1, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => field, "P" => pages[0], "F" => 4, "Rect" => boxed([60, 500, 260, 530]), "AP" => ap(shown) }.into());
    d.objects.insert(w2, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => field, "P" => pages[1], "F" => 4, "Rect" => boxed([60, 500, 260, 530]), "AP" => ap(other) }.into());
    d.objects.insert(own, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => secret(), "V" => secret(), "P" => pages[0], "F" => 4, "Rect" => boxed([60, 450, 260, 480]), "AP" => ap(shown) }.into());
    let live = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("vivo"), "V" => text_string("queda"), "P" => pages[1], "F" => 4, "Rect" => boxed([60, 400, 260, 430]), "AP" => ap(other) });
    let note = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => secret(), "Rect" => boxed([10, 10, 30, 30]) });
    let reply = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => text_string("respuesta"), "IRT" => note, "Rect" => boxed([10, 10, 30, 30]) });
    let link = d.add_object(
        dictionary! { "Type" => "Annot", "Subtype" => "Link", "Dest" => secret(), "Rect" => boxed([10, 40, 30, 60]) },
    );
    let file = d.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, SECRET.as_bytes().to_vec()));
    let spec = d.add_object(dictionary! { "Type" => "Filespec", "F" => secret(), "EF" => dictionary! { "F" => file } });
    let clip = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "FileAttachment", "FS" => spec, "Rect" => boxed([10, 70, 30, 90]) });

    let thumb = stream(&mut d, SECRET.into());
    let hidden = form(&mut d, font, SECRET);
    let layer = d.add_object(dictionary! { "Type" => "OCG", "Name" => secret() });
    {
        let p = d.get_dictionary_mut(pages[0]).unwrap();
        p.set("Annots", vec![w1.into(), own.into(), note.into()]);
        p.set("Thumb", thumb);
        p.set("StructParents", 0);
        p.set("Rotate", rotate);
        p.set("PieceInfo", dictionary! { "X" => dictionary! { "Private" => secret() } });
        let p = d.get_dictionary_mut(pages[1]).unwrap();
        p.set("Annots", vec![w2.into(), live.into(), reply.into(), link.into(), clip.into()]);
        p.set("StructParents", 1);
        // Both pages list what only the first one draws.
        for page in &pages[..2] {
            let resources = dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! { "Oculto" => hidden }, "Properties" => dictionary! { "Capa" => layer } };
            d.get_dictionary_mut(*page).unwrap().set("Resources", resources);
        }
    }
    let first = d.get_dictionary(pages[0]).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
    d.get_object_mut(first)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .content
        .extend(b"\n/OC /Capa BDC q 1 0 0 1 60 600 cm /Oculto Do Q EMC\n");

    let tag = d.new_object_id();
    let tags = d.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => tag });
    d.objects.insert(tag, dictionary! { "Type" => "StructElem", "S" => "P", "P" => tags, "Pg" => pages[0], "ActualText" => secret(), "K" => 0 }.into());
    let (outlines, item, second) = (d.new_object_id(), d.new_object_id(), d.new_object_id());
    d.objects.insert(outlines, dictionary! { "First" => item, "Last" => second }.into());
    d.objects.insert(
        item,
        dictionary! { "Title" => secret(), "Parent" => outlines, "Next" => second, "Dest" => secret() }.into(),
    );
    d.objects.insert(second, dictionary! { "Title" => text_string("Limpia"), "Parent" => outlines, "Prev" => item, "Dest" => vec![pages[1].into(), "Fit".into()] }.into());
    let script = dictionary! { "S" => "JavaScript", "JS" => secret() };
    let names = dictionary! {
        "Dests" => dictionary! { "Names" => vec![secret(), vec![pages[0].into(), "Fit".into()].into()] },
        "EmbeddedFiles" => dictionary! { "Names" => vec![secret(), spec.into()] },
        "JavaScript" => dictionary! { "Names" => vec![secret(), script.clone().into()] },
    };
    let xmp = d.add_object(Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        format!("<x>{SECRET}</x>").into_bytes(),
    ));
    let xfa = stream(&mut d, SECRET.into());
    let c = d.catalog_mut().unwrap();
    c.set("StructTreeRoot", tags);
    c.set("MarkInfo", dictionary! { "Marked" => true });
    c.set("Outlines", outlines);
    c.set("Names", names);
    c.set("Metadata", xmp);
    c.set("OpenAction", script);
    c.set("AF", vec![spec.into()]);
    c.set("PageLabels", dictionary! { "Nums" => vec![0.into(), dictionary! { "P" => secret() }.into()] });
    c.set("OCProperties", dictionary! { "OCGs" => vec![layer.into()], "D" => dictionary! { "Name" => secret(), "Order" => vec![layer.into()] } });
    c.set(
        "AcroForm",
        dictionary! { "Fields" => vec![field.into(), own.into(), live.into()], "CO" => vec![own.into()], "XFA" => xfa },
    );
    let info = d.add_object(dictionary! { "Title" => secret() });
    d.trailer.set("Info", info);
    d.save(path).unwrap();
}

fn mark(page: u32, x: f32, y: f32, width: f32, height: f32) -> Area {
    Area { page, x, y, width, height }
}

#[test]
fn nothing_remains() {
    let d = dir();
    for rotate in [0, 90, 180, 270] {
        let pdf = d.path().join(format!("secreto {rotate}.pdf"));
        full_of_secrets(&pdf, rotate);
        assert!(leaks(&pdf, SECRET).len() > 12, "the test file is not what it should be");
        let before = picture(&pdf, 800);
        let area = mark(1, 0.05, 0.2, 0.4, 0.3);
        let out = tool(&pdf, PdfTool::Redact { areas: vec![area] }, d.path()).unwrap();
        assert_eq!(leaks(&out[0], SECRET), Vec::<String>::new());
        assert!(!finds(&fs::read(&out[0]).unwrap(), "/Prev"));

        let after = picture(&out[0], 800);
        assert_eq!(after.dimensions(), before.dimensions());
        let (w, h) = (after.width() as f32, after.height() as f32);
        for (x, y, p) in after.enumerate_pixels() {
            let (fx, fy) = (x as f32 / w, y as f32 / h);
            let inside = |m: f32| {
                fx > area.x - m && fx < area.x + area.width + m && fy > area.y - m && fy < area.y + area.height + m
            };
            if inside(-0.004) {
                assert!(p.0.iter().all(|c| *c < 8), "{x},{y}: {p:?}");
            } else if !inside(0.01) {
                let old = before.get_pixel(x, y);
                // Letters are resampled; flat areas are not.
                assert!(p.0.iter().zip(old.0).all(|(a, b)| a.abs_diff(b) < 200), "{x},{y}: {p:?} {old:?}");
            }
        }
        assert_eq!(pages(&out[0]), 3);
        let text = pdf_text(&out[0]);
        has(&text, &["Pagina limpia", "Tercera"]);
        assert!(!text.contains("Clave"));
        assert!(leaks(&out[0], "queda").len() > 1, "the field of the other page must stay");
        assert!(!leaks(&out[0], "Limpia").is_empty(), "the bookmark of the other page must stay");
        same_page(&pdf, &out[0], 2);
    }
}

/// The page looks as it did, attachments aside.
fn same_page(a: &Path, b: &Path, page: u32) {
    let (a, b) = (picture_of(a, page, 500), picture_of(b, page, 500));
    let different = a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count();
    assert!(different < 900, "{different} pixels changed");
}

#[test]
fn notes_are_drawn_before_they_go() {
    let d = dir();
    let pdf = d.path().join("a.pdf");
    full_of_secrets(&pdf, 0);
    // Far from the widget, whose drawing has a green background at (160, 527) of 842.
    let out = tool(&pdf, PdfTool::Redact { areas: vec![mark(1, 0.8, 0.9, 0.1, 0.05)] }, d.path()).unwrap();
    let shown = picture(&out[0], 595);
    let p = shown.get_pixel(255, 842 - 503);
    assert!(p[1] > p[0].saturating_add(30), "{p:?}");
    let doc = Document::load(&out[0]).unwrap();
    let first = doc.page_iter().next().unwrap();
    assert!(!doc.get_dictionary(first).unwrap().has(b"Annots"));
    assert_eq!(leaks(&out[0], SECRET), Vec::<String>::new());
}

#[test]
fn earlier_versions_are_lost() {
    // The secret was deleted by an incremental update, which leaves it in the file.
    let d = dir();
    let pdf = d.path().join("a.pdf");
    make_pdf(&pdf, &[&format!("Version vieja {SECRET}"), "Dos"]);
    let mut raw = fs::read(&pdf).unwrap();
    let doc = Document::load_mem(&raw).unwrap();
    let page = doc.page_iter().next().unwrap();
    let content = doc.get_dictionary(page).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
    let tail = String::from_utf8_lossy(&raw).into_owned();
    let old = tail.rsplit("startxref").next().unwrap().split_whitespace().next().unwrap().to_string();
    let at = raw.len();
    raw.extend(format!("\n{} 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n", content.0).as_bytes());
    let xref = raw.len();
    let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    raw.extend(
        format!(
            "xref\n{} 1\n{:010} 00000 n \ntrailer\n<< /Size {} /Root {} 0 R /Prev {old} >>\nstartxref\n{xref}\n%%EOF\n",
            content.0,
            at + 1,
            doc.max_id + 1,
            root.0
        )
        .as_bytes(),
    );
    fs::write(&pdf, raw).unwrap();
    has(&pdf_text(&pdf), &["Dos"]);
    assert!(!pdf_text(&pdf).contains(SECRET));
    assert_eq!(leaks(&pdf, SECRET), ["raw file"]);
    // On the page that never had it.
    let out = tool(&pdf, PdfTool::Redact { areas: vec![mark(2, 0.1, 0.1, 0.1, 0.1)] }, d.path()).unwrap();
    assert_eq!(leaks(&out[0], SECRET), Vec::<String>::new());
}

#[test]
fn odd_boxes_and_units() {
    let d = dir();
    let pdf = d.path().join("a.pdf");
    make_pdf(&pdf, &["Uno", "Dos"]);
    let mut doc = Document::load(&pdf).unwrap();
    let first = doc.page_iter().next().unwrap();
    let p = doc.get_dictionary_mut(first).unwrap();
    p.set("CropBox", vec![50.into(), 600.into(), 350.into(), 750.into()]);
    p.set("Rotate", 90);
    p.set("UserUnit", 2.0f32);
    doc.save(&pdf).unwrap();
    let before = picture(&pdf, 300);
    let out = tool(&pdf, PdfTool::Redact { areas: vec![mark(1, 0.0, 0.5, 1.0, 0.5)] }, d.path()).unwrap();
    let after = picture(&out[0], 300);
    assert_eq!(after.dimensions(), before.dimensions());
    assert_eq!(*after.get_pixel(150, after.height() - 2), Rgb([0, 0, 0]));
    assert_eq!(*after.get_pixel(5, 5), Rgb([255, 255, 255]));
    let doc = Document::load(&out[0]).unwrap();
    let p = doc.get_dictionary(doc.page_iter().next().unwrap()).unwrap();
    let side = |i: usize| {
        p.get(b"MediaBox").unwrap().as_array().unwrap()[i].as_float().unwrap()
            * p.get(b"UserUnit").and_then(Object::as_float).unwrap_or(1.0)
    };
    // 300 x 150 units of 2 points, turned.
    assert_eq!((side(2).round(), side(3).round()), (300.0, 600.0));
}

#[test]
fn damaged_files_do_not_panic() {
    let d = dir();
    let good = d.path().join("a.pdf");
    full_of_secrets(&good, 90);
    let raw = fs::read(&good).unwrap();
    let mut seed = 99u32;
    let mut next = |max: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize % max
    };
    let mut opened = 0;
    for n in 0..40 {
        let mut data = raw.clone();
        for _ in 0..=n {
            let at = next(data.len());
            data[at] = next(256) as u8;
        }
        if n % 8 == 7 {
            data.truncate(raw.len() / 2 + next(raw.len() / 2));
        }
        let bad = write(d.path(), "malo.pdf", data);
        let areas = vec![mark(1, 0.1, 0.1, 0.5, 0.5)];
        let title = Some("Nuevo".to_string());
        for t in [
            PdfTool::Redact { areas },
            PdfTool::Crop { left: 0.1, top: 0.1, right: 0.1, bottom: 0.1, pages: None },
            PdfTool::Metadata { title, author: None, subject: None, keywords: None, clear: n % 2 == 0 },
        ] {
            if let Ok(out) = tool(&bad, t, &d.path().join("out")) {
                opened += 1;
                assert!(byfiles_docs::pdf_info(&cfg(), &out[0], None).unwrap().pages > 0);
            }
        }
    }
    assert!(opened > 10, "{opened}");
}
