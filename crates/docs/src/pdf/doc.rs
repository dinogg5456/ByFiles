//! Safe wrapper over an open PDF. Each method holds the Pdfium lock only while it runs, so several
//! jobs advance page by page at the same time.
use super::ffi::{self, Api, FileWrite, FormInfo, Handle, Matrix, RectF};
use crate::util::{failed, invalid};
use byfiles_core::{ConvertError, Result};
use image::{DynamicImage, RgbImage, RgbaImage};
use std::collections::HashMap;
use std::ffi::{CString, c_int, c_ulong, c_void};
use std::path::Path;
use std::sync::Arc;

const MODIFY: u32 = 1 << 3;
const COPY: u32 = 1 << 4;

pub struct PdfDoc {
    pub(super) api: &'static Api,
    pub(super) handle: Handle,
    pub pages: usize,
    // Pdfium reads from this buffer for as long as the document is open.
    pub(crate) data: Arc<Vec<u8>>,
}

impl Drop for PdfDoc {
    fn drop(&mut self) {
        let _g = ffi::lock();
        // SAFETY: the handle is valid and closed exactly once.
        unsafe { (self.api.FPDF_CloseDocument)(self.handle) }
    }
}

/// Position of a page in "visual" space: points, origin at the top left corner as displayed.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub bbox: RectF,
    /// Clockwise quarter turns.
    pub turns: u8,
}

impl Frame {
    fn dims(&self) -> (f32, f32) {
        (self.bbox.right - self.bbox.left, self.bbox.top - self.bbox.bottom)
    }

    pub fn size(&self) -> (f32, f32) {
        let (w, h) = self.dims();
        if self.turns.is_multiple_of(2) { (w, h) } else { (h, w) }
    }

    pub fn map(&self, x: f32, y: f32) -> (f32, f32) {
        let (w, h) = self.dims();
        let (x, y) = (x - self.bbox.left, y - self.bbox.bottom);
        match self.turns % 4 {
            0 => (x, h - y),
            1 => (y, x),
            2 => (w - x, y),
            _ => (h - y, w - x),
        }
    }

    pub fn map_rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_points(&[self.map(x0, y0), self.map(x1, y1)])
    }
}

