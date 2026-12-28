//! Says whether the code changed since the map was made, without reading the code again.
//!
//! The map keeps where each repository is, and the size and time of every file it can depend on.
//! The check walks the same folders and compares. A file of code whose size or time differs is
//! read once and its hash compared, so that a file that was only touched does not count.

use crate::{secrets, world};
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The most files whose text is read to see whether it really changed. Beyond that a file with
/// another size or time counts as changed.
const MOST_READ: usize = 200;

/// The most files that are named. The counts are always of all files.
const MOST_NAMED: usize = 8;

/// What changed in one repository since the map was made
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Changes {
    pub repository: String,
    pub changed: usize,
    pub new: usize,
    pub deleted: usize,
}

/// How the code is now, next to how it was when the map was made
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Fresh {
    /// When the map was made, in seconds since 1970. Nothing for a map that does not say.
    pub made_at: Option<u64>,
    /// Whether the map says where its code is, and that place is still there. When not, nothing
    /// can be said about changes.
    pub known: bool,
    /// Whether anything that the map depends on changed
    pub stale: bool,
    /// The repositories with changes, by name
    pub repositories: Vec<Changes>,
    /// Repositories that are in the folders now and were not read
    pub new_repositories: Vec<String>,
    /// Repositories that were read and are gone
    pub gone_repositories: Vec<String>,
    /// The file of answers changed, so links that depend on an answer may have changed
    pub answers_changed: bool,
    /// Some of the files, as `repository/path`
    pub files: Vec<String>,
}

/// One file that is not as it was: its repository and its path there
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Changed {
    pub repository: String,
    pub path: String,
    pub how: How,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    Changed,
    New,
    Deleted,
}

