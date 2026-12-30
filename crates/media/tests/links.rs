//! Against the real sites, so they are not part of the normal run:
//! `cargo test -p byfiles-media --test links -- --ignored --nocapture`
use byfiles_core::{ConvertError, JobCtx};
use byfiles_media::links::{Found, LinkRequest, LinkTools, Target, grab, look, thumbnail};
use byfiles_media::{MediaConfig, engines};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

// Free films of the Blender foundation, a public account of NASA and one public reel.
const FILM: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const SHORT: &str = "https://www.youtube.com/shorts/YsKxkP_kGbE";
const TIKTOK: &str = "https://www.tiktok.com/@nasa/video/7724530628019948814";
const REEL: &str = "https://www.instagram.com/reel/CDUMkliABpa/";
const SILENT: &str = "https://www.instagram.com/reel/Chunk8-jurw/";
const POST: &str = "https://www.instagram.com/p/BQ0eAlwhDrw/";

fn ffmpeg() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg")
}

static TOOLS: LazyLock<LinkTools> = LazyLock::new(|| {
    engines(MediaConfig { ffmpeg_dir: Some(ffmpeg()) });
    let tools = LinkTools::new(std::env::temp_dir().join("byfiles-links-test"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let version = tools.install(&JobCtx::new(Arc::default(), move |f, _| log.lock().unwrap().push(f))).unwrap();
    assert_eq!(tools.version(), Some(version));
    let seen = seen.lock().unwrap();
    assert!(seen.is_sorted() && seen.last() == Some(&1.0), "{seen:?}");
    tools
});

fn see(link: &str) -> Found {
    look(&TOOLS, link, &JobCtx::silent()).unwrap_or_else(|e| panic!("{link}: {} {e}", e.code()))
}

/// Codecs, shorter side, seconds and tags, as ffprobe sees them.
fn probe(file: &Path) -> String {
    let out = Command::new(ffmpeg().join("ffprobe.exe"))
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_name,width,height:format=duration:format_tags=title,artist,comment")
        .args(["-of", "compact"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn get(url: &str, target: Target, start: Option<f64>, end: Option<f64>) -> Result<String, ConvertError> {
    let dir = tempfile::tempdir().unwrap();
    let request = LinkRequest { url: url.into(), index: None, title: "x".into(), target, start, end };
    let files = grab(&TOOLS, &request, dir.path(), &JobCtx::silent())?;
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "leftovers");
    let text = format!("{} {}", files[0].file_name().unwrap().to_string_lossy(), probe(&files[0]));
    println!("{url}\n{text}");
    Ok(text)
}

fn seconds(probe: &str) -> f64 {
    let at = probe.find("duration=").unwrap() + 9;
    probe[at..].split(['|', '\r', '\n']).next().unwrap().parse().unwrap()
}

#[test]
#[ignore = "needs the internet"]
fn looks() {
    let film = see(FILM);
    assert!(!film.list && film.items[0].height == Some(2160) && film.items[0].duration == Some(635.0), "{film:?}");
    let picture = thumbnail(film.items[0].thumbnail.as_deref().unwrap(), &JobCtx::silent()).unwrap();
    assert!(picture.starts_with(&[0xff, 0xd8]));
    let list = see("https://www.youtube.com/playlist?list=PL6B3937A5D230E335");
    assert!(list.list && list.items.len() > 10, "{list:?}");
    let post = see(POST);
    assert_eq!(post.items.iter().map(|i| i.index).collect::<Vec<_>>(), [Some(1), Some(2), Some(3)]);
    for link in [TIKTOK, REEL, "https://www.tiktok.com/@nasa"] {
        let found = see(link);
        println!("{:?}", found.items[0]);
        let data = thumbnail(found.items[0].thumbnail.as_deref().unwrap(), &JobCtx::silent()).unwrap();
        assert!(data.len() > 1000);
    }
    let gone = look(&TOOLS, "https://www.youtube.com/watch?v=aaaaaaaaaaa", &JobCtx::silent()).unwrap_err();
    assert_eq!(gone.code(), "linkGone", "{gone}");
}

#[test]
#[ignore = "needs the internet"]
fn videos() {
    for url in [SHORT, TIKTOK, REEL] {
        let text = get(url, Target::Mp4 { height: Some(1080) }, None, None).unwrap();
        assert!(text.contains("h264") && text.contains("aac") && text.contains(&format!("comment={url}")), "{text}");
    }
    let silent = get(SILENT, Target::Mp4 { height: Some(480) }, None, None).unwrap();
    assert!(silent.contains("h264") && !silent.contains("aac"));
}

#[test]
#[ignore = "needs the internet"]
fn audio() {
    for url in [SHORT, TIKTOK, REEL] {
        let text = get(url, Target::Mp3 { kbps: 192 }, None, None).unwrap();
        assert!(text.contains("codec_name=mp3") && text.contains("mjpeg") && text.contains("artist="), "{text}");
    }
    assert_eq!(get(SILENT, Target::Mp3 { kbps: 192 }, None, None).unwrap_err().code(), "linkNoAudio");
}

#[test]
#[ignore = "needs the internet"]
fn pieces() {
    let video = get(FILM, Target::Mp4 { height: Some(480) }, Some(60.0), Some(75.0)).unwrap();
    assert!((seconds(&video) - 15.0).abs() < 0.2 && video.contains("(1.00-1.15)"), "{video}");
    let audio = get(FILM, Target::Mp3 { kbps: 128 }, Some(60.0), Some(75.0)).unwrap();
    assert!((seconds(&audio) - 15.0).abs() < 0.2, "{audio}");
    let late = get(SHORT, Target::Mp3 { kbps: 128 }, Some(9000.0), None).unwrap_err();
    assert_eq!(late.code(), "invalidOption");
}

#[test]
#[ignore = "needs the internet"]
fn cancelling_leaves_nothing() {
    LazyLock::force(&TOOLS);
    let dir = tempfile::tempdir().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let ctx = JobCtx::new(cancel, move |done, stage| {
        if stage == "downloading" && done > 0.02 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    let target = Target::Mp4 { height: None };
    let request = LinkRequest { url: FILM.into(), index: None, title: "x".into(), target, start: None, end: None };
    assert_eq!(grab(&TOOLS, &request, dir.path(), &ctx).unwrap_err().code(), "cancelled");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