/// Visual space, y grows downwards.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn from_points(p: &[(f32, f32)]) -> Self {
        p.iter().fold(Self { x0: f32::MAX, y0: f32::MAX, x1: f32::MIN, y1: f32::MIN }, |r, &(x, y)| Self {
            x0: r.x0.min(x),
            y0: r.y0.min(y),
            x1: r.x1.max(x),
            y1: r.y1.max(y),
        })
    }

    pub fn union(&self, o: &Rect) -> Rect {
        Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FontInfo {
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub color: Option<[u8; 3]>,
}

#[derive(Debug, Clone)]
pub struct Glyph {
    pub c: char,
    pub rect: Rect,
    pub baseline: f32,
    pub size: f32,
    pub font: Arc<FontInfo>,
    /// The file has a blank right before it.
    pub space_before: bool,
}

#[derive(Debug, Clone)]
pub struct Picture {
    pub rect: Rect,
    pub data: Arc<Vec<u8>>,
    pub kind: &'static str,
}

/// Everything read from a page, in visual space.
#[derive(Debug, Clone, Default)]
pub struct RawPage {
    pub width: f32,
    pub height: f32,
    /// Clockwise quarter turns from the page as displayed to this space, where the text runs level.
    pub turned: u8,
    pub glyphs: Vec<Glyph>,
    /// Text not running left to right, in reading order.
    pub sideways: Vec<String>,
    pub pictures: Vec<Picture>,
    /// Thin rules: horizontal (y0 == y1) or vertical (x0 == x1).
    pub rules: Vec<Rect>,
    /// Glyphs whose code has no known character.
    pub unmapped: usize,
    pub has_images: bool,
}

impl RawPage {
    /// Without a usable text layer but with something to look at.
    pub fn needs_ocr(&self) -> bool {
        let text = self.glyphs.len() + self.sideways.iter().map(String::len).sum::<usize>();
        (text < 4 && (self.has_images || text > 0)) || self.unmapped * 2 > text.max(1)
    }
}

pub enum Bitmap {
    Rgb(RgbImage),
    Rgba(RgbaImage),
}

impl PdfDoc {
    pub fn open(dll: &Path, path: &Path, password: Option<&str>) -> Result<Self> {
        Self::from_bytes(dll, Arc::new(crate::util::read_file(path)?), password)
    }

    pub fn from_bytes(dll: &Path, data: Arc<Vec<u8>>, password: Option<&str>) -> Result<Self> {
        let api = ffi::api(dll)?;
        let password = match password {
            Some(p) if !p.is_empty() => Some(CString::new(p).map_err(|_| ConvertError::Password)?),
            _ => None,
        };
        let _g = ffi::lock();
        // SAFETY: `data` outlives the document (kept in the struct) and the lock is held.
        unsafe {
            let pw = password.as_ref().map_or(std::ptr::null(), |p| p.as_ptr());
            let handle = (api.FPDF_LoadMemDocument64)(data.as_ptr().cast(), data.len(), pw);
            if handle.is_null() {
                return Err(match (api.FPDF_GetLastError)() {
                    4 => ConvertError::Password,
                    5 => invalid("unsupported PDF security"),
                    code => invalid(format!("Pdfium error {code}")),
                });
            }
            let pages = (api.FPDF_GetPageCount)(handle).max(0) as usize;
            let doc = Self { api, handle, pages, data };
            if pages == 0 {
                drop(_g);
                drop(doc);
                return Err(invalid("the PDF has no pages"));
            }
            Ok(doc)
        }
    }

    pub fn is_encrypted(&self) -> bool {
        let _g = ffi::lock();
        // SAFETY: valid handle, lock held.
        unsafe { (self.api.FPDF_GetSecurityHandlerRevision)(self.handle) >= 0 }
    }

    pub fn permissions(&self) -> u32 {
        let _g = ffi::lock();
        // SAFETY: valid handle, lock held.
        unsafe { (self.api.FPDF_GetDocPermissions)(self.handle) }
    }

    /// What someone without the owner password may do.
    pub fn user_permissions(&self) -> u32 {
        let _g = ffi::lock();
        // SAFETY: valid handle, lock held.
        unsafe { (self.api.FPDF_GetDocUserPermissions)(self.handle) }
    }

    /// The author may forbid copying or editing: the owner password lifts it.
    pub fn require_copy(&self) -> Result<()> {
        if self.permissions() & COPY == 0 { Err(ConvertError::Password) } else { Ok(()) }
    }

    pub fn require_modify(&self) -> Result<()> {
        if self.permissions() & MODIFY == 0 { Err(ConvertError::Password) } else { Ok(()) }
    }

    pub fn meta(&self, tag: &str) -> Option<String> {
        let tag = CString::new(tag).ok()?;
        let _g = ffi::lock();
        // SAFETY: the buffer has the length passed; lock held.
        let text = unsafe {
            let n = (self.api.FPDF_GetMetaText)(self.handle, tag.as_ptr(), std::ptr::null_mut(), 0);
            let mut buf = vec![0u16; n as usize / 2];
            (self.api.FPDF_GetMetaText)(self.handle, tag.as_ptr(), buf.as_mut_ptr().cast(), n);
            String::from_utf16_lossy(&buf)
        };
        let text = text.trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Rewrites the document without encryption, repairing its cross-reference table on the way.
    pub fn save_plain(&self) -> Result<Vec<u8>> {
        unsafe extern "C" fn write(this: *mut FileWrite, data: *const c_void, size: c_ulong) -> c_int {
            // SAFETY: Pdfium passes back our own struct and a readable block.
            unsafe { (*this).out.extend_from_slice(std::slice::from_raw_parts(data.cast(), size as usize)) };
            1
        }
        let mut sink = FileWrite { version: 1, write, out: Vec::new() };
        let _g = ffi::lock();
        const REMOVE_SECURITY: c_ulong = 1 << 2;
        // SAFETY: valid handle; `sink` lives through the call; lock held.
        let ok = unsafe { (self.api.FPDF_SaveAsCopy)(self.handle, &mut sink, REMOVE_SECURITY) };
        if ok == 0 || sink.out.is_empty() { Err(failed("Pdfium could not rewrite the PDF")) } else { Ok(sink.out) }
    }

    /// Page size as displayed, in points.
    pub fn page_size(&self, index: usize) -> Result<(f32, f32)> {
        let _g = ffi::lock();
        let page = PageGuard::load(self, index)?;
        // SAFETY: valid page, lock held.
        unsafe { Ok(((self.api.FPDF_GetPageWidthF)(page.h), (self.api.FPDF_GetPageHeightF)(page.h))) }
    }

    pub fn render_dpi(&self, index: usize, dpi: f32) -> Result<RgbImage> {
        let (w, h) = self.page_size(index)?;
        self.render(index, (w * dpi / 72.0).round() as u32, (h * dpi / 72.0).round() as u32)
    }

    /// Renders to about this size; huge requests are scaled down to stay within memory.
    pub fn render(&self, index: usize, width: u32, height: u32) -> Result<RgbImage> {
        let (mut w, mut h) = (width.max(1) as f64, height.max(1) as f64);
        let shrink = (120e6 / (w * h)).sqrt().min(30000.0 / w.max(h)).min(1.0);
        w = (w * shrink).max(1.0);
        h = (h * shrink).max(1.0);
        let (w, h) = (w as c_int, h as c_int);
        let _g = ffi::lock();
        let page = PageGuard::load(self, index)?;
        const BGRX: c_int = 3;
        const ANNOTATIONS: c_int = 1;
        // SAFETY: valid page and bitmap, lock held.
        unsafe {
            let bmp = (self.api.FPDFBitmap_CreateEx)(w, h, BGRX, std::ptr::null_mut(), 0);
            if bmp.is_null() {
                return Err(failed("not enough memory to render the page"));
            }
            let bmp = BitmapGuard { api: self.api, h: bmp };
            (self.api.FPDFBitmap_FillRect)(bmp.h, 0, 0, w, h, 0xFFFF_FFFF);
            (self.api.FPDF_RenderPageBitmap)(bmp.h, page.h, 0, 0, w, h, 0, ANNOTATIONS);
            if page.has_widgets() {
                // Form fields are not annotations for the call above.
                let mut info = FormInfo::NONE;
                let form = (self.api.FPDFDOC_InitFormFillEnvironment)(self.handle, &mut info);
                if !form.is_null() {
                    (self.api.FPDF_FFLDraw)(form, bmp.h, page.h, 0, 0, w, h, 0, ANNOTATIONS);
                    (self.api.FORM_OnBeforeClosePage)(page.h, form);
                    (self.api.FPDFDOC_ExitFormFillEnvironment)(form);
                }
            }
            match bmp.copy() {
                Some(Bitmap::Rgb(img)) => Ok(img),
                Some(Bitmap::Rgba(img)) => Ok(DynamicImage::ImageRgba8(img).into_rgb8()),
                None => Err(failed("the page could not be rendered")),
            }
        }
    }

    /// Reads text, rules and optionally pictures. Filled form fields count as text.
    pub fn read_page(&self, index: usize, with_pictures: bool) -> Result<RawPage> {
        let _g = ffi::lock();
        let mut page = PageGuard::load(self, index)?;
        if page.has_widgets() {
            // SAFETY: only changes the copy in memory; lock held.
            unsafe { (self.api.FPDFPage_Flatten)(page.h, 0) };
            drop(page);
            page = PageGuard::load(self, index)?;
        }
        let mut frame = page.frame();
        let mut out = RawPage::default();
        let shown = frame.turns;
        page.read_text(&mut frame, &mut out);
        out.turned = (frame.turns + 4 - shown) % 4;
        (out.width, out.height) = frame.size();
        page.visit_objects(&mut |obj, kind, ctm| match kind {
            IMAGE => {
                out.has_images = true;
                if with_pictures && let Some(p) = page.picture(obj, ctm, &frame) {
                    out.pictures.push(p);
                }
            }
            PATH => page.read_rules(obj, ctm, &frame, &mut out.rules),
            _ => {}
        });
        Ok(out)
    }

    /// Embedded images at their native resolution, for "extract images".
    pub fn page_images(&self, index: usize) -> Result<Vec<(Vec<u8>, &'static str)>> {
        let _g = ffi::lock();
        let page = PageGuard::load(self, index)?;
        let mut out = Vec::new();
        page.visit_objects(&mut |obj, kind, _| {
            if kind == IMAGE
                && let Some(img) = page.encode_image(obj, true, 0)
            {
                out.push(img);
            }
        });
        Ok(out)
    }
}

const PATH: c_int = 2;
const IMAGE: c_int = 3;
const FORM: c_int = 5;

struct PageGuard<'a> {
    doc: &'a PdfDoc,
    h: Handle,
}

impl Drop for PageGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: created under the lock, which outlives every guard.
        unsafe { (self.doc.api.FPDF_ClosePage)(self.h) }
    }
}

