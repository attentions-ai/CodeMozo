//! Keeps the map in one SQLite file. It holds names and places, never source code.

use crate::map::Map;
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::path::Path;

/// Goes up whenever the tables change. An older file must be made again.
pub const VERSION: i64 = 1;

const TABLES: &str = "
CREATE TABLE repository (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE file (
    id INTEGER PRIMARY KEY,
    repository INTEGER NOT NULL REFERENCES repository,
    path TEXT NOT NULL,
    is_test INTEGER NOT NULL,
    has_errors INTEGER NOT NULL,
    UNIQUE (repository, path)
);
CREATE TABLE symbol (
    id INTEGER PRIMARY KEY,
    file INTEGER NOT NULL REFERENCES file,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    parent INTEGER REFERENCES symbol
);
CREATE TABLE link (
    id INTEGER PRIMARY KEY,
    from_symbol INTEGER NOT NULL REFERENCES symbol,
    to_symbol INTEGER NOT NULL REFERENCES symbol,
    kind TEXT NOT NULL,
    line INTEGER NOT NULL,
    sureness TEXT NOT NULL CHECK (sureness IN ('certain', 'likely'))
);
CREATE TABLE proof (
    link INTEGER NOT NULL REFERENCES link,
    step INTEGER NOT NULL,
    file INTEGER NOT NULL REFERENCES file,
    line INTEGER NOT NULL,
    reason TEXT NOT NULL,
    PRIMARY KEY (link, step)
) WITHOUT ROWID;
CREATE TABLE unresolved (
    id INTEGER PRIMARY KEY,
    from_symbol INTEGER NOT NULL REFERENCES symbol,
    line INTEGER NOT NULL,
    name TEXT NOT NULL,
    reason TEXT NOT NULL
);
";

const INDEXES: &str = "
CREATE INDEX symbol_file ON symbol (file);
CREATE INDEX symbol_name ON symbol (name);
CREATE INDEX symbol_parent ON symbol (parent);
CREATE INDEX link_from ON link (from_symbol);
CREATE INDEX link_to ON link (to_symbol);
CREATE INDEX unresolved_name ON unresolved (name);
CREATE INDEX unresolved_from ON unresolved (from_symbol);
";

/// Writes the whole map. An old file is replaced only when the new one is complete.
pub fn save(map: &Map, path: &Path) -> Result<()> {
    let mut name = path.file_name().context("the map needs a file name")?.to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    if new.exists() {
        std::fs::remove_file(&new)?;
    }
    let mut db = Connection::open(&new).with_context(|| format!("cannot write {}", new.display()))?;
    db.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
    let tx = db.transaction()?;
    tx.execute_batch(TABLES)?;
    {
        let mut add = tx.prepare("INSERT INTO repository VALUES (?, ?)")?;
        for (id, name) in map.repos.iter().enumerate() {
            add.execute(params![id as i64, name])?;
        }
        let mut add = tx.prepare("INSERT INTO file VALUES (?, ?, ?, ?, ?)")?;
        for (id, f) in map.files.iter().enumerate() {
            add.execute(params![id as i64, f.repo as i64, f.path, f.is_test, f.has_errors])?;
        }
        let mut add = tx.prepare("INSERT INTO symbol VALUES (?, ?, ?, ?, ?, ?, ?)")?;
        for (id, s) in map.symbols.iter().enumerate() {
            let parent = s.parent.map(|p| p as i64);
            add.execute(params![id as i64, s.file as i64, s.qual, s.kind.as_str(), s.line, s.end, parent])?;
        }
        let mut add = tx.prepare("INSERT INTO link VALUES (?, ?, ?, ?, ?, ?)")?;
        let mut step = tx.prepare("INSERT INTO proof VALUES (?, ?, ?, ?, ?)")?;
        for (id, l) in map.links.iter().enumerate() {
            let sureness = if l.likely { "likely" } else { "certain" };
            add.execute(params![id as i64, l.from as i64, l.to as i64, l.kind.as_str(), l.line, sureness])?;
            for (i, s) in l.proof.iter().enumerate() {
                step.execute(params![id as i64, i as i64, s.file as i64, s.line, s.what])?;
            }
        }
        let mut add = tx.prepare("INSERT INTO unresolved VALUES (?, ?, ?, ?, ?)")?;
        for (id, u) in map.unresolved.iter().enumerate() {
            add.execute(params![id as i64, u.from as i64, u.line, u.name, u.why])?;
        }
    }
    tx.execute_batch(INDEXES)?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    db.close().map_err(|(_, e)| e)?;
    std::fs::rename(&new, path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}
