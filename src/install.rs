//! Sets CodeMozo up in AI coding tools: the MCP server, the hooks, the skill and the three agents,
//! each in the tool's own files and format. The skill and the agents are written once, in
//! `install/`, as Claude Code reads them, and made into what Codex reads from there.
//!
//! It works out every change before it writes anything, and leaves a tool alone when one of its
//! files cannot be read. In files that other things share, it changes only its own part. A file of
//! its own carries the hash of what it wrote, so it updates or removes the file only while nobody
//! has edited it.

use crate::guard;
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// A tool that CodeMozo can be set up in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    Codex,
    /// Gets the MCP server only, as VS Code does
    Cursor,
    VsCode,
}

impl Client {
    pub const ALL: [Client; 4] = [Client::ClaudeCode, Client::Codex, Client::Cursor, Client::VsCode];

    /// The name that `--clients` takes
    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::Codex => "codex",
            Client::Cursor => "cursor",
            Client::VsCode => "vs-code",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::Codex => "Codex",
            Client::Cursor => "Cursor",
            // Copilot's own command line reads the same file.
            Client::VsCode => "VS Code (Copilot)",
        }
    }

    /// Whether it gets the MCP server and nothing else
    fn tools_only(self) -> bool {
        matches!(self, Client::Cursor | Client::VsCode)
    }

    pub fn parse(name: &str) -> Result<Client> {
        Client::ALL
            .into_iter()
            .find(|c| c.id() == name.trim())
            .ok_or_else(|| {
                let names = listed(&Client::ALL.map(Client::id), "or");
                anyhow!("no tool is named {name}. Use {names}. For any other, `codemozo install --print` gives what to put in its settings")
            })
    }
}

/// Names as people write them: `a, b and c`
pub fn listed(names: &[&str], word: &str) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} {word} {last}", first.join(", ")),
    }
}

/// Where the tools keep their files, and the program that they start
#[derive(Clone, Debug)]
pub struct Place {
    pub home: PathBuf,
    /// `CLAUDE_CONFIG_DIR`, when it is set
    pub claude: Option<PathBuf>,
    /// `CODEX_HOME`, when it is set
    pub codex: Option<PathBuf>,
    /// `COPILOT_HOME`, when it is set
    pub copilot: Option<PathBuf>,
    /// The folders of `PATH`
    pub path: Vec<PathBuf>,
    /// The codemozo program
    pub program: PathBuf,
}

impl Place {
    /// This computer's, from the environment
    pub fn here() -> Result<Place> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        Ok(Place {
            home: var("HOME").or_else(|| var("USERPROFILE")).context("HOME is not set")?,
            claude: var("CLAUDE_CONFIG_DIR"),
            codex: var("CODEX_HOME"),
            copilot: var("COPILOT_HOME"),
            path: std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(),
            program: std::env::current_exe().context("cannot find the codemozo program")?,
        })
    }

    fn claude_dir(&self) -> PathBuf {
        self.claude.clone().unwrap_or_else(|| self.home.join(".claude"))
    }

    /// Claude Code keeps its MCP servers in `.claude.json`, beside its folder or, when the folder
    /// is set, in it
    fn claude_json(&self) -> PathBuf {
        match &self.claude {
            Some(dir) => dir.join(".claude.json"),
            None => self.home.join(".claude.json"),
        }
    }

    fn codex_dir(&self) -> PathBuf {
        self.codex.clone().unwrap_or_else(|| self.home.join(".codex"))
    }

    /// The folder of Copilot, whose servers VS Code uses
    fn copilot_dir(&self) -> PathBuf {
        self.copilot.clone().unwrap_or_else(|| self.home.join(".copilot"))
    }

    fn has_program(&self, name: &str) -> bool {
        let endings: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd"] } else { &[""] };
        self.path.iter().any(|dir| endings.iter().any(|end| dir.join(format!("{name}{end}")).is_file()))
    }

    /// The tools that are on this computer
    pub fn found(&self) -> Vec<Client> {
        Client::ALL
            .into_iter()
            .filter(|c| match c {
                Client::ClaudeCode => {
                    self.claude.is_some()
                        || self.claude_dir().is_dir()
                        || self.claude_json().is_file()
                        || self.has_program("claude")
                }
                Client::Codex => self.codex.is_some() || self.codex_dir().is_dir() || self.has_program("codex"),
                Client::Cursor => self.home.join(".cursor").is_dir() || self.has_program("cursor"),
                Client::VsCode => self.copilot.is_some() || self.copilot_dir().is_dir() || self.has_program("code"),
            })
            .collect()
    }

    /// A path as people write it, with `~` for the home folder
    pub fn show(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", crate::world::slashes(rest)),
            Err(_) => path.display().to_string(),
        }
    }

    /// Whether the program is a build in a project folder, which the next build replaces
    pub fn program_is_a_build(&self) -> bool {
        let parts: Vec<_> = self.program.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        parts.windows(2).any(|w| w[0] == "target" && (w[1] == "debug" || w[1] == "release"))
    }
}

/// What to do
#[derive(Clone, Copy, Debug)]
pub struct How {
    /// Take CodeMozo out instead of putting it in
    pub remove: bool,
    /// Put the hooks in too. Without them, the hooks that are there are taken out.
    pub hooks: bool,
    /// Put the guard in, which hides passwords from what the assistant reads, or take it out. None
    /// keeps what is there.
    pub guard: Option<bool>,
    /// Replace files and entries that codemozo did not write or that somebody edited, and remove
    /// files that somebody edited
    pub force: bool,
}

/// What happens to one thing
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Add,
    Update,
    Remove,
    /// It is already as it should be
    Keep,
    /// It is left alone, for this reason
    Skip(String),
}

impl Act {
    pub fn verb(&self) -> &'static str {
        match self {
            Act::Add => "add",
            Act::Update => "update",
            Act::Remove => "remove",
            Act::Keep => "keep",
            Act::Skip(_) => "skip",
        }
    }
}

/// One thing in one file
#[derive(Clone, Debug)]
pub struct Step {
    pub act: Act,
    /// What the thing is, such as "the codemozo MCP server"
    pub what: String,
    pub path: PathBuf,
    /// The new text of the file, or nothing to delete it. Left out when the file stays as it is.
    write: Option<Option<String>>,
    /// The folder that stays when the file goes. The empty folders between the two go with it.
    stays: Option<PathBuf>,
}

