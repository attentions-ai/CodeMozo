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
        .arg("--literal-pathspecs")
        .args(args)
        .args(paths)
        // The status must write nothing into the repository.
        .env("GIT_OPTIONAL_LOCKS", "0")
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

/// Those of `paths` that are edits not committed: changed or deleted against the last commit, or
/// on disk and not tracked. `paths` are inside `root`, with `/`. Nothing when it cannot be told.
pub fn edits(root: &Path, paths: &[String]) -> Option<BTreeSet<String>> {
    // `root` may lie below the top of the checkout. Status names files from the top.
    let prefix = String::from_utf8(git(root, &["rev-parse", "--show-prefix"], &[])?).ok()?;
    let prefix = prefix.trim_end_matches(['\n', '\r']);
    let all = [".".to_string()];
    let asked: &[String] = if paths.len() > MOST_PATHS { &all } else { paths };
    let status = git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--"], asked)?;
    let tracked: BTreeSet<String> = names(&git(root, &["ls-files", "-z", "--"], asked)?).collect();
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
    Some(paths.iter().filter(|path| not_clean.contains(*path) || (!tracked.contains(*path) && root.join(path).exists())).cloned().collect())
}
