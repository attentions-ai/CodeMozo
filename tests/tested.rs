//! The tests that reach a change, in the invented harbor. CodeMozo lists them, with the command
//! that the repository's own files give for them, and never runs one.

use codemozo::breaks::{Breaks, Change, Graph};
use codemozo::mcp::Server;
use codemozo::{index, store, tested};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of the invented harbor with its map next to it, so that the map says where the code is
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
    let folder = std::env::temp_dir().join(format!("codemozo-tested-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor"), &folder.join("code"));
    let at = Copy(folder);
    index::run(&[at.0.join("code")], "", &at.map(), &at.0.join("codemozo.answers.toml"), true, None).unwrap();
    at
}

impl Copy {
    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn ask(&self, name: &str, change: Option<Change>) -> Breaks {
        let db = store::open(&self.map()).unwrap();
        let graph = Graph::load(&db).unwrap();
        let found = graph.find(name);
        assert_eq!(found.len(), 1, "{name}");
        let mut answer = graph.breaks_by(&db, found[0], change).unwrap();
        tested::commands(&db, &mut answer.tests);
        answer
    }
}

/// `repository file:line name reach distance sureness`
fn listed(answer: &Breaks) -> Vec<String> {
    let line = |t: &codemozo::breaks::Test| format!("{} {}:{} {} {} {} {}", t.repository, t.file, t.line, t.name, t.reach, t.distance, t.sureness);
    answer.tests.iter().map(line).collect()
}

#[test]
fn tests_that_call_it_come_first_and_then_tests_that_reach_it_through_other_code() {
    let at = copy("reach");
    let answer = at.ask("bollard-app/app/yard.py::tie", None);
    assert_eq!(listed(&answer), ["bollard-app tests/test_yard.py:5 test_tie direct 1 certain", "bollard-app tests/test_posts.py:9 test_read_post indirect 2 certain"]);
    // How each one reaches the change
    assert_eq!(answer.tests[0].through, ["test_tie", "tie"]);
    assert_eq!(answer.tests[1].through, ["test_read_post", "read_post", "tie"]);
    // In every repository
    let answer = at.ask("splice", Some(Change::Parameters));
    let tests = [
        "bollard-kit tests/test_ropes.py:5 test_splice direct 1 certain",
        "bollard-app tests/test_yard.py:5 test_tie indirect 2 certain",
        "bollard-app tests/test_posts.py:9 test_read_post indirect 3 certain",
    ];
    assert_eq!(listed(&answer), tests);
    // A change inside breaks nothing, and the same tests reach it.
    assert_eq!(listed(&at.ask("splice", Some(Change::Body))), tests);
    // A new path of a route is reached only by the test that calls it over the web.
    assert_eq!(listed(&at.ask("read_post", Some(Change::Route))), ["bollard-app tests/test_posts.py:9 test_read_post direct 1 certain"]);
}

#[test]
fn a_test_at_the_top_of_its_file_is_the_file() {
    let at = copy("top");
    // The checks of a page are in functions without a name, so the file itself is the test.
    let answer = at.ask("pier-web/src/services/berth.service.ts::BerthService.dock", None);
    assert_eq!(listed(&answer), ["pier-web src/tests/berth.spec.ts:18  direct 1 likely"]);
    assert_eq!(answer.tests[0].through, ["the top of the file", "BerthService.dock"]);
    // A file of tests that only imports it is listed once, and not when a test of the file is.
    let answer = at.ask("bollard-app/app/yard.py::tie", None);
    assert!(answer.tests.iter().all(|t| !t.name.is_empty()));
}