impl Step {
    fn apply(&self) -> Result<()> {
        match &self.write {
            None => Ok(()),
            Some(Some(text)) => write(&self.path, text),
            Some(None) => {
                std::fs::remove_file(&self.path).with_context(|| format!("cannot remove {}", self.path.display()))?;
                if let Some(stays) = &self.stays {
                    let mut folder = self.path.parent();
                    while let Some(f) = folder.filter(|f| f != stays && f.starts_with(stays)) {
                        if std::fs::remove_dir(f).is_err() {
                            break;
                        }
                        folder = f.parent();
                    }
                }
                Ok(())
            }
        }
    }
}

/// What happens in one tool
#[derive(Debug)]
pub struct Outcome {
    pub client: Client,
    pub steps: Vec<Step>,
    /// Why this tool was left alone, or stopped
    pub error: Option<String>,
}

/// Works out what to change in each tool and, unless `plan`, changes it
pub fn run(place: &Place, clients: &[Client], how: How, plan: bool) -> Vec<Outcome> {
    clients
        .iter()
        .map(|&client| {
            let steps = match client {
                Client::ClaudeCode => claude(place, how),
                Client::Codex => codex(place, how),
                Client::Cursor | Client::VsCode => tools_only(place, client, how),
            };
            let steps = match steps {
                Ok(steps) => steps,
                Err(e) => return Outcome { client, steps: Vec::new(), error: Some(format!("{e:#}")) },
            };
            let error = if plan { None } else { steps.iter().try_for_each(Step::apply).err().map(|e| format!("{e:#}")) };
            Outcome { client, steps, error }
        })
        .collect()
}

/// What `run` did or, with `plan`, would do, for people to read
pub fn report(place: &Place, outcomes: &[Outcome], plan: bool) -> String {
    let mut out = String::new();
    if plan {
        out.push_str("Nothing is written. This is what would change:\n\n");
    }
    for o in outcomes {
        out.push_str(&format!("{}\n", o.client.title()));
        if let Some(error) = &o.error {
            let done = if o.steps.is_empty() || plan { "Nothing is changed" } else { "It stopped" };
            out.push_str(&format!("  {done}, because {error}\n"));
        }
        if o.steps.is_empty() && o.error.is_none() {
            out.push_str("  nothing to do\n");
        }
        for s in &o.steps {
            out.push_str(&format!("  {:<7} {:<26} {}\n", s.act.verb(), s.what, place.show(&s.path)));
            if let Act::Skip(why) = &s.act {
                out.push_str(&format!("          because {why}\n"));
            }
        }
    }
    let changed: Vec<&str> = outcomes
        .iter()
        .filter(|o| o.steps.iter().any(|s| matches!(s.act, Act::Add | Act::Update | Act::Remove)))
        .map(|o| o.client.title())
        .collect();
    if !plan && !changed.is_empty() {
        out.push_str(&format!("\nRestart {} to load the change.\n", listed(&changed, "and")));
    }
    let has_server = |o: &&Outcome| o.steps.iter().any(|s| matches!(s.act, Act::Add | Act::Update | Act::Keep));
    let only: Vec<&str> = outcomes.iter().filter(|o| o.client.tools_only()).filter(has_server).map(|o| o.client.title()).collect();
    if !only.is_empty() {
        let get = if only.len() == 1 { "gets" } else { "get" };
        out.push_str(&format!(
            "\n{} {get} the tools only. The hooks, the skill, the agents and the guard are for Claude Code and Codex.\n",
            listed(&only, "and")
        ));
    }
    let did = |client: Client, what: &str, acts: &[Act]| {
        outcomes.iter().any(|o| o.client == client && o.steps.iter().any(|s| s.what == what && acts.contains(&s.act)))
    };
    let guard = |client: Client| did(client, THE_GUARD, &[Act::Add, Act::Update, Act::Keep]);
    if Client::ALL.into_iter().any(guard) {
        out.push_str("\nThe guard hides what looks like a password from what the assistant reads. It can miss one, and it does not hide what you type yourself.\n");
    }
    if guard(Client::ClaudeCode) {
        out.push_str(
            "Claude Code still shows its model the output of a command that fails, and the new lines of a file that \
             changes after it was read.\n",
        );
        let settings = read(&place.claude_dir().join("settings.json")).ok().flatten().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let settings = settings.unwrap_or_default();
        if let Some(other) = settings["env"][MENTIONS].as_str().filter(|v| *v != "1") {
            out.push_str(&format!("Your settings have {MENTIONS} as {other:?}, so a file that you name with @ is not hidden.\n"));
        }
        if settings["disableAllHooks"] == json!(true) {
            out.push_str("Your settings have disableAllHooks, so the guard does not run.\n");
        }
        if let Some(version) = claude_version(place).filter(|v| guard::is_older(v)) {
            let from = guard::CLAUDE_FROM.map(|n| n.to_string()).join(".");
            out.push_str(&format!("The claude on your PATH is {version}. The guard needs {from} or newer, and hides nothing there.\n"));
        }
    }
    if guard(Client::Codex) {
        out.push_str("Codex still shows its model what a command prints while it runs, when the command is a slow one.\n");
    }
    let new = [Act::Add, Act::Update];
    if did(Client::Codex, THE_GUARD, &new) || did(Client::Codex, &hooks_what(&CODEX_HOOKS), &new) {
        out.push_str("\nCodex runs a new hook only after you trust it. Type /hooks in Codex and trust the ones of codemozo.\n");
    }
    out
}

/// The version of the first `claude` on the PATH, as it says itself
fn claude_version(place: &Place) -> Option<String> {
    let names = if cfg!(windows) { &["claude.exe", "claude.cmd"][..] } else { &["claude"] };
    let program = place.path.iter().flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| p.is_file())?;
    let said = std::process::Command::new(program).arg("--version").stdin(std::process::Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&said.stdout).split_whitespace().next().map(str::to_string)
}

/// The hooks of CodeMozo of one kind in the `hooks` of a tool's settings
fn hooks_of(hooks: &Value, kind: Kind) -> Vec<Entry> {
    let mut root = Map::from_iter([("hooks".to_string(), hooks.clone())]);
    take_hooks(&mut root, kind).unwrap_or_default()
}

