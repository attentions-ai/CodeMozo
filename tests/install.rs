//! `codemozo install` sets CodeMozo up in Claude Code and Codex, changes only its own part of the
//! files that other things share, and `codemozo uninstall` leaves them as they were.

use codemozo::install::{Act, Client, How, Outcome, Place, agent, guarded, report, run};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A home folder of its own for one test
struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    fn new(test: &str) -> Home {
        let home = std::env::temp_dir().join(format!("codemozo-install-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        Home(home)
    }

    fn place(&self) -> Place {
        Place {
            home: self.0.clone(),
            claude: None,
            codex: None,
            copilot: None,
            path: Vec::new(),
            program: PathBuf::from(env!("CARGO_BIN_EXE_codemozo")),
        }
    }

    fn put(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn get(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    fn json(&self, file: &str) -> Value {
        serde_json::from_str(&self.get(file)).unwrap()
    }

    fn toml(&self, file: &str) -> toml::Table {
        toml::from_str(&self.get(file)).unwrap()
    }

    /// Every file and folder, with the text of each file
    fn all(&self) -> BTreeMap<String, Option<String>> {
        walkdir::WalkDir::new(&self.0)
            .min_depth(1)
            .into_iter()
            .map(|e| e.unwrap())
            .map(|e| {
                let name = e.path().strip_prefix(&self.0).unwrap().to_string_lossy().into_owned();
                let text = e.file_type().is_file().then(|| std::fs::read_to_string(e.path()).unwrap());
                (name, text)
            })
            .collect()
    }
}

const BOTH: [Client; 2] = [Client::ClaudeCode, Client::Codex];
const INSTALL: How = How { remove: false, hooks: true, guard: None, force: false };
const UNINSTALL: How = How { remove: true, hooks: false, guard: None, force: false };

fn force(how: How) -> How {
    How { force: true, ..how }
}

/// What happened to each thing, as `verb what`
fn acts(outcome: &Outcome) -> Vec<String> {
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    outcome.steps.iter().map(|s| format!("{} {}", s.act.verb(), s.what)).collect()
}

fn find<'a>(outcome: &'a Outcome, what: &str) -> &'a Act {
    &outcome.steps.iter().find(|s| s.what == what).unwrap_or_else(|| panic!("no step for {what}")).act
}

#[test]
fn it_sets_up_both_tools_and_a_second_time_changes_nothing() {
    let home = Home::new("both");
    let place = home.place();
    let done = run(&place, &BOTH, INSTALL, false);
    assert!(acts(&done[0]).iter().all(|a| a.starts_with("add ")), "{:?}", acts(&done[0]));
    assert_eq!(acts(&done[1]).len(), 7, "{:?}", acts(&done[1]));
    let program = env!("CARGO_BIN_EXE_codemozo");

    // Claude Code: the server, the hooks, the skill and the agents, with its own names for the tools
    let server = &home.json(".claude.json")["mcpServers"]["codemozo"];
    assert_eq!(server, &json!({ "type": "stdio", "command": program, "args": ["mcp"], "env": {} }));
    let hooks = &home.json(".claude/settings.json")["hooks"];
    assert_eq!(hooks["PreToolUse"][0]["matcher"], "Edit|MultiEdit|Write");
    let skill = home.get(".claude/skills/codemozo/SKILL.md");
    assert!(skill.contains("`mcp__codemozo__<tool>`") && skill.contains("`codemozo-verifier`"), "{skill}");
    let scout = home.get(".claude/agents/codemozo-scout.md");
    assert!(scout.starts_with("---\nname: codemozo-scout\n"), "{scout}");
    assert!(scout.contains("tools: Read, Grep, Glob, mcp__codemozo__status, mcp__codemozo__context, mcp__codemozo__find, mcp__codemozo__breaks\n"));

    // Codex: its own TOML, a line in AGENTS.md, the skill where Codex reads skills, and its agents
    let config = home.toml(".codex/config.toml");
    assert_eq!(config["mcp_servers"]["codemozo"]["command"].as_str(), Some(program));
    assert_eq!(config["mcp_servers"]["codemozo"]["env_vars"][0].as_str(), Some("CODEMOZO_MAP"));
    assert_eq!(config["hooks"]["PreToolUse"][0]["matcher"].as_str(), Some("apply_patch"));
    let pointer = home.get(".codex/AGENTS.md");
    assert!(pointer.contains("use the `codemozo` skill"));
    // CodeMozo reads many languages, so the line that sends Codex to it names none.
    assert!(pointer.contains("in any language") && !pointer.contains("Python"), "{pointer}");
    let skill = home.get(".agents/skills/codemozo/SKILL.md");
    assert!(skill.contains("In Codex the tools come from the `codemozo` MCP server.") && skill.contains("`codemozo_auditor`"));
    assert!(!skill.contains("mcp__codemozo__") && !skill.contains("codemozo-"), "{skill}");
    let scout = home.toml(".codex/agents/codemozo-scout.toml");
    assert_eq!(scout["name"].as_str(), Some("codemozo_scout"));
    let instructions = scout["developer_instructions"].as_str().unwrap();
    assert!(instructions.starts_with("Level: quick.") && instructions.contains("such as `rg`"), "{instructions}");
    assert!(!instructions.contains("Read, Grep and Glob"), "{instructions}");
    assert!(agent(Client::Codex, "auditor").unwrap().contains("name = \"codemozo_auditor\""));

    // Again: everything is as it should be, and no file changes
    let before = home.all();
    let again = run(&place, &BOTH, INSTALL, false);
    for outcome in &again {
        assert!(acts(outcome).iter().all(|a| a.starts_with("keep ")), "{:?}", acts(outcome));
    }
    assert_eq!(home.all(), before);
    assert!(!report(&place, &again, false).contains("Restart"));
}

/// The shells that an assistant starts a hook in on this system. Windows has Git Bash, and
/// PowerShell where Git Bash is not there.
fn shells() -> &'static [&'static str] {
    if cfg!(windows) { &["sh", "powershell"] } else { &["sh"] }
}

