//! A question refreshes the map first when the code changed through git and a refresh is quick.
//! After an edit that is not committed it never does, because `check` needs the map of before.

use codemozo::{git as ask_git, index, store};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of some invented repositories that a test may change, with its map next to it
struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

const REPOSITORIES: [&str; 3] = ["berths", "cargo", "harbor-kit"];

/// Runs git in a folder, as a person with a name, and gives what it printed
fn git(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .expect("the tests of refresh need git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Makes a folder a repository with all its files in one commit
fn init(folder: &Path) {
    git(folder, &["init", "--quiet"]);
    commit(folder);
}

/// Commits everything as it is
fn commit(folder: &Path) {
    git(folder, &["add", "--all"]);
    git(folder, &["commit", "--quiet", "--allow-empty", "--message", "a change"]);
}

fn folder(test: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("codemozo-refresh-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// Three repositories and their map. With `repositories`, each is a git repository with one commit.
fn copy(test: &str, repositories: bool) -> Copy {
    let folder = folder(test);
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    for repo in REPOSITORIES {
        copy_all(&harbor.join(repo), &folder.join("code").join(repo));
        if repositories {
            init(&folder.join("code").join(repo));
        }
    }
    let at = Copy(folder);
    at.index();
    at
}

impl Copy {
    fn code(&self) -> PathBuf {
        self.0.join("code")
    }

    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn index(&self) {
        index::run(&[self.code()], "", &self.map(), &self.0.join("codemozo.answers.toml"), true).unwrap();
    }
}

#[test]
fn index_keeps_how_long_it_took() {
    let at = copy("took", false);
    let took = store::took(&store::open(&at.map()).unwrap()).expect("the map says how long its run took");
    assert!(took > std::time::Duration::ZERO && took < std::time::Duration::from_secs(60), "{took:?}");
}

// ---------- what git says ----------

/// One repository with two files in one commit
fn repository(test: &str) -> Copy {
    let at = Copy(folder(test));
    std::fs::create_dir_all(at.0.join("app")).unwrap();
    std::fs::write(at.0.join("app/a.py"), "def a():\n    return 1\n").unwrap();
    std::fs::write(at.0.join("app/b.py"), "def b():\n    return 2\n").unwrap();
    init(&at.0);
    at
}

fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn set(paths: &[&str]) -> Option<BTreeSet<String>> {
    Some(paths.iter().map(|p| p.to_string()).collect())
}

#[test]
fn a_committed_change_is_no_edit() {
    let at = repository("committed");
    std::fs::write(at.0.join("app/a.py"), "def a():\n    return 3\n").unwrap();
    std::fs::write(at.0.join("app/c.py"), "def c():\n    return 4\n").unwrap();
    commit(&at.0);
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/a.py", "app/c.py"])), set(&[]));
}

#[test]
fn a_change_that_is_not_committed_is_an_edit() {
    let at = repository("edited");
    std::fs::write(at.0.join("app/a.py"), "def a():\n    return 3\n").unwrap();
    std::fs::write(at.0.join("app/c.py"), "def c():\n    return 4\n").unwrap();
    std::fs::remove_file(at.0.join("app/b.py")).unwrap();
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/a.py", "app/b.py", "app/c.py"])), set(&["app/a.py", "app/b.py", "app/c.py"]));
    // A change that is added and not committed is an edit too.
    git(&at.0, &["add", "--all"]);
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/a.py", "app/b.py", "app/c.py"])), set(&["app/a.py", "app/b.py", "app/c.py"]));
}

#[test]
fn a_file_removed_by_a_commit_is_no_edit() {
    let at = repository("removed");
    git(&at.0, &["rm", "--quiet", "app/b.py"]);
    commit(&at.0);
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/b.py"])), set(&[]));
}

#[test]
fn a_renamed_file_is_an_edit_under_both_names() {
    let at = repository("renamed");
    git(&at.0, &["mv", "app/b.py", "app/d.py"]);
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/b.py", "app/d.py", "app/a.py"])), set(&["app/b.py", "app/d.py"]));
}

#[test]
fn a_repository_below_the_top_of_a_checkout() {
    let at = Copy(folder("below"));
    let inner = at.0.join("inner");
    std::fs::create_dir_all(inner.join("app")).unwrap();
    std::fs::write(inner.join("app/a.py"), "def a():\n    return 1\n").unwrap();
    std::fs::write(at.0.join("top.py"), "def top():\n    return 1\n").unwrap();
    init(&at.0);
    std::fs::write(inner.join("app/a.py"), "def a():\n    return 3\n").unwrap();
    // An edit outside the inner folder is not its edit.
    std::fs::write(at.0.join("top.py"), "def top():\n    return 2\n").unwrap();
    assert_eq!(ask_git::edits(&inner, &paths(&["app/a.py"])), set(&["app/a.py"]));
    commit(&at.0);
    assert_eq!(ask_git::edits(&inner, &paths(&["app/a.py"])), set(&[]));
}

#[test]
fn names_with_spaces_and_other_letters() {
    let at = repository("names");
    std::fs::create_dir_all(at.0.join("a b")).unwrap();
    std::fs::write(at.0.join("a b/é.py"), "def e():\n    return 1\n").unwrap();
    commit(&at.0);
    assert_eq!(ask_git::edits(&at.0, &paths(&["a b/é.py"])), set(&[]));
    std::fs::write(at.0.join("a b/é.py"), "def e():\n    return 2\n").unwrap();
    assert_eq!(ask_git::edits(&at.0, &paths(&["a b/é.py"])), set(&["a b/é.py"]));
}

#[test]
fn a_folder_that_is_not_a_repository() {
    let at = Copy(folder("no-git"));
    std::fs::create_dir_all(&at.0).unwrap();
    std::fs::write(at.0.join("a.py"), "def a():\n    return 1\n").unwrap();
    assert_eq!(ask_git::edits(&at.0, &paths(&["a.py"])), None);
}

#[test]
fn many_paths() {
    let at = repository("many");
    let mut all: Vec<String> = Vec::new();
    for n in 0..500 {
        all.push(format!("many/f{n}.py"));
    }
    std::fs::create_dir_all(at.0.join("many")).unwrap();
    for path in &all {
        std::fs::write(at.0.join(path), "def f():\n    return 1\n").unwrap();
    }
    commit(&at.0);
    std::fs::write(at.0.join("many/f250.py"), "def f():\n    return 2\n").unwrap();
    assert_eq!(ask_git::edits(&at.0, &all), set(&["many/f250.py"]));
}
