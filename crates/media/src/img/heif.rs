//! Transparency of HEIC/AVIF. Windows decodes only the primary picture, so the alpha plane is
//! obtained by decoding a copy of the file whose primary picture is the alpha one.
use image::{DynamicImage, imageops::FilterType};
use std::ops::Range;

fn number(b: &[u8], at: usize, len: usize) -> Option<usize> {
    Some(b.get(at..at.checked_add(len)?)?.iter().fold(0, |n, x| n << 8 | usize::from(*x)))
}

/// Bodies of the boxes found between `within`, with their names.
fn boxes(b: &[u8], within: Range<usize>) -> Vec<([u8; 4], Range<usize>)> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at + 8 <= within.end {
        let (Some(len), Some(name)) = (number(b, at, 4), b.get(at + 4..at + 8)) else { break };
        // 0 means "to the end" and 1 a 64-bit length; neither is used inside `meta`.
        let end = match len {
            0 => within.end,
            1 => at.saturating_add(number(b, at + 8, 8).unwrap_or(usize::MAX)),
            n => at + n,
        };
        if end <= at + 8 || end > within.end {
            break;
        }
        found.push(([name[0], name[1], name[2], name[3]], at + 8..end));
        at = end;
    }
    found
}

fn find(b: &[u8], within: Range<usize>, name: &[u8; 4]) -> Option<Range<usize>> {
    boxes(b, within).into_iter().find(|(n, _)| n == name).map(|(_, r)| r)
}

pub fn with_alpha_as_primary(b: &[u8]) -> Option<Vec<u8>> {
    let meta = find(b, 0..b.len(), b"meta")?;
    let meta = meta.start + 4..meta.end;
    let pitm = find(b, meta.clone(), b"pitm")?;
    let wide = number(b, pitm.start, 1)? > 0;
    let primary_at = pitm.start + 4;
    let id_len = if wide { 4 } else { 2 };
    let primary = number(b, primary_at, id_len)?;

    let iprp = find(b, meta.clone(), b"iprp")?;
    let is_alpha = |r: &Range<usize>| {
        let urn = b.get(r.start + 4..r.end).unwrap_or_default();
        urn.starts_with(b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha")
            || urn.starts_with(b"urn:mpeg:hevc:2015:auxid:1")
    };
    let alpha_properties: Vec<usize> = boxes(b, find(b, iprp.clone(), b"ipco")?)
        .iter()
        .enumerate()
        .filter(|(_, (name, r))| name == b"auxC" && is_alpha(r))
        .map(|(n, _)| n + 1)
        .collect();
    let alphas = items_with(b, find(b, iprp, b"ipma")?, &alpha_properties)?;

    // The reference "auxl: alpha -> primary" rules out the alpha of a thumbnail.
    let iref = find(b, meta, b"iref")?;
    let long = number(b, iref.start, 1)? > 0;
    let len = if long { 4 } else { 2 };
    let alpha = boxes(b, iref.start + 4..iref.end).into_iter().find_map(|(name, r)| {
        let from = number(b, r.start, len)?;
        let count = number(b, r.start + len, 2)?;
        let to_primary = (0..count).any(|n| number(b, r.start + len + 2 + n * len, len) == Some(primary));
        (&name == b"auxl" && to_primary && alphas.contains(&from)).then_some(from)
    })?;
    let mut copy = b.to_vec();
    copy[primary_at..primary_at + id_len].copy_from_slice(&(alpha as u32).to_be_bytes()[4 - id_len..]);
    Some(copy)
}

/// Items associated with any of the given properties.
fn items_with(b: &[u8], ipma: Range<usize>, wanted: &[usize]) -> Option<Vec<usize>> {
    let id_len = if number(b, ipma.start, 1)? > 0 { 4 } else { 2 };
    let index_len = if number(b, ipma.start + 3, 1)? & 1 == 1 { 2 } else { 1 };
    let mask = if index_len == 2 { 0x7fff } else { 0x7f };
    let count = number(b, ipma.start + 4, 4)?;
    let mut at = ipma.start + 8;
    let mut items = Vec::new();
    for _ in 0..count.min(ipma.len()) {
        let id = number(b, at, id_len)?;
        let associations = number(b, at + id_len, 1)?;
        at += id_len + 1;
        for _ in 0..associations {
            if wanted.contains(&(number(b, at, index_len)? & mask)) {
                items.push(id);
            }
            at += index_len;
        }
    }
    Some(items)
}

pub fn merge(color: &DynamicImage, alpha: &DynamicImage) -> DynamicImage {
    let (w, h) = (color.width(), color.height());
    let mask = if (alpha.width(), alpha.height()) == (w, h) {
        alpha.to_luma8()
    } else {
        alpha.resize_exact(w, h, FilterType::Triangle).into_luma8()
    };
    let mut out = color.to_rgba8();
    for (p, a) in out.pixels_mut().zip(mask.pixels()) {
        p.0[3] = a.0[0];
    }
    DynamicImage::ImageRgba8(out)
}