/// Starts a hook as an assistant does: with its `args` and no shell, or its line in a shell. With
/// `instead`, the last word of the line is another one.
fn start(handler: &Value, shell: &str, instead: Option<&str>) -> Command {
    let command = handler["command"].as_str().unwrap();
    if let Some(args) = handler["args"].as_array() {
        let mut child = Command::new(command);
        match instead {
            Some(word) => child.arg(word),
            None => child.args(args.iter().map(|a| a.as_str().unwrap())),
        };
        return child;
    }
    let line = match instead {
        Some(word) => format!("{} {word}", command.strip_suffix(" hook").unwrap()),
        None => command.to_string(),
    };
    let mut child = Command::new(shell);
    match shell {
        "powershell" => child.args(["-NoProfile", "-NonInteractive", "-Command", &line]),
        _ => child.args(["-c", &line]),
    };
    child
}

/// Runs the hook that install wrote for `home`, in every shell, with a start of a session in a
/// folder of code that has no map
fn hook_runs(home: &Home) {
    let handler = home.json(".claude/settings.json")["hooks"]["SessionStart"][0]["hooks"][0].clone();
    // A folder of Python code without a map
    home.put("work/app/main.py", "x = 1\n");
    let event = json!({ "hook_event_name": "SessionStart", "cwd": home.0.join("work") }).to_string();
    for shell in shells() {
        // The line starts the program at all
        let version = start(&handler, shell, Some("--version")).output().unwrap();
        let said = String::from_utf8_lossy(&version.stdout).into_owned();
        assert!(said.starts_with("codemozo "), "{shell}: {handler}: {said}{}", String::from_utf8_lossy(&version.stderr));
        // And the program gets the event and answers it
        let mut child = start(&handler, shell, None)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .env_remove("CODEMOZO_MAP")
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), event.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let out: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{shell}: {handler}: {e}: {}", String::from_utf8_lossy(&out.stdout)));
        let said = out["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
        assert!(said.contains("there is no map"), "{shell}: {said}");
    }
}

#[test]
fn the_hook_that_it_writes_runs() {
    let home = Home::new("runs");
    run(&home.place(), &[Client::ClaudeCode], INSTALL, false);
    hook_runs(&home);
}

/// Many home folders have a space in their name, as `C:\Users\Ada Byron`.
#[test]
fn the_hook_runs_from_a_folder_with_a_space_in_its_name() {
    let home = Home::new("space");
    let program = home.0.join("my tools").join(Path::new(env!("CARGO_BIN_EXE_codemozo")).file_name().unwrap());
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_codemozo"), &program).unwrap();
    run(&Place { program, ..home.place() }, &[Client::ClaudeCode], INSTALL, false);
    hook_runs(&home);
}

