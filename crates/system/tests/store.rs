use byfiles_core::{ConvertError, ConvertOptions};
use byfiles_system::{ExtractTemplate, HistoryItem, Language, Profile, Settings, Store, Theme, WatchRule};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;

const SECRET: &str = "contraseña-secreta-1234";

fn options() -> ConvertOptions {
    ConvertOptions { quality: Some(80), pages: Some("1-3".into()), password: Some(SECRET.into()), ..Default::default() }
}

fn profile(id: &str) -> Profile {
    Profile { id: id.into(), name: "Impresión".into(), to: "pdf".into(), options: options() }
}

fn rule(id: &str) -> WatchRule {
    WatchRule {
        id: id.into(),
        name: "Escáner".into(),
        folder: r"C:\Año nuevo".into(),
        from: vec!["docx".into(), "jpg".into()],
        to: "pdf".into(),
        options: options(),
        output_dir: r"D:\Salida".into(),
        enabled: true,
    }
}

fn item(name: &str, finished_at: i64) -> HistoryItem {
    HistoryItem {
        id: 99,
        finished_at,
        name: name.into(),
        input: format!(r"C:\{name}"),
        from: "docx".into(),
        to: "pdf".into(),
        tool: None,
        outputs: vec![r"C:\a.pdf".into()],
        ok: true,
        error_code: None,
        duration_ms: 1200,
    }
}

fn names(store: &Store, query: &str) -> Vec<String> {
    store.history(query, 100).unwrap().into_iter().map(|h| h.name).collect()
}

#[test]
fn everything_survives_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("datos ñ");
    let settings = Settings {
        theme: Theme::Dark,
        language: Language::En,
        output_dir: Some(r"D:\Año".into()),
        parallel_jobs: 3,
        open_when_done: true,
    };
    {
        let store = Store::open(&dir).unwrap();
        assert_eq!(store.settings().unwrap(), Settings::default());
        store.save_settings(&settings).unwrap();
        for id in ["b", "a"] {
            store.save_profile(&profile(id)).unwrap();
            store.save_watch(&rule(id)).unwrap();
        }
        store.save_profile(&Profile { name: "Otro".into(), ..profile("b") }).unwrap();
        store.add_history(&item("uno.docx", 1)).unwrap();
    }
    let store = Store::open(&dir).unwrap();
    assert_eq!(store.settings().unwrap(), settings);
    let clean = ConvertOptions { password: None, ..options() };
    let expected = [
        Profile { name: "Otro".into(), options: clean.clone(), ..profile("b") },
        Profile { options: clean.clone(), ..profile("a") },
    ];
    assert_eq!(store.profiles().unwrap(), expected, "order is kept when editing");
    assert_eq!(store.watches().unwrap(), ["b", "a"].map(|id| WatchRule { options: clean.clone(), ..rule(id) }));
    assert_eq!(store.history("", 10).unwrap(), [HistoryItem { id: 1, ..item("uno.docx", 1) }]);
    store.delete_profile("b").unwrap();
    store.delete_watch("a").unwrap();
    store.delete_watch("no existe").unwrap();
    assert_eq!((store.profiles().unwrap().len(), store.watches().unwrap().len()), (1, 1));
}

#[test]
fn passwords_never_reach_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.save_profile(&profile("a")).unwrap();
    store.save_watch(&rule("a")).unwrap();
    let search = |text: &str| {
        let files = fs::read_dir(dir.path()).unwrap().flatten();
        files.filter(|f| fs::read(f.path()).unwrap().windows(text.len()).any(|w| w == text.as_bytes())).count()
    };
    let while_open = (search("secreta"), search("Impresi"));
    drop(store);
    assert_eq!((while_open.0, search("secreta")), (0, 0));
    assert!(while_open.1 > 0 && search("Impresi") > 0, "the search itself works");
}

