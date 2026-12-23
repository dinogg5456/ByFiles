mod common;
use byfiles_core::*;
use common::*;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageEncoder, ImageReader, codecs};
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn opts() -> ConvertOptions {
    ConvertOptions::default()
}

fn open(path: &Path) -> DynamicImage {
    ImageReader::open(path).unwrap().with_guessed_format().unwrap().decode().unwrap()
}

/// AVIF is read back through the engine itself.
fn pixels(path: &Path) -> DynamicImage {
    if path.extension().unwrap() == "avif" {
        let png = one(&images(), path, "png", opts());
        return open(&png);
    }
    open(path)
}

fn metadata(path: &Path) -> (Option<Vec<u8>>, Option<Vec<u8>>, image::metadata::Orientation) {
    let mut d = ImageReader::open(path).unwrap().with_guessed_format().unwrap().into_decoder().unwrap();
    let icc = if path.extension().unwrap() == "tiff" {
        let mut t = tiff::decoder::Decoder::new(std::fs::File::open(path).unwrap()).unwrap();
        t.get_tag_u8_vec(tiff::tags::Tag::IccProfile).ok()
    } else {
        d.icc_profile().unwrap()
    };
    (icc, d.exif_metadata().unwrap(), d.orientation().unwrap())
}

fn jpeg(path: &Path, img: &DynamicImage, icc: Option<Vec<u8>>, exif: Option<Vec<u8>>) {
    let mut enc = codecs::jpeg::JpegEncoder::new_with_quality(std::fs::File::create(path).unwrap(), 95);
    if let Some(icc) = icc {
        enc.set_icc_profile(icc).unwrap();
    }
    if let Some(exif) = exif {
        enc.set_exif_metadata(exif).unwrap();
    }
    img.write_with_encoder(enc).unwrap();
}

/// One small file with the four colours per readable format.
fn fixtures(dir: &Path) -> Vec<PathBuf> {
    let img = DynamicImage::ImageRgb8(quarters(64, 48));
    let mut out = Vec::new();
    for ext in ["png", "bmp", "tiff", "gif", "webp"] {
        let p = dir.join(format!("a {ext} á.{ext}"));
        img.save(&p).unwrap();
        out.push(p);
    }
    let jpg = dir.join("foto.JPG");
    jpeg(&jpg, &img, None, None);
    out.push(jpg);
    let ico = dir.join("i.ico");
    img.resize_exact(32, 32, image::imageops::Nearest).to_rgba8().save(&ico).unwrap();
    out.push(ico);
    let svg = dir.join("d.svg");
    let rect = |x, y, c: [u8; 3]| {
        format!("<rect x='{x}' y='{y}' width='32' height='24' fill='rgb({},{},{})'/>", c[0], c[1], c[2])
    };
    let body = [rect(0, 0, RED), rect(32, 0, GREEN), rect(0, 24, BLUE), rect(32, 24, YELLOW)].concat();
    std::fs::write(&svg, format!("<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'>{body}</svg>"))
        .unwrap();
    out.push(svg);
    let png = dir.join("a png á.png");
    out.push(heic(dir, &png, (64, 48), 0, None));
    out.push(one(&images(), &png, "avif", ConvertOptions { quality: Some(95), ..opts() }));
    out
}

#[test]
fn every_image_route_keeps_the_picture() {
    let dir = temp();
    let e = images();
    let files = fixtures(dir.path());
    let mut done = 0;
    for route in e.routes() {
        let input = files.iter().find(|f| detect_format(f).unwrap().id == route.from).unwrap();
        let out = one(&e, input, route.to, opts());
        done += 1;
        let what = format!("{} -> {}", route.from, route.to);
        if route.to == "pdf" {
            assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
            continue;
        }
        let img = pixels(&out);
        let expected = match (route.from, route.to) {
            ("ico", "ico") => (32, 32),
            ("ico", _) => (32, 32),
            ("svg", "ico") => (256, 256),
            (_, "ico") => (64, 64),
            _ => (64, 48),
        };
        assert_eq!(img.dimensions(), expected, "{what}");
        if route.to != "ico" || route.from == "ico" {
            assert_quarters(&img, 14, &what);
        }
    }
    assert_eq!(done, 10 * 8 + 9);
}

