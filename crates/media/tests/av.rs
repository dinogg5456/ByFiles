mod common;
use byfiles_core::*;
use common::*;
use std::path::{Path, PathBuf};

fn opts() -> ConvertOptions {
    ConvertOptions::default()
}

const TAGS: [&str; 4] = ["-metadata", "title=Canción ñ", "-metadata", "artist=Prueba"];

/// A tiny clip with sound per video format, plus a GIF.
fn videos(dir: &Path) -> Vec<PathBuf> {
    let source = "testsrc2=size=160x120:rate=25:duration=1";
    let tone = "sine=frequency=440:duration=1";
    [
        ("mp4", "-c:v libx264 -pix_fmt yuv420p -c:a aac"),
        ("mkv", "-c:v libx264 -pix_fmt yuv420p -c:a libvorbis"),
        ("mov", "-c:v libx264 -pix_fmt yuv420p -c:a pcm_s16le"),
        ("webm", "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -c:a libopus"),
        ("avi", "-c:v mpeg4 -c:a libmp3lame"),
    ]
    .into_iter()
    .map(|(ext, codecs)| {
        let mut args = vec!["-f", "lavfi", "-i", source, "-f", "lavfi", "-i", tone];
        args.extend(codecs.split(' '));
        args.extend(TAGS);
        ffmpeg(&args, &dir.join(format!("-vídeo {ext} 100% [a]'b.{ext}")))
    })
    .chain([ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=81x61:rate=10:duration=1"], &dir.join("g.gif"))])
    .collect()
}

fn tone(path: &Path, seconds: f32, extra: &[&str]) -> PathBuf {
    let source = format!("sine=frequency=440:duration={seconds}");
    let mut args = vec!["-f", "lavfi", "-i", &source];
    args.extend(extra);
    args.extend(TAGS);
    ffmpeg(&args, path)
}

fn audio_codec(to: &str) -> &'static [&'static str] {
    match to {
        "mp3" => &["mp3"],
        "wav" => &["pcm_s16le"],
        "flac" => &["flac"],
        "aac" => &["aac"],
        _ => &["vorbis", "opus"],
    }
}

#[test]
fn every_audio_route() {
    let dir = temp();
    let e = av();
    let mut inputs: Vec<PathBuf> = ["mp3", "wav", "flac", "m4a", "ogg", "opus", "aac"]
        .iter()
        .map(|ext| tone(&dir.path().join(format!("tono {ext}.{ext}")), 1.0, &[]))
        .collect();
    let mut done = 0;
    for route in e.routes().iter().filter(|r| ["mp3", "wav", "flac", "aac", "ogg"].contains(&r.from)) {
        for input in inputs.iter().filter(|i| detect_format(i).unwrap().id == route.from) {
            let out = one(&e, input, route.to, opts());
            let info = probe(&out);
            let what = format!("{} -> {}", input.display(), route.to);
            assert!(audio_codec(route.to).contains(&info.codec("audio")), "{what}: {}", info.codec("audio"));
            assert!((info.duration() - 1.0).abs() < 0.12, "{what}: {}", info.duration());
            if input.extension().unwrap() != "aac" {
                assert_eq!(info.tag("title"), Some("Canción ñ"), "{what}");
                assert_eq!(info.tag("artist"), Some("Prueba"), "{what}");
            }
            done += 1;
        }
    }
    assert_eq!(done, 7 * 5);
    // Mono at 8 kHz and 5.1 at 96 kHz are the usual ways to upset encoders.
    inputs.clear();
    inputs.push(tone(&dir.path().join("voz.wav"), 0.5, &["-ar", "8000"]));
    inputs.push(tone(&dir.path().join("cine.wav"), 0.5, &["-ar", "96000", "-ac", "6", "-c:a", "pcm_s24le"]));
    for input in &inputs {
        for to in ["mp3", "flac", "aac", "ogg", "wav"] {
            for bitrate in [None, Some(8), Some(640)] {
                let out = one(&e, input, to, ConvertOptions { audio_bitrate_kbps: bitrate, ..opts() });
                assert!((probe(&out).duration() - 0.5).abs() < 0.12, "{to} {bitrate:?}");
            }
        }
    }
    let flac = probe(&one(&e, &inputs[1], "flac", opts()));
    assert_eq!(flac.streams("audio")[0]["bits_per_raw_sample"], "24");
}

#[test]
fn every_video_route() {
    let dir = temp();
    let e = av();
    let inputs = videos(dir.path());
    let mut done = 0;
    for route in e.routes().iter().filter(|r| !["mp3", "wav", "flac", "aac", "ogg"].contains(&r.from)) {
        let input = inputs.iter().find(|i| detect_format(i).unwrap().id == route.from).unwrap();
        let out = one(&e, input, route.to, opts());
        let info = probe(&out);
        let what = format!("{} -> {}: {}/{}", route.from, route.to, info.codec("video"), info.codec("audio"));
        assert!((info.duration() - 1.0).abs() < 0.15, "{what}: {}", info.duration());
        let expected: &[&str] = match route.to {
            "mp4" | "mov" | "mkv" if route.from == "avi" => &["mpeg4"],
            "mkv" if route.from == "webm" => &["vp9"],
            "mp4" | "mov" | "mkv" => &["h264"],
            "webm" => &["vp9"],
            "avi" => &["mpeg4"],
            "gif" => &["gif"],
            _ => &[""],
        };
        assert!(expected.contains(&info.codec("video")), "{what}");
        if ["mp3", "wav", "flac", "aac", "ogg"].contains(&route.to) {
            assert!(audio_codec(route.to).contains(&info.codec("audio")), "{what}");
        } else if route.to != "gif" && route.from != "gif" {
            assert_eq!(info.streams("audio").len(), 1, "{what}");
        }
        if route.from == "gif" {
            assert_eq!(info.size(), (80, 60), "even sides");
        }
        if route.to != "gif" && route.from != "gif" {
            assert_eq!(info.tag("title"), Some("Canción ñ"), "{what}");
        }
        done += 1;
    }
    assert_eq!(done, 5 * 11 + 2);
}

/// Hash of the compressed video, which only stays the same without re-encoding.
fn stream_hash(path: &Path) -> String {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "md5", "-"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn remux_is_used_only_when_possible() {
    let dir = temp();
    let e = av();
    let args = "-f lavfi -i testsrc2=size=320x240:rate=25:duration=1 -f lavfi -i sine=duration=1 \
                -c:v libx264 -pix_fmt yuv420p -c:a aac";
    let args: Vec<&str> = args.split_whitespace().collect();
    let mp4 = ffmpeg(&args, &dir.path().join("a.mp4"));
    let original = stream_hash(&mp4);
    for to in ["mkv", "mov", "mp4"] {
        assert_eq!(stream_hash(&one(&e, &mp4, to, opts())), original, "{to}");
    }
    let changes = [
        ConvertOptions { quality: Some(60), ..opts() },
        ConvertOptions { fps: Some(10), ..opts() },
        ConvertOptions { video_height: Some(120), ..opts() },
        ConvertOptions { trim_start: Some(0.2), ..opts() },
    ];
    for o in changes {
        assert_ne!(stream_hash(&one(&e, &mp4, "mkv", o.clone())), original, "{o:?}");
    }
    // Asking for what the file already has costs nothing.
    let same = ConvertOptions { fps: Some(25), video_height: Some(1080), ..opts() };
    let out = one(&e, &mp4, "mkv", same);
    assert_eq!(stream_hash(&out), original);
    // Only the audio is redone.
    let out = one(&e, &mp4, "mkv", ConvertOptions { audio_bitrate_kbps: Some(64), ..opts() });
    assert_eq!(stream_hash(&out), original);
}

#[test]
fn video_options() {
    let dir = temp();
    let e = av();
    let args = "-f lavfi -i testsrc2=size=640x360:rate=30:duration=2 -f lavfi -i sine=duration=2 \
                -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac";
    let args: Vec<&str> = args.split_whitespace().chain(TAGS).collect();
    let mp4 = ffmpeg(&args, &dir.path().join("a.mp4"));
    let o = ConvertOptions {
        video_height: Some(181),
        fps: Some(15),
        trim_start: Some(0.5),
        trim_end: Some(1.25),
        strip_metadata: true,
        ..opts()
    };
    for to in ["mp4", "webm", "avi"] {
        let info = probe(&one(&e, &mp4, to, o.clone()));
        assert_eq!(info.size(), (320, 180), "{to}");
        assert_eq!(info.streams("video")[0]["avg_frame_rate"], "15/1", "{to}");
        assert!((info.duration() - 0.75).abs() < 0.12, "{to}: {}", info.duration());
        assert_eq!(info.tag("title"), None, "{to}");
    }
    let size = |q| {
        let out = one(&e, &mp4, "mp4", ConvertOptions { quality: Some(q), ..opts() });
        std::fs::metadata(out).unwrap().len()
    };
    assert!(size(20) * 2 < size(95));
    let gif = one(&e, &mp4, "gif", ConvertOptions { trim_end: Some(1.0), ..opts() });
    let info = probe(&gif);
    assert_eq!(info.size(), (480, 270));
    assert!((info.duration() - 1.0).abs() < 0.12);
    let gif = one(&e, &mp4, "gif", ConvertOptions { video_height: Some(90), fps: Some(5), ..opts() });
    assert_eq!(probe(&gif).size(), (160, 90));

    let bad = [
        ConvertOptions { trim_start: Some(5.0), ..opts() },
        ConvertOptions { trim_start: Some(1.0), trim_end: Some(0.5), ..opts() },
        ConvertOptions { trim_start: Some(f64::NAN), ..opts() },
        ConvertOptions { trim_end: Some(-1.0), ..opts() },
        ConvertOptions { fps: Some(0), ..opts() },
        ConvertOptions { audio_bitrate_kbps: Some(100_000), ..opts() },
    ];
    for o in bad {
        assert_eq!(run(&e, &mp4, "mkv", o.clone()).unwrap_err().code(), "invalidOption", "{o:?}");
    }
}

/// First frame of a video, as an image.
fn frame(dir: &Path, video: &Path, at: &str) -> image::DynamicImage {
    let png = ffmpeg(&["-ss", at, "-i", video.to_str().unwrap(), "-frames:v", "1"], &dir.join("frame.png"));
    image::open(png).unwrap()
}

#[test]
fn trims_are_exact() {
    let dir = temp();
    let e = av();
    // Red for one second, then green; one keyframe at the start only.
    let args = "-f lavfi -i color=red:size=64x64:rate=20:duration=1 \
                -f lavfi -i color=lime:size=64x64:rate=20:duration=1 \
                -filter_complex [0][1]concat=n=2 -c:v libx264 -g 1000 -sc_threshold 0 -pix_fmt yuv420p";
    let args: Vec<&str> = args.split_whitespace().collect();
    let mp4 = ffmpeg(&args, &dir.path().join("c.mp4"));
    let out = one(&e, &mp4, "mp4", ConvertOptions { trim_start: Some(1.0), ..opts() });
    near(&frame(dir.path(), &out, "0").to_rgb8().get_pixel(30, 30).0, &[0, 255, 0], 12, "starts green");
    let out = one(&e, &mp4, "mkv", ConvertOptions { trim_start: Some(0.9), ..opts() });
    near(&frame(dir.path(), &out, "0").to_rgb8().get_pixel(30, 30).0, &[255, 0, 0], 12, "starts red");
    near(&frame(dir.path(), &out, "0.15").to_rgb8().get_pixel(30, 30).0, &[0, 255, 0], 12, "then green");

    // Silence and then a tone: the cut must land on the boundary.
    let wav = dir.path().join("s.wav");
    let source = "aevalsrc='if(lt(t,1),0,0.5*sin(2*PI*440*t))':s=44100:d=2";
    ffmpeg(&["-f", "lavfi", "-i", source], &wav);
    let mp3 = one(&e, &wav, "mp3", opts());
    for input in [&wav, &mp3] {
        let o = ConvertOptions { trim_start: Some(0.9), trim_end: Some(1.4), ..opts() };
        let out = one(&e, input, "wav", o);
        assert!((probe(&out).duration() - 0.5).abs() < 0.002);
        let bytes = std::fs::read(&out).unwrap();
        let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
        let samples: Vec<i16> = bytes[data..].as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        let first = samples.iter().position(|s| s.abs() > 2000).unwrap() as f64 / 44100.0;
        assert!((first - 0.1).abs() < 0.03, "{}: sound at {first}", input.display());
    }
}

#[test]
fn covers_subtitles_and_rotation() {
    let dir = temp();
    let e = av();
    let cover = dir.path().join("cover.png");
    quarters(64, 64).save(&cover).unwrap();
    let cover = cover.to_str().unwrap();
    let args = [
        "-f",
        "lavfi",
        "-i",
        "sine=duration=1",
        "-i",
        cover,
        "-map",
        "0",
        "-map",
        "1",
        "-c:v",
        "copy",
        "-disposition:v",
        "attached_pic",
    ];
    let mp3 = ffmpeg(&args, &dir.path().join("disco.mp3"));
    let count = |p: &Path| probe(p).streams("video").len();
    assert_eq!(count(&mp3), 1);
    for to in ["mp3", "flac", "aac"] {
        let out = one(&e, &mp3, to, opts());
        assert_eq!(count(&out), 1, "{to}");
        assert_eq!(count(&one(&e, &out, "mp3", ConvertOptions { trim_start: Some(0.5), ..opts() })), 1);
        let clean = ConvertOptions { strip_metadata: true, ..opts() };
        assert_eq!(count(&one(&e, &mp3, to, clean)), 0, "{to}");
    }
    for to in ["wav", "ogg"] {
        assert_eq!(count(&one(&e, &mp3, to, opts())), 0, "{to}");
    }

    let srt = dir.path().join("s.srt");
    std::fs::write(&srt, "1\n00:00:00,100 --> 00:00:00,900\nHola, ¿qué tal?\n").unwrap();
    let args = [
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=160x120:rate=25:duration=1",
        "-i",
        srt.to_str().unwrap(),
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:s",
        "srt",
    ];
    let mkv = ffmpeg(&args, &dir.path().join("s.mkv"));
    for (to, codec) in [("mp4", "mov_text"), ("mov", "mov_text"), ("webm", "webvtt"), ("mkv", "subrip"), ("avi", "")] {
        let out = one(&e, &mkv, to, opts());
        assert_eq!(probe(&out).codec("subtitle"), codec, "{to}");
    }
    let back = one(&e, &one(&e, &mkv, "mp4", opts()), "mkv", opts());
    assert_eq!(probe(&back).codec("subtitle"), "subrip");

    // Recorded sideways, as phones do.
    let flat = ffmpeg(
        &["-f", "lavfi", "-i", "testsrc2=size=160x120:rate=25:duration=1", "-pix_fmt", "yuv420p"],
        &dir.path().join("flat.mp4"),
    );
    let args = ["-display_rotation", "90", "-i", flat.to_str().unwrap(), "-c", "copy"];
    let phone = ffmpeg(&args, &dir.path().join("phone.mp4"));
    assert_eq!(probe(&phone).size(), (160, 120));
    for to in ["webm", "avi"] {
        assert_eq!(probe(&one(&e, &phone, to, opts())).size(), (120, 160), "{to}");
    }
    let small = ConvertOptions { video_height: Some(80), ..opts() };
    assert_eq!(probe(&one(&e, &phone, "mp4", small)).size(), (60, 80));
    let kept = probe(&one(&e, &phone, "mov", opts()));
    assert!(kept.streams("video")[0]["side_data_list"][0]["rotation"].is_number());
}

#[test]
fn awkward_sources() {
    let dir = temp();
    let e = av();
    let make = |name: &str, args: &str| {
        let args: Vec<&str> = args.split_whitespace().collect();
        ffmpeg(&args, &dir.path().join(name))
    };
    // HDR to SDR, 5.1 with the layout libopus rejects, odd sizes in 4:4:4.
    let hdr = make(
        "hdr.mkv",
        "-f lavfi -i testsrc2=size=161x121:rate=25:duration=0.5 -f lavfi -i anullsrc=cl=5.1(side):d=0.5 \
         -c:v libx265 -x265-params log-level=error -pix_fmt yuv444p10le -color_trc smpte2084 \
         -color_primaries bt2020 -colorspace bt2020nc -c:a ac3",
    );
    for to in ["webm", "avi"] {
        assert_eq!(probe(&one(&e, &hdr, to, opts())).size(), (160, 120), "{to}");
    }
    let half = ConvertOptions { video_height: Some(60), ..opts() };
    let out = probe(&one(&e, &hdr, "mp4", half));
    assert_eq!(out.streams("video")[0]["pix_fmt"], "yuv420p");
    assert_ne!(out.streams("video")[0]["color_transfer"], "smpte2084");
    // The original HEVC fits in MP4, with the tag Apple needs.
    let kept = probe(&one(&e, &hdr, "mp4", opts()));
    assert_eq!(kept.streams("video")[0]["codec_tag_string"], "hvc1");
    assert_eq!(kept.codec("audio"), "ac3");

    let mute = make("mudo.mp4", "-f lavfi -i testsrc2=size=64x64:rate=10:duration=1 -pix_fmt yuv420p");
    assert_eq!(run(&e, &mute, "mp3", opts()).unwrap_err().code(), "unsupported");
    assert!(probe(&one(&e, &mute, "webm", opts())).streams("audio").is_empty());
    let sound = make("solo.mp4", "-f lavfi -i sine=duration=1");
    assert_eq!(run(&e, &sound, "mkv", opts()).unwrap_err().code(), "unsupported");

    // Like a browser recording: no duration in the header.
    let live = make("live.webm", "-f lavfi -i testsrc2=size=64x64:rate=10:duration=1 -c:v libvpx -live 1");
    assert!(probe(&live).json["format"]["duration"].is_null());
    assert!((probe(&one(&e, &live, "mp4", opts())).duration() - 1.0).abs() < 0.15);
}

#[test]
fn hostile_inputs_fail_and_leave_nothing() {
    let dir = temp();
    let e = av();
    let secret = tone(&dir.path().join("secret.wav"), 1.0, &[]);
    let good = std::fs::read(tone(&dir.path().join("x.m4a"), 1.0, &[])).unwrap();
    let list = format!("ffconcat version 1.0\nfile '{}'\n", secret.file_name().unwrap().to_str().unwrap());
    let cases: [(&str, Vec<u8>); 6] = [
        ("playlist.mp4", b"#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nhttp://127.0.0.1:9/a.ts\n".to_vec()),
        ("concat.mp4", list.into_bytes()),
        ("noise.avi", vec![0x5a; 5000]),
        ("empty.mkv", vec![]),
        ("header.mov", good[..40].to_vec()),
        ("text.mp3", b"nothing to hear".to_vec()),
    ];
    for (name, bytes) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let error = run(&e, &path, "mp3", opts()).unwrap_err();
        assert_eq!(error.code(), "invalidInput", "{name}: {error}");
        assert!(!error.to_string().is_empty());
    }
    let missing = run(&e, &dir.path().join("no.mp4"), "mp3", opts()).unwrap_err();
    assert_eq!(missing.code(), "io");
    assert_empty(&dir.path().join("out"));
}
