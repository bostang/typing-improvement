//! SQLite storage.
//!
//! One connection behind a mutex (this is a single-person app), and every query
//! runs on Tokio's blocking thread pool. The schema is versioned with
//! `PRAGMA user_version`; [`MIGRATIONS`] holds one script per version.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use typing_core::api::{AppData, Backup, RecordSession, BACKUP_APP};
use typing_core::library::{
    bankable, valid_id, Library, SavedPassage, SavedWord, MAX_RECENT_TITLES,
};
use typing_core::pricing::{CallRecord, Ledger, Provider, Usage};
use typing_core::profile::{Agg, Profile, SessionSummary, WordAgg, MAX_HISTORY};
use typing_core::prompt::{ApiConfig, GeneratedPassage};
use typing_core::settings::{CacheTtl, Settings};
use typing_core::text::clean_word;

use crate::error::AppError;

const SCHEMA_V1: &str = r#"
CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    username      TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT    NOT NULL,
    created_at    REAL    NOT NULL
);

-- Sign-in sessions. Only a SHA-256 of the cookie token is stored.
CREATE TABLE auth_sessions (
    token_hash BLOB    PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    user_agent TEXT    NOT NULL DEFAULT ''
);
CREATE INDEX auth_sessions_user ON auth_sessions(user_id);

CREATE TABLE settings (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    json    TEXT    NOT NULL
);

-- One row per finished typing session.
CREATE TABLE typing_sessions (
    id          INTEGER PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    ts          REAL    NOT NULL,
    wpm         REAL    NOT NULL,
    raw_wpm     REAL    NOT NULL,
    accuracy    REAL    NOT NULL,
    consistency REAL    NOT NULL,
    duration_ms REAL    NOT NULL,
    chars       INTEGER NOT NULL,
    errors      INTEGER NOT NULL,
    kind        TEXT    NOT NULL,
    title       TEXT    NOT NULL
);
CREATE INDEX typing_sessions_user_ts ON typing_sessions(user_id, ts);

CREATE TABLE stats_totals (
    user_id        INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    total_sessions INTEGER NOT NULL,
    total_chars    INTEGER NOT NULL,
    total_ms       REAL    NOT NULL
);

-- The recency-weighted skill profile (see typing_core::profile).
CREATE TABLE key_stats (
    user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item     TEXT    NOT NULL,
    attempts REAL    NOT NULL,
    errors   REAL    NOT NULL,
    lat_sum  REAL    NOT NULL,
    lat_n    REAL    NOT NULL,
    PRIMARY KEY (user_id, item)
) WITHOUT ROWID;

CREATE TABLE bigram_stats (
    user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item     TEXT    NOT NULL,
    attempts REAL    NOT NULL,
    errors   REAL    NOT NULL,
    lat_sum  REAL    NOT NULL,
    lat_n    REAL    NOT NULL,
    PRIMARY KEY (user_id, item)
) WITHOUT ROWID;

CREATE TABLE confusions (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    pair    TEXT    NOT NULL,
    weight  REAL    NOT NULL,
    PRIMARY KEY (user_id, pair)
) WITHOUT ROWID;

CREATE TABLE problem_words (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    word    TEXT    NOT NULL,
    misses  REAL    NOT NULL,
    slow    REAL    NOT NULL,
    last_ts REAL    NOT NULL,
    PRIMARY KEY (user_id, word)
) WITHOUT ROWID;

-- Saved passages and the word bank.
CREATE TABLE passages (
    id            TEXT    NOT NULL,
    user_id       INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title         TEXT    NOT NULL,
    text          TEXT    NOT NULL,
    category      TEXT    NOT NULL,
    takeaway      TEXT    NOT NULL,
    source        TEXT    NOT NULL,
    created_ts    REAL    NOT NULL,
    practiced     INTEGER NOT NULL DEFAULT 0,
    best_wpm      REAL    NOT NULL DEFAULT 0,
    best_accuracy REAL    NOT NULL DEFAULT 0,
    last_ts       REAL    NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, id),
    UNIQUE (user_id, text)
);

CREATE TABLE words (
    user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    word     TEXT    NOT NULL,
    added_ts REAL    NOT NULL,
    PRIMARY KEY (user_id, word)
);