struct BitmapGuard {
    api: &'static Api,
    h: Handle,
}

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        // SAFETY: owned bitmap destroyed once.
        unsafe { (self.api.FPDFBitmap_Destroy)(self.h) }
    }
}

impl BitmapGuard {
    fn copy(&self) -> Option<Bitmap> {
        // SAFETY: Pdfium guarantees `stride * height` readable bytes.
        unsafe {
            let (w, h) = ((self.api.FPDFBitmap_GetWidth)(self.h), (self.api.FPDFBitmap_GetHeight)(self.h));
            let stride = (self.api.FPDFBitmap_GetStride)(self.h);
            let format = (self.api.FPDFBitmap_GetFormat)(self.h);
            let buf = (self.api.FPDFBitmap_GetBuffer)(self.h) as *const u8;
            if w <= 0 || h <= 0 || stride <= 0 || buf.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(buf, stride as usize * h as usize);
            let rows = data.chunks_exact(stride as usize);
            let (w, h) = (w as usize, h as usize);
            let bpp = match format {
                1 => 1,
                2 => 3,
                3..=5 => 4,
                _ => return None,
            };
            if format >= 4 {
                let mut out = Vec::with_capacity(w * h * 4);
                for row in rows {
                    for p in row[..w * 4].as_chunks::<4>().0 {
                        let un = |c: u8| {
                            if format == 5 && p[3] > 0 { (c as u32 * 255 / p[3] as u32).min(255) as u8 } else { c }
                        };
                        out.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), p[3]]);
                    }
                }
                return RgbaImage::from_raw(w as u32, h as u32, out).map(Bitmap::Rgba);
            }
            let mut out = Vec::with_capacity(w * h * 3);
            for row in rows {
                for p in row[..w * bpp].chunks_exact(bpp) {
                    if bpp == 1 {
                        out.extend_from_slice(&[p[0]; 3])
                    } else {
                        out.extend_from_slice(&[p[2], p[1], p[0]])
                    }
                }
            }
            RgbImage::from_raw(w as u32, h as u32, out).map(Bitmap::Rgb)
        }
    }
}

