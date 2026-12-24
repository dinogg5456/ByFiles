//! Text recognition with the engine included in Windows.
use crate::pdf::Rect;
use crate::util::failed;
use byfiles_core::{ConvertError, Result};
use image::{GrayImage, RgbImage, imageops};
use std::sync::OnceLock;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::core::HSTRING;

#[derive(Debug, Clone)]
pub struct OcrWord {
    pub text: String,
    /// Pixels of the image as recognised.
    pub rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct OcrResult {
    pub lines: Vec<Vec<OcrWord>>,
    /// Clockwise quarter turns applied to the image to make it readable.
    pub turns: u8,
    /// Size of the image after those turns.
    pub width: u32,
    pub height: u32,
    /// Radians the text leans clockwise. The boxes are where the words would be once straightened
    /// around the centre of the image.
    pub lean: f32,
}

/// Very frequent short words of the languages with Latin script: garbage rarely contains them.
const COMMON: &str = " de la el en que los las del un una por con para se su al es no the of and to in is for on it this \
    et le les des une est pour dans der die und das ist von mit den do da em os um uma com di il che per sono ";

impl OcrResult {
    fn words(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().flatten().map(|w| w.text.as_str())
    }

    fn common(&self) -> usize {
        self.words().filter(|w| w.len() > 1 && COMMON.contains(&format!(" {} ", w.to_lowercase()))).count()
    }

    /// How much this looks like real text.
    fn score(&self) -> usize {
        let good = |w: &&str| {
            let letters = w.chars().filter(|c| c.is_alphabetic()).count();
            // Capitals in the middle of a word come from reading it sideways or upside down.
            let odd =
                w.chars().zip(w.chars().skip(1)).any(|(a, b)| a.is_lowercase() && (b.is_uppercase() || b.is_numeric()));
            letters >= 3 && !odd
        };
        self.words().filter(good).map(str::len).sum::<usize>() + self.common() * 12
    }

    fn chars(&self) -> usize {
        self.words().map(str::len).sum()
    }

