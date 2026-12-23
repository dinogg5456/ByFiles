//! Fonts written into a PDF: a subset of an installed one for visible text, and one without shapes
//! for the invisible text of OCR.
use crate::util::failed;
use byfiles_core::Result;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use std::collections::BTreeMap;
use std::path::PathBuf;
use subsetter::GlyphRemapper;
use ttf_parser::{Face, Permissions};

/// Tried in order until one has every character.
const CANDIDATES: [(&str, u32); 9] = [
    ("arial.ttf", 0),
    ("segoeui.ttf", 0),
    ("msyh.ttc", 0),
    ("YuGothM.ttc", 0),
    ("malgun.ttf", 0),
    ("Nirmala.ttc", 0),
    ("LeelawUI.ttf", 0),
    ("seguisym.ttf", 0),
    ("calibri.ttf", 0),
];

pub struct Font {
    pub id: ObjectId,
    glyphs: BTreeMap<char, (u16, f32)>,
}

fn installed(file: &str) -> Option<Vec<u8>> {
    let windows = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    std::fs::read(windows.join("Fonts").join(file)).ok()
}

/// The font that covers most of `text`, only among those whose licence allows embedding.
fn choose(text: &str) -> Result<(Vec<u8>, u32)> {
    let mut best: Option<(usize, Vec<u8>, u32)> = None;
    for (file, index) in CANDIDATES {
        let Some(data) = installed(file) else { continue };
        let Ok(face) = Face::parse(&data, index) else { continue };
        let allowed = !matches!(face.permissions(), Some(Permissions::Restricted)) && face.is_subsetting_allowed();
        if !allowed || face.tables().glyf.is_none() {
            continue;
        }
        let missing = text.chars().filter(|c| !c.is_whitespace() && face.glyph_index(*c).is_none()).count();
        if best.as_ref().is_none_or(|b| missing < b.0) {
            best = Some((missing, data, index));
        }
        if missing == 0 {
            break;
        }
    }
    best.map(|b| (b.1, b.2)).ok_or_else(|| failed("no usable font is installed"))
}

fn to_unicode(entries: &[(u16, char)]) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    for part in entries.chunks(100) {
        s.push_str(&format!("{} beginbfchar\n", part.len()));
        for (gid, c) in part {
            let units: String = c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect();
            s.push_str(&format!("<{gid:04X}> <{units}>\n"));
        }
        s.push_str("endbfchar\n");
    }
    s + END_CMAP
}

const END_CMAP: &str = "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";

fn compressed(dict: Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, data);
    // Failing to compress only costs space.
    let _ = s.compress();
    s
}

fn descriptor(pdf: &mut Document, face: &Face, name: &str, file: Vec<u8>) -> ObjectId {
    let k = 1000.0 / face.units_per_em() as f32;
    let scale = |v: i16| (v as f32 * k).round() as i64;
    let length = file.len() as i64;
    let file = pdf.add_object(compressed(dictionary! { "Length1" => length }, file));
    let b = face.global_bounding_box();
    pdf.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => name,
        "Flags" => 4,
        "FontBBox" => vec![scale(b.x_min).into(), scale(b.y_min).into(), scale(b.x_max).into(), scale(b.y_max).into()],
        "ItalicAngle" => 0,
        "Ascent" => scale(face.ascender()),
        "Descent" => scale(face.descender()),
        "CapHeight" => scale(face.capital_height().unwrap_or(face.ascender())),
        "StemV" => 80,
        "FontFile2" => file,
    })
}

fn composite(pdf: &mut Document, name: &str, descendant: Dictionary, cmap: String) -> ObjectId {
    let descendant = pdf.add_object(descendant);
    let cmap = pdf.add_object(compressed(Dictionary::new(), cmap.into_bytes()));
    pdf.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => name,
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![descendant.into()],
        "ToUnicode" => cmap,
    })
}

fn system_info() -> Dictionary {
    dictionary! {
        "Registry" => Object::string_literal("Adobe"),
        "Ordering" => Object::string_literal("Identity"),
        "Supplement" => 0,
    }
}

