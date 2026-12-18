//! Answers an AI assistant over the Model Context Protocol, on standard input and output.
//!
//! Each line is one JSON-RPC message. Most tools only read the map. `index`, `answer` and `view`
//! write the same files as the commands of the same name, and replace only such a file that CodeZen
//! made. No tool runs or changes the code it reads.

use crate::ask::{Answer, Answers};
use crate::breaks::{Graph, Show, Target};
use crate::map::LinkKind;
use crate::{link, store, tables, view, world};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// Versions of the protocol that this server speaks, the newest first
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "CodeZen reads many repositories together, in many languages, and makes one map of them. \
It answers: if I change this function, class, method or file, what breaks, in every repository, and why? \
Call `status` first. Without a map, make one with `index`. Then call `breaks` before you change something \
that other code may use. DIRECT uses can break when the name or the parameters change, INDIRECT places \
may behave differently, and NOT PROVEN uses could be this one, so look at them yourself. Every link keeps \
the lines that prove it, and says whether it is certain or likely. CodeZen never guesses by name alone.";

const ANSWERS: &str = "codezen.answers.toml";
const PAGE: &str = "codezen.html";

/// What `map` means in every tool that reads the map
const MAP: &str = "The map to read. Without it: the map the server was started with, else codezen.db in \
the working folder or the nearest folder above it";

pub struct Server {
    /// The folder that relative paths start from
    here: PathBuf,
    /// The map to use when a call names none
    map: Option<PathBuf>,
}

impl Server {
    pub fn new(here: PathBuf, map: Option<PathBuf>) -> Server {
        let map = map.map(|m| here.join(m));
        Server { here, map }
    }

