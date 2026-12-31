//! Answers an AI assistant over the Model Context Protocol, on standard input and output.
//!
//! Each line is one JSON-RPC message. Most tools only read the map. `index`, `answer` and `view`
//! write the same files as the commands of the same name, and replace only such a file that CodeMozo
//! made. No tool runs or changes the code it reads.

use crate::ask::{Answer, Answers};
use crate::breaks::{self, Change, Graph, Show, Target};
use crate::map::LinkKind;
use crate::refresh::{self, Note};
use crate::{change, context, fresh, index, like, secrets, status, store, tables, tested, view};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// Versions of the protocol that this server speaks, the newest first
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "CodeMozo reads many repositories together, in many languages, and makes one map of them. \
It answers: if I change this function, class, method or file, what breaks, in every repository, and why? \
Call `status` first. Without a map, make one with `index`. Then call `context` before you change something \
that other code may use: it gives the definition, what breaks, the tests and what is not proven in one answer \
that fits a limit of size. Call `breaks` when you need every use of one thing. After a pull, a branch switch or a commit, CodeMozo \
refreshes the map itself, and the answer starts with \"Map updated\". When an answer starts with \"The map is older than the code\", run `index` again: \
it reads only the files that changed. DIRECT uses can break when the name or the parameters change, INDIRECT places \
may behave differently, and NOT PROVEN uses could be this one, so look at them yourself. Every link keeps \
the lines that prove it, and says whether it is certain or likely. CodeMozo never guesses by name alone.";

const ANSWERS: &str = "codemozo.answers.toml";

/// How a tool says to make the map again
const AGAIN: &str = "Run the `index` tool again";
const PAGE: &str = "codemozo.html";

/// What `map` means in every tool that reads the map
const MAP: &str = "The map to read. Without it: the map the server was started with, else codemozo.db in \
the working folder or the nearest folder above it";

pub struct Server {
    /// The folder that relative paths start from
    here: PathBuf,
    /// The map to use when a call names none
    map: Option<PathBuf>,
}