-- Every passage generated (by Claude or Gemini), with its tokens and cost.
-- `cache_ttl` is "5m" or "1h" for Claude and "implicit" for Gemini. "Reset counters" only clears
-- `counted`, so the record of what was spent is kept.
CREATE TABLE generations (
    id                          INTEGER PRIMARY KEY,
    user_id                     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    ts                          REAL    NOT NULL,
    requested_model             TEXT    NOT NULL,
    model                       TEXT    NOT NULL,
    effort                      TEXT    NOT NULL,
    cache_ttl                   TEXT    NOT NULL,
    category                    TEXT    NOT NULL,
    title                       TEXT    NOT NULL,
    passage_json                TEXT    NOT NULL,
    input_tokens                INTEGER NOT NULL,
    output_tokens               INTEGER NOT NULL,
    cache_creation_input_tokens INTEGER NOT NULL,
    cache_read_input_tokens     INTEGER NOT NULL,
    cache_write_5m              INTEGER NOT NULL,
    cache_write_1h              INTEGER NOT NULL,
    cost                        REAL    NOT NULL,
    saved                       REAL    NOT NULL,
    latency_ms                  REAL    NOT NULL,
    fell_back                   INTEGER NOT NULL,
    counted                     INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX generations_user_ts ON generations(user_id, ts);

-- Usage totals imported from a backup (added to the counted generations).
CREATE TABLE usage_carryover (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    json    TEXT    NOT NULL
);
"#;

/// Schema scripts; entry `i` upgrades the database from version `i` to `i + 1`.
const MIGRATIONS: &[&str] = &[SCHEMA_V1];

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// Open (or create) the database file. A new file and its folder are made
    /// readable by the current user only.
    pub fn open(path: &Path) -> Result<Db, String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            if !dir.exists() {
                create_private_dir(dir)
                    .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            }
        }
        if !path.exists() {
            create_private_file(path)
                .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        }
        let conn =
            Connection::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        Db::init(conn).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// A throwaway database for tests.
    pub fn open_in_memory() -> Db {
        Db::init(Connection::open_in_memory().expect("in-memory database")).expect("schema")
    }

    fn init(mut conn: Connection) -> Result<Db, String> {
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )
        .map_err(|e| e.to_string())?;
        migrate(&mut conn)?;
        Ok(Db {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run `f` with the connection on the blocking thread pool.
    pub async fn call<T, F>(&self, f: F) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, AppError> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut c = conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            f(&mut c)
        })
        .await
        .map_err(|e| AppError::Internal(format!("database task failed: {e}")))?
    }

    /// Synchronous access, for the command-line tools.
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> T) -> T {
        let mut c = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut c)
    }
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

#[cfg(unix)]
fn create_private_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map(|_| ())
}

#[cfg(not(unix))]
fn create_private_file(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
}

fn migrate(conn: &mut Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if version as usize > MIGRATIONS.len() {
        return Err(format!(
            "the database has schema version {version}, but this server only knows up to {}. Use a newer server.",
            MIGRATIONS.len()
        ));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute_batch(sql)
            .and_then(|()| tx.pragma_update(None, "user_version", (i + 1) as i64))
            .map_err(|e| format!("upgrading the database to version {}: {e}", i + 1))?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ users

pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
}

pub fn count_users(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
}

/// Case-insensitive lookup.
pub fn find_user(c: &Connection, username: &str) -> rusqlite::Result<Option<UserRow>> {
    c.query_row(
        "SELECT id, username, password_hash FROM users WHERE username = ?1",
        [username],
        |r| {
            Ok(UserRow {
                id: r.get(0)?,
                username: r.get(1)?,
                password_hash: r.get(2)?,
            })
        },
    )
    .optional()
}

pub fn create_user(
    c: &Connection,
    username: &str,
    password_hash: &str,
    now: f64,
) -> Result<i64, String> {
    if find_user(c, username).map_err(|e| e.to_string())?.is_some() {
        return Err(format!("an account named {username:?} already exists"));
    }
    c.execute(
        "INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
        params![username, password_hash, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn set_password(c: &Connection, user_id: i64, password_hash: &str) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE users SET password_hash = ?2 WHERE id = ?1",
        params![user_id, password_hash],
    )?;
    Ok(())
}

/// `(username, created_at, typing sessions)`
pub fn list_users(c: &Connection) -> rusqlite::Result<Vec<(String, f64, i64)>> {
    let mut st = c.prepare(
        "SELECT u.username, u.created_at, (SELECT COUNT(*) FROM typing_sessions s WHERE s.user_id = u.id)
         FROM users u ORDER BY u.id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    rows.collect()
}

// ------------------------------------------------------------------ sign-in sessions

pub struct AuthSession {
    pub user_id: i64,
    pub username: String,
    pub expires_at: i64,
}

pub fn create_auth_session(
    c: &Connection,
    token_hash: &[u8],
    user_id: i64,
    now: i64,
    expires_at: i64,
    user_agent: &str,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO auth_sessions (token_hash, user_id, created_at, expires_at, user_agent) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![token_hash, user_id, now, expires_at, user_agent],
    )?;
    Ok(())
}

/// The unexpired session with this token hash.
pub fn find_auth_session(
    c: &Connection,
    token_hash: &[u8],
    now: i64,
) -> rusqlite::Result<Option<AuthSession>> {
    c.query_row(
        "SELECT s.user_id, u.username, s.expires_at FROM auth_sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.expires_at > ?2",
        params![token_hash, now],
        |r| Ok(AuthSession { user_id: r.get(0)?, username: r.get(1)?, expires_at: r.get(2)? }),
    )
    .optional()
}

pub fn extend_auth_session(
    c: &Connection,
    token_hash: &[u8],
    expires_at: i64,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE auth_sessions SET expires_at = ?2 WHERE token_hash = ?1",
        params![token_hash, expires_at],
    )?;
    Ok(())
}

pub fn delete_auth_session(c: &Connection, token_hash: &[u8]) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM auth_sessions WHERE token_hash = ?1",
        [token_hash],
    )?;
    Ok(())
}

