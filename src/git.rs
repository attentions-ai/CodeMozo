//! Asks the local git which changed files of a repository are edits that are not committed.
//!
//! A file that changed because of a pull, a branch switch or a commit is the same as in the last
//! commit. A file that someone is editing is not. Only the local `.git` is read: nothing here
//! fetches, pulls or talks to a server.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// With more paths than this, git is asked for the whole repository, so that the command never
/// grows too long for the system.
const MOST_PATHS: usize = 100;

/// What git prints for some arguments in `root`. Nothing when there is no git, when `root` is in
/// no repository, or when git fails for any other reason.
fn git(root: &Path, args: &[&str], paths: &[String]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        // A repository can name a program for git to run when it looks for changes. A question
        // must never run a program that came with the code.
        .args(["-c", "core.fsmonitor=false", "--literal-pathspecs"])
        .args(args)
        .args(paths)
        // The status must write nothing into the repository.
        .env("GIT_OPTIONAL_LOCKS", "0")
        // What the caller's shell says of another repository must not reach this one.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// The names in output that ends each name with a zero byte
fn names(out: &[u8]) -> impl Iterator<Item = String> + '_ {
    out.split(|b| *b == 0).filter(|name| !name.is_empty()).map(|name| String::from_utf8_lossy(name).into_owned())
}

/// Those of `paths` that are edits not committed: changed or deleted against the last commit, not
/// tracked, or hidden from git's status by a mark on the file. `paths` are inside `root`, with
/// `/`. Nothing when it cannot be told.
///
/// A file in a checkout inside this one, as a submodule, is not tracked here, so it counts as an
/// edit. That is the safe side: the map is then not refreshed.
pub fn edits(root: &Path, paths: &[String]) -> Option<BTreeSet<String>> {
    // `root` may lie below the top of the checkout. Status names files from the top.
    let prefix = String::from_utf8(git(root, &["rev-parse", "--show-prefix"], &[])?).ok()?;
    let prefix = prefix.trim_end_matches(['\n', '\r']);
    let all = [".".to_string()];
    let asked: &[String] = if paths.len() > MOST_PATHS { &all } else { paths };
    let status = git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--"], asked)?;
    // Each tracked file with a letter before it. `S`, or a small letter, marks a file whose
    // changes git was told not to look at, so status calls it clean whatever it holds.
    let mut tracked: BTreeSet<String> = BTreeSet::new();
    let mut hidden: BTreeSet<String> = BTreeSet::new();
    for entry in names(&git(root, &["ls-files", "-v", "-z", "--"], asked)?) {
        let (Some(tag), Some(name)) = (entry.chars().next(), entry.get(2..)) else { continue };
        if tag == 'S' || tag.is_ascii_lowercase() {
            hidden.insert(name.to_string());
        }
        tracked.insert(name.to_string());
    }
    let mut not_clean: BTreeSet<String> = BTreeSet::new();
    let mut entries = names(&status);
    while let Some(entry) = entries.next() {
        // Two letters of state, a space, and the name. A rename or a copy has the old name after it.
        let (Some(state), Some(name)) = (entry.get(..2), entry.get(3..)) else { continue };
        let mut both = vec![name.to_string()];
        if state.contains(['R', 'C']) {
            both.extend(entries.next());
        }
        not_clean.extend(both.iter().filter_map(|name| name.strip_prefix(prefix)).map(str::to_string));
    }
    // A file that is gone, that git does not track and that status does not name: either the
    // history removed it, or it was never in the history and someone deleted it. Only the
    // history can tell.
    let gone: Vec<String> = paths.iter().filter(|path| !tracked.contains(*path) && !not_clean.contains(*path) && !root.join(path).exists()).cloned().collect();
    let removed: BTreeSet<String> = match gone.len() {
        0 => BTreeSet::new(),
        n if n > MOST_PATHS => return None,
        _ => names(&git(root, &["log", "--diff-filter=D", "--format=", "--name-only", "-z", "--"], &gone)?).filter_map(|name| name.strip_prefix(prefix).map(str::to_string)).collect(),
    };
    let edit = |path: &String| match (tracked.contains(path), root.join(path).exists()) {
        _ if not_clean.contains(path) || hidden.contains(path) => true,
        (true, _) => false,
        (false, true) => true,
        (false, false) => !removed.contains(path),
    };
    Some(paths.iter().filter(|path| edit(path)).cloned().collect())
}
