//! One answer with what an assistant needs before it edits, inside a limit of size. The code is
//! the invented harbor.

use codemozo::breaks::Change;
use codemozo::context::{self, Ask, Context};
use codemozo::mcp::Server;
use codemozo::{index, store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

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
    let folder = std::env::temp_dir().join(format!("codemozo-context-{test}-{}", std::process::id()));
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

    fn ask(&self, ask: Ask) -> Context {
        context::context(&store::open(&self.map()).unwrap(), &Ask { here: &self.0, ..ask }, "Run `codemozo index` again").unwrap()
    }
}

/// Where each of these is in a text, which must have them all, in this order
fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..].find(part).unwrap_or_else(|| panic!("`{part}` is not there, or not in its place:\n{text}"));
        from += at + part.len();
    }
}

#[test]
fn one_answer_holds_the_definition_the_uses_the_tests_and_what_is_not_proven() {
    let at = copy("whole");
    let answer = at.ask(Ask { name: Some("splice"), change: Some(Change::Parameters), task: Some("give splice a wax parameter"), ..Ask::default() });
    let text = &answer.text;
    in_order(text, &[
        "splice\n  function in bollard-kit/bollard_kit/ropes.py:2-3\n  the change: new or changed parameters\n  the task: give splice a wax parameter\n",
        "\nDEFINITION  bollard-kit/bollard_kit/ropes.py:2-3\n    2  def splice(rope, turns):\n    3      return rope * turns\n",
        "\nBREAKS: every caller must pass the parameters as they are now\n  1 use in 1 repository\n",
        "bollard-app/app/yard.py:5  tie calls splice\n    4  def tie(rope):\n    5      return splice(rope, 2)",
        "\nKEEPS WORKING: 1 use that names it and does not call it\n",
        "\nREACHED THROUGH THESE: 2 places in 1 repository may behave differently\n",
        "\nTESTS that reach it: 3. CodeMozo lists them and never runs them\n",
        "bollard-kit/tests/test_ropes.py:5  test_splice calls splice\n",
        "bollard-app/tests/test_yard.py:5  test_tie -> tie -> splice\n",
        "run with: `make test`  (bollard-app/Makefile:5: pytest tests)\n",
        "\nNOT PROVEN: the map cannot tell, so look at these yourself\n",
        "bollard-app/app/yard.py:10  plan uses `splice`: passes it on",
        "\nMAP: as new as the code\n",
        "\nAbout ",
    ]);
    // The count is of the text itself, at four characters a token.
    assert_eq!(answer.characters, text.chars().count());
    assert_eq!(answer.tokens, answer.characters.div_ceil(4));
    assert!(text.ends_with(&format!("About {} tokens: {} characters, counted as 4 to a token. The limit is {}.\n", answer.tokens, answer.characters, answer.limit)), "{text}");
    assert!(answer.tokens <= answer.limit && answer.limit == 4000 && answer.left_out.is_empty());
    // Nothing is said twice: no place, and no line of code.
    let mut lines: Vec<&str> = text.lines().filter(|l| l.contains(".py:") || l.trim_start().starts_with(|c: char| c.is_ascii_digit())).collect();
    let all = lines.len();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines.len(), all, "{text}");
    // Every place that is shown is listed, for a program.
    let places: Vec<String> = answer.places.iter().map(|p| format!("{} {}/{}:{}", p.part, p.repository, p.file, p.line)).collect();
    assert!(places.contains(&"definition bollard-kit/bollard_kit/ropes.py:2".to_string()), "{places:?}");
    assert!(places.contains(&"breaks bollard-app/app/yard.py:5".to_string()), "{places:?}");
    assert!(places.contains(&"test bollard-app/tests/test_yard.py:5".to_string()), "{places:?}");
    assert!(places.contains(&"not_proven bollard-app/app/yard.py:10".to_string()), "{places:?}");
}

