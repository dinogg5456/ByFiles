//! Redaction that cannot be undone: affected pages become pictures with the areas painted black,
//! and the document is written again from what the other pages need.
//!
//! Document-wide data may repeat the text or point to what was removed, so it goes as well: Info and
//! XMP, attachments, scripts, structure (tags, ActualText), named destinations, page labels, private
//! data of other programs and layer names. Bookmarks to affected pages stay with the page number as
//! title. Form fields that share a root with one on an affected page become plain drawings.
use super::content::names;
use super::pages::{Item, flatten, outline, resolve_names, set_outline, subset};
use super::stamp::{numbers, op};
use super::{JobCtxPart, areas::by_page, bad_pdf, load_from, picture};
use crate::pdf::PdfDoc;
use byfiles_core::{Area, Result};
use image::{Rgb, RgbImage};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary, text_string};
use std::collections::HashSet;

const DPI: f32 = 200.0;

pub fn run(doc: &PdfDoc, areas: &[Area], ctx: &JobCtxPart) -> Result<Document> {
    let mut pdf = load_from(doc)?;
    let ids = flatten(&mut pdf)?;
    let mut areas = by_page(areas, ids.len())?;
    resolve_names(&mut pdf);
    let mut affected: Vec<bool> = areas.iter().map(|a| !a.is_empty()).collect();
    // Resources can only be told apart by reading who uses them. If something cannot be read, no page
    // is safe to keep.
    if !prune_resources(&mut pdf, &ids) {
        affected.fill(true);
    }

    let roots: HashSet<ObjectId> = ids
        .iter()
        .zip(&affected)
        .filter(|p| *p.1)
        .flat_map(|(id, _)| widgets(&pdf, *id))
        .map(|w| field_root(&pdf, w))
        .collect();
    // Other pages may refer to the notes of this one: without the object nothing is copied.
    for (id, _) in ids.iter().zip(&affected).filter(|p| *p.1) {
        for a in annotations(&pdf, *id).iter().filter_map(|a| a.as_reference().ok()) {
            pdf.objects.remove(&a);
        }
    }
    let total = ids.len();
    for (i, id) in ids.iter().enumerate() {
        ctx.step(i, total, "converting")?;
        if affected[i] {
            let img = black_out(doc.render_dpi(i, DPI)?, &areas[i]);
            replace(&mut pdf, *id, doc.page_size(i)?, img, &std::mem::take(&mut areas[i]))?;
        } else {
            clean(&mut pdf, *id, &roots)?;
        }
    }
    hide_layers(&mut pdf, &ids);
    if let Ok(c) = pdf.catalog_mut() {
        c.remove(b"Lang");
    }

    let order: Vec<usize> = (0..total).collect();
    let mut out = subset(&pdf, &ids, &order)?;
    out.trailer.remove(b"Info");
    let alive: HashSet<ObjectId> = ids.iter().copied().collect();
    let items: Vec<Item> =
        outline(&pdf).into_iter().filter_map(|i| i.pruned(&alive)).map(|i| retitle(i, &ids, &affected)).collect();
    set_outline(&mut out, items)?;
    // The first outline, with its titles, among others.
    out.prune_objects();
    Ok(out)
}