// All methods below run with the Pdfium lock held by the caller, on valid handles.
impl<'a> PageGuard<'a> {
    fn load(doc: &'a PdfDoc, index: usize) -> Result<Self> {
        // SAFETY: valid document, lock held; Pdfium checks the index.
        let h = unsafe { (doc.api.FPDF_LoadPage)(doc.handle, index as c_int) };
        if h.is_null() { Err(invalid(format!("page {} is damaged", index + 1))) } else { Ok(Self { doc, h }) }
    }

    fn has_widgets(&self) -> bool {
        const WIDGET: c_int = 20;
        let api = self.doc.api;
        // SAFETY: see above.
        unsafe {
            (0..(api.FPDFPage_GetAnnotCount)(self.h)).any(|i| {
                let a = (api.FPDFPage_GetAnnot)(self.h, i);
                if a.is_null() {
                    return false;
                }
                let widget = (api.FPDFAnnot_GetSubtype)(a) == WIDGET;
                (api.FPDFPage_CloseAnnot)(a);
                widget
            })
        }
    }

    fn frame(&self) -> Frame {
        let mut bbox = RectF::default();
        // SAFETY: see above.
        let turns = unsafe {
            (self.doc.api.FPDF_GetPageBoundingBox)(self.h, &mut bbox);
            (self.doc.api.FPDFPage_GetRotation)(self.h).rem_euclid(4) as u8
        };
        Frame { bbox, turns }
    }

