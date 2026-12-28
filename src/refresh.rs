//! Refreshes the map before an answer, when the code changed through git and a refresh is quick.
//!
//! A pull, a branch switch or a commit leaves every changed file the same as in the last commit
//! of its repository. Then the map is made again first, and the answer is about the code as it is.
//! An edit that is not committed never starts a refresh: `check`, and a question about a patch,
//! need the map of the code before the edit. Then the answer comes from the old map and says so,
//! as it does when a refresh would take long.

use crate::fresh::{self, Changed, Fresh};
use crate::{git, index, store};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A refresh happens only when the last run of `index` for the map took less than this.
/// `CODEMOZO_REFRESH` holds another number of seconds, or `off`.
pub const LIMIT: Duration = Duration::from_secs(5);

/// What a refresh read again
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Updated {
    /// Files that were changed, new or deleted
    pub files: usize,
    pub repositories: usize,
}

/// Why an old map was not refreshed
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It is switched off
    Off,
    /// The map does not say how long its run took, or what it was made from
    NoTime,
    /// The last run took as long as the limit, or longer
    Slow,
    /// These repositories have edits that are not committed
    Edits(Vec<String>),
    /// Git cannot say whether a changed file is an edit
    NotGit,
    /// The refresh was tried and did not work
    Failed(String),
}

impl Why {
    fn name(&self) -> &'static str {
        match self {
            Why::Off => "off",
            Why::NoTime => "no_time",
            Why::Slow => "slow",
            Why::Edits(_) => "edits",
            Why::NotGit => "not_git",
            Why::Failed(_) => "failed",
        }
    }
}

/// What an answer says about its map: how the code is next to it, and whether it was just refreshed
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    /// The code next to the map that the answer comes from
    pub fresh: Fresh,
    pub updated: Option<Updated>,
    /// Why the map is old and was not refreshed. Nothing when it is not old.
    pub not: Option<Why>,
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

impl Note {
    /// The line for an answer in text. Nothing when the map was as new as the code.
    pub fn text(&self, again: &str) -> Option<String> {
        let warning = self.fresh.warning(again);
        if let Some(updated) = self.updated {
            let said = match updated.files {
                0 => "Map updated.".to_string(),
                n => format!("Map updated: {} changed in {}.", many(n, "file", "files"), many(updated.repositories, "repository", "repositories")),
            };
            // The code can change again while the map is made.
            return Some(warning.map_or(said.clone(), |w| format!("{said} {w}")));
        }
        match (&self.not, warning) {
            (Some(Why::Edits(repositories)), Some(warning)) if !repositories.is_empty() => {
                let have = if repositories.len() == 1 { "has" } else { "have" };
                Some(format!("{warning} Not updated, because {} {have} edits that are not committed.", repositories.join(", ")))
            }
            (_, warning) => warning,
        }
    }

    /// The same for an answer in JSON: all that [`Fresh::json`] gives, whether the map was
    /// refreshed, and why not
    pub fn json(&self, again: &str) -> serde_json::Value {
        let mut all = self.fresh.json(again);
        if self.updated.is_none() {
            all["warning"] = serde_json::json!(self.text(again));
        }
        all["updated"] = match self.updated {
            Some(u) => serde_json::json!({ "files": u.files, "repositories": u.repositories }),
            None => serde_json::Value::Null,
        };
        all["not_updated"] = serde_json::json!(self.not.as_ref().map(Why::name));
        all
    }
}

/// The note of a map that is never refreshed here: for `check`, for a question about a patch, and
/// wherever the answer must come at once
pub fn as_it_is(db: &Connection) -> Note {
    Note { fresh: fresh::check(db), ..Note::default() }
}

/// The limit that `CODEMOZO_REFRESH` asks for. Nothing when it switches the refresh off.
fn limit() -> Option<Duration> {
    match std::env::var("CODEMOZO_REFRESH") {
        Ok(value) if value.trim().eq_ignore_ascii_case("off") => None,
        Ok(value) => Some(value.trim().parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0).map_or(LIMIT, Duration::from_secs_f64)),
        Err(_) => Some(LIMIT),
    }
}

