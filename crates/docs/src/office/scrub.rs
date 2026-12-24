//! Makes the private copy that Office opens, without links that would call home when opened.
use crate::readers::{data_image, html as reader, local_image};
use crate::util::{decode_text, esc, html_charset, invalid, read_file};
use byfiles_core::Result;
use html5ever::serialize::{SerializeOpts, serialize};
use html5ever::tendril::{StrTendril, TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Copies `input` to `output`, a short path in a temporary folder.
pub fn copy(input: &Path, format: &str, output: &Path) -> Result<()> {
    let format = if matches!(format, "doc" | "xls") { real_format(input, format)? } else { format };
    match format {
        "docx" | "pptx" | "xlsx" => ooxml(input, output),
        "rtf" => {
            let mut data = read_file(input)?;
            // A template address in an RTF is fetched on opening: rename the group.
            const TEMPLATE: &[u8] = br"\template";
            for i in 0..data.len().saturating_sub(TEMPLATE.len()) {
                if data[i..].starts_with(TEMPLATE) {
                    data[i + TEMPLATE.len() - 1] = b'x';
                }
            }
            Ok(fs::write(output, data)?)
        }
        "html" => html(input, output),
        _ => {
            // Not fs::copy: that would carry over the read-only attribute.
            Ok(fs::write(output, read_file(input)?)?)
        }
    }
}

/// Many programs export web pages, RTF or new formats under the old extensions.
fn real_format<'a>(input: &Path, format: &'a str) -> Result<&'a str> {
    let mut head = Vec::new();
    File::open(input)?.take(4096).read_to_end(&mut head)?;
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&head).trim_ascii_start();
    if text.starts_with(b"{\\rtf") {
        return Ok("rtf");
    }
    if text.starts_with(b"<") && !text.starts_with(b"<?xml") {
        return Ok("html");
    }
    if head.starts_with(b"PK") && zip::ZipArchive::new(File::open(input)?).is_ok() {
        return Ok("docx");
    }
    // Excel takes anything for text; versions before 97 start with this record.
    let known = head.starts_with(b"\xD0\xCF\x11\xE0") || head.starts_with(b"\x09");
    if format == "xls" && !known && head.iter().any(|b| *b < 9) && !head.starts_with(b"\xFF\xFE") {
        return Err(invalid("not an Excel file"));
    }
    Ok(format)
}

const LINKED: [&str; 8] = ["attachedTemplate", "image", "frame", "subDocument", "oleObject", "video", "audio", "media"];

fn is_remote(target: &str) -> bool {
    let t = target.trim().to_ascii_lowercase().replace('\\', "/");
    let file = t.strip_prefix("file:");
    file.is_some_and(|f| f.starts_with("//") && !(f.starts_with("///") && !f[3..].starts_with('/')))
        || t.starts_with("//")
        || (file.is_none() && t.contains("://"))
}

/// Points remote templates and linked media to a file that does not exist.
fn clean_rels(text: &str) -> Option<String> {
    let xml = crate::util::parse_xml(text).ok()?;
    let mut out = text.to_string();
    let mut changed = false;
    // From the end, so earlier positions stay valid.
    let nodes: Vec<_> = xml.descendants().filter(|n| n.attribute("TargetMode") == Some("External")).collect();
    for n in nodes.iter().rev() {
        let kind = n.attribute("Type").unwrap_or("");
        let Some(target) = n.attribute_node("Target") else { continue };
        if LINKED.iter().any(|l| kind.ends_with(&format!("/{l}"))) && is_remote(target.value()) {
            let whole = &text[target.range()];
            let quote = if whole.ends_with('\'') { '\'' } else { '"' };
            out.replace_range(target.range(), &format!("Target={quote}file:///C:/byfiles-blocked{quote}"));
            changed = true;
        }
    }
    changed.then_some(out)
}

fn ooxml(input: &Path, output: &Path) -> Result<()> {
    let plain = || -> Result<()> { Ok(fs::write(output, read_file(input)?)?) };
    // Encrypted or damaged: Office decides.
    let Ok(mut zip) = zip::ZipArchive::new(File::open(input)?) else { return plain() };
    let mut cleaned = Vec::new();
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index(i) else { continue };
        let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
        if !name.ends_with(".rels") {
            continue;
        }
        let mut data = Vec::new();
        entry.take(16 << 20).read_to_end(&mut data).map_err(invalid)?;
        if let Some(text) = clean_rels(&decode_text(&data, None)) {
            cleaned.push((name, text));
        }
    }
    if cleaned.is_empty() {
        return plain();
    }
    let mut out = ZipWriter::new(File::create(output)?);
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(invalid)?;
        let name = entry.name().map_err(invalid)?.into_owned();
        match cleaned.iter().find(|c| c.0 == name) {
            Some((name, text)) => {
                out.start_file(name, SimpleFileOptions::default()).map_err(invalid)?;
                out.write_all(text.as_bytes())?;
            }
            None => out.raw_copy_file(entry).map_err(invalid)?,
        }
    }
    out.finish().map_err(invalid)?;
    Ok(())
}

