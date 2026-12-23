//! "Convertir con ByPDF" in the Explorer menu, for the current user only.
use bypdf_core::{ConvertError, Result};
use std::io::{self, ErrorKind};
use std::path::Path;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

/// Under HKEY_CURRENT_USER. "*" stands for every type of file.
const ROOT: &str = r"Software\Classes\*\shell";
const KEY: &str = "ByPDF";
const LABEL: &str = "Convertir con ByPDF";

pub fn shell_integration_enabled() -> bool {
    enabled_at(ROOT)
}

/// Enabling again refreshes the path, for when the program has moved.
pub fn set_shell_integration(enabled: bool, exe: &Path) -> Result<()> {
    if enabled { enable_at(ROOT, exe) } else { Ok(disable_at(ROOT)?) }
}

fn enabled_at(root: &str) -> bool {
    let command = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{root}\{KEY}\command"));
    command.and_then(|k| k.get_value::<String, _>("")).is_ok_and(|c| !c.is_empty())
}

fn enable_at(root: &str, exe: &Path) -> Result<()> {
    let program = exe.to_str().filter(|p| exe.is_absolute() && !p.contains('"'));
    let program = program.ok_or_else(|| ConvertError::InvalidOption(format!("program path {}", exe.display())))?;
    let written = write_at(root, program);
    if written.is_err() {
        // Half an entry would show a menu that does nothing.
        let _ = disable_at(root);
    }
    Ok(written?)
}

fn write_at(root: &str, program: &str) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"{root}\{KEY}"))?;
    key.set_value("", &LABEL)?;
    key.set_value("Icon", &format!("\"{program}\",0"))?;
    key.set_value("MultiSelectModel", &"Player")?;
    let (command, _) = key.create_subkey("command")?;
    command.set_value("", &format!("\"{program}\" \"%1\""))
}

fn disable_at(root: &str) -> io::Result<()> {
    let absent_is_fine = |r: io::Result<()>| match r {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    };
    let access = winreg::enums::KEY_READ | winreg::enums::KEY_WRITE;
    let parent = match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(root, access) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    absent_is_fine(parent.delete_subkey(format!(r"{KEY}\command")))?;
    let key = match parent.open_subkey_with_flags(KEY, access) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    for value in ["", "Icon", "MultiSelectModel"] {
        absent_is_fine(key.delete_value(value))?;
    }
    // Whatever somebody else added stays.
    if key.enum_keys().next().is_none() && key.enum_values().next().is_none() {
        absent_is_fine(parent.delete_subkey(KEY))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: &str = r"Software\ByPDF-Test";

    /// Removes the throwaway key even when the test fails.
    struct Cleanup(String);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let _ = user.delete_subkey_all(&self.0);
            // Only succeeds once no other test is using it.
            let _ = user.delete_subkey(TEST);
        }
    }

    fn scratch(name: &str) -> Cleanup {
        Cleanup(format!(r"{TEST}\{name}-{}", std::process::id()))
    }

    #[test]
    fn enables_and_disables() {
        let root = scratch("menu");
        let user = RegKey::predef(HKEY_CURRENT_USER);
        assert!(!enabled_at(&root.0));
        disable_at(&root.0).unwrap();

        let exe = Path::new(r"C:\Program Files\ByPDF ñ\ByPDF.exe");
        enable_at(&root.0, exe).unwrap();
        assert!(enabled_at(&root.0));
        let key = user.open_subkey(format!(r"{}\ByPDF", root.0)).unwrap();
        let value = |k: &RegKey, name: &str| k.get_value::<String, _>(name).unwrap();
        assert_eq!(value(&key, ""), "Convertir con ByPDF");
        assert_eq!(value(&key, "MultiSelectModel"), "Player");
        assert_eq!(value(&key, "Icon"), r#""C:\Program Files\ByPDF ñ\ByPDF.exe",0"#);
        assert_eq!(value(&key.open_subkey("command").unwrap(), ""), r#""C:\Program Files\ByPDF ñ\ByPDF.exe" "%1""#);

        enable_at(&root.0, Path::new(r"D:\ByPDF.exe")).unwrap();
        assert!(value(&key.open_subkey("command").unwrap(), "").starts_with(r#""D:\"#));

        disable_at(&root.0).unwrap();
        assert!(!enabled_at(&root.0));
        assert!(user.open_subkey(format!(r"{}\ByPDF", root.0)).is_err());
    }

    #[test]
    fn leaves_other_programs_alone() {
        let root = scratch("otros");
        let user = RegKey::predef(HKEY_CURRENT_USER);
        user.create_subkey(format!(r"{}\Otro\command", root.0)).unwrap();
        enable_at(&root.0, Path::new(r"C:\ByPDF.exe")).unwrap();
        user.create_subkey(format!(r"{}\ByPDF\ajeno", root.0)).unwrap();
        disable_at(&root.0).unwrap();
        assert!(!enabled_at(&root.0));
        assert!(user.open_subkey(format!(r"{}\Otro\command", root.0)).is_ok());
        assert!(user.open_subkey(format!(r"{}\ByPDF\ajeno", root.0)).is_ok());
    }

    #[test]
    fn refuses_bad_paths() {
        let root = scratch("rutas");
        assert!(enable_at(&root.0, Path::new("ByPDF.exe")).is_err());
        assert!(!enabled_at(&root.0));
    }
}