    /// Answers every message until the input ends.
    pub fn serve(&self, input: impl BufRead, mut out: impl Write) -> Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.reply(&line) {
                serde_json::to_writer(&mut out, &reply)?;
                out.write_all(b"\n")?;
                out.flush()?;
            }
        }
        Ok(())
    }

    /// The answer to one message. A notification gets none.
    pub fn reply(&self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(m) => m,
            Err(e) => return Some(failure(Value::Null, -32700, &format!("this is not JSON: {e}"))),
        };
        if !message.is_object() {
            return Some(failure(Value::Null, -32600, "a message is one JSON object"));
        }
        // Without an id it is a notification, and without a method it answers a request,
        // which this server never makes.
        let (Some(id), Some(method)) = (message.get("id"), message.get("method").and_then(Value::as_str)) else {
            return None;
        };
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        let result = match method {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => self.call(&params),
            _ => return Some(failure(id.clone(), -32601, &format!("there is no method {method}"))),
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => failure(id.clone(), -32602, &format!("{e:#}")),
        })
    }

    /// Runs one tool. What goes wrong inside the tool goes back as text, so the assistant can read it.
    fn call(&self, params: &Value) -> Result<Value> {
        let name = params.get("name").and_then(Value::as_str).context("the call needs the name of a tool")?;
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if !args.is_object() {
            bail!("the arguments of {name} must be one JSON object");
        }
        let tool: fn(&Server, &Value) -> Result<String> = match name {
            "status" => Server::status,
            "index" => Server::index,
            "find" => Server::find,
            "breaks" => Server::breaks,
            "links" => Server::links,
            "questions" => Server::questions,
            "answer" => Server::answer,
            "view" => Server::view,
            _ => bail!("there is no tool {name}. The tools are {}", TOOLS.join(", ")),
        };
        let run = || tool(self, &args);
        let (text, failed) = match catch_unwind(AssertUnwindSafe(run)) {
            Ok(Ok(text)) => (text, false),
            Ok(Err(e)) => (format!("{e:#}"), true),
            Err(_) => (format!("CodeZen stopped inside {name}. Please report it, with the call that did this"), true),
        };
        Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
    }

    // ---------- where the files are ----------

    fn path(&self, text: &str) -> PathBuf {
        self.here.join(text)
    }

    /// The map that the call names, or the one the server was started with
    fn named_map(&self, args: &Value) -> Result<Option<PathBuf>> {
        Ok(text(args, "map")?.map(|m| self.path(m)).or_else(|| self.map.clone()))
    }

    fn map_to_read(&self, args: &Value) -> Result<PathBuf> {
        match self.named_map(args)? {
            Some(map) => Ok(map),
            None => store::nearest(&self.here).with_context(|| {
                format!("there is no map in {} or a folder above it. Make one with the `index` tool", self.here.display())
            }),
        }
    }

    /// The answers that belong with a map lie next to it.
    fn answers(&self, args: &Value, map: &Path) -> Result<PathBuf> {
        Ok(text(args, "answers")?.map_or_else(|| map.with_file_name(ANSWERS), |a| self.path(a)))
    }

    fn graph(&self, args: &Value) -> Result<(rusqlite::Connection, Graph)> {
        let db = store::open(&self.map_to_read(args)?)?;
        let graph = Graph::load(&db)?;
        Ok((db, graph))
    }

    // ---------- the tools ----------

    fn status(&self, args: &Value) -> Result<String> {
        let map = match self.named_map(args)? {
            Some(map) => map,
            None => match store::nearest(&self.here) {
                Some(map) => map,
                None => {
                    return Ok(format!(
                        "There is no map in {} or a folder above it.\n\
                         Make one with the `index` tool. Give it a repository, or a folder of repositories.\n",
                        self.here.display()
                    ));
                }
            },
        };
        let db = store::open(&map)?;
        let c = store::counts(&db)?;
        let repos = store::repositories(&db)?;
        let mut out = format!("Map: {}\nMade {} ago\n", map.display(), store::age(&map));
        out.push_str(&format!("{} repositories: {}\n", repos.len(), repos.join(", ")));
        out.push_str(&format!(
            "{} files, {} symbols, {} links ({} between repositories), {} unresolved uses\n",
            c.files, c.symbols, c.links, c.between, c.unresolved
        ));
        if c.unreadable > 0 {
            out.push_str(&format!("{} files have syntax that could not be read in full\n", c.unreadable));
        }
        let open = self.open_questions(&db, &self.answers(args, &map)?)?;
        out.push_str(&not_in_code(open.iter().map(|q| q.name.as_str())));
        out.push_str("Run `index` again after the code changes, or the answers are about the old code\n");
        Ok(out)
    }

    fn index(&self, args: &Value) -> Result<String> {
        let folders: Vec<PathBuf> = texts(args, "folders")?.iter().map(|f| self.path(f)).collect();
        if folders.is_empty() {
            bail!("`folders` needs a repository, or a folder of repositories");
        }
        let only = text(args, "only")?.unwrap_or("");
        // A new map goes into the working folder. It never replaces a map further up by surprise.
        let map = self.named_map(args)?.unwrap_or_else(|| self.here.join(store::FILE));
        may_write(&map, ".db", store::is_map)?;
        let answers = Answers::load(&self.answers(args, &map)?)?;
        let made = link::link(&world::load(&folders, only)?, &answers)?;
        store::save(&made, &map)?;
        let mut out = String::new();
        for repo in answers.not_read(&made.repos) {
            out.push_str(&format!("An answer names {repo}, but no repository with that name was read\n"));
        }
        out.push_str(&format!(
            "{} repositories, {} files, {} symbols, {} links, {} unresolved uses\n",
            made.repos.len(),
            made.files.len(),
            made.symbols.len(),
            made.links.len(),
            made.unresolved.len()
        ));
        let broken = made.files.iter().filter(|f| f.has_errors).count();
        if broken > 0 {
            out.push_str(&format!("{broken} files have syntax that could not be read in full\n"));
        }
        out.push_str(&format!("Wrote {}\n", map.display()));
        out.push_str(&not_in_code(made.questions.iter().map(|q| q.name.as_str())));
        Ok(out)
    }

    fn find(&self, args: &Value) -> Result<String> {
        let name = needed(args, "name")?;
        let (_, graph) = self.graph(args)?;
        let found: Vec<Target> = graph.find(name).into_iter().map(|s| graph.target(s)).collect();
        if found.is_empty() {
            return Ok(format!("{}\n", nothing(&graph, name)));
        }
        let mut out = String::new();
        for t in &found {
            let what = if t.name.is_empty() { "the whole file" } else { &t.name };
            out.push_str(&format!(
                "{} {what} in {}/{}:{}-{}  ask for it as `{}`\n",
                t.kind,
                t.repository,
                t.file,
                t.line,
                t.end_line,
                asked(&found, t)
            ));
        }
        Ok(out)
    }

    fn breaks(&self, args: &Value) -> Result<String> {
        let name = needed(args, "name")?;
        let show = Show { all: flag(args, "all")?, proof: flag(args, "proof")? };
        let (db, graph) = self.graph(args)?;
        let found = graph.find(name);
        match found[..] {
            [] => bail!("{}", nothing(&graph, name)),
            [target] => {
                let answer = graph.breaks(&db, target)?;
                if flag(args, "json")? {
                    Ok(serde_json::to_string(&answer)?)
                } else {
                    Ok(answer.text(show).replace("(--all shows them)", "(`all` shows them)"))
                }
            }
            _ => {
                let all: Vec<Target> = found.iter().map(|s| graph.target(*s)).collect();
                let mut out = format!("{name} can be any of these. Ask again with one of them:\n");
                for t in &all {
                    out.push_str(&format!("  {}\n", asked(&all, t)));
                }
                Ok(out)
            }
        }
    }

    fn links(&self, args: &Value) -> Result<String> {
        let kinds = texts(args, "kind")?;
        if let Some(wrong) = kinds.iter().find(|k| LinkKind::parse(k).is_none()) {
            let all: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
            bail!("{wrong} is not a kind of link. The kinds are {}", all.join(", "));
        }
        let limit = number(args, "limit", 100)?;
        let offset = number(args, "offset", 0)?;
        let mut links = store::links(&store::open(&self.map_to_read(args)?)?, &kinds)?;
        if let Some(path) = text(args, "path")? {
            links.retain(|l| l.from.contains(path) || l.to.contains(path));
        }
        let total = links.len();
        let page: Vec<_> = links.into_iter().skip(offset).take(limit).collect();
        let next = (offset + page.len() < total).then_some(offset + page.len());
        Ok(serde_json::to_string(&json!({ "total": total, "offset": offset, "next_offset": next, "links": page }))?)
    }

    fn open_questions(&self, db: &rusqlite::Connection, answers: &Path) -> Result<Vec<store::SavedQuestion>> {
        let answers = Answers::load(answers)?;
        let mut questions = store::questions(db)?;
        questions.retain(|q| answers.get(&q.repository, &q.name).is_none());
        Ok(questions)
    }

    fn questions(&self, args: &Value) -> Result<String> {
        let map = self.map_to_read(args)?;
        let answers = self.answers(args, &map)?;
        let questions = self.open_questions(&store::open(&map)?, &answers)?;
        if questions.is_empty() {
            return Ok("Every address and every database that the code uses is in the code, or has an answer\n".into());
        }
        Ok(serde_json::to_string(&json!({ "answers": answers, "questions": questions }))?)
    }

    fn answer(&self, args: &Value) -> Result<String> {
        let (repository, name) = (needed(args, "repository")?, needed(args, "name")?);
        let answer = Answer::read(needed(args, "answer")?)?;
        let map = self.map_to_read(args)?;
        let asked = store::questions(&store::open(&map)?)?;
        if !asked.iter().any(|q| q.repository == repository && q.name == name) {
            bail!("the map has no question {name} in {repository}. The `questions` tool lists them");
        }
        let file = self.answers(args, &map)?;
        may_write(&file, "answers.toml", |f| Answers::load(f).is_ok())?;
        let mut answers = Answers::load(&file)?;
        answers.set(repository, name, answer);
        answers.save(&file)?;
        Ok(format!("Wrote {}. Run `index` again to use it\n", file.display()))
    }

    fn view(&self, args: &Value) -> Result<String> {
        let map = self.map_to_read(args)?;
        let page = text(args, "page")?.map_or_else(|| map.with_file_name(PAGE), |p| self.path(p));
        let made_here = |p: &Path| std::fs::read_to_string(p).is_ok_and(|t| t.contains("<title>CodeZen</title>"));
        may_write(&page, ".html", made_here)?;
        std::fs::write(&page, view::page(&store::open(&map)?)?)
            .with_context(|| format!("cannot write {}", page.display()))?;
        Ok(format!(
            "Wrote {}. Open it in a browser\nIt holds the names of your code, so share it only with people who may see them\n",
            page.display()
        ))
    }
}

