//! One picture per slide, for PDF -> PowerPoint.
use super::Pack;
use byfiles_core::Result;
use std::path::Path;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TREE: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

pub struct Slides {
    zip: Pack,
    size: (i64, i64),
    count: usize,
}

fn rels(items: &[(&str, String)]) -> String {
    let mut s = format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for (i, (kind, target)) in items.iter().enumerate() {
        s.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>", i + 1));
    }
    s + "</Relationships>"
}

impl Slides {
    /// `size` in points: that of the first page. PowerPoint allows 1 to 56 inches.
    pub fn create(path: &Path, size: (f32, f32)) -> Result<Self> {
        let k = (4000.0 / size.0.max(size.1)).min(1.0);
        let emu = |v: f32| ((v * k).max(72.0) * 12700.0) as i64;
        Ok(Self { zip: Pack::create(path)?, size: (emu(size.0), emu(size.1)), count: 0 })
    }

    /// Adds a JPEG page of `w` x `h` pixels, centred.
    pub fn add(&mut self, jpeg: &[u8], w: u32, h: u32) -> Result<()> {
        self.count += 1;
        let n = self.count;
        let (sw, sh) = (self.size.0 as f64, self.size.1 as f64);
        let k = (sw / w as f64).min(sh / h as f64);
        let (cx, cy) = ((w as f64 * k) as i64, (h as f64 * k) as i64);
        let (x, y) = ((self.size.0 - cx) / 2, (self.size.1 - cy) / 2);
        self.zip.store(&format!("ppt/media/image{n}.jpg"), jpeg)?;
        self.zip.add(&format!("ppt/slides/slide{n}.xml"), format!("{HEAD}<p:sld {NS}><p:cSld><p:spTree>{TREE}<p:pic><p:nvPicPr><p:cNvPr id=\"2\" name=\"Page {n}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"))?;
        self.zip.add(
            &format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels(&[
                ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                ("image", format!("../media/image{n}.jpg")),
            ]),
        )
    }

    pub fn finish(mut self) -> Result<()> {
        let z = &mut self.zip;
        let mut types = format!(
            "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/><Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>"
        );
        let mut ids = String::new();
        let mut links =
            vec![("slideMaster", "slideMasters/slideMaster1.xml".to_string()), ("theme", "theme/theme1.xml".into())];
        for n in 1..=self.count {
            types.push_str(&format!("<Override PartName=\"/ppt/slides/slide{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"));
            links.push(("slide", format!("slides/slide{n}.xml")));
            ids.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + n, n + 2));
        }
        z.add("[Content_Types].xml", types + "</Types>")?;
        z.add("_rels/.rels", rels(&[("officeDocument", "ppt/presentation.xml".into())]))?;
        z.add("ppt/_rels/presentation.xml.rels", rels(&links))?;
        z.add("ppt/presentation.xml", format!("{HEAD}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", self.size.0, self.size.1))?;
        z.add("ppt/slideMasters/slideMaster1.xml", format!("{HEAD}<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst></p:sldMaster>"))?;
        z.add(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            rels(&[
                ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                ("theme", "../theme/theme1.xml".into()),
            ]),
        )?;
        z.add("ppt/slideLayouts/slideLayout1.xml", format!("{HEAD}<p:sldLayout {NS} type=\"blank\"><p:cSld name=\"Blank\"><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"))?;
        z.add(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            rels(&[("slideMaster", "../slideMasters/slideMaster1.xml".into())]),
        )?;
        z.add("ppt/theme/theme1.xml", theme())?;
        self.zip.finish()
    }
}

fn theme() -> String {
    let colors: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "1F2937"),
        ("lt2", "F3F4F6"),
        ("accent1", "2563EB"),
        ("accent2", "DC2626"),
        ("accent3", "16A34A"),
        ("accent4", "D97706"),
        ("accent5", "7C3AED"),
        ("accent6", "0891B2"),
        ("hlink", "2563EB"),
        ("folHlink", "7C3AED"),
    ]
    .iter()
    .map(|(n, c)| format!("<a:{n}><a:srgbClr val=\"{c}\"/></a:{n}>"))
    .collect();
    let font = "<a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"6350\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"ByFiles\"><a:themeElements><a:clrScheme name=\"ByFiles\">{colors}</a:clrScheme><a:fontScheme name=\"ByFiles\"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name=\"ByFiles\"><a:fillStyleLst>{}</a:fillStyleLst><a:lnStyleLst>{}</a:lnStyleLst><a:effectStyleLst>{}</a:effectStyleLst><a:bgFillStyleLst>{}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        fill.repeat(3),
        line.repeat(3),
        effect.repeat(3),
        fill.repeat(3)
    )
}