#[test]
fn taking_it_out_leaves_every_file_as_it_was() {
    let home = Home::new("out");
    // Files as the tools write them, with things of their own
    home.put(
        ".claude.json",
        "{\n  \"numStartups\": 7,\n  \"tip\": \"a \\u2014 b\",\n  \"cost\": 0.18457135000000002,\n  \"mcpServers\": {\n    \
         \"other\": {\n      \"type\": \"stdio\",\n      \"command\": \"other\",\n      \"args\": []\n    }\n  }\n}",
    );
    home.put(
        ".claude/settings.json",
        "{\n  \"model\": \"opus\",\n  \"hooks\": {\n    \"SessionStart\": [\n      {\n        \"matcher\": \"startup\",\n        \
         \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"/bin/other start\"\n          \
         }\n        ]\n      }\n    ]\n  }\n}\n",
    );
    home.put(".codex/config.toml", "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"other\"\n");
    home.put(".codex/AGENTS.md", "# Mine\n\nBe brief.\n");
    let before = home.all();

    let place = home.place();
    run(&place, &BOTH, INSTALL, false);
    // The other things are still there.
    assert_eq!(home.json(".claude.json")["mcpServers"]["other"]["command"], "other");
    assert!(home.get(".claude.json").contains("\"a \\u2014 b\"") && home.get(".claude.json").contains("0.18457135000000002"));
    assert_eq!(home.json(".claude/settings.json")["hooks"]["SessionStart"].as_array().unwrap().len(), 2);
    assert_eq!(home.toml(".codex/config.toml")["model"].as_str(), Some("gpt-5"));

    run(&place, &BOTH, UNINSTALL, false);
    assert_eq!(home.all(), before);
}

#[test]
fn a_table_that_codex_adds_inside_its_part_is_kept() {
    let home = Home::new("table");
    home.put(".codex/config.toml", "model = \"gpt-5\"\n");
    let place = home.place();
    run(&place, &[Client::Codex], INSTALL, false);
    // Codex adds a table after the last one, which is in CodeMozo's part.
    let text = home.get(".codex/config.toml").replace("# <<< codemozo <<<", "[projects.\"/work\"]\ntrust_level = \"trusted\"\n# <<< codemozo <<<");
    home.put(".codex/config.toml", &text);
    assert_eq!(acts(&run(&place, &[Client::Codex], INSTALL, false)[0])[0], "update the codemozo MCP server");
    let config = home.toml(".codex/config.toml");
    assert_eq!(config["projects"]["/work"]["trust_level"].as_str(), Some("trusted"));
    assert!(config["mcp_servers"].get("codemozo").is_some());
    run(&place, &[Client::Codex], UNINSTALL, false);
    assert_eq!(home.get(".codex/config.toml"), "model = \"gpt-5\"\n\n[projects.\"/work\"]\ntrust_level = \"trusted\"\n");
}