#[test]
fn heic_is_decoded_upright_with_its_metadata() {
    let dir = temp();
    let png = dir.path().join("q.png");
    quarters(64, 48).save(&png).unwrap();
    // One quarter turn anticlockwise. The EXIF says the same for old readers and must not count.
    let file = heic(dir.path(), &png, (64, 48), 1, Some(&exif(8)));
    let out = one(&images(), &file, "jpg", opts());
    let img = open(&out);
    assert_eq!(img.dimensions(), (48, 64));
    corners(&img, [GREEN, YELLOW, RED, BLUE], 14, "heic rotated");
    let (_, exif, orientation) = metadata(&out);
    assert!(exif.unwrap().windows(8).any(|w| w == b"ByCamera"));
    assert_eq!(orientation.to_exif(), 1);
}

#[test]
fn avif_alpha_and_exif_survive() {
    let dir = temp();
    let png = dir.path().join("t.png");
    let mut enc = codecs::png::PngEncoder::new(std::fs::File::create(&png).unwrap());
    enc.set_exif_metadata(exif(1)).unwrap();
    let mut img = half_transparent(64, 32);
    for (x, _, p) in img.enumerate_pixels_mut() {
        if x < 8 {
            p.0[3] = 128;
        }
    }
    DynamicImage::from(img).write_with_encoder(enc).unwrap();
    let avif = one(&images(), &png, "avif", opts());
    let back = one(&images(), &avif, "png", opts());
    let img = open(&back).to_rgba8();
    near(&img.get_pixel(20, 16).0, &[220, 30, 30, 255], 12, "opaque");
    assert!(img.get_pixel(3, 16).0[3].abs_diff(128) < 6, "{:?}", img.get_pixel(3, 16));
    assert!(img.get_pixel(54, 16).0[3] < 8, "{:?}", img.get_pixel(54, 16));
    assert!(metadata(&back).1.unwrap().windows(8).any(|w| w == b"ByCamera"));
}

#[test]
fn exif_orientation_is_applied_once_everywhere() {
    let dir = temp();
    let jpg = dir.path().join("o.jpg");
    // 6: the camera was turned, viewers must rotate 90 degrees clockwise.
    jpeg(&jpg, &quarters(64, 48).into(), None, Some(exif(6)));
    for to in ["png", "jpg", "webp", "tiff", "bmp", "gif", "avif"] {
        let out = one(&images(), &jpg, to, opts());
        let img = pixels(&out);
        assert_eq!(img.dimensions(), (48, 64), "{to}");
        corners(&img, [BLUE, RED, YELLOW, GREEN], 14, to);
        if matches!(to, "png" | "jpg" | "webp") {
            let (_, exif, orientation) = metadata(&out);
            assert_eq!(orientation.to_exif(), 1, "{to}");
            assert!(exif.unwrap().windows(8).any(|w| w == b"ByCamera"), "{to}");
        }
    }
    let clean = one(&images(), &jpg, "jpg", ConvertOptions { strip_metadata: true, ..opts() });
    assert!(metadata(&clean).1.is_none());
    assert_eq!(open(&clean).dimensions(), (48, 64));
    let preview = byfiles_media::render_preview(&jpg, 24).unwrap();
    assert_eq!((preview.width, preview.height, preview.pages), (24, 32, 1));
    corners(&image::load_from_memory(&preview.png).unwrap(), [BLUE, RED, YELLOW, GREEN], 20, "preview");
}

#[test]
fn colour_profiles_are_kept_or_converted() {
    let dir = temp();
    let p3 = moxcms::ColorProfile::new_display_p3();
    let icc = p3.encode().unwrap();
    // The colour as stored in Display P3 and what it looks like in sRGB.
    let stored = [200u8, 90, 60];
    let mut seen = [0u8; 3];
    p3.create_transform_8bit(
        moxcms::Layout::Rgb,
        &moxcms::ColorProfile::new_srgb(),
        moxcms::Layout::Rgb,
        Default::default(),
    )
    .unwrap()
    .transform(&stored, &mut seen)
    .unwrap();
    assert!(seen[0] > 205, "{seen:?}");
    let png = dir.path().join("p3.png");
    let mut enc = codecs::png::PngEncoder::new(std::fs::File::create(&png).unwrap());
    enc.set_icc_profile(icc.clone()).unwrap();
    let img = image::RgbImage::from_pixel(40, 40, image::Rgb(stored));
    DynamicImage::from(img).write_with_encoder(enc).unwrap();
    for to in ["jpg", "png", "webp", "tiff"] {
        let out = one(&images(), &png, to, opts());
        assert_eq!(metadata(&out).0.as_deref(), Some(&icc[..]), "{to} keeps the profile");
        near(&open(&out).to_rgb8().get_pixel(20, 20).0, &stored, 5, to);
        let strip = ConvertOptions { strip_metadata: true, ..opts() };
        let out = one(&images(), &png, to, strip);
        assert!(metadata(&out).0.is_none(), "{to} stripped");
        near(&open(&out).to_rgb8().get_pixel(20, 20).0, &seen, 5, to);
    }
    for to in ["bmp", "gif", "avif", "ico"] {
        let out = one(&images(), &png, to, opts());
        near(&pixels(&out).to_rgb8().get_pixel(16, 16).0, &seen, 8, to);
    }
}

