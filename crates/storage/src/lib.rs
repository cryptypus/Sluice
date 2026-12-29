//! The service's database. Only the service opens it.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sluice_core::plan::Why;
use sluice_core::*;
use std::path::{Path, PathBuf};

pub use rusqlite::Error;
pub type Result<T> = rusqlite::Result<T>;

/// Each entry brings the database one version forward. Never change an entry
/// that was released; add a new one.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
    CREATE TABLE programs (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL,
        key TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        signature TEXT NOT NULL,
        sha256 TEXT NOT NULL,
        size INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        first_seen INTEGER NOT NULL,
        last_seen INTEGER NOT NULL,
        note TEXT NOT NULL DEFAULT '',
        grp TEXT NOT NULL DEFAULT ''
    );
    CREATE TABLE rules (id INTEGER PRIMARY KEY AUTOINCREMENT, data TEXT NOT NULL);
    CREATE TABLE profiles (id INTEGER PRIMARY KEY AUTOINCREMENT, data TEXT NOT NULL);
    CREATE TABLE blocklists (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        enabled INTEGER NOT NULL,
        added INTEGER NOT NULL,
        count INTEGER NOT NULL,
        ranges TEXT NOT NULL
    );
    CREATE TABLE snapshots (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at INTEGER NOT NULL,
        name TEXT NOT NULL,
        is_undo INTEGER NOT NULL,
        data TEXT NOT NULL
    );
    CREATE TABLE history (
        id INTEGER PRIMARY KEY,
        minute INTEGER NOT NULL,
        program INTEGER NOT NULL,
        direction TEXT NOT NULL,
        remote TEXT NOT NULL,
        port INTEGER NOT NULL,
        protocol INTEGER NOT NULL,
        allowed INTEGER NOT NULL,
        why TEXT NOT NULL,
        count INTEGER NOT NULL,
        UNIQUE (minute, program, direction, remote, port, protocol, allowed, why)
    );
    CREATE INDEX history_by_program ON history (program, id);
    CREATE TABLE usage (
        day INTEGER NOT NULL,
        program INTEGER NOT NULL,
        sent INTEGER NOT NULL,
        received INTEGER NOT NULL,
        PRIMARY KEY (day, program)
    ) WITHOUT ROWID;
    CREATE TABLE alerts (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at INTEGER NOT NULL,
        program INTEGER NOT NULL,
        before TEXT NOT NULL,
        after TEXT NOT NULL,
        asked_again INTEGER NOT NULL
    );
"];

/// Names for addresses. Made outside of the migrations on purpose: an older
/// version ignores the table, so going back after a failed update still works.
const NAMES: &str = "CREATE TABLE IF NOT EXISTS names (remote TEXT PRIMARY KEY, name TEXT NOT NULL) WITHOUT ROWID;";

pub const HOUR_MS: Millis = 3_600_000;
pub const MINUTE_MS: Millis = 60_000;
pub const DAY_MS: Millis = 86_400_000;
const UNUSED_NAMES: &str = "DELETE FROM names WHERE remote NOT IN (SELECT remote FROM history)";
const UNDO_STEPS: i64 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub signature: Signature,
    pub sha256: String,
    pub size: u64,
    pub modified: Millis,
    pub first_seen: Millis,
    pub last_seen: Millis,
    pub note: String,
    pub group: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Entry {
    /// Start of the minute.
    pub minute: Millis,
    pub program: i64,
    pub direction: Direction,
    pub remote: String,
    pub port: u16,
    pub protocol: u8,
    pub allowed: bool,
    pub why: Option<Why>,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryFilter {
    pub program: Option<i64>,
    pub allowed: Option<bool>,
    /// Part of the address or of the program's name, or a port number.
    pub text: Option<String>,
    /// Only rows older than this one.
    pub before: Option<i64>,
    /// Only minutes from this time on, and before that one.
    pub since: Option<Millis>,
    pub until: Option<Millis>,
}

/// Counts of one address: allowed and blocked.
pub type AddressCount = (String, u32, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocklist {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub added: Millis,
    pub ranges: Vec<IpRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub id: i64,
    pub at: Millis,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: i64,
    pub at: Millis,
    pub program: i64,
    pub before: Signature,
    pub after: Signature,
    pub asked_again: bool,
}

pub struct Database {
    db: Connection,
}

/// How opening went.
pub struct Opened {
    pub database: Database,
    /// Where the damaged file went, if there was one.
    pub damaged: Option<PathBuf>,
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data")
}

fn parse<T: DeserializeOwned>(row: &Row, column: usize) -> Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text)
        .map_err(|e| Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e)))
}