/// The tools that the guard is in
pub fn guarded(place: &Place) -> Vec<Client> {
    let has = |hooks: Option<&Value>| hooks.is_some_and(|h| !hooks_of(h, Kind::Guard).is_empty());
    let in_json = |path: PathBuf| {
        let root = read(&path).ok().flatten().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        has(root.as_ref().and_then(|r| r.get("hooks")))
    };
    let in_toml = |path: PathBuf| {
        let root = read(&path).ok().flatten().and_then(|text| toml::from_str::<toml::Table>(&text).ok());
        has(root.and_then(|r| r.get("hooks").map(|h| json!(h))).as_ref())
    };
    let is_in = |client: &Client| match client {
        Client::ClaudeCode => in_json(place.claude_dir().join("settings.json")),
        Client::Codex => in_json(place.codex_dir().join("hooks.json")) || in_toml(place.codex_dir().join("config.toml")),
        Client::Cursor | Client::VsCode => false,
    };
    Client::ALL.into_iter().filter(is_in).collect()
}

/// The skill and the agents, as Claude Code reads them
const SKILL: &str = include_str!("install/skill.md");
const AGENTS: [(&str, &str); 3] = [
    ("scout", include_str!("install/scout.md")),
    ("verifier", include_str!("install/verifier.md")),
    ("auditor", include_str!("install/auditor.md")),
];
/// The lines of the skill that name the tools and the agents as Claude Code names them
const CLAUDE_TOOLS_LINE: &str = "In Claude Code the tools are named `mcp__codemozo__<tool>`.";
const CLAUDE_AGENTS_LINE: &str = "The agents `codemozo-scout`, `codemozo-verifier` and `codemozo-auditor`";

/// The name of an agent. Codex's own agents are named with `_`, and Claude Code's with `-`.
fn agent_name(client: Client, level: &str) -> String {
    match client {
        Client::Codex => format!("codemozo_{level}"),
        _ => format!("codemozo-{level}"),
    }
}

/// The skill, with the tools and agents named as the tool names them
pub fn skill(client: Client) -> Result<String> {
    match client {
        Client::Cursor | Client::VsCode => bail!("{} gets no skill", client.title()),
        Client::ClaudeCode => Ok(SKILL.to_string()),
        Client::Codex => {
            let [a, b, c] = AGENTS.map(|(level, _)| agent_name(client, level));
            let text = swap(SKILL, CLAUDE_TOOLS_LINE, "In Codex the tools come from the `codemozo` MCP server.")?;
            swap(&text, CLAUDE_AGENTS_LINE, &format!("The agents `{a}`, `{b}` and `{c}`"))
        }
    }
}

/// One agent, in the tool's own format
pub fn agent(client: Client, level: &str) -> Result<String> {
    let (_, source) = AGENTS.iter().find(|(l, _)| *l == level).context("no such agent")?;
    let name = agent_name(client, level);
    match client {
        Client::Cursor | Client::VsCode => bail!("{} gets no agents", client.title()),
        Client::ClaudeCode => Ok(source.to_string()),
        Client::Codex => {
            // The tools of an agent of Codex are the ones of the session that starts it, and it reads
            // files with commands.
            let source = swap(
                source,
                "Use only the CodeMozo tools you have, Read, Grep and Glob.",
                "Use only the CodeMozo tools and commands that only read, such as `rg`, `sed -n` and `cat`.",
            )?;
            let (head, body) =
                source.strip_prefix("---\n").and_then(|s| s.split_once("\n---\n")).context("an agent has no front matter")?;
            let description = head.lines().find_map(|l| l.strip_prefix("description: ")).context("an agent has no description")?;
            if body.contains("'''") {
                bail!("the {level} agent has ''' in it, which its TOML cannot hold");
            }
            Ok(format!(
                "name = {}\ndescription = {}\ndeveloper_instructions = '''\n{body}'''\n",
                toml_string(&name),
                toml_string(description)
            ))
        }
    }
}

/// The text with `from`, which must be in it once, made `to`
fn swap(text: &str, from: &str, to: &str) -> Result<String> {
    if text.matches(from).count() != 1 {
        bail!("the text in install/ does not have {from:?} once");
    }
    Ok(text.replacen(from, to, 1))
}

fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_string()).to_string()
}

/// The words that start the line that says codemozo made a file
const MADE: &str = "Made by codemozo install, hash ";

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The text with a line that says codemozo made it, after its front matter
fn stamp_markdown(text: &str) -> String {
    let line = format!(
        "<!-- {MADE}{:016x}. It updates and removes this file until somebody edits it. -->\n",
        fnv(text.as_bytes())
    );
    match text.strip_prefix("---\n").and_then(|rest| rest.find("\n---\n")) {
        Some(at) => {
            let end = "---\n".len() + at + "\n---\n".len();
            format!("{}{line}{}", &text[..end], &text[end..])
        }
        None => format!("{line}{text}"),
    }
}

fn stamp_toml(text: &str) -> String {
    format!("# {MADE}{:016x}. It updates and removes this file until somebody edits it.\n{text}", fnv(text.as_bytes()))
}

#[derive(Debug, PartialEq, Eq)]
enum Owner {
    /// codemozo made it, and nobody edited it since
    Ours,
    Edited,
    Foreign,
}

fn owner(text: &str) -> Owner {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(i) = line.find(MADE) {
            let hash = line[i + MADE.len()..].get(..16).unwrap_or("");
            let rest = format!("{}{}", &text[..at], &text[at + line.len()..]);
            return if format!("{:016x}", fnv(rest.as_bytes())) == hash { Owner::Ours } else { Owner::Edited };
        }
        at += line.len();
    }
    Owner::Foreign
}

