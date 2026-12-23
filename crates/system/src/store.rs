use crate::types::{ExtractTemplate, HistoryItem, Profile, Settings, WatchRule};
use byfiles_core::{ConvertError, ConvertOptions, Result};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// From when the app was called ByPDF; renaming it would lose the history.
const FILE: &str = "bypdf.db";
const VERSION: i64 = 1;
const MAX_HISTORY: u32 = 5000;

const SCHEMA: &str = "
CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE profiles (position INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    target TEXT NOT NULL, options TEXT NOT NULL);
CREATE TABLE watches (position INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    folder TEXT NOT NULL, sources TEXT NOT NULL, target TEXT NOT NULL, options TEXT NOT NULL,
    output_dir TEXT NOT NULL, enabled INTEGER NOT NULL);
CREATE TABLE history (id INTEGER PRIMARY KEY AUTOINCREMENT, finished_at INTEGER NOT NULL, name TEXT NOT NULL,
    input TEXT NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, tool TEXT, outputs TEXT NOT NULL,
    ok INTEGER NOT NULL, error_code TEXT, duration_ms INTEGER NOT NULL, search TEXT NOT NULL);
CREATE INDEX history_by_date ON history (finished_at DESC, id DESC);
";

/// Added in 0.3.0. The version stays the same because older versions of the app simply ignore it;
/// with a new number they would put the whole database aside.
const EXTRA: &str = "
CREATE TABLE IF NOT EXISTS extract_templates (position INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL, fields TEXT NOT NULL);
";

/// Safe to share between threads behind an `Arc`.
pub struct Store {
    db: Mutex<Connection>,
}

enum OpenError {
    /// The file cannot be used, but the app can go on with a new one.
    Unusable(&'static str),
    Other(ConvertError),
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Self::Unusable("corrupt"),
            _ => Self::Other(failed(e)),
        }
    }
}

fn failed(e: rusqlite::Error) -> ConvertError {
    ConvertError::Failed(format!("database: {e}"))
}

fn to_json(value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| ConvertError::Failed(e.to_string()))
}

