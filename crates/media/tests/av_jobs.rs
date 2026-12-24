//! Progress, cancellation, parallel jobs and engine lookup.
mod common;
use byfiles_core::*;
use byfiles_media::{MediaConfig, engines};
use common::*;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn processes_using(text: &str) -> usize {
    let script = format!(
        "@(Get-CimInstance Win32_Process -Filter \"Name='ffmpeg.exe'\" | \
         Where-Object {{ $_.CommandLine -like '*{text}*' }}).Count"
    );
    let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

#[test]
fn cancelling_kills_ffmpeg_and_cleans_up() {
    let dir = temp();
    let e = av();
    // Cheap to create and slow to encode.
    let args = "-f lavfi -i testsrc2=size=1280x720:rate=30:duration=60 -c:v mpeg4 -q:v 5";
    let args: Vec<&str> = args.split_whitespace().collect();
    let input = ffmpeg(&args, &dir.path().join("largo-cancelable.avi"));
    let out = dir.path().join("salida");
    for to in ["webm", "gif", "mp4"] {
        let cancelled = Arc::new(AtomicBool::new(false));
        let since = Arc::new(Mutex::new(None));
        let (flag, mark) = (cancelled.clone(), since.clone());
        let ctx = JobCtx::new(cancelled, move |fraction, stage| {
            if stage == "converting" && fraction > 0.021 && !flag.swap(true, Ordering::Relaxed) {
                *mark.lock().unwrap() = Some(Instant::now());
            }
        });
        let options = ConvertOptions { quality: Some(90), ..Default::default() };
        let error = e.convert(&job(&input, to, &out, options), &ctx).unwrap_err();
        let elapsed = since.lock().unwrap().expect("there was progress before the end").elapsed();
        assert_eq!(error.code(), "cancelled", "{to}");
        assert!(elapsed < Duration::from_secs(2), "{to}: {elapsed:?}");
        assert_empty(&out);
    }
    assert_eq!(processes_using("largo-cancelable"), 0);
}

#[test]
fn progress_is_real_and_grows() {
    let dir = temp();
    let args = "-f lavfi -i testsrc2=size=1280x720:rate=30:duration=6 -c:v mpeg4 -q:v 5";
    let args: Vec<&str> = args.split_whitespace().collect();
    let input = ffmpeg(&args, &dir.path().join("p.avi"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let ctx = JobCtx::new(Arc::default(), move |f, s| log.lock().unwrap().push((f, s.to_string())));
    let options = ConvertOptions { quality: Some(90), ..Default::default() };
    av().convert(&job(&input, "webm", dir.path(), options), &ctx).unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
    assert_eq!((seen[0].1.as_str(), seen.last().unwrap().0), ("reading", 1.0));
    assert!(seen.iter().filter(|(f, s)| s == "converting" && (0.1..0.9).contains(f)).count() >= 2, "{seen:?}");
}

#[test]
fn parallel_jobs_with_the_same_name() {
    let dir = temp();
    let e = av();
    let input = ffmpeg(&["-f", "lavfi", "-i", "sine=duration=1"], &dir.path().join("a.wav"));
    let out = dir.path().join("out");
    let outputs = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for n in 0..8 {
            let (e, input, out, outputs) = (&e, &input, &out, &outputs);
            s.spawn(move || {
                let to = ["mp3", "flac"][n % 2];
                let files = e.convert(&job(input, to, out, ConvertOptions::default()), &JobCtx::silent());
                outputs.lock().unwrap().extend(files.unwrap());
            });
        }
    });
    let mut outputs = outputs.into_inner().unwrap();
    outputs.sort();
    outputs.dedup();
    assert_eq!(outputs.len(), 8);
    assert!(outputs.iter().all(|o| (probe(o).duration() - 1.0).abs() < 0.1));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 8);
}

#[test]
fn very_long_paths() {
    let dir = temp();
    let mut deep = dir.path().to_path_buf();
    while deep.as_os_str().len() < 330 {
        deep.push("carpeta con un nombre bastante largo ñ");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let short = ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=64x64:duration=1"], &dir.path().join("a.mp4"));
    let input = deep.join("a.mp4");
    std::fs::copy(short, &input).unwrap();
    for to in ["mkv", "gif", "webm"] {
        let out = av().convert(&job(&input, to, &deep, ConvertOptions::default()), &JobCtx::silent()).unwrap();
        assert!(std::fs::metadata(&out[0]).unwrap().len() > 100);
    }
    // As the shell or `canonicalize` may give it.
    let verbatim = deep.canonicalize().unwrap().join("a.mp4");
    assert!(verbatim.to_str().unwrap().starts_with(r"\\?\"));
    av().convert(&job(&verbatim, "mov", &deep, ConvertOptions::default()), &JobCtx::silent()).unwrap();
}

#[test]
fn status_is_fast_and_the_configured_folder_goes_first() {
    let e = av();
    let status = e.status();
    assert!(status.available && status.detail.starts_with("FFmpeg "), "{}", status.detail);
    let start = Instant::now();
    for _ in 0..100 {
        e.status();
    }
    assert!(start.elapsed() < Duration::from_millis(200));
    // A folder with something that is not FFmpeg is skipped in favour of the next place.
    let dir = temp();
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        std::fs::copy(r"C:\Windows\System32\whoami.exe", dir.path().join(name)).unwrap();
    }
    let e = engines(MediaConfig { ffmpeg_dir: Some(dir.path().into()) }).remove(1);
    assert!(e.status().available);
}
