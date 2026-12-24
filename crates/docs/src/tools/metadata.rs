//! Title, author and the rest, kept the same in the two places where a PDF stores them.
use super::bad_pdf;
use crate::util::{decode_text, esc, parse_xml};
use byfiles_core::{ConvertError, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary, text_string};
use std::collections::HashSet;

const DC: &str = "http://purl.org/dc/elements/1.1/";
const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// Title, author, subject and keywords.
pub type Values = [Option<String>; 4];

const KEYS: [&str; 4] = ["Title", "Author", "Subject", "Keywords"];

pub fn run(pdf: &mut Document, values: Values, clear: bool) -> Result<()> {
    if !clear && values.iter().all(Option::is_none) {
        return Err(ConvertError::InvalidOption("there is nothing to change".into()));
    }
    let values = values
        .map(|v| v.map(|v| v.chars().filter(|c| !c.is_control() || *c == '\n').collect::<String>().trim().to_string()));
    let old = pdf.trailer.get(b"Info").and_then(|i| pdf.dereference(i)).and_then(|i| i.1.as_dict()).cloned();
    let mut info = if clear { Dictionary::new() } else { old.unwrap_or_default() };
    for (key, value) in KEYS.iter().zip(&values) {
        match value.as_deref() {
            None => {}
            Some("") => {
                info.remove(key.as_bytes());
            }
            Some(v) => info.set(*key, text_string(v)),
        }
    }
    if clear {
        forget(pdf);
    } else if let Ok(Object::Stream(s)) = pdf.catalog().and_then(|c| c.get_deref(b"Metadata", pdf)) {
        // Damaged or unreadable metadata would contradict the new one: it goes.
        let new = s.get_plain_content().ok().and_then(|d| edit_xmp(&decode_text(&d, None), &values));
        let new = new.map(|xml| {
            let dict = dictionary! { "Type" => "Metadata", "Subtype" => "XML" };
            // Other programs look for it without decompressing.
            pdf.add_object(Stream::new(dict, xml.into_bytes()).with_compression(false))
        });
        let catalog = pdf.catalog_mut().map_err(bad_pdf)?;
        match new {
            Some(id) => catalog.set("Metadata", id),
            None => {
                catalog.remove(b"Metadata");
            }
        }
    }
    pdf.trailer.remove(b"Info");
    if !info.is_empty() {
        let id = pdf.add_object(info);
        pdf.trailer.set("Info", id);
    }
    // The values replaced would still be in the file.
    pdf.prune_objects();
    Ok(())
}

/// Metadata may hang from any object, pictures included.
fn forget(pdf: &mut Document) {
    // A font or a layer may be called "Metadata" too: only streams of that type count.
    let is_metadata = |o: &Object| {
        o.as_stream().is_ok_and(|s| {
            s.dict.has_type(b"Metadata") || s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|t| t == b"XML")
        })
    };
    let streams: HashSet<ObjectId> = pdf.objects.iter().filter(|(_, o)| is_metadata(o)).map(|(id, _)| *id).collect();
    for o in pdf.objects.values_mut() {
        let mut stack = vec![o];
        while let Some(o) = stack.pop() {
            let d = match o {
                Object::Dictionary(d) => d,
                Object::Stream(s) => &mut s.dict,
                Object::Array(a) => {
                    stack.extend(a);
                    continue;
                }
                _ => continue,
            };
            if d.get(b"Metadata").and_then(Object::as_reference).is_ok_and(|id| streams.contains(&id)) {
                d.remove(b"Metadata");
            }
            for key in ["PieceInfo", "LastModified"] {
                d.remove(key.as_bytes());
            }
            stack.extend(d.iter_mut().map(|x| x.1));
        }
    }
}

/// Changes only these properties. None if it cannot be read.
fn edit_xmp(xml: &str, values: &Values) -> Option<String> {
    let doc = parse_xml(xml.trim_start_matches('\u{feff}')).ok()?;
    let xml = doc.input_text();
    let rdf = doc.descendants().find(|n| n.has_tag_name((RDF, "RDF")))?;
    let names: [&[(&str, &str)]; 4] =
        [&[(DC, "title")], &[(DC, "creator")], &[(DC, "description")], &[(PDF, "Keywords"), (DC, "subject")]];
    let mut cuts = Vec::new();
    let mut new = String::new();
    for ((names, value), index) in names.iter().zip(values).zip(0..) {
        let Some(value) = value else { continue };
        for d in rdf.children().filter(|n| n.has_tag_name((RDF, "Description"))) {
            let own = |ns: Option<&str>, name: &str| names.iter().any(|n| Some(n.0) == ns && n.1 == name);
            cuts.extend(
                d.children()
                    .filter(|c| c.is_element() && own(c.tag_name().namespace(), c.tag_name().name()))
                    .map(|c| c.range()),
            );
            cuts.extend(d.attributes().filter(|a| own(a.namespace(), a.name())).map(|a| a.range()));
        }
        if value.is_empty() {
            continue;
        }
        let v = esc(value);
        let plain =
            |tag: &str| format!("<dc:{tag}><rdf:Alt><rdf:li xml:lang=\"x-default\">{v}</rdf:li></rdf:Alt></dc:{tag}>");
        new += &match index {
            0 => plain("title"),
            1 => format!("<dc:creator><rdf:Seq><rdf:li>{v}</rdf:li></rdf:Seq></dc:creator>"),
            2 => plain("description"),
            _ => {
                let words = value.split([',', ';']).map(str::trim).filter(|w| !w.is_empty());
                let list: String = words.map(|w| format!("<rdf:li>{}</rdf:li>", esc(w))).collect();
                format!("<pdf:Keywords>{v}</pdf:Keywords><dc:subject><rdf:Bag>{list}</rdf:Bag></dc:subject>")
            }
        };
    }
    let mut out = xml.to_string();
    if !new.is_empty() {
        let end = xml[rdf.range()].rfind("</").map(|e| e + rdf.range().start)?;
        let block = format!(
            "<rdf:Description xmlns:rdf=\"{RDF}\" xmlns:dc=\"{DC}\" xmlns:pdf=\"{PDF}\" rdf:about=\"\">{new}</rdf:Description>"
        );
        out.insert_str(end, &block);
    }
    // The cuts come before the insertion; from the end, so that positions stay valid.
    cuts.sort_by_key(|c| std::cmp::Reverse(c.start));
    for c in cuts {
        out.replace_range(c, "");
    }
    parse_xml(&out).is_ok().then_some(out)
}