/// Whether a tool may write this file: one whose name ends as CodeZen's files do, that is not
/// there yet or that CodeZen made. An assistant can name any path, and a tool must never put a
/// map, an answer or a page in place of code or of anything else.
fn may_write(path: &Path, ending: &str, made_by_codezen: impl Fn(&Path) -> bool) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !name.ends_with(ending) {
        bail!("CodeZen writes only a file whose name ends with {ending}, not {}", path.display());
    }
    if path.exists() && !made_by_codezen(path) {
        bail!("{} is there and CodeZen did not make it, so it is left as it is", path.display());
    }
    Ok(())
}

/// What the code does not say and waits for an answer, as `codezen index` says it: addresses of
/// web calls, and the database of a repository's SQL. Nothing when there is none.
fn not_in_code<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let (databases, addresses): (Vec<&str>, Vec<&str>) = names.partition(|n| *n == tables::DATABASE);
    let many = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    let said = match (addresses.len(), databases.len()) {
        (0, 0) => return String::new(),
        (a, 0) => format!("{} not in the code", many(a, "address is", "addresses are")),
        (0, d) => format!("For {}, which database is used is not in the code", many(d, "repository", "repositories")),
        (a, d) => format!(
            "{} and the database of {} are not in the code",
            many(a, "address", "addresses"),
            many(d, "repository", "repositories")
        ),
    };
    format!("{said}. The `questions` tool lists them\n")
}