/// A value written by another version falls back to its default instead of hiding the whole row.
fn from_json<T: DeserializeOwned + Default>(row: &Row, column: &str) -> rusqlite::Result<T> {
    Ok(serde_json::from_str(&row.get::<_, String>(column)?).unwrap_or_default())
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let db = match connect(&path) {
            Ok(db) => db,
            Err(OpenError::Other(e)) => return Err(e),
            Err(OpenError::Unusable(reason)) => {
                move_aside(&path, reason)?;
                connect(&path).map_err(|e| match e {
                    OpenError::Other(e) => e,
                    OpenError::Unusable(reason) => ConvertError::Failed(format!("new database is {reason}")),
                })?
            }
        };
        Ok(Self { db: Mutex::new(db) })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, sql: &str, params: impl rusqlite::Params) -> Result<()> {
        self.db().execute(sql, params).map(|_| ()).map_err(failed)
    }

    fn list<T>(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
        read: fn(&Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let db = self.db();
        let mut query = db.prepare_cached(sql).map_err(failed)?;
        let rows = query.query_map(params, read).map_err(failed)?;
        rows.collect::<rusqlite::Result<_>>().map_err(failed)
    }

    pub fn settings(&self) -> Result<Settings> {
        let json: Option<String> =
            self.db().query_row("SELECT json FROM settings", [], |r| r.get(0)).optional().map_err(failed)?;
        let saved = json.and_then(|j| serde_json::from_str::<Settings>(&j).ok());
        Ok(saved.and_then(|s| s.validated().ok()).unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let json = to_json(&settings.validated()?)?;
        self.run("INSERT INTO settings (id, json) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET json = ?1", [json])
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        self.list("SELECT * FROM profiles ORDER BY position", [], |r| {
            Ok(Profile {
                id: r.get("id")?,
                name: r.get("name")?,
                to: r.get("target")?,
                options: from_json::<ConvertOptions>(r, "options")?,
            })
        })
    }

    /// Creates it, or replaces the one with the same id.
    pub fn save_profile(&self, profile: &Profile) -> Result<()> {
        let p = profile.validated()?;
        self.run(
            "INSERT INTO profiles (id, name, target, options) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET name = ?2, target = ?3, options = ?4",
            params![p.id, p.name, p.to, to_json(&p.options)?],
        )
    }

    pub fn delete_profile(&self, id: &str) -> Result<()> {
        self.run("DELETE FROM profiles WHERE id = ?1", [id])
    }

    pub fn extract_templates(&self) -> Result<Vec<ExtractTemplate>> {
        let all = self.list("SELECT * FROM extract_templates ORDER BY position", [], |r| {
            Ok(ExtractTemplate { id: r.get("id")?, name: r.get("name")?, fields: from_json(r, "fields")? })
        })?;
        Ok(all)
    }

    /// Creates it, or replaces the one with the same id.
    pub fn save_extract_template(&self, template: &ExtractTemplate) -> Result<()> {
        template.validated()?;
        self.run(
            "INSERT INTO extract_templates (id, name, fields) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET name = ?2, fields = ?3",
            params![template.id, template.name, to_json(&template.fields)?],
        )
    }

    pub fn delete_extract_template(&self, id: &str) -> Result<()> {
        self.run("DELETE FROM extract_templates WHERE id = ?1", [id])
    }

    pub fn watches(&self) -> Result<Vec<WatchRule>> {
        self.list("SELECT * FROM watches ORDER BY position", [], |r| {
            Ok(WatchRule {
                id: r.get("id")?,
                name: r.get("name")?,
                folder: PathBuf::from(r.get::<_, String>("folder")?),
                from: from_json(r, "sources")?,
                to: r.get("target")?,
                options: from_json::<ConvertOptions>(r, "options")?,
                output_dir: PathBuf::from(r.get::<_, String>("output_dir")?),
                enabled: r.get("enabled")?,
            })
        })
    }

    /// Creates it, or replaces the one with the same id. A blank output folder means the watched one.
    pub fn save_watch(&self, rule: &WatchRule) -> Result<()> {
        let w = rule.validated()?;
        self.run(
            "INSERT INTO watches (id, name, folder, sources, target, options, output_dir, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (id) DO UPDATE SET name = ?2, folder = ?3, sources = ?4, target = ?5, options = ?6,
             output_dir = ?7, enabled = ?8",
            params![
                w.id,
                w.name,
                w.folder.to_string_lossy(),
                to_json(&w.from)?,
                w.to,
                to_json(&w.options)?,
                w.output_dir.to_string_lossy(),
                w.enabled
            ],
        )
    }

    pub fn delete_watch(&self, id: &str) -> Result<()> {
        self.run("DELETE FROM watches WHERE id = ?1", [id])
    }

    /// Ignores `item.id` and returns the new one. The oldest entries go once there are too many.
    pub fn add_history(&self, item: &HistoryItem) -> Result<i64> {
        let words = [&item.name, &item.from, &item.to, item.tool.as_deref().unwrap_or_default()];
        let outputs = to_json(&item.outputs)?;
        let duration = i64::try_from(item.duration_ms).unwrap_or(i64::MAX);
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        tx.execute(
            "INSERT INTO history (finished_at, name, input, source, target, tool, outputs, ok, error_code, duration_ms, search)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                item.finished_at,
                item.name,
                item.input,
                item.from,
                item.to,
                item.tool,
                outputs,
                item.ok,
                item.error_code,
                duration,
                fold(&words.join(" "))
            ],
        )
        .map_err(failed)?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "DELETE FROM history WHERE id <= (SELECT id FROM history ORDER BY id DESC LIMIT 1 OFFSET ?1)",
            [MAX_HISTORY],
        )
        .map_err(failed)?;
        tx.commit().map_err(failed)?;
        Ok(id)
    }

    /// Entries whose name, formats or tool contain every word of `query`, newest first. Case and
    /// accents do not matter.
    pub fn history(&self, query: &str, limit: u32) -> Result<Vec<HistoryItem>> {
        let patterns: Vec<String> = fold(query).split_whitespace().map(|w| format!("%{}%", escape_like(w))).collect();
        let filter = vec![r"search LIKE ? ESCAPE '\'"; patterns.len()].join(" AND ");
        let filter = if filter.is_empty() { String::new() } else { format!("WHERE {filter}") };
        let sql = format!(
            "SELECT * FROM history {filter} ORDER BY finished_at DESC, id DESC LIMIT {}",
            limit.min(MAX_HISTORY)
        );
        self.list(&sql, rusqlite::params_from_iter(patterns), |r| {
            Ok(HistoryItem {
                id: r.get("id")?,
                finished_at: r.get("finished_at")?,
                name: r.get("name")?,
                input: r.get("input")?,
                from: r.get("source")?,
                to: r.get("target")?,
                tool: r.get("tool")?,
                outputs: from_json(r, "outputs")?,
                ok: r.get("ok")?,
                error_code: r.get("error_code")?,
                duration_ms: r.get::<_, i64>("duration_ms")?.max(0) as u64,
            })
        })
    }

    /// File names are private, so they are also wiped from the write-ahead log.
    pub fn clear_history(&self) -> Result<()> {
        self.db().execute_batch("DELETE FROM history; PRAGMA wal_checkpoint(TRUNCATE);").map_err(failed)
    }
}

fn connect(path: &Path) -> std::result::Result<Connection, OpenError> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA secure_delete = ON;")?;
    let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(OpenError::Unusable("corrupt"));
    }
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    match version {
        VERSION => {}
        0 => {
            let tables: i64 = tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
            if tables > 0 {
                return Err(OpenError::Unusable("unknown"));
            }
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        _ => return Err(OpenError::Unusable("newer")),
    }
    tx.execute_batch(EXTRA)?;
    tx.commit()?;
    Ok(db)
}

/// Keeps the file, in case something can be rescued from it.
fn move_aside(path: &Path, reason: &str) -> Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    for suffix in ["", "-wal", "-shm"] {
        let with = |name: String| path.with_file_name(name);
        let from = with(format!("{FILE}{suffix}"));
        if from.exists() {
            fs::rename(from, with(format!("{FILE}.{reason}-{now}{suffix}")))?;
        }
    }
    Ok(())
}

/// "Información" and "INFORMACION" become the same text.
fn fold(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

fn escape_like(word: &str) -> String {
    word.replace('\\', r"\\").replace('%', r"\%").replace('_', r"\_")
}