#[test]
fn the_command_of_a_test_comes_from_the_files_of_its_repository() {
    let at = copy("command");
    let answer = at.ask("splice", None);
    let commands = |file: &str| -> Vec<String> {
        let test = answer.tests.iter().find(|t| t.file == file).unwrap();
        test.commands.iter().map(|c| format!("{} | {}:{} | {}", c.run, c.file, c.line, c.words)).collect()
    };
    // The yard has a Makefile with a task that runs pytest on the folder of the tests.
    assert_eq!(commands("tests/test_yard.py"), ["make test | Makefile:5 | pytest tests"]);
    // The kit has no file that says how its tests are run.
    assert!(commands("tests/test_ropes.py").is_empty());
    let text = answer.tests_text(false);
    let expected = "\
TESTS that reach it: 3. CodeMozo lists them and never runs them
  bollard-kit
    tests/test_ropes.py:5  test_splice calls splice
  bollard-app
    tests/test_yard.py:5  test_tie -> tie -> splice
    tests/test_posts.py:9  test_read_post -> read_post -> tie -> splice
    run with: `make test`  (Makefile:5: pytest tests)
";
    assert_eq!(text, expected);
    // Nothing reaches it
    let none = at.ask("bollard-kit/bollard_kit/ropes.py::coil", None);
    assert!(none.tests.is_empty());
    assert_eq!(none.tests_text(false), "TESTS that reach it: none that was read\n");
}

#[test]
fn a_command_is_of_a_test_only_when_it_can_run_that_test() {
    use codemozo::tested::runs_test;
    let words = |text: &str| -> Vec<String> { text.split(' ').map(str::to_string).collect() };
    // The folder of the command, the words of its program, and the path of the test
    assert!(runs_test("", &words("pytest tests"), "tests/test_yard.py"));
    assert!(runs_test("", &words("uv run pytest"), "tests/test_yard.py"));
    assert!(runs_test("", &words("python -m pytest -x tests/test_yard.py"), "tests/test_yard.py"));
    // Another folder of tests, another language, and a tool that runs no tests
    assert!(!runs_test("", &words("pytest tests/slow"), "tests/test_yard.py"));
    assert!(!runs_test("", &words("pytest tests"), "src/yard.test.ts"));
    assert!(!runs_test("", &words("ruff check ."), "tests/test_yard.py"));
    // A command runs in the folder of its file.
    assert!(runs_test("web", &words("vitest run"), "web/src/yard.test.ts"));
    assert!(!runs_test("web", &words("vitest run"), "desk/src/yard.test.ts"));
    assert!(runs_test("", &words("go test ./..."), "yard/yard_test.go"));
    assert!(runs_test("", &words("npm test"), "test/yard.js"));
    assert!(runs_test("", &words("./gradlew clean test"), "src/test/java/harbor/YardTest.java"));
}

