//! One answer with what an assistant needs before it edits, inside a limit of size.
//!
//! The short form names each place as file and line and shows no code. An assistant reads every
//! answer again on each turn after it, so the short form is what an assistant gets unless it asks
//! for the lines of code.
//!
//! The parts come in the order of how much they matter: the definition with its exact lines, the
//! uses that break with the lines around each, what the code is tied to, the tests that reach
//! it, what is not proven, and whether the map is older than the code. When the limit is
//! reached, the rest is cut from the end, and the answer says how much of what was cut.
//!
//! The size is counted in characters and said in tokens, at four characters to a token. That is
//! an estimate, and the answer says so. The lines of code are read from the files when the
//! answer is made, because the map holds no code.

use crate::breaks::{self, Breaks, Change, Graph, NotProven, Place, Test, Tied};
use crate::change::{self, How};
use crate::{cache, tested};
use anyhow::{Result, bail};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The limit in tokens when none is given
pub const LIMIT: usize = 4000;

/// The limit in tokens of the short form, without the lines of code, when none is given
pub const SHORT: usize = 1500;

/// The smallest limit. Below it, not even the name and the count fit.
pub const SMALLEST: usize = 200;

/// How many characters count as one token
const PER_TOKEN: usize = 4;

/// The room that is kept for the last lines: what was left out, and the count
const LAST_LINES: usize = 420;

/// How many tests are shown one by one. The rest are counted by file.
const TESTS_SHOWN: usize = 12;

/// How many of the uses that only run the code are shown with their lines
const RUNS_SHOWN: usize = 3;

/// The longest line of code that is shown whole
const WIDEST: usize = 160;

/// What is asked for
pub struct Ask<'a> {
    /// A name, as `Ship.sail`, `file.py::Ship.sail` or `file.py:12`
    pub name: Option<&'a str>,
    /// Or a change, as a patch that `git diff` wrote
    pub patch: Option<&'a str>,
    /// The repository that the patch is of
    pub repository: Option<&'a str>,
    pub change: Option<Change>,
    /// What the assistant is about to do, in a few words
    pub task: Option<&'a str>,
    /// The limit in tokens. 0 is [`LIMIT`], or [`SHORT`] without the lines of code.
    pub limit: usize,
    /// Show the lines of code: the definition, and the lines around each use. Without them
    /// each place is one line, as file and line.
    pub code: bool,
    /// The working folder
    pub here: &'a Path,
}

impl Default for Ask<'_> {
    fn default() -> Self {
        Ask { name: None, patch: None, repository: None, change: None, task: None, limit: 0, code: true, here: Path::new(".") }
    }
}

#[derive(Debug, Serialize)]
pub struct Context {
    pub version: u32,
    pub text: String,
    /// The limit, in tokens
    pub limit: usize,
    /// The size of the text: its characters, and tokens at four characters each
    pub tokens: usize,
    pub characters: usize,
    /// What did not fit, and how many
    pub left_out: Vec<LeftOut>,
    /// Every place that the text shows, for a program
    pub places: Vec<Shown>,
    /// Whether the code changed since the map was made
    pub map: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LeftOut {
    pub what: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    /// definition, change, breaks, runs, tied, test or not_proven
    pub part: &'static str,
    pub repository: String,
    pub file: String,
    pub line: u32,
}

// ---------- the lines of the code ----------

/// Reads the files of the code where the map says they are, each one once
struct Code<'a> {
    db: &'a Connection,
    roots: HashMap<String, Option<PathBuf>>,
    /// The lines of a file, and whether the file is as the map read it
    files: HashMap<(String, String), Option<(Vec<String>, bool)>>,
    /// The lines that the answer shows already, so that none is shown twice
    shown: HashSet<(String, String, u32)>,
    /// The short form: no line of code is shown
    off: bool,
}