/// How to ask for one of the things that a name can mean
fn asked(all: &[Target], t: &Target) -> String {
    let place = format!("{}/{}", t.repository, t.file);
    // The same name can be written twice in one file. Then only the line says which.
    let same = all.iter().filter(|o| (&o.repository, &o.file, &o.name) == (&t.repository, &t.file, &t.name));
    match () {
        _ if t.name.is_empty() => place,
        _ if same.count() > 1 => format!("{place}:{}", t.line),
        _ => format!("{place}::{}", t.name),
    }
}

fn nothing(graph: &Graph, name: &str) -> String {
    let similar = graph.similar(name);
    let hint = if similar.is_empty() { String::new() } else { format!(". Similar: {}", similar.join(", ")) };
    format!("nothing is named {name}{hint}")
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked.filter(|v| PROTOCOLS.contains(v)).unwrap_or(PROTOCOLS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "codezen", "title": "CodeZen", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// ---------- arguments ----------

fn text<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => bail!("`{key}` must be text"),
    }
}

fn needed<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    text(args, key)?.filter(|t| !t.trim().is_empty()).with_context(|| format!("the call needs `{key}`"))
}

fn flag(args: &Value, key: &str) -> Result<bool> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => bail!("`{key}` must be true or false"),
    }
}

fn number(args: &Value, key: &str, default: usize) -> Result<usize> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(n) => Ok(n.as_u64().with_context(|| format!("`{key}` must be a whole number, 0 or more"))? as usize),
    }
}

/// A list of texts. One text alone is a list of one.
fn texts(args: &Value, key: &str) -> Result<Vec<String>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(all)) => all
            .iter()
            .map(|v| v.as_str().map(str::to_string).with_context(|| format!("each of `{key}` must be text")))
            .collect(),
        Some(_) => bail!("`{key}` must be a list of texts"),
    }
}

// ---------- what the assistant sees ----------

const TOOLS: [&str; 8] = ["status", "index", "find", "breaks", "links", "questions", "answer", "view"];

