//! Drawing over existing pages, upright as the reader sees them.
use super::content::guards;
use super::font::Font;
use super::pages::{flatten, rotation};
use super::{JobCtxPart, bad_pdf};
use byfiles_core::{ConvertError, Result, WatermarkPosition};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

/// Visible area of a page: origin at the bottom left corner as displayed.
pub struct Area {
    pub width: f32,
    pub height: f32,
    /// From this area to the page's own coordinates.
    pub matrix: [f32; 6],
}

fn rect(pdf: &Document, page: ObjectId, key: &[u8]) -> Option<[f32; 4]> {
    let a = pdf.get_dictionary(page).ok()?.get_deref(key, pdf).ok()?.as_array().ok()?;
    let v: Vec<f32> = a.iter().filter_map(|o| pdf.dereference(o).ok()?.1.as_float().ok()).collect();
    let [x0, y0, x1, y1] = v.try_into().ok()?;
    let r = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
    (r[2] - r[0] > 1.0 && r[3] - r[1] > 1.0).then_some(r)
}

/// `extra` adds clockwise quarter turns to those of the page.
pub fn area(pdf: &Document, page: ObjectId, extra: u8) -> Area {
    let media = rect(pdf, page, b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let crop = rect(pdf, page, b"CropBox").unwrap_or(media);
    let both = [crop[0].max(media[0]), crop[1].max(media[1]), crop[2].min(media[2]), crop[3].min(media[3])];
    let b = if both[2] - both[0] > 1.0 && both[3] - both[1] > 1.0 { both } else { media };
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let turns = (rotation(pdf, page) / 90 + i64::from(extra)) % 4;
    let (width, height) = if turns % 2 == 0 { (w, h) } else { (h, w) };
    let matrix = match turns {
        0 => [1.0, 0.0, 0.0, 1.0, b[0], b[1]],
        1 => [0.0, 1.0, -1.0, 0.0, b[2], b[1]],
        2 => [-1.0, 0.0, 0.0, -1.0, b[2], b[3]],
        _ => [0.0, -1.0, 1.0, 0.0, b[0], b[3]],
    };
    Area { width, height, matrix }
}

pub fn op(name: &str, operands: Vec<Object>) -> Operation {
    Operation::new(name, operands)
}

pub fn numbers(v: &[f32]) -> Vec<Object> {
    v.iter().map(|n| Object::from(*n)).collect()
}

/// Adds operations after the page's content, with their resources (kind, name, object).
pub fn draw(
    pdf: &mut Document,
    page: ObjectId,
    mut operations: Vec<Operation>,
    resources: Vec<(&str, &str, Object)>,
) -> Result<()> {
    // Several pages may share their resources: this one gets its own copy.
    let mut own = pdf
        .get_dictionary(page)
        .and_then(|p| p.get_deref(b"Resources", pdf))
        .and_then(Object::as_dict)
        .cloned()
        .unwrap_or_default();
    for (kind, name, object) in resources {
        let mut group = own.get_deref(kind.as_bytes(), pdf).and_then(Object::as_dict).cloned().unwrap_or_default();
        // An earlier tool may have used the name on this page for something else.
        let mut free = name.to_string();
        for n in 2.. {
            if !group.has(free.as_bytes()) {
                break;
            }
            free = format!("{name}{n}");
        }
        for o in operations.iter_mut().flat_map(|o| &mut o.operands) {
            if o.as_name().is_ok_and(|n| n == name.as_bytes()) {
                *o = Object::Name(free.clone().into_bytes());
            }
        }
        group.set(free, object);
        own.set(kind, group);
    }

    let (before, mut data) = guards(&pdf.get_page_content(page));
    data.extend(b"q\n");
    data.extend(Content { operations }.encode().map_err(bad_pdf)?);
    data.extend(b"\nQ\n");
    let mut stream = Stream::new(Dictionary::new(), data);
    let _ = stream.compress();
    let first = pdf.add_object(Stream::new(Dictionary::new(), b"q ".repeat(before)));
    let last = pdf.add_object(stream);
    let mut contents = vec![first.into()];
    match pdf.get_dictionary(page).map_err(bad_pdf)?.get(b"Contents") {
        Ok(Object::Array(a)) => contents.extend(a.iter().cloned()),
        Ok(Object::Reference(id)) => match pdf.get_object(*id) {
            Ok(Object::Array(a)) => contents.extend(a.iter().cloned()),
            Ok(Object::Stream(_)) => contents.push((*id).into()),
            _ => {}
        },
        _ => {}
    }
    contents.push(last.into());

    let page = pdf.get_dictionary_mut(page).map_err(bad_pdf)?;
    page.set("Resources", own);
    page.set("Contents", contents);
    Ok(())
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn watermark(
    pdf: &mut Document,
    text: &str,
    opacity: f32,
    position: WatermarkPosition,
    ctx: &JobCtxPart,
) -> Result<()> {
    let text = one_line(text);
    if text.is_empty() {
        return Err(ConvertError::InvalidOption("the watermark has no text".into()));
    }
    if !(opacity > 0.0 && opacity <= 1.0) {
        return Err(ConvertError::InvalidOption(format!("opacity {opacity}: greater than 0 and up to 1")));
    }
    let pages = flatten(pdf)?;
    let font = Font::embed(pdf, &text)?;
    let state = pdf.add_object(dictionary! { "Type" => "ExtGState", "ca" => opacity, "CA" => opacity });
    let unit = font.width(&text, 1.0).max(0.1);
    for (n, page) in pages.iter().enumerate() {
        ctx.step(n, pages.len(), "converting")?;
        let a = area(pdf, *page, 0);
        let (angle, room, max) = match position {
            WatermarkPosition::Diagonal => {
                (a.height.atan2(a.width), 0.75 * a.width.hypot(a.height), 0.2 * a.width.min(a.height))
            }
            WatermarkPosition::Center => (0.0, 0.8 * a.width, 0.16 * a.width.min(a.height)),
            WatermarkPosition::Top | WatermarkPosition::Bottom => (0.0, 0.85 * a.width, 0.045 * a.width.min(a.height)),
        };
        let size = (room / unit).min(max);
        let y = match position {
            WatermarkPosition::Top => a.height - 0.04 * a.height - size * 0.72,
            WatermarkPosition::Bottom => 0.04 * a.height,
            // Half the height of the capitals below the centre.
            _ => a.height / 2.0,
        };
        let (sin, cos) = angle.sin_cos();
        let (back, down) = (
            unit * size / 2.0,
            if matches!(position, WatermarkPosition::Diagonal | WatermarkPosition::Center) { 0.36 * size } else { 0.0 },
        );
        let (x, y) = (a.width / 2.0 - back * cos + down * sin, y - back * sin - down * cos);
        let operations = vec![
            op("cm", numbers(&a.matrix)),
            op("gs", vec!["ByfilesGs".into()]),
            op("rg", numbers(&[0.45, 0.45, 0.45])),
            op("BT", vec![]),
            op("Tf", vec!["ByfilesF".into(), size.into()]),
            op("Tm", numbers(&[cos, sin, -sin, cos, x, y])),
            op("Tj", vec![font.encode(&text)]),
            op("ET", vec![]),
        ];
        draw(
            pdf,
            *page,
            operations,
            vec![("Font", "ByfilesF", font.id.into()), ("ExtGState", "ByfilesGs", state.into())],
        )?;
    }
    Ok(())
}

pub fn number(pdf: &mut Document, start: u32, format: &str, ctx: &JobCtxPart) -> Result<()> {
    let format = one_line(format);
    if !format.contains("{n}") {
        return Err(ConvertError::InvalidOption("the number format needs {n}".into()));
    }
    let pages = flatten(pdf)?;
    let last = u64::from(start) + pages.len() as u64 - 1;
    let label = |i: usize| {
        format.replace("{n}", &(u64::from(start) + i as u64).to_string()).replace("{total}", &last.to_string())
    };
    let font = Font::embed(pdf, &format!("{format}0123456789"))?;
    for (n, page) in pages.iter().enumerate() {
        ctx.step(n, pages.len(), "converting")?;
        let a = area(pdf, *page, 0);
        let text = label(n);
        let size = (0.017 * a.width.min(a.height)).clamp(7.0, 40.0);
        let x = (a.width - font.width(&text, size)) / 2.0;
        let operations = vec![
            op("cm", numbers(&a.matrix)),
            op("rg", numbers(&[0.2, 0.2, 0.2])),
            op("BT", vec![]),
            op("Tf", vec!["ByfilesF".into(), size.into()]),
            op("Td", numbers(&[x, 0.03 * a.height])),
            op("Tj", vec![font.encode(&text)]),
            op("ET", vec![]),
        ];
        draw(pdf, *page, operations, vec![("Font", "ByfilesF", font.id.into())])?;
    }
    Ok(())
}