#[test]
fn a_small_limit_cuts_from_the_end_and_says_what_was_cut() {
    let at = copy("limit");
    let whole = at.ask(Ask { name: Some("cargo/app/config.py::settings"), ..Ask::default() });
    assert!(whole.left_out.is_empty() && whole.tokens > 700, "{}", whole.tokens);
    for limit in [300, 450, 700] {
        let answer = at.ask(Ask { name: Some("cargo/app/config.py::settings"), limit, ..Ask::default() });
        assert!(answer.tokens <= limit, "{} > {limit}\n{}", answer.tokens, answer.text);
        assert_eq!(answer.characters, answer.text.chars().count());
        // The definition comes first and stays. What is cut is counted.
        in_order(&answer.text, &["\nDEFINITION  cargo/app/config.py:", "\nLEFT OUT to fit the limit: ", "\nAbout "]);
        assert!(!answer.left_out.is_empty());
        assert!(answer.text.len() < whole.text.len());
    }
    // More room shows more places, and never fewer.
    let small = at.ask(Ask { name: Some("cargo/app/config.py::settings"), limit: 300, ..Ask::default() });
    let large = at.ask(Ask { name: Some("cargo/app/config.py::settings"), limit: 700, ..Ask::default() });
    assert!(small.places.len() < large.places.len() && large.places.len() < whole.places.len());
    assert!(small.places.iter().all(|p| large.places.contains(p)));
    // The uses that are left out are counted.
    let uses = small.left_out.iter().find(|l| l.what == "uses").expect("uses are left out");
    assert_eq!(uses.count + small.places.iter().filter(|p| p.part == "breaks").count(), whole.places.iter().filter(|p| p.part == "breaks").count());
}

#[test]
fn a_file_and_line_a_patch_and_the_task_say_what_is_asked() {
    let at = copy("ways");
    // A line of a file is the smallest thing around it.
    let answer = at.ask(Ask { name: Some("bollard-app/app/yard.py:5"), ..Ask::default() });
    assert!(answer.text.starts_with("tie\n  function in bollard-app/app/yard.py:4-5\n"), "{}", answer.text);
    // The task says the kind of change when nothing else does, and the answer says so.
    let answer = at.ask(Ask { name: Some("splice"), task: Some("rename splice to join"), ..Ask::default() });
    in_order(&answer.text, &["  the change: a new name (read from the task)\n", "\nBREAKS: every use names it\n  3 uses in 1 repository\n"]);
    let answer = at.ask(Ask { name: Some("splice"), task: Some("make it quicker"), ..Ask::default() });
    assert!(!answer.text.contains("the change:") && answer.text.contains("\nDIRECT: can break when the name or the parameters change\n"), "{}", answer.text);

    // A patch: what it changes, by kind, and what each breaks.
    let path = "bollard_kit/ropes.py";
    let old = std::fs::read_to_string(at.0.join("code/bollard-kit").join(path)).unwrap();
    let changed = at.0.join("changed");
    std::fs::write(&changed, old.replace("def splice(rope, turns):", "def splice(rope, turns, wax):")).unwrap();
    let out = Command::new("diff").args(["-u", "--label", &format!("a/{path}"), "--label", &format!("b/{path}")]).arg(at.0.join("code/bollard-kit").join(path)).arg(&changed).output().unwrap();
    let patch = String::from_utf8(out.stdout).unwrap();
    let answer = at.ask(Ask { patch: Some(&patch), repository: Some("bollard-kit"), ..Ask::default() });
    in_order(&answer.text, &[
        "The change in bollard-kit: 1 file, 1 thing that other code uses\n",
        "\nPARAMETERS CHANGED: callers break\n  function splice  bollard-kit/bollard_kit/ropes.py:2\n",
        "bollard-app/app/yard.py:5  tie calls splice\n    4  def tie(rope):\n",
        "\nTESTS that reach it: 3.",
        "\nNOT PROVEN",
        "\nMAP: ",
    ]);
}