#[test]
fn transparency_and_icons() {
    let dir = temp();
    let png = dir.path().join("t.png");
    half_transparent(300, 150).save(&png).unwrap();
    for to in ["jpg", "bmp"] {
        let img = open(&one(&images(), &png, to, opts())).to_rgb8();
        near(&img.get_pixel(250, 70).0, &[255; 3], 4, to);
        near(&img.get_pixel(50, 70).0, &RED, 6, to);
    }
    for (to, quality) in [("webp", None), ("webp", Some(70)), ("gif", None), ("tiff", None)] {
        let img = open(&one(&images(), &png, to, ConvertOptions { quality, ..opts() })).to_rgba8();
        assert_eq!(img.get_pixel(250, 70).0[3], 0, "{to}");
        near(&img.get_pixel(50, 70).0, &[220, 30, 30, 255], 8, to);
    }
    let ico = std::fs::read(one(&images(), &png, "ico", opts())).unwrap();
    let sizes: Vec<u32> = (0..u16::from_le_bytes([ico[4], ico[5]]) as usize)
        .map(|i| if ico[6 + i * 16] == 0 { 256 } else { u32::from(ico[6 + i * 16]) })
        .collect();
    assert_eq!(sizes, [16, 24, 32, 48, 64, 128, 256]);
    let img = image::load_from_memory(&ico).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (256, 256));
    // Wide picture centred in the square, not stretched.
    assert_eq!(img.get_pixel(60, 20).0[3], 0);
    near(&img.get_pixel(60, 128).0, &[220, 30, 30, 255], 4, "icon");
}

