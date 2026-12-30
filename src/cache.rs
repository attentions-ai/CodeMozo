//! Keeps what was read from each file, so that a file that did not change is not read again.
//!
//! The facts of a file are kept under a key made from everything that decides them: the text of
//! the file, its path, its language, and what the reader gets from other files. When any of these
//! changes the key changes, so an old entry is never used for new text. The linker still links
//! everything again, from the facts.
//!
//! The file lies next to the map, as `codemozo.db.facts`. Unlike the map it holds text of the
//! code, as the strings that a file writes, so it stays on the computer that made it.

use crate::store;
use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Goes up whenever the facts or the way they are kept change. An older file starts empty.
const VERSION: i64 = 1;

pub type Key = [u8; 32];

pub struct Cache {
    path: PathBuf,
    db: Mutex<Connection>,
    /// The keys that this run asked for. The other entries are of files that are gone.
    used: Mutex<Vec<Key>>,
    /// What this run read anew
    new: Mutex<Vec<(Key, Vec<u8>)>>,
    kept: AtomicUsize,
}

/// How many files were taken from the cache, and how many were read
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub kept: usize,
    pub read: usize,
}

/// The cache that belongs to a map
pub fn beside(map: &Path) -> PathBuf {
    let mut name = map.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".facts");
    map.with_file_name(name)
}

/// Whether the file at `path` may be replaced or deleted: there is none, it is empty, or CodeMozo made
/// it. Any other file has the name by chance and belongs to somebody else. `map` is the map beside it.
pub fn is_ours(path: &Path, map: &Path) -> bool {
    if !path.is_file() {
        return !path.exists();
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        return true;
    }
    let tables = || -> rusqlite::Result<Vec<String>> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let all = "SELECT m.name || '.' || group_concat(c.name) FROM sqlite_master m, pragma_table_info(m.name) c WHERE m.type = 'table' GROUP BY m.name";
        db.prepare(all)?.query_map([], |r| r.get(0))?.collect()
    };
    match tables() {
        Ok(tables) => tables == ["facts.key,data"],
        // A damaged file says nothing about itself. It is ours when it is a database beside a map of ours.
        Err(_) => starts_as_database(path) && store::is_map(map),
    }
}

fn starts_as_database(path: &Path) -> bool {
    let mut start = [0; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && &start == b"SQLite format 3\0"
}

/// One key from many parts. Each part is marked with its length, so that two lists of parts
/// never give the same key by chance of where one part ends.
pub fn key(parts: &[&[u8]]) -> Key {
    let mut hasher = blake3::Hasher::new();
    // Another build of CodeMozo can read the same text in another way, so it shares nothing.
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(env!("CODEMOZO_BUILD").as_bytes());
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

/// The hash of a text, as hexadecimal
pub fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

impl Cache {
    /// Opens the cache, or starts an empty one when there is none or it is of another version. The
    /// caller asks [`is_ours`] first, because a file that is no cache is replaced.
    pub fn open(path: &Path) -> Result<Cache> {
        let fresh = |path: &Path| -> Result<Connection> {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            let db = Connection::open(path).with_context(|| format!("cannot write {}", path.display()))?;
            db.execute_batch("CREATE TABLE facts (key BLOB PRIMARY KEY, data BLOB NOT NULL) WITHOUT ROWID;")?;
            db.pragma_update(None, "user_version", VERSION)?;
            Ok(db)
        };
        let usable = |path: &Path| -> Option<Connection> {
            let db = Connection::open(path).ok()?;
            let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).ok()?;
            db.query_row("SELECT count(*) FROM facts", [], |r| r.get::<_, i64>(0)).ok()?;
            (version == VERSION).then_some(db)
        };
        let db = match path.exists().then(|| usable(path)).flatten() {
            Some(db) => db,
            None => fresh(path)?,
        };
        db.execute_batch("PRAGMA synchronous = OFF;")?;
        Ok(Cache { path: path.to_path_buf(), db: Mutex::new(db), used: Mutex::default(), new: Mutex::default(), kept: AtomicUsize::new(0) })
    }

    /// What was kept under a key. An entry that cannot be read is as good as none.
    pub fn get<T: DeserializeOwned>(&self, key: &Key) -> Option<T> {
        self.used.lock().ok()?.push(*key);
        let data: Vec<u8> = {
            let db = self.db.lock().ok()?;
            let mut find = db.prepare_cached("SELECT data FROM facts WHERE key = ?").ok()?;
            find.query_row([&key[..]], |r| r.get(0)).optional().ok()??
        };
        let value = postcard::from_bytes(&data).ok()?;
        self.kept.fetch_add(1, Ordering::Relaxed);
        Some(value)
    }

    /// Keeps a value under a key, to be written when the run ends.
    pub fn put<T: Serialize>(&self, key: &Key, value: &T) {
        if let (Ok(data), Ok(mut new)) = (postcard::to_allocvec(value), self.new.lock()) {
            new.push((*key, data));
        }
    }

    /// Writes what was read anew, and drops what no file has any more.
    pub fn finish(self) -> Result<Counts> {
        let (used, new) = (self.used.into_inner().unwrap_or_default(), self.new.into_inner().unwrap_or_default());
        let counts = Counts { kept: self.kept.into_inner(), read: new.len() };
        let mut db = self.db.into_inner().map_err(|_| anyhow::anyhow!("the cache stopped early"))?;
        let write = |db: &mut Connection| -> Result<()> {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TEMP TABLE used (key BLOB PRIMARY KEY) WITHOUT ROWID;")?;
            {
                let mut add = tx.prepare("INSERT OR IGNORE INTO used VALUES (?)")?;
                for key in &used {
                    add.execute([&key[..]])?;
                }
                let mut add = tx.prepare("INSERT OR REPLACE INTO facts VALUES (?, ?)")?;
                for (key, data) in &new {
                    add.execute(params![&key[..], data])?;
                }
            }
            tx.execute("DELETE FROM facts WHERE key NOT IN (SELECT key FROM used)", [])?;
            tx.commit()?;
            Ok(())
        };
        write(&mut db).with_context(|| format!("cannot write {}", self.path.display()))?;
        Ok(counts)
    }
}
