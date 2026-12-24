#![allow(dead_code)]
use byfiles_core::*;
use byfiles_media::{MediaConfig, engines};
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tempfile::TempDir;

pub const RED: [u8; 3] = [220, 30, 30];
pub const GREEN: [u8; 3] = [30, 170, 60];
pub const BLUE: [u8; 3] = [40, 60, 210];
pub const YELLOW: [u8; 3] = [230, 210, 40];

/// The name has a space, an accent and an apostrophe on purpose.
pub fn temp() -> TempDir {
    tempfile::Builder::new().prefix("prueba ñandú d'á ").tempdir().unwrap()
}

pub fn images() -> Arc<dyn Engine> {
    engines(MediaConfig::default()).remove(0)
}

pub fn av() -> Arc<dyn Engine> {
    engines(MediaConfig::default()).remove(1)
}

pub fn job(input: &Path, to: &str, dir: &Path, options: ConvertOptions) -> ConvertJob {
    ConvertJob {
        input: input.into(),
        from: detect_format(input).expect("known extension").id,
        to: format_by_id(to).unwrap().id,
        output_dir: dir.into(),
        options,
    }
}

pub fn run(e: &Arc<dyn Engine>, input: &Path, to: &str, options: ConvertOptions) -> Result<Vec<PathBuf>> {
    let dir = input.parent().unwrap().join("out");
    e.convert(&job(input, to, &dir, options), &JobCtx::silent())
}

pub fn one(e: &Arc<dyn Engine>, input: &Path, to: &str, options: ConvertOptions) -> PathBuf {
    let files = run(e, input, to, options).unwrap_or_else(|x| panic!("{} -> {to}: {x}", input.display()));
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Red, green / blue, yellow, in quarters.
pub fn quarters(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        Rgb(match (x < w / 2, y < h / 2) {
            (true, true) => RED,
            (false, true) => GREEN,
            (true, false) => BLUE,
            (false, false) => YELLOW,
        })
    })
}

/// Left half opaque red, right half fully transparent.
pub fn half_transparent(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, _| if x < w / 2 { Rgba([RED[0], RED[1], RED[2], 255]) } else { Rgba([0, 0, 0, 0]) })
}

#[track_caller]
pub fn near(actual: &[u8], expected: &[u8], tolerance: u8, what: &str) {
    let ok = actual.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= tolerance);
    assert!(ok, "{what}: {actual:?} instead of {expected:?}");
}

#[track_caller]
pub fn assert_quarters(img: &DynamicImage, tolerance: u8, what: &str) {
    corners(img, [RED, GREEN, BLUE, YELLOW], tolerance, what);
}

/// Centres of the quarters: top left, top right, bottom left, bottom right.
#[track_caller]
pub fn corners(img: &DynamicImage, expected: [[u8; 3]; 4], tolerance: u8, what: &str) {
    let img = img.to_rgb8();
    let (w, h) = img.dimensions();
    let at = [(w / 4, h / 4), (w * 3 / 4, h / 4), (w / 4, h * 3 / 4), (w * 3 / 4, h * 3 / 4)];
    for ((x, y), colour) in at.into_iter().zip(expected) {
        near(&img.get_pixel(x, y).0, &colour, tolerance, &format!("{what} at {x},{y}"));
    }
}

pub fn ffmpeg(args: &[&str], out: &Path) -> PathBuf {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y"])
        .args(args)
        .arg(out)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    out.into()
}

pub struct Info {
    pub json: serde_json::Value,
}

impl Info {
    pub fn duration(&self) -> f64 {
        self.json["format"]["duration"].as_str().unwrap().parse().unwrap()
    }
    pub fn streams(&self, kind: &str) -> Vec<&serde_json::Value> {
        let all = self.json["streams"].as_array().unwrap();
        all.iter().filter(|s| s["codec_type"] == kind).collect()
    }
    pub fn codec(&self, kind: &str) -> &str {
        self.streams(kind).first().map_or("", |s| s["codec_name"].as_str().unwrap())
    }
    pub fn size(&self) -> (u64, u64) {
        let v = self.streams("video")[0];
        (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap())
    }
    pub fn tag(&self, name: &str) -> Option<&str> {
        let find = |tags: &'_ serde_json::Value| -> Option<String> {
            tags.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str().unwrap().to_string())
        };
        let mut places = vec![&self.json["format"]["tags"]];
        places.extend(self.json["streams"].as_array().unwrap().iter().map(|s| &s["tags"]));
        places.into_iter().find_map(find).map(|s| &*s.leak())
    }
}

pub fn probe(path: &Path) -> Info {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Info { json: serde_json::from_slice(&output.stdout).unwrap() }
}