/// Sign a user out everywhere, optionally keeping one session. Returns how many ended.
pub fn delete_user_sessions(
    c: &Connection,
    user_id: i64,
    keep: Option<&[u8]>,
) -> rusqlite::Result<usize> {
    match keep {
        Some(h) => c.execute(
            "DELETE FROM auth_sessions WHERE user_id = ?1 AND token_hash != ?2",
            params![user_id, h],
        ),
        None => c.execute("DELETE FROM auth_sessions WHERE user_id = ?1", [user_id]),
    }
}

pub fn purge_expired_sessions(c: &Connection, now: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", [now])?;
    Ok(())
}

// ------------------------------------------------------------------ settings

pub fn load_settings(c: &Connection, uid: i64) -> rusqlite::Result<Settings> {
    let json: Option<String> = c
        .query_row("SELECT json FROM settings WHERE user_id = ?1", [uid], |r| {
            r.get(0)
        })
        .optional()?;
    let mut s: Settings = json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    s.sanitize();
    Ok(s)
}

pub fn save_settings(c: &Connection, uid: i64, s: &Settings) -> rusqlite::Result<()> {
    let json = serde_json::to_string(s).unwrap_or_else(|_| "{}".into());
    c.execute(
        "INSERT INTO settings (user_id, json) VALUES (?1, ?2) ON CONFLICT(user_id) DO UPDATE SET json = excluded.json",
        params![uid, json],
    )?;
    Ok(())
}

// ------------------------------------------------------------------ statistics

fn load_aggs(c: &Connection, table: &str, uid: i64) -> rusqlite::Result<Vec<(String, Agg)>> {
    let mut st = c.prepare_cached(&format!(
        "SELECT item, attempts, errors, lat_sum, lat_n FROM {table} WHERE user_id = ?1"
    ))?;
    let rows = st.query_map([uid], |r| {
        Ok((
            r.get(0)?,
            Agg {
                attempts: r.get(1)?,
                errors: r.get(2)?,
                lat_sum: r.get(3)?,
                lat_n: r.get(4)?,
            },
        ))
    })?;
    rows.collect()
}

/// The profile without its session history.
fn load_stats(c: &Connection, uid: i64) -> rusqlite::Result<Profile> {
    let mut p = Profile {
        keys: load_aggs(c, "key_stats", uid)?.into_iter().collect(),
        bigrams: load_aggs(c, "bigram_stats", uid)?.into_iter().collect(),
        ..Default::default()
    };
    {
        let mut st = c.prepare_cached("SELECT pair, weight FROM confusions WHERE user_id = ?1")?;
        let rows = st.query_map([uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
        for row in rows {
            let (k, w) = row?;
            p.confusions.insert(k, w);
        }
    }
    {
        let mut st = c.prepare_cached(
            "SELECT word, misses, slow, last_ts FROM problem_words WHERE user_id = ?1",
        )?;
        let rows = st.query_map([uid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                WordAgg {
                    misses: r.get(1)?,
                    slow: r.get(2)?,
                    last_ts: r.get(3)?,
                },
            ))
        })?;
        for row in rows {
            let (k, w) = row?;
            p.words.insert(k, w);
        }
    }
    if let Some((s, ch, ms)) = c
        .query_row(
            "SELECT total_sessions, total_chars, total_ms FROM stats_totals WHERE user_id = ?1",
            [uid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, f64>(2)?,
                ))
            },
        )
        .optional()?
    {
        p.total_sessions = s.max(0) as u32;
        p.total_chars = ch.max(0) as u64;
        p.total_ms = ms;
    }
    Ok(p)
}