    /// Turns `frame` when most text runs sideways, so tables printed that way read normally.
    fn read_text(&self, frame: &mut Frame, out: &mut RawPage) {
        const SLANTED: u8 = 4;
        struct Raw {
            c: char,
            b: RectF,
            origin: (f32, f32),
            size: f32,
            quarter: u8,
            font: Arc<FontInfo>,
        }
        let api = self.doc.api;
        let mut raw: Vec<Option<Raw>> = Vec::new();
        // SAFETY: see above.
        unsafe {
            let tp = (api.FPDFText_LoadPage)(self.h);
            if tp.is_null() {
                return;
            }
            let mut fonts: HashMap<Handle, Arc<FontInfo>> = HashMap::new();
            let mut high = 0u32;
            for i in 0..(api.FPDFText_CountChars)(tp) {
                let mut code = (api.FPDFText_GetUnicode)(tp, i);
                if (0xD800..0xDC00).contains(&code) {
                    high = code;
                    continue;
                }
                if (0xDC00..0xE000).contains(&code) && high != 0 {
                    code = 0x10000 + ((high - 0xD800) << 10) + (code - 0xDC00);
                }
                high = 0;
                let generated = (api.FPDFText_IsGenerated)(tp, i) == 1;
                if !generated && (api.FPDFText_HasUnicodeMapError)(tp, i) == 1 {
                    out.unmapped += 1;
                }
                let c = match char::from_u32(code) {
                    // Pdfium marks a hyphen at the end of a line with U+0002.
                    Some('\u{2}') => '-',
                    Some('\u{a0}' | '\u{ad}') => ' ',
                    Some(c) => c,
                    None => continue,
                };
                if generated || c.is_whitespace() || c.is_control() {
                    raw.push(None);
                    continue;
                }
                let (mut b, mut x, mut y, mut m) = (RectF::default(), 0f64, 0f64, Matrix::IDENTITY);
                if (api.FPDFText_GetLooseCharBox)(tp, i, &mut b) == 0 {
                    continue;
                }
                (api.FPDFText_GetCharOrigin)(tp, i, &mut x, &mut y);
                (api.FPDFText_GetMatrix)(tp, i, &mut m);
                let angle = m.b.atan2(m.a).to_degrees() / 90.0;
                // Slanted text, usually a watermark, goes with what is not in the direction of the page.
                let slanted = (angle - angle.round()).abs() > 0.1;
                let quarter = if slanted { SLANTED } else { (angle.round() as i32).rem_euclid(4) as u8 };
                let size = (api.FPDFText_GetFontSize)(tp, i) as f32 * m.c.hypot(m.d);
                let object = (api.FPDFText_GetTextObject)(tp, i);
                let font = fonts.entry(object).or_insert_with(|| Arc::new(font_info(api, tp, i, &m))).clone();
                raw.push(Some(Raw {
                    c,
                    b,
                    origin: (x as f32, y as f32),
                    size: size.clamp(1.0, 1000.0),
                    quarter,
                    font,
                }));
            }
            (api.FPDFText_ClosePage)(tp);
        }
        let mut count = [0usize; SLANTED as usize + 1];
        raw.iter().flatten().for_each(|r| count[r.quarter as usize] += 1);
        let main = (0..4).max_by_key(|&q| (count[q], q == frame.turns as usize)).unwrap_or(0) as u8;
        // Text at `main` counterclockwise quarters is level once the page turns the same clockwise.
        frame.turns = main;
        let mut side = String::new();
        let mut space_before = false;
        for r in raw {
            let blank = r.is_none();
            match r {
                Some(r) if r.quarter == main => {
                    out.glyphs.push(Glyph {
                        c: r.c,
                        rect: frame.map_rect(r.b.left, r.b.bottom, r.b.right, r.b.top),
                        baseline: frame.map(r.origin.0, r.origin.1).1,
                        size: r.size,
                        font: r.font,
                        space_before,
                    });
                }
                Some(r) => side.push(r.c),
                None if !side.is_empty() && !side.ends_with(' ') => side.push(' '),
                None => {}
            }
            space_before = blank;
        }
        let side = side.trim();
        if !side.is_empty() {
            out.sideways.push(side.to_string());
        }
    }

