//! Late-bound COM calls: just enough of IDispatch for Office.
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CLSIDFromProgID, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO, IDispatch,
};
use windows::Win32::System::Variant::{
    VARIANT, VARIANT_0_0, VT_BOOL, VT_BSTR, VT_DISPATCH, VT_ERROR, VT_I2, VT_I4, VT_R4, VT_R8, VariantClear,
};
use windows::core::{BSTR, GUID, HSTRING, PCWSTR};

#[derive(Debug, Clone)]
pub struct ComError {
    pub code: u32,
    pub text: String,
}

impl std::fmt::Display for ComError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} (0x{:08X})", self.text.trim(), self.code)
    }
}

impl From<windows::core::Error> for ComError {
    fn from(e: windows::core::Error) -> Self {
        Self { code: e.code().0 as u32, text: e.message().to_string() }
    }
}

pub type ComResult<T> = Result<T, ComError>;

/// Membership of this thread in the multithreaded apartment.
pub struct Apartment;

impl Apartment {
    pub fn enter() -> ComResult<Self> {
        // SAFETY: balanced by Drop on the same thread, since the value never leaves it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: see `enter`.
        unsafe { CoUninitialize() }
    }
}

#[derive(Clone, Copy)]
pub enum Arg<'a> {
    I(i32),
    B(bool),
    S(&'a str),
}

struct Var(VARIANT);

impl Drop for Var {
    fn drop(&mut self) {
        // SAFETY: always a valid, initialised VARIANT.
        let _ = unsafe { VariantClear(&mut self.0) };
    }
}

impl Var {
    fn new(a: Arg) -> Self {
        let mut v = VARIANT::default();
        // SAFETY: the tag written matches the union field written.
        unsafe {
            let inner: &mut VARIANT_0_0 = &mut v.Anonymous.Anonymous;
            match a {
                Arg::I(i) => {
                    inner.vt = VT_I4;
                    inner.Anonymous.lVal = i;
                }
                Arg::B(b) => {
                    inner.vt = VT_BOOL;
                    inner.Anonymous.boolVal = if b { VARIANT_TRUE } else { VARIANT_FALSE };
                }
                Arg::S(s) => {
                    inner.vt = VT_BSTR;
                    inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(s));
                }
            }
        }
        Self(v)
    }

    fn object(&self) -> Option<Obj> {
        // SAFETY: the tag says which field is alive.
        unsafe {
            let inner: &VARIANT_0_0 = &self.0.Anonymous.Anonymous;
            if inner.vt == VT_DISPATCH { (*inner.Anonymous.pdispVal).clone().map(Obj) } else { None }
        }
    }

    fn number(&self) -> Option<f64> {
        // SAFETY: as above.
        unsafe {
            let inner: &VARIANT_0_0 = &self.0.Anonymous.Anonymous;
            match inner.vt {
                VT_I4 | VT_ERROR => Some(inner.Anonymous.lVal as f64),
                VT_I2 => Some(inner.Anonymous.iVal as f64),
                VT_BOOL => Some(f64::from(inner.Anonymous.boolVal != VARIANT_FALSE)),
                VT_R4 => Some(inner.Anonymous.fltVal as f64),
                VT_R8 => Some(inner.Anonymous.dblVal),
                _ => None,
            }
        }
    }
}

/// An automation object. Only used on the thread that made it.
#[derive(Clone)]
pub struct Obj(pub IDispatch);

const PROPERTY_PUT_ID: i32 = -3;

