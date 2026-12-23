//! Tells whether a file asks for a password, without opening it in Office.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// False also when unsure: Office then has the last word.
pub fn is_encrypted(path: &Path, format: &str) -> bool {
    match format {
        "odt" | "ods" | "odp" => odf(path).unwrap_or(false),
        _ => compound(path).unwrap_or(false),
    }
}

/// Encrypted OOXML, or the binary formats of Office 97-2003.
fn compound(path: &Path) -> Option<bool> {
    let mut file = cfb::CompoundFile::open(File::open(path).ok()?).ok()?;
    if file.is_stream("/EncryptedPackage") {
        return Some(true);
    }
    if file.is_stream("/WordDocument") {
        // FibBase flags at offset 10: bit 8 is fEncrypted.
        let mut fib = [0u8; 12];
        file.open_stream("/WordDocument").ok()?.read_exact(&mut fib).ok()?;
        return Some(fib[11] & 1 != 0);
    }
    if file.is_stream("/Current User") {
        // Header token of an encrypted presentation.
        let mut head = [0u8; 16];
        file.open_stream("/Current User").ok()?.read_exact(&mut head).ok()?;
        return Some(head[12..16] == 0xF3D1_C4DFu32.to_le_bytes());
    }
    for name in ["/Workbook", "/Book"] {
        if !file.is_stream(name) {
            continue;
        }
        let mut s = file.open_stream(name).ok()?;
        // FILEPASS (0x2F) comes among the first records, before anything encrypted.
        for _ in 0..12 {
            let mut head = [0u8; 4];
            s.read_exact(&mut head).ok()?;
            if u16::from_le_bytes([head[0], head[1]]) == 0x2F {
                return Some(true);
            }
            s.seek(SeekFrom::Current(u16::from_le_bytes([head[2], head[3]]).into())).ok()?;
        }
    }
    Some(false)
}

fn odf(path: &Path) -> Option<bool> {
    let mut zip = crate::util::Package::open(path).ok()?;
    let manifest = zip.read_text("META-INF/manifest.xml").ok()??;
    Some(manifest.contains("encryption-data"))
}
