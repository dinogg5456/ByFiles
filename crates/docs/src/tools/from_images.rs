use super::picture::{Jpeg, embed, embed_lossy, placement};
use super::stamp::{numbers, op};
use super::{bad_pdf, pages::set_tree};
use crate::images::{Source, each_frame};
use byfiles_core::{ConvertError, JobCtx, PageSize, Result, detect_format};
use image::metadata::Orientation;
use lopdf::content::Content;
use lopdf::{Dictionary, Document, ObjectId, Stream, dictionary};
use std::path::PathBuf;

const MM: f32 = 72.0 / 25.4;
/// Long side of A4: pages that follow the picture do not get bigger.
const LONGEST: f32 = 841.89;

struct Sheet {
    size: PageSize,
    margin: f32,
}

impl Sheet {
    fn new(size: PageSize, margin: f32) -> Result<Self> {
        let max = match size {
            PageSize::Fit => 100.0,
            // At least a third of the short side remains.
            PageSize::A4 | PageSize::Letter => 70.0,
        };
        if !(0.0..=max).contains(&margin) {
            return Err(ConvertError::InvalidOption(format!("margin {margin}: from 0 to {max} mm")));
        }
        Ok(Self { size, margin: margin * MM })
    }

    /// Page size, and the picture's rectangle in it.
    fn lay(&self, w: f32, h: f32) -> ([f32; 2], [f32; 4]) {
        let m = self.margin;
        let (short, long) = match self.size {
            PageSize::Fit => {
                let k = (LONGEST / w.max(h)).min(72.0 / 150.0);
                // A PDF page has at least 3 points per side.
                let (w, h) = ((w * k).max(3.0), (h * k).max(3.0));
                return ([w + 2.0 * m, h + 2.0 * m], [m, m, w, h]);
            }
            PageSize::A4 => (595.28, LONGEST),
            PageSize::Letter => (612.0, 792.0),
        };
        let page = if w > h { [long, short] } else { [short, long] };
        // Tiny pictures are not blown up beyond a point per pixel.
        let k = ((page[0] - 2.0 * m) / w).min((page[1] - 2.0 * m) / h).min(1.0);
        let (w, h) = (w * k, h * k);
        (page, [(page[0] - w) / 2.0, (page[1] - h) / 2.0, w, h])
    }
}

pub fn run(inputs: &[PathBuf], size: PageSize, margin: f32, ctx: &JobCtx) -> Result<Document> {
    let sheet = Sheet::new(size, margin)?;
    let mut pdf = Document::with_version("1.7");
    let root = pdf.new_object_id();
    let mut pages: Vec<ObjectId> = Vec::new();
    for (n, path) in inputs.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.95 * n as f32 / inputs.len() as f32, "converting");
        let format = detect_format(path).map_or("", |f| f.id);
        each_frame(path, format, &mut |frame| {
            ctx.check()?;
            let (id, w, h, turn) = put(&mut pdf, frame)?;
            let turned = matches!(
                turn,
                Orientation::Rotate90
                    | Orientation::Rotate270
                    | Orientation::Rotate90FlipH
                    | Orientation::Rotate270FlipH
            );
            let (w, h) = if turned { (h, w) } else { (w, h) };
            let (page, [x, y, pw, ph]) = sheet.lay(w as f32, h as f32);
            let operations = vec![op("cm", numbers(&placement(turn, x, y, pw, ph))), op("Do", vec!["Im".into()])];
            let data = Content { operations }.encode().map_err(bad_pdf)?;
            let content = pdf.add_object(Stream::new(Dictionary::new(), data));
            pages.push(pdf.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => root,
                "MediaBox" => numbers(&[0.0, 0.0, page[0], page[1]]),
                "Contents" => content,
                "Resources" => dictionary! { "XObject" => dictionary! { "Im" => id } },
            }));
            Ok(())
        })?;
    }
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog" });
    pdf.trailer.set("Root", catalog);
    set_tree(&mut pdf, root, &pages)?;
    Ok(pdf)
}

fn put(pdf: &mut Document, frame: Source) -> Result<(ObjectId, u32, u32, Orientation)> {
    if let Some(jpeg) = frame.jpeg.as_deref().and_then(Jpeg::read) {
        let (w, h) = (jpeg.width, jpeg.height);
        return Ok((jpeg.embed(pdf, frame.icc), w, h, frame.turn));
    }
    let (w, h) = (frame.image.width(), frame.image.height());
    let id = if frame.lossy && !frame.image.color().has_alpha() {
        embed_lossy(pdf, &frame.image.into_rgb8(), frame.icc, 92)?
    } else {
        embed(pdf, frame.image, frame.icc)?
    };
    Ok((id, w, h, frame.turn))
}