impl Font {
    /// Embeds the characters of `text`. Those the font lacks are drawn as an empty box.
    pub fn embed(pdf: &mut Document, text: &str) -> Result<Self> {
        let (data, index) = choose(text)?;
        let face = Face::parse(&data, index).map_err(failed)?;
        let mut remap = GlyphRemapper::new();
        let mut glyphs = BTreeMap::new();
        let k = 1000.0 / face.units_per_em() as f32;
        for c in text.chars().chain([' ']) {
            let old = face.glyph_index(c).unwrap_or_default();
            let width = face.glyph_hor_advance(old).unwrap_or(0) as f32 * k;
            glyphs.insert(c, (remap.remap(old.0), width));
        }
        let file = subsetter::subset(&data, index, &remap).map_err(failed)?;
        let family = "BYFILA+Text";
        let descriptor = descriptor(pdf, &face, family, file);
        let mut widths: Vec<(u16, f32)> = glyphs.values().copied().collect();
        widths.sort_by_key(|w| w.0);
        widths.dedup_by_key(|w| w.0);
        let w: Vec<Object> =
            widths.iter().flat_map(|(gid, w)| [Object::from(*gid as i64), Object::Array(vec![(*w).into()])]).collect();
        let mut entries: Vec<(u16, char)> = glyphs.iter().map(|(c, g)| (g.0, *c)).collect();
        entries.sort_unstable();
        entries.dedup_by_key(|e| e.0);
        let descendant = dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => family,
            "CIDSystemInfo" => system_info(),
            "FontDescriptor" => descriptor,
            "CIDToGIDMap" => "Identity",
            "DW" => 0,
            "W" => w,
        };
        let id = composite(pdf, family, descendant, to_unicode(&entries));
        Ok(Self { id, glyphs })
    }

    /// Width in points at `size`.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        text.chars().filter_map(|c| self.glyphs.get(&c)).map(|g| g.1).sum::<f32>() * size / 1000.0
    }

    pub fn encode(&self, text: &str) -> Object {
        let bytes = text.chars().filter_map(|c| self.glyphs.get(&c)).flat_map(|g| g.0.to_be_bytes()).collect();
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

/// Font without shapes whose codes are UTF-16 units: every character is half an em wide.
pub fn invisible(pdf: &mut Document) -> Result<ObjectId> {
    let data = installed("arial.ttf")
        .or_else(|| installed("segoeui.ttf"))
        .ok_or_else(|| failed("no usable font is installed"))?;
    let face = Face::parse(&data, 0).map_err(failed)?;
    let mut remap = GlyphRemapper::new();
    let blank = remap.remap(face.glyph_index(' ').unwrap_or_default().0);
    let file = subsetter::subset(&data, 0, &remap).map_err(failed)?;
    let family = "BYFILB+Invisible";
    let descriptor = descriptor(pdf, &face, family, file);
    let map = pdf.add_object(compressed(Dictionary::new(), blank.to_be_bytes().repeat(65536)));
    let descendant = dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => family,
        "CIDSystemInfo" => system_info(),
        "FontDescriptor" => descriptor,
        "CIDToGIDMap" => map,
        "DW" => 500,
    };
    let mut cmap = to_unicode(&[]);
    // One range per high byte: the standard does not let a range cross them.
    let mut ranges = String::new();
    for part in (0..256u32).collect::<Vec<_>>().chunks(100) {
        ranges.push_str(&format!("{} beginbfrange\n", part.len()));
        for h in part {
            ranges.push_str(&format!("<{h:02X}00> <{h:02X}FF> <{h:02X}00>\n"));
        }
        ranges.push_str("endbfrange\n");
    }
    cmap.insert_str(cmap.len() - END_CMAP.len(), &ranges);
    Ok(composite(pdf, family, descendant, cmap))
}

pub fn encode_invisible(text: &str) -> Object {
    let bytes = text.chars().filter(|c| c.len_utf16() == 1).flat_map(|c| (c as u16).to_be_bytes()).collect();
    Object::String(bytes, StringFormat::Hexadecimal)
}
