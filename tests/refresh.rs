//! A question refreshes the map first when the code changed through git and a refresh is quick.
//! After an edit that is not committed it never does, because `check` needs the map of before.

use codemozo::refresh::{self, Updated, Why};
use codemozo::{git as ask_git, index, store};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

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

    /// Adds a function to a file of one repository
    fn edit(&self, repository: &str, file: &str) {
        let file = self.code().join(repository).join(file);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{text}\n\ndef moor():\n    return 1\n")).unwrap();
    }

    fn commit(&self, repository: &str) {
        commit(&self.code().join(repository));
    }

    /// When the map file was written, and how large it is
    fn written(&self) -> (std::time::SystemTime, u64) {
        let about = std::fs::metadata(self.map()).unwrap();
        (about.modified().unwrap(), about.len())
    }

    fn refresh(&self) -> refresh::Note {
        refresh::with_limit(&self.map(), Some(Duration::from_secs(60)))
    }
}

const ROUTES: &str = "app/routes/berth_routes.py";
const AGAIN: &str = "Run `codemozo index` again";

/// Every row of every table of a map but `made`, which holds when the map was made
fn rows(map: &Path) -> Vec<String> {
    let db = store::open(map).unwrap();
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'made' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let mut all = Vec::new();
    for table in tables {
        let mut query = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = query.column_count();
        let mut rows = query.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            let values: Vec<String> = (0..columns).map(|i| format!("{:?}", row.get_ref(i).unwrap())).collect();
            all.push(format!("{table}: {}", values.join(" | ")));
        }
    }
    all.sort();
    all
}

#[test]
fn a_commit_refreshes() {
    let at = copy("commit", true);
    at.edit("berths", ROUTES);
    at.commit("berths");
    let note = at.refresh();
    assert_eq!(note.updated, Some(Updated { files: 1, repositories: 1 }));
    assert_eq!(note.not, None);
    assert!(!note.fresh.stale);
    assert_eq!(note.text(AGAIN).as_deref(), Some("Map updated: 1 file changed in 1 repository."));
    assert_eq!(note.json(AGAIN)["updated"], serde_json::json!({ "files": 1, "repositories": 1 }));
    // The next question finds the map new and says nothing.
    let next = at.refresh();
    assert_eq!((next.updated, next.text(AGAIN)), (None, None));
}

#[test]
fn the_same_as_a_fresh_map() {
    let at = copy("same", true);
    at.edit("berths", ROUTES);
    std::fs::write(at.code().join("cargo/app/crane.py"), "from harbor_kit.clients.berth_client import BerthClient\n\n\ndef lift(url):\n    return BerthClient(url).book(\"7\", 1)\n").unwrap();
    std::fs::remove_file(at.code().join("harbor-kit/harbor_kit/clients/crane_client.py")).unwrap();
    for repository in REPOSITORIES {
        at.commit(repository);
    }
    assert!(at.refresh().updated.is_some());
    let fresh = at.0.join("fresh.db");
    index::run(&[at.code()], "", &fresh, &at.0.join("codemozo.answers.toml"), false).unwrap();
    assert_eq!(rows(&at.map()), rows(&fresh));
}

#[test]
fn an_edit_does_not_refresh() {
    let at = copy("edit", true);
    at.edit("berths", ROUTES);
    let before = at.written();
    let note = at.refresh();
    assert_eq!(note.updated, None);
    assert_eq!(note.not, Some(Why::Edits(vec!["berths".to_string()])));
    assert!(note.fresh.stale);
    assert_eq!(at.written(), before);
    let text = note.text(AGAIN).unwrap();
    assert!(text.starts_with("The map is older than the code: 1 file changed in berths."), "{text}");
    assert!(text.ends_with(" Not updated, because berths has edits that are not committed."), "{text}");
    assert_eq!(note.json(AGAIN)["not_updated"], "edits");
    assert_eq!(note.json(AGAIN)["warning"], text);
}

#[test]
fn an_edit_in_one_and_a_commit_in_another() {
    let at = copy("mixed", true);
    at.edit("berths", ROUTES);
    at.edit("cargo", "app/service/dispatch_service.py");
    at.commit("cargo");
    let before = at.written();
    let note = at.refresh();
    assert_eq!(note.not, Some(Why::Edits(vec!["berths".to_string()])));
    assert_eq!(at.written(), before);
    // After the commit the same question refreshes.
    at.commit("berths");
    assert_eq!(at.refresh().updated, Some(Updated { files: 2, repositories: 2 }));
}

#[test]
fn over_the_limit_and_switched_off() {
    let at = copy("limit", true);
    at.edit("berths", ROUTES);
    at.commit("berths");
    let before = at.written();
    let slow = refresh::with_limit(&at.map(), Some(Duration::ZERO));
    assert_eq!((slow.not.clone(), slow.updated), (Some(Why::Slow), None));
    assert_eq!(slow.text(AGAIN), slow.fresh.warning(AGAIN));
    let off = refresh::with_limit(&at.map(), None);
    assert_eq!((off.not, off.updated), (Some(Why::Off), None));
    assert_eq!(at.written(), before);
}

#[test]
fn folders_that_are_no_repositories_are_not_refreshed() {
    let at = copy("plain", false);
    at.edit("berths", ROUTES);
    let before = at.written();
    let note = at.refresh();
    assert_eq!((note.not.clone(), note.updated), (Some(Why::NotGit), None));
    assert_eq!(note.text(AGAIN), note.fresh.warning(AGAIN));
    assert_eq!(at.written(), before);
}

#[test]
fn a_map_of_an_older_version_is_not_refreshed() {
    let at = copy("older", true);
    let db = rusqlite::Connection::open(at.map()).unwrap();
    db.execute("DELETE FROM made WHERE name = 'took_ms'", []).unwrap();
    drop(db);
    at.edit("berths", ROUTES);
    at.commit("berths");
    assert_eq!(at.refresh().not, Some(Why::NoTime));
}

#[test]
fn a_new_repository_refreshes() {
    let at = copy("new", true);
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    copy_all(&harbor.join("signal-api"), &at.code().join("signal-api"));
    let note = at.refresh();
    assert_eq!(note.updated, Some(Updated { files: 0, repositories: 0 }));
    assert_eq!(note.text(AGAIN).as_deref(), Some("Map updated."));
    assert!(store::repositories(&store::open(&at.map()).unwrap()).unwrap().contains(&"signal-api".to_string()));
}

#[cfg(unix)]
#[test]
fn a_map_that_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let at = copy("locked", true);
    at.edit("berths", ROUTES);
    at.commit("berths");
    let may = |mode: u32| std::fs::set_permissions(&at.0, std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    let note = at.refresh();
    may(0o755);
    assert!(matches!(note.not, Some(Why::Failed(_))), "{note:?}");
    assert!(note.fresh.stale);
    assert_eq!(note.text(AGAIN), note.fresh.warning(AGAIN));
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
