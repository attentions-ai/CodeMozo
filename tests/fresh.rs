//! When the code changed since the map was made, every answer says so, and `status` says what the
//! map holds and how far to trust it.

use codemozo::hook::hook;
use codemozo::mcp::Server;
use codemozo::{fresh, index, status, store};
use serde_json::{Value, json};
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

const REPOSITORIES: [&str; 5] = ["berths", "cargo", "harbor-kit", "signal-api", "harbor-deploy"];

fn copy(test: &str) -> Copy {
    let folder = std::env::temp_dir().join(format!("codemozo-fresh-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    for repo in REPOSITORIES {
        copy_all(&harbor.join(repo), &folder.join("code").join(repo));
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

    fn check(&self) -> fresh::Fresh {
        fresh::check(&store::open(&self.map()).unwrap())
    }

    /// The text of a tool of the MCP server
    fn tool(&self, tool: &str, arguments: Value) -> String {
        let server = Server::new(self.0.clone(), None);
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
        let reply = server.reply(&call.to_string()).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    }

    /// What a hook adds for one event
    fn hook(&self, event: Value) -> String {
        let out: Value = serde_json::from_str(&hook(&event.to_string(), Some(&self.map())).unwrap()).unwrap();
        out["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string()
    }

    /// What the command prints
    fn command(&self, args: &[&str]) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).args(args).arg("--map").arg(self.map()).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    /// Three changes: one file edited, one new, one deleted
    fn change(&self) {
        let routes = self.code().join("berths/app/routes/berth_routes.py");
        let text = std::fs::read_to_string(&routes).unwrap();
        std::fs::write(&routes, format!("{text}\n\ndef moor():\n    return 1\n")).unwrap();
        std::fs::write(self.code().join("cargo/app/crane.py"), "def lift():\n    return 2\n").unwrap();
        std::fs::remove_file(self.code().join("signal-api/app/flares.py")).unwrap();
    }
}

const OLDER: &str = "The map is older than the code: 1 file changed, 1 new file, 1 deleted file in berths, cargo, signal-api.";

#[test]
fn a_map_as_new_as_the_code_gives_no_warning() {
    let at = copy("new");
    let fresh = at.check();
    assert!(fresh.known && !fresh.stale && fresh.made_at.is_some(), "{fresh:?}");
    assert_eq!(fresh.warning("Run `codemozo index` again"), None);
    for text in [at.tool("breaks", json!({ "name": "book_berth" })), at.tool("find", json!({ "name": "book_berth" })), at.command(&["breaks", "book_berth"])] {
        assert!(!text.contains("older than the code"), "{text}");
    }
    assert!(at.tool("status", json!({})).contains("The code did not change since then"));
}

#[test]
fn every_answer_says_when_the_code_changed() {
    let at = copy("changed");
    at.change();
    let fresh = at.check();
    assert!(fresh.stale, "{fresh:?}");
    assert_eq!(fresh.counts(), (1, 1, 1));
    let repos: Vec<&str> = fresh.repositories.iter().map(|r| r.repository.as_str()).collect();
    assert_eq!(repos, ["berths", "cargo", "signal-api"]);
    assert_eq!(fresh.files, ["berths/app/routes/berth_routes.py", "cargo/app/crane.py", "signal-api/app/flares.py"]);

    // The tools of the assistant
    let again = "Run the `index` tool again, or this answer is about the old code.";
    for (tool, arguments) in [("breaks", json!({ "name": "book_berth" })), ("find", json!({ "name": "book_berth" })), ("status", json!({}))] {
        let text = at.tool(tool, arguments);
        assert!(text.contains(OLDER) && text.contains(again), "{tool}: {text}");
    }
    for (tool, arguments) in [("breaks", json!({ "name": "book_berth", "json": true })), ("links", json!({ "limit": 1 })), ("questions", json!({}))] {
        let answer: Value = serde_json::from_str(&at.tool(tool, arguments)).unwrap();
        assert!(answer["map"]["stale"] == true && answer["map"]["warning"].as_str().unwrap().starts_with(OLDER), "{tool}: {answer}");
    }

    // The hooks
    let start = at.hook(json!({ "hook_event_name": "SessionStart", "cwd": at.0 }));
    assert!(start.contains(OLDER), "{start}");
    let models = at.code().join("berths/app/models.py");
    let edit = json!({
        "hook_event_name": "PreToolUse", "cwd": at.0, "tool_name": "Write",
        "tool_input": { "file_path": models, "content": "" },
    });
    let before_edit = at.hook(edit);
    assert!(before_edit.contains(OLDER), "{before_edit}");

    // The command
    let text = at.command(&["breaks", "book_berth"]);
    assert!(text.starts_with(OLDER) && text.contains("Run `codemozo index` again"), "{text}");
    let answer: Value = serde_json::from_str(&at.command(&["breaks", "book_berth", "--json"])).unwrap();
    assert_eq!(answer["map"]["stale"], true);
    assert_eq!(answer["map"]["repositories"][0], json!({ "repository": "berths", "changed": 1, "new": 0, "deleted": 0 }));

    // After the map is made again, nothing is said.
    at.index();
    assert!(!at.check().stale);
    assert!(!at.command(&["breaks", "book_berth"]).contains("older than the code"));
}

#[test]
fn a_file_that_was_only_written_again_is_no_change() {
    let at = copy("touched");
    let routes = at.code().join("berths/app/routes/berth_routes.py");
    let text = std::fs::read_to_string(&routes).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&routes, &text).unwrap();
    assert!(!at.check().stale);
    // A file that the map does not depend on is no change either.
    std::fs::write(at.code().join("berths/NOTES.md"), "Mooring is on the east side.\n").unwrap();
    assert!(!at.check().stale);
    // The same size with other text is a change.
    std::fs::write(&routes, text.replacen("book", "bank", 1)).unwrap();
    assert_eq!(at.check().counts(), (1, 0, 0));
}

#[test]
fn a_new_repository_and_a_new_answer_are_changes() {
    let at = copy("more");
    std::fs::create_dir_all(at.code().join("gangway")).unwrap();
    std::fs::write(at.code().join("gangway/plank.py"), "def lower():\n    return 0\n").unwrap();
    let fresh = at.check();
    assert_eq!(fresh.new_repositories, ["gangway"]);
    assert!(fresh.warning("x").unwrap().contains("1 new repository not read: gangway"), "{fresh:?}");
    at.index();
    assert!(!at.check().stale);

    std::fs::write(at.0.join("codemozo.answers.toml"), "[cargo]\npapers_url = \"outside\"\n").unwrap();
    let fresh = at.check();
    assert!(fresh.stale && fresh.answers_changed, "{fresh:?}");
    assert!(fresh.warning("x").unwrap().contains("the answers changed"));

    std::fs::remove_dir_all(at.code().join("gangway")).unwrap();
    assert_eq!(at.check().gone_repositories, ["gangway"]);
}

#[test]
fn index_with_no_folder_reads_the_same_folders_again() {
    let at = copy("again");
    at.change();
    let text = at.command(&["index"]);
    assert!(text.contains("5 repositories") && text.contains("were not read again, 2 were read"), "{text}");
    assert!(!at.check().stale);

    // A map of a folder that was named from the working folder still finds the code from elsewhere.
    let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).args(["index", "code", "--map", "near.db"]).current_dir(&at.0).output().unwrap();
    assert!(out.status.success());
    let fresh = fresh::check(&store::open(&at.0.join("near.db")).unwrap());
    assert!(fresh.known && !fresh.stale && fresh.gone_repositories.is_empty(), "{fresh:?}");
}