fn many(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl Fresh {
    pub fn counts(&self) -> (usize, usize, usize) {
        self.repositories.iter().fold((0, 0, 0), |(c, n, d), r| (c + r.changed, n + r.new, d + r.deleted))
    }

    /// What changed, in one sentence, for an answer that comes from the old map. Nothing when
    /// the map is as new as the code, or when it cannot be known. `again` is how to make the map
    /// again, as "Run `codemozo index` again".
    pub fn warning(&self, again: &str) -> Option<String> {
        if !self.stale {
            return None;
        }
        let (changed, new, deleted) = self.counts();
        let mut parts = Vec::new();
        if changed > 0 {
            parts.push(format!("{} changed", many(changed, "file")));
        }
        if new > 0 {
            parts.push(many(new, "new file"));
        }
        if deleted > 0 {
            parts.push(many(deleted, "deleted file"));
        }
        let mut said = parts.join(", ");
        if !self.repositories.is_empty() {
            let names: Vec<&str> = self.repositories.iter().take(5).map(|r| r.repository.as_str()).collect();
            let more = self.repositories.len().saturating_sub(names.len());
            said.push_str(&format!(" in {}", names.join(", ")));
            if more > 0 {
                said.push_str(&format!(" and {more} more"));
            }
        }
        let mut all: Vec<String> = Some(said).filter(|s| !s.is_empty()).into_iter().collect();
        if !self.new_repositories.is_empty() {
            let what = if self.new_repositories.len() == 1 { "1 new repository".to_string() } else { format!("{} new repositories", self.new_repositories.len()) };
            all.push(format!("{what} not read: {}", self.new_repositories.join(", ")));
        }
        if !self.gone_repositories.is_empty() {
            all.push(format!("gone: {}", self.gone_repositories.join(", ")));
        }
        if self.answers_changed {
            all.push("the answers changed".to_string());
        }
        Some(format!("The map is older than the code: {}. {again}, or this answer is about the old code.", all.join("; ")))
    }

    /// The same for an answer in JSON: everything here, and the warning as one text
    pub fn json(&self, again: &str) -> serde_json::Value {
        let mut all = serde_json::to_value(self).unwrap_or_default();
        all["warning"] = serde_json::json!(self.warning(again));
        all
    }
}

/// Compares the code with what the map says of it. It reads no file, except a file of code whose
/// size or time changed.
pub fn check(db: &Connection) -> Fresh {
    let (fresh, _) = changes(db).unwrap_or_default();
    fresh
}

/// As [`check`], with every file that is not as it was
pub fn changes(db: &Connection) -> Result<(Fresh, Vec<Changed>)> {
    let mut fresh = Fresh { made_at: crate::store::made_at(db), ..Fresh::default() };
    let roots: Vec<(usize, String, PathBuf)> = db
        .prepare("SELECT r.id, r.name, o.path FROM repository r JOIN root o ON o.repository = r.id ORDER BY r.id")?
        .query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?, PathBuf::from(r.get::<_, String>(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    if roots.is_empty() {
        return Ok((fresh, Vec::new()));
    }
    fresh.known = true;
    // How each file was, by repository
    let mut was: Vec<BTreeMap<String, (u64, i64, Option<String>)>> = vec![BTreeMap::new(); roots.iter().map(|r| r.0 + 1).max().unwrap_or(0)];
    let mut sources = db.prepare("SELECT repository, path, size, modified, hash FROM source")?;
    let rows = sources.query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?, r.get::<_, i64>(2)? as u64, r.get::<_, i64>(3)?, r.get::<_, Option<String>>(4)?)))?;
    for row in rows {
        let (repo, path, size, modified, hash) = row?;
        if let Some(files) = was.get_mut(repo) {
            files.insert(path, (size, modified, hash));
        }
    }
    let found: Vec<(Vec<Changed>, Vec<(String, PathBuf, String)>)> = roots
        .par_iter()
        .map(|(id, name, root)| {
            let was = &was[*id];
            let (mut out, mut unsure) = (Vec::new(), Vec::new());
            let at = |path: &str, how: How| Changed { repository: name.clone(), path: path.to_string(), how };
            if !root.is_dir() {
                return (out, unsure);
            }
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for file in world::walk(root) {
                let inside = world::relative(root, &file);
                if !world::matters(&inside) {
                    continue;
                }
                match (was.get(&inside), world::stamp(&file)) {
                    (None, _) => out.push(at(&inside, How::New)),
                    (Some((size, modified, hash)), Some(now)) if (*size, *modified) != now => match hash {
                        // The same size at another time: the text may be the same.
                        Some(hash) if *size == now.0 => unsure.push((inside.clone(), file.clone(), hash.clone())),
                        _ => out.push(at(&inside, How::Changed)),
                    },
                    _ => {}
                }
                seen.insert(inside);
            }
            out.extend(was.keys().filter(|path| !seen.contains(*path)).map(|path| at(path, How::Deleted)));
            (out, unsure)
        })
        .collect();
    let mut all: Vec<Changed> = Vec::new();
    let mut unsure: Vec<(String, String, PathBuf, String)> = Vec::new();
    for ((_, name, _), (changed, maybe)) in roots.iter().zip(found) {
        all.extend(changed);
        unsure.extend(maybe.into_iter().map(|(inside, file, hash)| (name.clone(), inside, file, hash)));
    }
    let read = unsure.len() <= MOST_READ;
    let same = |file: &Path, hash: &str| read && std::fs::read(file).is_ok_and(|text| crate::cache::hash(&text) == hash);
    let really: Vec<Changed> = unsure
        .par_iter()
        .filter(|(_, _, file, hash)| !same(file, hash))
        .map(|(name, inside, ..)| Changed { repository: name.clone(), path: inside.clone(), how: How::Changed })
        .collect();
    all.extend(really);
    all.sort();
    // Repositories that came or went
    let read_before: BTreeSet<&str> = roots.iter().map(|(_, name, _)| name.as_str()).collect();
    fresh.gone_repositories = roots.iter().filter(|(_, _, root)| !root.is_dir()).map(|(_, name, _)| name.clone()).collect();
    if let Some(asked) = crate::store::asked(db)? {
        if let Ok(now) = world::repositories(&asked.folders, &asked.only) {
            fresh.new_repositories = now.into_keys().filter(|name| !read_before.contains(name.as_str())).collect();
        }
        let hash_now = std::fs::read(&asked.answers).map(|text| crate::cache::hash(&text)).unwrap_or_default();
        fresh.answers_changed = hash_now != asked.answers_hash;
    }
    let mut by_repo: BTreeMap<&str, Changes> = BTreeMap::new();
    for c in all.iter().filter(|c| !fresh.gone_repositories.contains(&c.repository)) {
        let entry = by_repo.entry(&c.repository).or_insert_with(|| Changes { repository: c.repository.clone(), ..Changes::default() });
        match c.how {
            How::Changed => entry.changed += 1,
            How::New => entry.new += 1,
            How::Deleted => entry.deleted += 1,
        }
    }
    fresh.repositories = by_repo.into_values().collect();
    fresh.files = all.iter().take(MOST_NAMED).map(|c| format!("{}/{}", c.repository, c.path)).collect();
    fresh.stale = !fresh.repositories.is_empty() || !fresh.new_repositories.is_empty() || !fresh.gone_repositories.is_empty() || fresh.answers_changed;
    Ok((fresh, all))
}

/// The text of a file that the map holds, and whether it is as the map read it. None when it is
/// gone. Every line of code in an answer comes from here, so here is where passwords are hidden,
/// when the user asked for that.
pub fn read(db: &Connection, repository: &str, path: &str) -> Option<(String, bool)> {
    let root: String =
        db.query_row("SELECT o.path FROM root o JOIN repository r ON r.id = o.repository WHERE r.name = ?1", [repository], |r| r.get(0)).ok()?;
    let bytes = std::fs::read(Path::new(&root).join(path)).ok()?;
    let known: Option<Option<String>> = db
        .query_row(
            "SELECT s.hash FROM source s JOIN repository r ON r.id = s.repository WHERE r.name = ?1 AND s.path = ?2",
            [repository, path],
            |r| r.get(0),
        )
        .ok();
    let same = known.flatten().is_none_or(|hash| crate::cache::hash(&bytes) == hash);
    // As the map reads it: a letter that is not UTF-8 does not make the file unreadable.
    let text = String::from_utf8_lossy(&bytes);
    let text = if crate::store::hides_passwords(db) { secrets::hide(&text, secrets::settings(path)) } else { text.into_owned() };
    Some((text, same))
}