#[test]
fn files_that_somebody_edited_or_that_codemozo_did_not_write_are_left_alone() {
    let home = Home::new("alone");
    let place = home.place();
    home.put(".claude.json", r#"{"mcpServers": {"codemozo": {"command": "npx", "args": ["other"]}}}"#);
    home.put(".claude/agents/codemozo-auditor.md", "---\nname: codemozo-auditor\n---\nMine\n");
    let done = run(&place, &[Client::ClaudeCode], INSTALL, false);
    assert!(matches!(find(&done[0], "the codemozo MCP server"), Act::Skip(why) if why.contains("--force replaces it")));
    assert!(matches!(find(&done[0], "the codemozo-auditor agent"), Act::Skip(_)));
    assert_eq!(home.json(".claude.json")["mcpServers"]["codemozo"]["command"], "npx");
    assert_eq!(home.get(".claude/agents/codemozo-auditor.md"), "---\nname: codemozo-auditor\n---\nMine\n");

    // Somebody edits the skill: it stays, also when CodeMozo is taken out.
    let skill = ".claude/skills/codemozo/SKILL.md";
    home.put(skill, &format!("{}\nMy note\n", home.get(skill)));
    assert!(matches!(find(&run(&place, &[Client::ClaudeCode], INSTALL, false)[0], "the codemozo skill"), Act::Skip(_)));
    let out = run(&place, &[Client::ClaudeCode], UNINSTALL, false);
    assert!(matches!(find(&out[0], "the codemozo skill"), Act::Skip(why) if why.contains("--force removes it")));
    // A server and a file that codemozo did not write are never taken out.
    assert!(matches!(find(&out[0], "the codemozo MCP server"), Act::Skip(_)));
    assert!(home.get(skill).ends_with("My note\n"));
    assert!(home.0.join(".claude/agents/codemozo-auditor.md").exists());

    // --force replaces them, and removes the edited skill.
    let forced = run(&place, &[Client::ClaudeCode], force(INSTALL), false);
    assert_eq!(find(&forced[0], "the codemozo MCP server"), &Act::Update);
    assert!(home.get(".claude/agents/codemozo-auditor.md").contains("Made by codemozo install"));
    home.put(skill, &format!("{}\nMy note\n", home.get(skill)));
    run(&place, &[Client::ClaudeCode], force(UNINSTALL), false);
    assert!(!home.0.join(".claude/skills").exists());
    assert!(home.json(".claude.json")["mcpServers"].get("codemozo").is_none());
}

#[test]
fn a_file_that_cannot_be_read_leaves_that_tool_alone() {
    let home = Home::new("unread");
    home.put(".claude.json", "{ not json");
    // A table that Codex's hooks cannot be added to
    home.put(".codex/config.toml", "hooks = { SessionStart = [] }\n");
    let before = home.all();
    let done = run(&home.place(), &BOTH, INSTALL, false);
    assert!(done[0].error.as_ref().unwrap().contains("cannot read"), "{:?}", done[0].error);
    assert!(done[1].error.as_ref().unwrap().contains("would not be TOML"), "{:?}", done[1].error);
    assert_eq!(home.all(), before);
    assert!(report(&home.place(), &done, false).contains("Nothing is changed, because"));
}

#[test]
fn codex_gets_its_hooks_where_it_keeps_them() {
    let home = Home::new("hooksjson");
    let place = home.place();
    home.put(".codex/hooks.json", "{\n  \"hooks\": {}\n}\n");
    run(&place, &[Client::Codex], INSTALL, false);
    assert_eq!(home.json(".codex/hooks.json")["hooks"]["PreToolUse"][0]["matcher"], "apply_patch");
    assert!(home.toml(".codex/config.toml").get("hooks").is_none());
    // Without hooks, the ones that are there go.
    let done = run(&place, &[Client::Codex], How { hooks: false, ..INSTALL }, false);
    assert_eq!(find(&done[0], "3 hooks"), &Act::Remove);
    assert_eq!(home.json(".codex/hooks.json"), json!({}));
}

#[test]
fn a_plan_writes_nothing() {
    let home = Home::new("plan");
    let place = home.place();
    let done = run(&place, &BOTH, INSTALL, true);
    assert_eq!(done.iter().map(|o| o.steps.len()).sum::<usize>(), 13);
    assert!(home.all().is_empty());
    let said = report(&place, &done, true);
    assert!(said.starts_with("Nothing is written.") && said.contains("~/.codex/config.toml"), "{said}");
}

#[test]
fn it_finds_the_tools_that_are_on_this_computer() {
    let home = Home::new("found");
    let mut place = home.place();
    assert!(place.found().is_empty());
    std::fs::create_dir_all(home.0.join(".codex")).unwrap();
    assert_eq!(place.found(), [Client::Codex]);
    home.put("bin/claude", "");
    place.path = vec![home.0.join("bin")];
    assert_eq!(place.found(), BOTH);
}

#[test]
fn the_command_takes_tools_by_name() {
    let home = Home::new("command");
    let codemozo = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_codemozo"))
            .args(args)
            .env("HOME", &home.0)
            .env_remove("CODEX_HOME")
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap()
    };
    let plan = codemozo(&["install", "--clients", "codex", "--plan"]);
    assert!(plan.status.success());
    let said = String::from_utf8_lossy(&plan.stdout);
    assert!(said.contains("Codex\n  add     the codemozo MCP server") && !said.contains("Claude"), "{said}");
    assert!(!Path::new(&home.0).join(".codex").exists());
    let wrong = codemozo(&["install", "--clients", "emacs"]);
    assert!(!wrong.status.success());
    let said = String::from_utf8_lossy(&wrong.stderr);
    assert!(said.contains("no tool is named emacs. Use claude-code, codex, cursor or vs-code") && said.contains("--print"), "{said}");
    // With no tool on the computer, it says so.
    let none = Command::new(env!("CARGO_BIN_EXE_codemozo"))
        .arg("install")
        .env("HOME", &home.0)
        .env("PATH", "")
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&none.stderr).contains("found none of Claude Code, Codex, Cursor and VS Code (Copilot)"));
}

// ---------- the assistants that get the tools only ----------

const TOOLS_ONLY: [Client; 2] = [Client::Cursor, Client::VsCode];

