//! `breaks` about a whole change: a patch names what it touches, and one answer says what
//! breaks in every repository. The changes here are invented, in the invented harbor.

use codemozo::change::{self, How, Review};
use codemozo::mcp::Server;
use codemozo::{index, store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of the invented harbor that a test may change, with its map next to it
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

fn copy(test: &str) -> Copy {
    let folder = std::env::temp_dir().join(format!("codemozo-change-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor"), &folder.join("code"));
    let at = Copy(folder);
    at.index();
    at
}

const LAMPS: &str = "app/lamps.py";

impl Copy {
    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn index(&self) {
        index::run(&[self.0.join("code")], "", &self.map(), &self.0.join("codemozo.answers.toml"), true, None).unwrap();
    }

    fn file(&self, repository: &str, path: &str) -> PathBuf {
        self.0.join("code").join(repository).join(path)
    }

    fn read(&self, repository: &str, path: &str) -> String {
        std::fs::read_to_string(self.file(repository, path)).unwrap()
    }

    /// The patch that turns a file into `new`, as `diff -u` and `git diff` write it
    fn patch(&self, repository: &str, path: &str, new: &str) -> String {
        let changed = self.0.join("changed");
        std::fs::write(&changed, new).unwrap();
        let out = Command::new("diff")
            .args(["-u", "--label", &format!("a/{path}"), "--label", &format!("b/{path}")])
            .arg(self.file(repository, path))
            .arg(&changed)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    fn review(&self, patch: &str, repository: Option<&str>) -> Review {
        change::review(&store::open(&self.map()).unwrap(), patch, repository, &self.0).unwrap()
    }

    /// The lamps of signal-api with one route taken out, one with a new parameter, one with a new
    /// inside, and one that nothing uses with a new inside
    fn lamps(&self) -> String {
        let old = self.read("signal-api", LAMPS);
        let new = old
            .replace("def dim_lamp(lamp_id: int):", "def dim_lamp(lamp_id: int, level: int):")
            .replace("def list_lamps(room: str | None = None):\n    return []", "def list_lamps(room: str | None = None):\n    return [room]")
            .replace("def read_shelf(lamp_id: int):\n    return {\"id\": lamp_id}", "def read_shelf(lamp_id: int):\n    return {\"id\": lamp_id + 1}");
        let log = new.find("# FastAPI's contract writes").unwrap();
        let new = new[..log].trim_end().to_string() + "\n";
        assert!(old.contains("def read_log(") && !new.contains("read_log") && new.contains("level: int") && new.contains("[room]") && new.contains("lamp_id + 1"));
        new
    }
}

fn names(review: &Review, how: How) -> Vec<&str> {
    review.changes.iter().filter(|c| c.how == how).map(|c| c.breaks.target.name.as_str()).collect()
}

#[test]
fn a_patch_says_what_it_removes_and_what_it_changes() {
    let at = copy("lamps");
    let patch = at.patch("signal-api", LAMPS, &at.lamps());
    // Many repositories have files with this path, so the repository is named.
    let review = at.review(&patch, Some("signal-api"));
    assert_eq!(review.repository, "signal-api");
    assert_eq!(names(&review, How::Removed), ["read_log"]);
    // The text of the patch shows that the route got a parameter that must be given.
    assert_eq!(names(&review, How::Parameters), ["dim_lamp"]);
    assert_eq!(names(&review, How::Inside), ["list_lamps"]);
    assert_eq!(review.unused.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["read_shelf"]);
    assert!(review.notes.is_empty(), "{:?}", review.notes);

    // Each one has the whole answer of `breaks`, with the uses in every repository and their proof.
    let removed = &review.changes[0].breaks;
    let uses: Vec<String> = removed.direct.iter().map(|d| format!("{} {}:{}", d.hop.at.repository, d.hop.at.file, d.hop.at.line)).collect();
    assert_eq!(uses, ["chart-ui src/lamps/LampCard.ts:28", "chart-ui src/lamps/lanterns.ts:22", "lookout-ui src/calls.ts:17", "lookout-ui src/watch.ts:13"]);
    assert!(removed.direct.iter().all(|d| !d.proof.is_empty()));

    let text = review.text(Default::default());
    let expected = "\
The change in signal-api: 1 file, 3 things that other code uses, 1 that nothing uses

REMOVED: every use breaks
  function read_log  app/lamps.py:30
    BREAKS: 4 uses in 2 repositories
      chart-ui
        src/lamps/LampCard.ts:28  lampLog calls read_log over the web
        src/lamps/lanterns.ts:22  lanternLog calls read_log over the web
      lookout-ui
        src/calls.ts:17  logOptions calls read_log over the web
        src/watch.ts:13  Watch.log calls read_log over the web
";
    assert!(text.starts_with(expected), "{text}");
    assert!(text.contains("\nPARAMETERS CHANGED: callers break\n  function dim_lamp  app/lamps.py:19\n    BREAKS: nothing that was read\n    NOT PROVEN: 1 use, look at them yourself\n"), "{text}");
    assert!(text.contains("\nCHANGED INSIDE: uses may behave differently\n  function list_lamps  app/lamps.py:14\n"), "{text}");
    assert!(text.contains("\nNOT USED by code that was read\n  function read_shelf  app/lamps.py:24\n"), "{text}");
    let proof = review.text(codemozo::breaks::Show { proof: true, all: false });
    assert!(proof.contains("route set here"), "{proof}");
}

#[test]
fn a_line_that_sets_a_field_changes_the_field_and_its_function() {
    let at = copy("field");
    let path = "app/service/berth_service.py";
    let old = at.read("berths", path);
    assert!(old.contains("        self.repository = repository\n"));
    let patch = at.patch("berths", path, &old.replace("        self.repository = repository\n", "        self.repository = repository or None\n"));
    let review = at.review(&patch, Some("berths"));
    let found: Vec<(How, &str)> = review.changes.iter().map(|c| (c.how, c.breaks.target.name.as_str())).collect();
    // The field keeps its name and gets another value, so nothing breaks by its name.
    assert_eq!(found, [(How::Inside, "BerthService.__init__"), (How::Inside, "BerthService.repository")]);
}

#[test]
fn a_patch_is_placed_whether_or_not_it_is_applied() {
    let at = copy("applied");
    let new = at.lamps();
    let patch = at.patch("signal-api", LAMPS, &new);
    let before = at.review(&patch, Some("signal-api"));

    // The working folder has the change already, and the map is of the code before it.
    std::fs::write(at.file("signal-api", LAMPS), &new).unwrap();
    let after = at.review(&patch, Some("signal-api"));
    assert!(after.notes.is_empty(), "{:?}", after.notes);
    assert_eq!(serde_json::to_value(&after).unwrap(), serde_json::to_value(&before).unwrap());

    // A file that is neither the one before nor the one after the change: the lines are not proven.
    std::fs::write(at.file("signal-api", LAMPS), format!("# moved\n{new}")).unwrap();
    let unsure = at.review(&patch, Some("signal-api"));
    assert!(unsure.notes.iter().any(|n| n.contains("app/lamps.py") && n.contains("lines may be off")), "{:?}", unsure.notes);

    // The map is made after the change: what the change removed is not in it any more.
    std::fs::write(at.file("signal-api", LAMPS), &new).unwrap();
    at.index();
    let late = at.review(&patch, Some("signal-api"));
    assert!(late.notes.iter().any(|n| n.contains("already has this change")), "{:?}", late.notes);
    assert!(names(&late, How::Removed).is_empty());
    assert_eq!(names(&late, How::FirstLine), ["dim_lamp"]);
    assert_eq!(names(&late, How::Inside), ["list_lamps"]);
}

#[test]
fn settings_columns_and_whole_files_are_changes_too() {
    let at = copy("kinds");
    // A setting with a new value
    let env = at.patch("harbor-deploy", "lantern.env", "GLOW_LEVEL=5\n");
    let review = at.review(&env, None);
    assert_eq!(review.repository, "harbor-deploy");
    let all: Vec<(&str, &str)> = review.changes.iter().chain(&[]).map(|c| (c.breaks.target.kind.as_str(), c.breaks.target.name.as_str())).collect();
    let unused: Vec<&str> = review.unused.iter().map(|t| t.name.as_str()).collect();
    assert!(all.contains(&("setting", "GLOW_LEVEL")) || unused.contains(&"GLOW_LEVEL"), "{all:?} {unused:?}");

    // A column that is dropped from the migration that makes it
    let path = "alembic/versions/0002_depth.py";
    let old = at.read("dockyard-db", path);
    let line = old.lines().nth(10).unwrap();
    assert!(line.contains("depth"), "{line}");
    let review = at.review(&at.patch("dockyard-db", path, &old.replace(&format!("{line}\n"), "")), None);
    let column = review.changes.iter().find(|c| c.breaks.target.name == "berths.depth").expect("the column");
    assert_eq!(column.how, How::Removed);
    assert!(!column.breaks.direct.is_empty());

    // A file that is deleted, and one that gets another name
    let deleted = "diff --git a/app/flares.py b/app/flares.py\ndeleted file mode 100644\n--- a/app/flares.py\n+++ /dev/null\n";
    let review = at.review(deleted, Some("signal-api"));
    assert_eq!(review.changes.len() + review.unused.len(), 1);
    let renamed = "diff --git a/app/lamps.py b/app/lanterns.py\nsimilarity index 100%\nrename from app/lamps.py\nrename to app/lanterns.py\n";
    let review = at.review(renamed, Some("signal-api"));
    let file = &review.changes[0];
    assert_eq!((file.how, file.breaks.target.kind.as_str(), file.moved_to.as_deref()), (How::Removed, "module", Some("app/lanterns.py")));
    assert!(review.text(Default::default()).contains("file app/lamps.py  now app/lanterns.py"));

    // A new file, and a file that the map does not hold
    let more = "--- /dev/null\n+++ b/app/beacons.py\n@@ -0,0 +1 @@\n+x = 1\n--- a/NOTES.md\n+++ b/NOTES.md\n@@ -1 +1 @@\n-old\n+new\n";
    let review = at.review(&format!("{deleted}{more}"), Some("signal-api"));
    assert_eq!((review.files, review.new_files.as_slice(), review.not_in_map.as_slice()), (3, &["app/beacons.py".to_string()][..], &["NOTES.md".to_string()][..]));
}

#[test]
fn the_repository_of_a_patch_is_found_or_asked_for() {
    let at = copy("where");
    let patch = at.patch("signal-api", LAMPS, &at.lamps());
    let db = store::open(&at.map()).unwrap();
    // Several repositories have `app/lamps.py` or none other: only then it must be named.
    let main = at.patch("berths", "app/main.py", "x = 1\n");
    let failed = change::review(&db, &main, None, &at.0).unwrap_err().to_string();
    assert!(failed.contains("--repository") && failed.contains("berths") && failed.contains("cargo"), "{failed}");
    // From inside the repository, it is that one.
    let inside = change::review(&db, &main, None, &at.file("berths", "app")).unwrap();
    assert_eq!(inside.repository, "berths");
    let failed = change::review(&db, &patch, Some("no-such"), &at.0).unwrap_err().to_string();
    assert!(failed.contains("no-such"), "{failed}");
    let failed = change::review(&db, "nothing here", None, &at.0).unwrap_err().to_string();
    assert!(failed.contains("no patch"), "{failed}");
}

#[test]
fn the_command_and_the_tool_give_the_same_answer() {
    let at = copy("same");
    let patch = at.patch("signal-api", LAMPS, &at.lamps());
    let file = at.0.join("change.patch");
    std::fs::write(&file, &patch).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("breaks").args(args).arg("--map").arg(at.map()).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let text = run(&["--patch", file.to_str().unwrap(), "--repository", "signal-api"]);
    assert!(text.starts_with("The change in signal-api: 1 file, 3 things that other code uses"), "{text}");
    let json: Value = serde_json::from_str(&run(&["--patch", file.to_str().unwrap(), "--repository", "signal-api", "--json"])).unwrap();
    assert_eq!(json["changes"][0]["how"], "removed");
    assert_eq!(json["changes"][0]["breaks"]["target"]["name"], "read_log");
    assert_eq!(json["map"]["stale"], false);

    let server = Server::new(at.0.clone(), None);
    let call = |arguments: Value| {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "breaks", "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        (reply["result"]["content"][0]["text"].as_str().unwrap().to_string(), reply["result"]["isError"] == true)
    };
    let (tool, failed) = call(json!({ "patch": patch, "repository": "signal-api" }));
    assert!(!failed, "{tool}");
    assert_eq!(tool, text);
    let (tool, failed) = call(json!({}));
    assert!(failed && tool.contains("`name`") && tool.contains("`patch`"), "{tool}");
}

#[test]
fn a_patch_of_codex_is_read_too() {
    let at = copy("codex");
    let patch = "*** Begin Patch\n*** Update File: app/lamps.py\n@@\n def list_lamps(room: str | None = None):\n-    return []\n+    return [room]\n*** End Patch\n";
    let review = at.review(patch, Some("signal-api"));
    assert_eq!(names(&review, How::Inside), ["list_lamps"]);
}

const ROPES: &str = "bollard_kit/ropes.py";

#[test]
fn the_text_of_a_patch_says_the_kind_of_change() {
    let at = copy("kind");
    let old = at.read("bollard-kit", ROPES);
    let new = old
        .replace("def splice(rope, turns):", "def splice(rope, turns, wax):")
        .replace("def coil(rope) -> list:", "def coil(rope) -> tuple:")
        .replace("    def __init__(self, post):", "    def __init__(self, post: str):")
        .replace("    def hold(self, rope):\n        return [self.post, rope]", "    def hold(self, rope, twice=False):\n        return [self.post, rope]")
        .replace("    def hold(self, rope):  # => overrides ::Bollard.hold", "    def hold(self, rope):  # the iron one");
    assert_eq!(new.matches("wax").count() + new.matches("tuple").count() + new.matches("post: str").count() + new.matches("twice").count() + new.matches("the iron one").count(), 5);
    let review = at.review(&at.patch("bollard-kit", ROPES, &new), Some("bollard-kit"));
    let found: Vec<(How, &str)> = review.changes.iter().map(|c| (c.how, c.breaks.target.name.as_str())).collect();
    assert_eq!(found, [(How::Parameters, "splice"), (How::Optional, "Bollard.hold")]);
    // A type hint of Python, also of what a function gives back, and a comment change nothing
    // that a use can see.
    let quiet: Vec<&str> = review.no_effect.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(quiet, ["coil", "Bollard.__init__", "IronBollard.hold"]);

    // Each one is asked about with its kind: a new parameter breaks the callers only.
    let splice = &review.changes[0].breaks;
    let uses: Vec<String> = splice.direct.iter().map(|d| format!("{} {}:{}", d.hop.at.repository, d.hop.at.file, d.hop.at.line)).collect();
    assert_eq!(uses, ["bollard-app app/yard.py:5", "bollard-kit tests/test_ropes.py:5"]);
    assert_eq!(splice.spared.len(), 2);
    // A parameter that may be left out breaks no caller.
    let hold = &review.changes[1].breaks;
    assert!(hold.direct.is_empty() && hold.spared.iter().any(|s| s.differs && s.hop.at.name == "moor"));

    let text = review.text(Default::default());
    assert!(text.contains("\nPARAMETERS CHANGED: callers break\n  function splice  bollard_kit/ropes.py:2\n    BREAKS: 1 use in 1 repository\n      bollard-app\n        app/yard.py:5  tie calls splice\n    KEEPS WORKING: 1 other use\n"), "{text}");
    assert!(text.contains("\nNEW PARAMETER THAT MAY BE LEFT OUT: callers keep working\n  method Bollard.hold  bollard_kit/ropes.py:14\n    BREAKS: nothing\n    RUNS IT: 1 use in 1 repository\n"), "{text}");
    assert!(text.contains("\nNOTHING THAT A USE CAN SEE: a comment, spacing, a type hint that is not checked, or a keyword\n  function coil  bollard_kit/ropes.py:6\n  method Bollard.__init__  bollard_kit/ropes.py:11\n"), "{text}");
}

#[test]
fn a_language_that_checks_types_says_when_another_type_is_given_back() {
    let at = copy("gives");
    let old = at.read("lookout-ui", "src/watch.ts");
    let new = old.replace("function signals(): SignalsApi {", "function signals(): LampsApi {");
    assert_ne!(old, new);
    let review = at.review(&at.patch("lookout-ui", "src/watch.ts", &new), Some("lookout-ui"));
    let found: Vec<(How, &str)> = review.changes.iter().map(|c| (c.how, c.breaks.target.name.as_str())).collect();
    assert_eq!(found, [(How::Returns, "signals")]);
    // The map does not say what a caller does with the answer, so no caller is listed as broken.
    let lamp = &review.changes[0].breaks;
    assert!(lamp.direct.is_empty() && !lamp.not_proven.is_empty());
    let text = review.text(Default::default());
    assert!(text.contains("\nGIVES BACK ANOTHER TYPE: what reads it may break\n  function signals  src/watch.ts:38\n"), "{text}");
}

#[test]
fn several_declarations_in_the_place_of_one_are_not_compared() {
    let at = copy("several");
    let old = at.read("bollard-kit", ROPES);
    let new = old.replace(
        "def splice(rope, turns):",
        "@overload\ndef splice(rope: str, turns: int, wax: bool) -> str:\n    ...\n\n\ndef splice(rope: str, turns: int):",
    );
    assert_ne!(old, new);
    let review = at.review(&at.patch("bollard-kit", ROPES, &new), Some("bollard-kit"));
    let found: Vec<(How, &str)> = review.changes.iter().map(|c| (c.how, c.breaks.target.name.as_str())).collect();
    assert_eq!(found, [(How::FirstLine, "splice")]);
}

#[test]
fn a_new_name_on_the_first_line_breaks_every_use() {
    let at = copy("renamed");
    let path = "app/yard.py";
    let old = at.read("bollard-app", path);
    let review = at.review(&at.patch("bollard-app", path, &old.replace("def tie(rope):", "def knot(rope):")), Some("bollard-app"));
    let found: Vec<(How, &str)> = review.changes.iter().map(|c| (c.how, c.breaks.target.name.as_str())).collect();
    assert_eq!(found, [(How::Renamed, "tie")]);
    assert_eq!(review.changes[0].breaks.direct.len(), 4);
    assert!(review.text(Default::default()).contains("\nNEW NAME: every use breaks\n  function tie  app/yard.py:4\n    BREAKS: 2 uses in 1 repository\n"));
}
