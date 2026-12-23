use super::random;
use crate::DocsConfig;
use crate::pdf::PdfDoc;
use crate::util::{failed, invalid};
use byfiles_core::{ConvertError, Result};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, StringFormat};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// AES-256 (PDF 2.0, revision 6).
pub struct Protection {
    user: String,
    owner: String,
    permissions: Permissions,
}

pub fn check(password: &str) -> Result<()> {
    if password.is_empty() {
        return Err(ConvertError::InvalidOption("the password is empty".into()));
    }
    // The standard cuts there, and what is cut would silently not count.
    if password.len() > 127 {
        return Err(ConvertError::InvalidOption("the password is too long".into()));
    }
    Ok(())
}

fn random_password() -> Result<String> {
    Ok(random::<24>()?.iter().map(|b| format!("{b:02x}")).collect())
}

impl Protection {
    /// Only the user password is known to anyone.
    pub fn new(user: &str) -> Result<Self> {
        Ok(Self { user: user.into(), owner: random_password()?, permissions: Permissions::all() })
    }

    /// Protection equivalent to that of an open document, for the results made from it.
    pub fn of(cfg: &DocsConfig, doc: &PdfDoc, password: Option<&str>) -> Result<Option<Self>> {
        if !doc.is_encrypted() {
            return Ok(None);
        }
        let permissions = Permissions::from_bits_truncate(doc.user_permissions().into());
        let password = password.unwrap_or("");
        let open_to_all = PdfDoc::from_bytes(&cfg.pdfium_dll, doc.data.clone(), None).is_ok();
        Ok(Some(if !open_to_all {
            Self { user: password.into(), owner: random_password()?, permissions }
        } else {
            let owner = if password.is_empty() { random_password()? } else { password.into() };
            Self { user: String::new(), owner, permissions }
        }))
    }

    pub fn apply(&self, pdf: &mut Document) -> Result<()> {
        let id = Object::String(random::<16>()?.to_vec(), StringFormat::Hexadecimal);
        pdf.trailer.set("ID", vec![id.clone(), id]);
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let key = random::<32>()?;
        let version = EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            file_encryption_key: &key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: &self.owner,
            user_password: &self.user,
            permissions: self.permissions,
        };
        let state = EncryptionState::try_from(version).map_err(failed)?;
        pdf.version = "2.0".into();
        pdf.encrypt(&state).map_err(failed)
    }
}

/// Opens with a password that must really be one of the file's.
pub fn unlock(cfg: &DocsConfig, path: &Path, password: &str) -> Result<PdfDoc> {
    let doc = PdfDoc::open(&cfg.pdfium_dll, path, Some(password))?;
    if !doc.is_encrypted() {
        return Err(invalid("the PDF is not protected"));
    }
    // An empty password opens files that only restrict editing, but proves nothing.
    if password.is_empty() {
        return Err(ConvertError::Password);
    }
    Ok(doc)
}