#[test]
fn cursor_and_vs_code_get_the_server() {
    let home = Home::new("cursor");
    let place = home.place();
    let done = run(&place, &TOOLS_ONLY, INSTALL, false);
    for outcome in &done {
        assert_eq!(acts(outcome), ["add the codemozo MCP server"]);
    }
    let program = env!("CARGO_BIN_EXE_codemozo");
    assert_eq!(home.json(".cursor/mcp.json"), json!({ "mcpServers": { "codemozo": { "command": program, "args": ["mcp"] } } }));
    let server = json!({ "type": "stdio", "command": program, "args": ["mcp"], "tools": ["*"] });
    assert_eq!(home.json(".copilot/mcp-config.json"), json!({ "mcpServers": { "codemozo": server } }));
    // Nothing else is written, and the report says what they do not get.
    assert_eq!(home.all().values().filter(|text| text.is_some()).count(), 2);
    let said = report(&place, &done, false);
    assert!(said.contains("Cursor and VS Code (Copilot) get the tools only. The hooks, the skill, the agents and the guard are for Claude Code and Codex."), "{said}");
    assert!(said.contains("Restart Cursor and VS Code (Copilot) to load the change."), "{said}");

    let before = home.all();
    let again = run(&place, &TOOLS_ONLY, INSTALL, false);
    assert!(again.iter().all(|o| acts(o) == ["keep the codemozo MCP server"]));
    assert_eq!(home.all(), before);

    // The folder that is set for Copilot is the one that is used.
    let other = Place { copilot: Some(home.0.join("elsewhere")), ..home.place() };
    run(&other, &[Client::VsCode], INSTALL, false);
    assert_eq!(home.json("elsewhere/mcp-config.json")["mcpServers"]["codemozo"]["command"], program);
}

