//! RAR reading with the official UnRAR source (extraction only, as its licence requires).
//!
//! The library runs in test mode and hands the data to a callback, so it never creates files or
//! links itself: the same path checks and size limits apply as for every other format.
use super::path::unsafe_path;
use super::stage::{Blob, Meta, Stage, from_windows_time};
use byfiles_core::{ConvertError, Result};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null;
use unrar_sys as sys;

// unrar_sys uses it but does not ask the linker for it.
#[link(name = "advapi32")]
unsafe extern "system" {}

const FLAG_SPLIT_BEFORE: u32 = 0x01;
const FLAG_ENCRYPTED: u32 = 0x04;
const FLAG_DIRECTORY: u32 = 0x20;
const HOST_UNIX: u32 = 3;
const REDIRECT_HARDLINK: u32 = 4;
const REDIRECT_COPY: u32 = 5;
const NAME_SIZE: usize = 32 * 1024;

/// RARHeaderDataEx as dll.hpp declares it, without padding. The version in `unrar_sys` is padded,
/// so every field after the comment pointer would be read from the wrong place.
#[repr(C, packed)]
struct Header {
    archive_name: [u8; 1024],
    archive_name_wide: [u16; 1024],
    name: [u8; 1024],
    name_wide: [u16; 1024],
    flags: u32,
    packed_size: [u32; 2],
    size_low: u32,
    size_high: u32,
    host: u32,
    crc: u32,
    dos_time: u32,
    version: u32,
    method: u32,
    attributes: u32,
    comment: *mut u8,
    comment_info: [u32; 3],
    dictionary: u32,
    hash_type: u32,
    hash: [u8; 32],
    redirect: u32,
    redirect_name: *mut u16,
    redirect_name_size: u32,
    dir_target: u32,
    modified_low: u32,
    modified_high: u32,
    other_times: [u32; 4],
    archive_name_full: *mut u16,
    archive_name_full_size: u32,
    name_full: *mut u16,
    name_full_size: u32,
    reserved: [u32; 982],
}

struct Item {
    name: String,
    size: u64,
    meta: Meta,
    flags: u32,
    redirect: u32,
    redirect_target: String,
}

enum Sink {
    Discard,
    File(Blob),
}

/// What the callback can reach. Lives in a box whose address the library keeps.
struct Shared<'s, 'c> {
    password: Vec<u16>,
    stage: &'s mut Stage<'c>,
    sink: Sink,
    error: Option<ConvertError>,
}

struct Rar<'s, 'c> {
    handle: *const sys::Handle,
    shared: *mut Shared<'s, 'c>,
}

pub fn read(input: &Path, password: Option<&str>, stage: &mut Stage) -> Result<()> {
    let password: Vec<u16> = password.unwrap_or_default().encode_utf16().collect();
    let (mut count, mut total) = (0, 0u64);
    let mut listing = Rar::open(input, sys::RAR_OM_LIST, password.clone(), stage)?;
    while let Some(item) = listing.next()? {
        if count == 0 && item.flags & FLAG_SPLIT_BEFORE != 0 {
            return Err(ConvertError::InvalidInput("this is not the first part of the RAR".into()));
        }
        if item.flags & FLAG_ENCRYPTED != 0 && password.is_empty() {
            return Err(ConvertError::Password);
        }
        count += 1;
        total = total.saturating_add(item.size);
        listing.shared().stage.declare(count, total)?;
        listing.process(sys::RAR_SKIP, false)?;
    }
    drop(listing);

    let mut archive = Rar::open(input, sys::RAR_OM_EXTRACT, password, stage)?;
    while let Some(item) = archive.next()? {
        archive.unpack(&item)?;
    }
    Ok(())
}

impl<'s, 'c> Rar<'s, 'c> {
    fn open(input: &Path, mode: u32, password: Vec<u16>, stage: &'s mut Stage<'c>) -> Result<Self> {
        let shared = Box::into_raw(Box::new(Shared { password, stage, sink: Sink::Discard, error: None }));
        // Dropped on every early return, which frees `shared`.
        let mut rar = Self { handle: null(), shared };
        let name: Vec<u16> = std::path::absolute(input)?.as_os_str().encode_wide().chain([0]).collect();
        let mut data = sys::OpenArchiveDataEx::new(name.as_ptr(), mode);
        data.callback = Some(callback);
        data.user_data = shared as sys::LPARAM;
        // SAFETY: `name` and `data` outlive the call and `shared` outlives the handle.
        rar.handle = unsafe { sys::RAROpenArchiveEx(&raw mut data) };
        rar.result(data.open_result as i32, false)?;
        if rar.handle.is_null() {
            return Err(ConvertError::InvalidInput("the RAR could not be opened".into()));
        }
        Ok(rar)
    }

    /// Only between calls into the library, which is the only other user of the pointer.
    fn shared(&mut self) -> &mut Shared<'s, 'c> {
        // SAFETY: the box is alive until drop, and `&mut self` prevents a second borrow.
        unsafe { &mut *self.shared }
    }