#[test]
fn status_says_how_far_to_trust_the_map() {
    let at = copy("status");
    let status = status::status(&at.map(), &at.0.join("codemozo.answers.toml")).unwrap();
    assert_eq!(status.repositories, ["berths", "cargo", "harbor-deploy", "harbor-kit", "signal-api"]);
    let kinds: Vec<(&str, usize)> = status.kinds.iter().map(|k| (k.name.as_str(), k.count)).collect();
    assert_eq!(kinds[0].0, "Python");
    assert!(kinds.contains(&("Docker Compose", 1)) && kinds.contains(&("OpenAPI", 2)), "{kinds:?}");
    assert_eq!(kinds.iter().map(|k| k.1).sum::<usize>(), status.files);
    assert_eq!(status.links.certain + status.links.likely, status.links.all);
    assert!(status.links.likely > 0 && status.links.between > 0);
    assert_eq!(status.links.kinds.iter().map(|k| k.count).sum::<usize>(), status.links.all);
    assert!(status.unresolved.all > 0 && status.unresolved.reasons.len() <= 5);
    assert!(status.unresolved.reasons.windows(2).all(|pair| pair[0].count >= pair[1].count));
    let open = status.questions.addresses + status.questions.databases;
    assert!(open > 0);

    // The command, the tool and the JSON say the same.
    let text = at.command(&["status"]);
    let l = &status.links;
    assert!(text.contains("Made less than a minute ago by codemozo"), "{text}");
    assert!(text.contains("The code did not change since then"), "{text}");
    assert!(text.contains("5 repositories: berths, cargo, harbor-deploy, harbor-kit, signal-api"), "{text}");
    assert!(text.contains(&format!("{} files: Python ", status.files)), "{text}");
    assert!(text.contains(&format!("{} links: {} certain, {} likely, {} between repositories", l.all, l.certain, l.likely, l.between)), "{text}");
    assert!(text.contains(&format!("{} unresolved uses", status.unresolved.all)), "{text}");
    assert!(text.contains(" not in the code. If you know them, run `codemozo ask`"), "{text}");
    assert!(text.lines().count() < 20, "{text}");
    let tool = at.tool("status", json!({}));
    assert_eq!(tool.replace("The `questions` tool lists them", "If you know them, run `codemozo ask`"), text);
    let json: Value = serde_json::from_str(&at.command(&["status", "--json"])).unwrap();
    assert_eq!(json["links"]["likely"], l.likely);
    assert_eq!(json["fresh"]["stale"], false);
    assert_eq!(serde_json::from_str::<Value>(&at.tool("status", json!({ "json": true }))).unwrap()["files"], status.files);

    // An answer takes its question off the count.
    let asked = store::questions(&store::open(&at.map()).unwrap()).unwrap();
    let first = &asked[0];
    std::fs::write(at.0.join("codemozo.answers.toml"), format!("[{}]\n{} = \"outside\"\n", first.repository, first.name)).unwrap();
    let after = status::status(&at.map(), &at.0.join("codemozo.answers.toml")).unwrap();
    assert_eq!(after.questions.addresses + after.questions.databases + 1, open);
}
