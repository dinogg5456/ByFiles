//! Page tree surgery.
use super::bad_pdf;
use crate::util::invalid;
use byfiles_core::{ConvertError, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::collections::{HashMap, HashSet};

const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Value a page inherits from its ancestors.
fn inherited(pdf: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut id = page;
    for _ in 0..64 {
        let d = pdf.get_dictionary(id).ok()?;
        if let Ok(v) = d.get(key)
            && !v.is_null()
        {
            return Some(v.clone());
        }
        id = d.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

/// Rebuilds the tree with a single level, writing into each page what it inherited. Returns the
/// pages in order, all different.
pub fn flatten(pdf: &mut Document) -> Result<Vec<ObjectId>> {
    let mut ids: Vec<ObjectId> = pdf.page_iter().collect();
    if ids.is_empty() {
        return Err(invalid("the PDF has no pages"));
    }
    let values: Vec<Vec<(&[u8], Object)>> =
        ids.iter().map(|id| INHERITED.iter().filter_map(|k| Some((*k, inherited(pdf, *id, k)?))).collect()).collect();
    let mut seen = HashSet::new();
    let root = pdf.new_object_id();
    for (id, values) in ids.iter_mut().zip(values) {
        if !seen.insert(*id) {
            // The same page listed twice needs its own copy.
            let copy = pdf.get_object(*id).map_err(bad_pdf)?.clone();
            *id = pdf.add_object(copy);
        }
        let page = pdf.get_dictionary_mut(*id).map_err(bad_pdf)?;
        for (k, v) in values {
            page.set(k, v);
        }
        if !page.has(b"MediaBox") {
            page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
        }
        if !page.has(b"Resources") {
            page.set("Resources", Dictionary::new());
        }
        page.set("Type", "Page");
        page.set("Parent", root);
    }
    set_tree(pdf, root, &ids)?;
    Ok(ids)
}

pub fn set_tree(pdf: &mut Document, root: ObjectId, ids: &[ObjectId]) -> Result<()> {
    let kids: Vec<Object> = ids.iter().map(|i| Object::Reference(*i)).collect();
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => ids.len() as i64, "Kids" => kids }),
    );
    pdf.catalog_mut().map_err(bad_pdf)?.set("Pages", root);
    Ok(())
}

pub fn check_order(order: &[u32], total: usize) -> Result<Vec<usize>> {
    if order.is_empty() {
        return Err(ConvertError::InvalidOption("at least one page must remain".into()));
    }
    let mut seen = HashSet::new();
    order
        .iter()
        .map(|&n| {
            if n == 0 || n as usize > total {
                Err(ConvertError::InvalidOption(format!("page {n}: the document has {total} page(s)")))
            } else if !seen.insert(n) {
                Err(ConvertError::InvalidOption(format!("page {n} is repeated")))
            } else {
                Ok(n as usize - 1)
            }
        })
        .collect()
}

/// Leaves the pages of `order` (zero-based), in that order.
pub fn keep(pdf: &mut Document, order: &[usize]) -> Result<()> {
    let ids = flatten(pdf)?;
    if order.len() == ids.len() {
        // Nothing removed: tags, forms and everything else stay valid.
        let root = pdf.catalog().and_then(|c| c.get(b"Pages")).and_then(Object::as_reference).map_err(bad_pdf)?;
        let ids: Vec<ObjectId> = order.iter().map(|i| ids[*i]).collect();
        return set_tree(pdf, root, &ids);
    }
    resolve_names(pdf);
    *pdf = subset(pdf, &ids, order)?;
    Ok(())
}

pub fn rotate(pdf: &mut Document, page: ObjectId, degrees: i32) -> Result<()> {
    let now = rotation(pdf, page);
    let page = pdf.get_dictionary_mut(page).map_err(bad_pdf)?;
    page.set("Rotate", (now + i64::from(degrees)).rem_euclid(360));
    Ok(())
}