fn read(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Writes a file whole or not at all, through a link, keeping its permissions
fn write(path: &Path, text: &str) -> Result<()> {
    let path = if path.is_symlink() { std::fs::canonicalize(path)? } else { path.to_path_buf() };
    let folder = path.parent().context("a file has no folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("cannot make {}", folder.display()))?;
    let name = path.file_name().context("a file has no name")?.to_string_lossy();
    let temp = folder.join(format!(".{name}.codemozo-{}", std::process::id()));
    std::fs::write(&temp, text).with_context(|| format!("cannot write {}", temp.display()))?;
    let done = std::fs::metadata(&path)
        .map_or(Ok(()), |meta| std::fs::set_permissions(&temp, meta.permissions()))
        .and_then(|()| std::fs::rename(&temp, &path));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done.with_context(|| format!("cannot write {}", path.display()))
}

/// A file that is CodeMozo's alone, such as the skill, somewhere in the folder `stays`. `want` is
/// its text, or nothing to take it out.
fn own_file(path: PathBuf, stays: &Path, what: String, want: Option<String>, force: bool) -> Result<Option<Step>> {
    let replace = want.is_some();
    let done = if replace { Act::Update } else { Act::Remove };
    let (act, write) = match (read(&path)?, want) {
        (None, None) => return Ok(None),
        (None, Some(text)) => (Act::Add, Some(Some(text))),
        (Some(now), Some(text)) if now == text => (Act::Keep, None),
        (Some(now), want) => match owner(&now) {
            Owner::Ours => (done, Some(want)),
            Owner::Edited if force => (done, Some(want)),
            Owner::Edited => {
                let does = if replace { "replaces" } else { "removes" };
                (Act::Skip(format!("somebody edited it. --force {does} it")), None)
            }
            Owner::Foreign if force && replace => (done, Some(want)),
            Owner::Foreign => {
                let force = if replace { ". --force replaces it" } else { "" };
                (Act::Skip(format!("codemozo install did not write it{force}")), None)
            }
        },
    };
    Ok(Some(Step { act, what, path, write, stays: Some(stays.to_path_buf()) }))
}

/// A JSON file that other things are in too, such as `~/.claude.json`. `edit` changes CodeMozo's
/// part and says what it did. The rest stays as it was, in the same order.
fn json_file(
    path: PathBuf,
    edit: impl FnOnce(&mut Map<String, Value>) -> Result<Option<(Act, String)>>,
) -> Result<Option<Step>> {
    let now = read(&path)?;
    let mut root = match &now {
        None => Map::new(),
        Some(text) => match serde_json::from_str(text) {
            Ok(Value::Object(root)) => root,
            Ok(_) => bail!("{} does not hold a JSON object", path.display()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {} as JSON", path.display())),
        },
    };
    let before = root.clone();
    let Some((act, what)) = edit(&mut root).with_context(|| format!("in {}", path.display()))? else {
        return Ok(None);
    };
    let write = (root != before)
        .then(|| {
            let mut text = serde_json::to_string_pretty(&root)?;
            if now.as_ref().is_none_or(|t| t.ends_with('\n')) {
                text.push('\n');
            }
            // Claude Code writes `.claude.json` with every character past ASCII as `\uXXXX`.
            if now.as_ref().is_some_and(|t| t.is_ascii()) {
                text = ascii(&text);
            }
            Ok::<_, serde_json::Error>(Some(text))
        })
        .transpose()?;
    Ok(Some(Step { act, what, path, write, stays: None }))
}

/// JSON with every character past ASCII written as `\uXXXX`. Such characters can only be in
/// strings, where the two mean the same.
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

/// Whether a command starts the codemozo program
fn is_codemozo(program: &str) -> bool {
    // A path of Windows is told apart on every system, as a file of settings can come from another.
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    Path::new(name).file_stem().is_some_and(|s| s == "codemozo")
}

fn is_our_server(server: &Value) -> bool {
    server.get("command").and_then(Value::as_str).is_some_and(is_codemozo) && server.get("args") == Some(&json!(["mcp"]))
}

/// One hook that CodeMozo puts in
struct Hook {
    event: &'static str,
    matcher: Option<&'static str>,
    timeout: u32,
}

const CLAUDE_HOOKS: [Hook; 3] = [
    Hook { event: "SessionStart", matcher: None, timeout: 10 },
    Hook { event: "SubagentStart", matcher: None, timeout: 10 },
    Hook { event: "PreToolUse", matcher: Some("Edit|MultiEdit|Write"), timeout: 15 },
];

/// The hooks of the guard
const CLAUDE_GUARD: [Hook; 2] = [
    Hook { event: "PostToolUse", matcher: Some("Read|Bash|PowerShell|Grep|mcp__.*"), timeout: 15 },
    Hook { event: "PreToolUse", matcher: Some("Write|Edit|MultiEdit|NotebookEdit"), timeout: 15 },
];
const CODEX_GUARD: [Hook; 2] = [
    Hook { event: "PostToolUse", matcher: Some("Bash|mcp__.*"), timeout: 15 },
    Hook { event: "PreToolUse", matcher: Some("apply_patch"), timeout: 15 },
];
const THE_GUARD: &str = "the password guard";
/// With it Claude Code reads a file that the user names with `@` as every other file, so that the guard sees it
const MENTIONS: &str = "CLAUDE_CODE_DISABLE_FILE_MENTIONS";

/// What a hook of CodeMozo is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// It says what the map knows: `codemozo hook`
    Map,
    /// It hides passwords: `codemozo hook --guard`
    Guard,
}

impl Kind {
    fn args(self) -> &'static [&'static str] {
        match self {
            Kind::Map => &["hook"],
            Kind::Guard => &["hook", "--guard"],
        }
    }
}

/// Codex edits files with `apply_patch`
const CODEX_HOOKS: [Hook; 3] = [
    Hook { event: "SessionStart", matcher: Some("startup|resume|clear|compact|fork"), timeout: 10 },
    Hook { event: "SubagentStart", matcher: Some("*"), timeout: 10 },
    Hook { event: "PreToolUse", matcher: Some("apply_patch"), timeout: 15 },
];

fn hooks_what(hooks: &[Hook]) -> String {
    format!("{} hooks", hooks.len())
}

/// A word for the shell: as it is when that is safe, else in quotes
fn shell_word(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+@%:,=".contains(c)) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The line that runs the hook. The path has `/` between its parts on every system: a shell of
/// Unix reads `\` as something else, and Windows reads both.
fn hook_command(program: &Path) -> String {
    format!("{} hook", shell_word(&crate::world::slashes(program)))
}

/// The hook as a tool keeps it in JSON. Windows starts a hook in Git Bash, or in PowerShell where
/// Git Bash is not there, and the two do not read quotes alike. So a path that needs no quotes is
/// written as a line, which both run. A path that needs them, as one with a space, is started with
/// no shell where the tool can do that (`exec`): the program, and its arguments apart.
fn hook_handler(program: &str, windows: bool, exec: bool, kind: Kind) -> Value {
    let word = shell_word(program);
    if windows && exec && word != program {
        json!({ "type": "command", "command": program, "args": kind.args() })
    } else {
        json!({ "type": "command", "command": format!("{word} {}", kind.args().join(" ")) })
    }
}

/// What a hook is for, when it runs `codemozo hook`
fn hook_kind(handler: &Value) -> Option<Kind> {
    let command = handler.get("command").and_then(Value::as_str)?.trim();
    let kind = |args: &[&str]| [Kind::Map, Kind::Guard].into_iter().find(|k| k.args() == args);
    // Started with no shell: the program, and its arguments apart
    if let Some(args) = handler.get("args") {
        let args: Vec<&str> = args.as_array()?.iter().filter_map(Value::as_str).collect();
        return kind(&args).filter(|_| is_codemozo(command));
    }
    let (program, rest) = match command.strip_prefix('\'') {
        Some(quoted) => quoted.split_once('\''),
        None => command.split_once(char::is_whitespace),
    }?;
    kind(&rest.split_whitespace().collect::<Vec<_>>()).filter(|_| is_codemozo(program))
}

/// One hook in a file: its event, its matcher and what it runs
type Entry = (String, Option<Value>, Value);

/// Takes CodeMozo's hooks of one kind out of the `hooks` of a JSON file, and gives them
fn take_hooks(root: &mut Map<String, Value>, kind: Kind) -> Result<Vec<Entry>> {
    let mut had = Vec::new();
    let Some(all) = root.get_mut("hooks") else { return Ok(had) };
    let all = all.as_object_mut().context("its hooks are not a JSON object")?;
    let mut emptied = Vec::new();
    for (event, groups) in all.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        let before = had.len();
        groups.retain_mut(|group| {
            let matcher = group.get("matcher").cloned();
            let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let n = handlers.len();
            handlers.retain(|h| {
                let ours = hook_kind(h) == Some(kind);
                if ours {
                    had.push((event.clone(), matcher.clone(), h.clone()));
                }
                !ours
            });
            n == handlers.len() || !handlers.is_empty()
        });
        if had.len() > before && groups.is_empty() {
            emptied.push(event.clone());
        }
    }
    for event in emptied {
        all.remove(&event);
    }
    if !had.is_empty() && all.is_empty() {
        root.remove("hooks");
    }
    Ok(had)
}

/// Puts hooks at the end of the `hooks` of a JSON file
fn put_hooks(root: &mut Map<String, Value>, entries: &[Entry]) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let all = root.entry("hooks").or_insert_with(|| json!({}));
    let all = all.as_object_mut().context("its hooks are not a JSON object")?;
    for (event, matcher, handler) in entries {
        let mut group = Map::new();
        if let Some(matcher) = matcher {
            group.insert("matcher".into(), matcher.clone());
        }
        group.insert("hooks".into(), json!([handler]));
        let groups = all.entry(event.as_str()).or_insert_with(|| json!([]));
        groups.as_array_mut().with_context(|| format!("its hooks for {event} are not a list"))?.push(group.into());
    }
    Ok(())
}