#[test]
fn their_other_servers_stay() {
    let home = Home::new("cursor-others");
    let mine = "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"tide\": {\n      \"command\": \"tide\"\n    }\n  },\n  \"last\": 1\n}\n";
    home.put(".cursor/mcp.json", mine);
    home.put(".copilot/mcp-config.json", mine);
    run(&home.place(), &TOOLS_ONLY, INSTALL, false);
    for file in [".cursor/mcp.json", ".copilot/mcp-config.json"] {
        let now = home.json(file);
        assert_eq!(now.as_object().unwrap().keys().collect::<Vec<_>>(), ["theme", "mcpServers", "last"]);
        assert_eq!(now["mcpServers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["tide", "codemozo"]);
    }
    run(&home.place(), &TOOLS_ONLY, UNINSTALL, false);
    assert_eq!(home.get(".cursor/mcp.json"), mine);
    assert_eq!(home.get(".copilot/mcp-config.json"), mine);
}

/// The program moved, and the user added things of their own to the entry.
#[test]
fn what_the_user_added_to_the_entry_stays() {
    let home = Home::new("cursor-added");
    let entry = |command: &str| json!({ "command": command, "args": ["mcp"], "env": { "CODEMOZO_MAP": "/work/codemozo.db" }, "tools": ["breaks"] });
    let file = |command: &str| json!({ "mcpServers": { "codemozo": entry(command), "tide": {}, "wave": {} } });
    let all = [Client::ClaudeCode, Client::Cursor, Client::VsCode];
    let files = [".claude.json", ".cursor/mcp.json", ".copilot/mcp-config.json"];
    for path in files {
        home.put(path, &file("/old/codemozo").to_string());
    }
    let program = env!("CARGO_BIN_EXE_codemozo");
    for act in [Act::Update, Act::Keep] {
        for outcome in run(&home.place(), &all, INSTALL, false) {
            assert_eq!(find(&outcome, "the codemozo MCP server"), &act);
        }
        for path in files {
            assert_eq!(home.json(path), file(program), "{path}");
        }
    }
    // Taking it out leaves the others in their order.
    run(&home.place(), &all, UNINSTALL, false);
    for path in files {
        assert_eq!(home.json(path)["mcpServers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["tide", "wave"], "{path}");
    }
}

#[test]
fn a_broken_mcp_json_is_left_alone() {
    let home = Home::new("cursor-broken");
    home.put(".cursor/mcp.json", "{\"mcpServers\": ");
    let done = run(&home.place(), &TOOLS_ONLY, INSTALL, false);
    assert!(done[0].error.as_ref().unwrap().contains("cannot read"), "{:?}", done[0].error);
    assert_eq!(home.get(".cursor/mcp.json"), "{\"mcpServers\": ");
    assert_eq!(acts(&done[1]), ["add the codemozo MCP server"]);
    assert!(!report(&home.place(), &done, false).contains("Cursor and VS Code get"));
}

#[test]
fn a_server_of_somebody_else_named_codemozo_stays() {
    let home = Home::new("cursor-foreign");
    home.put(".cursor/mcp.json", "{\"mcpServers\": {\"codemozo\": {\"command\": \"docker\", \"args\": [\"run\", \"mine\"]}}}\n");
    let before = home.all();
    let only = [Client::Cursor];
    assert!(matches!(run(&home.place(), &only, INSTALL, false)[0].steps[0].act, Act::Skip(_)));
    assert!(matches!(run(&home.place(), &only, UNINSTALL, false)[0].steps[0].act, Act::Skip(_)));
    assert_eq!(home.all(), before);
    run(&home.place(), &only, force(INSTALL), false);
    assert_eq!(home.json(".cursor/mcp.json")["mcpServers"]["codemozo"]["args"], json!(["mcp"]));
}

#[test]
fn it_finds_cursor_and_vs_code() {
    let home = Home::new("cursor-found");
    let name = |program: &str| if cfg!(windows) { format!("bin/{program}.cmd") } else { format!("bin/{program}") };
    std::fs::create_dir_all(home.0.join(".cursor")).unwrap();
    assert_eq!(home.place().found(), [Client::Cursor]);
    std::fs::create_dir_all(home.0.join(".copilot")).unwrap();
    assert_eq!(home.place().found(), TOOLS_ONLY);
    let home = Home::new("cursor-path");
    home.put(&name("cursor"), "");
    home.put(&name("code"), "");
    assert_eq!(Place { path: vec![home.0.join("bin")], ..home.place() }.found(), TOOLS_ONLY);
}

#[test]
fn print_gives_the_entry_for_any_assistant() {
    let home = Home::new("print");
    let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).args(["install", "--print"]).env("HOME", &home.0).output().unwrap();
    assert!(out.status.success());
    let entry: Value = serde_json::from_slice(&out.stdout).unwrap();
    let server = &entry["mcpServers"]["codemozo"];
    assert_eq!(server["args"], json!(["mcp"]));
    assert!(Path::new(server["command"].as_str().unwrap()).is_absolute(), "{server}");
    assert!(home.all().is_empty());
}

// ---------- the password guard ----------

const GUARD: How = How { guard: Some(true), ..INSTALL };
const THE_GUARD: &str = "the password guard";
const MENTIONS: &str = "CLAUDE_CODE_DISABLE_FILE_MENTIONS";

fn guard_groups(home: &Home) -> Vec<(String, Value)> {
    let settings = home.json(".claude/settings.json");
    let all = settings["hooks"].as_object().unwrap().iter();
    let ours = |g: &Value| g["hooks"][0].to_string().contains("--guard");
    all.flat_map(|(event, groups)| groups.as_array().unwrap().iter().filter(|g| ours(g)).map(|g| (event.clone(), g["matcher"].clone())).collect::<Vec<_>>()).collect()
}

#[test]
fn the_guard_is_off_unless_asked() {
    let home = Home::new("guard-off");
    let done = run(&home.place(), &BOTH, INSTALL, false);
    assert!(done.iter().all(|o| o.steps.iter().all(|s| s.what != THE_GUARD)));
    assert_eq!(guard_groups(&home), []);
    assert_eq!(home.json(".claude/settings.json").get("env"), None);
    assert!(guarded(&home.place()).is_empty());
    assert!(!report(&home.place(), &done, false).contains("guard"));
}

#[test]
fn the_guard_goes_in_and_out_and_leaves_the_rest() {
    let home = Home::new("guard-in-out");
    let theirs = r#"{
  "model": "x",
  "env": {
    "B": "2",
    "A": "1"
  },
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "/bin/other hook --guard"
          }
        ]
      }
    ]
  }
}
"#;
    home.put(".claude/settings.json", theirs);
    let only = How { hooks: false, ..GUARD };
    let done = run(&home.place(), &[Client::ClaudeCode], only, false);
    assert_eq!(find(&done[0], THE_GUARD), &Act::Add);
    let settings = home.json(".claude/settings.json");
    assert_eq!(settings["env"], json!({ "B": "2", "A": "1", MENTIONS: "1" }));
    assert_eq!(settings["hooks"]["PostToolUse"].as_array().unwrap().len(), 2);
    assert_eq!(settings["hooks"]["PostToolUse"][1]["matcher"], "Read|Bash|PowerShell|Grep|mcp__.*");
    assert_eq!(settings["hooks"]["PreToolUse"][0]["matcher"], "Write|Edit|MultiEdit|NotebookEdit");
    assert_eq!(guarded(&home.place()), [Client::ClaudeCode]);

    let out = run(&home.place(), &[Client::ClaudeCode], How { guard: Some(false), ..only }, false);
    assert_eq!(find(&out[0], THE_GUARD), &Act::Remove);
    assert_eq!(home.get(".claude/settings.json"), theirs);
    assert!(guarded(&home.place()).is_empty());
}