pub fn rotation(pdf: &Document, page: ObjectId) -> i64 {
    let value =
        pdf.get_dictionary(page).and_then(|p| p.get_deref(b"Rotate", pdf)).and_then(Object::as_float).unwrap_or(0.0);
    ((value / 90.0).round() as i64 * 90).rem_euclid(360)
}

/// New document with some pages of a flattened one and only what they use, so nothing of the pages
/// left out travels along.
pub fn subset(src: &Document, ids: &[ObjectId], order: &[usize]) -> Result<Document> {
    let chosen: Vec<ObjectId> = order.iter().map(|i| ids[*i]).collect();
    let mut out = Document::with_version(src.version.clone());
    out.max_id = src.max_id;
    let mut copier = Copier { src, banned: ids.iter().filter(|i| !chosen.contains(i)).copied().collect() };
    copier.ban_page_tree(ids);
    let mut catalog = dictionary! { "Type" => "Catalog" };
    let old = src.catalog().map_err(bad_pdf)?;
    for key in ["Lang", "ViewerPreferences", "OCProperties", "Version", "OutputIntents"] {
        if let Ok(v) = old.get(key.as_bytes()) {
            copier.copy(v, &mut out);
            catalog.set(key, v.clone());
        }
    }
    for id in &chosen {
        copier.copy(&Object::Reference(*id), &mut out);
        // Structure tags live in the document, which no longer has them.
        if let Ok(p) = out.get_dictionary_mut(*id) {
            p.remove(b"StructParents");
        }
    }
    if let Some(form) = form_of(src, &out, &chosen) {
        copier.copy(&Object::Dictionary(form.clone()), &mut out);
        catalog.set("AcroForm", form);
    }
    if let Ok(info) = src.trailer.get(b"Info") {
        copier.copy(info, &mut out);
        out.trailer.set("Info", info.clone());
    }
    let catalog = out.add_object(catalog);
    out.trailer.set("Root", catalog);
    let root = out.new_object_id();
    set_tree(&mut out, root, &chosen)?;
    for id in &chosen {
        out.get_dictionary_mut(*id).map_err(bad_pdf)?.set("Parent", root);
    }
    let alive: HashSet<ObjectId> = chosen.into_iter().collect();
    let items = outline(src).into_iter().filter_map(|i| i.pruned(&alive)).collect::<Vec<_>>();
    set_outline(&mut out, items)?;
    Ok(out)
}

struct Copier<'a> {
    src: &'a Document,
    banned: HashSet<ObjectId>,
}

impl Copier<'_> {
    fn ban_page_tree(&mut self, pages: &[ObjectId]) {
        for p in pages {
            if let Ok(parent) =
                self.src.get_dictionary(*p).and_then(|d| d.get(b"Parent")).and_then(Object::as_reference)
            {
                self.banned.insert(parent);
            }
        }
        for key in [&b"StructTreeRoot"[..], b"Outlines"] {
            if let Ok(id) = self.src.catalog().and_then(|c| c.get(key)).and_then(Object::as_reference) {
                self.banned.insert(id);
            }
        }
    }

    /// Copies everything reachable, keeping the ids. References to what is banned stay dangling,
    /// which the standard reads as null.
    fn copy(&self, from: &Object, out: &mut Document) {
        let mut stack = vec![from];
        while let Some(o) = stack.pop() {
            match o {
                Object::Reference(id) => {
                    if !self.banned.contains(id)
                        && !out.objects.contains_key(id)
                        && let Some(target) = self.src.objects.get(id)
                    {
                        // Dead weight pointing to who knows where.
                        out.objects.insert(*id, target.clone());
                        stack.push(target);
                    }
                }
                Object::Array(a) => stack.extend(a),
                Object::Dictionary(d) => stack.extend(d.iter().map(|x| x.1)),
                Object::Stream(s) => stack.extend(s.dict.iter().map(|x| x.1)),
                _ => {}
            }
        }
    }
}