    fn visit_objects(&self, f: &mut dyn FnMut(Handle, c_int, &Matrix)) {
        let api = self.doc.api;
        // SAFETY: see above.
        unsafe {
            for i in 0..(api.FPDFPage_CountObjects)(self.h) {
                visit(api, (api.FPDFPage_GetObject)(self.h, i), &Matrix::IDENTITY, 0, f);
            }
        }
    }

    fn picture(&self, obj: Handle, ctm: &Matrix, frame: &Frame) -> Option<Picture> {
        let mut m = Matrix::IDENTITY;
        // SAFETY: see above.
        unsafe { (self.doc.api.FPDFPageObj_GetMatrix)(obj, &mut m) };
        let full = m.then(ctm);
        let corners = [(0., 0.), (1., 0.), (0., 1.), (1., 1.)].map(|(x, y)| {
            let p = full.apply(x, y);
            frame.map(p.0, p.1)
        });
        let rect = Rect::from_points(&corners);
        if rect.w() < 6.0 || rect.h() < 6.0 {
            return None;
        }
        // Upright and unmirrored images can keep their original JPEG.
        let upright = full.b.abs() < 1e-3 && full.c.abs() < 1e-3 && full.a > 0.0 && full.d > 0.0;
        let (data, kind) = self.encode_image(obj, upright && frame.turns == 0, frame.turns)?;
        Some(Picture { rect, data: Arc::new(data), kind })
    }

