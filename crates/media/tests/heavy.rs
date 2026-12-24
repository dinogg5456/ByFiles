//! Slow checks with realistic sizes: cargo test --test heavy -- --ignored --nocapture
mod common;
use byfiles_core::*;
use common::*;
use std::time::Instant;

#[test]
#[ignore = "slow"]
fn twelve_megapixel_photo() {
    let dir = temp();
    let source = "testsrc2=size=4032x3024,noise=alls=12:allf=t";
    let png = ffmpeg(&["-f", "lavfi", "-i", source, "-frames:v", "1"], &dir.path().join("a.png"));
    let photo = heic(dir.path(), &png, (4032, 3024), 0, Some(&exif(1)));
    for to in ["jpg", "png", "webp", "avif", "tiff", "gif", "pdf"] {
        let start = Instant::now();
        let out = one(&images(), &photo, to, ConvertOptions::default());
        println!("heic -> {to}: {:?}, {} KB", start.elapsed(), std::fs::metadata(out).unwrap().len() / 1024);
    }
    let start = Instant::now();
    byfiles_media::render_preview(&photo, 400).unwrap();
    println!("preview: {:?}", start.elapsed());
}

#[test]
#[ignore = "slow"]
fn long_full_hd_video() {
    let dir = temp();
    let args = "-f lavfi -i testsrc2=size=1920x1080:rate=30:duration=70 -c:v mpeg4 -q:v 4";
    let args: Vec<&str> = args.split_whitespace().collect();
    let input = ffmpeg(&args, &dir.path().join("a.avi"));
    for to in ["mp4", "webm"] {
        let start = Instant::now();
        let options = ConvertOptions { quality: Some(80), ..Default::default() };
        let out = one(&av(), &input, to, options);
        let info = probe(&out);
        assert!((info.duration() - 70.0).abs() < 0.2);
        println!("{to}: {:?}, {}", start.elapsed(), info.streams("video")[0]);
        println!("{} KB", std::fs::metadata(&out).unwrap().len() / 1024);
    }
}