/// The steps for the hooks of a JSON file: the ones of the map and the guard. With `mentions` the guard needs
/// the setting [`MENTIONS`] too.
fn json_hooks_file(path: PathBuf, hooks: &[Hook], guard: &[Hook], mentions: bool, handler: impl Fn(Kind) -> Value, how: How) -> Result<Vec<Step>> {
    let entries = |hooks: &[Hook], kind: Kind| -> Vec<Entry> {
        let entry = |hook: &Hook| {
            let mut handler = handler(kind);
            handler["timeout"] = json!(hook.timeout);
            (hook.event.to_string(), hook.matcher.map(|m| json!(m)), handler)
        };
        hooks.iter().map(entry).collect()
    };
    // What happened to each of the two. One edit of the file does both.
    let mut said: Vec<(Act, String)> = Vec::new();
    let step = json_file(path.clone(), |root| {
        let before = root.clone();
        let mut wanted = Vec::new();
        let mut say = |had: &[Entry], want: &[Entry], what: String| {
            let act = match (had.is_empty(), want.is_empty()) {
                (true, true) => return,
                (false, true) => Act::Remove,
                (true, false) => Act::Add,
                (false, false) if had.iter().all(|h| want.contains(h)) && had.len() == want.len() => Act::Keep,
                (false, false) => Act::Update,
            };
            said.push((act, what));
        };
        let had = take_hooks(root, Kind::Map)?;
        let want = if !how.remove && how.hooks { entries(hooks, Kind::Map) } else { Vec::new() };
        say(&had, &want, hooks_what(hooks));
        wanted.extend(want);
        let had = take_hooks(root, Kind::Guard)?;
        let on = !how.remove && how.guard.unwrap_or(!had.is_empty());
        let want = if on { entries(guard, Kind::Guard) } else { Vec::new() };
        say(&had, &want, THE_GUARD.to_string());
        wanted.extend(want);
        if mentions {
            if on {
                let env = root.entry("env").or_insert_with(|| json!({}));
                env.as_object_mut().context("its env is not a JSON object")?.entry(MENTIONS).or_insert_with(|| json!("1"));
            } else if !had.is_empty() && let Some(env) = root.get_mut("env").and_then(Value::as_object_mut) {
                if env.get(MENTIONS) == Some(&json!("1")) {
                    env.shift_remove(MENTIONS);
                }
                if env.is_empty() {
                    root.shift_remove("env");
                }
            }
        }
        put_hooks(root, &wanted)?;
        // The same hooks in another order are the same.
        let has_mentions = |root: &Map<String, Value>| root.get("env").and_then(|e| e.get(MENTIONS)).is_some();
        if said.iter().all(|(act, _)| *act == Act::Keep) && has_mentions(root) == has_mentions(&before) {
            *root = before;
        }
        Ok(said.first().cloned())
    })?;
    let rest = said.into_iter().skip(1).map(|(act, what)| Step { act, what, path: path.clone(), write: None, stays: None });
    Ok(step.into_iter().chain(rest).collect())
}