/// Refreshes the map when it is older than the code and a refresh is allowed. Call it before the
/// map is opened for the answer. It never fails: when anything is in the way, the note says the
/// map is old, and the answer comes from the old map.
pub fn before_answer(map: &Path) -> Note {
    with_limit(map, limit())
}

/// As [`before_answer`], with the limit given. With no limit, nothing is refreshed.
pub fn with_limit(map: &Path, limit: Option<Duration>) -> Note {
    // A map that cannot be opened is the caller's to report.
    let Ok(db) = store::open(map) else { return Note::default() };
    let (fresh, changed) = fresh::changes(&db).unwrap_or_default();
    if !fresh.stale {
        return Note { fresh, ..Note::default() };
    }
    if let Err(why) = allowed(&db, &fresh, &changed, limit) {
        return Note { fresh, updated: None, not: Some(why) };
    }
    drop(db);
    // One writer at a time. While this question waited for its turn, another may have made the
    // map again, and someone may have edited a file. So all is asked again, with the lock held.
    let _writing = store::writing(map);
    let Ok(db) = store::open(map) else { return Note::default() };
    let (fresh, changed) = fresh::changes(&db).unwrap_or_default();
    if !fresh.stale {
        return Note { fresh, ..Note::default() };
    }
    let asked = match allowed(&db, &fresh, &changed, limit) {
        Ok(asked) => asked,
        Err(why) => return Note { fresh, updated: None, not: Some(why) },
    };
    drop(db);
    let (files, repositories) = (fresh.counts(), fresh.repositories.len());
    let updated = Some(Updated { files: files.0 + files.1 + files.2, repositories });
    // A map that was made with `--read-all` keeps nothing next to it, and neither does its refresh.
    let keep = crate::cache::beside(map).exists();
    let run = index::run_locked(&asked.folders, &asked.only, map, &asked.answers, keep, None);
    let now = store::open(map).map(|db| fresh::check(&db));
    match (run, now) {
        (Ok(_), now) => Note { fresh: now.unwrap_or_default(), updated, not: None },
        // The run wrote the map and then failed in what comes after. The answer is from the new map.
        (Err(_), Ok(now)) if !now.stale => Note { fresh: now, updated, not: None },
        (Err(error), _) => Note { fresh, updated: None, not: Some(Why::Failed(format!("{error:#}"))) },
    }
}

/// What to make the map from again, when a refresh is allowed
fn allowed(db: &Connection, fresh: &Fresh, changed: &[Changed], limit: Option<Duration>) -> Result<crate::map::Asked, Why> {
    let limit = limit.ok_or(Why::Off)?;
    let took = store::took(db).ok_or(Why::NoTime)?;
    if took >= limit {
        return Err(Why::Slow);
    }
    let asked = store::asked(db).ok().flatten().ok_or(Why::NoTime)?;
    // The changed files of each repository that is still there. A repository that came or went
    // is no edit, and neither is a new answer.
    let roots: BTreeMap<String, PathBuf> = roots(db).ok_or(Why::NotGit)?;
    let mut by_repository: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for c in changed.iter().filter(|c| !fresh.gone_repositories.contains(&c.repository)) {
        by_repository.entry(&c.repository).or_default().push(c.path.clone());
    }
    let (mut edited, mut unknown) = (Vec::new(), false);
    for (repository, paths) in by_repository {
        match roots.get(repository).and_then(|root| git::edits(root, &paths)) {
            Some(edits) if edits.is_empty() => {}
            Some(_) => edited.push(repository.to_string()),
            None => unknown = true,
        }
    }
    if !edited.is_empty() {
        return Err(Why::Edits(edited));
    }
    if unknown {
        return Err(Why::NotGit);
    }
    Ok(asked)
}

/// Where each repository of the map is
fn roots(db: &Connection) -> Option<BTreeMap<String, PathBuf>> {
    let mut query = db.prepare("SELECT r.name, o.path FROM repository r JOIN root o ON o.repository = r.id").ok()?;
    let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, PathBuf::from(r.get::<_, String>(1)?)))).ok()?;
    rows.collect::<rusqlite::Result<_>>().ok()
}