impl Code<'_> {
    fn file(&mut self, repository: &str, path: &str) -> Option<&(Vec<String>, bool)> {
        let key = (repository.to_string(), path.to_string());
        if !self.files.contains_key(&key) {
            let db = self.db;
            let root = self.roots.entry(repository.to_string()).or_insert_with(|| {
                let found: Option<String> = db
                    .query_row("SELECT o.path FROM root o JOIN repository r ON r.id = o.repository WHERE r.name = ?1", [repository], |r| r.get(0))
                    .ok();
                found.map(PathBuf::from)
            });
            let text = root.as_ref().and_then(|root| std::fs::read_to_string(root.join(path)).ok());
            let read = text.map(|text| {
                let known: Option<Option<String>> = db
                    .query_row(
                        "SELECT s.hash FROM source s JOIN repository r ON r.id = s.repository WHERE r.name = ?1 AND s.path = ?2",
                        [repository, path],
                        |r| r.get(0),
                    )
                    .ok();
                let same = known.flatten().is_none_or(|hash| cache::hash(text.as_bytes()) == hash);
                (text.lines().map(str::to_string).collect(), same)
            });
            self.files.insert(key.clone(), read);
        }
        self.files.get(&key).and_then(Option::as_ref)
    }

    /// Lines of a file with their numbers, without the ones that were shown before. Empty lines
    /// at both ends are left out.
    fn lines(&mut self, repository: &str, path: &str, from: u32, to: u32) -> String {
        if self.off {
            return String::new();
        }
        let Some((lines, _)) = self.file(repository, path) else { return String::new() };
        let mut rows: Vec<(u32, String)> = (from.max(1)..=to).filter_map(|n| lines.get(n as usize - 1).map(|l| (n, l.trim_end().to_string()))).collect();
        rows.retain(|(n, _)| !self.shown.contains(&(repository.to_string(), path.to_string(), *n)));
        while rows.first().is_some_and(|(_, l)| l.is_empty()) {
            rows.remove(0);
        }
        while rows.last().is_some_and(|(_, l)| l.is_empty()) {
            rows.pop();
        }
        let mut out = String::new();
        for (n, line) in rows {
            self.shown.insert((repository.to_string(), path.to_string(), n));
            let cut: String = line.chars().take(WIDEST).collect();
            let more = if cut.len() < line.len() { " ..." } else { "" };
            out.push_str(&format!("{n:>5}  {cut}{more}\n"));
        }
        out
    }
}

// ---------- the text, inside its limit ----------

struct Out {
    text: String,
    /// The characters of the text, and how many it may have before the last lines
    used: usize,
    room: usize,
    /// Something did not fit. Nothing comes after it, so that the order stays the order of what matters.
    full: bool,
    left_out: Vec<LeftOut>,
    places: Vec<Shown>,
}

impl Out {
    fn fits(&self, block: &str) -> bool {
        !self.full && self.used + block.chars().count() <= self.room
    }

    /// Adds a block when there is room for it, and counts it as left out when there is not.
    fn add(&mut self, what: &str, count: usize, block: &str, places: Vec<Shown>) -> bool {
        if !self.fits(block) {
            self.full = true;
            self.left(what, count);
            return false;
        }
        self.text.push_str(block);
        self.used += block.chars().count();
        self.places.extend(places);
        true
    }

    fn left(&mut self, what: &str, count: usize) {
        if count == 0 {
            return;
        }
        match self.left_out.iter_mut().find(|l| l.what == what) {
            Some(old) => old.count += count,
            None => self.left_out.push(LeftOut { what: what.to_string(), count }),
        }
    }
}

fn many(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn in_repos<'p>(places: impl Iterator<Item = &'p Place>) -> String {
    let repos: BTreeSet<&str> = places.map(|p| &*p.repository).collect();
    if repos.len() == 1 { "1 repository".into() } else { format!("{} repositories", repos.len()) }
}

fn shown(part: &'static str, at: &Place) -> Shown {
    Shown { part, repository: at.repository.clone(), file: at.file.clone(), line: at.line }
}

