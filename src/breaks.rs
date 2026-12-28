//! Answers "if I change this, what breaks, and why?" from a finished map.
//!
//! - **Direct:** code that uses it. A new name or new parameters can break it.
//! - **Indirect:** code that reaches it through something else. It may behave differently.
//! - **Not proven:** uses that could be this one. They are never mixed with the others.

use crate::world::Lang;
use anyhow::{Result, bail};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Goes up whenever a field changes its meaning or goes away. New fields can come at any time.
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct Breaks {
    pub version: u32,
    pub target: Target,
    /// The kind of change that was asked about. Without one, `direct` holds every use.
    pub change: Option<Change>,
    /// With a kind of change: only the uses that it breaks
    pub direct: Vec<Direct>,
    /// With a kind of change: the uses that keep working
    pub spared: Vec<Spared>,
    pub indirect: Vec<Indirect>,
    pub not_proven: Vec<NotProven>,
    /// The tests that reach the change: first the ones that use it, then the ones that reach it
    /// through other code
    pub tests: Vec<Test>,
}

/// A test that reaches a change. What counts as a test is what the map marks as one: a file in
/// a folder of tests, or with the name of a test.
#[derive(Debug, Clone, Serialize)]
pub struct Test {
    pub repository: String,
    pub file: String,
    /// Empty when the test is code at the top of its file
    pub name: String,
    /// The line of the test that uses the change, or the first thing on the way to it
    pub line: u32,
    /// `direct` when the test uses it, `indirect` when it reaches it through other code
    pub reach: &'static str,
    /// How many uses away the change is
    pub distance: usize,
    /// `likely` when any step is
    pub sureness: &'static str,
    /// How the test uses the first thing on the way: call, import, web and so on
    pub how: String,
    /// The names on the way, from the test to the change
    pub through: Vec<String>,
    /// The commands that the files of its repository give for it. `tested::commands` fills them.
    pub commands: Vec<TestCommand>,
}

/// A command that runs a test, as a file of the repository writes it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestCommand {
    /// What to type, as `make test` or `npm test`
    pub run: String,
    /// The file that gives the command, and the line
    pub file: String,
    pub line: u32,
    /// The words of the program that it starts, as `pytest tests`
    pub words: String,
}

/// What kind of change is meant. Each kind breaks other uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// A new name: every use breaks
    Rename,
    /// It is taken out: every use breaks
    Remove,
    /// A new parameter that must be given, or other parameters: the callers break
    Parameters,
    /// What a function gives back, or the type of a field or a column
    Returns,
    /// The path or the method of a route: the web calls break
    Route,
    /// Only the inside changes: nothing breaks, and what runs it may behave differently
    Body,
}

impl Change {
    pub const ALL: [Change; 6] = [Change::Rename, Change::Remove, Change::Parameters, Change::Returns, Change::Route, Change::Body];

    pub fn as_str(self) -> &'static str {
        match self {
            Change::Rename => "rename",
            Change::Remove => "remove",
            Change::Parameters => "parameters",
            Change::Returns => "returns",
            Change::Route => "route",
            Change::Body => "body",
        }
    }

    /// `type` is `returns` for a field or a column.
    pub fn parse(text: &str) -> Option<Change> {
        let text = if text == "type" { "returns" } else { text };
        Change::ALL.into_iter().find(|c| c.as_str() == text)
    }

    /// The kind in words, for people
    pub fn said(self) -> &'static str {
        match self {
            Change::Rename => "a new name",
            Change::Remove => "it is removed",
            Change::Parameters => "new or changed parameters",
            Change::Returns => "what it gives back, or its type",
            Change::Route => "the path or the method of the route",
            Change::Body => "only its inside",
        }
    }

    /// The names of all kinds, for a message
    pub fn names() -> String {
        Change::ALL.map(Change::as_str).join(", ")
    }
}

