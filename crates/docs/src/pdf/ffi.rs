//! The few Pdfium functions used, loaded once per process.
use byfiles_core::{ConvertError, Result};
use std::ffi::{c_char, c_double, c_float, c_int, c_uint, c_ulong, c_void};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub type Handle = *mut c_void;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    /// `self` first, then `o`.
    pub fn then(&self, o: &Matrix) -> Matrix {
        let (e, f) = o.apply(self.e, self.f);
        Matrix {
            a: self.a * o.a + self.b * o.c,
            b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c,
            d: self.c * o.b + self.d * o.d,
            e,
            f,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
pub struct FileWrite {
    pub version: c_int,
    pub write: unsafe extern "C" fn(*mut FileWrite, *const c_void, c_ulong) -> c_int,
    pub out: Vec<u8>,
}

/// `FPDF_FORMFILLINFO` version 1 without callbacks, all optional: nobody types in the fields here.
/// Pdfium keeps the pointer, so it has to outlive the form.
#[repr(C)]
pub struct FormInfo {
    version: c_int,
    callbacks: [*const c_void; 16],
}

impl FormInfo {
    pub const NONE: FormInfo = FormInfo { version: 1, callbacks: [std::ptr::null(); 16] };
}

macro_rules! api {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub struct Api { $(pub $name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }

        impl Api {
            unsafe fn load(lib: &libloading::Library) -> std::result::Result<Self, libloading::Error> {
                // SAFETY: the signatures below match the public Pdfium headers.
                unsafe { Ok(Self { $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())?,)* }) }
            }
        }
    };
}