/// The folder that the server works in. Cursor starts it in the home folder, and names the folders that are
/// open in `WORKSPACE_FOLDER_PATHS`, with a comma between them. The first one is the project, unless the
/// server was started inside one of them.
pub fn project(here: PathBuf, open: &str) -> PathBuf {
    // The name of a folder can hold a comma too, so a piece that is no folder is read with the next one.
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut name = String::new();
    for piece in open.split(',') {
        name.push_str(piece);
        if Path::new(&name).is_absolute() && Path::new(&name).is_dir() {
            folders.push(PathBuf::from(std::mem::take(&mut name)));
        } else {
            name.push(',');
        }
    }
    let real = |f: &Path| f.canonicalize().unwrap_or_else(|_| f.to_path_buf());
    let inside = folders.iter().any(|f| real(&here).starts_with(real(f)));
    folders.into_iter().next().filter(|_| !inside).unwrap_or(here)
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
            "context" => Server::context,
            "check" => Server::check,
            "status" => Server::status,
            "index" => Server::index,
            "find" => Server::find,
            "search" => Server::search,
            "breaks" => Server::breaks,
            "tests" => Server::tests,
            "like" => Server::like,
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
            Err(_) => (format!("CodeMozo stopped inside {name}. Please report it, with the call that did this"), true),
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
            Some(map) if map.exists() => Ok(map),
            Some(map) => bail!(no_map_yet(&map)),
            None => store::nearest(&self.here).with_context(|| {
                format!("there is no map in {} or a folder above it. Make one with the `index` tool", self.here.display())
            }),
        }
    }

    /// The answers that belong with a map lie next to it.
    fn answers(&self, args: &Value, map: &Path) -> Result<PathBuf> {
        Ok(text(args, "answers")?.map_or_else(|| map.with_file_name(ANSWERS), |a| self.path(a)))
    }

    /// Opens the map for an answer, with what the answer says of it. A question about a patch is
    /// about an edit, and the map must stay as it was before the edit. Any other question
    /// refreshes an old map first, when that is allowed.
    fn open(&self, args: &Value, patch: bool) -> Result<(rusqlite::Connection, Note)> {
        let map = self.map_to_read(args)?;
        if patch {
            let db = store::open(&map)?;
            let note = refresh::as_it_is(&db);
            return Ok((db, note));
        }
        let note = refresh::before_answer(&map);
        Ok((store::open(&map)?, note))
    }

    fn graph(&self, args: &Value) -> Result<(rusqlite::Connection, Graph, Note)> {
        let (db, note) = self.open(args, false)?;
        let graph = Graph::load(&db)?;
        Ok((db, graph, note))
    }

    // ---------- the tools ----------

    fn status(&self, args: &Value) -> Result<String> {
        let map = match self.named_map(args)? {
            Some(map) if map.exists() => map,
            Some(map) => return Ok(no_map_yet(&map) + "\n"),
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
        let status = status::status(&map, &self.answers(args, &map)?)?;
        if flag(args, "json")? {
            return Ok(serde_json::to_string(&status)?);
        }
        Ok(status.text(AGAIN, "The `questions` tool lists them"))
    }

    /// What goes before an answer in text when the code changed since the map was made: that the
    /// map was refreshed, or that the answer is about the old code
    fn older(note: &Note) -> String {
        note.text(AGAIN).map(|w| format!("{w}\n\n")).unwrap_or_default()
    }

    fn index(&self, args: &Value) -> Result<String> {
        let folders: Vec<PathBuf> = texts(args, "folders")?.iter().map(|f| self.path(f)).collect();
        // A new map goes into the working folder. It never replaces a map further up by surprise.
        let map = self.named_map(args)?.unwrap_or_else(|| self.here.join(store::FILE));
        may_write(&map, ".db", store::is_map)?;
        // With no folder, the map is made again from the folders it was made from.
        let (folders, only) = match (folders.is_empty(), index::asked_before(&map)) {
            (false, _) => (folders, text(args, "only")?.unwrap_or("").to_string()),
            (true, Some(before)) => (before.folders, text(args, "only")?.map_or(before.only, str::to_string)),
            (true, None) => bail!("`folders` needs a repository, or a folder of repositories"),
        };
        // A desktop app may start the server in a folder where nobody can write, as `/`.
        let place = map.parent().unwrap_or(&self.here);
        if !can_write(place) {
            // Beside a repository and not in it, where the map could be committed
            let beside = if folders[0].join(".git").exists() { folders[0].parent() } else { Some(folders[0].as_path()) };
            let example = beside.filter(|f| can_write(f)).map_or(String::new(), |f| format!(" as {},", f.join(store::FILE).display()));
            bail!(
                "CodeMozo cannot write a map in {}. Give `map` a path in a folder of the user,{example} and give the same \
                 `map` to every later call",
                place.display()
            );
        }
        // Only the user chooses whether answers hide passwords, and whether text of the code is kept beside
        // the map. So a map that says nothing yet takes the choice of the map that the user works with, and
        // no other map gets around it.
        let users = self.map.clone().or_else(|| store::nearest(&self.here));
        let keep = index::keeps(&map).or_else(|| index::keeps(users.as_ref()?)).unwrap_or(true);
        let hide = store::chosen(&map).or_else(|| store::chosen(&users?));
        let index::Made { map: made, answers, files, left } = index::run(&folders, &only, &map, &self.answers(args, &map)?, keep, hide)?;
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
        if let Some(files) = files.filter(|f| f.kept > 0) {
            out.push_str(&format!("{} files did not change and were not read again, {} were read\n", files.kept, files.read));
        }
        if let Some(left) = left {
            out.push_str(&format!("{}\n", index::Made::about_left(&left)));
        }
        out.push_str(&not_in_code(made.questions.iter().map(|q| q.name.as_str())));
        // The assistant hears how many and not where. Only the user can choose, in a terminal.
        let db = store::open(&map)?;
        let hidden = store::hides_passwords(&db);
        if let Some(said) = secrets::told(&secrets::in_map(&db)?, hidden) {
            out.push_str(&said);
            if !hidden {
                out.push_str("Tell the user, who decides: `codemozo passwords` lists them, and `codemozo index --no-password` hides them in every answer\n");
            }
        }
        Ok(out)
    }

    fn search(&self, args: &Value) -> Result<String> {
        let words = needed(args, "words")?;
        let (db, note) = self.open(args, false)?;
        let all = flag(args, "all")?;
        let answer = crate::search::search(&db, words, if all { 0 } else { crate::search::MOST })?;
        if flag(args, "json")? {
            let mut answer = serde_json::to_value(&answer)?;
            answer["map"] = note.json(AGAIN);
            return Ok(serde_json::to_string(&answer)?);
        }
        Ok(format!("{}{}", Server::older(&note), answer.text(all)))
    }

    fn find(&self, args: &Value) -> Result<String> {
        let name = needed(args, "name")?;
        let (_db, graph, note) = self.graph(args)?;
        let found: Vec<Target> = graph.find(name).into_iter().map(|s| graph.target(s)).collect();
        let mut out = Server::older(&note);
        if found.is_empty() {
            return Ok(format!("{out}{}\n", nothing(&graph, name)));
        }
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

    fn context(&self, args: &Value) -> Result<String> {
        let (db, note) = self.open(args, text(args, "patch")?.is_some())?;
        let change = text(args, "change")?;
        let ask = context::Ask {
            name: text(args, "name")?,
            patch: text(args, "patch")?,
            repository: text(args, "repository")?,
            change: change.map(|c| Change::parse(c).with_context(|| format!("{c} is no kind of change. The kinds are {}", Change::names()))).transpose()?,
            task: text(args, "task")?,
            limit: number(args, "limit", 0)?,
            code: flag(args, "code")?,
            here: &self.here,
        };
        let answer = context::context_with(&db, &ask, &note, AGAIN).map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace("with --repository", "with `repository`")))?;
        if flag(args, "json")? { Ok(serde_json::to_string(&answer)?) } else { Ok(answer.text) }
    }

    fn check(&self, args: &Value) -> Result<String> {
        let Some(patch) = text(args, "patch")? else { bail!("give `patch`: what `git diff HEAD` prints in each repository that you changed, one after the other") };
        let db = store::open(&self.map_to_read(args)?)?;
        let answer = crate::check::check(&db, patch, &self.here)?;
        if flag(args, "json")? { Ok(serde_json::to_string(&answer)?) } else { Ok(answer.text(flag(args, "all")?)) }
    }

    fn breaks(&self, args: &Value) -> Result<String> {
        let show = Show { all: flag(args, "all")?, proof: flag(args, "proof")? };
        if let Some(patch) = text(args, "patch")? {
            let (db, note) = self.open(args, true)?;
            let review = change::review(&db, patch, text(args, "repository")?, &self.here)
                .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace("with --repository", "with `repository`")))?;
            if flag(args, "json")? {
                let mut answer = serde_json::to_value(&review)?;
                answer["map"] = note.json(AGAIN);
                return Ok(serde_json::to_string(&answer)?);
            }
            let older = note.text(AGAIN).map(|w| format!("\n{w}\n")).unwrap_or_default();
            let mut out = review.text(show);
            if flag(args, "tests")? {
                let mut tests = review.tests();
                tested::commands(&db, &mut tests);
                out.push_str(&format!("\n{}", breaks::tests_text(&tests, show.all)));
            }
            return Ok(out.replace("(--all shows them)", "(`all` shows them)") + &older);
        }
        let Some(name) = text(args, "name")? else { bail!("give `name`, to ask about one thing, or `patch`, to ask about a whole change") };
        let (db, graph, note) = self.graph(args)?;
        let found = graph.find(name);
        match found[..] {
            [] => bail!("{}", nothing(&graph, name)),
            [target] => {
                let change = text(args, "change")?;
                let change = change.map(|c| Change::parse(c).with_context(|| format!("{c} is no kind of change. The kinds are {}", Change::names()))).transpose()?;
                let mut answer = graph.breaks_by(&db, target, change)?;
                let listed = flag(args, "tests")?;
                if listed || flag(args, "json")? {
                    tested::commands(&db, &mut answer.tests);
                }
                if flag(args, "json")? {
                    let mut answer = serde_json::to_value(&answer)?;
                    answer["map"] = note.json(AGAIN);
                    Ok(serde_json::to_string(&answer)?)
                } else {
                    let tests = if listed { format!("\n{}", answer.tests_text(show.all)) } else { String::new() };
                    Ok(Server::older(&note) + &(answer.text(show) + &tests).replace("(--all shows them)", "(`all` shows them)"))
                }
            }
            _ => {
                let all: Vec<Target> = found.iter().map(|s| graph.target(*s)).collect();
                let mut out = format!("{}{name} can be any of these. Ask again with one of them:\n", Server::older(&note));
                for t in &all {
                    out.push_str(&format!("  {}\n", asked(&all, t)));
                }
                Ok(out)
            }
        }
    }

    /// The tests that reach one thing or a whole change, as `codemozo tests` lists them. It lists them
    /// and never runs one.
    fn tests(&self, args: &Value) -> Result<String> {
        let all = flag(args, "all")?;
        let (db, note, head, mut tests) = if let Some(patch) = text(args, "patch")? {
            let (db, note) = self.open(args, true)?;
            let review = change::review(&db, patch, text(args, "repository")?, &self.here)
                .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace("with --repository", "with `repository`")))?;
            let (head, tests) = (review.head(), review.tests());
            (db, note, head, tests)
        } else {
            let Some(name) = text(args, "name")? else { bail!("give `name`, to ask about one thing, or `patch`, to ask about a whole change") };
            let (db, graph, note) = self.graph(args)?;
            let found = graph.find(name);
            let target = match found[..] {
                [] => bail!("{}", nothing(&graph, name)),
                [target] => target,
                _ => {
                    let all: Vec<Target> = found.iter().map(|s| graph.target(*s)).collect();
                    let mut out = format!("{}{name} can be any of these. Ask again with one of them:\n", Server::older(&note));
                    for t in &all {
                        out.push_str(&format!("  {}\n", asked(&all, t)));
                    }
                    return Ok(out);
                }
            };
            let change = text(args, "change")?;
            let change = change.map(|c| Change::parse(c).with_context(|| format!("{c} is no kind of change. The kinds are {}", Change::names()))).transpose()?;
            let answer = graph.breaks_by(&db, target, change)?;
            (db, note, answer.head(), answer.tests)
        };
        tested::commands(&db, &mut tests);
        if flag(args, "json")? {
            return Ok(serde_json::to_string(&json!({ "version": breaks::VERSION, "tests": tests, "map": note.json(AGAIN) }))?);
        }
        let listed = format!("{head}\n{}", breaks::tests_text(&tests, all)).replace("(--all shows them)", "(`all` shows them)");
        Ok(Server::older(&note) + &listed)
    }

    /// The pieces that make up something in the code, as `codemozo like` lists them. It writes no code.
    fn like(&self, args: &Value) -> Result<String> {
        let Some(word) = text(args, "name")? else { bail!("give `name`: the class that the new code should be like") };
        let (db, note) = self.open(args, false)?;
        let ask = like::Ask { word, repository: text(args, "repository")?, inside: text(args, "folder")?, code: flag(args, "code")? };
        let answer = like::like(&db, &ask).map_err(|e| {
            let said = format!("{e:#}").replace("with --repository", "with `repository`");
            anyhow::anyhow!("{}", said.replace("Run `codemozo index` and ask again", &format!("{AGAIN} and ask again")))
        })?;
        if flag(args, "json")? {
            let mut json = serde_json::to_value(&answer)?;
            json["map"] = note.json(AGAIN);
            return Ok(json.to_string());
        }
        Ok(Server::older(&note) + &answer.text())
    }

    fn links(&self, args: &Value) -> Result<String> {
        let kinds = texts(args, "kind")?;
        if let Some(wrong) = kinds.iter().find(|k| LinkKind::parse(k).is_none()) {
            let all: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
            bail!("{wrong} is not a kind of link. The kinds are {}", all.join(", "));
        }
        let limit = number(args, "limit", 100)?;
        let offset = number(args, "offset", 0)?;
        let (db, note) = self.open(args, false)?;
        let mut links = store::links(&db, &kinds)?;
        if let Some(path) = text(args, "path")? {
            links.retain(|l| l.from.contains(path) || l.to.contains(path));
        }
        let total = links.len();
        let page: Vec<_> = links.into_iter().skip(offset).take(limit).collect();
        let next = (offset + page.len() < total).then_some(offset + page.len());
        let map = note.json(AGAIN);
        Ok(serde_json::to_string(&json!({ "total": total, "offset": offset, "next_offset": next, "links": page, "map": map }))?)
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
        let db = store::open(&map)?;
        let questions = self.open_questions(&db, &answers)?;
        if questions.is_empty() {
            let older = Server::older(&refresh::as_it_is(&db));
            return Ok(format!("{older}Every address and every database that the code uses is in the code, or has an answer\n"));
        }
        Ok(serde_json::to_string(&json!({ "answers": answers, "questions": questions, "map": fresh::check(&db).json(AGAIN) }))?)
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
        may_write(&page, ".html", view::is_page)?;
        let older = Server::older(&refresh::before_answer(&map));
        std::fs::write(&page, view::page(&store::open(&map)?)?)
            .with_context(|| format!("cannot write {}", page.display()))?;
        Ok(format!(
            "{older}Wrote {}. Open it in a browser\nIt holds the names of your code, so share it only with people who may see them\n",
            page.display()
        ))
    }
}