#[test]
fn what_is_tied_to_it_and_an_old_map_are_said() {
    let at = copy("tied");
    // The route serves an operation of a contract.
    let answer = at.ask(Ask { name: Some("signal-api/app/lamps.py::read_lamp"), ..Ask::default() });
    in_order(&answer.text, &["\nTIED TO IT\n", "serves GET /lamps/{lampId}  signal-api/openapi.yaml:"]);
    // SQL in a function uses a column.
    let answer = at.ask(Ask { name: Some("night-jobs/jobs/crew/app/roster.py::move"), ..Ask::default() });
    in_order(&answer.text, &["\nTIED TO IT\n", "uses the column Sailor.berth_code  "]);
    // What the definition uses and the map could not resolve
    let answer = at.ask(Ask { name: Some("cargo/app/clients/web_calls.py::stamp_papers"), ..Ask::default() });
    in_order(&answer.text, &["\nNOT PROVEN", "inside it, cargo/app/clients/web_calls.py:35 uses `PUT /papers/{}/stamp`: "]);

    // The code changes after the map was made.
    let file = at.0.join("code/bollard-kit/bollard_kit/ropes.py");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("# a new first line\n{text}")).unwrap();
    let answer = at.ask(Ask { name: Some("splice"), ..Ask::default() });
    in_order(&answer.text, &["\nDEFINITION  bollard-kit/bollard_kit/ropes.py:2-3\n  this file changed after the map was made, so the lines may be off\n", "\nMAP: The map is older than the code: 1 file changed in bollard-kit."]);
}

#[test]
fn the_command_and_the_tool_give_the_same_context() {
    let at = copy("same");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("context").args(args).arg("--map").arg(at.map()).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let text = run(&["splice", "--change", "parameters", "--limit", "600"]);
    assert!(text.starts_with("splice\n  function in bollard-kit/bollard_kit/ropes.py:2-3\n"), "{text}");
    let json: Value = serde_json::from_str(&run(&["splice", "--change", "parameters", "--limit", "600", "--json"])).unwrap();
    assert_eq!(json["text"], text.as_str());
    assert_eq!(json["limit"], 600);
    assert!(json["tokens"].as_u64().unwrap() <= 600);
    assert_eq!(json["map"]["stale"], false);

    let server = Server::new(at.0.clone(), None);
    let call = |arguments: Value| {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "context", "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        (reply["result"]["content"][0]["text"].as_str().unwrap().to_string(), reply["result"]["isError"] == true)
    };
    let (tool, failed) = call(json!({ "name": "splice", "change": "parameters", "limit": 600 }));
    assert!(!failed, "{tool}");
    assert_eq!(tool, text.replace("Run `codemozo index` again", "Run the `index` tool again"));
    // A name that means several things is asked for again, and nothing is guessed.
    let (tool, failed) = call(json!({ "name": "BerthService.get" }));
    assert!(failed && tool.contains("can be any of these") && tool.contains("berths/app/service/berth_service.py::BerthService.get"), "{tool}");
    let (tool, failed) = call(json!({}));
    assert!(failed && tool.contains("`name`") && tool.contains("`patch`"), "{tool}");

    // It is the first tool that an assistant sees, and says when to use it.
    let reply = server.reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string()).unwrap();
    let first = &reply["result"]["tools"][0];
    assert_eq!(first["name"], "context");
    assert!(first["description"].as_str().unwrap().contains("Call it once, before you edit"));
    // The check after the edit comes next.
    assert_eq!(reply["result"]["tools"][1]["name"], "check");

    // Without the lines of code each place is one line, and that is what an assistant gets.
    let (short, long) = (run(&["splice"]), run(&["splice", "--code"]));
    assert!(long.contains("def splice(") && !short.contains("def splice("), "{short}");
    assert!(short.contains("\nDEFINITION  bollard-kit/bollard_kit/ropes.py:2-3\n") && short.contains("The limit is 1500.") && long.contains("The limit is 4000."), "{short}");
    assert!(short.len() < long.len(), "{} and {}", short.len(), long.len());
    let (tool, _) = call(json!({ "name": "splice" }));
    assert_eq!(tool, short.replace("Run `codemozo index` again", "Run the `index` tool again"));
    let (tool, _) = call(json!({ "name": "splice", "code": true }));
    assert_eq!(tool, long.replace("Run `codemozo index` again", "Run the `index` tool again"));
}
