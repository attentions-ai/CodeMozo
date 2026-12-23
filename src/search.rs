//! The places that a few words name. The words are looked for in the names of the map, in the
//! paths of files and routes, in the names of tables, and in the first line of a comment. What the
//! map knows puts them in order: a place that serves a route or starts a program stands above a
//! helper, code above its tests, and what much code uses above what nothing uses.
//!
//! This finds words, not meaning. No model reads the code, and the same question gives the same
//! answer every time.

use crate::map::Note;
use crate::names::{Def, Names};
use crate::text::{Piece, Text};
use crate::web::{Entry, Traffic};
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// How many places are listed before the rest is counted
pub const MOST: usize = 8;
/// No more than this many places of one file are listed, unless all are asked for
const OF_ONE_FILE: usize = 2;

/// Words of a question that name nothing in the code
const NO_WORDS: &[&str] = &[
    "a", "an", "the", "is", "are", "was", "were", "be", "of", "to", "in", "on", "at", "by", "for", "from", "with", "and", "or", "do", "does",
    "did", "we", "i", "it", "its", "that", "this", "these", "those", "how", "where", "what", "which", "when", "who", "why", "can", "should",
    "code", "function", "method", "place", "handle", "handled", "handles", "done", "happen", "happens", "get", "gets", "there", "any", "all",
];

/// Words that code uses for the same thing. A match through one of these counts for less, and
/// the answer says which word of the code it was.
const SAME: &[&[&str]] = &[
    &["login", "signin", "logon", "authenticate", "auth"],
    &["logout", "signout", "logoff"],
    &["signup", "register", "enroll"],
    &["remove", "delete", "destroy", "drop", "erase"],
    &["create", "add", "new", "insert", "make"],
    &["update", "change", "edit", "modify", "patch", "put"],
    &["read", "fetch", "load", "show", "view", "find"],
    &["list", "index"],
    &["send", "post", "publish", "emit", "dispatch"],
    &["receive", "consume", "listen", "subscribe"],
    &["error", "exception", "failure", "fault"],
    &["check", "validate", "verify"],
    &["config", "configuration", "setting", "option"],
    &["user", "account", "member"],
    &["password", "passwd", "secret"],
    &["allow", "permit", "permission", "authorize", "access"],
    &["save", "store", "persist", "write"],
    &["parse", "decode", "deserialize"],
    &["format", "encode", "serialize", "render"],
    &["start", "begin", "launch", "boot", "init"],
    &["stop", "end", "finish", "shutdown", "close"],
];

/// The words of a text, in lower case and cut to their stem: `readShips` is `read`, `ship`.
pub fn words(text: &str) -> Vec<String> {
    split(text).iter().map(|w| stem(w)).collect()
}