    fn doubtful(&self) -> bool {
        let latin = self.words().flat_map(str::chars).filter(|c| c.is_alphabetic()).all(|c| c < '\u{250}');
        let no_common = latin && self.words().count() >= 8 && self.common() == 0;
        no_common || self.score() * 2 < self.chars() || self.score() < 12
    }
}

/// Recognition always runs on a fresh thread in the multithreaded apartment, so callers may live in
/// any apartment, a UI thread included.
fn in_mta<T: Send>(f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    static MTA: OnceLock<()> = OnceLock::new();
    // SAFETY: keeps the process apartment alive; the cookie is deliberately never released.
    MTA.get_or_init(|| unsafe {
        let _ = CoIncrementMTAUsage();
    });
    std::thread::scope(|s| s.spawn(f).join().unwrap_or_else(|_| Err(failed("text recognition crashed"))))
}

fn available() -> Vec<String> {
    let list = || -> windows::core::Result<Vec<String>> {
        let langs = OcrEngine::AvailableRecognizerLanguages()?;
        langs.into_iter().map(|l| Ok(l.LanguageTag()?.to_string_lossy())).collect()
    };
    list().unwrap_or_default()
}

pub fn ocr_languages() -> Vec<String> {
    in_mta(|| Ok(available())).unwrap_or_default()
}

pub struct Recognizer {
    engine: OcrEngine,
    pub spanish: bool,
    max: u32,
}

type RawLine = Vec<(String, windows::Foundation::Rect)>;

impl Recognizer {
    /// `language` is BCP-47; "es" matches "es-MX" and the other way round.
    pub fn new(language: Option<&str>) -> Result<Self> {
        let language = language.map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned);
        in_mta(move || {
            let have = available();
            if have.is_empty() {
                return Err(ConvertError::InvalidOption("no OCR language is installed in Windows".into()));
            }
            let create = |tag: &str| -> windows::core::Result<OcrEngine> {
                OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(tag))?)
            };
            let engine = match language {
                Some(want) => {
                    let base = |t: &str| t.split('-').next().unwrap_or("").to_lowercase();
                    let found = have
                        .iter()
                        .find(|h| h.eq_ignore_ascii_case(&want))
                        .or_else(|| have.iter().find(|h| base(h) == base(&want)));
                    let Some(tag) = found else {
                        return Err(ConvertError::InvalidOption(format!(
                            "OCR language \"{want}\" is not installed in Windows (available: {})",
                            have.join(", ")
                        )));
                    };
                    create(tag)
                }
                None => OcrEngine::TryCreateFromUserProfileLanguages().or_else(|_| create(&have[0])),
            };
            let engine = engine.map_err(failed)?;
            let tag = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map_err(failed)?;
            Ok(Self {
                engine,
                spanish: tag.to_string_lossy().starts_with("es"),
                max: OcrEngine::MaxImageDimension().unwrap_or(2600),
            })
        })
    }

    /// Recognises an image, turning it when it is clearly not upright.
    pub fn recognize(&self, img: &RgbImage) -> Result<OcrResult> {
        let gray = imageops::grayscale(img);
        let mut best = self.pass(&gray, 0)?;
        if best.doubtful() {
            let upright = best.score();
            for turns in 1..4 {
                let turned = match turns {
                    1 => imageops::rotate90(&gray),
                    2 => imageops::rotate180(&gray),
                    _ => imageops::rotate270(&gray),
                };
                let other = self.pass(&turned, turns)?;
                if other.score() > best.score().max(upright * 5 / 4 + 12) {
                    best = other;
                }
            }
        }
        Ok(best)
    }

    /// One pass as it stands, for a piece of a page already known to be upright.
    pub fn recognize_upright(&self, img: &GrayImage) -> Result<OcrResult> {
        self.pass(img, 0)
    }

    fn pass(&self, img: &GrayImage, turns: u8) -> Result<OcrResult> {
        let (w, h) = img.dimensions();
        let long = w.max(h).max(1);
        // Small text needs more pixels; huge images are refused by the engine.
        let scale = if long > self.max {
            self.max as f32 / long as f32
        } else if long < 1400 {
            2.0
        } else {
            1.0
        };
        let resized;
        let src = if scale == 1.0 {
            img
        } else {
            let to = |v: u32| ((v as f32 * scale) as u32).clamp(1, self.max);
            resized = imageops::resize(img, to(w), to(h), imageops::FilterType::CatmullRom);
            &resized
        };
        // The engine rejects images under 40 pixels, so those get a white margin.
        let (sw, sh) = src.dimensions();
        let padded;
        let src = if sw < 50 || sh < 50 {
            let mut canvas = GrayImage::from_pixel(sw.max(50), sh.max(50), image::Luma([255]));
            imageops::overlay(&mut canvas, src, 0, 0);
            padded = canvas;
            &padded
        } else {
            src
        };
        let (lines, lean) = in_mta(|| self.run(src).map_err(failed))?;
        let back = |r: windows::Foundation::Rect| Rect {
            x0: r.X / scale,
            y0: r.Y / scale,
            x1: (r.X + r.Width) / scale,
            y1: (r.Y + r.Height) / scale,
        };
        let lines = lines
            .into_iter()
            .map(|l| l.into_iter().map(|(text, r)| OcrWord { text, rect: back(r) }).collect())
            .collect();
        Ok(OcrResult { lines, turns, width: w, height: h, lean })
    }

    fn run(&self, img: &GrayImage) -> windows::core::Result<(Vec<RawLine>, f32)> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(img.as_raw())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Gray8,
            img.width() as i32,
            img.height() as i32,
        )?;
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for w in line.Words()? {
                let text = w.Text()?.to_string_lossy();
                // In fonts like Arial the engine takes this l for a capital i.
                let text = match text.as_str() {
                    "EI" if self.spanish => "El".into(),
                    "AI" if self.spanish => "Al".into(),
                    _ => text,
                };
                words.push((text, w.BoundingRect()?));
            }
            if !words.is_empty() {
                lines.push(words);
            }
        }
        // Null when the text is level.
        let lean = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0);
        Ok((lines, (lean as f32).to_radians()))
    }
}