#[test]
fn the_command_and_the_tool_list_the_same_tests() {
    let at = copy("same");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("tests").args(args).arg("--map").arg(at.map()).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let text = run(&["splice", "--change", "parameters"]);
    assert!(text.starts_with("splice\n  function in bollard-kit/bollard_kit/ropes.py:2\n  the change: new or changed parameters\n\nTESTS that reach it: 3."), "{text}");
    assert!(text.contains("run with: `make test`"), "{text}");
    let json: Value = serde_json::from_str(&run(&["splice", "--json"])).unwrap();
    assert_eq!(json["tests"][1]["name"], "test_tie");
    assert_eq!(json["tests"][1]["commands"][0]["run"], "make test");
    assert_eq!(json["map"]["stale"], false);

    let server = Server::new(at.0.clone(), None);
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "breaks", "arguments": { "name": "splice", "change": "parameters", "tests": true } } });
    let reply = server.reply(&call.to_string()).unwrap();
    let tool = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(tool.contains("BREAKS: every caller") && tool.ends_with(text.split_once("\n\n").unwrap().1), "{tool}");

    // The tool `tests` gives the answer of the command, as text and as JSON, for a name and for a patch.
    let ask = |arguments: Value| {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "tests", "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    };
    assert_eq!(ask(json!({ "name": "splice", "change": "parameters" })), text);
    assert_eq!(ask(json!({ "name": "splice" })), run(&["splice"]));
    let from_tool: Value = serde_json::from_str(&ask(json!({ "name": "splice", "json": true }))).unwrap();
    assert_eq!(from_tool, json);
    let patch = "--- a/bollard_kit/ropes.py\n+++ b/bollard_kit/ropes.py\n@@ -2,2 +2,2 @@\n-def splice(rope, turns):\n+def splice(rope, turns, knots):\n     return rope * turns\n";
    let file = at.0.join("change.patch");
    std::fs::write(&file, patch).unwrap();
    let of_patch = run(&["--patch", file.to_str().unwrap(), "--repository", "bollard-kit"]);
    assert!(of_patch.contains("TESTS that reach it: 3."), "{of_patch}");
    assert_eq!(ask(json!({ "patch": patch, "repository": "bollard-kit" })), of_patch);
    // A name that means nothing fails, and neither a name nor a patch does too.
    let fails = |arguments: Value| {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "tests", "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    };
    assert!(fails(json!({ "name": "no_such_rope" })).contains("no_such_rope"));
    assert!(fails(json!({})).contains("give `name`"));
}

#[test]
fn go_and_rust_keep_tests_beside_the_code() {
    let at = copy("beside");
    // Go: a file named `_test.go` in the folder of the code is a file of tests.
    let answer = at.ask("rope-kit/knot/knot.go::Bowline", None);
    assert_eq!(listed(&answer), ["rope-kit knot/knot_test.go:7 TestBowline direct 1 certain"]);
    // Its use there is one in a test, and uses in other files are not.
    assert!(answer.direct.iter().all(|d| d.hop.at.is_test == (d.hop.at.file == "knot/knot_test.go")));
    // Rust: a module under `#[cfg(test)]` is test code, and the rest of its file is not.
    let answer = at.ask("keel-kit/src/hull.rs::Hull.seal", None);
    assert_eq!(listed(&answer), ["keel-kit src/hull.rs:39 tests.a_hull_with_depth_floats indirect 2 likely"]);
    let answer = at.ask("keel-kit/src/hull.rs::Hull.launch", None);
    assert_eq!(listed(&answer), ["keel-kit src/hull.rs:39 tests.a_hull_with_depth_floats direct 1 certain"]);
    // Rust: a module of tests in a file of its own, as `#[cfg(test)] mod tests;`, is a file of tests,
    // and so is a file that it takes in with `mod`.
    let answer = at.ask("keel-kit/src/knot.rs::Knot.tie", None);
    assert!(listed(&answer).contains(&"keel-kit src/knot/tests.rs:7 a_bow_is_tied direct 1 certain".to_string()), "{:?}", listed(&answer));
    assert!(answer.direct.iter().all(|d| d.hop.at.is_test == (d.hop.at.file == "src/knot/tests.rs")));
    let answer = at.ask("keel-kit/src/knot/tests/ropes.rs::tied", None);
    assert_eq!(listed(&answer), ["keel-kit src/knot/tests.rs:8 a_bow_is_tied direct 1 certain"]);
    // Rust: a function marked `#[test]` outside a module of tests is test code, and the function
    // after it is not.
    let answer = at.ask("keel-kit/src/timing.rs::timed", None);
    assert_eq!(listed(&answer), ["keel-kit src/timing.rs:17 timing_counts_one_tick direct 1 certain"]);
    assert!(answer.direct.iter().any(|d| !d.hop.at.is_test && d.hop.at.file == "src/timing.rs"));
    let db = store::open(&at.map()).unwrap();
    let marked = |name: &str| -> i64 {
        db.query_row("SELECT count(*) FROM test_symbol t JOIN symbol s ON s.id = t.symbol WHERE s.name = ?1", [name], |r| r.get(0)).unwrap()
    };
    assert_eq!((marked("timing_counts_one_tick"), marked("one_tick"), marked("timed")), (1, 0, 0));
    let is_test = |path: &str| -> i64 { db.query_row("SELECT is_test FROM file WHERE path = ?1", [path], |r| r.get(0)).unwrap() };
    assert_eq!((is_test("src/knot/tests.rs"), is_test("src/knot/tests/ropes.rs"), is_test("src/knot.rs"), is_test("src/timing.rs")), (1, 1, 0, 0));
    // `go test` and `cargo test` are commands of such tests.
    assert!(codemozo::tested::runs_test("", &["go".to_string(), "test".to_string(), "./...".to_string()], "knot/knot_test.go"));
    assert!(codemozo::tested::runs_test("", &["cargo".to_string(), "test".to_string()], "src/hull.rs"));
}