    fn next(&mut self) -> Result<Option<Item>> {
        let (mut name, mut target) = (vec![0u16; NAME_SIZE], vec![0u16; NAME_SIZE]);
        // SAFETY: integers and raw pointers, for which zero is valid.
        let mut header: Box<Header> = Box::new(unsafe { std::mem::zeroed() });
        header.name_full = name.as_mut_ptr();
        header.name_full_size = name.len() as u32;
        header.redirect_name = target.as_mut_ptr();
        header.redirect_name_size = target.len() as u32;
        // SAFETY: the handle is open, the layout is the library's and the buffers outlive the call.
        let code = unsafe { sys::RARReadHeaderEx(self.handle, (&raw const *header).cast()) };
        if code == sys::ERAR_END_ARCHIVE {
            return Ok(None);
        }
        self.result(code, false)?;
        let name = from_wide(&name);
        if name.encode_utf16().count() >= NAME_SIZE - 1 {
            return Err(unsafe_path(&name));
        }
        let unix_mode = (header.host == HOST_UNIX).then_some(header.attributes);
        let ticks = u64::from(header.modified_high) << 32 | u64::from(header.modified_low);
        Ok(Some(Item {
            name,
            size: u64::from(header.size_high) << 32 | u64::from(header.size_low),
            meta: Meta {
                mtime: (ticks != 0).then(|| from_windows_time(ticks)).flatten(),
                mode: unix_mode.map(|m| m & 0o777).filter(|m| *m != 0),
                encrypted: header.flags & FLAG_ENCRYPTED != 0,
            },
            flags: header.flags,
            redirect: header.redirect,
            redirect_target: from_wide(&target),
        }))
    }

    fn unpack(&mut self, item: &Item) -> Result<()> {
        let encrypted = item.meta.encrypted;
        let is_dir = item.flags & FLAG_DIRECTORY != 0;
        if is_dir || item.redirect != 0 {
            self.process(sys::RAR_SKIP, encrypted)?;
            let stage = &mut *self.shared().stage;
            return match item.redirect {
                0 => stage.dir(&item.name, item.meta),
                // RAR 4 keeps the target as content, which the library does not give on Windows.
                _ if item.redirect_target.is_empty() => {
                    Err(ConvertError::Unsupported(format!("symbolic link in an old RAR: {}", item.name)))
                }
                REDIRECT_HARDLINK | REDIRECT_COPY => stage.hardlink(&item.name, &item.redirect_target, item.meta),
                _ => stage.symlink(&item.name, &item.redirect_target, item.meta),
            };
        }
        super::path::clean(&item.name)?;
        let shared = self.shared();
        shared.sink = Sink::File(shared.stage.begin()?);
        self.process(sys::RAR_TEST, encrypted)?;
        let shared = self.shared();
        match std::mem::replace(&mut shared.sink, Sink::Discard) {
            Sink::File(blob) => shared.stage.end(&item.name, item.meta, blob),
            Sink::Discard => Ok(()),
        }
    }

    fn process(&mut self, operation: i32, encrypted: bool) -> Result<()> {
        // SAFETY: the handle is open; null destinations are allowed.
        let code = unsafe { sys::RARProcessFileW(self.handle, operation, null(), null()) };
        self.result(code, encrypted)
    }

    fn result(&mut self, code: i32, encrypted: bool) -> Result<()> {
        if let Some(e) = self.shared().error.take() {
            return Err(e);
        }
        let text = match code {
            sys::ERAR_SUCCESS => return Ok(()),
            sys::ERAR_MISSING_PASSWORD | sys::ERAR_BAD_PASSWORD => return Err(ConvertError::Password),
            // Old RAR files cannot tell a wrong password from damaged data.
            sys::ERAR_BAD_DATA if encrypted => return Err(ConvertError::Password),
            sys::ERAR_NO_MEMORY => return Err(ConvertError::Failed("not enough memory for this RAR".into())),
            sys::ERAR_EOPEN => "a part of the RAR is missing",
            sys::ERAR_UNKNOWN_FORMAT | sys::ERAR_BAD_ARCHIVE => "not a RAR file",
            _ => "the RAR data is corrupt",
        };
        Err(ConvertError::InvalidInput(text.into()))
    }
}

impl Drop for Rar<'_, '_> {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: opened by us and closed once.
            unsafe { sys::RARCloseArchive(self.handle) };
        }
        // SAFETY: created with Box::into_raw, and the library no longer has it.
        drop(unsafe { Box::from_raw(self.shared) });
    }
}

fn from_wide(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

const STOP: i32 = -1;

extern "C" fn callback(message: sys::UINT, user: sys::LPARAM, p1: sys::LPARAM, p2: sys::LPARAM) -> i32 {
    if user == 0 {
        return 0;
    }
    // SAFETY: `user` is the box owned by the `Rar` whose call we are inside of.
    let shared = unsafe { &mut *(user as *mut Shared) };
    match message {
        sys::UCM_PROCESSDATA => {
            // SAFETY: the library passes a buffer of p2 bytes valid for this call.
            let data = unsafe { std::slice::from_raw_parts(p1 as *const u8, p2.max(0) as usize) };
            let result = match &mut shared.sink {
                Sink::File(blob) => shared.stage.write(blob, data),
                Sink::Discard => Ok(()),
            };
            match result {
                Ok(()) => 0,
                Err(e) => {
                    shared.error = Some(e);
                    STOP
                }
            }
        }
        sys::UCM_NEEDPASSWORDW => {
            let room = p2.max(1) as usize - 1;
            if shared.password.is_empty() || shared.password.len() > room {
                shared.error = Some(ConvertError::Password);
                return STOP;
            }
            // SAFETY: p1 is a writable buffer of p2 characters and the length was checked.
            unsafe {
                let buffer = std::slice::from_raw_parts_mut(p1 as *mut u16, shared.password.len() + 1);
                buffer[..shared.password.len()].copy_from_slice(&shared.password);
                buffer[shared.password.len()] = 0;
            }
            1
        }
        sys::UCM_NEEDPASSWORD => STOP,
        // Asked only when the next volume was not found next to this one.
        sys::UCM_CHANGEVOLUME | sys::UCM_CHANGEVOLUMEW if p2 == sys::RAR_VOL_ASK => STOP,
        _ => 0,
    }
}