impl Obj {
    /// Starts the server of `prog_id` out of process.
    pub fn create(prog_id: &str) -> ComResult<Self> {
        let id = HSTRING::from(prog_id);
        // SAFETY: plain COM activation on an initialised thread.
        unsafe {
            let clsid = CLSIDFromProgID(PCWSTR(id.as_ptr()))?;
            Ok(Self(CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)?))
        }
    }

    fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, args: &[Arg], named: &[(&str, Arg)]) -> ComResult<Var> {
        // Office refuses calls while busy; it asks the caller to try again.
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            match self.invoke_once(name, flags, args, named) {
                Err(e) if matches!(e.code, 0x8001_0001 | 0x8001_010A) && Instant::now() < limit => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                other => {
                    return other.map_err(|e| ComError { text: format!("{name}: {}", e.text), ..e });
                }
            }
        }
    }

    fn invoke_once(&self, name: &str, flags: DISPATCH_FLAGS, args: &[Arg], named: &[(&str, Arg)]) -> ComResult<Var> {
        let names: Vec<HSTRING> = std::iter::once(name).chain(named.iter().map(|n| n.0)).map(HSTRING::from).collect();
        let pointers: Vec<PCWSTR> = names.iter().map(|n| PCWSTR(n.as_ptr())).collect();
        let mut ids = vec![0i32; names.len()];
        // Arguments go backwards, with the named ones first.
        let mut values: Vec<Var> = named.iter().map(|n| Var::new(n.1)).collect();
        values.extend(args.iter().rev().map(|a| Var::new(*a)));
        let mut result = Var(VARIANT::default());
        let mut info = EXCEPINFO::default();
        // SAFETY: every pointer refers to a local that outlives the call; `Var` is laid out as its
        // only field.
        unsafe {
            self.0.GetIDsOfNames(&GUID::zeroed(), pointers.as_ptr(), names.len() as u32, 0x0409, ids.as_mut_ptr())?;
            let mut put = PROPERTY_PUT_ID;
            let (named_ids, count) = if flags == DISPATCH_PROPERTYPUT {
                (&mut put as *mut i32, 1)
            } else {
                (ids[1..].as_mut_ptr(), named.len() as u32)
            };
            let params = DISPPARAMS {
                rgvarg: values.as_mut_ptr().cast(),
                rgdispidNamedArgs: named_ids,
                cArgs: values.len() as u32,
                cNamedArgs: count,
            };
            let outcome = self.0.Invoke(
                ids[0],
                &GUID::zeroed(),
                0x0409,
                flags,
                &params,
                Some(&mut result.0),
                Some(&mut info),
                None,
            );
            if let Err(e) = outcome {
                if let Some(fill) = info.pfnDeferredFillIn {
                    let _ = fill(&mut info);
                }
                let text =
                    String::from_utf16_lossy(&ManuallyDrop::into_inner(std::mem::take(&mut info.bstrDescription)));
                drop(ManuallyDrop::into_inner(std::mem::take(&mut info.bstrSource)));
                drop(ManuallyDrop::into_inner(std::mem::take(&mut info.bstrHelpFile)));
                let mut error = ComError::from(e);
                if info.scode != 0 {
                    error.code = info.scode as u32;
                }
                if !text.trim().is_empty() {
                    error.text = text;
                }
                return Err(error);
            }
        }
        Ok(result)
    }

    pub fn get(&self, name: &str) -> ComResult<Obj> {
        self.get_with(name, &[])
    }

    pub fn get_with(&self, name: &str, args: &[Arg]) -> ComResult<Obj> {
        let v = self.invoke(name, DISPATCH_PROPERTYGET | DISPATCH_METHOD, args, &[])?;
        v.object().ok_or_else(|| ComError { code: 0, text: format!("{name} is not an object") })
    }

    pub fn text(&self, name: &str) -> ComResult<String> {
        let v = self.invoke(name, DISPATCH_PROPERTYGET, &[], &[])?;
        // SAFETY: the tag is checked before reading the field.
        let text = unsafe {
            let inner = &v.0.Anonymous.Anonymous;
            (inner.vt == VT_BSTR).then(|| String::from_utf16_lossy(&inner.Anonymous.bstrVal))
        };
        text.ok_or_else(|| ComError { code: 0, text: format!("{name}: not a text") })
    }

    pub fn number(&self, name: &str) -> ComResult<f64> {
        let v = self.invoke(name, DISPATCH_PROPERTYGET, &[], &[])?;
        v.number().ok_or_else(|| ComError { code: 0, text: format!("{name} is not a number") })
    }

    pub fn put(&self, name: &str, value: Arg) -> ComResult<()> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &[value], &[]).map(|_| ())
    }

    pub fn call(&self, name: &str, args: &[Arg]) -> ComResult<()> {
        self.invoke(name, DISPATCH_METHOD, args, &[]).map(|_| ())
    }

    pub fn call_named(&self, name: &str, named: &[(&str, Arg)]) -> ComResult<Option<Obj>> {
        Ok(self.invoke(name, DISPATCH_METHOD, &[], named)?.object())
    }
}