/// The entry of CodeMozo in the `mcpServers` of a JSON file
fn server_entry(path: PathBuf, server: Value, how: How) -> Result<Option<Step>> {
    json_file(path, |root| {
        let now = root.get("mcpServers").and_then(|s| s.get("codemozo")).cloned();
        let ours = now.as_ref().is_some_and(is_our_server);
        // Only the program is ours to change. The user may have added a map, or fewer tools.
        let server = match &now {
            Some(now) if ours && !how.force => {
                let mut kept = now.clone();
                kept["command"] = server["command"].clone();
                kept
            }
            _ => server,
        };
        let act = match (&now, how.remove) {
            (None, true) => return Ok(None),
            (Some(_), true) if ours => Act::Remove,
            (Some(_), true) => Act::Skip("codemozo install did not write this server".into()),
            (None, false) => Act::Add,
            (Some(now), false) if *now == server => Act::Keep,
            (Some(_), false) if ours || how.force => Act::Update,
            (Some(_), false) => {
                Act::Skip("a server named codemozo is there, and codemozo install did not write it. --force replaces it".into())
            }
        };
        match act {
            Act::Add | Act::Update => {
                let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
                servers.as_object_mut().context("its mcpServers are not a JSON object")?.insert("codemozo".into(), server);
            }
            Act::Remove => {
                root.get_mut("mcpServers").and_then(Value::as_object_mut).map(|s| s.shift_remove("codemozo"));
            }
            Act::Keep | Act::Skip(_) => {}
        }
        Ok(Some((act, "the codemozo MCP server".to_string())))
    })
}

/// An assistant that gets the MCP server and nothing else
fn tools_only(place: &Place, client: Client, how: How) -> Result<Vec<Step>> {
    let program = place.program.to_string_lossy();
    let (path, server) = match client {
        Client::VsCode => (
            place.copilot_dir().join("mcp-config.json"),
            json!({ "type": "stdio", "command": program, "args": ["mcp"], "tools": ["*"] }),
        ),
        _ => (place.home.join(".cursor/mcp.json"), json!({ "command": program, "args": ["mcp"] })),
    };
    Ok(server_entry(path, server, how)?.into_iter().collect())
}

/// What to put in the settings of an assistant that `install` does not know. Most read this form.
pub fn printed(place: &Place) -> String {
    let server = json!({ "command": place.program.to_string_lossy(), "args": ["mcp"] });
    format!("{:#}\n", json!({ "mcpServers": { "codemozo": server } }))
}

fn claude(place: &Place, how: How) -> Result<Vec<Step>> {
    let dir = place.claude_dir();
    let settings = dir.join("settings.json");
    let mut steps = Vec::new();
    let program = place.program.to_string_lossy();
    let server = json!({ "type": "stdio", "command": program, "args": ["mcp"], "env": {} });
    steps.extend(server_entry(place.claude_json(), server, how)?);
    let handler = |kind| hook_handler(&crate::world::slashes(&place.program), cfg!(windows), true, kind);
    steps.extend(json_hooks_file(settings, &CLAUDE_HOOKS, &CLAUDE_GUARD, true, handler, how)?);
    let skill = (!how.remove).then(|| skill(Client::ClaudeCode)).transpose()?;
    let skill_path = dir.join("skills/codemozo/SKILL.md");
    steps.extend(own_file(skill_path, &dir, "the codemozo skill".into(), skill.map(|t| stamp_markdown(&t)), how.force)?);
    for (level, _) in AGENTS {
        let name = agent_name(Client::ClaudeCode, level);
        let text = (!how.remove).then(|| agent(Client::ClaudeCode, level)).transpose()?;
        let path = dir.join(format!("agents/{name}.md"));
        steps.extend(own_file(path, &dir, format!("the {name} agent"), text.map(|t| stamp_markdown(&t)), how.force)?);
    }
    Ok(steps)
}

/// The lines around CodeMozo's part of a file that other things are in too
const BEGIN: &str = "# >>> codemozo >>>";
const END: &str = "# <<< codemozo <<<";
const POINTER_BEGIN: &str = "<!-- codemozo:start -->";
const POINTER_END: &str = "<!-- codemozo:end -->";

/// What Codex reads in every session, so that it knows when to use the skill
const POINTER: &str = "Before you change a function, class, method, table or file that other code may use, in any \
                       language, and when you are asked what a change breaks, use the `codemozo` skill and the tools \
                       of the `codemozo` MCP server. Call its `context` tool first.";

/// Where CodeMozo's part of a text file is: from the start of its first line to the end of its last
struct Block {
    start: usize,
    end: usize,
}

fn find_block(text: &str, begin: &str, end: &str) -> Result<Option<Block>> {
    let mut start = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        if bare == begin && start.is_none() {
            start = Some(at);
        } else if bare == end {
            let Some(start) = start else {
                bail!("it has the line {end:?} without {begin:?} before it. Take both out by hand");
            };
            return Ok(Some(Block { start, end: at + line.len() }));
        }
        at += line.len();
    }
    match start {
        Some(_) => bail!("it has the line {begin:?} without {end:?} after it. Take both out by hand"),
        None => Ok(None),
    }
}

/// The text with CodeMozo's part made `part`, or taken out. A new part goes at the end, after a
/// blank line, and taking it out takes that blank line too.
fn put_block(text: &str, found: Option<&Block>, part: Option<&str>) -> String {
    match (found, part) {
        (Some(b), Some(part)) => format!("{}{part}{}", &text[..b.start], &text[b.end..]),
        (Some(b), None) => {
            let start = if text[..b.start].ends_with("\n\n") { b.start - 1 } else { b.start };
            format!("{}{}", &text[..start], &text[b.end..])
        }
        (None, Some(part)) => {
            let mut out = text.to_string();
            if !out.is_empty() {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            }
            out.push_str(part);
            out
        }
        (None, None) => text.to_string(),
    }
}