/// The profile with the most recent `history_limit` sessions (all when `None`).
pub fn load_profile(
    c: &Connection,
    uid: i64,
    history_limit: Option<usize>,
) -> rusqlite::Result<Profile> {
    let mut p = load_stats(c, uid)?;
    let limit = history_limit.map(|n| n as i64).unwrap_or(-1);
    let mut st = c.prepare_cached(
        "SELECT ts, wpm, raw_wpm, accuracy, consistency, duration_ms, chars, errors, kind, title
         FROM typing_sessions WHERE user_id = ?1 ORDER BY ts DESC, id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![uid, limit], |r| {
        Ok(SessionSummary {
            ts: r.get(0)?,
            wpm: r.get(1)?,
            raw_wpm: r.get(2)?,
            accuracy: r.get(3)?,
            consistency: r.get(4)?,
            duration_ms: r.get(5)?,
            chars: r.get(6)?,
            errors: r.get(7)?,
            kind: r.get(8)?,
            title: r.get(9)?,
        })
    })?;
    let mut history = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    history.reverse();
    p.history = history;
    Ok(p)
}

/// Replace the stored skill profile (not the session history) with `p`.
fn save_stats(c: &Connection, uid: i64, p: &Profile) -> rusqlite::Result<()> {
    for table in ["key_stats", "bigram_stats", "confusions", "problem_words"] {
        c.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [uid])?;
    }
    for (table, map) in [("key_stats", &p.keys), ("bigram_stats", &p.bigrams)] {
        let mut st = c.prepare_cached(&format!(
            "INSERT INTO {table} (user_id, item, attempts, errors, lat_sum, lat_n) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ))?;
        for (k, a) in map {
            st.execute(params![uid, k, a.attempts, a.errors, a.lat_sum, a.lat_n])?;
        }
    }
    {
        let mut st =
            c.prepare_cached("INSERT INTO confusions (user_id, pair, weight) VALUES (?1, ?2, ?3)")?;
        for (k, w) in &p.confusions {
            st.execute(params![uid, k, w])?;
        }
    }
    {
        let mut st = c.prepare_cached(
            "INSERT INTO problem_words (user_id, word, misses, slow, last_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (k, w) in &p.words {
            st.execute(params![uid, k, w.misses, w.slow, w.last_ts])?;
        }
    }
    c.execute(
        "INSERT INTO stats_totals (user_id, total_sessions, total_chars, total_ms) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(user_id) DO UPDATE SET total_sessions = excluded.total_sessions,
             total_chars = excluded.total_chars, total_ms = excluded.total_ms",
        params![uid, p.total_sessions, p.total_chars as i64, p.total_ms],
    )?;
    Ok(())
}

fn insert_summary(c: &Connection, uid: i64, s: &SessionSummary) -> rusqlite::Result<()> {
    let mut st = c.prepare_cached(
        "INSERT INTO typing_sessions (user_id, ts, wpm, raw_wpm, accuracy, consistency, duration_ms, chars, errors, kind, title)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    st.execute(params![
        uid,
        s.ts,
        s.wpm,
        s.raw_wpm,
        s.accuracy,
        s.consistency,
        s.duration_ms,
        s.chars,
        s.errors,
        s.kind,
        s.title
    ])?;
    Ok(())
}

/// Merge a finished session into the profile, store its summary and update the
/// practised passage, all in one transaction.
pub fn record_session(c: &mut Connection, uid: i64, r: &RecordSession) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let mut p = load_stats(&tx, uid)?;
    p.record(&r.analysis, r.summary.clone());
    save_stats(&tx, uid, &p)?;
    insert_summary(&tx, uid, &r.summary)?;
    if let Some(id) = &r.passage_id {
        // Same rules as Library::record_practice.
        tx.execute(
            "UPDATE passages SET practiced = practiced + 1, last_ts = ?3,
                 best_wpm = MAX(best_wpm, ?4), best_accuracy = MAX(best_accuracy, ?5)
             WHERE user_id = ?1 AND id = ?2",
            params![uid, id, r.summary.ts, r.analysis.wpm, r.analysis.accuracy],
        )?;
    }
    tx.commit()
}

/// Delete statistics and session history (the library and usage are kept).
pub fn reset_stats(c: &Connection, uid: i64) -> rusqlite::Result<()> {
    for table in [
        "key_stats",
        "bigram_stats",
        "confusions",
        "problem_words",
        "typing_sessions",
        "stats_totals",
    ] {
        c.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [uid])?;
    }
    Ok(())
}

// ------------------------------------------------------------------ library