/// The words of a text as they are written, in lower case
fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut last: Option<char> = None;
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        // A new word starts at `S` in `readShip` and at `P` in `HTTPPost`.
        let hump = c.is_uppercase() && last.is_some_and(|l| l.is_lowercase() || l.is_numeric() || (l.is_uppercase() && next_lower));
        if !c.is_alphanumeric() || hump {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        last = Some(c);
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// A word without its ending, so that `removed`, `removes` and `remove` are one word. The same
/// rule cuts the words of the question and of the code, so it need not be right English.
fn stem(word: &str) -> String {
    let mut w = word.to_string();
    if !w.is_ascii() || w.len() < 4 || w.chars().any(|c| c.is_ascii_digit()) {
        return w;
    }
    if w.len() > 4 && w.ends_with("ies") {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        w.pop();
    }
    if w.len() > 5 && w.ends_with("ing") {
        w.truncate(w.len() - 3);
    } else if w.len() > 4 && w.ends_with("ed") {
        w.truncate(w.len() - 2);
    }
    if w.len() > 4 && w.ends_with('e') {
        w.pop();
    }
    w
}

/// The first line of a comment, without the marks around it
fn first_line(doc: &str) -> Option<String> {
    let line = doc.lines().map(|l| l.trim().trim_matches(['"', '\'', '#', '/', '*', ' '])).find(|l| !l.is_empty())?;
    let line: String = line.chars().take(200).collect();
    line.chars().any(char::is_alphabetic).then_some(line)
}

/// A path as the code writes it. A part that the code does not say is shown by its name.
fn written(text: &Text) -> String {
    let mut out = String::new();
    for piece in &text.0 {
        match piece {
            Piece::Known(known) => out.push_str(known),
            Piece::Unknown(unknown) => out.push_str(&format!("{{{}}}", unknown.name)),
            Piece::Param { name, .. } => out.push_str(&format!("{{{name}}}")),
            Piece::App(_) => {}
        }
    }
    out
}

/// What `search` reads and the links do not hold: the first line of the comment of each symbol,
/// and each route with the function that serves it. Nothing is linked from this text.
pub fn notes(n: &Names, traffic: &Traffic) -> Vec<Note> {
    let mut out = Vec::new();
    for (symbol, s) in n.symbols.iter().enumerate() {
        let doc = s.defs.iter().find_map(|def| match def {
            Def::Function(f) => f.doc.as_deref(),
            Def::Class(c) => c.doc.as_deref(),
            Def::Module => n.world.files[s.file].module.doc.as_deref(),
            _ => None,
        });
        if let Some(text) = doc.and_then(first_line) {
            out.push(Note { symbol, kind: "comment", text });
        }
    }
    for (site, entry) in &traffic.entries {
        let Entry::Route(route) = entry else { continue };
        let methods = route.methods.join(" ");
        for path in &route.paths {
            let text = format!("{methods} {}", written(path));
            out.push(Note { symbol: route.handler, kind: "route", text: text.trim().to_string() });
        }
        for prefix in traffic.routers.get(site).map(|(_, prefixes)| &prefixes[..]).unwrap_or_default() {
            let text = written(prefix);
            if !text.is_empty() {
                out.push(Note { symbol: route.handler, kind: "under", text });
            }
        }
    }
    out
}

/// Where a word was found
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum In {
    Name,
    Route,
    Table,
    Comment,
    Path,
}

impl In {
    fn weight(self) -> f64 {
        match self {
            In::Name => 3.0,
            In::Route => 2.5,
            In::Table => 2.0,
            In::Comment => 1.5,
            In::Path => 0.6,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            In::Name => "name",
            In::Route => "route",
            In::Table => "table",
            In::Comment => "comment",
            In::Path => "path",
        }
    }
}

/// One word of the question, and how a place has it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Match {
    pub word: String,
    /// The word of the code, when it is another word for the same thing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_word: Option<String>,
    #[serde(rename = "in")]
    pub found_in: In,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub repository: String,
    pub file: String,
    pub line: u32,
    pub kind: String,
    /// Empty for a whole file
    pub name: String,
    /// The route that it serves, as the code writes it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// The first line of its comment, when a word was found there
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    pub is_test: bool,
    /// How many places use it
    pub uses: usize,
    /// How many words of the question it has
    pub words: usize,
    pub matches: Vec<Match>,
    #[serde(skip)]
    score: f64,
}

#[derive(Debug, Serialize)]
pub struct Search {
    pub asked: String,
    /// The words that were looked for
    pub words: Vec<String>,
    pub found: Vec<Found>,
    /// How many more places have a word and are not listed
    pub more: usize,
}

struct Place {
    repository: usize,
    file: usize,
    name: String,
    kind: String,
    line: u32,
    is_test: bool,
    route: Option<String>,
    comment: Option<String>,
    /// Each word of the place, and where it is. The best place of a word comes first.
    has: Vec<(String, In)>,
    uses: usize,
    /// A route, a program that a config file starts, or code that a queue or a web call reaches
    entry: bool,
}

/// The words that mean the same as a word: each as its stem, and as it is written
fn same_as(word: &str) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for group in SAME {
        if group.iter().any(|w| stem(w) == word) {
            out.extend(group.iter().map(|w| (stem(w), *w)).filter(|(s, _)| s != word));
        }
    }
    out
}