/// One use: its place, what it does, and the lines around it
fn use_block(code: &mut Code, at: &Place, says: &str, sureness: &str) -> String {
    let maybe = if sureness == "likely" { "  (likely)" } else { "" };
    let lines = code.lines(&at.repository, &at.file, at.line.saturating_sub(1), at.line + 1);
    format!("{}/{}:{}  {} {says}{maybe}\n{lines}", at.repository, at.file, at.line, breaks::who(at))
}

/// The kind of change that the words of a task name, when they name one and only one
fn from_task(task: &str) -> Option<Change> {
    let text = task.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.split(|c: char| !c.is_alphanumeric()).any(|t| t == *w));
    let found: Vec<Change> = [
        (Change::Rename, &["rename", "renames", "renamed", "renaming"][..]),
        (Change::Remove, &["remove", "removes", "removed", "delete", "deletes", "deleted", "drop", "drops", "dropped"][..]),
        (Change::Parameters, &["parameter", "parameters", "argument", "arguments"][..]),
        (Change::Returns, &["return", "returns", "response", "type"][..]),
        (Change::Route, &["route", "path", "endpoint", "url"][..]),
    ]
    .into_iter()
    .filter(|(_, words)| has(words))
    .map(|(change, _)| change)
    .collect();
    match found[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// One thing that is asked about: its answer, and where the text says it
struct Subject {
    answer: Breaks,
    symbol: Option<usize>,
    /// For a patch: the heading of its kind, and the line that names it
    how: Option<How>,
}

/// The uses of one subject that break, then the ones that run it, then what keeps working
fn uses(out: &mut Out, code: &mut Code, subject: &Subject, alone: bool) {
    let answer = &subject.answer;
    let mut direct: Vec<&breaks::Direct> = answer.direct.iter().filter(|d| !d.hop.at.is_test).collect();
    // The most certain first, and each repository together
    direct.sort_by_key(|d| (d.hop.sureness == "likely", d.hop.at.repository.clone(), d.hop.at.file.clone(), d.hop.at.line));
    let title = answer.title();
    let mut head = match (alone, direct.is_empty()) {
        (true, true) if title.contains("nothing") => format!("\n{title}\n"),
        (true, true) => format!("\n{title}\n  nothing that was read\n"),
        (true, false) => format!("\n{title}\n  {} in {}\n", many(direct.len(), "use"), in_repos(direct.iter().map(|d| &d.hop.at))),
        (false, true) => "  no use that was read breaks\n".to_string(),
        (false, false) => String::new(),
    };
    if direct.is_empty() {
        out.add("uses", 0, &head, Vec::new());
    }
    for d in direct {
        let block = std::mem::take(&mut head) + &use_block(code, &d.hop.at, &breaks::said(&d.hop), d.hop.sureness);
        out.add("uses", 1, &block, vec![shown("breaks", &d.hop.at)]);
    }
    let mut runs: Vec<&breaks::Spared> = answer.spared.iter().filter(|s| s.differs && !s.hop.at.is_test).collect();
    runs.sort_by_key(|s| (s.hop.sureness == "likely", s.hop.at.repository.clone(), s.hop.at.file.clone(), s.hop.at.line));
    let mut head = match runs.is_empty() {
        true => String::new(),
        false => format!("\nRUNS IT: may behave differently\n  {} in {}\n", many(runs.len(), "use"), in_repos(runs.iter().map(|s| &s.hop.at))),
    };
    // These do not break, so only the first few are shown with their lines.
    let more = runs.len().saturating_sub(RUNS_SHOWN);
    for s in runs.into_iter().take(RUNS_SHOWN) {
        let block = std::mem::take(&mut head) + &use_block(code, &s.hop.at, &breaks::said(&s.hop), s.hop.sureness);
        out.add("uses that run it", 1, &block, vec![shown("runs", &s.hop.at)]);
    }
    if more > 0 {
        out.add("uses that run it", more, &format!("  and {more} more that run it. `breaks` lists them all\n"), Vec::new());
    }
    let mut keeps: BTreeMap<&str, usize> = BTreeMap::new();
    answer.spared.iter().filter(|s| !s.differs && !s.hop.at.is_test).for_each(|s| *keeps.entry(s.why).or_default() += 1);
    for (why, count) in keeps {
        out.add("uses that keep working", count, &format!("\nKEEPS WORKING: {} that {why}\n", many(count, "use")), Vec::new());
    }
    let far: Vec<&breaks::Indirect> = answer.indirect.iter().filter(|i| !i.at.is_test).collect();
    if !far.is_empty() {
        let line = format!("\nREACHED THROUGH THESE: {} in {} may behave differently\n", many(far.len(), "place"), in_repos(far.iter().map(|i| &i.at)));
        out.add("places that are reached through the uses", far.len(), &line, Vec::new());
    }
}

/// The answer about a name or a patch, inside the limit. `again` says how to make the map again.
pub fn context(db: &Connection, ask: &Ask, again: &str) -> Result<Context> {
    context_with(db, ask, &crate::refresh::as_it_is(db), again)
}

/// As [`context`], with what is already known of the map: whether it is older than the code, or
/// was just refreshed
pub fn context_with(db: &Connection, ask: &Ask, note: &crate::refresh::Note, again: &str) -> Result<Context> {
    let limit = match (ask.limit, ask.code) {
        (0, true) => LIMIT,
        (0, false) => SHORT,
        (limit, _) => limit,
    };
    if limit < SMALLEST {
        bail!("the limit is {limit} tokens. The smallest answer needs {SMALLEST}");
    }
    let graph = Graph::load(db)?;
    let mut code = Code { db, roots: HashMap::new(), files: HashMap::new(), shown: HashSet::new(), off: !ask.code };
    let task = ask.task.map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(200).collect::<String>());
    let mut notes: Vec<String> = Vec::new();

    // What is asked about, and the first lines
    let mut subjects: Vec<Subject> = Vec::new();
    let mut head;
    let mut quiet = String::new();
    match (ask.name, ask.patch) {
        (_, Some(patch)) => {
            let review = change::review(db, patch, ask.repository, ask.here)?;
            head = review.head();
            let named = |all: &[breaks::Target]| all.iter().map(|t| if t.name.is_empty() { t.file.clone() } else { t.name.clone() }).collect::<Vec<_>>().join(", ");
            if !review.unused.is_empty() {
                quiet.push_str(&format!("\nNOT USED by code that was read: {}\n", named(&review.unused)));
            }
            if !review.no_effect.is_empty() {
                quiet.push_str(&format!("\nNOTHING THAT A USE CAN SEE on the first line of: {}\n", named(&review.no_effect)));
            }
            if !review.new_files.is_empty() || !review.not_in_map.is_empty() {
                quiet.push_str(&format!("\nNOT IN THE MAP: {}, {} that the map does not hold\n", many(review.new_files.len(), "new file"), many(review.not_in_map.len(), "file")));
            }
            notes.extend(review.notes);
            for change in review.changes {
                let t = &change.breaks.target;
                let symbol = graph.find(&format!("{}/{}:{}", t.repository, t.file, t.line)).into_iter().find(|s| graph.target(*s) == *t);
                subjects.push(Subject { answer: change.breaks, symbol, how: Some(change.how) });
            }
        }
        (Some(name), None) => {
            let found = graph.find(name);
            let target = match found[..] {
                [target] => target,
                [] => {
                    let similar = graph.similar(name);
                    let hint = if similar.is_empty() { String::new() } else { format!(". Similar: {}", similar.join(", ")) };
                    bail!("nothing is named {name}{hint}");
                }
                _ => {
                    let all: Vec<breaks::Target> = found.iter().map(|s| graph.target(*s)).collect();
                    let mut said = format!("{name} can be any of these. Ask again with one of them:");
                    for t in &all {
                        // The same name can be written twice in one file. Then only the line says which.
                        let same = all.iter().filter(|o| (&o.repository, &o.file, &o.name) == (&t.repository, &t.file, &t.name)).count();
                        let place = format!("{}/{}", t.repository, t.file);
                        said.push_str(&match () {
                            _ if t.name.is_empty() => format!("\n  {place}"),
                            _ if same > 1 => format!("\n  {place}:{}", t.line),
                            _ => format!("\n  {place}::{}", t.name),
                        });
                    }
                    bail!("{said}");
                }
            };
            // The kind of change: what is given, or else what the words of the task name.
            let guessed = ask.change.is_none().then(|| task.as_deref().and_then(from_task)).flatten().filter(|c| graph.fits(*c, target).is_ok());
            let answer = graph.breaks_by(db, target, ask.change.or(guessed))?;
            let t = &answer.target;
            let name = if t.name.is_empty() { &t.file } else { &t.name };
            let lines = if t.end_line > t.line { format!("{}-{}", t.line, t.end_line) } else { t.line.to_string() };
            head = format!("{name}\n  {} in {}/{}:{lines}\n", t.kind, t.repository, t.file);
            if let Some(change) = answer.change {
                let from = if guessed.is_some() { " (read from the task)" } else { "" };
                head.push_str(&format!("  the change: {}{from}\n", change.said()));
            }
            subjects.push(Subject { answer, symbol: Some(target), how: None });
        }
        (None, None) => bail!("give `name`, to ask about one thing, or `patch`, to ask about a whole change"),
    }
    if let Some(task) = &task {
        head.push_str(&format!("  the task: {task}\n"));
    }

    // The last lines are always there, so their room is kept from the start.
    let older = note.text(again);
    let mut map = match (&older, note.fresh.known) {
        (Some(warning), _) => format!("\nMAP: {warning}\n"),
        (None, true) => "\nMAP: as new as the code\n".to_string(),
        (None, false) => "\nMAP: it does not say where its code is, so nobody can say whether the code changed\n".to_string(),
    };
    for note in &notes {
        map.push_str(&format!("NOT CHECKED: {note}\n"));
    }
    let all = limit * PER_TOKEN;
    let kept = map.chars().count() + LAST_LINES;
    let mut out = Out { text: String::new(), used: 0, room: all.saturating_sub(kept), full: false, left_out: Vec::new(), places: Vec::new() };
    // The first lines are the answer's own name, so they are there whatever the limit.
    out.used = head.chars().count();
    out.text.push_str(&head);

    let alone = ask.patch.is_none();
    if alone {
        definition(&mut out, &mut code, &subjects[0].answer.target);
    }
    let mut last_how = None;
    for subject in &subjects {
        if let Some(how) = subject.how {
            let title = if last_how == Some(how) { "\n".to_string() } else { format!("\n{}\n", how.title()) };
            last_how = Some(how);
            let t = &subject.answer.target;
            let named = if t.kind == "module" || t.name.is_empty() { format!("file {}/{}", t.repository, t.file) } else { format!("{} {}  {}/{}:{}", t.kind, t.name, t.repository, t.file, t.line) };
            let place = Shown { part: "change", repository: t.repository.clone(), file: t.file.clone(), line: t.line };
            if !out.add("changes", 1, &format!("{title}  {named}\n"), vec![place]) {
                continue;
            }
        }
        uses(&mut out, &mut code, subject, alone);
    }
    if !quiet.is_empty() {
        out.add("notes about what nothing uses", 1, &quiet, Vec::new());
    }

    // What the code is tied to
    let mut tied: Vec<Tied> = Vec::new();
    for symbol in subjects.iter().filter_map(|s| s.symbol) {
        for one in graph.tied(symbol) {
            if !tied.iter().any(|t| (&t.says, &t.repository, &t.file, t.line) == (&one.says, &one.repository, &one.file, one.line)) {
                tied.push(one);
            }
        }
    }
    let mut head = "\nTIED TO IT\n".to_string();
    for t in &tied {
        let maybe = if t.sureness == "likely" { "  (likely)" } else { "" };
        let block = std::mem::take(&mut head) + &format!("  {}  {}/{}:{}{maybe}\n", t.says, t.repository, t.file, t.line);
        out.add("things that it is tied to", 1, &block, vec![Shown { part: "tied", repository: t.repository.clone(), file: t.file.clone(), line: t.line }]);
    }

    // The tests that reach it, each once
    let mut tests: Vec<Test> = subjects.iter().flat_map(|s| s.answer.tests.iter().cloned()).collect();
    tests.sort_by_key(|t| (t.distance, t.how == "import", t.sureness == "likely"));
    let mut seen = HashSet::new();
    tests.retain(|t| seen.insert((t.repository.clone(), t.file.clone(), t.name.clone())));
    tested::commands(db, &mut tests);
    let mut head = match tests.len() {
        0 => "\nTESTS that reach it: none that was read\n".to_string(),
        n => format!("\nTESTS that reach it: {n}. CodeMozo lists them and never runs them\n"),
    };
    if tests.is_empty() {
        out.add("tests", 0, &head, Vec::new());
    }
    // The nearest tests are shown one by one. The rest are counted by file, so that a change
    // that hundreds of tests reach still leaves room for the rest of the answer.
    for t in tests.iter().take(TESTS_SHOWN) {
        let maybe = if t.sureness == "likely" { "  (likely)" } else { "" };
        let block = std::mem::take(&mut head) + &format!("  {}/{}:{}  {}{maybe}\n", t.repository, t.file, t.line, t.way());
        out.add("tests", 1, &block, vec![Shown { part: "test", repository: t.repository.clone(), file: t.file.clone(), line: t.line }]);
    }
    if tests.len() > TESTS_SHOWN {
        let mut files: Vec<(String, usize, u32)> = Vec::new();
        for t in &tests[TESTS_SHOWN..] {
            let path = format!("{}/{}", t.repository, t.file);
            match files.iter_mut().find(|f| f.0 == path) {
                Some(f) => f.1 += 1,
                None => files.push((path, 1, t.line)),
            }
        }
        let rest = tests.len() - TESTS_SHOWN;
        out.add("tests", rest, &format!("  and {rest} more in {}. `tests` lists them all:\n", many(files.len(), "file")), Vec::new());
        for (path, count, line) in &files {
            let (repository, file) = path.split_once('/').unwrap_or(("", path));
            let place = Shown { part: "test", repository: repository.to_string(), file: file.to_string(), line: *line };
            out.add("files of tests", 1, &format!("    {path}  {}\n", many(*count, "test")), vec![place]);
        }
    }
    let mut commands: Vec<(&str, &breaks::TestCommand)> = Vec::new();
    for t in &tests {
        for c in &t.commands {
            if !commands.iter().any(|(repo, old)| *repo == t.repository && old.run == c.run) {
                commands.push((&t.repository, c));
            }
        }
    }
    for (repo, c) in commands {
        out.add("commands of tests", 1, &format!("  {repo}: run with: `{}`  ({repo}/{}:{}: {})\n", c.run, c.file, c.line, c.words), Vec::new());
    }

    // What is not proven, and what the definition uses that the map could not resolve
    let mut seen = HashSet::new();
    let unsure: Vec<&NotProven> = subjects.iter().flat_map(|s| &s.answer.not_proven).filter(|n| seen.insert((&n.at.repository, &n.at.file, n.at.line, &n.text))).collect();
    let mut open: Vec<NotProven> = Vec::new();
    for symbol in subjects.iter().filter_map(|s| s.symbol) {
        open.extend(graph.open_inside(db, symbol)?);
    }
    let mut head = match unsure.is_empty() {
        true => "\nNOT PROVEN: what it uses, and the map could not tell what that is\n".to_string(),
        false => format!("\n{}\n", subjects[0].answer.unsure_title()),
    };
    for n in unsure {
        let block = std::mem::take(&mut head) + &format!("  {}/{}:{}  {} uses `{}`: {}\n", n.at.repository, n.at.file, n.at.line, breaks::who(&n.at), n.text, n.reason);
        out.add("uses that are not proven", 1, &block, vec![shown("not_proven", &n.at)]);
    }
    for n in &open {
        let block = std::mem::take(&mut head) + &format!("  inside it, {}/{}:{} uses `{}`: {}\n", n.at.repository, n.at.file, n.at.line, n.text, n.reason);
        out.add("things that it uses and the map could not resolve", 1, &block, Vec::new());
    }

    // The last lines: the map, what was left out, and the count of the text itself
    let mut text = out.text;
    text.push_str(&map);
    if !out.left_out.is_empty() {
        let parts: Vec<String> = out.left_out.iter().map(|l| format!("{} {}", l.count, l.what)).collect();
        text.push_str(&format!("\nLEFT OUT to fit the limit: {}. Ask again with a larger limit, or ask `breaks` about one name.\n", parts.join(", ")));
    }
    let before = text.chars().count();
    // The count holds its own line, whose length depends on the count.
    let mut characters = before;
    let last = loop {
        let line = format!("\nAbout {} tokens: {characters} characters, counted as {PER_TOKEN} to a token. The limit is {limit}.\n", characters.div_ceil(PER_TOKEN));
        if before + line.chars().count() == characters {
            break line;
        }
        characters = before + line.chars().count();
    };
    text.push_str(&last);
    Ok(Context { version: breaks::VERSION, text, limit, tokens: characters.div_ceil(PER_TOKEN), characters, left_out: out.left_out, places: out.places, map: note.json(again) })
}