api! {
    FPDF_InitLibrary: fn();
    FPDF_LoadMemDocument64: fn(*const c_void, usize, *const c_char) -> Handle;
    FPDF_CloseDocument: fn(Handle);
    FPDF_GetLastError: fn() -> c_ulong;
    FPDF_GetPageCount: fn(Handle) -> c_int;
    FPDF_GetDocPermissions: fn(Handle) -> c_ulong;
    FPDF_GetDocUserPermissions: fn(Handle) -> c_ulong;
    FPDF_GetSecurityHandlerRevision: fn(Handle) -> c_int;
    FPDF_SaveAsCopy: fn(Handle, *mut FileWrite, c_ulong) -> c_int;
    FPDF_GetMetaText: fn(Handle, *const c_char, *mut c_void, c_ulong) -> c_ulong;
    FPDF_LoadPage: fn(Handle, c_int) -> Handle;
    FPDF_ClosePage: fn(Handle);
    FPDF_GetPageWidthF: fn(Handle) -> c_float;
    FPDF_GetPageHeightF: fn(Handle) -> c_float;
    FPDF_GetPageBoundingBox: fn(Handle, *mut RectF) -> c_int;
    FPDFPage_GetRotation: fn(Handle) -> c_int;
    FPDFPage_Flatten: fn(Handle, c_int) -> c_int;
    FPDFPage_GetAnnotCount: fn(Handle) -> c_int;
    FPDFPage_GetAnnot: fn(Handle, c_int) -> Handle;
    FPDFPage_CloseAnnot: fn(Handle);
    FPDFAnnot_GetSubtype: fn(Handle) -> c_int;
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, *mut c_void, c_int) -> Handle;
    FPDFBitmap_FillRect: fn(Handle, c_int, c_int, c_int, c_int, c_ulong) -> c_int;
    FPDFBitmap_GetBuffer: fn(Handle) -> *mut c_void;
    FPDFBitmap_GetWidth: fn(Handle) -> c_int;
    FPDFBitmap_GetHeight: fn(Handle) -> c_int;
    FPDFBitmap_GetStride: fn(Handle) -> c_int;
    FPDFBitmap_GetFormat: fn(Handle) -> c_int;
    FPDFBitmap_Destroy: fn(Handle);
    FPDF_RenderPageBitmap: fn(Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDFDOC_InitFormFillEnvironment: fn(Handle, *mut FormInfo) -> Handle;
    FPDFDOC_ExitFormFillEnvironment: fn(Handle);
    FORM_OnBeforeClosePage: fn(Handle, Handle);
    FPDF_FFLDraw: fn(Handle, Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDFText_LoadPage: fn(Handle) -> Handle;
    FPDFText_ClosePage: fn(Handle);
    FPDFText_CountChars: fn(Handle) -> c_int;
    FPDFText_GetUnicode: fn(Handle, c_int) -> c_uint;
    FPDFText_IsGenerated: fn(Handle, c_int) -> c_int;
    FPDFText_HasUnicodeMapError: fn(Handle, c_int) -> c_int;
    FPDFText_GetFontSize: fn(Handle, c_int) -> c_double;
    FPDFText_GetFontInfo: fn(Handle, c_int, *mut c_void, c_ulong, *mut c_int) -> c_ulong;
    FPDFText_GetFontWeight: fn(Handle, c_int) -> c_int;
    FPDFText_GetFillColor: fn(Handle, c_int, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    FPDFText_GetTextObject: fn(Handle, c_int) -> Handle;
    FPDFText_GetLooseCharBox: fn(Handle, c_int, *mut RectF) -> c_int;
    FPDFText_GetCharOrigin: fn(Handle, c_int, *mut c_double, *mut c_double) -> c_int;
    FPDFText_GetMatrix: fn(Handle, c_int, *mut Matrix) -> c_int;
    FPDFPage_CountObjects: fn(Handle) -> c_int;
    FPDFPage_GetObject: fn(Handle, c_int) -> Handle;
    FPDFPageObj_GetType: fn(Handle) -> c_int;
    FPDFPageObj_GetMatrix: fn(Handle, *mut Matrix) -> c_int;
    FPDFPageObj_SetMatrix: fn(Handle, *const Matrix) -> c_int;
    FPDFPageObj_HasTransparency: fn(Handle) -> c_int;
    FPDFFormObj_CountObjects: fn(Handle) -> c_int;
    FPDFFormObj_GetObject: fn(Handle, c_ulong) -> Handle;
    FPDFImageObj_GetRenderedBitmap: fn(Handle, Handle, Handle) -> Handle;
    FPDFImageObj_GetBitmap: fn(Handle) -> Handle;
    FPDFImageObj_GetImageDataRaw: fn(Handle, *mut c_void, c_ulong) -> c_ulong;
    FPDFImageObj_GetImageFilterCount: fn(Handle) -> c_int;
    FPDFImageObj_GetImageFilter: fn(Handle, c_int, *mut c_void, c_ulong) -> c_ulong;
    FPDFImageObj_GetImagePixelSize: fn(Handle, *mut c_uint, *mut c_uint) -> c_int;
    FPDFPath_CountSegments: fn(Handle) -> c_int;
    FPDFPath_GetPathSegment: fn(Handle, c_int) -> Handle;
    FPDFPath_GetDrawMode: fn(Handle, *mut c_int, *mut c_int) -> c_int;
    FPDFPathSegment_GetPoint: fn(Handle, *mut c_float, *mut c_float) -> c_int;
    FPDFPathSegment_GetType: fn(Handle) -> c_int;
    FPDFPathSegment_GetClose: fn(Handle) -> c_int;
}

static BOUND: Mutex<Option<&'static Api>> = Mutex::new(None);

/// Pdfium is not thread-safe at all: every call happens while holding this.
static CALLS: Mutex<()> = Mutex::new(());

pub fn lock() -> MutexGuard<'static, ()> {
    CALLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Binds on first use. A failure is not remembered, so a corrected path works later.
pub fn api(dll: &Path) -> Result<&'static Api> {
    let mut bound = BOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(api) = *bound {
        return Ok(api);
    }
    let unavailable = |e: libloading::Error| ConvertError::EngineUnavailable(format!("pdfium: {e}"));
    let path = std::path::absolute(dll)?;
    // SAFETY: loading Pdfium runs only its own initialisers; it is leaked, so pointers stay valid.
    unsafe {
        let lib = Box::leak(Box::new(libloading::Library::new(path).map_err(unavailable)?));
        let api: &'static Api = Box::leak(Box::new(Api::load(lib).map_err(unavailable)?));
        let _calls = lock();
        (api.FPDF_InitLibrary)();
        *bound = Some(api);
        Ok(api)
    }
}