/// Leaves only what is local: scripts, frames and remote addresses go; pictures next to the page
/// are copied beside the clean version.
fn html(input: &Path, output: &Path) -> Result<()> {
    let data = read_file(input)?;
    let text = decode_text(&data, html_charset(&data).as_deref());
    let dom = html5ever::parse_document(RcDom::default(), Default::default()).one(text.as_str());
    let from = input.parent().unwrap_or(Path::new("."));
    let to = output.parent().unwrap_or(Path::new("."));
    let mut pictures = 0;
    let mut stack = vec![dom.document.clone()];
    while let Some(node) = stack.pop() {
        node.children.borrow_mut().retain(|c| !is_banned(c));
        for child in node.children.borrow().iter() {
            clean_node(child, from, to, &mut pictures);
            stack.push(child.clone());
        }
    }
    let mut body = Vec::new();
    let root: SerializableHandle = dom.document.clone().into();
    serialize(&mut body, &root, SerializeOpts::default())?;
    // The mark settles the encoding whatever the page declares.
    let mut out = b"\xEF\xBB\xBF".to_vec();
    out.extend(body);
    Ok(fs::write(output, out)?)
}

fn is_banned(n: &Handle) -> bool {
    match reader::tag(n).as_deref() {
        Some(
            "script" | "iframe" | "frame" | "frameset" | "object" | "embed" | "applet" | "base" | "link" | "audio"
            | "video" | "source" | "bgsound" | "noscript" | "xml",
        ) => true,
        // Declares an encoding that no longer applies, or redirects.
        Some("meta") => true,
        Some(name) => name.contains(':') && !name.starts_with("o:"),
        // Conditional comments are markup for Word.
        None => matches!(n.data, NodeData::Comment { .. } | NodeData::ProcessingInstruction { .. }),
    }
}

fn clean_node(n: &Handle, from: &Path, to: &Path, pictures: &mut usize) {
    if reader::tag(n).as_deref() == Some("style") {
        for c in n.children.borrow().iter() {
            if let NodeData::Text { contents } = &c.data {
                let css = clean_css(&contents.borrow());
                *contents.borrow_mut() = StrTendril::from(css);
            }
        }
    }
    let is_image = reader::tag(n).as_deref() == Some("img");
    let NodeData::Element { attrs, .. } = &n.data else { return };
    attrs.borrow_mut().retain_mut(|a| {
        let name = a.name.local.to_string();
        match name.as_str() {
            "src" if is_image => {
                let src = a.value.trim().to_string();
                let copied = data_image(&src).map(|d| (d.0.to_vec(), d.1)).or_else(|| {
                    let data = fs::read(local_image(from, &src)?).ok()?;
                    let kind = crate::model::sniff_image(&data)?;
                    Some((data, kind))
                });
                let Some((data, kind)) = copied else { return false };
                *pictures += 1;
                let file = format!("img{pictures}.{}", crate::writers::image_ext(kind));
                if fs::write(to.join(&file), data).is_err() {
                    return false;
                }
                a.value = StrTendril::from(file);
                true
            }
            "style" => {
                a.value = StrTendril::from(clean_css(&a.value));
                true
            }
            "href" => crate::model::safe_link(&a.value).is_some() || a.value.starts_with('#'),
            "src" | "srcset" | "background" | "data" | "poster" | "lowsrc" | "dynsrc" | "action" | "longdesc"
            | "ping" => false,
            _ => !name.starts_with("on") && !name.contains(':'),
        }
    });
}

/// Removes imports and every `url(...)`.
fn clean_css(css: &str) -> String {
    // A backslash can spell `url` in disguise.
    let css = css.replace('\\', "");
    let mut out = String::with_capacity(css.len());
    let mut rest = css.as_str();
    loop {
        let lower = rest.to_ascii_lowercase();
        let next = [("@import", ';'), ("url(", ')'), ("src(", ')'), ("image-set(", ')')]
            .into_iter()
            .filter_map(|(k, end)| lower.find(k).map(|at| (at, end)))
            .min();
        let Some((at, end)) = next else { break };
        out.push_str(&rest[..at]);
        rest = rest[at..].find(end).map_or("", |e| &rest[at + e + 1..]);
        if end == ')' {
            out.push_str("none");
        }
    }
    out.push_str(rest);
    out
}

/// Turns the page Word writes, with its folder of pictures, into a single file.
pub fn inline_pictures(page: &Path) -> Result<String> {
    let text = decode_text(&read_file(page)?, None);
    let folder = page.parent().unwrap_or(Path::new("."));
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("src=\"") {
        let start = at + 5;
        let Some(len) = rest[start..].find('"') else { break };
        let src = &rest[start..start + len];
        out.push_str(&rest[..start]);
        match crate::readers::load_local(folder, &src.replace("&amp;", "&")) {
            Some((data, kind)) => {
                let img = crate::model::Image { data: Some(data), kind, ..Default::default() };
                out.push_str(&crate::writers::html::data_uri(&img).unwrap_or_default());
            }
            None => out.push_str(&esc(src)),
        }
        rest = &rest[start + len..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_and_links() {
        let css = clean_css("@import 'http://a/b.css'; p{background:URL(http://x/y.png);color:red} q{b:u\\rl(z)}");
        assert!(!css.contains("http") && css.contains("color:red") && !css.contains("url("), "{css}");
        for t in ["http://a/b", r"\\host\x", "//host/x", "file://host/x", r"file://\\host\x"] {
            assert!(is_remote(t), "{t}");
        }
        assert!(!is_remote("file:///C:/a.png") && !is_remote("media/a.png"));
        let rels = r#"<Relationships><Relationship Id="a" Type="x/attachedTemplate" Target="http://evil/t.dotm" TargetMode="External"/><Relationship Id="b" Type="x/hyperlink" Target="http://ok/" TargetMode="External"/></Relationships>"#;
        let out = clean_rels(rels).unwrap();
        assert!(!out.contains("evil") && out.contains("http://ok/"));
    }
}
