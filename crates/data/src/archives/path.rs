//! Validation of names found inside archives. Everything here is untrusted.
use byfiles_core::{ConvertError, Result};

const MAX_DEPTH: usize = 128;

/// Returns the entry path as "a/b/c", or None when it names the archive root ("./").
/// Unsafe names fail the whole job: an archive that has one was made to attack, or cannot be
/// represented on Windows, and dropping entries silently would lose data.
pub fn clean(raw: &str) -> Result<Option<String>> {
    let path = raw.replace('\\', "/");
    if path.is_empty() || path.starts_with('/') {
        return Err(unsafe_path(raw));
    }
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.len() > MAX_DEPTH {
        return Err(unsafe_path(raw));
    }
    for part in &parts {
        check_component(part).map_err(|()| unsafe_path(raw))?;
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

fn check_component(part: &str) -> std::result::Result<(), ()> {
    // Windows trims trailing dots and spaces, so ".. " would become "..".
    let trimmed = part.trim_end_matches(['.', ' ']);
    // ':' covers both drive letters and alternate data streams.
    let bad_char = part.chars().any(|c| c == ':' || c.is_control());
    if trimmed.is_empty() || bad_char || part.encode_utf16().count() > 255 || is_reserved(part) {
        return Err(());
    }
    Ok(())
}

fn is_reserved(part: &str) -> bool {
    let base = part.split('.').next().unwrap_or(part).trim_end_matches(' ').to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str()) {
        return true;
    }
    let Some(number) = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")) else { return false };
    let mut chars = number.chars();
    matches!((chars.next(), chars.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
}

/// Where a symbolic link at `link` points to, as an archive path. The root itself is "".
pub fn link_target(link: &str, target: &str) -> Result<String> {
    let target = target.replace('\\', "/");
    let escapes = || unsafe_path(&format!("{link} -> {target}"));
    if target.is_empty() || target.starts_with('/') {
        return Err(escapes());
    }
    let mut stack: Vec<&str> = link.split('/').collect();
    stack.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop().ok_or_else(escapes)?;
            }
            _ => {
                check_component(part).map_err(|()| escapes())?;
                stack.push(part);
            }
        }
    }
    Ok(stack.join("/"))
}

pub fn unsafe_path(name: &str) -> ConvertError {
    let short: String = name.chars().take(200).flat_map(char::escape_default).collect();
    ConvertError::InvalidInput(format!("unsafe path inside the archive: {short}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_every_escape() {
        for bad in [
            "../x",
            "a/../../x",
            "/etc/x",
            "\\x",
            "..\\x",
            "C:\\x",
            "C:x",
            "a/D:/x",
            "\\\\srv\\share\\x",
            "a.txt:ads",
            "a::$DATA",
            "CON",
            "con.txt",
            "a/nul .txt",
            "Aux/x",
            "COM1",
            "lpt9.log",
            "com\u{b9}",
            ".. /x",
            "...",
            "a/ /b",
            "a\0b",
            "a\nb",
            "",
        ] {
            assert!(clean(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn keeps_ordinary_names() {
        assert_eq!(clean("./año nuevo//información.txt").unwrap().unwrap(), "año nuevo/información.txt");
        assert_eq!(clean("a\\b\\").unwrap().unwrap(), "a/b");
        assert_eq!(clean("./").unwrap(), None);
        for ok in ["console.txt", "COM10", "Dr. X.", ".hidden", "..a", "comida"] {
            assert!(clean(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn links_stay_inside() {
        assert_eq!(link_target("a/b/l", "../c.txt").unwrap(), "a/c.txt");
        assert_eq!(link_target("l", "x").unwrap(), "x");
        for bad in ["../x", "/etc/passwd", "C:\\x", "a/../../x"] {
            assert!(link_target("l", bad).is_err(), "{bad}");
        }
    }
}