/// The places that the words of a question name, the best first. `most` 0 lists them all.
pub fn search(db: &Connection, asked: &str, most: usize) -> Result<Search> {
    let no_words: HashSet<String> = NO_WORDS.iter().map(|w| stem(w)).collect();
    // Each word as its stem, to look for, and as it was asked, to say
    let mut asked_words: Vec<String> = Vec::new();
    let mut said: Vec<String> = Vec::new();
    for raw in split(asked) {
        let word = stem(&raw);
        if !no_words.contains(&word) && !NO_WORDS.contains(&raw.as_str()) && !asked_words.contains(&word) {
            asked_words.push(word);
            said.push(raw);
        }
    }
    let mut answer = Search { asked: asked.trim().to_string(), words: said.clone(), found: Vec::new(), more: 0 };
    if asked_words.is_empty() {
        return Ok(answer);
    }
    let repos: Vec<String> = db.prepare("SELECT name FROM repository ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let files: Vec<(usize, String, bool)> = db
        .prepare("SELECT repository, path, is_test FROM file ORDER BY id")?
        .query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut places: Vec<Place> = Vec::new();
    let mut number: HashMap<i64, usize> = HashMap::new();
    {
        let mut read = db.prepare("SELECT s.id, s.file, s.name, s.kind, s.line, t.symbol IS NOT NULL FROM symbol s LEFT JOIN test_symbol t ON t.symbol = s.id ORDER BY s.id")?;
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            let (id, file, name, kind): (i64, i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let (repository, path, test_file) = &files[file as usize];
            let mut has: Vec<(String, In)> = Vec::new();
            // The last part of a name is the thing itself. The parts before it say where it is.
            let (before, own) = name.rsplit_once('.').unwrap_or(("", &name));
            words(own).into_iter().for_each(|w| has.push((w, In::Name)));
            // A whole file is named by its path.
            let whole = name.is_empty();
            let stem_of_path = path.rsplit_once('.').map_or(path.as_str(), |(p, _)| p);
            let (folders, file_name) = stem_of_path.rsplit_once('/').unwrap_or(("", stem_of_path));
            words(file_name).into_iter().for_each(|w| has.push((w, if whole { In::Name } else { In::Path })));
            words(before).into_iter().chain(words(folders)).for_each(|w| has.push((w, In::Path)));
            number.insert(id, places.len());
            let is_test = *test_file || r.get::<_, bool>(5)?;
            let entry = matches!(kind.as_str(), "operation" | "command" | "service");
            places.push(Place { repository: *repository, file: file as usize, name, kind, line: r.get(4)?, is_test, route: None, comment: None, has, uses: 0, entry });
        }
    }
    {
        let mut read = db.prepare("SELECT symbol, name FROM alias")?;
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            let Some(&place) = number.get(&r.get::<_, i64>(0)?) else { continue };
            words(&r.get::<_, String>(1)?).into_iter().for_each(|w| places[place].has.push((w, In::Table)));
        }
        let mut read = db.prepare("SELECT symbol, kind, text FROM note ORDER BY rowid")?;
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            let Some(&place) = number.get(&r.get::<_, i64>(0)?) else { continue };
            let (kind, text): (String, String) = (r.get(1)?, r.get(2)?);
            let place = &mut places[place];
            let found_in = if kind == "comment" { In::Comment } else { In::Route };
            words(&text).into_iter().for_each(|w| place.has.push((w, found_in)));
            match kind.as_str() {
                "comment" => place.comment = place.comment.take().or(Some(text)),
                "route" => {
                    place.entry = true;
                    place.route = place.route.take().or(Some(text));
                }
                _ => {}
            }
        }
        let mut read = db.prepare("SELECT to_symbol, kind, COUNT(*) FROM link GROUP BY to_symbol, kind")?;
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            let Some(&place) = number.get(&r.get::<_, i64>(0)?) else { continue };
            let kind: String = r.get(1)?;
            places[place].uses += r.get::<_, i64>(2)? as usize;
            places[place].entry |= matches!(kind.as_str(), "web" | "queue" | "runs");
        }
    }
    // A word that few places have says more than a word that many have.
    let mut in_how_many: HashMap<&str, usize> = HashMap::new();
    for place in &places {
        let own: HashSet<&str> = place.has.iter().map(|(w, _)| w.as_str()).collect();
        own.into_iter().for_each(|w| *in_how_many.entry(w).or_default() += 1);
    }
    let rare = |word: &str| (1.0 + places.len() as f64 / (1.0 + in_how_many.get(word).copied().unwrap_or(0) as f64)).ln();
    let same: Vec<Vec<(String, &str)>> = asked_words.iter().map(|w| same_as(w)).collect();
    let mut found: Vec<Found> = Vec::new();
    for place in &places {
        let mut matches: Vec<Match> = Vec::new();
        let mut score = 0.0;
        for ((word, said), same) in asked_words.iter().zip(&said).zip(&same) {
            // The word itself, where it counts most. Else another word for the same thing.
            let own = place.has.iter().filter(|(w, _)| w == word).map(|(_, at)| *at).max_by(|a, b| a.weight().total_cmp(&b.weight()));
            let other = || {
                let all = place.has.iter().filter_map(|(w, at)| same.iter().find(|(s, _)| s == w).map(|(s, said)| (s, *said, *at)));
                all.max_by(|a, b| a.2.weight().total_cmp(&b.2.weight()).then(b.1.cmp(a.1)))
            };
            if let Some(at) = own {
                score += rare(word) * at.weight();
                matches.push(Match { word: said.clone(), as_word: None, found_in: at });
            } else if let Some((as_stem, as_word, at)) = other() {
                score += rare(as_stem) * at.weight() * 0.6;
                matches.push(Match { word: said.clone(), as_word: Some(as_word.to_string()), found_in: at });
            }
        }
        // A word in the path alone names the file, not this place in it.
        if matches.is_empty() || matches.iter().all(|m| m.found_in == In::Path) && !place.name.is_empty() {
            continue;
        }
        let part = matches.len() as f64 / asked_words.len() as f64;
        score *= part * part;
        if place.entry {
            score *= 1.4;
        }
        if place.is_test {
            score *= 0.5;
        }
        score *= match place.kind.as_str() {
            "variable" | "column" | "setting" | "package" => 0.8,
            "module" => 0.9,
            _ => 1.0,
        };
        score *= 1.0 + (1.0 + place.uses as f64).ln().min(5.0) / 12.0;
        found.push(Found {
            repository: repos[place.repository].clone(),
            file: files[place.file].1.clone(),
            line: place.line,
            kind: place.kind.clone(),
            name: place.name.clone(),
            route: place.route.clone(),
            comment: place.comment.clone().filter(|_| matches.iter().any(|m| m.found_in == In::Comment)),
            is_test: place.is_test,
            uses: place.uses,
            words: matches.len(),
            matches,
            score,
        });
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| (&a.repository, &a.file, a.line, &a.name).cmp(&(&b.repository, &b.file, b.line, &b.name))));
    let all = found.len();
    if most > 0 {
        // A file with many places that fit does not fill the list.
        let mut of_file: HashMap<(String, String), usize> = HashMap::new();
        found.retain(|f| {
            let count = of_file.entry((f.repository.clone(), f.file.clone())).or_default();
            *count += 1;
            *count <= OF_ONE_FILE
        });
        found.truncate(most);
    }
    answer.more = all - found.len();
    answer.found = found;
    Ok(answer)
}