#[test]
fn a_plain_install_keeps_the_choice() {
    let home = Home::new("guard-keep");
    let claude = [Client::ClaudeCode];
    run(&home.place(), &claude, INSTALL, false);
    let done = run(&home.place(), &claude, GUARD, false);
    assert_eq!((find(&done[0], THE_GUARD), find(&done[0], "3 hooks")), (&Act::Add, &Act::Keep));
    let before = home.all();
    for how in [INSTALL, GUARD] {
        let done = run(&home.place(), &claude, how, false);
        assert!(acts(&done[0]).iter().all(|a| a.starts_with("keep ")), "{:?}", acts(&done[0]));
        assert_eq!(home.all(), before);
    }
    // The map's hooks and the guard are two choices.
    let done = run(&home.place(), &claude, How { hooks: false, ..INSTALL }, false);
    assert_eq!((find(&done[0], THE_GUARD), find(&done[0], "3 hooks")), (&Act::Keep, &Act::Remove));
    assert_eq!(guard_groups(&home).len(), 2);
    // A value that the user set stays, and so does the rest after `uninstall`.
    run(&home.place(), &claude, UNINSTALL, false);
    assert_eq!(home.json(".claude/settings.json"), json!({}));
}

#[test]
fn the_guard_hook_that_it_writes_runs() {
    let home = Home::new("guard-runs");
    run(&home.place(), &[Client::ClaudeCode], GUARD, false);
    let groups = home.json(".claude/settings.json")["hooks"]["PostToolUse"].clone();
    let handler = &groups[0]["hooks"][0];
    let event = json!({ "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": { "command": "cat .env" },
        "tool_response": { "stdout": "DB_PASSWORD=harbor-5501", "stderr": "" } });
    for shell in shells() {
        let mut child = start(handler, shell, None).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), event.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let out: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out["hookSpecificOutput"]["updatedToolOutput"]["stdout"], "DB_PASSWORD=[hidden]");
    }
}

#[test]
fn the_report_says_what_the_guard_cannot_do() {
    let home = Home::new("guard-report");
    let said = |clients: &[Client], how: How| report(&home.place(), &run(&home.place(), clients, how, false), false);
    let hides = "The guard hides what looks like a password from what the assistant reads. It can miss one, and it does not hide what you type yourself.\n";
    let claude = "Claude Code still shows its model the output of a command that fails, and the new lines of a file that changes after it was read.\n";
    let codex = "Codex still shows its model what a command prints while it runs, when the command is a slow one.\n";
    let trust = "Codex runs a new hook only after you trust it. Type /hooks in Codex and trust the ones of codemozo.\n";
    let one = said(&[Client::ClaudeCode], GUARD);
    assert!(one.contains(&format!("{hides}{claude}")) && !one.contains(codex) && !one.contains(trust), "{one}");
    let other = said(&[Client::Codex], GUARD);
    assert!(other.contains(&format!("{hides}{codex}")) && !other.contains(claude) && other.contains(trust), "{other}");
    // Nothing new to trust the second time
    assert!(!said(&[Client::Codex], GUARD).contains(trust));
    let out = said(&[Client::Codex], How { guard: Some(false), ..INSTALL });
    assert!(!out.contains(hides) && !out.contains(trust), "{out}");
}

fn codex_guards(hooks: &Value) -> Vec<(String, Value)> {
    let groups = |event: &str| hooks[event].as_array().cloned().unwrap_or_default();
    ["PreToolUse", "PostToolUse"]
        .iter()
        .flat_map(|e| groups(e).into_iter().map(move |g| (e.to_string(), g)))
        .filter(|(_, g)| g["hooks"][0]["command"].as_str().unwrap().ends_with(" hook --guard"))
        .map(|(e, g)| (e, g["matcher"].clone()))
        .collect()
}

