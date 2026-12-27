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
}

/// What an older run of `index` was asked to read, from its map
pub fn asked_before(map: &Path) -> Option<Asked> {
    store::asked(&store::open(map).ok()?).ok()?
}

/// Reads `folders` and writes the map. With `keep`, the facts of each file are kept next to the
/// map, and a file that did not change since the last run is not read again.
pub fn run(folders: &[PathBuf], only: &str, map: &Path, answers_file: &Path, keep: bool) -> Result<Made> {
    // Two runs for one map would write the same files. The second waits for the first.
    let _writing = store::writing(map);
    run_locked(folders, only, map, answers_file, keep)
}

/// As [`run`], for a caller that already holds the lock of [`store::writing`] for this map
pub fn run_locked(folders: &[PathBuf], only: &str, map: &Path, answers_file: &Path, keep: bool) -> Result<Made> {
    timing::start();
    let began = std::time::Instant::now();
    let answers = Answers::load(answers_file)?;
    let full = |path: &Path| crate::world::full(path).unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    let answers_hash = std::fs::read(answers_file).map(|text| cache::hash(&text)).unwrap_or_default();
    // A cache that cannot be opened only costs time: every file is read.
    let cache = if keep { Cache::open(&cache::beside(map)).ok() } else { None };
    let world = world::load_with(folders, only, cache.as_ref())?;
    timing::step("reading the files");
    let mut made = link::link(&world, &answers)?;
    made.asked = Some(Asked {
        folders: folders.iter().map(|f| full(f)).collect(),
        only: only.to_string(),
        answers: full(answers_file),
        answers_hash,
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
    if !keep {
        // What an older run kept is of no use to a map that was made without it.
        let _ = std::fs::remove_file(cache::beside(map));
    }
    Ok(Made { map: made, answers, files })
}