/// The tables in CodeMozo's part of `config.toml` that are not CodeMozo's. Codex can add a table
/// after the last one in the file, which puts it inside the part; it is kept.
fn others_tables(part: &str) -> String {
    let ours = |header: &str| {
        header == "[mcp_servers.codemozo]"
            || CODEX_HOOKS
                .iter()
                .chain(&CODEX_GUARD)
                .any(|h| header == format!("[[hooks.{}]]", h.event) || header == format!("[[hooks.{}.hooks]]", h.event))
    };
    let mut kept = String::new();
    let mut keep = false;
    for line in part.split_inclusive('\n') {
        let bare = line.trim();
        if bare == BEGIN || bare == END {
            continue;
        }
        if bare.starts_with('[') {
            keep = !ours(bare);
        }
        if keep {
            kept.push_str(line);
        }
    }
    kept
}

/// CodeMozo's part of `config.toml`
fn codex_part(program: &str, server: bool, hooks: &[(String, &[Hook])]) -> String {
    let mut part = format!("{BEGIN}\n# Made by codemozo install. `codemozo uninstall` takes this part out.\n");
    if server {
        // Codex passes on to a server only the variables that it names.
        part.push_str(&format!(
            "[mcp_servers.codemozo]\ncommand = {}\nargs = [\"mcp\"]\nenv_vars = [\"CODEMOZO_MAP\"]\n",
            toml_string(program)
        ));
    }
    for (command, hooks) in hooks {
        for hook in *hooks {
            part.push_str(&format!("\n[[hooks.{}]]\n", hook.event));
            if let Some(matcher) = hook.matcher {
                part.push_str(&format!("matcher = {}\n", toml_string(matcher)));
            }
            part.push_str(&format!(
                "\n[[hooks.{}.hooks]]\ntype = \"command\"\ncommand = {}\ntimeout = {}\n",
                hook.event,
                toml_string(command),
                hook.timeout
            ));
        }
    }
    part.push_str(END);
    part.push('\n');
    part
}

/// The steps for `config.toml`: the server, and the hooks unless they are in `hooks.json`
fn codex_config(path: PathBuf, place: &Place, how: How, hooks_here: bool) -> Result<Vec<Step>> {
    let now = read(&path)?.unwrap_or_default();
    let found = find_block(&now, BEGIN, END).with_context(|| format!("in {}", path.display()))?;
    let part = found.as_ref().map_or("", |b| &now[b.start..b.end]);
    let kept = others_tables(part);
    let had_server = part.contains("[mcp_servers.codemozo]");
    let part_table: toml::Table = toml::from_str(part).unwrap_or_default();
    let hooks_in = |table: &toml::Table, kind: Kind| table.get("hooks").map_or_else(Vec::new, |h| hooks_of(&json!(h), kind));
    // The file without CodeMozo's part, which must be TOML by itself
    let rest = put_block(&now, found.as_ref(), Some(&kept).filter(|k| !k.is_empty()).map(String::as_str));
    let rest_table: toml::Table =
        toml::from_str(&rest).with_context(|| format!("cannot read {} as TOML", path.display()))?;
    let theirs = rest_table.get("mcp_servers").and_then(|s| s.get("codemozo")).is_some();

    let program = place.program.to_string_lossy().into_owned();
    let server = !how.remove && !theirs;
    let hooks = !how.remove && how.hooks && hooks_here;
    let guard = !how.remove && how.guard == Some(true) && hooks_here;
    let command = hook_command(&place.program);
    let new = if server || hooks || guard {
        let mut all: Vec<(String, &[Hook])> = Vec::new();
        if hooks {
            all.push((command.clone(), &CODEX_HOOKS));
        }
        if guard {
            all.push((format!("{command} --guard"), &CODEX_GUARD));
        }
        let part = codex_part(&program, server, &all);
        put_block(&now, found.as_ref(), Some(&format!("{part}{}{kept}", if kept.is_empty() { "" } else { "\n" })))
    } else {
        rest
    };
    let table: toml::Table = toml::from_str(&new).map_err(|e| {
        anyhow!("{} would not be TOML with CodeMozo's part in it, so it is left as it is: {e}", path.display())
    })?;
    let command_is = table.get("mcp_servers").and_then(|s| s.get("codemozo")).and_then(|s| s.get("command"));
    if server && command_is.and_then(toml::Value::as_str) != Some(program.as_str()) {
        bail!("{} has a codemozo server that CodeMozo's part cannot replace", path.display());
    }

    let changed = new != now;
    let act = |had: bool, want: bool, same: bool| match (had, want) {
        (false, false) => None,
        (true, false) => Some(Act::Remove),
        (true, true) if same => Some(Act::Keep),
        (false, true) => Some(Act::Add),
        (true, true) => Some(Act::Update),
    };
    let mut steps = Vec::new();
    let server_act = if theirs && !how.remove {
        Some(Act::Skip("it has a codemozo server that codemozo install did not write".into()))
    } else {
        let server_in = |t: &toml::Table| t.get("mcp_servers").and_then(|s| s.get("codemozo")).cloned();
        act(had_server, server, server_in(&part_table) == server_in(&table))
    };
    if let Some(act) = server_act {
        steps.push(Step { act, what: "the codemozo MCP server".into(), path: path.clone(), write: None, stays: None });
    }
    for (kind, want, what) in [(Kind::Map, hooks, hooks_what(&CODEX_HOOKS)), (Kind::Guard, guard, THE_GUARD.to_string())] {
        let had = hooks_in(&part_table, kind);
        if let Some(act) = act(!had.is_empty(), want, had == hooks_in(&table, kind)) {
            steps.push(Step { act, what, path: path.clone(), write: None, stays: None });
        }
    }
    if changed && steps.iter().all(|s| matches!(s.act, Act::Keep | Act::Skip(_))) {
        // Only how the part is written is another.
        steps.iter_mut().filter(|s| s.act == Act::Keep).for_each(|s| s.act = Act::Update);
    }
    if changed && let Some(step) = steps.iter_mut().find(|s| !matches!(s.act, Act::Skip(_))) {
        step.write = Some(Some(new));
    }
    Ok(steps)
}