/// What to do when the map that was named is not there, as before the first `index`
fn no_map_yet(map: &Path) -> String {
    let beside = map.parent().unwrap_or(Path::new("."));
    format!(
        "There is no map at {} yet. Make it with the `index` tool: give it a repository, or a folder of repositories, as {}, \
         and `map` as {}",
        map.display(),
        beside.display(),
        map.display()
    )
}

/// Whether a new file can be made in this folder. Only trying it says so on every system.
fn can_write(folder: &Path) -> bool {
    let probe = folder.join(format!("{}.new.{}", store::FILE, std::process::id()));
    let made = std::fs::File::options().write(true).create_new(true).open(&probe).is_ok();
    if made {
        let _ = std::fs::remove_file(&probe);
    }
    made
}

/// Whether a tool may write this file: one whose name ends as CodeMozo's files do, that is not
/// there yet or that CodeMozo made. An assistant can name any path, and a tool must never put a
/// map, an answer or a page in place of code or of anything else.
fn may_write(path: &Path, ending: &str, made_by_codemozo: impl Fn(&Path) -> bool) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !name.ends_with(ending) {
        bail!("CodeMozo writes only a file whose name ends with {ending}, not {}", path.display());
    }
    if path.exists() && !path.is_file() {
        bail!("{} is no file", path.display());
    }
    store::may_replace(path, made_by_codemozo)
}