fn tools() -> Value {
    let map = json!({ "type": "string", "description": MAP });
    let answers = json!({
        "type": "string",
        "description": "The file with answers about addresses. Without it: codezen.answers.toml next to the map",
    });
    let looks = json!({ "readOnlyHint": true, "openWorldHint": false });
    // Every kind of link that the map holds, so that none is left out when a kind is added
    let kinds: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
    let writes = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    json!([
        {
            "name": "status",
            "title": "Where the map is",
            "description": "Where the map is, how old it is, and what it holds: repositories, files, symbols and links. \
                Call it first. It says how to make a map when there is none.",
            "inputSchema": { "type": "object", "properties": { "map": map, "answers": answers } },
            "annotations": looks,
        },
        {
            "name": "index",
            "title": "Make the map",
            "description": "Reads the code of repositories, in every language that CodeZen knows, and writes the map, codezen.db. A folder that holds .git is one \
                repository, and any other folder is a folder of repositories. Run it again after the code changes. \
                It reads the code and never runs or changes it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folders": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Repositories, or folders of repositories",
                    },
                    "only": { "type": "string", "description": "Read only repositories whose name starts with this" },
                    "map": { "type": "string", "description": "The file to write. Without it: codezen.db in the working folder" },
                    "answers": answers,
                },
                "required": ["folders"],
            },
            "annotations": writes,
        },
        {
            "name": "find",
            "title": "Find a name",
            "description": "Everything that a name can mean, with its file and lines, and the exact way to ask \
                `breaks` about each one. Use it when a name is short or common.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "`Ship.sail`, `sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`",
                    },
                    "map": map,
                },
                "required": ["name"],
            },
            "annotations": looks,
        },
        {
            "name": "breaks",
            "title": "What breaks",
            "description": "What breaks when you change a function, class, method or file, in every repository, and why. \
                DIRECT uses can break when the name or the parameters change. INDIRECT places reach it through \
                something else and may behave differently. TESTS that reach it are listed apart. NOT PROVEN uses \
                may be this one, so look at them yourself. Each use is certain or likely. When a name can mean \
                several things, it lists them, and you ask again with one.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "`Ship.sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`, with a file in any \
                            language. A path can start with the name of its repository, such as \
                            `berths/app/ship.py::Ship.sail`",
                    },
                    "proof": { "type": "boolean", "description": "Show the files and lines that prove each direct use" },
                    "all": { "type": "boolean", "description": "Show every place, however many there are" },
                    "json": {
                        "type": "boolean",
                        "description": "Answer in JSON, with every place and every proof. It can be long",
                    },
                    "map": map,
                },
                "required": ["name"],
            },
            "annotations": looks,
        },
        {
            "name": "links",
            "title": "Links",
            "description": "Links between symbols as JSON, a page at a time: who uses what, of which kind, on which \
                line, and whether it is certain or likely. Paths start with the name of the repository.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "array",
                        "items": { "type": "string", "enum": kinds },
                        "description": "Only these kinds",
                    },
                    "path": { "type": "string", "description": "Only links from or to a file whose path holds this" },
                    "limit": { "type": "integer", "minimum": 0, "description": "Links on one page, 100 without it" },
                    "offset": { "type": "integer", "minimum": 0, "description": "Where the page starts. Use next_offset" },
                    "map": map,
                },
            },
            "annotations": looks,
        },
        {
            "name": "questions",
            "title": "What the code does not say",
            "description": "Web calls whose address comes from a setting, such as `papers_url`, so the code does not \
                say which service they reach. And repositories whose SQL uses tables that neither they nor the \
                models they use define, so the code does not say which database it is: these have the name \
                `database`. Each has the lines that use it and the likely answers. CodeZen does not guess, so \
                these are not linked until somebody answers.",
            "inputSchema": { "type": "object", "properties": { "map": map, "answers": answers } },
            "annotations": looks,
        },
        {
            "name": "answer",
            "title": "Say where an address or a database goes",
            "description": "Keeps the answer to one of the `questions`: where an address goes, or which repository \
                defines the tables of a database. Only give an answer that the user gave you: CodeZen never \
                guesses, and neither should you. Run `index` again to use it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repository": { "type": "string", "description": "The repository that uses the setting or the SQL" },
                    "name": {
                        "type": "string",
                        "description": "The name of the setting, such as papers_url, or `database` for the SQL",
                    },
                    "answer": {
                        "type": "string",
                        "description": "The repository it goes to, with the start of the path if the address \
                            already has one, such as `document-store/document-desk`. For `database`, the repository \
                            that defines its tables. `outside` for somebody else's service or database",
                    },
                    "map": map,
                    "answers": answers,
                },
                "required": ["repository", "name", "answer"],
            },
            "annotations": writes,
        },
        {
            "name": "view",
            "title": "Write the page",
            "description": "Writes the whole map as one web page that works offline, codezen.html next to the map. \
                It holds the names of the code, so it should be shared only with people who may see them.",
            "inputSchema": {
                "type": "object",
                "properties": { "page": { "type": "string", "description": "The page to write" }, "map": map },
            },
            "annotations": writes,
        },
    ])
}