impl Search {
    /// The answer for people and assistants. `why` says for each place which words it has.
    pub fn text(&self, why: bool) -> String {
        let head = format!("CodeMozo search for `{}`: ", self.asked);
        if self.words.is_empty() {
            return format!("{head}the question has no word to look for. Name the thing, as `login` or `invoice total`.\n");
        }
        if self.found.is_empty() {
            let these = if self.words.len() == 1 { "this word" } else { "these words" };
            return format!("{head}nothing in the map has {these}.\n");
        }
        let count = self.found.len() + self.more;
        let mut out = format!("{head}{count} place{}, found by their words, not by their meaning. The best come first.\n\n", if count == 1 { "" } else { "s" });
        for f in &self.found {
            let named = if f.name.is_empty() { "file".to_string() } else { format!("{} {}", f.kind, f.name) };
            out.push_str(&format!("  {}/{}:{}  {named}", f.repository, f.file, f.line));
            if let Some(route) = &f.route {
                out.push_str(&format!("  {route}"));
            }
            if f.is_test {
                out.push_str("  (test)");
            }
            out.push('\n');
            if let Some(comment) = &f.comment {
                out.push_str(&format!("      {comment}\n"));
            }
            if why || f.matches.iter().any(|m| m.as_word.is_some()) || f.words < self.words.len() {
                let said: Vec<String> = f.matches.iter().filter(|m| why || m.as_word.is_some() || f.words < self.words.len()).map(|m| match &m.as_word {
                    Some(other) => format!("`{}` as `{other}` in the {}", m.word, m.found_in.as_str()),
                    None => format!("`{}` in the {}", m.word, m.found_in.as_str()),
                }).collect();
                out.push_str(&format!("      has {}\n", said.join(", ")));
            }
        }
        if self.more > 0 {
            out.push_str(&format!("\nand {} more. `all` shows them.\n", self.more));
        }
        out.push_str("\nAsk `context` about one of them before you edit it.\n");
        out
    }
}
