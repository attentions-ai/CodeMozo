//! Makes the map: reads the folders, links what was read, and writes the map and what to keep
//! for the next time. The command `index` and the tool `index` both come here.

use crate::ask::Answers;
use crate::cache::{self, Cache, Counts};
use crate::map::{Asked, Map};
use crate::{link, store, timing, world};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// What one run of `index` made
pub struct Made {
    pub map: Map,
    pub answers: Answers,
    /// How many files were not read again, and how many were read. Nothing when nothing is kept.
    pub files: Option<Counts>,
    /// A file that has the name of the kept facts and that CodeMozo did not make. It stays as it is,
    /// so nothing is kept.
    pub left: Option<PathBuf>,
}

impl Made {
    /// What to say about a file that was left as it is
    pub fn about_left(left: &Path) -> String {
        format!("{} is there and CodeMozo did not make it, so it is left as it is. Every file is read again each time", left.display())
    }
}

/// What an older run of `index` was asked to read, from its map
pub fn asked_before(map: &Path) -> Option<Asked> {
    store::asked(&store::open(map).ok()?).ok()?
}

/// Whether the run that made this map kept the facts of each file next to it. A map that was made with
/// `--read-all` has none, and only the user takes that back. None when there is no map.
pub fn keeps(map: &Path) -> Option<bool> {
    map.exists().then(|| cache::beside(map).exists())
}

/// Reads `folders` and writes the map. With `keep`, the facts of each file are kept next to the
/// map, and a file that did not change since the last run is not read again. `hide` is whether
/// answers hide what looks like a password. With None, it stays as the map had it.
pub fn run(folders: &[PathBuf], only: &str, map: &Path, answers_file: &Path, keep: bool, hide: Option<bool>) -> Result<Made> {
    // Two runs for one map would write the same files. The second waits for the first.
    let _writing = store::writing(map);
    run_locked(folders, only, map, answers_file, keep, hide)
}

/// As [`run`], for a caller that already holds the lock of [`store::writing`] for this map
pub fn run_locked(folders: &[PathBuf], only: &str, map: &Path, answers_file: &Path, keep: bool, hide: Option<bool>) -> Result<Made> {
    timing::start();
    // An empty file holds nothing that could be lost.
    let is_empty = |path: &Path| std::fs::metadata(path).is_ok_and(|m| m.len() == 0);
    store::may_replace(map, |path| is_empty(path) || store::is_map(path))?;
    let began = std::time::Instant::now();
    let answers = Answers::load(answers_file)?;
    let hide_passwords = hide.unwrap_or_else(|| store::chosen(map).unwrap_or(false));
    let full = |path: &Path| crate::world::full(path).unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    let answers_hash = std::fs::read(answers_file).map(|text| cache::hash(&text)).unwrap_or_default();
    let beside = cache::beside(map);
    let is_ours = cache::is_ours(&beside, map);
    // A cache that cannot be opened only costs time: every file is read.
    if is_ours && hide_passwords && store::chosen(map) != Some(true) {
        // The older cache holds text of the code, and would hold it still in its unused pages.
        let _ = std::fs::remove_file(&beside);
    }
    let cache = if keep && is_ours { Cache::open(&beside).ok() } else { None };
    let world = world::load_with(folders, only, cache.as_ref(), hide_passwords)?;
    timing::step("reading the files");
    let mut made = link::link(&world, &answers)?;
    made.asked = Some(Asked {
        folders: folders.iter().map(|f| full(f)).collect(),
        only: only.to_string(),
        answers: full(answers_file),
        answers_hash,
        hide_passwords,
    });
    store::save(&made, map)?;
    // The next question reads this to know whether a refresh is quick. A map that cannot say is
    // only never refreshed. It is written with the map, so that a map never lacks it because a
    // later step failed.
    let _ = store::set_took(map, began.elapsed());
    timing::step("writing the map");
    let files = match cache {
        Some(cache) => Some(cache.finish().context("cannot keep what was read")?),
        None => None,
    };
    timing::step("keeping what was read");
    if !keep && is_ours {
        // What an older run kept is of no use to a map that was made without it.
        let _ = std::fs::remove_file(&beside);
    }
    Ok(Made { map: made, answers, files, left: (!is_ours).then_some(beside) })
}