pub fn load_library(c: &Connection, uid: i64) -> rusqlite::Result<Library> {
    let mut lib = Library::default();
    {
        let mut st = c.prepare_cached(
            "SELECT id, title, text, category, takeaway, source, created_ts, practiced, best_wpm, best_accuracy, last_ts
             FROM passages WHERE user_id = ?1 ORDER BY created_ts DESC, rowid DESC",
        )?;
        let rows = st.query_map([uid], |r| {
            Ok(SavedPassage {
                id: r.get(0)?,
                title: r.get(1)?,
                text: r.get(2)?,
                category: r.get(3)?,
                takeaway: r.get(4)?,
                source: r.get(5)?,
                created_ts: r.get(6)?,
                practiced: r.get(7)?,
                best_wpm: r.get(8)?,
                best_accuracy: r.get(9)?,
                last_ts: r.get(10)?,
            })
        })?;
        lib.passages = rows.collect::<rusqlite::Result<_>>()?;
    }
    {
        let mut st = c.prepare_cached(
            "SELECT word, added_ts FROM words WHERE user_id = ?1 ORDER BY added_ts DESC, rowid DESC",
        )?;
        let rows = st.query_map([uid], |r| {
            Ok(SavedWord {
                word: r.get(0)?,
                added_ts: r.get(1)?,
            })
        })?;
        lib.words = rows.collect::<rusqlite::Result<_>>()?;
    }
    lib.recent_titles = recent_titles(c, uid, MAX_RECENT_TITLES)?;
    Ok(lib)
}

fn insert_passage(c: &Connection, uid: i64, p: &SavedPassage) -> rusqlite::Result<usize> {
    c.execute(
        "INSERT INTO passages (id, user_id, title, text, category, takeaway, source, created_ts, practiced, best_wpm, best_accuracy, last_ts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) ON CONFLICT DO NOTHING",
        params![
            p.id,
            uid,
            p.title,
            p.text,
            p.category,
            p.takeaway,
            p.source,
            p.created_ts,
            p.practiced,
            p.best_wpm,
            p.best_accuracy,
            p.last_ts
        ],
    )
}

fn passage_id_exists(c: &Connection, uid: i64, id: &str) -> rusqlite::Result<bool> {
    Ok(c.query_row(
        "SELECT 1 FROM passages WHERE user_id = ?1 AND id = ?2",
        params![uid, id],
        |_| Ok(()),
    )
    .optional()?
    .is_some())
}

/// Save a passage. If the same text is already saved, nothing changes and the
/// existing id is returned (like `Library::add_passage`).
pub fn add_passage(c: &Connection, uid: i64, p: &SavedPassage) -> rusqlite::Result<String> {
    let existing: Option<String> = c
        .query_row(
            "SELECT id FROM passages WHERE user_id = ?1 AND text = ?2",
            params![uid, p.text],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let mut p = p.clone();
    let base = p.id.clone();
    let mut n = 2;
    while !valid_id(&p.id) || passage_id_exists(c, uid, &p.id)? {
        p.id = format!("{}-{n}", base.chars().take(40).collect::<String>());
        n += 1;
    }
    insert_passage(c, uid, &p)?;
    Ok(p.id)
}

pub fn delete_passage(c: &Connection, uid: i64, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "DELETE FROM passages WHERE user_id = ?1 AND id = ?2",
        params![uid, id],
    )? > 0)
}

/// Add words to the word bank (each entry may hold several words separated by
/// spaces, commas or semicolons). Returns how many were new.
pub fn add_words(c: &Connection, uid: i64, words: &[String], ts: f64) -> rusqlite::Result<usize> {
    let mut st = c.prepare_cached(
        "INSERT OR IGNORE INTO words (user_id, word, added_ts) VALUES (?1, ?2, ?3)",
    )?;
    let mut added = 0;
    for part in words
        .iter()
        .flat_map(|t| t.split(|ch: char| ch.is_whitespace() || ch == ',' || ch == ';'))
    {
        let w = clean_word(part);
        if bankable(&w) {
            added += st.execute(params![uid, w, ts])?;
        }
    }
    Ok(added)
}

pub fn delete_word(c: &Connection, uid: i64, word: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM words WHERE user_id = ?1 AND word = ?2",
        params![uid, word],
    )?;
    Ok(())
}

pub fn clear_words(c: &Connection, uid: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM words WHERE user_id = ?1", [uid])?;
    Ok(())
}

pub fn clear_library(c: &Connection, uid: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM passages WHERE user_id = ?1", [uid])?;
    clear_words(c, uid)
}

// ------------------------------------------------------------------ AI usage