#[test]
fn a_corrupt_database_is_kept_and_replaced() {
    for damage in ["header", "middle"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bypdf.db");
        {
            let store = Store::open(dir.path()).unwrap();
            for i in 0..500 {
                store.add_history(&item(&format!("{i}.docx"), i)).unwrap();
            }
        }
        let mut bytes = fs::read(&path).unwrap();
        let range = if damage == "header" { 0..100 } else { 4096..bytes.len() };
        bytes[range].fill(0xAB);
        fs::write(&path, &bytes).unwrap();

        let store = Store::open(dir.path()).unwrap();
        assert!(store.history("", 10).unwrap().is_empty());
        store.add_history(&item("nuevo.docx", 1)).unwrap();
        let kept =
            fs::read_dir(dir.path()).unwrap().flatten().find(|f| f.file_name().to_string_lossy().contains("corrupt-"));
        assert_eq!(fs::read(kept.expect("the damaged file is kept").path()).unwrap(), bytes, "{damage}");
    }
}

#[test]
fn a_database_from_a_newer_version_does_not_block_the_app() {
    let dir = tempfile::tempdir().unwrap();
    drop(Store::open(dir.path()).unwrap());
    let db = rusqlite::Connection::open(dir.path().join("bypdf.db")).unwrap();
    db.pragma_update(None, "user_version", 1000).unwrap();
    drop(db);
    Store::open(dir.path()).unwrap().save_profile(&profile("a")).unwrap();
    assert!(fs::read_dir(dir.path()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("newer-")));
}

#[test]
fn history_search_and_limits() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    for (i, name) in ["Información.docx", "100% algodón.docx", "a_b.docx", r"c\d.docx"].iter().enumerate() {
        assert_eq!(store.add_history(&item(name, i as i64)).unwrap(), i as i64 + 1);
    }
    store
        .add_history(&HistoryItem {
            to: "pdf".into(),
            from: "pdf".into(),
            tool: Some("merge".into()),
            ..item("z.pdf", 9)
        })
        .unwrap();
    assert_eq!(names(&store, ""), ["z.pdf", r"c\d.docx", "a_b.docx", "100% algodón.docx", "Información.docx"]);
    assert_eq!(names(&store, "INFORMACION"), ["Información.docx"]);
    assert_eq!(names(&store, "algodón"), ["100% algodón.docx"]);
    assert_eq!(names(&store, "%"), ["100% algodón.docx"]);
    assert_eq!(names(&store, "_"), ["a_b.docx"]);
    assert_eq!(names(&store, r"\"), [r"c\d.docx"]);
    assert_eq!(names(&store, "docx info"), ["Información.docx"]);
    assert_eq!(names(&store, "merge"), ["z.pdf"]);
    assert!(names(&store, "' OR 1=1 --").is_empty());
    assert_eq!(store.history("", 2).unwrap().len(), 2);
    assert_eq!(store.history("", 0).unwrap().len(), 0);
    store.clear_history().unwrap();
    assert!(names(&store, "").is_empty());
    assert_eq!(store.add_history(&item("x", 1)).unwrap(), 6, "ids are not reused");
}

#[test]
fn old_history_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    for i in 0..5010 {
        store.add_history(&item(&format!("{i}"), i)).unwrap();
    }
    let all = store.history("", u32::MAX).unwrap();
    assert_eq!((all.len(), all[0].name.as_str(), all[4999].name.as_str()), (5000, "5009", "10"));
}

#[test]
fn values_are_validated() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let invalid = |r: byfiles_core::Result<()>| assert!(matches!(r, Err(ConvertError::InvalidOption(_))), "{r:?}");
    for parallel_jobs in [0, 1000] {
        invalid(store.save_settings(&Settings { parallel_jobs, ..Default::default() }));
    }
    invalid(store.save_settings(&Settings { output_dir: Some("relativa".into()), ..Default::default() }));
    store.save_settings(&Settings { output_dir: Some("".into()), ..Default::default() }).unwrap();
    assert_eq!(store.settings().unwrap().output_dir, None);
    invalid(store.save_profile(&Profile { to: "exe".into(), ..profile("a") }));
    invalid(store.save_profile(&Profile { name: " ".into(), ..profile("a") }));
    invalid(store.save_watch(&WatchRule { folder: "x".into(), ..rule("a") }));
    invalid(store.save_watch(&WatchRule { from: vec!["nada".into()], ..rule("a") }));
    store.save_watch(&WatchRule { output_dir: "".into(), ..rule("a") }).unwrap();
    assert_eq!(store.watches().unwrap()[0].output_dir, Path::new(r"C:\Año nuevo"));
}

