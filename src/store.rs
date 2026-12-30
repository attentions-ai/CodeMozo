//! Keeps the map in one SQLite file. It holds names and places, never source code.

use crate::map::Map;
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

/// Goes up whenever the tables change. An older file must be made again.
pub const VERSION: i64 = 8;

/// The name of the map when nobody gives another
pub const FILE: &str = "codemozo.db";

/// `codemozo.db` in this folder, or in the nearest folder above it
pub fn nearest(folder: &Path) -> Option<PathBuf> {
    folder.ancestors().map(|f| f.join(FILE)).find(|p| p.is_file())
}

/// How long ago a file was written, such as `3 hours`
pub fn age(path: &Path) -> String {
    let seconds = path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    let many = |n: u64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match seconds.map_or(0, |s| s.as_secs()) {
        s if s < 60 => "less than a minute".into(),
        s if s < 60 * 60 => many(s / 60, "minute"),
        s if s < 24 * 60 * 60 => many(s / (60 * 60), "hour"),
        s => many(s / (24 * 60 * 60), "day"),
    }
}

/// The row of `made` that keeps whether answers hide passwords
const HIDE: &str = "hide_passwords";

const TABLES: &str = "
CREATE TABLE repository (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE file (
    id INTEGER PRIMARY KEY,
    repository INTEGER NOT NULL REFERENCES repository,
    path TEXT NOT NULL,
    is_test INTEGER NOT NULL,
    has_errors INTEGER NOT NULL,
    kind TEXT NOT NULL,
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
CREATE TABLE unresolved_target (
    unresolved INTEGER NOT NULL REFERENCES unresolved,
    symbol INTEGER NOT NULL REFERENCES symbol
);
CREATE TABLE question (id INTEGER PRIMARY KEY, repository INTEGER NOT NULL REFERENCES repository, name TEXT NOT NULL);
CREATE TABLE question_use (
    question INTEGER NOT NULL REFERENCES question,
    from_symbol INTEGER NOT NULL REFERENCES symbol,
    line INTEGER NOT NULL,
    call TEXT NOT NULL
);
CREATE TABLE question_choice (question INTEGER NOT NULL REFERENCES question, answer TEXT NOT NULL);
CREATE TABLE alias (symbol INTEGER NOT NULL REFERENCES symbol, name TEXT NOT NULL);
-- Test code inside a file that is no file of tests, as a Rust module under #[cfg(test)]
CREATE TABLE test_symbol (symbol INTEGER PRIMARY KEY REFERENCES symbol);
-- Text that `search` reads: the first line of a comment, and the route that a function serves
CREATE TABLE note (symbol INTEGER NOT NULL REFERENCES symbol, kind TEXT NOT NULL, text TEXT NOT NULL);
-- What each service of a Docker Compose file is, and which one uses which. The value of a setting is never kept.
CREATE TABLE service (
    symbol INTEGER PRIMARY KEY REFERENCES symbol,
    image TEXT NOT NULL,
    base TEXT NOT NULL,
    home_repository INTEGER REFERENCES repository,
    home_path TEXT,
    recipe TEXT,
    runs_once INTEGER NOT NULL,
    port TEXT,
    is_part INTEGER NOT NULL
);
CREATE TABLE service_use (
    from_symbol INTEGER NOT NULL REFERENCES symbol,
    to_symbol INTEGER NOT NULL REFERENCES symbol,
    file INTEGER NOT NULL REFERENCES file,
    line INTEGER NOT NULL,
    setting TEXT,
    read_file INTEGER REFERENCES file,
    read_line INTEGER
);
CREATE TABLE made (name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE root (repository INTEGER PRIMARY KEY REFERENCES repository, path TEXT NOT NULL);
CREATE TABLE source (
    repository INTEGER NOT NULL REFERENCES repository,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    hash TEXT,
    PRIMARY KEY (repository, path)
) WITHOUT ROWID;
";

const INDEXES: &str = "
CREATE INDEX symbol_file ON symbol (file);
CREATE INDEX symbol_name ON symbol (name);
CREATE INDEX symbol_parent ON symbol (parent);
CREATE INDEX link_from ON link (from_symbol);
CREATE INDEX link_to ON link (to_symbol);
CREATE INDEX unresolved_name ON unresolved (name);
CREATE INDEX unresolved_from ON unresolved (from_symbol);
CREATE INDEX unresolved_target_symbol ON unresolved_target (symbol);
CREATE INDEX alias_name ON alias (name COLLATE NOCASE);
";

/// One writer of a map at a time. It holds a lock on a file next to the map, as `codemozo.db.lock`.
/// The system frees the lock when the program ends, however it ends, so no old lock is ever in the way.
pub struct Writing(#[allow(dead_code)] Option<std::fs::File>);

/// Waits until no other program writes this map, and then holds the lock until it is dropped.
/// Where the lock cannot be had at all, as on a disk that has no locks, the writer goes on without one.
pub fn writing(map: &Path) -> Writing {
    let Some(name) = map.file_name() else { return Writing(None) };
    let mut name = name.to_os_string();
    name.push(".lock");
    let Ok(file) = std::fs::File::options().create(true).write(true).truncate(false).open(map.with_file_name(name))
    else {
        return Writing(None);
    };
    match file.try_lock() {
        Ok(()) => Writing(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => {
            eprintln!("Another codemozo is writing {}. Waiting for it to end.", map.display());
            match file.lock() {
                Ok(()) => Writing(Some(file)),
                Err(_) => Writing(None),
            }
        }
        Err(std::fs::TryLockError::Error(_)) => Writing(None),
    }
}

/// Writes the whole map. An old file is replaced only when the new one is complete.
pub fn save(map: &Map, path: &Path) -> Result<()> {
    // The new file is named after this program, so that two writers never share one.
    let mut name = path.file_name().context("the map needs a file name")?.to_os_string();
    name.push(format!(".new.{}", std::process::id()));
    let new = path.with_file_name(name);
    let written = write(map, &new)
        .and_then(|()| std::fs::rename(&new, path).with_context(|| format!("cannot write {}", path.display())));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// Fails when a row names a row of another table that is not there.
fn references_hold(db: &Connection) -> Result<()> {
    let mut check = db.prepare("PRAGMA foreign_key_check")?;
    let mut broken = check.query([])?;
    if let Some(row) = broken.next()? {
        let table: String = row.get(0)?;
        let to: String = row.get(2)?;
        anyhow::bail!("the map is not whole: a row of `{table}` names a row of `{to}` that is not there");
    }
    Ok(())
}

fn write(map: &Map, new: &Path) -> Result<()> {
    if new.exists() {
        std::fs::remove_file(new)?;
    }
    let mut db = Connection::open(new).with_context(|| format!("cannot write {}", new.display()))?;
    // A Go method's class may be written after the method, so the references cannot be checked
    // row by row. SQLite can put the check off to the end, but then each new row reads its whole
    // table again for as long as one reference is open, and a large map takes hours. So the
    // check is off while the rows are written, and `references_hold` checks them all at the end.
    db.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA foreign_keys = OFF;")?;
    let tx = db.transaction()?;
    tx.execute_batch(TABLES)?;
    {
        let mut add = tx.prepare("INSERT INTO repository VALUES (?, ?)")?;
        for (id, name) in map.repos.iter().enumerate() {
            add.execute(params![id as i64, name])?;
        }
        // The files are numbered from 0 with no gap. A Rust module written inside a file is no
        // file, and the map gives its symbols and links to the file.
        let mut file_number = vec![0i64; map.files.len()];
        let mut add = tx.prepare("INSERT INTO file VALUES (?, ?, ?, ?, ?, ?)")?;
        for (next, (id, f)) in map.files.iter().enumerate().filter(|(_, f)| !f.part).enumerate() {
            file_number[id] = next as i64;
            add.execute(params![next as i64, f.repo as i64, f.path, f.is_test, f.has_errors, f.kind])?;
        }
        let file_number = |f: usize| file_number[f];
        // The symbols are numbered from 0 with no gap. A Go part of a type has the number of the type.
        let mut number = vec![0i64; map.symbols.len()];
        for (next, (id, _)) in map.symbols.iter().enumerate().filter(|(_, s)| s.part_of.is_none()).enumerate() {
            number[id] = next as i64;
        }
        for (id, s) in map.symbols.iter().enumerate() {
            if let Some(real) = s.part_of {
                number[id] = number[real];
            }
        }
        let number = |s: usize| number[s];
        let mut add = tx.prepare("INSERT INTO symbol VALUES (?, ?, ?, ?, ?, ?, ?)")?;
        for (id, s) in map.symbols.iter().enumerate().filter(|(_, s)| s.part_of.is_none()) {
            let parent = s.parent.map(number);
            add.execute(params![number(id), file_number(s.file), s.qual, s.kind.as_str(), s.line, s.end, parent])?;
        }
        let mut add = tx.prepare("INSERT OR IGNORE INTO test_symbol VALUES (?)")?;
        for (id, _) in map.symbols.iter().enumerate().filter(|(_, s)| s.part_of.is_none() && s.test) {
            add.execute(params![number(id)])?;
        }
        let mut add = tx.prepare("INSERT INTO link VALUES (?, ?, ?, ?, ?, ?)")?;
        let mut step = tx.prepare("INSERT INTO proof VALUES (?, ?, ?, ?, ?)")?;
        for (id, l) in map.links.iter().enumerate() {
            let sureness = if l.likely { "likely" } else { "certain" };
            add.execute(params![id as i64, number(l.from), number(l.to), l.kind.as_str(), l.line, sureness])?;
            for (i, s) in l.proof.iter().enumerate() {
                step.execute(params![id as i64, i as i64, file_number(s.file), s.line, s.what])?;
            }
        }
        let mut add = tx.prepare("INSERT INTO unresolved VALUES (?, ?, ?, ?, ?)")?;
        let mut add_maybe = tx.prepare("INSERT INTO unresolved_target VALUES (?, ?)")?;
        for (id, u) in map.unresolved.iter().enumerate() {
            add.execute(params![id as i64, number(u.from), u.line, u.name, u.why])?;
            for symbol in &u.maybe {
                add_maybe.execute(params![id as i64, number(*symbol)])?;
            }
        }
        let mut add = tx.prepare("INSERT INTO alias VALUES (?, ?)")?;
        for (symbol, name) in &map.aliases {
            add.execute(params![number(*symbol), name])?;
        }
        let mut add = tx.prepare("INSERT INTO note VALUES (?, ?, ?)")?;
        for note in &map.notes {
            add.execute(params![number(note.symbol), note.kind, note.text])?;
        }
        let mut add = tx.prepare("INSERT INTO service VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
        for s in &map.services {
            let recipe = s.recipe.as_ref().map(|(repo, path, stage)| format!("{}/{path} {stage}", map.repos[*repo]));
            let (repo, path) = s.home.as_ref().map(|(repo, path)| (*repo as i64, path)).unzip();
            add.execute(params![number(s.symbol), s.image, s.base, repo, path, recipe, s.runs_once, s.port, s.is_part])?;
        }
        let mut add = tx.prepare("INSERT INTO service_use VALUES (?, ?, ?, ?, ?, ?, ?)")?;
        for u in &map.service_uses {
            let (read_file, read_line) = u.read_at.map(|(file, line)| (file_number(file), line)).unzip();
            add.execute(params![number(u.from), number(u.to), file_number(u.place.0), u.place.1, u.setting, read_file, read_line])?;
        }
        // When the map was made, from what, and how each file was then
        let mut add = tx.prepare("INSERT INTO made VALUES (?, ?)")?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        add.execute(params!["at", now.to_string()])?;
        add.execute(params!["by", env!("CARGO_PKG_VERSION")])?;
        if let Some(asked) = &map.asked {
            let folders: Vec<String> = asked.folders.iter().map(|f| f.to_string_lossy().into_owned()).collect();
            add.execute(params!["folders", serde_json::to_string(&folders)?])?;
            add.execute(params!["only", asked.only])?;
            add.execute(params!["answers", asked.answers.to_string_lossy()])?;
            add.execute(params!["answers_hash", asked.answers_hash])?;
            add.execute(params![HIDE, if asked.hide_passwords { "1" } else { "0" }])?;
        }
        let mut add = tx.prepare("INSERT INTO root VALUES (?, ?)")?;
        for (repo, root) in map.roots.iter().enumerate() {
            add.execute(params![repo as i64, root.to_string_lossy()])?;
        }
        let mut add = tx.prepare("INSERT OR REPLACE INTO source VALUES (?, ?, ?, ?, ?)")?;
        for s in &map.sources {
            add.execute(params![s.repo as i64, s.path, s.size as i64, s.modified, s.hash])?;
        }
        let mut add = tx.prepare("INSERT INTO question VALUES (?, ?, ?)")?;
        let mut add_use = tx.prepare("INSERT INTO question_use VALUES (?, ?, ?, ?)")?;
        let mut add_choice = tx.prepare("INSERT INTO question_choice VALUES (?, ?)")?;
        for (id, q) in map.questions.iter().enumerate() {
            add.execute(params![id as i64, q.repo as i64, q.name])?;
            for u in &q.uses {
                add_use.execute(params![id as i64, number(u.from), u.line, u.call])?;
            }
            for c in &q.choices {
                add_choice.execute(params![id as i64, c])?;
            }
        }
    }
    tx.execute_batch(INDEXES)?;
    references_hold(&tx)?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    db.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// One link as it is written in JSON
#[derive(Debug, serde::Serialize)]
pub struct SavedLink {
    /// `repository/path/file.py`
    pub from: String,
    pub line: u32,
    /// The symbol that the line is in. Empty for code at the top of the file.
    pub from_name: String,
    pub kind: String,
    pub to: String,
    /// Empty for a whole module
    pub name: String,
    /// The line where `name` is defined
    pub to_line: u32,
    pub sureness: String,
}

/// Fails when a file is there that CodeMozo did not make. A wrong name must never cost somebody a file.
/// What is no file, as `/dev/stdout`, holds nothing that could be lost.
pub fn may_replace(path: &Path, made_by_codemozo: impl Fn(&Path) -> bool) -> Result<()> {
    if path.is_file() && !made_by_codemozo(path) {
        anyhow::bail!("{} is there and CodeMozo did not make it, so it is left as it is. Give another name, or move the file away", path.display());
    }
    Ok(())
}

/// Whether a file is a map that CodeMozo made, of this version or an older one
pub fn is_map(path: &Path) -> bool {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    let Ok(db) = Connection::open_with_flags(path, flags) else { return false };
    let tables = "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('repository', 'file', 'symbol', 'link')";
    db.query_row(tables, [], |r| r.get::<_, i64>(0)).is_ok_and(|n| n == 4)
}

pub fn open(path: &Path) -> Result<Connection> {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    let db = Connection::open_with_flags(path, flags)
        .with_context(|| format!("cannot open the map {}. Make it with `codemozo index`", path.display()))?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != VERSION {
        anyhow::bail!("{} was made by another version of CodeMozo. Run `codemozo index` again", path.display());
    }
    Ok(db)
}

pub fn links(db: &Connection, kinds: &[String]) -> Result<Vec<SavedLink>> {
    let mut query = db.prepare(
        "SELECT fr.name || '/' || ff.path, l.line, fs.name, l.kind, tr.name || '/' || tf.path, ts.name, l.sureness, ts.line
         FROM link l
         JOIN symbol fs ON fs.id = l.from_symbol JOIN file ff ON ff.id = fs.file JOIN repository fr ON fr.id = ff.repository
         JOIN symbol ts ON ts.id = l.to_symbol JOIN file tf ON tf.id = ts.file JOIN repository tr ON tr.id = tf.repository
         ORDER BY l.id",
    )?;
    let rows = query.query_map([], |r| {
        Ok(SavedLink {
            from: r.get(0)?,
            line: r.get(1)?,
            from_name: r.get(2)?,
            kind: r.get(3)?,
            to: r.get(4)?,
            name: r.get(5)?,
            sureness: r.get(6)?,
            to_line: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        let row = row?;
        if kinds.is_empty() || kinds.contains(&row.kind) {
            out.push(row);
        }
    }
    Ok(out)
}

/// An address that is not in the code, as it is written in JSON
#[derive(Debug, serde::Serialize)]
pub struct SavedQuestion {
    /// The repository that uses the setting
    pub repository: String,
    pub name: String,
    pub uses: Vec<SavedUse>,
    /// Likely answers, the best one first
    pub choices: Vec<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct SavedUse {
    pub file: String,
    pub line: u32,
    pub call: String,
}

pub fn questions(db: &Connection) -> Result<Vec<SavedQuestion>> {
    let mut all = db.prepare("SELECT q.id, r.name, q.name FROM question q JOIN repository r ON r.id = q.repository ORDER BY q.id")?;
    let mut uses = db.prepare(
        "SELECT r.name || '/' || f.path, u.line, u.call FROM question_use u
         JOIN symbol s ON s.id = u.from_symbol JOIN file f ON f.id = s.file JOIN repository r ON r.id = f.repository
         WHERE u.question = ? ORDER BY u.rowid",
    )?;
    let mut choices = db.prepare("SELECT answer FROM question_choice WHERE question = ? ORDER BY rowid")?;
    let rows = all.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, repository, name) = row?;
        let uses = uses
            .query_map([id], |r| Ok(SavedUse { file: r.get(0)?, line: r.get(1)?, call: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let choices = choices.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        out.push(SavedQuestion { repository, name, uses, choices });
    }
    Ok(out)
}

/// What `index` was asked to read when it made this map
pub fn asked(db: &Connection) -> Result<Option<crate::map::Asked>> {
    let mut find = db.prepare("SELECT value FROM made WHERE name = ?")?;
    let mut value = |name: &str| -> Result<Option<String>> {
        let mut rows = find.query_map([name], |r| r.get(0))?;
        Ok(rows.next().transpose()?)
    };
    let Some(folders) = value("folders")? else { return Ok(None) };
    let folders: Vec<String> = serde_json::from_str(&folders)?;
    Ok(Some(crate::map::Asked {
        folders: folders.into_iter().map(PathBuf::from).collect(),
        only: value("only")?.unwrap_or_default(),
        answers: value("answers")?.map(PathBuf::from).unwrap_or_default(),
        answers_hash: value("answers_hash")?.unwrap_or_default(),
        hide_passwords: value(HIDE)?.as_deref() == Some("1"),
    }))
}

/// Whether the user asked that answers hide what looks like a password. A map that does not say hides nothing.
pub fn hides_passwords(db: &Connection) -> bool {
    choice(db) == Some(true)
}

fn choice(db: &Connection) -> Option<bool> {
    db.query_row("SELECT value FROM made WHERE name = ?", [HIDE], |r| r.get::<_, String>(0)).ok().map(|v| v == "1")
}

/// As [`hides_passwords`], for a map that is about to be made again. A map of another version
/// cannot answer questions, but what the user chose in it still counts.
/// None when there is no map, or it does not say.
pub fn chosen(map: &Path) -> Option<bool> {
    choice(&Connection::open_with_flags(map, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?)
}

/// When the map was made, in seconds since 1970
pub fn made_at(db: &Connection) -> Option<u64> {
    db.query_row("SELECT value FROM made WHERE name = 'at'", [], |r| r.get::<_, String>(0)).ok()?.parse().ok()
}

/// How long the run of `index` that made this map took. Nothing for a map of an older version.
pub fn took(db: &Connection) -> Option<std::time::Duration> {
    let ms: u64 = db.query_row("SELECT value FROM made WHERE name = 'took_ms'", [], |r| r.get::<_, String>(0)).ok()?.parse().ok()?;
    Some(std::time::Duration::from_millis(ms))
}

/// Writes into a map how long its run took
pub fn set_took(map: &Path, took: std::time::Duration) -> Result<()> {
    let db = Connection::open_with_flags(map, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // At least 1, so that a run that took no time at all still says that it was timed.
    let ms = (took.as_millis() as u64).max(1);
    db.execute("INSERT OR REPLACE INTO made VALUES ('took_ms', ?)", params![ms.to_string()])?;
    Ok(())
}

pub fn repositories(db: &Connection) -> Result<Vec<String>> {
    let mut query = db.prepare("SELECT name FROM repository ORDER BY id")?;
    let names = query.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// How much the map holds
#[derive(Debug, serde::Serialize)]
pub struct Counts {
    pub repositories: usize,
    pub files: usize,
    /// Files with syntax that could not be read in full
    pub unreadable: usize,
    pub symbols: usize,
    pub links: usize,
    /// Links from one repository to another
    pub between: usize,
    pub unresolved: usize,
}

pub fn counts(db: &Connection) -> Result<Counts> {
    let count = |sql: &str| -> Result<usize> { Ok(db.query_row(sql, [], |r| r.get::<_, i64>(0))? as usize) };
    Ok(Counts {
        repositories: count("SELECT count(*) FROM repository")?,
        files: count("SELECT count(*) FROM file")?,
        unreadable: count("SELECT count(*) FROM file WHERE has_errors")?,
        symbols: count("SELECT count(*) FROM symbol")?,
        links: count("SELECT count(*) FROM link")?,
        between: count(
            "SELECT count(*) FROM link l
             JOIN symbol fs ON fs.id = l.from_symbol JOIN file ff ON ff.id = fs.file
             JOIN symbol ts ON ts.id = l.to_symbol JOIN file tf ON tf.id = ts.file
             WHERE ff.repository != tf.repository",
        )?,
        unresolved: count("SELECT count(*) FROM unresolved")?,
    })
}

/// Whether the map holds a file whose path ends with `repository/path/file.py`
pub fn has_file(db: &Connection, path: &str) -> Result<bool> {
    let found = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM file f JOIN repository r ON r.id = f.repository
         WHERE ?1 = r.name || '/' || f.path OR substr(?1, -length(r.name || '/' || f.path) - 1) = '/' || r.name || '/' || f.path)",
        [path],
        |r| r.get(0),
    )?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{MapFile, MapSymbol};
    use crate::names::Kind;
    use std::time::{Duration, Instant};

    fn place(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("codemozo-store-{name}-{}.db", std::process::id()))
    }

    /// A map of one file with `count` functions. With `late`, the first is a method of a class
    /// that is written last, as a Go method is when its type is in a later file.
    fn many(count: usize, late: bool) -> Map {
        let symbol = |i: usize, kind: Kind, parent: Option<usize>| MapSymbol {
            file: 0,
            qual: format!("name_{i}"),
            kind,
            line: i as u32 + 1,
            end: i as u32 + 1,
            parent,
            part_of: None,
            test: false,
        };
        let mut symbols: Vec<MapSymbol> = (0..count).map(|i| symbol(i, Kind::Function, None)).collect();
        symbols.push(symbol(count, Kind::Class, None));
        if late {
            symbols[0].parent = Some(count);
        }
        Map {
            services: Vec::new(),
            service_uses: Vec::new(),
            repos: vec!["harbor".to_string()],
            files: vec![MapFile { repo: 0, path: "berths.go".to_string(), is_test: false, has_errors: false, part: false, kind: "Go" }],
            symbols,
            links: Vec::new(),
            unresolved: Vec::new(),
            questions: Vec::new(),
            aliases: Vec::new(),
            notes: Vec::new(),
            roots: Vec::new(),
            sources: Vec::new(),
            asked: None,
        }
    }

    fn time_to_save(map: &Map, name: &str) -> Duration {
        let path = place(name);
        let start = Instant::now();
        save(map, &path).unwrap();
        let took = start.elapsed();
        let _ = std::fs::remove_file(&path);
        took
    }

    #[test]
    fn a_parent_that_is_written_after_its_child_does_not_slow_the_writing() {
        let count = 30_000;
        let plain = time_to_save(&many(count, false), "plain");
        let late = time_to_save(&many(count, true), "late");
        assert!(
            late < plain * 5 + Duration::from_millis(500),
            "writing {count} symbols took {plain:?}, and {late:?} when one parent is written last"
        );
    }

    #[test]
    fn a_parent_that_is_written_after_its_child_is_kept() {
        let path = place("kept");
        save(&many(10, true), &path).unwrap();
        let db = open(&path).unwrap();
        let parent: String = db
            .query_row("SELECT p.name FROM symbol s JOIN symbol p ON p.id = s.parent WHERE s.name = 'name_0'", [], |r| r.get(0))
            .unwrap();
        drop(db);
        let _ = std::fs::remove_file(&path);
        assert_eq!(parent, "name_10");
    }

    #[test]
    fn a_row_that_names_a_missing_row_is_found() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        db.execute_batch(TABLES).unwrap();
        db.execute_batch("INSERT INTO repository VALUES (0, 'harbor'); INSERT INTO file VALUES (0, 0, 'berths.go', 0, 0, 'Go');").unwrap();
        db.execute_batch("INSERT INTO symbol VALUES (0, 0, 'Berth', 'class', 1, 9, NULL)").unwrap();
        assert!(references_hold(&db).is_ok());
        db.execute_batch("INSERT INTO symbol VALUES (1, 0, 'Berth.book', 'method', 2, 4, 7)").unwrap();
        let error = references_hold(&db).unwrap_err().to_string();
        assert!(error.contains("`symbol`"), "{error}");
    }
}