/// Titles of the latest generated passages, oldest first, without repeats.
pub fn recent_titles(c: &Connection, uid: i64, n: usize) -> rusqlite::Result<Vec<String>> {
    let mut st = c.prepare_cached(
        "SELECT title FROM generations WHERE user_id = ?1 AND title != '' ORDER BY ts DESC, id DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![uid, (n * 2) as i64], |r| r.get::<_, String>(0))?;
    let mut titles: Vec<String> = Vec::new();
    for t in rows {
        let t = t?;
        if !titles.contains(&t) {
            titles.push(t);
        }
        if titles.len() == n {
            break;
        }
    }
    titles.reverse();
    Ok(titles)
}

pub fn insert_generation(
    c: &Connection,
    uid: i64,
    rec: &CallRecord,
    cfg: &ApiConfig,
    category: &str,
    passage: &GeneratedPassage,
) -> rusqlite::Result<()> {
    let u = &rec.usage;
    let ttl = match (cfg.provider(), cfg.cache_ttl) {
        (Provider::Gemini, _) => "implicit",
        (Provider::Claude, CacheTtl::FiveMinutes) => "5m",
        (Provider::Claude, CacheTtl::OneHour) => "1h",
    };
    c.execute(
        "INSERT INTO generations (user_id, ts, requested_model, model, effort, cache_ttl, category, title, passage_json,
             input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens, cache_write_5m, cache_write_1h,
             cost, saved, latency_ms, fell_back)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            uid,
            rec.ts,
            cfg.model,
            rec.model,
            cfg.effort,
            ttl,
            category,
            passage.title,
            serde_json::to_string(passage).unwrap_or_default(),
            u.input_tokens as i64,
            u.output_tokens as i64,
            u.cache_creation_input_tokens as i64,
            u.cache_read_input_tokens as i64,
            u.cache_write_5m as i64,
            u.cache_write_1h as i64,
            rec.cost,
            rec.saved,
            rec.latency_ms,
            rec.fell_back
        ],
    )?;
    Ok(())
}

/// Running totals: imported carry-over plus every counted generation.
pub fn load_ledger(c: &Connection, uid: i64) -> rusqlite::Result<Ledger> {
    let carry: Option<String> = c
        .query_row(
            "SELECT json FROM usage_carryover WHERE user_id = ?1",
            [uid],
            |r| r.get(0),
        )
        .optional()?;
    let mut ledger: Ledger = carry
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    let mut st = c.prepare_cached(
        "SELECT ts, model, input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens,
                cache_write_5m, cache_write_1h, cost, saved, latency_ms, fell_back
         FROM generations WHERE user_id = ?1 AND counted = 1 ORDER BY ts, id",
    )?;
    let rows = st.query_map([uid], |r| {
        let n = |i: usize| r.get::<_, i64>(i).map(|v| v.max(0) as u64);
        Ok(CallRecord {
            ts: r.get(0)?,
            model: r.get(1)?,
            usage: Usage {
                input_tokens: n(2)?,
                output_tokens: n(3)?,
                cache_creation_input_tokens: n(4)?,
                cache_read_input_tokens: n(5)?,
                cache_write_5m: n(6)?,
                cache_write_1h: n(7)?,
            },
            cost: r.get(8)?,
            saved: r.get(9)?,
            latency_ms: r.get(10)?,
            fell_back: r.get(11)?,
        })
    })?;
    for rec in rows {
        ledger.add(rec?);
    }
    Ok(ledger)
}

/// "Reset counters": the generations stay on record but stop counting.
pub fn reset_usage(c: &Connection, uid: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE generations SET counted = 0 WHERE user_id = ?1",
        [uid],
    )?;
    c.execute("DELETE FROM usage_carryover WHERE user_id = ?1", [uid])?;
    Ok(())
}

// ------------------------------------------------------------------ whole account

pub fn load_app_data(c: &Connection, uid: i64) -> rusqlite::Result<AppData> {
    Ok(AppData {
        settings: load_settings(c, uid)?,
        profile: load_profile(c, uid, Some(MAX_HISTORY))?,
        library: load_library(c, uid)?,
        ledger: load_ledger(c, uid)?,
    })
}

/// Everything, with the full session history.
pub fn export(c: &Connection, uid: i64, now: f64) -> rusqlite::Result<Backup> {
    Ok(Backup {
        app: BACKUP_APP.into(),
        version: 1,
        exported_ts: now,
        settings: Some(load_settings(c, uid)?),
        profile: Some(load_profile(c, uid, None)?),
        library: Some(load_library(c, uid)?),
        ledger: Some(load_ledger(c, uid)?),
    })
}