/// The definition with its exact lines. A long one gets two fifths of the room, and says how
/// many lines were left out.
fn definition(out: &mut Out, code: &mut Code, t: &breaks::Target) {
    let lines = if t.end_line > t.line { format!("{}-{}", t.line, t.end_line) } else { t.line.to_string() };
    let mut block = format!("\nDEFINITION  {}/{}:{lines}\n", t.repository, t.file);
    let Some((all, same)) = code.file(&t.repository, &t.file).map(|(lines, same)| (lines.len() as u32, *same)) else {
        block.push_str("  the code is not where the map read it, so its lines are not shown\n");
        out.add("lines of the definition", 0, &block, Vec::new());
        return;
    };
    if !same {
        block.push_str("  this file changed after the map was made, so the lines may be off\n");
    }
    // A whole file is not shown: the parts that matter are the uses.
    if t.kind == "module" {
        block.push_str(&format!("  the whole file, {}\n", many(all as usize, "line")));
        out.add("lines of the definition", 0, &block, Vec::new());
        return;
    }
    if code.off {
        let place = Shown { part: "definition", repository: t.repository.clone(), file: t.file.clone(), line: t.line };
        out.add("lines of the definition", 0, &block, vec![place]);
        return;
    }
    let share = out.room * 2 / 5;
    let (mut shown, mut used) = (0, block.chars().count());
    let end = t.end_line.min(all);
    for line in t.line..=end {
        let row = code.lines(&t.repository, &t.file, line, line);
        let row = if row.is_empty() { format!("{line:>5}\n") } else { row };
        if used + row.chars().count() > share {
            break;
        }
        used += row.chars().count();
        block.push_str(&row);
        shown += 1;
    }
    let left = (end + 1 - t.line) as usize - shown;
    if left > 0 {
        block.push_str(&format!("  ... {} more, to line {end}\n", many(left, "line")));
    }
    let place = Shown { part: "definition", repository: t.repository.clone(), file: t.file.clone(), line: t.line };
    if out.add("lines of the definition", shown + left, &block, vec![place]) {
        out.left("lines of the definition", left);
    }
}
