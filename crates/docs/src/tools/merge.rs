use super::pages::{Item, flatten, outline, resolve_names, set_outline, set_tree};
use super::protect::Protection;
use super::{Input, bad_pdf, load_from};
use crate::DocsConfig;
use byfiles_core::{ConvertError, JobCtx, OutputPlan, PdfToolRequest, Result};
use lopdf::{Dictionary, Document, Object, dictionary, text_string};
use std::collections::HashSet;

/// One bookmark per file, with the file's own ones inside.
pub fn run(cfg: &DocsConfig, req: &PdfToolRequest, ctx: &JobCtx) -> Result<(Document, Option<Protection>)> {
    let inputs = &req.inputs;
    if inputs.len() < 2 {
        return Err(ConvertError::InvalidOption("choose at least two files to merge".into()));
    }
    let mut out = Document::with_version("1.7");
    let mut protection = None;
    let mut pages = Vec::new();
    let mut items = Vec::new();
    let (mut groups, mut hidden, mut order) = (Vec::new(), Vec::new(), Vec::new());
    let mut form = Form::default();
    for (n, path) in inputs.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.9 * n as f32 / inputs.len() as f32, "converting");
        let input = Input::editable(cfg, path, req.password_for(n))?;
        let mut pdf = load_from(&input.doc)?;
        protection = protection.or(input.protection);
        pdf.renumber_objects_with(out.max_id + 1);
        let ids = flatten(&mut pdf)?;
        resolve_names(&mut pdf);
        for id in &ids {
            if let Ok(p) = pdf.get_dictionary_mut(*id) {
                p.remove(b"StructParents");
            }
        }
        items.push(Item {
            title: text_string(&OutputPlan::stem(path)),
            dest: Some(Object::Array(vec![ids[0].into(), "Fit".into()])),
            action: None,
            kids: outline(&pdf),
        });
        // Layers hidden in a file must stay hidden.
        if let Ok(layers) = pdf.catalog().and_then(|c| c.get_deref(b"OCProperties", &pdf)).and_then(Object::as_dict) {
            let list =
                |d: &Dictionary, k: &[u8]| d.get_deref(k, &pdf).and_then(Object::as_array).cloned().unwrap_or_default();
            groups.extend(list(layers, b"OCGs"));
            if let Ok(d) = layers.get_deref(b"D", &pdf).and_then(Object::as_dict) {
                hidden.extend(list(d, b"OFF"));
                order.extend(list(d, b"Order"));
            }
        }
        form.add(&mut pdf, n);
        if n == 0
            && let Ok(info) = pdf.trailer.get(b"Info")
        {
            out.trailer.set("Info", info.clone());
        }
        pages.extend(ids);
        out.max_id = pdf.max_id;
        out.objects.extend(pdf.objects);
    }
    let mut catalog = dictionary! { "Type" => "Catalog" };
    if !groups.is_empty() {
        catalog.set(
            "OCProperties",
            dictionary! { "OCGs" => groups, "D" => dictionary! { "OFF" => hidden, "Order" => order } },
        );
    }
    if let Some(form) = form.finish() {
        catalog.set("AcroForm", form);
    }
    let catalog = out.add_object(catalog);
    out.trailer.set("Root", catalog);
    let root = out.new_object_id();
    set_tree(&mut out, root, &pages)?;
    for id in &pages {
        out.get_dictionary_mut(*id).map_err(bad_pdf)?.set("Parent", root);
    }
    set_outline(&mut out, items)?;
    // The catalogs, trees and tags of the originals.
    out.prune_objects();
    Ok((out, protection))
}

#[derive(Default)]
struct Form {
    fields: Vec<Object>,
    names: HashSet<Vec<u8>>,
    base: Option<Dictionary>,
    fonts: Dictionary,
}

impl Form {
    fn add(&mut self, pdf: &mut Document, n: usize) {
        let Ok(form) = pdf.catalog().and_then(|c| c.get_deref(b"AcroForm", pdf)).and_then(Object::as_dict).cloned()
        else {
            return;
        };
        let fields = form.get_deref(b"Fields", pdf).and_then(Object::as_array).cloned().unwrap_or_default();
        for f in fields {
            // Fields of the same name share their value: rename those of later files.
            if let Ok(id) = f.as_reference()
                && let Ok(d) = pdf.get_dictionary_mut(id)
                && let Ok(name) = d.get(b"T").and_then(Object::as_str).map(<[u8]>::to_vec)
                && !self.names.insert(name.clone())
            {
                let text = lopdf::decode_text_string(&Object::string_literal(name)).unwrap_or_default();
                d.set("T", text_string(&format!("{text}_{}", n + 1)));
            }
            self.fields.push(f);
        }
        if let Ok(fonts) = form
            .get_deref(b"DR", pdf)
            .and_then(Object::as_dict)
            .and_then(|r| r.get_deref(b"Font", pdf))
            .and_then(Object::as_dict)
        {
            for (k, v) in fonts.iter() {
                if !self.fonts.has(k) {
                    self.fonts.set(k.clone(), v.clone());
                }
            }
        }
        self.base.get_or_insert(form);
    }

    fn finish(self) -> Option<Dictionary> {
        let mut form = self.base.filter(|_| !self.fields.is_empty())?;
        form.set("Fields", self.fields);
        form.set("DR", dictionary! { "Font" => self.fonts });
        form.remove(b"XFA");
        form.remove(b"SigFlags");
        Some(form)
    }
}