/// CodeMozo's lines in a text file such as `AGENTS.md`. The file goes when nothing else is in it.
fn text_block(path: PathBuf, what: &str, lines: Option<&str>) -> Result<Option<Step>> {
    let now = read(&path)?;
    let text = now.clone().unwrap_or_default();
    let found = find_block(&text, POINTER_BEGIN, POINTER_END).with_context(|| format!("in {}", path.display()))?;
    let part = lines.map(|l| format!("{POINTER_BEGIN}\n{l}\n{POINTER_END}\n"));
    let new = put_block(&text, found.as_ref(), part.as_deref());
    let act = match (found.is_some(), part.is_some()) {
        (false, false) => return Ok(None),
        (_, true) if new == text => Act::Keep,
        (false, true) => Act::Add,
        (true, true) => Act::Update,
        (true, false) => Act::Remove,
    };
    let write = (new != text).then(|| Some(new).filter(|n| !n.trim().is_empty()));
    Ok(Some(Step { act, what: what.into(), path, write, stays: None }))
}

fn codex(place: &Place, how: How) -> Result<Vec<Step>> {
    let dir = place.codex_dir();
    // When the hooks of Codex are in `hooks.json`, CodeMozo's go there too.
    let hooks_json = dir.join("hooks.json");
    let in_json = hooks_json.is_file();
    // The guard can be in the other file from before.
    let how = How { guard: how.guard.or_else(|| Some(guarded(place).contains(&Client::Codex))), ..how };
    let mut steps = codex_config(dir.join("config.toml"), place, how, !in_json)?;
    if in_json {
        let handler = |kind| hook_handler(&crate::world::slashes(&place.program), cfg!(windows), false, kind);
        steps.extend(json_hooks_file(hooks_json, &CODEX_HOOKS, &CODEX_GUARD, false, handler, how)?);
    }
    let pointer = (!how.remove).then_some(POINTER);
    steps.extend(text_block(dir.join("AGENTS.md"), "a line about the skill", pointer)?);
    let skill = (!how.remove).then(|| skill(Client::Codex)).transpose()?;
    let skill_path = place.home.join(".agents/skills/codemozo/SKILL.md");
    steps.extend(own_file(skill_path, &place.home, "the codemozo skill".into(), skill.map(|t| stamp_markdown(&t)), how.force)?);
    for (level, _) in AGENTS {
        let name = agent_name(Client::Codex, level);
        let text = (!how.remove).then(|| agent(Client::Codex, level)).transpose()?;
        let path = dir.join(format!("agents/codemozo-{level}.toml"));
        steps.extend(own_file(path, &dir, format!("the {name} agent"), text.map(|t| stamp_toml(&t)), how.force)?);
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamped_file_is_ours_until_it_is_edited() {
        for stamped in [stamp_markdown("---\nname: x\n---\nbody\n"), stamp_toml("name = \"x\"\n")] {
            assert_eq!(owner(&stamped), Owner::Ours, "{stamped}");
            assert_eq!(owner(&stamped.replace('x', "y")), Owner::Edited, "{stamped}");
        }
        assert!(stamp_markdown("---\nname: x\n---\nbody\n").starts_with("---\nname: x\n---\n<!-- Made by codemozo"));
        assert_eq!(owner("---\nname: x\n---\nbody\n"), Owner::Foreign);
    }

    #[test]
    fn a_word_for_the_shell_is_quoted_when_it_must_be() {
        assert_eq!(shell_word("/home/a/.cargo/bin/codemozo"), "/home/a/.cargo/bin/codemozo");
        assert_eq!(shell_word("/Users/a b/codemozo"), "'/Users/a b/codemozo'");
        assert_eq!(shell_word("/x/it's"), r"'/x/it'\''s'");
        for command in ["/bin/codemozo hook", "'/a b/codemozo' hook", "codemozo hook"] {
            assert!(hook_kind(&json!({ "command": command })) == Some(Kind::Map), "{command}");
        }
        for command in ["/bin/codemozo mcp", "sh /opt/tools/codemozo.sh hook", "/bin/other hook"] {
            assert!(hook_kind(&json!({ "command": command })).is_none(), "{command}");
        }
    }

    /// Windows starts a hook in Git Bash, or in PowerShell where Git Bash is not there. One line that
    /// both run has no quotes. A path that needs them is started with no shell.
    #[test]
    fn a_hook_on_windows_runs_in_both_of_its_shells() {
        let plain = "C:/Users/a/bin/codemozo.exe";
        let spaced = "C:/Users/a b/bin/codemozo.exe";
        assert_eq!(hook_handler(plain, true, true, Kind::Map), json!({ "type": "command", "command": "C:/Users/a/bin/codemozo.exe hook" }));
        assert_eq!(hook_handler(spaced, true, true, Kind::Map), json!({ "type": "command", "command": spaced, "args": ["hook"] }));
        // A tool that has no way to start a hook with no shell gets the quoted line.
        assert_eq!(hook_handler(spaced, true, false, Kind::Map), json!({ "type": "command", "command": "'C:/Users/a b/bin/codemozo.exe' hook" }));
        // Other systems have one shell, and the line is as it was.
        assert_eq!(hook_handler("/Users/a b/codemozo", false, true, Kind::Map), json!({ "type": "command", "command": "'/Users/a b/codemozo' hook" }));
        for ours in [hook_handler(plain, true, true, Kind::Map), hook_handler(spaced, true, true, Kind::Map), json!({ "command": r"'C:\Users\a\codemozo.exe' hook" })] {
            assert!(hook_kind(&ours) == Some(Kind::Map), "{ours}");
        }
        for other in [json!({ "command": spaced, "args": ["mcp"] }), json!({ "command": "C:/bin/other.exe", "args": ["hook"] })] {
            assert!(hook_kind(&other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_block_comes_and_goes_without_a_trace() {
        for text in ["", "a = 1\n", "a = 1", "a = 1\n\n", "# x\n[t]\nb = 2\n"] {
            let part = format!("{BEGIN}\nx = 1\n{END}\n");
            let with = put_block(text, None, Some(&part));
            let found = find_block(&with, BEGIN, END).unwrap().unwrap();
            assert_eq!(&with[found.start..found.end], part);
            let without = put_block(&with, Some(&found), None);
            assert_eq!(without, if text == "a = 1" { "a = 1\n" } else { text }, "{text:?}");
        }
        assert!(find_block(&format!("{BEGIN}\n"), BEGIN, END).is_err());
        assert!(find_block(&format!("{END}\n"), BEGIN, END).is_err());
    }
}
