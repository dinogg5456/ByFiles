use byfiles_core::ConvertOptions;
use byfiles_system::{WatchRule, Watcher};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Long enough for a file to be noticed, found stable and delivered.
const SETTLE: Duration = Duration::from_millis(4000);

type Seen = Arc<Mutex<Vec<(String, String)>>>;

struct Bench {
    dir: TempDir,
    seen: Seen,
    watcher: Watcher,
}

fn rule(id: &str, folder: &Path, from: &[&str], to: &str) -> WatchRule {
    WatchRule {
        id: id.into(),
        name: id.into(),
        folder: folder.into(),
        from: from.iter().map(|f| f.to_string()).collect(),
        to: to.into(),
        options: ConvertOptions::default(),
        output_dir: folder.into(),
        enabled: true,
    }
}

impl Bench {
    fn new() -> Self {
        let seen = Seen::default();
        let sink = seen.clone();
        let watcher = Watcher::new(move |rule, path| {
            File::open(&path).expect("readable when delivered");
            sink.lock().unwrap().push((rule.id.clone(), path.file_name().unwrap().to_string_lossy().into_owned()));
        });
        Self { dir: tempfile::Builder::new().prefix("Vigilada ñ ").tempdir().unwrap(), seen, watcher }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn put(&self, name: &str) {
        fs::write(self.path(name), name).unwrap();
    }

    fn seen(&self) -> Vec<String> {
        let mut names: Vec<_> = self.seen.lock().unwrap().iter().map(|(_, n)| n.clone()).collect();
        names.sort();
        names
    }

    fn wait_for(&self, count: usize) {
        let start = Instant::now();
        while self.seen.lock().unwrap().len() < count && start.elapsed() < Duration::from_secs(8) {
            sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn only_new_and_changed_files_that_match() {
    let b = Bench::new();
    for name in ["viejo.docx", "editado.docx", "renombrado.docx"] {
        b.put(name);
    }
    b.watcher.set_rules(vec![rule("r", b.dir.path(), &["docx"], "pdf")]);
    // Right away: nothing may be lost between setting the rules and the first listing.
    // Not the size of "renombrado.docx": on a coarse clock both would look like the same file.
    fs::write(b.path("año nuevo.docx"), "un archivo nuevo de verdad").unwrap();
    b.put("otro.txt");
    b.put("~$viejo.docx");
    b.put(".byfiles-1-1.docx");
    b.put("x.docx.crdownload");
    fs::create_dir(b.path("carpeta.docx")).unwrap();
    fs::write(b.path("carpeta.docx/dentro.docx"), "x").unwrap();
    fs::write(b.path("vacío.docx"), "").unwrap();
    fs::write(b.path("editado.docx"), "contenido nuevo").unwrap();
    fs::rename(b.path("renombrado.docx"), b.path("mismo de antes.docx")).unwrap();
    sleep(SETTLE);
    assert_eq!(b.seen(), ["año nuevo.docx", "editado.docx"]);
    // A finished download, and the empty file being filled.
    fs::rename(b.path("x.docx.crdownload"), b.path("x.docx")).unwrap();
    b.put("vacío.docx");
    sleep(SETTLE);
    assert_eq!(b.seen(), ["año nuevo.docx", "editado.docx", "vacío.docx", "x.docx"], "each one once");
}

#[test]
fn waits_for_slow_writes() {
    let b = Bench::new();
    b.watcher.set_rules(vec![rule("r", b.dir.path(), &[], "pdf")]);
    let mut slow = File::create(b.path("lento.docx")).unwrap();
    for _ in 0..8 {
        slow.write_all(&[1; 1000]).unwrap();
        slow.flush().unwrap();
        sleep(Duration::from_millis(400));
    }
    // Paused for longer than the stable time, but still open.
    sleep(Duration::from_millis(3000));
    assert!(b.seen().is_empty(), "delivered before it was finished");
    slow.write_all(b"fin").unwrap();
    drop(slow);
    b.wait_for(1);
    assert_eq!(b.seen(), ["lento.docx"]);
    sleep(SETTLE);
    assert_eq!(b.seen().len(), 1);
}

#[test]
fn files_moved_into_the_folder() {
    let b = Bench::new();
    let outside = tempfile::tempdir().unwrap();
    let source = outside.path().join("movido.docx");
    fs::write(&source, "x").unwrap();
    b.watcher.set_rules(vec![rule("r", b.dir.path(), &[], "pdf")]);
    if fs::rename(&source, b.path("movido.docx")).is_err() {
        fs::copy(&source, b.path("movido.docx")).unwrap();
    }
    b.wait_for(1);
    assert_eq!(b.seen(), ["movido.docx"]);
}

/// Two opposite rules on one folder that is also the output: the worst case for a loop.
#[test]
fn never_converts_its_own_output() {
    let dir = tempfile::tempdir().unwrap();
    let calls: Seen = Seen::default();
    let holder: Arc<Mutex<Option<Watcher>>> = Arc::default();
    let (sink, own) = (calls.clone(), holder.clone());
    let watcher = Watcher::new(move |rule, path| {
        sink.lock().unwrap().push((rule.id.clone(), path.file_name().unwrap().to_string_lossy().into_owned()));
        let output =
            rule.output_dir.join(format!("{}-{}.{}", path.file_stem().unwrap().to_string_lossy(), rule.id, rule.to));
        fs::write(&output, "resultado").unwrap();
        own.lock().unwrap().as_ref().unwrap().ignore(&[output]);
    });
    watcher.set_rules(vec![rule("a", dir.path(), &[], "pdf"), rule("b", dir.path(), &["pdf"], "docx")]);
    *holder.lock().unwrap() = Some(watcher);
    fs::write(dir.path().join("uno.docx"), "x").unwrap();
    fs::write(dir.path().join("dos.pdf"), "x").unwrap();
    sleep(SETTLE * 2);
    let mut got = calls.lock().unwrap().clone();
    got.sort();
    assert_eq!(got, [("a".into(), "uno.docx".into()), ("b".into(), "dos.pdf".into())]);
    // Edited later by the user, an output counts as any other file.
    fs::write(dir.path().join("dos-b.docx"), "editado a mano").unwrap();
    sleep(SETTLE);
    assert_eq!(calls.lock().unwrap().last().unwrap(), &("a".to_string(), "dos-b.docx".to_string()));
    let watcher = holder.lock().unwrap().take();
    drop(watcher);
}

/// Even if nobody calls `ignore`, one rule cannot feed itself.
#[test]
fn the_target_format_is_never_taken() {
    let b = Bench::new();
    b.watcher.set_rules(vec![rule("r", b.dir.path(), &["pdf", "docx"], "pdf")]);
    b.put("a.pdf");
    b.put("b.docx");
    sleep(SETTLE);
    assert_eq!(b.seen(), ["b.docx"]);
}

#[test]
fn a_folder_that_goes_away_and_comes_back() {
    let b = Bench::new();
    let folder = b.path("usb");
    b.watcher.set_rules(vec![rule("r", &folder, &[], "pdf")]);
    sleep(Duration::from_millis(1200));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("primero.docx"), "x").unwrap();
    b.wait_for(1);
    assert_eq!(b.seen(), ["primero.docx"]);
    // Renaming the folder also proves that no handle keeps it locked.
    fs::rename(&folder, b.path("desconectado")).unwrap();
    sleep(Duration::from_millis(1500));
    fs::write(b.path("desconectado/segundo.docx"), "x").unwrap();
    fs::rename(b.path("desconectado"), &folder).unwrap();
    b.wait_for(2);
    sleep(Duration::from_millis(1500));
    assert_eq!(b.seen(), ["primero.docx", "segundo.docx"]);
}

#[test]
fn rules_change_live() {
    let b = Bench::new();
    let (one, two) = (b.path("uno"), b.path("dos"));
    fs::create_dir(&one).unwrap();
    fs::create_dir(&two).unwrap();
    fs::write(two.join("ya estaba.txt"), "x").unwrap();
    b.watcher.set_rules(vec![rule("a", &one, &["docx"], "pdf")]);
    fs::write(one.join("en curso.docx"), "x").unwrap();
    sleep(Duration::from_millis(1200));
    // Same rule with another filter, so the file being waited for is kept.
    b.watcher.set_rules(vec![rule("a", &one, &["docx", "txt"], "pdf"), rule("b", &two, &[], "pdf")]);
    fs::write(one.join("a.txt"), "x").unwrap();
    fs::write(two.join("b.txt"), "x").unwrap();
    sleep(SETTLE);
    assert_eq!(b.seen(), ["a.txt", "b.txt", "en curso.docx"]);

    let off = WatchRule { enabled: false, ..rule("b", &two, &[], "pdf") };
    b.watcher.set_rules(vec![off]);
    fs::write(one.join("c.txt"), "x").unwrap();
    fs::write(two.join("d.txt"), "x").unwrap();
    sleep(SETTLE);
    assert_eq!(b.seen().len(), 3);
}

#[test]
fn dropping_stops_everything_quickly() {
    let b = Bench::new();
    let rules = (0..5).map(|i| rule(&i.to_string(), b.dir.path(), &[], "pdf")).collect();
    b.watcher.set_rules(rules);
    b.put("a.docx");
    sleep(Duration::from_millis(1500));
    let Bench { dir, seen, watcher } = b;
    let start = Instant::now();
    drop(watcher);
    assert!(start.elapsed() < Duration::from_millis(600));
    let count = seen.lock().unwrap().len();
    assert_eq!(Arc::strong_count(&seen), 1, "threads and callback are gone");
    sleep(Duration::from_millis(2500));
    assert_eq!(seen.lock().unwrap().len(), count);
    drop(dir);
}

#[test]
fn a_panic_in_the_callback_does_not_end_the_watch() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(Mutex::new(0));
    let sink = seen.clone();
    let watcher = Watcher::new(move |_, path| {
        *sink.lock().unwrap() += 1;
        assert!(!path.ends_with("mal.docx"));
    });
    watcher.set_rules(vec![rule("r", dir.path(), &[], "pdf")]);
    fs::write(dir.path().join("mal.docx"), "x").unwrap();
    sleep(SETTLE);
    fs::write(dir.path().join("bien.docx"), "x").unwrap();
    sleep(SETTLE);
    assert_eq!(*seen.lock().unwrap(), 2);
}