#[test]
fn quality_size_and_dpi_options() {
    let dir = temp();
    let png = dir.path().join("ruido.png");
    image::RgbImage::from_fn(400, 200, |x, y| {
        let n = ((x * 7919) ^ (y * 104_729)).wrapping_mul(2_654_435_761) >> 13;
        image::Rgb([(x / 2) as u8, y as u8, (n & 0x3f) as u8 + (x % 97) as u8])
    })
    .save(&png)
    .unwrap();
    let size = |p: &Path| std::fs::metadata(p).unwrap().len();
    for to in ["jpg", "webp", "avif"] {
        let with = |q| one(&images(), &png, to, ConvertOptions { quality: Some(q), ..opts() });
        assert!(size(&with(20)) * 10 < size(&with(90)) * 9, "{to}");
    }
    // Lossless by default from a lossless source, and with 100.
    let lossless = open(&one(&images(), &png, "webp", opts())).to_rgb8();
    assert_eq!(lossless, open(&png).to_rgb8());
    let fit = |w, h| ConvertOptions { max_width: w, max_height: h, ..opts() };
    let dims = |o| open(&one(&images(), &png, "jpg", o)).dimensions();
    assert_eq!(dims(fit(Some(100), None)), (100, 50));
    assert_eq!(dims(fit(Some(100), Some(25))), (50, 25));
    assert_eq!(dims(fit(Some(5000), Some(5000))), (400, 200));

    let svg = dir.path().join("t.svg");
    let secret = dir.path().join("secreto.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 255])).save(&secret).unwrap();
    std::fs::write(
        &svg,
        "<svg xmlns='http://www.w3.org/2000/svg' width='96' height='48'>\
         <image href='secreto.png' width='96' height='48'/>\
         <text x='4' y='36' font-size='36' font-family='Arial'>Ñá</text></svg>",
    )
    .unwrap();
    let img = open(&one(&images(), &svg, "png", ConvertOptions { dpi: Some(192), ..opts() })).to_rgba8();
    assert_eq!(img.dimensions(), (192, 96));
    assert!(img.pixels().any(|p| p.0 == [0, 0, 0, 255]), "text is drawn");
    assert!(!img.pixels().any(|p| p.0[0] > 200 && p.0[2] > 200 && p.0[3] > 0), "linked file is not");
    assert_eq!(byfiles_media::render_preview(&svg, 300).unwrap().width, 300);
}

#[test]
fn animations_survive_between_gif_and_webp() {
    use image::AnimationDecoder;
    let dir = temp();
    let gif = dir.path().join("anim.gif");
    let mut enc = codecs::gif::GifEncoder::new(std::fs::File::create(&gif).unwrap());
    enc.set_repeat(codecs::gif::Repeat::Infinite).unwrap();
    for (n, c) in [RED, GREEN, BLUE].into_iter().enumerate() {
        let img = image::RgbaImage::from_pixel(40, 30, image::Rgba([c[0], c[1], c[2], 255]));
        let delay = image::Delay::from_numer_denom_ms(200 + 100 * n as u32, 1);
        enc.encode_frame(image::Frame::from_parts(img, 0, 0, delay)).unwrap();
    }
    drop(enc);
    let check = |frames: Vec<image::Frame>, size, what: &str| {
        assert_eq!(frames.len(), 3, "{what}");
        for (n, (f, c)) in frames.iter().zip([RED, GREEN, BLUE]).enumerate() {
            assert_eq!(f.delay().numer_denom_ms().0, 200 + 100 * n as u32, "{what}");
            assert_eq!(f.buffer().dimensions(), size, "{what}");
            near(&f.buffer().get_pixel(5, 5).0[..3], &c, 8, what);
        }
    };
    let webp = one(&images(), &gif, "webp", opts());
    let read = |p: &Path| Cursor::new(std::fs::read(p).unwrap());
    let d = codecs::webp::WebPDecoder::new(read(&webp)).unwrap();
    assert!(matches!(d.loop_count(), image::metadata::LoopCount::Infinite));
    check(d.into_frames().collect_frames().unwrap(), (40, 30), "webp");
    let small = ConvertOptions { max_width: Some(20), quality: Some(80), ..opts() };
    for (input, to) in [(&webp, "gif"), (&gif, "gif")] {
        let out = one(&images(), input, to, small.clone());
        let d = codecs::gif::GifDecoder::new(read(&out)).unwrap();
        check(d.into_frames().collect_frames().unwrap(), (20, 15), to);
    }
    // Still targets take the first frame.
    for input in [&gif, &webp] {
        let png = one(&images(), input, "png", opts());
        near(&open(&png).to_rgb8().get_pixel(5, 5).0, &RED, 4, "first frame");
    }
}

fn multipage(path: &Path) {
    use tiff::encoder::{Rational, TiffEncoder, colortype::RGB8};
    let mut enc = TiffEncoder::new(std::fs::File::create(path).unwrap()).unwrap();
    for (n, c) in [RED, GREEN, BLUE].into_iter().enumerate() {
        let (w, h) = (300 + 30 * n as u32, 150);
        let img = image::RgbImage::from_pixel(w, h, image::Rgb(c));
        let mut page = enc.new_image::<RGB8>(w, h).unwrap();
        page.resolution(tiff::tags::ResolutionUnit::Inch, Rational { n: 300, d: 1 });
        page.write_data(img.as_raw()).unwrap();
    }
}

#[test]
fn multipage_tiff() {
    let dir = temp();
    let tiff = dir.path().join("escaneo.tif");
    multipage(&tiff);
    let files = run(&images(), &tiff, "png", opts()).unwrap();
    let names: Vec<_> = files.iter().map(|f| f.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(names, ["escaneo-1.png", "escaneo-2.png", "escaneo-3.png"]);
    for (n, c) in [RED, GREEN, BLUE].into_iter().enumerate() {
        let img = open(&files[n]);
        assert_eq!(img.dimensions(), (300 + 30 * n as u32, 150));
        near(&img.to_rgb8().get_pixel(9, 9).0, &c, 0, "page");
    }
    let some = ConvertOptions { pages: Some("2-3".into()), ..opts() };
    assert_eq!(run(&images(), &tiff, "jpg", some.clone()).unwrap().len(), 2);
    let again = one(&images(), &tiff, "tiff", some);
    assert_eq!(run(&images(), &again, "bmp", opts()).unwrap().len(), 2);

    let pdf = lopdf::Document::load(one(&images(), &tiff, "pdf", opts())).unwrap();
    assert_eq!(pdf.get_pages().len(), 3);
    // 330 pixels scanned at 300 dpi.
    let (w, h) = media_box(&pdf, 2);
    assert!((w - 79.2).abs() < 0.1 && (h - 36.0).abs() < 0.1, "{w} x {h}");
}

fn media_box(pdf: &lopdf::Document, page: u32) -> (f32, f32) {
    let page = pdf.get_dictionary(pdf.get_pages()[&page]).unwrap();
    let b = page.get(b"MediaBox").unwrap().as_array().unwrap();
    (b[2].as_float().unwrap(), b[3].as_float().unwrap())
}

fn first_image(pdf: &lopdf::Document) -> &lopdf::Stream {
    pdf.objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .find(|s| s.dict.get(b"SMask").is_ok() || s.dict.get(b"Width").is_ok())
        .unwrap()
}

fn filter(s: &lopdf::Stream) -> &[u8] {
    s.dict.get(b"Filter").unwrap().as_name().unwrap()
}

#[test]
fn jpeg_goes_into_the_pdf_untouched() {
    let dir = temp();
    let jpg = dir.path().join("o.jpg");
    jpeg(&jpg, &quarters(300, 200).into(), None, Some(exif(6)));
    let pdf = lopdf::Document::load(one(&images(), &jpg, "pdf", opts())).unwrap();
    let image = first_image(&pdf);
    assert_eq!(filter(image), b"DCTDecode");
    assert_eq!(image.content, std::fs::read(&jpg).unwrap(), "same bytes");
    // Turned by the page: 200 x 300 pixels at 150 dpi.
    assert_eq!(media_box(&pdf, 1), (96.0, 144.0));
    let content = pdf.get_page_content(pdf.get_pages()[&1]);
    let content = String::from_utf8(content).unwrap();
    assert!(content.contains("0 -144 96 0 0 144 cm"), "{content}");

    let strip = ConvertOptions { strip_metadata: true, dpi: Some(100), ..opts() };
    let pdf = lopdf::Document::load(one(&images(), &jpg, "pdf", strip)).unwrap();
    let content = &first_image(&pdf).content;
    assert!(!content.windows(8).any(|w| w == b"ByCamera"));
    assert_quarters(&image::load_from_memory(content).unwrap(), 8, "stripped jpeg");
    assert_eq!(media_box(&pdf, 1), (144.0, 216.0));

    let small = ConvertOptions { max_height: Some(150), ..opts() };
    let pdf = lopdf::Document::load(one(&images(), &jpg, "pdf", small)).unwrap();
    let img = image::load_from_memory(&first_image(&pdf).content).unwrap();
    assert_eq!(img.dimensions(), (100, 150));
    corners(&img, [BLUE, RED, YELLOW, GREEN], 14, "resized");
}

#[test]
fn transparent_png_to_pdf_uses_a_mask() {
    let dir = temp();
    let png = dir.path().join("t.png");
    half_transparent(80, 40).save(&png).unwrap();
    let out = one(&images(), &png, "pdf", opts());
    let pdf = lopdf::Document::load(&out).unwrap();
    let image = pdf.objects.values().filter_map(|o| o.as_stream().ok()).find(|s| s.dict.get(b"SMask").is_ok()).unwrap();
    assert_eq!(filter(image), b"FlateDecode");
    let rgb = image.decompressed_content().unwrap();
    assert_eq!(rgb.len(), 80 * 40 * 3);
    near(&rgb[..3], &RED, 0, "colour");
    let mask = pdf.get_object(image.dict.get(b"SMask").unwrap().as_reference().unwrap()).unwrap();
    let mask = mask.as_stream().unwrap().decompressed_content().unwrap();
    assert_eq!((mask.len(), mask[0], mask[79]), (80 * 40, 255, 0));
}

#[test]
fn broken_and_hostile_files_fail_cleanly() {
    let dir = temp();
    let out = dir.path().join("out");
    let png = dir.path().join("a.png");
    quarters(64, 48).save(&png).unwrap();
    let good = std::fs::read(&png).unwrap();
    // A tiny file that claims 60000 x 60000 pixels.
    let mut bomb = b"BM\x36\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    bomb.extend(60_000i32.to_le_bytes());
    bomb.extend(60_000i32.to_le_bytes());
    bomb.extend([1, 0, 24, 0]);
    bomb.extend([0; 24]);
    let mut loops = b"II*\0\x08\0\0\0".to_vec();
    loops.extend([0, 0, 8, 0, 0, 0]);
    let ftyp = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic\0\0\0\x08meta".to_vec();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("cut.png", good[..good.len() / 2].to_vec()),
        ("empty.png", vec![]),
        ("text.jpg", b"hello world".to_vec()),
        ("bomb.bmp", bomb),
        ("loop.tiff", loops),
        ("cut.heic", ftyp),
        ("bad.svg", b"<svg xmlns='http://www.w3.org/2000/svg'><g></svg>".to_vec()),
        ("bad.webp", b"RIFF\x10\0\0\0WEBPVP8 \xff\xff\xff\x7f".to_vec()),
        ("bad.gif", b"GIF89a\xff\xff\xff\xff\0\0\0".to_vec()),
        ("bad.ico", b"\0\0\x01\0\x01\0\x10\x10\0\0\x01\0\x20\0\xff\xff\xff\x7f\x16\0\0\0".to_vec()),
    ];
    for (name, bytes) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        for to in ["webp", "pdf", "tiff"] {
            if name.ends_with("ico") && to == "pdf" {
                continue;
            }
            let error = run(&images(), &path, to, opts()).unwrap_err();
            // Without the HEVC extension of Windows nobody can tell that the file is damaged.
            let no_codec = name == "cut.heic" && error.code() == "engineUnavailable";
            assert!(no_codec || error.code() == "invalidInput", "{name} -> {to}: {error}");
        }
        assert!(byfiles_media::render_preview(&path, 50).is_err());
    }
    let missing = run(&images(), &dir.path().join("no.png"), "jpg", opts()).unwrap_err();
    assert_eq!(missing.code(), "io");
    let bad = run(&images(), &png, "jpg", ConvertOptions { quality: Some(0), ..opts() });
    assert_eq!(bad.unwrap_err().code(), "invalidOption");
    assert_empty(&out);
}