/// Everything in the folder must be the expected files: no staging, no leftovers.
#[track_caller]
pub fn assert_empty(dir: &Path) {
    let left: Vec<_> = std::fs::read_dir(dir).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty(), "left behind: {left:?}");
}

/// A HEIC made from an HEVC frame, because no free tool writes them. `rotation` is the `irot`
/// value: quarter turns anticlockwise.
pub fn heic(dir: &Path, picture: &Path, size: (u32, u32), rotation: u8, exif: Option<&[u8]>) -> PathBuf {
    let mp4 = dir.join("frame.mp4");
    let args = [
        "-i",
        picture.to_str().unwrap(),
        "-frames:v",
        "1",
        "-vf",
        "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        "-c:v",
        "libx265",
        "-x265-params",
        "log-level=error:crf=8:info=0",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "iec61966-2-1",
        "-tag:v",
        "hvc1",
    ];
    ffmpeg(&args, &mp4);
    let bytes = std::fs::read(&mp4).unwrap();
    let find = |name: &[u8]| {
        let at = bytes.windows(4).position(|w| w == name).unwrap();
        let len = u32::from_be_bytes(bytes[at - 4..at].try_into().unwrap()) as usize;
        bytes[at + 4..at - 4 + len].to_vec()
    };
    let (hvcc, frame) = (find(b"hvcC"), find(b"mdat"));

    fn atom(name: &[u8], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat()
    }
    let full =
        |name: &[u8], version: u8, flags: u8, body: &[u8]| atom(name, &[&[version, 0, 0, flags][..], body].concat());
    let exif_item = exif.map(|e| [&[0, 0, 0, 0][..], e].concat());
    let ftyp = atom(b"ftyp", b"heic\0\0\0\0mif1heic");
    let hdlr = full(b"hdlr", 0, 0, &[&[0; 4][..], b"pict", &[0; 13]].concat());
    let pitm = full(b"pitm", 0, 0, &[0, 1]);
    let infe = |id: u8, kind: &[u8]| full(b"infe", 2, 0, &[&[0, id, 0, 0][..], kind, &[0]].concat());
    let mut infos = vec![0, 1 + exif_item.is_some() as u8];
    infos.extend(infe(1, b"hvc1"));
    if exif_item.is_some() {
        infos.extend(infe(2, b"Exif"));
    }
    let iinf = full(b"iinf", 0, 0, &infos);
    let iref = if exif_item.is_some() { full(b"iref", 0, 0, &atom(b"cdsc", &[0, 2, 0, 1, 0, 1])) } else { Vec::new() };
    let ispe = full(b"ispe", 0, 0, &[size.0.to_be_bytes(), size.1.to_be_bytes()].concat());
    let colr = atom(b"colr", &[&b"nclx"[..], &[0, 1, 0, 13, 0, 1, 0]].concat());
    let ipco = atom(b"ipco", &[atom(b"hvcC", &hvcc), ispe, colr, atom(b"irot", &[rotation])].concat());
    let ipma = full(b"ipma", 0, 0, &[0, 0, 0, 1, 0, 1, 4, 0x81, 2, 3, 0x84]);
    let iprp = atom(b"iprp", &[ipco, ipma].concat());
    let build = |base: u32| {
        let mut iloc = vec![0x44, 0, 0, 1 + exif_item.is_some() as u8];
        let mut at = base;
        for (id, len) in [(1, Some(frame.len())), (2, exif_item.as_ref().map(Vec::len))] {
            let Some(len) = len else { continue };
            iloc.extend([0, id, 0, 0, 0, 1]);
            iloc.extend(at.to_be_bytes());
            iloc.extend((len as u32).to_be_bytes());
            at += len as u32;
        }
        let iloc = full(b"iloc", 0, 0, &iloc);
        let meta = [&hdlr[..], &pitm, &iloc, &iinf, &iref, &iprp].concat();
        [ftyp.clone(), full(b"meta", 0, 0, &meta)].concat()
    };
    let head = build(0).len() as u32 + 8;
    let data = [frame.clone(), exif_item.clone().unwrap_or_default()].concat();
    let out = dir.join("foto.heic");
    std::fs::write(&out, [build(head), atom(b"mdat", &data)].concat()).unwrap();
    out
}

/// Minimal EXIF with an orientation and a camera name.
pub fn exif(orientation: u8) -> Vec<u8> {
    let mut e = b"II*\0\x08\0\0\0\x02\0".to_vec();
    e.extend([0x0f, 0x01, 2, 0, 8, 0, 0, 0, 38, 0, 0, 0]);
    e.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0]);
    e.extend([0; 4]);
    e.extend(b"ByCamera");
    e
}