fn is_damage(e: &Error) -> bool {
    use rusqlite::ErrorCode::*;
    matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase))
        || matches!(e, Error::FromSqlConversionFailure(..) | Error::InvalidColumnType(..))
}

impl Database {
    /// Opens the database. A damaged file is kept under another name and an
    /// empty database takes its place.
    pub fn open(path: &Path, now: Millis) -> Result<Opened> {
        match Self::open_checked(path) {
            Ok(database) => Ok(Opened { database, damaged: None }),
            Err(e) if is_damage(&e) => {
                let kept = path.with_extension(format!("damaged-{now}.db"));
                std::fs::rename(path, &kept).map_err(|_| e)?;
                for extra in ["-wal", "-shm"] {
                    let mut name = path.as_os_str().to_owned();
                    name.push(extra);
                    let _ = std::fs::remove_file(PathBuf::from(name));
                }
                Ok(Opened { database: Self::open_checked(path)?, damaged: Some(kept) })
            }
            Err(e) => Err(e),
        }
    }

    fn open_checked(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if state != "ok" {
            return Err(Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(state)));
        }
        let database = Self::prepare(db)?;
        // Rows that cannot be read are damage too, and must be found now.
        database.rules()?;
        database.profiles()?;
        database.programs()?;
        database.blocklists()?;
        Ok(database)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -2000; PRAGMA trusted_schema = OFF;")?;
        let mut database = Database { db };
        database.migrate()?;
        database.db.execute_batch(NAMES)?;
        Ok(database)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: usize = self.db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > MIGRATIONS.len() {
            let text = "The database was made by a newer version of Sluice. Install that version again.";
            return Err(Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH), Some(text.into())));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let t = self.db.transaction()?;
            t.execute_batch(sql)?;
            t.pragma_update(None, "user_version", i + 1)?;
            t.commit()?;
        }
        Ok(())
    }

    /// Moves everything into the main file. Called before the service ends.
    pub fn checkpoint(&self) -> Result<()> {
        self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    // ---- settings ------------------------------------------------------

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| parse(r, 0)).optional()
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", params![key, json(value)])?;
        Ok(())
    }

    // ---- programs ------------------------------------------------------

    pub fn programs(&self) -> Result<Vec<Program>> {
        let mut q = self.db.prepare(
            "SELECT id, path, name, signature, sha256, size, modified, first_seen, last_seen, note, grp FROM programs",
        )?;
        q.query_map([], |r| {
            Ok(Program {
                id: r.get(0)?,
                path: r.get(1)?,
                name: r.get(2)?,
                signature: parse(r, 3)?,
                sha256: r.get(4)?,
                size: r.get(5)?,
                modified: r.get(6)?,
                first_seen: r.get(7)?,
                last_seen: r.get(8)?,
                note: r.get(9)?,
                group: r.get(10)?,
            })
        })?
        .collect()
    }

    /// Adds the program (id 0) or updates it. Returns its id.
    pub fn save_program(&self, p: &Program) -> Result<i64> {
        self.db.execute(
            "INSERT INTO programs VALUES (nullif(?1, 0), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT (id) DO UPDATE SET path = ?2, key = ?3, name = ?4, signature = ?5, sha256 = ?6, size = ?7,
                modified = ?8, first_seen = ?9, last_seen = ?10, note = ?11, grp = ?12",
            params![
                p.id,
                p.path,
                names::key(&p.path),
                p.name,
                json(&p.signature),
                p.sha256,
                p.size,
                p.modified,
                p.first_seen,
                p.last_seen,
                p.note,
                p.group
            ],
        )?;
        Ok(if p.id == 0 { self.db.last_insert_rowid() } else { p.id })
    }

    /// Forgets programs and what they did.
    pub fn delete_programs(&mut self, ids: &[i64]) -> Result<()> {
        let t = self.db.transaction()?;
        for id in ids {
            for sql in [
                "DELETE FROM programs WHERE id = ?1",
                "DELETE FROM history WHERE program = ?1",
                "DELETE FROM usage WHERE program = ?1",
                "DELETE FROM alerts WHERE program = ?1",
            ] {
                t.execute(sql, [id])?;
            }
        }
        t.execute(UNUSED_NAMES, [])?;
        t.commit()
    }

    // ---- rules and profiles --------------------------------------------

    pub fn rules(&self) -> Result<Vec<Rule>> {
        let mut q = self.db.prepare("SELECT id, data FROM rules ORDER BY id")?;
        q.query_map([], |r| Ok(Rule { id: r.get(0)?, ..parse(r, 1)? }))?.collect()
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut q = self.db.prepare("SELECT id, data FROM profiles ORDER BY id")?;
        q.query_map([], |r| Ok(Profile { id: r.get(0)?, ..parse(r, 1)? }))?.collect()
    }

    /// Stores exactly these rules and profiles, all or nothing. New ones have
    /// id 0 and get an id. `undo` names the step so that it can be undone.
    pub fn replace_rules(&mut self, rules: &mut [Rule], profiles: &mut [Profile], undo: Option<(&str, Millis)>) -> Result<()> {
        let before = undo.map(|_| self.config_json()).transpose()?;
        let t = self.db.transaction()?;
        if let (Some((name, at)), Some(before)) = (undo, before) {
            t.execute("INSERT INTO snapshots (at, name, is_undo, data) VALUES (?1, ?2, 1, ?3)", params![at, name, before])?;
            t.execute(
                "DELETE FROM snapshots WHERE is_undo = 1 AND id NOT IN
                 (SELECT id FROM snapshots WHERE is_undo = 1 ORDER BY id DESC LIMIT ?1)",
                [UNDO_STEPS],
            )?;
        }
        t.execute("DELETE FROM rules", [])?;
        t.execute("DELETE FROM profiles", [])?;
        for r in rules.iter_mut() {
            t.execute("INSERT INTO rules VALUES (nullif(?1, 0), ?2)", params![r.id, json(r)])?;
            r.id = t.last_insert_rowid();
        }
        for p in profiles.iter_mut() {
            t.execute("INSERT INTO profiles VALUES (nullif(?1, 0), ?2)", params![p.id, json(p)])?;
            p.id = t.last_insert_rowid();
        }
        t.commit()
    }

    // ---- snapshots -----------------------------------------------------

    fn config_json(&self) -> Result<String> {
        Ok(json(&(self.rules()?, self.profiles()?)))
    }

    pub fn save_snapshot(&self, name: &str, at: Millis) -> Result<i64> {
        self.db.execute(
            "INSERT INTO snapshots (at, name, is_undo, data) VALUES (?1, ?2, 0, ?3)",
            params![at, name, self.config_json()?],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let mut q = self.db.prepare("SELECT id, at, name FROM snapshots WHERE is_undo = 0 ORDER BY id DESC")?;
        q.query_map([], |r| Ok(Snapshot { id: r.get(0)?, at: r.get(1)?, name: r.get(2)? }))?.collect()
    }

    pub fn delete_snapshot(&self, id: i64) -> Result<bool> {
        Ok(self.db.execute("DELETE FROM snapshots WHERE id = ?1 AND is_undo = 0", [id])? > 0)
    }

    pub fn snapshot(&self, id: i64) -> Result<Option<(Vec<Rule>, Vec<Profile>)>> {
        self.db.query_row("SELECT data FROM snapshots WHERE id = ?1", [id], |r| parse(r, 0)).optional()
    }

    /// The step that undo would take back: its id and name.
    pub fn last_step(&self) -> Result<Option<(i64, String)>> {
        self.db
            .query_row("SELECT id, name FROM snapshots WHERE is_undo = 1 ORDER BY id DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
    }

    pub fn forget_step(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM snapshots WHERE id = ?1 AND is_undo = 1", [id]).map(drop)
    }

    // ---- blocklists ----------------------------------------------------

    pub fn blocklists(&self) -> Result<Vec<Blocklist>> {
        let mut q = self.db.prepare("SELECT id, name, enabled, added, ranges FROM blocklists ORDER BY id")?;
        q.query_map([], |r| {
            Ok(Blocklist { id: r.get(0)?, name: r.get(1)?, enabled: r.get(2)?, added: r.get(3)?, ranges: parse(r, 4)? })
        })?
        .collect()
    }

    pub fn save_blocklist(&self, b: &Blocklist) -> Result<i64> {
        self.db.execute(
            "INSERT OR REPLACE INTO blocklists VALUES (nullif(?1, 0), ?2, ?3, ?4, ?5, ?6)",
            params![b.id, b.name, b.enabled, b.added, b.ranges.len(), json(&b.ranges)],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn delete_blocklist(&self, id: i64) -> Result<bool> {
        Ok(self.db.execute("DELETE FROM blocklists WHERE id = ?1", [id])? > 0)
    }

    // ---- history and use -----------------------------------------------

    /// Adds what happened since the last call, in one transaction.
    pub fn record(
        &mut self,
        entries: impl IntoIterator<Item = (Entry, u32)>,
        usage: impl IntoIterator<Item = (i64, Millis, u64, u64)>,
        seen: impl IntoIterator<Item = (i64, Millis)>,
    ) -> Result<()> {
        let t = self.db.transaction()?;
        {
            let mut add = t.prepare_cached(
                "INSERT INTO history (minute, program, direction, remote, port, protocol, allowed, why, count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT DO UPDATE SET count = count + excluded.count",
            )?;
            for (e, count) in entries {
                add.execute(params![
                    e.minute,
                    e.program,
                    json(&e.direction),
                    e.remote,
                    e.port,
                    e.protocol,
                    e.allowed,
                    json(&e.why),
                    count
                ])?;
            }
            let mut add = t.prepare_cached(
                "INSERT INTO usage VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT DO UPDATE SET sent = sent + excluded.sent, received = received + excluded.received",
            )?;
            for (program, day, sent, received) in usage {
                add.execute(params![day, program, sent, received])?;
            }
            let mut touch = t.prepare_cached("UPDATE programs SET last_seen = ?2 WHERE id = ?1")?;
            for (program, at) in seen {
                touch.execute(params![program, at])?;
            }
        }
        t.commit()
    }

    /// Newest first.
    pub fn history(&self, f: &HistoryFilter, limit: u32) -> Result<Vec<(i64, Entry, u32)>> {
        let mut q = self.db.prepare_cached(
            "SELECT id, minute, program, direction, remote, port, protocol, allowed, why, count FROM history
             WHERE (?1 IS NULL OR program = ?1) AND (?2 IS NULL OR allowed = ?2) AND (?3 IS NULL OR id < ?3)
               AND (?6 IS NULL OR minute >= ?6) AND (?7 IS NULL OR minute < ?7)
               AND (?4 IS NULL OR instr(remote, ?4) > 0 OR port = ?4
                    OR remote IN (SELECT remote FROM names WHERE instr(name, lower(?4)) > 0)
                    OR program IN (SELECT id FROM programs WHERE instr(lower(name), lower(?4)) > 0))
             ORDER BY id DESC LIMIT ?5",
        )?;
        q.query_map(params![f.program, f.allowed, f.before, f.text, limit, f.since, f.until], |r| {
            Ok((
                r.get(0)?,
                Entry {
                    minute: r.get(1)?,
                    program: r.get(2)?,
                    direction: parse(r, 3)?,
                    remote: r.get(4)?,
                    port: r.get(5)?,
                    protocol: r.get(6)?,
                    allowed: r.get(7)?,
                    why: parse(r, 8)?,
                },
                r.get(9)?,
            ))
        })?
        .collect()
    }

    /// (program, minute, allowed, count) since a time, for the strips.
    pub fn minutes_since(&self, since: Millis) -> Result<Vec<(i64, Millis, bool, u32)>> {
        let mut q = self
            .db
            .prepare("SELECT program, minute, allowed, sum(count) FROM history WHERE minute >= ?1 GROUP BY 1, 2, 3")?;
        q.query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
    }

    /// (step, program, allowed, count) since a time. Steps count from there.
    pub fn counts_since(&self, since: Millis, step: Millis, program: Option<i64>) -> Result<Vec<(i64, i64, bool, u32)>> {
        let mut q = self.db.prepare_cached(
            "SELECT (minute - ?1) / ?2, program, allowed, sum(count) FROM history
             WHERE minute >= ?1 AND (?3 IS NULL OR program = ?3) GROUP BY 1, 2, 3",
        )?;
        q.query_map(params![since, step, program], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
    }

    /// The addresses with the most connections and attempts since a time.
    pub fn top_addresses(&self, since: Millis, program: Option<i64>, limit: u32) -> Result<Vec<AddressCount>> {
        let mut q = self.db.prepare_cached(
            "SELECT remote, sum(count * allowed), sum(count * (1 - allowed)) FROM history
             WHERE minute >= ?1 AND (?2 IS NULL OR program = ?2) GROUP BY remote ORDER BY sum(count) DESC, remote LIMIT ?3",
        )?;
        q.query_map(params![since, program, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
    }

    // ---- names of addresses --------------------------------------------

    pub fn names(&self) -> Result<Vec<(String, String)>> {
        self.db.prepare("SELECT remote, name FROM names")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn save_names(&mut self, names: impl IntoIterator<Item = (String, String)>) -> Result<()> {
        let t = self.db.transaction()?;
        for (remote, name) in names {
            t.execute("INSERT OR REPLACE INTO names VALUES (?1, ?2)", [remote, name])?;
        }
        t.commit()
    }

    pub fn delete_names(&self) -> Result<()> {
        self.db.execute("DELETE FROM names", []).map(drop)
    }

    /// (hour, program, sent, received) since a time. Versions before 0.2 wrote
    /// whole days, which stand at their midnight.
    pub fn usage_since(&self, time: Millis) -> Result<Vec<(Millis, i64, u64, u64)>> {
        let mut q = self.db.prepare("SELECT day, program, sent, received FROM usage WHERE day >= ?1 ORDER BY day")?;
        q.query_map([time], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
    }

    /// Data use is kept apart from the history: monthly limits need it longer.
    pub fn delete_usage_before(&self, time: Millis) -> Result<usize> {
        self.db.execute("DELETE FROM usage WHERE day < ?1", [time])
    }

    pub fn delete_history_before(&self, time: Millis) -> Result<usize> {
        let rows = self.db.execute("DELETE FROM history WHERE minute < ?1", [time])?;
        self.db.execute(UNUSED_NAMES, [])?;
        Ok(rows)
    }

    // ---- alerts --------------------------------------------------------

    pub fn add_alert(&self, a: &Alert) -> Result<i64> {
        self.db.execute(
            "INSERT INTO alerts (at, program, before, after, asked_again) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![a.at, a.program, json(&a.before), json(&a.after), a.asked_again],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn alerts(&self, limit: u32) -> Result<Vec<Alert>> {
        let mut q = self
            .db
            .prepare("SELECT id, at, program, before, after, asked_again FROM alerts ORDER BY id DESC LIMIT ?1")?;
        q.query_map([limit], |r| {
            Ok(Alert {
                id: r.get(0)?,
                at: r.get(1)?,
                program: r.get(2)?,
                before: parse(r, 3)?,
                after: parse(r, 4)?,
                asked_again: r.get(5)?,
            })
        })?
        .collect()
    }
}

#[cfg(test)]
mod tests;
