use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

/// Byte order mark first, then UTF-8 if valid. Anything else is what Excel in Spanish and other
/// western languages writes by default.
pub fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    if let Some(encoding) = utf16_without_bom(bytes) {
        return encoding.decode_without_bom_handling(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// Western text in UTF-16 has a zero in nearly every other byte.
fn utf16_without_bom(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = &bytes[..bytes.len().min(4096) & !1];
    if sample.len() < 4 {
        return None;
    }
    let zeros = |start: usize| sample.iter().skip(start).step_by(2).filter(|b| **b == 0).count();
    let (even, odd, half) = (zeros(0), zeros(1), sample.len() / 2);
    if odd * 10 > half * 8 && even * 10 < half {
        Some(UTF_16LE)
    } else if even * 10 > half * 8 && odd * 10 < half {
        Some(UTF_16BE)
    } else {
        None
    }
}

/// `declared` comes from inside the file, as in XML.
pub fn decode_as(bytes: &[u8], declared: Option<&str>) -> String {
    let encoding = declared.and_then(|label| Encoding::for_label(label.as_bytes()));
    match encoding {
        // A file that can be read byte by byte up to its declaration is not UTF-16.
        Some(e) if Encoding::for_bom(bytes).is_none() && e != UTF_8 && e != UTF_16LE && e != UTF_16BE => {
            e.decode_without_bom_handling(bytes).0.into_owned()
        }
        _ => decode(bytes),
    }
}
