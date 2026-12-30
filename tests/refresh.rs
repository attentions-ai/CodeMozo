//! A question refreshes the map first when the code changed through git and a refresh is quick.
//! After an edit that is not committed it never does, because `check` needs the map of before.

mod packed;

use codemozo::hook::hook;
use codemozo::mcp::Server;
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
        index::run(&[self.code()], "", &self.map(), &self.0.join("codemozo.answers.toml"), true, None).unwrap();
    }

    /// Adds two functions to a file of one repository: `moor`, and `dock` that calls it
    fn edit(&self, repository: &str, file: &str) {
        let file = self.code().join(repository).join(file);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{text}\n\ndef moor():\n    return 1\n\n\ndef dock():\n    return moor()\n")).unwrap();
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
    index::run(&[at.code()], "", &fresh, &at.0.join("codemozo.answers.toml"), false, None).unwrap();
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
fn an_edit_made_while_the_question_waited_does_not_refresh() {
    let at = copy("waited", true);
    at.edit("berths", ROUTES);
    at.commit("berths");
    let before = at.written();
    // Another codemozo writes the map: the question waits for it.
    let writing = store::writing(&at.map());
    let map = at.map();
    let question = std::thread::spawn(move || refresh::with_limit(&map, Some(Duration::from_secs(60))));
    std::thread::sleep(Duration::from_millis(500));
    at.edit("cargo", "app/service/dispatch_service.py");
    drop(writing);
    let note = question.join().unwrap();
    assert_eq!(note.not, Some(Why::Edits(vec!["cargo".to_string()])));
    assert_eq!(at.written(), before);
}

#[test]
fn a_map_made_with_read_all_keeps_nothing_after_a_refresh() {
    let at = copy("read-all", true);
    index::run(&[at.code()], "", &at.map(), &at.0.join("codemozo.answers.toml"), false, None).unwrap();
    let kept = at.0.join(format!("{}.facts", store::FILE));
    assert!(!kept.exists());
    at.edit("berths", ROUTES);
    at.commit("berths");
    assert!(at.refresh().updated.is_some());
    assert!(!kept.exists());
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
    // Someone who may write everywhere, as root, cannot be stopped this way.
    let stopped = std::fs::write(at.0.join("probe"), "").is_err();
    let note = at.refresh();
    may(0o755);
    if !stopped {
        return;
    }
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
fn a_file_that_was_never_in_the_history_and_is_gone_is_an_edit() {
    let at = repository("no-history");
    // Only the map knew it.
    assert_eq!(ask_git::edits(&at.0, &paths(&["app/gone.py"])), set(&["app/gone.py"]));
}

#[test]
fn a_file_that_git_was_told_not_to_look_at_is_an_edit() {
    for mark in ["--skip-worktree", "--assume-unchanged"] {
        let at = repository(&format!("hidden{mark}"));
        git(&at.0, &["update-index", mark, "app/a.py"]);
        std::fs::write(at.0.join("app/a.py"), "def a():\n    return 3\n").unwrap();
        assert_eq!(ask_git::edits(&at.0, &paths(&["app/a.py", "app/b.py"])), set(&["app/a.py"]), "{mark}");
    }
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

// ---------- the commands ----------

/// What a command prints, and what it says beside it. `at` is the working folder.
fn command(at: &Path, map: &Path, args: &[&str], refresh: Option<&str>) -> (String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_codemozo"));
    command.args(args).arg("--map").arg(map).current_dir(at).env_remove("CODEMOZO_REFRESH");
    if let Some(value) = refresh {
        command.env("CODEMOZO_REFRESH", value);
    }
    let out = command.output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

impl Copy {
    fn command(&self, args: &[&str]) -> String {
        command(&self.0, &self.map(), args, None).0
    }

    /// A copy with a function `moor` that came with a commit after the map was made
    fn with_a_commit(test: &str) -> Copy {
        let at = copy(test, true);
        at.edit("berths", ROUTES);
        at.commit("berths");
        at
    }
}

const UPDATED: &str = "Map updated: 1 file changed in 1 repository.";

#[test]
fn breaks_answers_from_the_new_code() {
    let at = Copy::with_a_commit("breaks");
    let text = at.command(&["breaks", "moor"]);
    assert!(text.starts_with(&format!("{UPDATED}\n\nmoor\n  function in berths/{ROUTES}:")), "{text}");
    assert!(text.contains("dock"), "{text}");
    // The second question finds the map new.
    assert!(at.command(&["breaks", "moor"]).starts_with("moor\n"));
}

#[test]
fn breaks_in_json_says_that_the_map_was_updated() {
    let at = Copy::with_a_commit("breaks-json");
    let answer: serde_json::Value = serde_json::from_str(&at.command(&["breaks", "moor", "--json"])).unwrap();
    assert_eq!(answer["map"]["updated"], serde_json::json!({ "files": 1, "repositories": 1 }));
    assert_eq!(answer["map"]["stale"], false);
    assert_eq!(answer["map"]["warning"], serde_json::Value::Null);
}

#[test]
fn a_kind_of_change_refreshes_too() {
    let at = Copy::with_a_commit("kind");
    assert!(at.command(&["breaks", "moor", "--change", "remove"]).starts_with(UPDATED));
}

#[test]
fn tests_context_search_links_and_view_answer_from_the_new_code() {
    let at = Copy::with_a_commit("tests");
    let text = at.command(&["tests", "moor"]);
    assert!(text.starts_with("moor\n") && text.ends_with(&format!("\n{UPDATED}\n")), "{text}");

    let at = Copy::with_a_commit("context");
    let text = at.command(&["context", "moor"]);
    assert!(text.contains("moor") && text.contains(&format!("\nMAP: {UPDATED}\n")), "{text}");
    let answer: serde_json::Value = serde_json::from_str(&at.command(&["context", "moor", "--json"])).unwrap();
    assert_eq!(answer["map"]["stale"], false);

    let at = Copy::with_a_commit("search");
    let text = at.command(&["search", "moor"]);
    assert!(text.starts_with(&format!("{UPDATED}\n\n")) && text.contains("function moor"), "{text}");
    let at = Copy::with_a_commit("search-json");
    let answer: serde_json::Value = serde_json::from_str(&at.command(&["search", "moor", "--json"])).unwrap();
    assert_eq!(answer["map"]["updated"]["files"], 1);

    let at = Copy::with_a_commit("links");
    let (links, beside) = command(&at.0, &at.map(), &["links"], None);
    assert!(links.contains("\"moor\""), "no link to moor");
    assert_eq!(beside, format!("{UPDATED}\n"));

    let at = Copy::with_a_commit("view");
    let text = at.command(&["view", "--page", "page.html"]);
    assert!(text.starts_with(&format!("{UPDATED}\n")), "{text}");
    assert!(packed::whole(&std::fs::read_to_string(at.0.join("page.html")).unwrap()).contains("moor"));
}

#[test]
fn the_switch_and_the_limit_come_from_the_environment() {
    let at = Copy::with_a_commit("switch");
    let before = at.written();
    for value in ["off", "OFF", "0"] {
        let (text, _) = command(&at.0, &at.map(), &["breaks", "list_free_berths"], Some(value));
        assert!(text.starts_with("The map is older than the code: 1 file changed in berths. Run `codemozo index` again"), "{value}: {text}");
    }
    assert_eq!(at.written(), before);
    // What is no number of seconds changes nothing: the limit stays as it is.
    assert!(command(&at.0, &at.map(), &["breaks", "moor"], Some("soon")).0.starts_with(UPDATED));
}

#[test]
fn a_patch_check_and_status_never_refresh() {
    let at = Copy::with_a_commit("never");
    let before = at.written();
    let patch = at.0.join("change.patch");
    std::fs::write(&patch, git(&at.code().join("berths"), &["diff", "HEAD~1", "HEAD"])).unwrap();
    let patch = patch.to_string_lossy().into_owned();
    at.command(&["breaks", "--patch", &patch, "--repository", "berths"]);
    at.command(&["tests", "--patch", &patch, "--repository", "berths"]);
    at.command(&["context", "--patch", &patch, "--repository", "berths"]);
    command(&at.code().join("berths"), &at.map(), &["check", &patch], None);
    let status = at.command(&["status"]);
    assert!(status.contains("1 file changed"), "{status}");
    assert_eq!(at.written(), before);
}

/// The change of the rope kit: a knot now needs the number of its turns
const KIT: (&str, &str, &str) = ("knot/knot.go", "func Bowline() Knot {", "func Bowline(turns int) Knot {");

#[test]
fn check_still_works_after_an_edit_and_a_question() {
    let folder = folder("check");
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    for repository in ["rope-kit", "rope-app"] {
        copy_all(&harbor.join(repository), &folder.join("code").join(repository));
        init(&folder.join("code").join(repository));
    }
    let at = Copy(folder);
    at.index();
    let kit = at.code().join("rope-kit");
    let text = std::fs::read_to_string(kit.join(KIT.0)).unwrap();
    assert!(text.contains(KIT.1));
    std::fs::write(kit.join(KIT.0), text.replacen(KIT.1, KIT.2, 1)).unwrap();
    // A question between the edit and the check must leave the map as it was before the edit.
    let asked = at.command(&["breaks", "Bowline"]);
    assert!(asked.contains("Not updated, because rope-kit has edits that are not committed."), "{asked}");
    let patch = at.0.join("change.patch");
    std::fs::write(&patch, git(&kit, &["diff", "HEAD"])).unwrap();
    let (check, _) = command(&kit, &at.map(), &["check", &patch.to_string_lossy()], None);
    assert!(check.contains("rope-app/main.go:35"), "{check}");
}

#[test]
fn two_questions_at_once() {
    let at = Copy::with_a_commit("two");
    let ask = || {
        let (folder, map) = (at.0.clone(), at.map());
        std::thread::spawn(move || command(&folder, &map, &["breaks", "moor"], None).0)
    };
    let (one, two) = (ask(), ask());
    for text in [one.join().unwrap(), two.join().unwrap()] {
        assert!(text.contains("moor\n  function in berths/"), "{text}");
    }
}

// ---------- the tools of the assistant's server, and the hooks ----------

impl Copy {
    /// The text of a tool of the MCP server
    fn tool(&self, tool: &str, arguments: serde_json::Value) -> String {
        let server = Server::new(self.0.clone(), None);
        let call = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    }
}

#[test]
fn the_tools_answer_from_the_new_code() {
    use serde_json::json;
    let at = Copy::with_a_commit("tool-breaks");
    let text = at.tool("breaks", json!({ "name": "moor" }));
    assert!(text.starts_with(&format!("{UPDATED}\n\nmoor\n  function in berths/{ROUTES}:")), "{text}");

    let at = Copy::with_a_commit("tool-json");
    let answer: serde_json::Value = serde_json::from_str(&at.tool("breaks", json!({ "name": "moor", "json": true }))).unwrap();
    assert_eq!(answer["map"]["updated"], json!({ "files": 1, "repositories": 1 }));

    for (tool, arguments) in [
        ("find", json!({ "name": "moor" })),
        ("tests", json!({ "name": "moor" })),
        ("search", json!({ "words": "moor" })),
        ("view", json!({})),
    ] {
        let at = Copy::with_a_commit(&format!("tool-{tool}"));
        let text = at.tool(tool, arguments);
        assert!(text.starts_with(&format!("{UPDATED}\n\n")), "{tool}: {text}");
    }

    let at = Copy::with_a_commit("tool-context");
    let text = at.tool("context", json!({ "name": "moor" }));
    assert!(text.contains(&format!("\nMAP: {UPDATED}\n")), "{text}");

    let at = Copy::with_a_commit("tool-links");
    let answer: serde_json::Value = serde_json::from_str(&at.tool("links", json!({ "path": ROUTES }))).unwrap();
    assert_eq!(answer["map"]["updated"]["files"], 1);
    assert!(answer["links"].to_string().contains("\"moor\""), "{answer}");
}

#[test]
fn the_tools_that_must_not_refresh_do_not() {
    use serde_json::json;
    let at = Copy::with_a_commit("tool-never");
    let before = at.written();
    let patch = git(&at.code().join("berths"), &["diff", "HEAD~1", "HEAD"]);
    for tool in ["breaks", "tests", "context"] {
        at.tool(tool, json!({ "patch": patch, "repository": "berths" }));
    }
    at.tool("check", json!({ "patch": patch }));
    assert!(at.tool("status", json!({})).contains("1 file changed"));
    at.tool("questions", json!({}));
    // A hook runs before every edit, and never makes the assistant wait.
    let start = json!({ "hook_event_name": "SessionStart", "cwd": at.0 });
    let said = hook(&start.to_string(), Some(&at.map())).unwrap();
    assert!(said.contains("The map is older than the code"), "{said}");
    assert_eq!(at.written(), before);
}