/// What the code does not say and waits for an answer, as `codemozo index` says it: addresses of
/// web calls, and the database of a repository's SQL. Nothing when there is none.
fn not_in_code<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let (databases, addresses): (Vec<&str>, Vec<&str>) = names.partition(|n| *n == tables::DATABASE);
    status::not_in_code(addresses.len(), databases.len()).map(|said| format!("{said}. The `questions` tool lists them\n")).unwrap_or_default()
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
        "serverInfo": { "name": "codemozo", "title": "CodeMozo", "version": env!("CARGO_PKG_VERSION") },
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

const TOOLS: [&str; 13] = ["context", "check", "status", "index", "find", "search", "breaks", "tests", "like", "links", "questions", "answer", "view"];

fn tools() -> Value {
    let map = json!({ "type": "string", "description": MAP });
    let answers = json!({
        "type": "string",
        "description": "The file with answers about addresses. Without it: codemozo.answers.toml next to the map",
    });
    let looks = json!({ "readOnlyHint": true, "openWorldHint": false });
    // Every kind of link that the map holds, so that none is left out when a kind is added
    let kinds: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
    let writes = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    json!([
        {
            "name": "context",
            "title": "Before you edit",
            "description": "Call it once, before you edit a function, class, method, field or file that other code may \
                use. One short answer with every use that breaks in every repository, as file and line, the most \
                certain first, then what it is tied to (contracts, routes, tables, settings), the tests that reach \
                it with the command that runs them, and what is not proven. It names places in other files and other \
                repositories that a search of this folder does not show. Read only the places that you must edit. \
                After your edits, call `check` once: it lists the uses that your change left as they were.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "`Ship.sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`, with a file in any                             language. A path can start with the name of its repository",
                    },
                    "patch": {
                        "type": "string",
                        "description": "The text of a patch, as `git diff` prints it. Use it instead of `name`. The map must                             be of the code before the change",
                    },
                    "change": {
                        "type": "string",
                        "enum": ["rename", "remove", "parameters", "returns", "type", "route", "body"],
                        "description": "With `name`: the kind of change, so that only what it breaks is listed. Without                             it, every use that can break is listed",
                    },
                    "task": {
                        "type": "string",
                        "description": "What you are about to do, in a few words. When it names one kind of change, such                             as `rename`, that kind is used, and the answer says so",
                    },
                    "code": {
                        "type": "boolean",
                        "description": "Show the lines of code of the definition and around each use. The answer is several \
                            times longer, so leave it out unless you would read those lines anyway",
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Leave it out. The most that the answer may be, in tokens: 1500 without it, or 4000 \
                            with `code`. Ask for more only when the answer says that something you need was LEFT OUT",
                    },
                    "repository": {
                        "type": "string",
                        "description": "The repository that the patch is of. Needed only when several have files at its paths",
                    },
                    "json": { "type": "boolean", "description": "Answer in JSON: the text, its size, what was left out, and every place" },
                    "map": map,
                },
            },
            "annotations": looks,
        },
        {
            "name": "check",
            "title": "After you edit",
            "description": "Call it once after your edits, before you say that you are done. It lists the uses of what \
                your change breaks that your change did not edit, in every repository, as file and line: a caller in \
                another file or another repository that still has the old name or the old parameters. The answer is \
                short, and says so when nothing is left. Give it what `git diff HEAD` prints in each repository that \
                you changed, one after the other. With a shell, `git diff HEAD | codemozo check` does the same and \
                costs less. Do not run `index` between your edit and this check: the map must be of the code before \
                the change.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "patch": {
                        "type": "string",
                        "description": "The text of the patches, as `git diff HEAD` prints them, one repository after the other",
                    },
                    "all": { "type": "boolean", "description": "List every place. Without it, the first 12" },
                    "json": { "type": "boolean", "description": "Answer in JSON" },
                    "map": map,
                },
                "required": ["patch"],
            },
            "annotations": looks,
        },
        {
            "name": "status",
            "title": "Where the map is",
            "description": "How far to trust the map: where it is, when it was made, whether the code changed since \
                and in which repositories, the files read in each language and format, how many links are certain \
                and how many likely, the main reasons of unresolved uses, and the questions that wait for an answer. \
                Call it first. It says how to make a map when there is none.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "map": map,
                    "answers": answers,
                    "json": { "type": "boolean", "description": "Answer in JSON, with the same numbers" },
                },
            },
            "annotations": looks,
        },
        {
            "name": "index",
            "title": "Make the map",
            "description": "Reads the code of repositories, in every language that CodeMozo knows, and writes the map, codemozo.db. A folder that holds .git is one \
                repository, and any other folder is a folder of repositories. Run it again after the code changes: \
                without `folders` it reads the folders of the last time, and only the files that changed are read \
                again. It reads the code and never runs or changes it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folders": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Repositories, or folders of repositories. Without it: the folders that the map was made from",
                    },
                    "only": { "type": "string", "description": "Read only repositories whose name starts with this" },
                    "map": { "type": "string", "description": "The file to write. Without it: codemozo.db in the working folder" },
                    "answers": answers,
                },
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
            "name": "search",
            "title": "Search by words",
            "description": "The places that a few words name, as `remove slip` or `invoice total`, when you do not \
                know the name of the thing. The words are looked for in names, in the paths of files and routes, in the \
                names of tables and in the first line of a comment. Places are found by their words, not by their \
                meaning: a place that serves a route stands first, code before its tests. Then ask `context` about one.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "words": { "type": "string", "description": "A few words that name the thing, as `login` or `invoice total`" },
                    "all": { "type": "boolean", "description": "List every place, and say for each one which words it has" },
                    "json": { "type": "boolean", "description": "Give the answer as JSON" },
                    "map": map,
                },
                "required": ["words"],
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
                several things, it lists them, and you ask again with one. With `patch` instead of `name`, it \
                answers about a whole change, for a review: everything that the patch removes, changes on its \
                first line or changes inside, each with its uses in every repository. Give it what \
                `git diff` prints. The map must be of the code before the change.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "`Ship.sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`, with a file in any \
                            language. A path can start with the name of its repository, such as \
                            `berths/app/ship.py::Ship.sail`",
                    },
                    "patch": {
                        "type": "string",
                        "description": "The text of a patch in the unified format, as `git diff main...HEAD` or `git diff HEAD` \
                            prints it, with paths from the top of its repository. Use it instead of `name`",
                    },
                    "change": {
                        "type": "string",
                        "enum": ["rename", "remove", "parameters", "returns", "type", "route", "body"],
                        "description": "With `name`: the kind of change, so that only what it breaks is listed. \
                            `rename` or `remove`: every use. `parameters`: a new parameter that must be given, so the \
                            callers. `returns`: what a function gives back, or `type` for a field or a column. `route`: \
                            the path or the method of a route, so the web calls. `body`: only the inside, so nothing \
                            breaks. A patch says the kind by itself",
                    },
                    "repository": {
                        "type": "string",
                        "description": "The repository that the patch is of. Needed only when several have files at its paths",
                    },
                    "tests": {
                        "type": "boolean",
                        "description": "List each test that reaches it: first the tests that use it, then the tests that \
                            reach it through other code, with the command that the repository's own files give for \
                            them. CodeMozo lists them and never runs one",
                    },
                    "proof": { "type": "boolean", "description": "Show the files and lines that prove each direct use" },
                    "all": { "type": "boolean", "description": "Show every place, however many there are" },
                    "json": {
                        "type": "boolean",
                        "description": "Answer in JSON, with every place and every proof. It can be long",
                    },
                    "map": map,
                },
                
            },
            "annotations": looks,
        },
        {
            "name": "tests",
            "title": "Tests that reach a change",
            "description": "The tests that reach a function, class, method or file, or a whole change: first the tests \
                that use it, then the tests that reach it through other code, each with its file and line and the \
                command that the repository's own files give for it, as `make test`. Call it after a change, to \
                know which tests to run. CodeMozo lists them and never runs one. A test that is not listed may \
                still reach the change by a way that the map does not prove. Give `name` for one thing, or \
                `patch` for a whole change, as `git diff` prints it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "`Ship.sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`, with a file in any \
                            language. A path can start with the name of its repository",
                    },
                    "patch": {
                        "type": "string",
                        "description": "The text of a patch in the unified format, as `git diff HEAD` prints it, with \
                            paths from the top of its repository. Use it instead of `name`",
                    },
                    "change": {
                        "type": "string",
                        "enum": ["rename", "remove", "parameters", "returns", "type", "route", "body"],
                        "description": "With `name`: the kind of change, which the answer names. A patch says the kind by itself",
                    },
                    "repository": {
                        "type": "string",
                        "description": "The repository that the patch is of. Needed only when several have files at its paths",
                    },
                    "all": { "type": "boolean", "description": "Show every test, however many there are" },
                    "json": { "type": "boolean", "description": "Answer in JSON, as `codemozo tests --json` does" },
                    "map": map,
                },
            },
            "annotations": looks,
        },
        {
            "name": "like",
            "title": "What to write for one more like this",
            "description": "The pieces that make up something the code already has, in the order to write one more like \
                it: first what to copy, then what only uses it and may need the new one beside it, such as a \
                router, an import or a list. Call it before the first edit when the user asks to add something \
                that is like what is there. Then do one piece at a time, and do not stop after the copies: new \
                code that nothing uses does nothing. It starts at the class with this name, and cuts Python and \
                TypeScript files. Tests and migrations are left out. It can miss a place, so run the project's \
                own checks after. CodeMozo writes no code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The class that the new code should be like, as `ItemService`" },
                    "repository": { "type": "string", "description": "The repository. Needed only when the name is in more than one" },
                    "folder": { "type": "string", "description": "Only files in this folder of the repository, as `backend/app`" },
                    "code": { "type": "boolean", "description": "Show the lines of code of each piece" },
                    "json": { "type": "boolean", "description": "Answer in JSON, as `codemozo like --json` does" },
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
                `database`. Each has the lines that use it and the likely answers. CodeMozo does not guess, so \
                these are not linked until somebody answers.",
            "inputSchema": { "type": "object", "properties": { "map": map, "answers": answers } },
            "annotations": looks,
        },
        {
            "name": "answer",
            "title": "Say where an address or a database goes",
            "description": "Keeps the answer to one of the `questions`: where an address goes, or which repository \
                defines the tables of a database. Only give an answer that the user gave you: CodeMozo never \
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
            "description": "Writes the whole map as one web page that works offline, codemozo.html next to the map. \
                It holds the names of the code, so it should be shared only with people who may see them.",
            "inputSchema": {
                "type": "object",
                "properties": { "page": { "type": "string", "description": "The page to write" }, "map": map },
            },
            "annotations": writes,
        },
    ])
}