#[test]
fn content_beats_extension_and_the_input_is_safe() {
    let dir = temp();
    let png = dir.path().join("a.png");
    quarters(64, 48).save(&png).unwrap();
    let fake = dir.path().join("descarga.jpg");
    std::fs::copy(&png, &fake).unwrap();
    let before = std::fs::read(&fake).unwrap();
    let e = images();
    let same_dir = |to| e.convert(&job(&fake, to, dir.path(), opts()), &JobCtx::silent()).unwrap();
    let out = same_dir("jpg");
    assert_eq!(out[0].file_name().unwrap(), "descarga (2).jpg");
    assert_quarters(&open(&out[0]), 14, "png called jpg");
    let pdf = lopdf::Document::load(&same_dir("pdf")[0]).unwrap();
    assert_eq!(filter(first_image(&pdf)), b"FlateDecode");
    assert_eq!(std::fs::read(&fake).unwrap(), before);
}

#[test]
fn many_threads_long_paths_and_cancellation() {
    let dir = temp();
    let mut deep = dir.path().to_path_buf();
    while deep.as_os_str().len() < 300 {
        deep.push("carpeta con un nombre bastante largo ñ");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let png = deep.join("a.png");
    quarters(64, 48).save(&png).unwrap();
    let photo = heic(dir.path(), &one(&images(), &png, "png", opts()), (64, 48), 0, None);
    let e = images();
    std::thread::scope(|s| {
        for n in 0..12 {
            let (e, input) = (&e, if n % 2 == 0 { &png } else { &photo });
            s.spawn(move || {
                let to = ["jpg", "webp", "avif", "ico", "pdf", "tiff"][n / 2];
                assert!(one(e, input, to, opts()).is_file());
            });
        }
    });
    let empty = dir.path().join("cancelado");
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ctx = JobCtx::new(cancelled, |_, _| {});
    let error = e.convert(&job(&png, "jpg", &empty, opts()), &ctx).unwrap_err();
    assert_eq!(error.code(), "cancelled");
    assert_empty(&empty);
}