/// What a kind of change does to one use
enum Verdict {
    Breaks,
    /// It keeps working, for this reason. `true` when it runs the changed code.
    Works(&'static str, bool),
    /// The map cannot tell, for this reason
    Unknown(&'static str),
}

const NAMES_IT: &str = "names it and does not call it";
const BY_NAME: &str = "uses it by its name, not by its address";
const RUNS_IT: &str = "runs it, so it may behave differently";
const PATH_STAYS: &str = "calls it over the web by its path, which stays";
const PARENT_STAYS: &str = "calls the method of the parent class, which stays";
const PASSED_ON: &str = "passes it on: whoever calls it there is not known";
const READS: &str = "gets what it gives back: the map does not say whether it reads the part that changes";

/// Whether a use runs what it uses. An import, a method that replaces this one and a table that
/// belongs to this one do not.
fn runs(link: &str) -> bool {
    !matches!(link, "import" | "overrides" | "relation")
}

/// What a kind of change does to one use: `used` is the kind of the symbol that is used, `link`
/// how it is used, `through_parent` says that the use is of the method of a parent class, and
/// `by_path` that it is a web call to a route, which names the path and not the function.
fn verdict(change: Change, used: &str, link: &str, through_parent: bool, by_path: bool) -> Verdict {
    let callable = matches!(used, "function" | "method");
    match change {
        Change::Rename | Change::Remove if through_parent => Verdict::Works(PARENT_STAYS, true),
        // The route keeps its path under a new name of its function. An rpc and a field of
        // GraphQL are found by the name, so their callers break as every other use.
        Change::Rename if by_path => Verdict::Works(PATH_STAYS, false),
        Change::Rename | Change::Remove => Verdict::Breaks,
        Change::Parameters if used == "class" => match link {
            "call" => Verdict::Breaks,
            "inherits" => Verdict::Unknown("is built on it: what makes it must pass the parameters on"),
            _ => Verdict::Works(NAMES_IT, false),
        },
        Change::Parameters => match link {
            _ if through_parent => Verdict::Unknown("calls the method of the parent class, which this one replaces"),
            "call" => Verdict::Breaks,
            "web" => Verdict::Unknown("a web call: the map does not say whether the parameter is part of the request"),
            "queue" => Verdict::Unknown("sends it work through a queue: the map does not say what the work is given"),
            "ref" => Verdict::Unknown(PASSED_ON),
            "overrides" => Verdict::Unknown("replaces it, with parameters of its own"),
            _ => Verdict::Works(NAMES_IT, false),
        },
        Change::Returns if callable => match link {
            "call" | "web" => Verdict::Unknown(READS),
            "ref" => Verdict::Unknown(PASSED_ON),
            "queue" => Verdict::Works("sends it work through a queue, and does not wait for what it gives back", true),
            _ => Verdict::Works(NAMES_IT, false),
        },
        // Every use of a field, a column or a setting reads or writes it.
        Change::Returns => Verdict::Breaks,
        Change::Route => match link {
            "web" | "contract" => Verdict::Breaks,
            _ => Verdict::Works(BY_NAME, false),
        },
        Change::Body if runs(link) => Verdict::Works(RUNS_IT, true),
        Change::Body => Verdict::Works(NAMES_IT, false),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Target {
    pub repository: String,
    pub file: String,
    /// Empty for a whole file
    pub name: String,
    /// module, class, function, method or variable
    pub kind: String,
    pub line: u32,
    pub end_line: u32,
}

/// A line of code and the symbol it is in
#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub repository: String,
    pub file: String,
    pub line: u32,
    /// Empty for code at the top of a file
    pub name: String,
    pub kind: String,
    pub is_test: bool,
}

/// One use of one symbol
#[derive(Debug, Clone, Serialize)]
pub struct Hop {
    #[serde(flatten)]
    pub at: Place,
    /// The name of what it uses
    pub uses: String,
    /// import, call, ref, relation, inherits, overrides or web
    pub how: String,
    /// The use is of the method in a parent class, which this one replaces.
    pub through_parent: bool,
    /// certain or likely
    pub sureness: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Direct {
    #[serde(flatten)]
    pub hop: Hop,
    pub proof: Vec<Proof>,
}

/// Something that code is tied to without calling it as code, and where that is defined
#[derive(Debug, Serialize)]
pub struct Tied {
    /// As `serves GET /ships/{id}` or `uses the column ships.berth`
    pub says: String,
    pub repository: String,
    pub file: String,
    pub line: u32,
    pub sureness: &'static str,
}

/// A use that the kind of change does not break
#[derive(Debug, Serialize)]
pub struct Spared {
    #[serde(flatten)]
    pub hop: Hop,
    pub why: &'static str,
    /// It runs the changed code, so it may behave differently.
    pub differs: bool,
}

#[derive(Debug, Serialize)]
pub struct Proof {
    pub repository: String,
    pub file: String,
    pub line: u32,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct Indirect {
    #[serde(flatten)]
    pub at: Place,
    /// How many uses away it is. Always 2 or more.
    pub distance: usize,
    /// `likely` when any step is
    pub sureness: &'static str,
    /// From this place to the one that uses the target
    pub through: Vec<Hop>,
}

#[derive(Debug, Serialize)]
pub struct NotProven {
    #[serde(flatten)]
    pub at: Place,
    /// What the code says: the name of a method, or the method and path of a web call
    pub text: String,
    pub reason: String,
    /// The use is proven, and only what the kind of change does to it is not.
    pub linked: bool,
}

struct File {
    repo: usize,
    path: String,
    is_test: bool,
}

struct Symbol {
    file: usize,
    name: String,
    kind: String,
    line: u32,
    end: u32,
    parent: Option<usize>,
    /// Test code in a file that is no file of tests
    test: bool,
}

struct Link {
    from: usize,
    to: usize,
    kind: String,
    line: u32,
    likely: bool,
}

/// The whole map in memory, so that every question is quick
pub struct Graph {
    repos: Vec<String>,
    files: Vec<File>,
    symbols: Vec<Symbol>,
    links: Vec<Link>,
    /// Links to each symbol, and from each symbol
    into: Vec<Vec<usize>>,
    out: Vec<Vec<usize>>,
    /// Web links by the lines that set their address: a prefix, or a router that is added
    web_lines: HashMap<(usize, u32), Vec<usize>>,
    /// The functions that a route with a path of its own serves
    routes: HashSet<usize>,
    /// Other names of symbols, in lower case: the table that a model class is, and the column,
    /// as `berths.name`, that a field of it is
    aliases: HashMap<String, Vec<usize>>,
}

/// A place that uses a symbol
#[derive(Debug, Clone, PartialEq)]
pub struct UsedAt {
    /// The symbol, or the part of it that is used
    pub uses: usize,
    /// The symbol that the use is in
    pub by: usize,
    pub line: u32,
    /// The kind of link, as `call`
    pub how: String,
    pub is_test: bool,
}

#[derive(Clone, Copy)]
struct Use {
    link: usize,
    /// The method of a parent class that this one replaces
    parent: Option<usize>,
}

fn sureness(likely: bool) -> &'static str {
    if likely { "likely" } else { "certain" }
}

fn last(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

impl Graph {
    pub fn load(db: &Connection) -> Result<Graph> {
        let id = |r: &rusqlite::Row, i: usize| r.get::<_, i64>(i).map(|v| v as usize);
        let repos = db
            .prepare("SELECT name FROM repository ORDER BY id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let files = db
            .prepare("SELECT repository, path, is_test FROM file ORDER BY id")?
            .query_map([], |r| Ok(File { repo: id(r, 0)?, path: r.get(1)?, is_test: r.get(2)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let symbols = db
            .prepare("SELECT file, name, kind, line, end_line, parent FROM symbol ORDER BY id")?
            .query_map([], |r| {
                let parent = r.get::<_, Option<i64>>(5)?.map(|p| p as usize);
                Ok(Symbol { file: id(r, 0)?, name: r.get(1)?, kind: r.get(2)?, line: r.get(3)?, end: r.get(4)?, parent, test: false })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut symbols = symbols;
        let tests = db.prepare("SELECT symbol FROM test_symbol")?.query_map([], |r| id(r, 0))?.collect::<rusqlite::Result<Vec<usize>>>()?;
        tests.into_iter().for_each(|s| symbols[s].test = true);
        let links = db
            .prepare("SELECT from_symbol, to_symbol, kind, line, sureness = 'likely' FROM link ORDER BY id")?
            .query_map([], |r| {
                Ok(Link { from: id(r, 0)?, to: id(r, 1)?, kind: r.get(2)?, line: r.get(3)?, likely: r.get(4)? })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut into, mut out) = (vec![Vec::new(); symbols.len()], vec![Vec::new(); symbols.len()]);
        for (i, l) in links.iter().enumerate() {
            into[l.to].push(i);
            out[l.from].push(i);
        }
        let mut web_lines: HashMap<(usize, u32), Vec<usize>> = HashMap::new();
        let mut steps = db.prepare(
            "SELECT p.file, p.line, p.link FROM proof p JOIN link l ON l.id = p.link
             WHERE l.kind = 'web' AND p.reason LIKE 'router %' ORDER BY p.link",
        )?;
        for row in steps.query_map([], |r| Ok((id(r, 0)?, r.get(1)?, id(r, 2)?)))? {
            let (file, line, link) = row?;
            web_lines.entry((file, line)).or_default().push(link);
        }
        let routes = db.prepare("SELECT symbol FROM note WHERE kind = 'route'")?.query_map([], |r| id(r, 0))?.collect::<rusqlite::Result<HashSet<usize>>>()?;
        let mut aliases: HashMap<String, Vec<usize>> = HashMap::new();
        for row in db.prepare("SELECT symbol, name FROM alias")?.query_map([], |r| Ok((id(r, 0)?, r.get::<_, String>(1)?)))? {
            let (symbol, name) = row?;
            aliases.entry(name.to_lowercase()).or_default().push(symbol);
        }
        Ok(Graph { repos, files, symbols, links, into, out, web_lines, routes, aliases })
    }

    pub fn count(&self) -> usize {
        self.symbols.len()
    }

    // ---------- finding what the user means ----------

    fn full_path(&self, file: usize) -> String {
        let file = &self.files[file];
        format!("{}/{}", self.repos[file.repo], file.path)
    }

    pub fn target(&self, symbol: usize) -> Target {
        let s = &self.symbols[symbol];
        let file = &self.files[s.file];
        Target {
            repository: self.repos[file.repo].clone(),
            file: file.path.clone(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            line: s.line,
            end_line: s.end,
        }
    }

    pub fn repositories(&self) -> &[String] {
        &self.repos
    }

    /// The file at this path of a repository
    pub fn file_in(&self, repository: &str, path: &str) -> Option<usize> {
        (0..self.files.len()).find(|f| self.files[*f].path == path && self.repos[self.files[*f].repo] == repository)
    }

    /// Everything that a file defines, and the file itself
    pub fn symbols_in(&self, file: usize) -> Vec<usize> {
        (0..self.symbols.len()).filter(|s| self.symbols[*s].file == file).collect()
    }

    /// The class or the like that a symbol is in
    pub fn parent(&self, symbol: usize) -> Option<usize> {
        self.symbols[symbol].parent
    }

    /// Everything that `text` can mean: a name, `file.py::name`, `file.py:line` or `file.py`, with
    /// a file in any language that the map reads. A path of a file that the map does not hold is a
    /// name, as `Ship.go` for the method `go`.
    pub fn find(&self, text: &str) -> Vec<usize> {
        let text = text.trim().trim_start_matches("./");
        let on_line = text.rsplit_once(':').and_then(|(path, line)| Some((path, line.parse::<u32>().ok()?)));
        let mut found = match (text.split_once("::"), on_line) {
            (Some((path, name)), _) => self.named(name, &self.files_at(path)),
            (None, Some((path, line))) => self.smallest(&self.files_at(path), line),
            _ => match Lang::of(text).map(|_| self.files_at(text)).filter(|files| !files.is_empty()) {
                Some(files) => (0..self.symbols.len())
                    .filter(|s| self.symbols[*s].kind == "module" && files.contains(&self.symbols[*s].file))
                    .collect(),
                None => self.named(text, &(0..self.files.len()).collect()),
            },
        };
        // A fake in a test often has the name of the real thing.
        let is_test = |s: &usize| self.is_test(*s);
        if found.iter().any(|s| !is_test(s)) {
            found.retain(|s| !is_test(s));
        }
        found
    }

    /// What lines of a file are in, as `file.py:line` finds it for each line. A whole file is a
    /// module, and only lines outside every function and class are in nothing smaller.
    pub fn around(&self, path: &str, lines: &[(u32, u32)]) -> Vec<usize> {
        let files = self.files_at(path);
        let lines: BTreeSet<u32> = lines.iter().flat_map(|&(from, to)| from..=to).collect();
        let found: BTreeSet<usize> = lines.into_iter().flat_map(|line| self.smallest(&files, line)).collect();
        found.into_iter().collect()
    }

    /// The smallest symbol around a line, in each of these files
    fn smallest(&self, files: &HashSet<usize>, line: u32) -> Vec<usize> {
        let inside = |s: &usize| {
            let s = &self.symbols[*s];
            files.contains(&s.file) && (s.kind == "module" || (s.line..=s.end).contains(&line))
        };
        let size = |s: usize| match &*self.symbols[s].kind {
            "module" => u32::MAX,
            _ => self.symbols[s].end - self.symbols[s].line,
        };
        let mut best: BTreeMap<usize, usize> = BTreeMap::new();
        for s in (0..self.symbols.len()).filter(inside) {
            let old = best.entry(self.symbols[s].file).or_insert(s);
            if size(s) < size(*old) {
                *old = s;
            }
        }
        best.into_values().collect()
    }

    fn files_at(&self, path: &str) -> HashSet<usize> {
        (0..self.files.len())
            .filter(|f| {
                let full = self.full_path(*f);
                full == path || full.ends_with(&format!("/{path}")) || path.ends_with(&format!("/{full}"))
            })
            .collect()
    }

    fn named(&self, name: &str, files: &HashSet<usize>) -> Vec<usize> {
        let all = || (0..self.symbols.len()).filter(|s| files.contains(&self.symbols[*s].file));
        let mut exact: Vec<usize> = all().filter(|s| self.symbols[*s].name == name).collect();
        // `berths.name`: the field of the model class that is the table `berths`
        let other_names = self.aliases.get(&name.to_lowercase()).into_iter().flatten();
        let other: Vec<usize> = other_names.copied().filter(|s| files.contains(&self.symbols[*s].file) && !exact.contains(s)).collect();
        let end = format!(".{name}");
        // The same column in SQL that defines the table in a schema, as `public.berths.name`
        if !other.is_empty() || exact.iter().any(|s| self.symbols[*s].kind == "column") {
            let columns: Vec<usize> = all().filter(|s| self.symbols[*s].kind == "column" && self.symbols[*s].name.ends_with(&end)).collect();
            exact.extend(columns.into_iter().filter(|s| !exact.contains(s) && !other.contains(s)).collect::<Vec<_>>());
        }
        exact.extend(other);
        if !exact.is_empty() || name.is_empty() {
            return exact;
        }
        let found: Vec<usize> = all().filter(|s| self.symbols[*s].name.ends_with(&end)).collect();
        if !found.is_empty() {
            return found;
        }
        // `Client.get`, where a parent class has `get`
        let Some((class, method)) = name.rsplit_once('.') else { return Vec::new() };
        let mut out = BTreeSet::new();
        for class in self.named(class, files).into_iter().filter(|s| self.symbols[*s].kind == "class") {
            let (mut next, mut seen) = (VecDeque::from([class]), HashSet::new());
            while let Some(class) = next.pop_front() {
                let wanted = format!("{}.{method}", self.symbols[class].name);
                let member =
                    (0..self.symbols.len()).find(|s| self.symbols[*s].parent == Some(class) && self.symbols[*s].name == wanted);
                if let Some(member) = member {
                    out.insert(member);
                    break;
                }
                let parents = self.out[class].iter().map(|l| &self.links[*l]).filter(|l| l.kind == "inherits");
                next.extend(parents.map(|l| l.to).filter(|p| seen.insert(*p)));
            }
        }
        out.into_iter().collect()
    }

    /// Names that look like `text`, for a helpful error
    pub fn similar(&self, text: &str) -> Vec<String> {
        let wanted = last(text.rsplit("::").next().unwrap_or(text)).to_lowercase();
        let mut out: Vec<&str> = self
            .symbols
            .iter()
            .map(|s| &*s.name)
            .filter(|n| wanted.len() > 2 && last(n).to_lowercase().contains(&wanted))
            .collect();
        out.sort_by_key(|n| (last(n).len(), *n));
        out.dedup();
        out.into_iter().take(5).map(str::to_string).collect()
    }

    // ---------- what uses it ----------

    pub fn is_test(&self, symbol: usize) -> bool {
        self.symbols[symbol].test || self.files[self.symbols[symbol].file].is_test
    }

    fn uses(&self, symbol: usize) -> Vec<Use> {
        let mut out: Vec<Use> = self.into[symbol].iter().map(|l| Use { link: *l, parent: None }).collect();
        // Code that calls the method of a parent class runs this one when the object is of this class.
        let mut next = VecDeque::from([symbol]);
        let mut seen = HashSet::from([symbol]);
        while let Some(s) = next.pop_front() {
            for l in self.out[s].iter().map(|l| &self.links[*l]).filter(|l| l.kind == "overrides") {
                if !seen.insert(l.to) {
                    continue;
                }
                next.push_back(l.to);
                for (i, l) in self.into[l.to].iter().map(|i| (*i, &self.links[*i])) {
                    // Real code never gets the fake that a test made, except in that test.
                    let possible = !self.is_test(symbol) || self.is_test(l.from);
                    if matches!(&*l.kind, "call" | "ref") && possible {
                        out.push(Use { link: i, parent: Some(l.to) });
                    }
                }
            }
        }
        out
    }

    fn place(&self, symbol: usize, line: u32) -> Place {
        let s = &self.symbols[symbol];
        let file = &self.files[s.file];
        Place {
            repository: self.repos[file.repo].clone(),
            file: file.path.clone(),
            line,
            name: s.name.clone(),
            kind: s.kind.clone(),
            is_test: self.is_test(symbol),
        }
    }

    fn hop(&self, used: Use, uses: usize) -> Hop {
        let l = &self.links[used.link];
        // A web call that depends on a prefix uses the route, not the line that sets the prefix.
        let name = if l.kind == "web" { l.to } else { uses };
        Hop {
            at: self.place(l.from, l.line),
            uses: self.symbols[name].name.clone(),
            how: l.kind.clone(),
            through_parent: used.parent.is_some(),
            sureness: sureness(l.likely || used.parent.is_some()),
        }
    }

    /// The test that a use is in, when it is in one. `way` holds the names after the first step,
    /// for a test that reaches the change through other code.
    fn test(&self, hop: &Hop, distance: usize, way: Vec<String>) -> Option<Test> {
        let at = &hop.at;
        if !at.is_test {
            return None;
        }
        let mut through = vec![who(at)];
        if way.is_empty() { through.push(hop.uses.clone()) } else { through.extend(way) }
        Some(Test {
            repository: at.repository.clone(),
            file: at.file.clone(),
            name: at.name.clone(),
            line: at.line,
            reach: if distance == 1 { "direct" } else { "indirect" },
            distance,
            sureness: hop.sureness,
            how: if hop.through_parent { "parent".into() } else { hop.how.clone() },
            through,
            commands: Vec::new(),
        })
    }

    /// A class with everything in it, a file with everything in it, or one function
    fn whole(&self, target: usize) -> BTreeSet<usize> {
        let mut all = BTreeSet::from([target]);
        let file = self.symbols[target].file;
        for (i, s) in self.symbols.iter().enumerate().filter(|(_, s)| s.file == file) {
            let is_inside = self.symbols[target].kind == "module" || s.parent.is_some_and(|p| all.contains(&p));
            if is_inside {
                all.insert(i);
            }
        }
        all
    }

    /// What the code of a symbol is tied to and does not call as code: the operation of a
    /// contract that a route serves, the tables and columns that its SQL uses, the settings that
    /// it reads, and the routes that it calls over the web
    pub fn tied(&self, target: usize) -> Vec<Tied> {
        let targets = self.whole(target);
        let mut out: Vec<Tied> = Vec::new();
        for l in targets.iter().flat_map(|t| &self.out[*t]).map(|l| &self.links[*l]).filter(|l| !targets.contains(&l.to)) {
            let name = &self.symbols[l.to].name;
            let says = match &*l.kind {
                "setting" => format!("reads the setting {name}"),
                "contract" | "table" | "column" | "web" | "relation" => said_of(&l.kind, name),
                _ => continue,
            };
            let at = self.target(l.to);
            if !out.iter().any(|t| t.says == says && t.repository == at.repository && t.file == at.file && t.line == at.line) {
                out.push(Tied { says, repository: at.repository, file: at.file, line: at.line, sureness: sureness(l.likely) });
            }
        }
        out.sort_by(|a, b| (a.sureness, &a.repository, &a.file, a.line).cmp(&(b.sureness, &b.repository, &b.file, b.line)));
        out
    }

    /// What the code of a symbol uses and the map could not resolve
    pub fn open_inside(&self, db: &Connection, target: usize) -> Result<Vec<NotProven>> {
        let mut find = db.prepare("SELECT line, name, reason FROM unresolved WHERE from_symbol = ? ORDER BY line, name")?;
        let mut out = Vec::new();
        for t in self.whole(target) {
            let rows = find.query_map([t as i64], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
            for row in rows {
                let (line, text, reason) = row?;
                out.push(NotProven { at: self.place(t, line), text, reason, linked: false });
            }
        }
        Ok(out)
    }

    /// Whether a kind of change can be asked about a symbol, and what to ask when it cannot
    pub fn fits(&self, change: Change, target: usize) -> Result<()> {
        let s = &self.symbols[target];
        let (kind, name) = (&*s.kind, if s.name.is_empty() { &self.files[s.file].path } else { &s.name });
        let one = if kind == "operation" { "an" } else { "a" };
        match change {
            Change::Parameters if !matches!(kind, "function" | "method" | "class") => {
                bail!("{name} is {one} {kind} and has no parameters. Ask with rename, remove or type")
            }
            Change::Returns if matches!(kind, "class" | "module" | "table" | "service" | "command") => {
                let example = (0..self.symbols.len()).find(|m| self.symbols[*m].parent == Some(target) && self.symbols[*m].kind != "method");
                let example = example.map_or_else(|| format!("{name}.field"), |m| self.symbols[m].name.clone());
                bail!("say which part of {name} changes, as `{example}`: only what reads that part breaks")
            }
            Change::Route if !matches!(kind, "function" | "method" | "operation") => {
                bail!("{name} is {one} {kind} and is no route. Ask with rename, remove or type")
            }
            _ => Ok(()),
        }
    }

    /// The classes that a class is built on, as far as the map holds them
    pub fn parents(&self, class: usize) -> Vec<usize> {
        self.out[class].iter().map(|l| &self.links[*l]).filter(|l| l.kind == "inherits").map(|l| l.to).collect()
    }

    /// Every place outside a symbol that uses it or something in it, without proof: where the
    /// name is enough, and `breaks` would read more than is needed
    pub fn used_at(&self, target: usize) -> Vec<UsedAt> {
        let targets = self.whole(target);
        let uses = targets.iter().flat_map(|t| self.uses(*t).into_iter().map(move |u| (*t, u)));
        let mut out: Vec<UsedAt> = uses
            .filter(|(_, u)| !targets.contains(&self.links[u.link].from))
            .map(|(uses, u)| {
                let l = &self.links[u.link];
                UsedAt { uses, by: l.from, line: l.line, how: l.kind.clone(), is_test: self.is_test(l.from) }
            })
            .collect();
        out.sort_by(|a, b| (a.by, a.line, a.uses, &a.how).cmp(&(b.by, b.line, b.uses, &b.how)));
        out.dedup();
        out
    }

    /// The names outside a symbol that it uses, itself or in something in it, each with the line
    pub fn uses_from(&self, symbol: usize) -> Vec<(usize, u32)> {
        let from = self.whole(symbol);
        let links = from.iter().flat_map(|s| &self.out[*s]).map(|l| &self.links[*l]);
        links.filter(|l| !from.contains(&l.to)).map(|l| (l.to, l.line)).collect()
    }

    /// The parameters of a class are those of its constructor. Its other methods keep theirs.
    fn made_by(&self, class: usize) -> BTreeSet<usize> {
        let own = last(&self.symbols[class].name);
        let makes = |s: &Symbol| s.parent == Some(class) && s.kind == "method" && [own, "__init__", "constructor"].contains(&last(&s.name));
        (0..self.symbols.len()).filter(|s| *s == class || makes(&self.symbols[*s])).collect()
    }

    pub fn breaks(&self, db: &Connection, target: usize) -> Result<Breaks> {
        self.breaks_by(db, target, None)
    }

    /// What breaks when the change is of one kind. Without a kind, every use counts as direct.
    pub fn breaks_by(&self, db: &Connection, target: usize, change: Option<Change>) -> Result<Breaks> {
        if let Some(change) = change {
            self.fits(change, target)?;
        }
        let targets = match change {
            Some(Change::Parameters) if self.symbols[target].kind == "class" => self.made_by(target),
            _ => self.whole(target),
        };
        let mut uses: Vec<(usize, Use)> = Vec::new();
        for t in &targets {
            uses.extend(self.uses(*t).into_iter().filter(|u| !targets.contains(&self.links[u.link].from)).map(|u| (*t, u)));
        }
        // `Ship()` is a use of the class and of its constructor. Once is enough.
        let of_class: HashSet<(usize, u32, usize)> = uses
            .iter()
            .map(|(t, u)| (self.links[u.link].from, self.links[u.link].line, *t))
            .collect();
        uses.retain(|(t, u)| {
            let l = &self.links[u.link];
            let made = last(&self.symbols[*t].name) == "__init__";
            !made || self.symbols[*t].parent.is_none_or(|class| !of_class.contains(&(l.from, l.line, class)))
        });
        // Something certain explains more than something likely.
        uses.sort_by_key(|(_, u)| (u.parent.is_some() || self.links[u.link].likely, self.links[u.link].from, u.link));

        let mut proof = db.prepare(
            "SELECT r.name, f.path, p.line, p.reason FROM proof p JOIN file f ON f.id = p.file
             JOIN repository r ON r.id = f.repository WHERE p.link = ? ORDER BY p.step",
        )?;
        let (mut direct, mut spared, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
        // Every place that uses the change, or that reaches it: the ones in tests are kept.
        let mut reached: Vec<Option<Test>> = Vec::new();
        // The uses that the search for indirect places starts from: every one that runs the code
        let mut starts = Vec::new();
        for (t, u) in &uses {
            let hop = self.hop(*u, *t);
            let verdict = match change {
                Some(change) => {
                    let link = &self.links[u.link].kind;
                    verdict(change, &self.symbols[*t].kind, link, u.parent.is_some(), link == "web" && self.routes.contains(t))
                }
                None => Verdict::Breaks,
            };
            match verdict {
                Verdict::Works(why, differs) => {
                    if differs {
                        starts.push((*t, *u));
                        reached.push(self.test(&hop, 1, Vec::new()));
                    }
                    spared.push(Spared { hop, why, differs });
                    continue;
                }
                Verdict::Unknown(reason) => {
                    starts.push((*t, *u));
                    reached.push(self.test(&hop, 1, Vec::new()));
                    unknown.push(NotProven { at: hop.at, text: hop.uses, reason: reason.into(), linked: true });
                    continue;
                }
                Verdict::Breaks => {
                    starts.push((*t, *u));
                    reached.push(self.test(&hop, 1, Vec::new()));
                }
            }
            let mut steps = proof
                .query_map([u.link as i64], |r| {
                    Ok(Proof { repository: r.get(0)?, file: r.get(1)?, line: r.get(2)?, reason: r.get(3)? })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if let Some(parent) = u.parent {
                for (symbol, reason) in [(parent, "the method in the parent class"), (*t, "this one replaces it")] {
                    let at = self.target(symbol);
                    steps.push(Proof { repository: at.repository, file: at.file, line: at.line, reason: reason.into() });
                }
            }
            direct.push(Direct { hop, proof: steps });
        }
        let indirect = self.indirect(&targets, &uses, &starts);
        for far in &indirect {
            let way = far.through.iter().map(|h| h.uses.clone()).collect();
            let first = Hop { sureness: far.sureness, ..far.through[0].clone() };
            reached.push(self.test(&first, far.distance, way));
        }
        let tests = tests_of(reached.into_iter().flatten().collect());
        // A call of a method on something unknown does not use the path of a route.
        let mut not_proven = self.not_proven(db, &targets, change != Some(Change::Route))?;
        not_proven.extend(unknown);
        let order = |p: &Place| (p.is_test, p.repository.clone(), p.file.clone(), p.line, p.name.clone());
        direct.sort_by_cached_key(|d| (order(&d.hop.at), d.hop.uses.clone(), d.hop.how.clone()));
        spared.sort_by_cached_key(|s| (order(&s.hop.at), s.hop.uses.clone(), s.hop.how.clone()));
        let mut answer = Breaks { version: VERSION, target: self.target(target), change, direct, spared, indirect, not_proven, tests };
        answer.indirect.sort_by_cached_key(|i| (i.at.is_test, i.distance, order(&i.at)));
        answer.not_proven.sort_by_cached_key(|n| order(&n.at));
        Ok(answer)
    }

    /// Walks from user to user, the shortest way first.
    /// `uses` is every direct use, and `starts` the ones to go on from.
    fn indirect(&self, targets: &BTreeSet<usize>, uses: &[(usize, Use)], starts: &[(usize, Use)]) -> Vec<Indirect> {
        // An unused import, a method that replaces this one, or a table that belongs to this one
        // does not run the changed code.
        let runs = |u: &Use| runs(&self.links[u.link].kind);
        let mut seen: HashSet<usize> = targets.iter().copied().collect();
        seen.extend(uses.iter().map(|(_, u)| self.links[u.link].from));
        let mut seen_lines: HashSet<(usize, u32)> = HashSet::new();
        // Every use that was followed, with the one that it leads to
        let mut way: Vec<(Use, usize, Option<usize>)> = Vec::new();
        let (mut now, mut lines, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let at = |u: &Use| (self.symbols[self.links[u.link].from].file, self.links[u.link].line);
        let mut reached: HashSet<usize> = HashSet::new();
        for (t, u) in starts.iter().filter(|(_, u)| runs(u)) {
            way.push((*u, *t, None));
            if reached.insert(self.links[u.link].from) {
                now.push(way.len() - 1);
            }
            if seen_lines.insert(at(u)) {
                lines.push(way.len() - 1);
            }
        }
        while !now.is_empty() || !lines.is_empty() {
            let mut found: Vec<(Use, usize, Option<usize>)> = Vec::new();
            for step in now.drain(..) {
                let user = self.links[way[step].0.link].from;
                // The top of a file runs once. Whatever imports the file does not use this, but a
                // command that starts the file runs it, and with it each value set at the top.
                let top = match (&*self.symbols[user].kind, self.symbols[user].parent) {
                    ("module", _) => Some(user),
                    ("variable", Some(p)) if self.symbols[p].kind == "module" => Some(p),
                    _ => None,
                };
                if self.symbols[user].kind != "module" {
                    found.extend(self.uses(user).into_iter().filter(runs).map(|u| (u, user, Some(step))));
                }
                let starts = top.into_iter().flat_map(|file| self.uses(file).into_iter().map(move |u| (u, file)));
                found.extend(starts.filter(|(u, _)| self.links[u.link].kind == "runs").map(|(u, file)| (u, file, Some(step))));
            }
            // A line that adds a router is part of the address of every web call below it.
            for step in lines.drain(..) {
                let used = way[step].0;
                let web = self.web_lines.get(&at(&used)).into_iter().flatten();
                let user = self.links[used.link].from;
                found.extend(web.map(|l| (Use { link: *l, parent: None }, user, Some(step))));
            }
            found.sort_by_key(|(u, ..)| (u.parent.is_some() || self.links[u.link].likely, u.link));
            for step in found {
                let (is_new, is_new_line) = (seen.insert(self.links[step.0.link].from), seen_lines.insert(at(&step.0)));
                if !is_new && !is_new_line {
                    continue;
                }
                way.push(step);
                if is_new_line {
                    lines.push(way.len() - 1);
                }
                if !is_new {
                    continue;
                }
                now.push(way.len() - 1);
                let mut through = Vec::new();
                let mut next = Some(way.len() - 1);
                while let Some((used, uses, after)) = next.map(|n| way[n]) {
                    through.push(self.hop(used, uses));
                    next = after;
                }
                let likely = through.iter().any(|h| h.sureness == "likely");
                let l = &self.links[step.0.link];
                let (at, distance) = (self.place(l.from, l.line), through.len());
                out.push(Indirect { at, distance, sureness: sureness(likely), through });
            }
        }
        out
    }

    fn not_proven(&self, db: &Connection, targets: &BTreeSet<usize>, by_name_too: bool) -> Result<Vec<NotProven>> {
        let mut by_name = db.prepare("SELECT from_symbol, line, name, reason FROM unresolved WHERE name = ?")?;
        let mut by_route = db.prepare(
            "SELECT u.from_symbol, u.line, u.name, u.reason FROM unresolved_target t
             JOIN unresolved u ON u.id = t.unresolved WHERE t.symbol = ?",
        )?;
        let read = |r: &rusqlite::Row| -> rusqlite::Result<(i64, u32, String, String)> {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        };
        let Some(first) = targets.first() else { bail!("nothing to look for") };
        let repo = self.files[self.symbols[*first].file].repo;
        // A repository that imports nothing of this one cannot hold one of its objects. A web call
        // does not count: it gives back text.
        let related: HashSet<usize> = self
            .links
            .iter()
            .filter(|l| l.kind != "web" && self.files[self.symbols[l.to].file].repo == repo)
            .map(|l| self.files[self.symbols[l.from].file].repo)
            .chain([repo])
            .collect();
        let mut found = BTreeSet::new();
        for t in targets {
            found.extend(by_route.query_map([*t as i64], read)?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let names: BTreeSet<(&str, bool)> = targets
            .iter()
            .map(|t| (last(&self.symbols[*t].name), self.symbols[*t].kind == "method"))
            .filter(|(name, _)| !name.is_empty() && !name.starts_with("__"))
            .collect();
        for (name, is_method) in names.into_iter().filter(|_| by_name_too) {
            for row in by_name.query_map([name], read)? {
                let row = row?;
                let file = &self.files[self.symbols[row.0 as usize].file];
                let possible = related.contains(&file.repo) && (!self.is_test(*first) || self.is_test(row.0 as usize));
                if possible && (is_method || row.3.starts_with("import")) {
                    found.insert(row);
                }
            }
        }
        Ok(found
            .into_iter()
            .filter(|(from, ..)| !targets.contains(&(*from as usize)))
            .map(|(from, line, text, reason)| NotProven { at: self.place(from as usize, line), text, reason, linked: false })
            .collect())
    }
}

/// Each test once, by the shortest way: first the tests that use the change, then the ones
/// that reach it through other code.
fn tests_of(mut all: Vec<Test>) -> Vec<Test> {
    // A use that runs it says more than an import, and a short and certain way more than a long one.
    all.sort_by_cached_key(|t| (t.how == "import", t.distance, t.sureness == "likely", t.repository.clone(), t.file.clone(), t.line));
    let mut seen = HashSet::new();
    all.retain(|t| seen.insert((t.repository.clone(), t.file.clone(), t.name.clone())));
    // The top of a file of tests that only imports it says nothing new when a test of the file is listed.
    let files: HashSet<(String, String)> = all.iter().filter(|t| t.how != "import").map(|t| (t.repository.clone(), t.file.clone())).collect();
    all.retain(|t| t.how != "import" || !files.contains(&(t.repository.clone(), t.file.clone())));
    all.sort_by_cached_key(|t| (t.distance, t.how == "import"));
    all
}

impl Test {
    /// How the test gets to the change, as `test_tie calls tie` or `test_send -> send -> book`
    pub fn way(&self) -> String {
        match self.distance {
            1 => format!("{} {}", self.through[0], said_of(&self.how, &self.through[1])),
            _ => self.through.join(" -> "),
        }
    }
}

/// The tests as text, by repository, with the commands that run them
pub fn tests_text(tests: &[Test], all: bool) -> String {
    if tests.is_empty() {
        return "TESTS that reach it: none that was read\n".into();
    }
    let mut out = format!("TESTS that reach it: {}. CodeMozo lists them and never runs them\n", tests.len());
    // Repositories in the order of their first test
    let mut repos: Vec<&str> = Vec::new();
    tests.iter().for_each(|t| if !repos.contains(&&*t.repository) { repos.push(&t.repository) });
    for repo in repos {
        out.push_str(&format!("  {repo}\n"));
        let own: Vec<&Test> = tests.iter().filter(|t| t.repository == repo).collect();
        let most = if all || own.len() == MOST + 1 { usize::MAX } else { MOST };
        for t in own.iter().take(most) {
            let maybe = if t.sureness == "likely" { "  (likely)" } else { "" };
            out.push_str(&format!("    {}:{}  {}{maybe}\n", t.file, t.line, t.way()));
        }
        if own.len() > most {
            out.push_str(&format!("    and {} more here (--all shows them)\n", own.len() - most));
        }
        let mut commands: Vec<&TestCommand> = Vec::new();
        own.iter().flat_map(|t| &t.commands).for_each(|c| if !commands.iter().any(|o| o.run == c.run) { commands.push(c) });
        for c in commands.iter().take(3) {
            out.push_str(&format!("    run with: `{}`  ({}:{}: {})\n", c.run, c.file, c.line, c.words));
        }
    }
    out
}

// ---------- as text ----------

/// How much to print for people
#[derive(Debug, Clone, Copy, Default)]
pub struct Show {
    /// Every place, however many there are
    pub all: bool,
    /// The proof of each direct use
    pub proof: bool,
}

/// Lines for each repository, so that a long list still shows every repository
const MOST: usize = 6;

/// Names in one line. Leaving out just one saves nothing, so a way of this many is shown whole.
const LONGEST: usize = 4;

pub(crate) fn said(how: &Hop) -> String {
    said_of(if how.through_parent { "parent" } else { &how.how }, &how.uses)
}

/// How a use is said: `how` is the kind of the link, or `parent` for a use through a parent class
fn said_of(how: &str, name: &str) -> String {
    match how {
        "parent" => format!("uses {name} through its parent class"),
        "import" => format!("imports {name}"),
        "call" => format!("calls {name}"),
        "field" => format!("uses the field {name}"),
        "inherits" => format!("is built on {name}"),
        "overrides" => format!("replaces {name}"),
        "web" => format!("calls {name} over the web"),
        "relation" => format!("is a table that belongs with {name}"),
        "table" => format!("uses the table {name}"),
        "column" => format!("uses the column {name}"),
        "contract" => format!("serves {name}"),
        "runs" if name.is_empty() => "starts the file".into(),
        "runs" => format!("starts {name}"),
        "queue" => format!("sends work to {name} through a queue"),
        "package" => format!("asks for the package {name}"),
        _ => format!("uses {name}"),
    }
}

pub(crate) fn who(p: &Place) -> String {
    if p.name.is_empty() { "the top of the file".into() } else { p.name.clone() }
}

/// What a place goes through until it gets to the target. A long way is shortened in the middle.
fn route(through: &[Hop], all: bool) -> String {
    let name = |p: &Place| if p.name.is_empty() { format!("top of {}", p.file) } else { p.name.clone() };
    let mut way: Vec<String> = through.iter().skip(1).map(|h| name(&h.at)).collect();
    way.extend(through.last().map(|h| h.uses.clone()));
    if !all && way.len() > LONGEST + 1 {
        let left_out = way.len() - LONGEST;
        way.splice(2..2 + left_out, [format!("({left_out} more)")]);
    }
    way.join(" -> ")
}

fn many(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn in_repos<'p>(places: impl Iterator<Item = &'p Place>) -> String {
    let repos: BTreeSet<&str> = places.map(|p| &*p.repository).collect();
    if repos.len() == 1 { "1 repository".into() } else { format!("{} repositories", repos.len()) }
}

/// Prints lines below the name of their repository, and says how many were left out.
fn list<T>(out: &mut String, items: &[T], show: Show, at: impl Fn(&T) -> &Place, text: impl Fn(&T) -> String) {
    let mut repos: BTreeMap<&str, Vec<&T>> = BTreeMap::new();
    for item in items {
        repos.entry(&at(item).repository).or_default().push(item);
    }
    for (repo, items) in repos {
        out.push_str(&format!("  {repo}\n"));
        // Leaving out a single line saves nothing.
        let most = if show.all || items.len() == MOST + 1 { usize::MAX } else { MOST };
        items.iter().take(most).for_each(|item| out.push_str(&text(item)));
        if items.len() > most {
            out.push_str(&format!("    and {} more here (--all shows them)\n", items.len() - most));
        }
    }
}

impl Breaks {
    /// The tests that reach it, each on a line, with the commands that run them
    pub fn tests_text(&self, all: bool) -> String {
        tests_text(&self.tests, all)
    }

    /// The name, the place and the kind of change, as the first lines of an answer
    pub fn head(&self) -> String {
        let t = &self.target;
        let name = if t.name.is_empty() { &t.file } else { &t.name };
        let mut out = format!("{name}\n  {} in {}/{}:{}\n", t.kind, t.repository, t.file, t.line);
        if let Some(change) = self.change {
            out.push_str(&format!("  the change: {}\n", change.said()));
        }
        out
    }

    /// The heading of the uses that break, by the kind of change
    pub fn title(&self) -> &'static str {
        let none = !self.direct.iter().any(|d| !d.hop.at.is_test);
        // With a kind of change that only some uses break, a use that the map cannot tell is not proven.
        let unsure = self.not_proven.iter().any(|n| !n.at.is_test);
        match self.change {
            None => "DIRECT: can break when the name or the parameters change",
            Some(Change::Rename) => "BREAKS: every use names it",
            Some(Change::Remove) => "BREAKS: every use needs it",
            Some(Change::Parameters) => "BREAKS: every caller must pass the parameters as they are now",
            Some(Change::Returns) if none && unsure => "BREAKS: nothing is proven. See NOT PROVEN",
            Some(Change::Returns) => "BREAKS: every use reads or writes it",
            Some(Change::Route) => "BREAKS: every call over the web uses its path and its method",
            Some(Change::Body) => "BREAKS: nothing. The name and the parameters stay",
        }
    }

    /// The heading of the uses that are not proven
    pub fn unsure_title(&self) -> &'static str {
        if self.change.is_some() { "NOT PROVEN: the map cannot tell, so look at these yourself" } else { "NOT PROVEN: may be this one, so look at these yourself" }
    }

    pub fn text(&self, show: Show) -> String {
        let mut out = self.head();
        let maybe = |s: &str| if s == "likely" { "  (likely)" } else { "" };

        let direct: Vec<&Direct> = self.direct.iter().filter(|d| !d.hop.at.is_test).collect();
        let title = self.title();
        out.push_str(&format!("\n{title}\n"));
        if direct.is_empty() {
            if !title.contains("nothing") {
                out.push_str("  nothing that was read\n");
            }
        } else {
            let repos = in_repos(direct.iter().map(|d| &d.hop.at));
            out.push_str(&format!("  {} in {repos}\n", many(direct.len(), "use")));
        }
        list(&mut out, &direct, show, |d| &d.hop.at, |d| {
            let at = &d.hop.at;
            let mut text = format!("    {}:{}  {} {}{}\n", at.file, at.line, who(at), said(&d.hop), maybe(d.hop.sureness));
            for p in d.proof.iter().filter(|_| show.proof) {
                text.push_str(&format!("        {}/{}:{}  {}\n", p.repository, p.file, p.line, p.reason));
            }
            text
        });

        // Uses that keep working: first the ones that run the changed code
        let mut reasons: Vec<(bool, &str)> = self.spared.iter().map(|s| (!s.differs, s.why)).collect();
        reasons.sort_unstable();
        reasons.dedup();
        for (same, why) in reasons {
            let uses: Vec<&Spared> = self.spared.iter().filter(|s| s.why == why && !s.hop.at.is_test).collect();
            if uses.is_empty() {
                continue;
            }
            let title = if same { format!("KEEPS WORKING: {why}") } else if why == RUNS_IT { "RUNS IT: may behave differently".into() } else { format!("KEEPS WORKING, and may behave differently: {why}") };
            out.push_str(&format!("\n{title}\n  {} in {}\n", many(uses.len(), "use"), in_repos(uses.iter().map(|s| &s.hop.at))));
            list(&mut out, &uses, show, |s| &s.hop.at, |s| {
                let at = &s.hop.at;
                format!("    {}:{}  {} {}{}\n", at.file, at.line, who(at), said(&s.hop), maybe(s.hop.sureness))
            });
        }

        let indirect: Vec<&Indirect> = self.indirect.iter().filter(|i| !i.at.is_test).collect();
        if !indirect.is_empty() {
            let repos = in_repos(indirect.iter().map(|i| &i.at));
            out.push_str("\nINDIRECT: may behave differently\n");
            out.push_str(&format!("  {} in {repos}\n", many(indirect.len(), "place")));
            list(&mut out, &indirect, show, |i| &i.at, |i| {
                let way = route(&i.through, show.all);
                format!("    {}:{}  {} -> {way}{}\n", i.at.file, i.at.line, who(&i.at), maybe(i.sureness))
            });
        }

        let mut tests: Vec<(&Place, bool)> = self.direct.iter().map(|d| (&d.hop.at, true)).collect();
        tests.extend(self.spared.iter().filter(|s| s.differs).map(|s| (&s.hop.at, true)));
        tests.extend(self.indirect.iter().map(|i| (&i.at, false)));
        tests.retain(|(p, _)| p.is_test && !p.name.is_empty());
        let mut seen = HashSet::new();
        tests.retain(|(p, _)| seen.insert((&p.repository, &p.file, &p.name)));
        if !tests.is_empty() {
            let direct = tests.iter().filter(|(_, d)| *d).count();
            out.push_str("\nTESTS that reach it\n");
            out.push_str(&format!("  {direct} directly, {} through something else\n", tests.len() - direct));
            let mut files: BTreeMap<(&str, &str), usize> = BTreeMap::new();
            for (p, _) in &tests {
                *files.entry((&p.repository, &p.file)).or_default() += 1;
            }
            let files: Vec<(Place, usize)> = files
                .into_iter()
                .map(|((repo, file), n)| {
                    let (name, kind) = (String::new(), String::new());
                    (Place { repository: repo.into(), file: file.into(), line: 0, name, kind, is_test: true }, n)
                })
                .collect();
            list(&mut out, &files, show, |f| &f.0, |(p, n)| format!("    {}  {}\n", p.file, many(*n, "function")));
        }

        if !self.not_proven.is_empty() {
            out.push_str(&format!("\n{}\n", self.unsure_title()));
            out.push_str(&format!("  {}\n", many(self.not_proven.len(), "use")));
            list(&mut out, &self.not_proven, show, |n| &n.at, |n| {
                format!("    {}:{}  {} uses `{}`: {}\n", n.at.file, n.at.line, who(&n.at), n.text, n.reason)
            });
        }
        out
    }
}