    /// Original JPEG when `raw` allows it; otherwise decoded with its mask applied.
    fn encode_image(&self, obj: Handle, raw: bool, turns: u8) -> Option<(Vec<u8>, &'static str)> {
        let api = self.doc.api;
        // SAFETY: see above; buffers have the sizes passed.
        unsafe {
            let (mut pw, mut ph) = (0, 0);
            (api.FPDFImageObj_GetImagePixelSize)(obj, &mut pw, &mut ph);
            if pw < 2 || ph < 2 || pw as u64 * ph as u64 > 200_000_000 {
                return None;
            }
            let masked = (api.FPDFPageObj_HasTransparency)(obj) == 1;
            if raw && !masked && self.is_jpeg(obj) {
                let n = (api.FPDFImageObj_GetImageDataRaw)(obj, std::ptr::null_mut(), 0);
                let mut data = vec![0u8; n as usize];
                (api.FPDFImageObj_GetImageDataRaw)(obj, data.as_mut_ptr().cast(), n);
                // CMYK JPEG is poorly supported outside PDF, so only grey and RGB go through.
                if jpeg_channels(&data).is_some_and(|c| c == 1 || c == 3) {
                    return Some((data, "jpeg"));
                }
            }
            let mut m = Matrix::IDENTITY;
            (api.FPDFPageObj_GetMatrix)(obj, &mut m);
            let (sx, sy) = (m.a.hypot(m.b), m.c.hypot(m.d));
            if sx <= 0.0 || sy <= 0.0 {
                return None;
            }
            // GetRenderedBitmap works at the size on the page: enlarge it to the image's own size.
            let (kx, ky) = (pw as f32 / sx, ph as f32 / sy);
            let big = Matrix { a: m.a * kx, b: m.b * kx, c: m.c * ky, d: m.d * ky, e: 0.0, f: 0.0 };
            (api.FPDFPageObj_SetMatrix)(obj, &big);
            let mut bmp = (api.FPDFImageObj_GetRenderedBitmap)(self.doc.handle, self.h, obj);
            (api.FPDFPageObj_SetMatrix)(obj, &m);
            if bmp.is_null() {
                bmp = (api.FPDFImageObj_GetBitmap)(obj);
            }
            if bmp.is_null() {
                return None;
            }
            let img = match (BitmapGuard { api, h: bmp }).copy()? {
                Bitmap::Rgb(i) => DynamicImage::ImageRgb8(i),
                Bitmap::Rgba(i) if i.pixels().all(|p| p[3] == 255) => {
                    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(i).into_rgb8())
                }
                Bitmap::Rgba(i) => DynamicImage::ImageRgba8(i),
            };
            let img = match turns % 4 {
                1 => img.rotate90(),
                2 => img.rotate180(),
                3 => img.rotate270(),
                _ => img,
            };
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).ok()?;
            Some((out.into_inner(), "png"))
        }
    }

    fn is_jpeg(&self, obj: Handle) -> bool {
        let api = self.doc.api;
        // SAFETY: see above.
        unsafe {
            if (api.FPDFImageObj_GetImageFilterCount)(obj) != 1 {
                return false;
            }
            let mut buf = [0u8; 32];
            let n = (api.FPDFImageObj_GetImageFilter)(obj, 0, buf.as_mut_ptr().cast(), 32) as usize;
            matches!(buf.get(..n.saturating_sub(1)), Some(b"DCTDecode" | b"DCT"))
        }
    }

    /// Collects straight horizontal and vertical strokes, and thin filled boxes drawn as lines.
    fn read_rules(&self, obj: Handle, ctm: &Matrix, frame: &Frame, out: &mut Vec<Rect>) {
        let api = self.doc.api;
        // SAFETY: see above.
        unsafe {
            let n = (api.FPDFPath_CountSegments)(obj);
            if !(2..=400).contains(&n) || out.len() > 20_000 {
                return;
            }
            let (mut fill, mut stroke) = (0, 0);
            (api.FPDFPath_GetDrawMode)(obj, &mut fill, &mut stroke);
            let mut m = Matrix::IDENTITY;
            (api.FPDFPageObj_GetMatrix)(obj, &mut m);
            let m = m.then(ctm);
            let mut shapes: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
            for i in 0..n {
                let seg = (api.FPDFPath_GetPathSegment)(obj, i);
                let (mut x, mut y) = (0.0, 0.0);
                (api.FPDFPathSegment_GetPoint)(seg, &mut x, &mut y);
                let p = m.apply(x, y);
                let p = frame.map(p.0, p.1);
                match (api.FPDFPathSegment_GetType)(seg) {
                    2 => shapes.push((vec![p], false)),
                    0 => match shapes.last_mut() {
                        Some(s) => s.0.push(p),
                        None => return,
                    },
                    _ => return,
                }
                if (api.FPDFPathSegment_GetClose)(seg) != 0
                    && let Some(s) = shapes.last_mut()
                {
                    s.1 = true;
                }
            }
            for (points, closed) in shapes {
                let r = Rect::from_points(&points);
                if stroke != 0 {
                    let last = closed.then(|| (points[points.len() - 1], points[0]));
                    for (a, b) in points.windows(2).map(|w| (w[0], w[1])).chain(last) {
                        push_rule(Rect::from_points(&[a, b]), 0.6, out);
                    }
                } else if fill != 0 && points.len() >= 4 {
                    push_rule(r, 2.5, out);
                }
            }
        }
    }
}