#[test]
fn the_guard_goes_into_codex_and_out() {
    let home = Home::new("guard-codex");
    let codex = [Client::Codex];
    let toml = || serde_json::to_value(toml::from_str::<toml::Table>(&home.get(".codex/config.toml")).unwrap()).unwrap();
    let both = [("PreToolUse".to_string(), json!("apply_patch")), ("PostToolUse".to_string(), json!("Bash|mcp__.*"))];
    home.put(".codex/config.toml", "model = \"x\"\n");
    run(&home.place(), &codex, INSTALL, false);
    let plain = home.get(".codex/config.toml");
    let done = run(&home.place(), &codex, GUARD, false);
    assert_eq!(find(&done[0], THE_GUARD), &Act::Add);
    assert_eq!(codex_guards(&toml()["hooks"]), both);
    assert_eq!(guarded(&home.place()), codex);
    // It stays until the user takes it out, also with the hooks of the map gone.
    let before = home.all();
    let done = run(&home.place(), &codex, INSTALL, false);
    assert_eq!((find(&done[0], THE_GUARD), &home.all()), (&Act::Keep, &before));
    let done = run(&home.place(), &codex, How { hooks: false, ..INSTALL }, false);
    assert_eq!((find(&done[0], THE_GUARD), find(&done[0], "3 hooks")), (&Act::Keep, &Act::Remove));
    assert_eq!(codex_guards(&toml()["hooks"]), both);
    // Once Codex has a `hooks.json`, the guard moves there and is not lost.
    home.put(".codex/hooks.json", "{}\n");
    run(&home.place(), &codex, INSTALL, false);
    assert_eq!(toml().get("hooks"), None);
    assert_eq!(codex_guards(&home.json(".codex/hooks.json")["hooks"]), both);
    assert_eq!(home.json(".codex/hooks.json").get("env"), None);
    assert_eq!(guarded(&home.place()), codex);
    run(&home.place(), &codex, How { guard: Some(false), ..INSTALL }, false);
    assert!(guarded(&home.place()).is_empty());
    std::fs::remove_file(home.0.join(".codex/hooks.json")).unwrap();
    run(&home.place(), &codex, INSTALL, false);
    assert_eq!(home.get(".codex/config.toml"), plain);
    run(&home.place(), &codex, GUARD, false);
    run(&home.place(), &codex, UNINSTALL, false);
    assert_eq!(home.get(".codex/config.toml"), "model = \"x\"\n");
}

#[cfg(unix)]
#[test]
fn an_older_claude_is_named() {
    let home = Home::new("guard-older");
    let program = |version: &str| {
        home.put("bin/claude", &format!("#!/bin/sh\necho '{version} (Claude Code)'\n"));
        std::fs::set_permissions(home.0.join("bin/claude"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let place = Place { path: vec![home.0.join("bin")], ..home.place() };
        report(&place, &run(&place, &[Client::ClaudeCode], GUARD, false), false)
    };
    let told = "The claude on your PATH is 2.1.63. The guard needs 2.1.299 or newer, and hides nothing there.\n";
    assert!(program("2.1.63").contains(told));
    assert!(!program("2.1.358").contains("on your PATH"));
}

#[test]
fn status_says_that_the_guard_is_on() {
    let home = Home::new("guard-status");
    home.put("shop/pay.py", "x = 1\n");
    let ask = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_codemozo"));
        command.args(args).current_dir(&home.0).env("HOME", &home.0).env("USERPROFILE", &home.0).env("PATH", "");
        let out = command.env_remove("CLAUDE_CONFIG_DIR").env_remove("CODEX_HOME").env_remove("CODEMOZO_MAP").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    ask(&["index", "shop"]);
    assert!(!ask(&["status"]).contains("guard"));
    ask(&["install", "--clients", "claude-code", "--guard"]);
    assert!(ask(&["status"]).ends_with("Password guard: on in Claude Code\n"), "{}", ask(&["status"]));
    ask(&["install", "--clients", "claude-code", "--no-guard"]);
    assert!(!ask(&["status"]).contains("guard"));
}

/// A setting of the user's can take the guard's place, and it stays. The report says so.
#[test]
fn a_setting_against_the_guard_is_named() {
    let home = Home::new("guard-against");
    let said = |settings: Value| {
        home.put(".claude/settings.json", &settings.to_string());
        report(&home.place(), &run(&home.place(), &[Client::ClaudeCode], GUARD, false), false)
    };
    let mentions = "Your settings have CLAUDE_CODE_DISABLE_FILE_MENTIONS as \"0\", so a file that you name with @ is not hidden.\n";
    let off = "Your settings have disableAllHooks, so the guard does not run.\n";
    assert!(said(json!({ "env": { MENTIONS: "0" } })).contains(mentions));
    assert!(said(json!({ "disableAllHooks": true })).contains(off));
    let plain = said(json!({}));
    assert!(!plain.contains(mentions) && !plain.contains(off), "{plain}");
}