/// Form dictionary with just the fields that have a widget on the pages kept.
fn form_of(src: &Document, out: &Document, pages: &[ObjectId]) -> Option<Dictionary> {
    let mut form = src.catalog().ok()?.get_deref(b"AcroForm", src).ok()?.as_dict().ok()?.clone();
    let root_of = |mut id: ObjectId| {
        for _ in 0..32 {
            match src.get_dictionary(id).and_then(|d| d.get(b"Parent")).and_then(Object::as_reference) {
                Ok(p) => id = p,
                Err(_) => break,
            }
        }
        id
    };
    let mut roots = Vec::new();
    for p in pages {
        let page = out.get_dictionary(*p).ok()?;
        let Ok(annots) = page.get_deref(b"Annots", out).and_then(Object::as_array) else { continue };
        for a in annots {
            let Ok(id) = a.as_reference() else { continue };
            let widget = src
                .get_dictionary(id)
                .is_ok_and(|d| d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|s| s == b"Widget"));
            if !widget {
                continue;
            }
            let id = root_of(id);
            if !roots.contains(&id) {
                roots.push(id);
            }
        }
    }
    if roots.is_empty() {
        return None;
    }
    // The calculation order would bring back fields that were left out.
    if let Ok(order) = form.get_deref(b"CO", src).and_then(Object::as_array) {
        let kept: Vec<Object> =
            order.iter().filter(|o| o.as_reference().is_ok_and(|id| roots.contains(&root_of(id)))).cloned().collect();
        form.set("CO", kept);
    }
    form.set("Fields", roots.into_iter().map(Object::Reference).collect::<Vec<_>>());
    form.remove(b"XFA");
    Some(form)
}

/// Replaces named destinations with explicit ones, which survive splitting and merging.
pub fn resolve_names(pdf: &mut Document) {
    let mut names: HashMap<Vec<u8>, Object> = HashMap::new();
    let target = |v: &Object| -> Option<Object> {
        let v = pdf.dereference(v).ok()?.1;
        match v {
            Object::Array(_) => Some(v.clone()),
            Object::Dictionary(d) => d.get_deref(b"D", pdf).ok().filter(|d| d.as_array().is_ok()).cloned(),
            _ => None,
        }
    };
    if let Ok(catalog) = pdf.catalog() {
        if let Ok(d) = catalog.get_deref(b"Dests", pdf).and_then(Object::as_dict) {
            names.extend(d.iter().filter_map(|(k, v)| Some((k.clone(), target(v)?))));
        }
        let tree = catalog.get_deref(b"Names", pdf).and_then(Object::as_dict).and_then(|n| n.get(b"Dests"));
        let mut stack: Vec<&Object> = tree.into_iter().collect();
        let mut budget = 200_000;
        while let Some(o) = stack.pop() {
            budget -= 1;
            let Ok(d) = pdf.dereference(o).map(|x| x.1).and_then(Object::as_dict) else { continue };
            if budget == 0 {
                break;
            }
            if let Ok(kids) = d.get_deref(b"Kids", pdf).and_then(Object::as_array) {
                stack.extend(kids);
            }
            if let Ok(pairs) = d.get_deref(b"Names", pdf).and_then(Object::as_array) {
                for p in pairs.as_chunks::<2>().0 {
                    if let (Ok(k), Some(v)) = (p[0].as_str(), target(&p[1])) {
                        names.insert(k.to_vec(), v);
                    }
                }
            }
        }
    }
    if names.is_empty() {
        return;
    }
    for o in pdf.objects.values_mut() {
        let mut stack = vec![o];
        while let Some(o) = stack.pop() {
            match o {
                Object::Array(a) => stack.extend(a),
                Object::Dictionary(d) => {
                    let go_to = d.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"GoTo");
                    for key in [&b"Dest"[..], b"D"] {
                        if key == b"D" && !go_to {
                            continue;
                        }
                        let name = match d.get(key) {
                            Ok(Object::String(s, _) | Object::Name(s)) => s.clone(),
                            _ => continue,
                        };
                        if let Some(v) = names.get(&name) {
                            d.set(key, v.clone());
                        }
                    }
                    stack.extend(d.iter_mut().map(|x| x.1));
                }
                _ => {}
            }
        }
    }
}

