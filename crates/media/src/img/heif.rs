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
        if end < at + 8 || end > within.end {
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

/// FFmpeg, and the programs built on it, reject files where an item is stored in several pieces, which
/// is how the AVIF encoder writes the EXIF. Joins the pieces that are already side by side. The size of
/// the file and the position of the data do not change. None if there is nothing to join.
pub fn join_extents(b: &[u8]) -> Option<Vec<u8>> {
    let meta = find(b, 0..b.len(), b"meta")?;
    let iloc = find(b, meta.start + 4..meta.end, b"iloc")?;
    let version = number(b, iloc.start, 1)?;
    let sizes = number(b, iloc.start + 4, 2)?;
    let (offset, length, base) = (sizes >> 12, sizes >> 8 & 15, sizes >> 4 & 15);
    // Extents with an index of their own are not plain ranges.
    if version > 2 || (version > 0 && sizes & 15 != 0) || offset == 0 || length == 0 {
        return None;
    }
    let id = if version == 2 { 4 } else { 2 };
    let fixed = id + if version > 0 { 2 } else { 0 } + 2 + base;
    let mut at = iloc.start + 6 + id;
    let mut table = b.get(iloc.start..at)?.to_vec();
    for _ in 0..number(b, iloc.start + 6, id)? {
        table.extend(b.get(at..at + fixed)?);
        let count = number(b, at + fixed, 2)?;
        at += fixed + 2;
        let mut extents: Vec<(usize, usize)> = Vec::new();
        for _ in 0..count {
            let (start, len) = (number(b, at, offset)?, number(b, at + offset, length)?);
            at += offset + length;
            match extents.last_mut() {
                // A length of 0 means "to the end".
                Some(last) if last.1 > 0 && len > 0 && last.0.checked_add(last.1)? == start => last.1 += len,
                _ => extents.push((start, len)),
            }
        }
        table.extend((extents.len() as u16).to_be_bytes());
        for (start, len) in extents {
            table.extend(start.to_be_bytes().get(8usize.checked_sub(offset)?..)?);
            table.extend(len.to_be_bytes().get(8usize.checked_sub(length)?..)?);
        }
    }
    // What is left becomes a "free" box, which readers skip.
    let spare = iloc.len().checked_sub(table.len()).filter(|n| *n >= 8)?;
    let mut copy = b.to_vec();
    copy[iloc.start - 8..iloc.start - 4].copy_from_slice(&(table.len() as u32 + 8).to_be_bytes());
    copy[iloc.start..iloc.start + table.len()].copy_from_slice(&table);
    let free = &mut copy[iloc.end - spare..iloc.end];
    free.fill(0);
    free[..4].copy_from_slice(&(spare as u32).to_be_bytes());
    free[4..8].copy_from_slice(b"free");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::Ffmpeg;
    use byfiles_core::JobCtx;

    #[test]
    fn avif_with_exif_opens_in_ffmpeg_and_keeps_it() {
        let px = vec![rgb::RGB8::new(200, 40, 40); 64 * 32];
        let tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x01\0\0\0\0\0\0\0";
        let raw =
            ravif::Encoder::new().with_exif(&tiff[..]).encode_rgb(ravif::Img::new(&px, 64, 32)).unwrap().avif_file;
        let joined = join_extents(&raw).expect("the encoder splits the EXIF");
        assert_eq!(joined.len(), raw.len());
        assert!(join_extents(&joined).is_none());
        let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&joined)).unwrap();
        assert_eq!(exif.buf(), tiff);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.avif");
        std::fs::write(&path, joined).unwrap();
        let png = Ffmpeg::default().decode_still(&path, false, &JobCtx::silent()).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().width(), 64);
    }

    #[test]
    fn damaged_files_do_not_panic() {
        let px = vec![rgb::RGB8::new(1, 2, 3); 64];
        let raw =
            ravif::Encoder::new().with_exif(vec![7u8; 20]).encode_rgb(ravif::Img::new(&px, 8, 8)).unwrap().avif_file;
        for at in 0..raw.len().min(400) {
            let _ = join_extents(&raw[..at]);
            for value in [0, 1, 0x7f, 0xff] {
                let mut bad = raw.clone();
                bad[at] = value;
                let _ = join_extents(&bad);
            }
        }
    }
}
