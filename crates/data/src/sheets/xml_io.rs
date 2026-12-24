//! XML as nested values: attributes are "@name", text beside them is "#text", and repeated
//! elements become a list. Only the five predefined entities and character references are
//! resolved; a document type is skipped, so nothing external is ever loaded or expanded.
use super::text;
use super::tree::ATTRIBUTE;
use byfiles_core::{ConvertError, Result};
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use serde_json::{Map, Value};
use std::io::{self, Write};

const TEXT: &str = "#text";
/// Deeper documents would not load again as JSON or YAML.
const MAX_DEPTH: usize = 100;

pub fn decode(bytes: &[u8]) -> String {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
    let declaration = start.trim_start().strip_prefix("<?xml").and_then(|s| s.split_once("?>")).map(|d| d.0);
    let label = declaration.and_then(|d| d.split_once("encoding")).and_then(|(_, rest)| {
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split(quote).next()
    });
    text::decode_as(bytes, label)
}

struct Node {
    name: String,
    fields: Map<String, Value>,
    text: String,
}

pub fn parse(source: &str) -> Result<Value> {
    let mut reader = Reader::from_str(source.trim_start_matches('\u{feff}'));
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<(String, Value)> = None;
    loop {
        match reader.read_event().map_err(invalid)? {
            Event::Start(tag) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(ConvertError::InvalidInput(format!("more than {MAX_DEPTH} nested elements")));
                }
                if stack.is_empty() && root.is_some() {
                    return Err(ConvertError::InvalidInput("more than one root element".into()));
                }
                stack.push(open(&tag)?);
            }
            Event::End(_) => {
                let Some(node) = stack.pop() else { continue };
                let (name, value) = close(node);
                match stack.last_mut() {
                    Some(parent) => append(&mut parent.fields, name, value),
                    None => root = Some((name, value)),
                }
            }
            Event::Text(t) => push(&mut stack, &t.xml10_content()),
            Event::CData(t) => push(&mut stack, &t.xml10_content()),
            Event::GeneralRef(entity) => {
                let name = entity.xml10_content();
                match entity.resolve_char_ref().map_err(invalid)? {
                    Some(c) => push(&mut stack, c.encode_utf8(&mut [0; 4])),
                    None => match resolve_xml_entity(&name) {
                        Some(known) => push(&mut stack, known),
                        None => return Err(ConvertError::Unsupported(format!("XML entity &{name};"))),
                    },
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if let Some(node) = stack.last() {
        return Err(ConvertError::InvalidInput(format!("<{}> is not closed", node.name)));
    }
    let (name, value) = root.ok_or_else(|| ConvertError::InvalidInput("no XML element found".into()))?;
    Ok(Value::Object(Map::from_iter([(name, value)])))
}

fn invalid(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::InvalidInput(e.to_string())
}

fn push(stack: &mut [Node], text: &str) {
    if let Some(node) = stack.last_mut() {
        node.text.push_str(text);
    }
}

fn open(tag: &BytesStart) -> Result<Node> {
    let mut fields = Map::new();
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(invalid)?;
        let value = attribute.normalized_value(XmlVersion::Implicit1_0).map_err(invalid)?;
        fields.insert(format!("{ATTRIBUTE}{}", attribute.key.as_ref()), Value::String(value.into_owned()));
    }
    Ok(Node { name: tag.name().as_ref().to_string(), fields, text: String::new() })
}

fn close(node: Node) -> (String, Value) {
    let Node { name, mut fields, text } = node;
    // Between child elements, spaces are only indentation.
    let has_children = fields.keys().any(|k| !k.starts_with(ATTRIBUTE));
    let text = if has_children || text.trim().is_empty() { text.trim() } else { &text };
    let value = if fields.is_empty() {
        if text.is_empty() { Value::Null } else { Value::String(text.into()) }
    } else {
        if !text.is_empty() {
            fields.insert(TEXT.into(), Value::String(text.into()));
        }
        Value::Object(fields)
    };
    (name, value)
}

fn append(fields: &mut Map<String, Value>, name: String, value: Value) {
    match fields.get_mut(&name) {
        // Only this function builds lists, so a list always means a repeated element.
        Some(Value::Array(items)) => items.push(value),
        Some(first) => {
            let previous = first.take();
            *first = Value::Array(vec![previous, value]);
        }
        None => {
            fields.insert(name, value);
        }
    }
}

pub fn write(out: &mut impl Write, value: &Value) -> io::Result<()> {
    out.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")?;
    match value {
        Value::Object(map) if map.len() == 1 && is_root(map) => {
            for (name, child) in map {
                element(out, name, child, 0)?;
            }
            Ok(())
        }
        other => element(out, "root", other, 0),
    }
}

fn is_root(map: &Map<String, Value>) -> bool {
    map.iter().all(|(k, v)| !v.is_array() && !k.starts_with(ATTRIBUTE) && k != TEXT)
}

fn element(out: &mut impl Write, name: &str, value: &Value, depth: usize) -> io::Result<()> {
    let tag = element_name(name);
    let indent = "  ".repeat(depth);
    match value {
        Value::Null => writeln!(out, "{indent}<{tag}/>"),
        Value::Array(items) => {
            // A list without a name of its own: the root, or a list directly inside another.
            writeln!(out, "{indent}<{tag}>")?;
            for item in items {
                element(out, "item", item, depth + 1)?;
            }
            writeln!(out, "{indent}</{tag}>")
        }
        Value::Object(map) => {
            write!(out, "{indent}<{tag}")?;
            let mut children = Vec::new();
            for (key, child) in map {
                match key.strip_prefix(ATTRIBUTE).filter(|_| !child.is_array() && !child.is_object()) {
                    Some(attribute) => {
                        write!(out, " {}=\"{}\"", element_name(attribute), escape(&scalar(child), true))?
                    }
                    None => children.push((key, child)),
                }
            }
            match children.as_slice() {
                [] => return writeln!(out, "/>"),
                [(key, text)] if *key == TEXT && !text.is_array() && !text.is_object() => {
                    return writeln!(out, ">{}</{tag}>", escape(&scalar(text), false));
                }
                _ => writeln!(out, ">")?,
            }
            for (key, child) in children {
                match child {
                    Value::Array(items) if items.is_empty() => element(out, key, &Value::Null, depth + 1)?,
                    Value::Array(items) => {
                        for item in items {
                            element(out, key, item, depth + 1)?;
                        }
                    }
                    text if key == TEXT && !text.is_object() => {
                        writeln!(out, "{indent}  {}", escape(&scalar(text), false))?;
                    }
                    child => element(out, key, child, depth + 1)?,
                }
            }
            writeln!(out, "{indent}</{tag}>")
        }
        value => writeln!(out, "{indent}<{tag}>{}</{tag}>", escape(&scalar(value), false)),
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// XML 1.0 has no way to write most control characters.
fn escape(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' | '\t' if attribute => out.push_str(&format!("&#{};", c as u32)),
            '\r' => out.push_str("&#13;"),
            '\n' | '\t' => out.push(c),
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// "Código postal" -> "Código_postal". Accents are valid in XML names, spaces are not.
fn element_name(key: &str) -> String {
    let mut name: String =
        key.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') { c } else { '_' }).collect();
    if !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        name.insert(0, '_');
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn to_xml(value: &Value) -> String {
        let mut out = Vec::new();
        write(&mut out, value).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn structure_survives_both_ways() {
        let value = json!({"tienda": {"@id": "7", "nombre": "Ñandú & <Cía>", "libro": [
            {"@isbn": "001", "#text": "Uno"}, {"título": "Dos", "vacío": null}], "nota": "a\nb"}});
        assert_eq!(parse(&to_xml(&value)).unwrap(), value);
    }

    #[test]
    fn no_entities_are_expanded() {
        let external = r#"<!DOCTYPE a [<!ENTITY x SYSTEM "file:///c:/windows/win.ini">]><a>&x;</a>"#;
        assert!(matches!(parse(external), Err(ConvertError::Unsupported(_))));
        let inside = r#"<!DOCTYPE a [<!ENTITY x "boom">]><a b="&x;"/>"#;
        assert!(parse(inside).is_err());
        assert_eq!(parse("<a>&lt;&#241;&#xf1;&amp;</a>").unwrap(), json!({"a": "<ññ&"}));
    }

    #[test]
    fn malformed_input_is_an_error() {
        for bad in ["", "hola", "<a>", "<a></b>", "<a/><b/>", "<a b=c/>", "</a>", "<a b='1' b='2'/>"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse(&"<a>".repeat(100_000)).is_err());
    }

    #[test]
    fn awkward_keys_and_lists() {
        assert_eq!(
            to_xml(&json!({"1 año": [1, [2, 3]], "x": []})).lines().skip(1).collect::<String>(),
            "<root>  <_1_año>1</_1_año>  <_1_año>    <item>2</item>    <item>3</item>  </_1_año>  <x/></root>"
        );
        assert!(to_xml(&json!({"a": "\u{0}"})).contains('\u{fffd}'));
    }

    #[test]
    fn honours_the_declared_encoding() {
        let bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>a\xF1o</a>";
        assert_eq!(parse(&decode(bytes)).unwrap(), json!({"a": "año"}));
    }
}