/// A bookmark, with its destination already explicit.
pub struct Item {
    pub title: Object,
    pub dest: Option<Object>,
    pub action: Option<Object>,
    pub kids: Vec<Item>,
}

impl Item {
    pub fn page(&self) -> Option<ObjectId> {
        self.dest.as_ref()?.as_array().ok()?.first()?.as_reference().ok()
    }

    /// Without what points to missing pages.
    pub fn pruned(mut self, alive: &HashSet<ObjectId>) -> Option<Item> {
        self.kids = self.kids.into_iter().filter_map(|k| k.pruned(alive)).collect();
        let lives = self.page().is_some_and(|p| alive.contains(&p)) || self.action.is_some();
        if !lives {
            if self.kids.is_empty() {
                return None;
            }
            self.dest = self.kids[0].dest.clone();
        }
        Some(self)
    }
}

pub fn outline(pdf: &Document) -> Vec<Item> {
    let root = pdf.catalog().and_then(|c| c.get_deref(b"Outlines", pdf)).and_then(Object::as_dict);
    let mut seen = HashSet::new();
    root.map(|r| siblings(pdf, r, 0, &mut seen)).unwrap_or_default()
}

fn siblings(pdf: &Document, parent: &Dictionary, depth: u8, seen: &mut HashSet<ObjectId>) -> Vec<Item> {
    let mut out = Vec::new();
    let mut next = parent.get(b"First").and_then(Object::as_reference).ok();
    while let Some(id) = next {
        // Broken files may link bookmarks in a circle.
        if depth > 40 || !seen.insert(id) {
            break;
        }
        let Ok(d) = pdf.get_dictionary(id) else { break };
        let action = d.get_deref(b"A", pdf).and_then(Object::as_dict).ok();
        let kind = action.and_then(|a| a.get(b"S").and_then(Object::as_name).ok());
        let dest = d
            .get_deref(b"Dest", pdf)
            .ok()
            .or_else(|| action.filter(|_| kind == Some(b"GoTo")).and_then(|a| a.get_deref(b"D", pdf).ok()));
        // Links to the web are kept; scripts and launching programs are not.
        let action = action.filter(|_| kind == Some(b"URI")).map(|a| Object::Dictionary(a.clone()));
        out.push(Item {
            title: d.get_deref(b"Title", pdf).cloned().unwrap_or_else(|_| Object::string_literal("")),
            dest: dest.filter(|d| d.as_array().is_ok()).cloned(),
            action,
            kids: siblings(pdf, d, depth + 1, seen),
        });
        next = d.get(b"Next").and_then(Object::as_reference).ok();
    }
    out
}

pub fn set_outline(pdf: &mut Document, items: Vec<Item>) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let root = pdf.new_object_id();
    let count = items.len() as i64;
    let (first, last) = write_items(pdf, items, root);
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Outlines", "First" => first, "Last" => last, "Count" => count }),
    );
    pdf.catalog_mut().map_err(bad_pdf)?.set("Outlines", root);
    Ok(())
}

/// `items` is never empty.
fn write_items(pdf: &mut Document, items: Vec<Item>, parent: ObjectId) -> (ObjectId, ObjectId) {
    let ids: Vec<ObjectId> = items.iter().map(|_| pdf.new_object_id()).collect();
    for (n, item) in items.into_iter().enumerate() {
        let mut d = dictionary! { "Title" => item.title, "Parent" => parent };
        if let Some(v) = item.dest {
            d.set("Dest", v);
        } else if let Some(a) = item.action {
            d.set("A", a);
        }
        if n > 0 {
            d.set("Prev", ids[n - 1]);
        }
        if n + 1 < ids.len() {
            d.set("Next", ids[n + 1]);
        }
        if !item.kids.is_empty() {
            // Negative: shown folded.
            d.set("Count", -(item.kids.len() as i64));
            let (first, last) = write_items(pdf, item.kids, ids[n]);
            d.set("First", first);
            d.set("Last", last);
        }
        pdf.objects.insert(ids[n], Object::Dictionary(d));
    }
    (ids[0], ids[ids.len() - 1])
}