fn push_rule(r: Rect, thickness: f32, out: &mut Vec<Rect>) {
    if r.h() <= thickness && r.w() > 6.0 {
        let y = (r.y0 + r.y1) / 2.0;
        out.push(Rect { y0: y, y1: y, ..r });
    } else if r.w() <= thickness && r.h() > 6.0 {
        let x = (r.x0 + r.x1) / 2.0;
        out.push(Rect { x0: x, x1: x, ..r });
    }
}

/// SAFETY: `obj` valid (or null) and lock held.
unsafe fn visit(api: &Api, obj: Handle, ctm: &Matrix, depth: u8, f: &mut dyn FnMut(Handle, c_int, &Matrix)) {
    if obj.is_null() || depth > 8 {
        return;
    }
    unsafe {
        let kind = (api.FPDFPageObj_GetType)(obj);
        if kind == FORM {
            let mut m = Matrix::IDENTITY;
            (api.FPDFPageObj_GetMatrix)(obj, &mut m);
            let m = m.then(ctm);
            for i in 0..(api.FPDFFormObj_CountObjects)(obj).max(0) {
                visit(api, (api.FPDFFormObj_GetObject)(obj, i as c_ulong), &m, depth + 1, f);
            }
        } else {
            f(obj, kind, ctm);
        }
    }
}

/// SAFETY: valid text page and index, lock held.
unsafe fn font_info(api: &Api, tp: Handle, i: c_int, m: &Matrix) -> FontInfo {
    unsafe {
        let mut flags = 0;
        let mut buf = [0u8; 256];
        let n = (api.FPDFText_GetFontInfo)(tp, i, buf.as_mut_ptr().cast(), 256, &mut flags) as usize;
        let name = String::from_utf8_lossy(&buf[..n.saturating_sub(1).min(255)]).to_lowercase();
        let weight = (api.FPDFText_GetFontWeight)(tp, i);
        let (mut r, mut g, mut b, mut a) = (0, 0, 0, 255);
        (api.FPDFText_GetFillColor)(tp, i, &mut r, &mut g, &mut b, &mut a);
        // Near black is the default; near white would vanish on a white page.
        let light = (r * 3 + g * 6 + b) / 10;
        let color = (r.max(g).max(b) > 60 && light < 200).then_some([r as u8, g as u8, b as u8]);
        FontInfo {
            bold: weight >= 600
                || flags & (1 << 18) != 0
                || ["bold", "black", "heavy"].iter().any(|w| name.contains(w)),
            italic: flags & (1 << 6) != 0
                || name.contains("italic")
                || name.contains("oblique")
                || (m.c.abs() > 0.15 * m.d.abs() && m.b == 0.0),
            mono: flags & 1 != 0 || name.contains("courier") || name.contains("mono") || name.contains("consol"),
            color,
        }
    }
}

/// Component count from the frame header.
fn jpeg_channels(d: &[u8]) -> Option<u8> {
    let mut i = 2;
    while i + 9 < d.len() {
        if d[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = d[i + 1];
        if (0xC0..=0xCF).contains(&m) && ![0xC4, 0xC8, 0xCC].contains(&m) {
            return Some(d[i + 9]);
        }
        if m == 0xFF || m == 0x01 || (0xD0..=0xD8).contains(&m) {
            i += if m == 0xFF { 1 } else { 2 };
            continue;
        }
        i += 2 + u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
    }
    None
}