#[test]
fn many_threads_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path()).unwrap());
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let store = store.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    store.add_history(&item(&format!("{t}-{i}"), i)).unwrap();
                    store.history("docx", 5).unwrap();
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(store.history("", 1000).unwrap().len(), 400);
}

/// Field names of an interface in src/lib/api.ts, sorted.
fn fields_in_api(interface: &str) -> Vec<String> {
    let api = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/api.ts")).unwrap();
    let body = api.split_once(&format!("export interface {interface} {{")).unwrap().1.split_once("\n}").unwrap().0;
    let body = body.split_once(" }\n").map_or(body, |(line, _)| line);
    let mut clean = String::new();
    let mut rest = body;
    while let Some((before, after)) = rest.split_once("/*") {
        clean += before;
        rest = after.split_once("*/").unwrap().1;
    }
    clean += rest;
    let mut fields: Vec<String> = clean
        .split(';')
        .filter_map(|f| f.split_once(':'))
        .map(|(name, _)| name.trim().trim_end_matches('?').into())
        .collect();
    fields.sort();
    fields
}

fn keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

#[test]
fn json_matches_the_frontend() {
    let to = |v: &dyn Fn() -> Value| v();
    let settings = to(&|| serde_json::to_value(Settings::default()).unwrap());
    assert_eq!(keys(&settings), fields_in_api("Settings"));
    assert_eq!(
        (&settings["theme"], &settings["language"], &settings["outputDir"]),
        (&json!("system"), &json!("es"), &Value::Null)
    );
    assert!((2..=4).contains(&settings["parallelJobs"].as_u64().unwrap()));
    assert_eq!(settings["openWhenDone"], false);
    let history = serde_json::to_value(item("a", 5)).unwrap();
    assert_eq!(keys(&history), fields_in_api("HistoryItem"));
    assert_eq!(
        (&history["finishedAt"], &history["tool"], &history["errorCode"]),
        (&json!(5), &Value::Null, &Value::Null)
    );
    let profile_json = serde_json::to_value(profile("a")).unwrap();
    assert_eq!(keys(&profile_json), fields_in_api("Profile"));
    let rule_json = serde_json::to_value(rule("a")).unwrap();
    assert_eq!(keys(&rule_json), fields_in_api("WatchRule"));
    assert_eq!(rule_json["outputDir"], r"D:\Salida");
    assert_eq!(serde_json::from_value::<WatchRule>(rule_json).unwrap(), rule("a"));

    // As the frontend sends it: optional fields may be missing.
    let sent = json!({"id": "x", "name": "n", "folder": "C:\\a", "from": [], "to": "pdf", "options": {}, "outputDir": "", "enabled": true});
    serde_json::from_value::<WatchRule>(sent).unwrap();
}

#[test]
fn keeps_what_was_taught_also_in_a_database_from_before() {
    let dir = tempfile::tempdir().unwrap();
    drop(Store::open(dir.path()).unwrap());
    let db = rusqlite::Connection::open(dir.path().join("bypdf.db")).unwrap();
    db.execute_batch("DROP TABLE extract_templates").unwrap();
    drop(db);

    let store = Store::open(dir.path()).unwrap();
    let area = byfiles_core::Area { page: 1, x: 0.5, y: 0.1, width: 0.2, height: 0.02 };
    let anchor = Some(byfiles_core::Anchor { text: "Total".into(), dx: 0.1, dy: 0.0 });
    let field =
        byfiles_core::ExtractField { name: "Total".into(), kind: byfiles_core::FieldKind::Number, area, anchor };
    let mut template = ExtractTemplate { id: "a".into(), name: "Luz".into(), fields: vec![field] };
    store.save_extract_template(&template).unwrap();
    template.name = "Energía".into();
    store.save_extract_template(&template).unwrap();
    assert_eq!(store.extract_templates().unwrap(), [template.clone()]);
    template.fields.clear();
    assert!(store.save_extract_template(&template).is_err());
    store.delete_extract_template("a").unwrap();
    assert!(store.extract_templates().unwrap().is_empty());
}