/// Replace each part present in the backup. Returns how many passages were
/// skipped because they were invalid.
pub fn import(c: &mut Connection, uid: i64, b: &Backup) -> Result<usize, AppError> {
    if b.app != BACKUP_APP {
        return Err(AppError::BadRequest(
            "That file is not a Typing Coach backup.".into(),
        ));
    }
    if b.version > 1 {
        return Err(AppError::BadRequest(
            "This backup was made by a newer version of Typing Coach.".into(),
        ));
    }
    let tx = c.transaction()?;
    if let Some(s) = &b.settings {
        let mut s = s.clone();
        s.sanitize();
        save_settings(&tx, uid, &s)?;
    }
    if let Some(p) = &b.profile {
        reset_stats(&tx, uid)?;
        save_stats(&tx, uid, p)?;
        for s in &p.history {
            insert_summary(&tx, uid, s)?;
        }
    }
    let mut skipped = 0;
    if let Some(l) = &b.library {
        tx.execute("DELETE FROM passages WHERE user_id = ?1", [uid])?;
        clear_words(&tx, uid)?;
        // Oldest first, so ties in created_ts keep their order.
        for (i, p) in l.passages.iter().rev().enumerate() {
            let mut p = p.clone();
            if !valid_id(&p.id) || passage_id_exists(&tx, uid, &p.id)? {
                p.id = format!("imported-{i}");
            }
            if p.validate().is_err() || insert_passage(&tx, uid, &p)? == 0 {
                skipped += 1;
            }
        }
        let mut st = tx.prepare_cached(
            "INSERT OR IGNORE INTO words (user_id, word, added_ts) VALUES (?1, ?2, ?3)",
        )?;
        for w in l.words.iter().rev() {
            let word = clean_word(&w.word);
            if bankable(&word) {
                st.execute(params![uid, word, w.added_ts])?;
            }
        }
    }
    if let Some(l) = &b.ledger {
        tx.execute(
            "UPDATE generations SET counted = 0 WHERE user_id = ?1",
            [uid],
        )?;
        tx.execute(
            "INSERT INTO usage_carryover (user_id, json) VALUES (?1, ?2)
             ON CONFLICT(user_id) DO UPDATE SET json = excluded.json",
            params![
                uid,
                serde_json::to_string(l).unwrap_or_else(|_| "{}".into())
            ],
        )?;
    }
    tx.commit()?;
    Ok(skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use typing_core::analysis::{KeySample, SessionAnalysis};

    fn user(db: &Db) -> i64 {
        db.with(|c| create_user(c, "Ana", "hash", 0.0).unwrap())
    }

    fn analysis() -> SessionAnalysis {
        let mut keys = BTreeMap::new();
        keys.insert(
            "e".to_string(),
            KeySample {
                attempts: 40,
                errors: 6,
                lat_sum: 6000.0,
                lat_n: 30,
            },
        );
        keys.insert(
            "t".to_string(),
            KeySample {
                attempts: 30,
                errors: 0,
                lat_sum: 4200.0,
                lat_n: 28,
            },
        );
        let mut bigrams = BTreeMap::new();
        bigrams.insert(
            "th".to_string(),
            KeySample {
                attempts: 12,
                errors: 2,
                lat_sum: 1800.0,
                lat_n: 9,
            },
        );
        let mut confusions = BTreeMap::new();
        confusions.insert("er".to_string(), 4);
        SessionAnalysis {
            wpm: 52.0,
            accuracy: 94.0,
            chars: 300,
            duration_ms: 60_000.0,
            keys,
            bigrams,
            confusions,
            words: vec!["the".into(), "necessary".into()],
            missed_words: vec!["necessary".into()],
            ..Default::default()
        }
    }

    #[test]
    fn schema_migrates_once_and_users_are_case_insensitive() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let v: i64 = c
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v as usize, MIGRATIONS.len());
            migrate(c).unwrap(); // no-op
            create_user(c, "Ana", "h", 0.0).unwrap();
            assert!(create_user(c, "ana", "h", 0.0).is_err());
            assert_eq!(find_user(c, "ANA").unwrap().unwrap().username, "Ana");
        });
    }

    #[test]
    fn recording_matches_the_in_memory_profile() {
        let db = Db::open_in_memory();
        let uid = user(&db);
        let a = analysis();
        let summary = SessionSummary {
            ts: 1000.0,
            wpm: a.wpm,
            accuracy: a.accuracy,
            chars: a.chars,
            ..Default::default()
        };
        let passage = SavedPassage {
            id: "p1".into(),
            text: "the necessary text".into(),
            ..Default::default()
        };
        db.with(|c| assert_eq!(add_passage(c, uid, &passage).unwrap(), "p1"));

        let mut expected = Profile::default();
        for i in 0..3 {
            let s = SessionSummary {
                ts: 1000.0 + i as f64,
                ..summary.clone()
            };
            expected.record(&a, s.clone());
            let r = RecordSession {
                analysis: a.clone(),
                summary: s,
                passage_id: Some("p1".into()),
            };
            db.with(|c| record_session(c, uid, &r).unwrap());
        }
        let stored = db.with(|c| load_profile(c, uid, Some(MAX_HISTORY)).unwrap());
        assert_eq!(stored.history, expected.history);
        assert_eq!(stored.total_sessions, 3);
        assert_eq!(
            stored.words.keys().collect::<Vec<_>>(),
            expected.words.keys().collect::<Vec<_>>()
        );
        for (k, v) in &expected.keys {
            assert!((stored.keys[k].attempts - v.attempts).abs() < 1e-9, "{k}");
        }
        let lib = db.with(|c| load_library(c, uid).unwrap());
        assert_eq!(
            (lib.passages[0].practiced, lib.passages[0].best_wpm),
            (3, 52.0)
        );
        db.with(|c| reset_stats(c, uid).unwrap());
        let empty = db.with(|c| load_profile(c, uid, None).unwrap());
        assert_eq!(empty, Profile::default());
    }

    #[test]
    fn passages_dedupe_and_words_clean_like_the_library() {
        let db = Db::open_in_memory();
        let uid = user(&db);
        db.with(|c| {
            let p = SavedPassage {
                id: "a".into(),
                text: "hello".into(),
                ..Default::default()
            };
            assert_eq!(add_passage(c, uid, &p).unwrap(), "a");
            let dup = SavedPassage {
                id: "b".into(),
                ..p.clone()
            };
            assert_eq!(add_passage(c, uid, &dup).unwrap(), "a");
            let clash = SavedPassage {
                id: "a".into(),
                text: "other".into(),
                ..Default::default()
            };
            assert_eq!(add_passage(c, uid, &clash).unwrap(), "a-2");
            assert_eq!(
                add_words(c, uid, &["Rhythm, rhythm; \"Necessary\"  ".into()], 1.0).unwrap(),
                2
            );
            let mut lib = Library::default();
            lib.add_words_from("Rhythm, rhythm; \"Necessary\"  ", 1.0);
            assert_eq!(
                load_library(c, uid).unwrap().word_strings(),
                lib.word_strings()
            );
            assert!(delete_passage(c, uid, "a").unwrap());
            assert_eq!(load_library(c, uid).unwrap().passages.len(), 1);
        });
    }

    #[test]
    fn ledger_counts_reset_and_carry_over() {
        let db = Db::open_in_memory();
        let uid = user(&db);
        let cfg = ApiConfig {
            model: "claude-opus-5-5".into(),
            effort: "low".into(),
            cache_ttl: CacheTtl::FiveMinutes,
        };
        let rec = |ts: f64, read: u64| CallRecord {
            ts,
            model: "claude-opus-5-5".into(),
            usage: Usage {
                input_tokens: 100,
                output_tokens: 400,
                cache_read_input_tokens: read,
                ..Default::default()
            },
            cost: 0.01,
            saved: 0.005,
            ..Default::default()
        };
        db.with(|c| {
            for (i, t) in ["A", "B", "A"].iter().enumerate() {
                let p = GeneratedPassage {
                    title: t.to_string(),
                    ..Default::default()
                };
                insert_generation(c, uid, &rec(i as f64, i as u64 * 10), &cfg, "science", &p)
                    .unwrap();
            }
            let l = load_ledger(c, uid).unwrap();
            assert_eq!((l.requests, l.cache_hits), (3, 2));
            assert!((l.cost - 0.03).abs() < 1e-12);
            assert_eq!(recent_titles(c, uid, 8).unwrap(), vec!["B", "A"]);
            reset_usage(c, uid).unwrap();
            assert_eq!(load_ledger(c, uid).unwrap(), Ledger::default());
            // The record is kept for the avoid-list even after a reset.
            assert_eq!(recent_titles(c, uid, 8).unwrap().len(), 2);
        });
    }

    #[test]
    fn export_import_round_trip() {
        let db = Db::open_in_memory();
        let uid = user(&db);
        let a = analysis();
        db.with(|c| {
            let s = Settings {
                model: "claude-haiku-5-5".into(),
                ..Default::default()
            };
            save_settings(c, uid, &s).unwrap();
            add_passage(
                c,
                uid,
                &SavedPassage {
                    id: "p1".into(),
                    text: "one".into(),
                    created_ts: 1.0,
                    ..Default::default()
                },
            )
            .unwrap();
            add_passage(
                c,
                uid,
                &SavedPassage {
                    id: "p2".into(),
                    text: "two".into(),
                    created_ts: 2.0,
                    ..Default::default()
                },
            )
            .unwrap();
            add_words(c, uid, &["alpha beta".into()], 3.0).unwrap();
            let r = RecordSession {
                analysis: a.clone(),
                summary: SessionSummary {
                    ts: 5.0,
                    ..Default::default()
                },
                passage_id: None,
            };
            record_session(c, uid, &r).unwrap();
        });
        let backup = db.with(|c| export(c, uid, 9.0).unwrap());
        let json = serde_json::to_string(&backup).unwrap();

        let other = Db::open_in_memory();
        let uid2 = user(&other);
        let parsed: Backup = serde_json::from_str(&json).unwrap();
        assert_eq!(other.with(|c| import(c, uid2, &parsed).unwrap()), 0);
        let again = other.with(|c| export(c, uid2, 9.0).unwrap());
        assert_eq!(again, backup);

        let bad = Backup {
            app: "something-else".into(),
            ..Default::default()
        };
        assert!(other.with(|c| import(c, uid2, &bad)).is_err());
    }
}