fn black_out(mut img: RgbImage, areas: &[Area]) -> RgbImage {
    let (w, h) = (img.width(), img.height());
    for a in areas {
        // Outwards, with a pixel more: smoothed edges of the letters give them away.
        let low = |v: f32, max: u32| ((v * max as f32).floor() as u32).saturating_sub(1);
        let high = |v: f32, max: u32| ((v * max as f32).ceil() as u32 + 1).min(max);
        for y in low(a.y, h)..high(a.y + a.height, h) {
            for x in low(a.x, w)..high(a.x + a.width, w) {
                img.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
    }
    img
}

/// A new page of the same visible size, already upright. The old dictionary is lost.
fn replace(pdf: &mut Document, page: ObjectId, (w, h): (f32, f32), img: RgbImage, areas: &[Area]) -> Result<()> {
    let id = picture::embed_smallest(pdf, img)?;
    let mut operations = vec![
        op("q", vec![]),
        op("cm", numbers(&[w, 0.0, 0.0, h, 0.0, 0.0])),
        op("Do", vec!["Im".into()]),
        op("Q", vec![]),
        op("g", vec![0.into()]),
    ];
    // JPEG blurs the borders of the black already in the picture.
    for a in areas {
        operations.push(op("re", numbers(&[a.x * w, (1.0 - a.y - a.height) * h, a.width * w, a.height * h])));
        operations.push(op("f", vec![]));
    }
    let data = Content { operations }.encode().map_err(bad_pdf)?;
    let content = pdf.add_object(Stream::new(Dictionary::new(), data));
    let old = pdf.get_dictionary(page).map_err(bad_pdf)?;
    let mut new = dictionary! {
        "Type" => "Page",
        "MediaBox" => numbers(&[0.0, 0.0, w, h]),
        "Contents" => content,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im" => id } },
    };
    for key in ["Parent", "UserUnit"] {
        if let Ok(v) = old.get(key.as_bytes()) {
            new.set(key, v.clone());
        }
    }
    pdf.objects.insert(page, new.into());
    Ok(())
}

fn annotations(pdf: &Document, page: ObjectId) -> Vec<Object> {
    let list = pdf.get_dictionary(page).and_then(|p| p.get_deref(b"Annots", pdf)).and_then(Object::as_array);
    list.cloned().unwrap_or_default()
}

fn subtype<'a>(pdf: &'a Document, annotation: &'a Object) -> &'a [u8] {
    let d = pdf.dereference(annotation).and_then(|a| a.1.as_dict());
    d.and_then(|d| d.get_deref(b"Subtype", pdf)).and_then(Object::as_name).unwrap_or_default()
}

fn widgets(pdf: &Document, page: ObjectId) -> Vec<ObjectId> {
    let all = annotations(pdf, page);
    all.iter().filter(|a| subtype(pdf, a) == b"Widget").filter_map(|a| a.as_reference().ok()).collect()
}

fn field_root(pdf: &Document, mut id: ObjectId) -> ObjectId {
    for _ in 0..32 {
        match pdf.get_dictionary(id).and_then(|d| d.get(b"Parent")).and_then(Object::as_reference) {
            Ok(p) => id = p,
            Err(_) => break,
        }
    }
    id
}

/// What a page that stays must not bring along.
fn clean(pdf: &mut Document, page: ObjectId, roots: &HashSet<ObjectId>) -> Result<()> {
    let mut kept = Vec::new();
    for a in annotations(pdf, page) {
        // Files and media inside a note.
        if matches!(subtype(pdf, &a), b"FileAttachment" | b"RichMedia" | b"Screen" | b"Movie" | b"Sound") {
            continue;
        }
        let shared =
            a.as_reference().is_ok_and(|id| subtype(pdf, &a) == b"Widget" && roots.contains(&field_root(pdf, id)));
        if shared && let Ok(d) = pdf.dereference(&a).and_then(|a| a.1.as_dict()) {
            // The field, and its value, is gone; its drawing on this page is not.
            let mut new = dictionary! { "Type" => "Annot", "Subtype" => "Stamp" };
            for key in ["Rect", "AP", "AS", "F", "BS", "Border"] {
                if let Ok(v) = d.get(key.as_bytes()) {
                    new.set(key, v.clone());
                }
            }
            kept.push(pdf.add_object(new).into());
        } else {
            kept.push(a);
        }
    }
    let d = pdf.get_dictionary_mut(page).map_err(bad_pdf)?;
    for key in ["PieceInfo", "Metadata", "Thumb", "B", "AF", "AA", "LastModified", "DPart"] {
        d.remove(key.as_bytes());
    }
    if kept.is_empty() {
        d.remove(b"Annots");
    } else {
        d.set("Annots", kept);
    }
    Ok(())
}

fn retitle(mut item: Item, ids: &[ObjectId], affected: &[bool]) -> Item {
    let page = item.page().and_then(|p| ids.iter().position(|i| *i == p));
    if let Some(n) = page.filter(|n| affected[*n]) {
        item.title = text_string(&(n + 1).to_string());
        item.dest = Some(Object::Array(vec![ids[n].into(), "Fit".into()]));
    }
    item.kids = item.kids.into_iter().map(|k| retitle(k, ids, affected)).collect();
    item
}

/// Layers keep working on the pages that use them; the rest lose their names.
fn hide_layers(pdf: &mut Document, pages: &[ObjectId]) {
    let Ok(mut layers) =
        pdf.catalog().and_then(|c| c.get_deref(b"OCProperties", pdf)).and_then(Object::as_dict).cloned()
    else {
        return;
    };
    let mut seen = HashSet::new();
    let mut stack: Vec<Object> = pages.iter().map(|p| Object::Reference(*p)).collect();
    while let Some(o) = stack.pop() {
        match o {
            Object::Reference(id) => {
                if seen.insert(id)
                    && let Ok(o) = pdf.get_object(id)
                {
                    match o {
                        Object::Stream(s) => stack.extend(s.dict.iter().map(|x| x.1.clone())),
                        // Not up to the page tree, which leads everywhere.
                        Object::Dictionary(d) => {
                            stack.extend(d.iter().filter(|x| x.0 != b"Parent").map(|x| x.1.clone()))
                        }
                        other => stack.push(other.clone()),
                    }
                }
            }
            Object::Array(a) => stack.extend(a),
            Object::Dictionary(d) => stack.extend(d.iter().map(|x| x.1.clone())),
            _ => {}
        }
    }
    let list = |k: &[u8]| layers.get_deref(k, pdf).and_then(Object::as_array).cloned().unwrap_or_default();
    let unused: Vec<ObjectId> =
        list(b"OCGs").iter().filter_map(|o| o.as_reference().ok()).filter(|i| !seen.contains(i)).collect();
    let mut plain = Dictionary::new();
    if let Ok(d) = layers.get_deref(b"D", pdf).and_then(Object::as_dict) {
        for key in ["BaseState", "ON", "OFF", "Intent", "AS"] {
            if let Ok(v) = d.get(key.as_bytes()) {
                plain.set(key, v.clone());
            }
        }
    }
    layers = dictionary! { "OCGs" => list(b"OCGs"), "D" => plain };
    for id in unused {
        pdf.objects.insert(id, dictionary! { "Type" => "OCG", "Name" => text_string("-") }.into());
    }
    if let Ok(c) = pdf.catalog_mut() {
        c.set("OCProperties", layers);
    }
}

/// Pages often share one list with the resources of all of them. Leaves in each list only what its
/// content names. False when some content cannot be read.
fn prune_resources(pdf: &mut Document, pages: &[ObjectId]) -> bool {
    let mut changes: Vec<(ObjectId, Dictionary)> = Vec::new();
    for id in pages {
        let mut used = HashSet::new();
        for c in pdf.get_page_contents(*id) {
            match pdf.get_object(c).and_then(Object::as_stream).ok().map(Stream::get_plain_content) {
                Some(Ok(data)) => used.extend(names(&data)),
                Some(Err(_)) => return false,
                None => {}
            }
        }
        let own = pdf.get_dictionary(*id).and_then(|d| d.get_deref(b"Resources", pdf)).and_then(Object::as_dict);
        if let Ok(own) = own {
            match filtered(pdf, own, used) {
                Some(d) => changes.push((*id, d)),
                None => return false,
            }
        }
    }
    // Forms, tiling patterns and drawn fonts have lists of their own.
    for (id, o) in &pdf.objects {
        let (dict, contents) = match o {
            Object::Stream(s) if s.dict.has(b"Resources") => (&s.dict, vec![s]),
            Object::Dictionary(d) if d.has(b"Resources") && d.has(b"CharProcs") => {
                let glyphs = d.get_deref(b"CharProcs", pdf).and_then(Object::as_dict);
                let glyphs =
                    glyphs.map(|g| g.iter().filter_map(|x| pdf.dereference(x.1).ok()?.1.as_stream().ok()).collect());
                (d, glyphs.unwrap_or_default())
            }
            _ => continue,
        };
        let Ok(own) = dict.get_deref(b"Resources", pdf).and_then(Object::as_dict) else { continue };
        let mut used = HashSet::new();
        for s in contents {
            match s.get_plain_content() {
                Ok(data) => used.extend(names(&data)),
                Err(_) => return false,
            }
        }
        match filtered(pdf, own, used) {
            Some(d) => changes.push((*id, d)),
            None => return false,
        }
    }
    for (id, resources) in changes {
        match pdf.objects.get_mut(&id) {
            Some(Object::Dictionary(d)) => d.set("Resources", resources),
            Some(Object::Stream(s)) => s.dict.set("Resources", resources),
            _ => {}
        }
    }
    true
}

fn filtered(pdf: &Document, own: &Dictionary, mut used: HashSet<Vec<u8>>) -> Option<Dictionary> {
    // Forms without a list take their names from this one.
    if let Ok(objects) = own.get_deref(b"XObject", pdf).and_then(Object::as_dict) {
        let mut read = HashSet::new();
        while let Some(name) = used.iter().find(|n| objects.has(n) && !read.contains(*n)).cloned() {
            if let Ok(s) = objects.get_deref(&name, pdf).and_then(Object::as_stream)
                && !s.dict.has(b"Resources")
                && s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|t| t == b"Form")
            {
                used.extend(names(&s.get_plain_content().ok()?));
            }
            read.insert(name);
        }
    }
    let mut out = own.clone();
    for kind in ["Font", "XObject", "ExtGState", "ColorSpace", "Pattern", "Shading", "Properties"] {
        if let Ok(group) = own.get_deref(kind.as_bytes(), pdf).and_then(Object::as_dict) {
            let kept: Dictionary = group
                .iter()
                .filter(|x| used.contains(x.0) || x.0.starts_with(b"Default"))
                .map(|x| (x.0.clone(), x.1.clone()))
                .collect();
            out.set(kind, kept);
        }
    }
    Some(out)
}
