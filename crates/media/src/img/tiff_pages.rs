//! Finds the pages of a TIFF. `image` only decodes the first directory, so each page is read by
//! pointing the header at its directory.

pub struct TiffPage {
    offset: u64,
    pub dpi: Option<f32>,
}

struct Reader<'a> {
    b: &'a [u8],
    little: bool,
    big: bool,
}

impl Reader<'_> {
    fn uint(&self, at: u64, len: usize) -> Option<u64> {
        let at = usize::try_from(at).ok()?;
        let s = self.b.get(at..at.checked_add(len)?)?;
        let fold = |acc: u64, x: &u8| acc << 8 | u64::from(*x);
        Some(if self.little { s.iter().rev().fold(0, fold) } else { s.iter().fold(0, fold) })
    }
}

fn reader(b: &[u8]) -> Option<Reader<'_>> {
    let little = b.starts_with(b"II");
    let mut r = Reader { b, little, big: false };
    r.big = r.uint(2, 2)? == 43;
    Some(r)
}

pub fn scan(bytes: &[u8]) -> Vec<TiffPage> {
    let Some(r) = reader(bytes) else { return Vec::new() };
    let mut pages = Vec::new();
    let mut seen = Vec::new();
    let word = if r.big { 8 } else { 4 };
    let mut next = r.uint(if r.big { 8 } else { 4 }, word);
    while let Some(offset) = next.filter(|&o| o != 0 && !seen.contains(&o)) {
        seen.push(offset);
        let Some(page) = directory(&r, offset) else { break };
        let (reduced, page, following) = page;
        if !reduced {
            pages.push(page);
        }
        next = following;
        if pages.len() >= 10_000 {
            break;
        }
    }
    pages
}

fn directory(r: &Reader, offset: u64) -> Option<(bool, TiffPage, Option<u64>)> {
    let (count_len, entry_len, word) = if r.big { (8, 20, 8) } else { (2, 12, 4) };
    let count = r.uint(offset, count_len)?;
    let first = offset.checked_add(count_len as u64)?;
    let end = first.checked_add(count.checked_mul(entry_len)?)?;
    let following = r.uint(end, word);
    let (mut reduced, mut res, mut unit) = (false, None, 2);
    for i in 0..count.min(4096) {
        let entry = first + i * entry_len;
        let value = entry + if r.big { 12 } else { 8 };
        match r.uint(entry, 2)? {
            254 => reduced = r.uint(value, 4)? & 1 == 1,
            282 => {
                let at = if r.big { value } else { r.uint(value, 4)? };
                if let (Some(n), Some(d @ 1..)) = (r.uint(at, 4), r.uint(at.saturating_add(4), 4)) {
                    res = Some(n as f32 / d as f32);
                }
            }
            296 => unit = r.uint(value, 2)?,
            _ => {}
        }
    }
    let dpi = match unit {
        2 => res,
        3 => res.map(|r| r * 2.54),
        _ => None,
    };
    Some((reduced, TiffPage { offset, dpi }, following))
}

pub fn point_header_at(bytes: &mut [u8], page: &TiffPage) {
    let Some(Reader { little, big, .. }) = reader(bytes) else { return };
    let range = if big { 8..16 } else { 4..8 };
    let Some(slot) = bytes.get_mut(range) else { return };
    let le = page.offset.to_le_bytes();
    let len = slot.len();
    slot.copy_from_slice(&le[..len]);
    if !little {
        slot.reverse();
    }
}
