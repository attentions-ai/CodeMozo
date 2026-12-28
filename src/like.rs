//! The pieces that make up something the code has already, as a list of work for whoever adds one
//! more like it: `codemozo like comments`.
//!
//! What belongs to the feature starts at the class with its name. A name that has the word is not
//! enough to belong: it counts only when the map ties its file to what was found before.

use crate::breaks::{Graph, Target, UsedAt};
use crate::pieces::{self, Cut, Kind, Statement};
use crate::{fresh, search, secrets, store};
use anyhow::{Result, bail};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What is asked for
pub struct Ask<'a> {
    /// What the feature is called, as `comments`
    pub word: &'a str,
    pub repository: Option<&'a str>,
    /// Only files under this folder of the repository, as `backend/app`
    pub inside: Option<&'a str>,
    /// With the lines of code
    pub code: bool,
}

/// The version of the JSON answer
pub const VERSION: u32 = 1;

/// The longest class, in lines, that is one piece. A longer one is cut into its members.
const LONGEST: u32 = 60;

/// How many calls of one function are shown
const CALLS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Work {
    /// Write a new one like it
    Copy,
    /// It uses the feature, and may need the new one beside it
    Adjust,
}

#[derive(Debug, Serialize)]
pub struct Lines {
    pub first: u32,
    pub last: u32,
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Piece {
    pub number: usize,
    pub work: Work,
    pub file: String,
    /// The whole file is the piece
    pub whole: bool,
    /// The class that the lines are inside, when the class was cut into its members
    pub inside: Option<String>,
    pub lines: Vec<Lines>,
    /// The parent classes that the code defines
    pub parents: Vec<Parent>,
    /// How the functions of the piece are called today
    pub calls: Vec<Call>,
    /// Calls that are not in `calls`, because a few show how it is done
    pub more_calls: usize,
    /// Only with [`Ask::code`]
    pub code: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Parent {
    pub name: String,
    /// With its repository in front when that is another one
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Serialize)]
pub struct Call {
    pub name: String,
    /// The function that calls it
    pub by: String,
    pub file: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Like {
    pub version: u32,
    pub word: String,
    pub repository: String,
    pub pieces: Vec<Piece>,
    /// Files of tests and of migrations that were left out
    pub left_out: usize,
    /// Other repositories that use the feature, with how many places
    pub elsewhere: BTreeMap<String, usize>,
    /// Files with a use that is in no piece, as one in another language
    pub not_cut: Vec<String>,
    /// Files with a part that could not be read, so that a piece can be wrong or missing
    pub partly_read: Vec<String>,
    /// How many values that look like a password the answer hides, when the user asked for that
    #[serde(skip_serializing_if = "secrets::none")]
    pub hidden: usize,
}

pub(crate) struct Feature {
    pub repository: String,
    /// The parts that belong to the feature, as places in the graph
    pub own: BTreeSet<usize>,
    /// Lines that belong to the feature or use it, by file
    pub lines: BTreeMap<String, BTreeSet<u32>>,
    /// Who uses each part, in the files that count
    pub uses: BTreeMap<usize, Vec<UsedAt>>,
    /// The files of `lines`, as text and cut. No cut for a language that is not read yet.
    pub files: BTreeMap<String, (String, Option<Cut>)>,
    /// Files of tests and of migrations that were left out
    pub left_out: usize,
    /// Other repositories that use the feature, with how many places
    pub elsewhere: BTreeMap<String, usize>,
}

fn last(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether these words stand in the text one after the other
fn has_words(text: &str, words: &[String]) -> bool {
    search::words(text).windows(words.len()).any(|w| w == words)
}

/// The entries of `name` that a line of code asks for: `tag` in `EVENTS["tag"]` and in `events.tag`
fn entries<'l>(line: &'l str, name: &str) -> Vec<&'l str> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let after = line.match_indices(name).filter(|(at, _)| !line[..*at].ends_with(|c| is_word(c) || c == '.')).map(|(at, _)| &line[at + name.len()..]);
    let entry = |rest: &'l str| {
        let rest = ["?.", ".", "[\"", "['"].iter().find_map(|start| rest.strip_prefix(start))?;
        Some(&rest[..rest.find(|c| !is_word(c)).unwrap_or(rest.len())])
    };
    after.filter_map(entry).filter(|entry| !entry.is_empty()).collect()
}

/// Whether a line starts the entry, as `tag: {` and `"tag": 1` do
fn starts_entry(line: &str, entry: &str) -> bool {
    let line = line.trim_start().trim_start_matches(['"', '\'']);
    line.strip_prefix(entry).is_some_and(|rest| rest.trim_start_matches(['"', '\'']).trim_start().starts_with(':'))
}

fn is_migration(path: &str) -> bool {
    path.rsplit_once('/').is_some_and(|(dir, _)| dir.split('/').any(|d| matches!(d, "migrations" | "alembic")))
}

/// Whether a file has its name from the feature: `harbor_slot.py`, `harborslots.py` and `slot.py`
/// for the words `harbor slot`
fn is_named_after(path: &str, words: &[String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = search::words(name.split('.').next().unwrap_or(name)).concat();
    has_words(path, words) || (0..words.len()).any(|from| words[from..].concat() == name)
}

/// Every class and function at the top of the file belongs to the feature, and so does its name
fn is_whole(own_names: &BTreeSet<(String, String)>, path: &str, cut: &Cut, words: &[String]) -> bool {
    let mut parts = cut.statements.iter().filter(|s| matches!(s.kind, Kind::Class | Kind::Function)).peekable();
    parts.peek().is_some()
        && is_named_after(path, words)
        && parts.all(|s| s.name.as_ref().is_some_and(|name| own_names.contains(&(path.to_string(), name.clone()))))
}

/// Reads and cuts the files that are not read yet. The lines of the map are wrong for a file that
/// was edited since, so it stops the answer.
fn read_all(db: &Connection, repository: &str, lines: &BTreeMap<String, BTreeSet<u32>>, files: &mut BTreeMap<String, (String, Option<Cut>)>) -> Result<()> {
    for path in lines.keys() {
        if files.contains_key(path) {
            continue;
        }
        let Some((text, true)) = fresh::read(db, repository, path) else {
            bail!("{repository}/{path} changed after the map was made. Run `codemozo index` and ask again");
        };
        let cut = pieces::cut(path, &text);
        files.insert(path.clone(), (text, cut));
    }
    Ok(())
}

pub(crate) fn feature(db: &Connection, graph: &Graph, ask: &Ask) -> Result<Feature> {
    let words = search::words(ask.word);
    if words.is_empty() {
        bail!("say what the new code should be like, as `codemozo like comments`");
    }
    if let Some(name) = ask.repository.filter(|name| !graph.repositories().iter().any(|r| r == name)) {
        bail!("the map has no repository {name}. It has {}", graph.repositories().join(", "));
    }
    let inside = ask.inside.map(|f| f.trim_start_matches("./").trim_matches('/')).filter(|f| !f.is_empty() && *f != ".");
    let in_folder = |path: &str| inside.is_none_or(|folder| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/')));
    let all: Vec<_> = (0..graph.count()).map(|s| (s, graph.target(s))).collect();
    let counts = |s: usize, path: &str| !graph.is_test(s) && !is_migration(path);

    // Where it starts: the class with exactly this name
    let starts: Vec<_> = all
        .iter()
        .filter(|(s, t)| t.kind == "class" && counts(*s, &t.file) && in_folder(&t.file) && ask.repository.is_none_or(|r| r == t.repository))
        .filter(|(_, t)| search::words(last(&t.name)) == words)
        .collect();
    let repositories: BTreeSet<&str> = starts.iter().map(|(_, t)| t.repository.as_str()).collect();
    let repository = match repositories.iter().collect::<Vec<_>>()[..] {
        [one] => one.to_string(),
        [] => bail!("{}", nothing(graph, ask, &words)),
        _ => {
            let names: Vec<&str> = repositories.into_iter().collect();
            bail!("{} is in more than one repository: {}. Say which with --repository", ask.word, names.join(", "))
        }
    };

    let candidates: Vec<usize> = all
        .iter()
        .filter(|(s, t)| t.repository == repository && in_folder(&t.file) && counts(*s, &t.file) && !t.name.is_empty() && has_words(last(&t.name), &words))
        .map(|(s, _)| *s)
        .collect();
    let mut elsewhere: BTreeMap<String, BTreeSet<(String, u32)>> = BTreeMap::new();
    let mut left_out: BTreeSet<String> = BTreeSet::new();
    let mut every: HashMap<usize, Vec<UsedAt>> = candidates.iter().map(|s| (*s, graph.used_at(*s))).collect();
    let wanted = |u: &UsedAt| {
        let t = &all[u.by].1;
        t.repository == repository && in_folder(&t.file) && !u.is_test && !is_migration(&t.file)
    };

    // It grows only through files that hold or use what was found before.
    let mut own: BTreeSet<usize> = starts.iter().map(|(s, _)| *s).collect();
    loop {
        let file = |s: usize| all[s].1.file.as_str();
        let users = |s: usize| every[&s].iter().filter(|u| wanted(u)).map(|u| file(u.by));
        let near: BTreeSet<&str> = own.iter().flat_map(|s| users(*s).chain([file(*s)])).collect();
        let more: Vec<usize> =
            candidates.iter().copied().filter(|s| !own.contains(s) && (near.contains(file(*s)) || users(*s).any(|f| near.contains(f)))).collect();
        if more.is_empty() {
            break;
        }
        own.extend(more);
    }

    let mut lines: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut files: BTreeMap<String, (String, Option<Cut>)> = BTreeMap::new();
    let mut take = |uses: &[UsedAt], lines: &mut BTreeMap<String, BTreeSet<u32>>| {
        for u in uses {
            let t = &all[u.by].1;
            if t.repository != repository {
                if !u.is_test {
                    elsewhere.entry(t.repository.clone()).or_default().insert((t.file.clone(), u.line));
                }
            } else if wanted(u) {
                lines.entry(t.file.clone()).or_default().insert(u.line);
            } else if in_folder(&t.file) {
                left_out.insert(t.file.clone());
            }
        }
    };
    for s in &own {
        lines.entry(all[*s].1.file.clone()).or_default().insert(all[*s].1.line);
        take(&every[s], &mut lines);
    }
    read_all(db, &repository, &lines, &mut files)?;
    let is_variable = |s: usize, t: &Target| t.kind == "variable" && t.repository == repository && in_folder(&t.file) && counts(s, &t.file);
    // `tag_router` belongs to `harbor tags`: it has only the last word, so that is not enough, but
    // the statement `tag_router.register(HarborTagView)` ties it to the feature.
    let mut short: Vec<(usize, Vec<UsedAt>)> = Vec::new();
    if let [_, .., head] = &words[..] {
        for (s, t) in all.iter().filter(|(s, t)| is_variable(*s, t) && !own.contains(s) && has_words(last(&t.name), std::slice::from_ref(head))) {
            let Some((hits, (_, Some(cut)))) = lines.get(&t.file).zip(files.get(&t.file)) else { continue };
            let ties = |line: u32| {
                let bare = |s: &&Statement| matches!(s.kind, Kind::Field | Kind::Other) && (s.first..=s.last).contains(&line);
                cut.statements.iter().find(bare).is_some_and(|s| hits.range(s.first..=s.last).next().is_some())
            };
            let uses = graph.used_at(*s);
            if uses.iter().any(|u| all[u.by].1.file == t.file && all[u.by].1.repository == repository && ties(u.line)) {
                short.push((*s, uses));
            }
        }
    }
    for (s, uses) in short {
        lines.entry(all[s].1.file.clone()).or_default().insert(all[s].1.line);
        take(&uses, &mut lines);
        own.insert(s);
        every.insert(s, uses);
    }
    // The feature uses `events.tag`: the map knows `events`, and the entry is a line in it.
    let mut asked: BTreeSet<(usize, &str)> = BTreeSet::new();
    for s in &own {
        let Some((text, _)) = files.get(&all[*s].1.file) else { continue };
        for (to, line) in graph.uses_from(*s).into_iter().filter(|(to, _)| is_variable(*to, &all[*to].1)) {
            let line = text.lines().nth(line as usize - 1).unwrap_or_default();
            asked.extend(entries(line, last(&all[to].1.name)).into_iter().filter(|entry| has_words(entry, &words)).map(|entry| (to, entry)));
        }
    }
    let mut found: Vec<(String, u32)> = Vec::new();
    for (to, entry) in asked {
        let t = &all[to].1;
        let Some((text, true)) = fresh::read(db, &repository, &t.file) else { continue };
        // The map has only the first line of a variable.
        let Some(cut) = pieces::cut(&t.file, &text) else { continue };
        let Some(whole) = cut.statements.iter().find(|s| (s.first..=s.last).contains(&t.line)) else { continue };
        let inside = text.lines().enumerate().take(whole.last as usize).skip(whole.first as usize - 1);
        found.extend(inside.filter(|(_, line)| starts_entry(line, entry)).map(|(i, _)| (t.file.clone(), i as u32 + 1)));
    }
    for (file, line) in found {
        lines.entry(file).or_default().insert(line);
    }
    let own_names: BTreeSet<(String, String)> = own.iter().map(|s| (all[*s].1.file.clone(), all[*s].1.name.clone())).collect();
    read_all(db, &repository, &lines, &mut files)?;
    // A file that is all of the feature is used by who uses the file, as a router that is added.
    let whole: Vec<String> =
        files.iter().filter(|(path, (_, cut))| cut.as_ref().is_some_and(|cut| is_whole(&own_names, path, cut, &words))).map(|(path, _)| path.clone()).collect();
    for path in whole {
        let Some((module, _)) = all.iter().find(|(_, t)| t.kind == "module" && t.repository == repository && t.file == path) else { continue };
        take(&graph.used_at(*module), &mut lines);
    }
    read_all(db, &repository, &lines, &mut files)?;
    // A test or a migration that only has the word is left out as well, and is worth the count.
    for (s, t) in &all {
        let out = graph.is_test(*s) || is_migration(&t.file);
        if out && t.repository == repository && in_folder(&t.file) && has_words(&t.file, &words) {
            left_out.insert(t.file.clone());
        }
    }
    let uses = own.iter().map(|s| (*s, every.remove(s).unwrap_or_default().into_iter().filter(|u| wanted(u)).collect())).collect();
    let elsewhere = elsewhere.into_iter().map(|(name, places)| (name, places.len())).collect();
    Ok(Feature { repository, own, lines, uses, files, left_out: left_out.len(), elsewhere })
}

/// The work list: first what to copy, then what to adjust, each in the order to write it
pub fn like(db: &Connection, ask: &Ask) -> Result<Like> {
    let words = search::words(ask.word);
    let graph = Graph::load(db)?;
    let found = feature(db, &graph, ask)?;
    let own_names: BTreeSet<(String, String)> = found.own.iter().map(|s| graph.target(*s)).map(|t| (t.file, t.name)).collect();
    let mut pieces: Vec<Piece> = Vec::new();
    let (mut not_cut, mut partly_read) = (Vec::new(), Vec::new());
    for path in order(&graph, &found) {
        let (text, cut) = &found.files[&path];
        let Some(cut) = cut else {
            not_cut.push(path);
            continue;
        };
        let mut add = |work: Work, inside: Option<&Statement>, parts: &[&Statement]| {
            let lines = parts.iter().map(|s| Lines { first: s.first, last: s.last, name: s.name.clone() }).collect();
            pieces.push(piece(work, &path, inside.and_then(|c| c.name.clone()), lines));
        };
        if !cut.clean {
            partly_read.push(path.clone());
        }
        if is_whole(&own_names, &path, cut, &words) {
            let lines = vec![Lines { first: 1, last: text.lines().count() as u32, name: None }];
            pieces.push(Piece { whole: true, ..piece(Work::Copy, &path, None, lines) });
            continue;
        }
        let hits = &found.lines[&path];
        let touched = |s: &Statement| hits.range(s.first..=s.last).next().is_some();
        let mine = |s: &Statement, class: Option<&Statement>| {
            let name = match class {
                Some(class) => class.name.as_ref().zip(s.name.as_ref()).map(|(c, m)| format!("{c}.{m}")),
                None => s.name.clone(),
            };
            name.is_some_and(|name| own_names.contains(&(path.clone(), name)))
        };
        let (own, rest): (Vec<&Statement>, Vec<&Statement>) = cut.statements.iter().partition(|s| mine(s, None));
        if !own.is_empty() {
            add(Work::Copy, None, &own);
        }
        for s in rest.into_iter().filter(|s| touched(s)) {
            if s.members.is_empty() || s.last - s.first < LONGEST {
                add(Work::Adjust, None, &[s]);
                continue;
            }
            let (own, rest): (Vec<&Statement>, Vec<&Statement>) = s.members.iter().partition(|m| mine(m, Some(s)));
            if !own.is_empty() {
                add(Work::Copy, Some(s), &own);
            }
            // The lines above the members use the feature too, as a parent or a decorator does.
            let head = Statement { last: s.members[0].first.saturating_sub(1).max(s.first), members: Vec::new(), ..s.clone() };
            if touched(&head) {
                add(Work::Adjust, None, &[&head]);
            }
            rest.into_iter().filter(|m| touched(m)).for_each(|m| add(Work::Adjust, Some(s), &[m]));
        }
        // A use that is in no piece must not go missing without a word, so its file is named.
        let covered = |line: &u32| pieces.iter().filter(|p| p.file == path).flat_map(|p| &p.lines).any(|l| (l.first..=l.last).contains(line));
        if !hits.iter().all(covered) {
            not_cut.push(path);
        }
    }
    pieces.sort_by_key(|p| p.work == Work::Adjust);
    for (i, p) in pieces.iter_mut().enumerate() {
        p.number = i + 1;
        if p.work == Work::Copy {
            facts(&graph, &found, p);
        }
        if ask.code {
            p.code = Some(code(&found.files[&p.file].0, &p.lines));
        }
    }
    let mut like =
        Like { version: VERSION, word: ask.word.to_string(), repository: found.repository, pieces, left_out: found.left_out, elsewhere: found.elsewhere, not_cut, partly_read, hidden: 0 };
    if store::hides_passwords(db) {
        like.hidden = like.text().matches(secrets::HIDDEN).count();
    }
    Ok(like)
}

/// The two facts of a piece to copy: the parents that the code defines, and how its functions
/// are called
fn facts(graph: &Graph, found: &Feature, piece: &mut Piece) {
    let inside = |file: &str, line: u32| file == piece.file && piece.lines.iter().any(|l| (l.first..=l.last).contains(&line));
    let mut parts: Vec<_> = found.own.iter().map(|s| (*s, graph.target(*s))).filter(|(_, t)| inside(&t.file, t.line)).collect();
    parts.sort_by_key(|(_, t)| t.line);
    let (mut parents, mut calls, mut more) = (Vec::<Parent>::new(), Vec::new(), 0);
    for (part, target) in &parts {
        for t in graph.parents(*part).into_iter().map(|p| graph.target(p)) {
            let here = t.repository == found.repository;
            let file = if here { t.file.clone() } else { format!("{}/{}", t.repository, t.file) };
            if !(here && inside(&t.file, t.line)) && !parents.iter().any(|p| p.name == t.name && p.file == file) {
                parents.push(Parent { name: t.name, file, line: t.line });
            }
        }
        let uses = found.uses.get(part).into_iter().flatten().filter(|u| u.uses == *part && u.how == "call");
        let is_function = matches!(target.kind.as_str(), "function" | "method");
        for (i, u) in uses.filter(|_| is_function).enumerate() {
            let by = graph.target(u.by);
            let line = found.files.get(&by.file).and_then(|(text, _)| text.lines().nth(u.line as usize - 1));
            let Some(text) = line.filter(|_| i < CALLS) else {
                more += 1;
                continue;
            };
            calls.push(Call { name: last(&target.name).to_string(), by: by.name, file: by.file, line: u.line, text: text.trim().to_string() });
        }
    }
    (piece.parents, piece.calls, piece.more_calls) = (parents, calls, more);
}

impl Like {
    pub fn text(&self) -> String {
        let count = |work: Work| self.pieces.iter().filter(|p| p.work == work).count();
        let files: BTreeSet<&str> = self.pieces.iter().map(|p| p.file.as_str()).collect();
        let mut out = format!(
            "{} in {}: {} in {} ({} to copy, {} to adjust)\n",
            self.word,
            self.repository,
            many(self.pieces.len(), "piece"),
            many(files.len(), "file"),
            count(Work::Copy),
            count(Work::Adjust)
        );
        for (work, title) in [
            (Work::Copy, "COPY: write a new one like it".to_string()),
            (Work::Adjust, format!("ADJUST: uses {}, and may need the new one beside it", self.word)),
        ] {
            if count(work) == 0 {
                continue;
            }
            out.push_str(&format!("\n{title}\n"));
            self.pieces.iter().filter(|p| p.work == work).for_each(|p| p.write(&mut out));
        }
        out.push('\n');
        if self.left_out > 0 {
            out.push_str(&format!("Left out: {} of tests and migrations\n", many(self.left_out, "file")));
        }
        for (repository, places) in &self.elsewhere {
            out.push_str(&format!("Also used in {repository} ({})\n", many(*places, "place")));
        }
        for file in &self.not_cut {
            out.push_str(&format!("Not cut into pieces, look at it yourself: {file}\n"));
        }
        for file in &self.partly_read {
            out.push_str(&format!("Not read in full, look at it yourself: {file}\n"));
        }
        out.push_str(&secrets::hidden(self.hidden));
        out
    }
}

fn many(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

impl Piece {
    fn write(&self, out: &mut String) {
        let range = |l: &Lines| if l.first == l.last { l.first.to_string() } else { format!("{}-{}", l.first, l.last) };
        let names: Vec<&str> = self.lines.iter().filter_map(|l| l.name.as_deref()).collect();
        let at = match self.whole {
            true => format!("{}  the whole file", self.file),
            false => format!("{}:{}  {}", self.file, self.lines.iter().map(range).collect::<Vec<_>>().join(", "), names.join(", ")),
        };
        let class = self.inside.as_ref().map(|class| format!(" in {class}")).unwrap_or_default();
        out.push_str(format!("{:>3}  {at}{class}", self.number).trim_end());
        out.push('\n');
        for p in &self.parents {
            out.push_str(&format!("       built on {}  {}:{}\n", p.name, p.file, p.line));
        }
        for c in &self.calls {
            out.push_str(&format!("       called as: {}  {}:{}\n", c.text, c.file, c.line));
        }
        if self.more_calls > 0 {
            out.push_str(&format!("       and {} more\n", many(self.more_calls, "call")));
        }
        if let Some(code) = &self.code {
            for line in code.lines() {
                out.push_str(format!("     | {line}").trim_end());
                out.push('\n');
            }
        }
    }
}

fn piece(work: Work, file: &str, inside: Option<String>, lines: Vec<Lines>) -> Piece {
    Piece { number: 0, work, file: file.to_string(), whole: false, inside, lines, parents: Vec::new(), calls: Vec::new(), more_calls: 0, code: None }
}

/// The files of the feature, each after the files with the parts that it uses. In a circle, the
/// file with the fewest open needs comes first.
fn order(graph: &Graph, found: &Feature) -> Vec<String> {
    let mut needs: BTreeMap<&str, BTreeSet<String>> = found.lines.keys().map(|f| (f.as_str(), BTreeSet::new())).collect();
    for (part, uses) in &found.uses {
        let home = graph.target(*part).file;
        for u in uses {
            let by = graph.target(u.by).file;
            if by != home && let Some(needs) = needs.get_mut(by.as_str()) {
                needs.insert(home.clone());
            }
        }
    }
    let mut out = Vec::new();
    while let Some(next) = needs.iter().min_by_key(|(file, wants)| (wants.iter().filter(|w| needs.contains_key(w.as_str())).count(), **file)).map(|(f, _)| *f) {
        needs.remove(next);
        out.push(next.to_string());
    }
    out
}

/// The lines of a piece, with an empty line between two parts
fn code(text: &str, lines: &[Lines]) -> String {
    let all: Vec<&str> = text.lines().collect();
    let part = |l: &Lines| all[l.first as usize - 1..(l.last as usize).min(all.len())].iter().map(|line| format!("{line}\n")).collect::<String>();
    lines.iter().map(part).collect::<Vec<_>>().join("\n")
}

/// What to say when no class has the name: the classes that come nearest
fn nothing(graph: &Graph, ask: &Ask, words: &[String]) -> String {
    let mut near: Vec<(usize, String)> = (0..graph.count())
        .filter(|s| !graph.is_test(*s))
        .map(|s| graph.target(s))
        .filter(|t| t.kind == "class" && ask.repository.is_none_or(|r| r == t.repository))
        .map(|t| (search::words(last(&t.name)).iter().filter(|w| words.contains(w)).count(), t.name))
        .filter(|(shared, _)| *shared > 0)
        .collect();
    near.sort_by(|a, b| (b.0, a.1.len(), &a.1).cmp(&(a.0, b.1.len(), &b.1)));
    near.dedup();
    let names: Vec<String> = near.into_iter().take(5).map(|(_, name)| name).collect();
    let mut said = format!("no class is named like {}", ask.word);
    if let Some(folder) = ask.inside {
        said.push_str(&format!(" in {folder}"));
    }
    if !names.is_empty() {
        said.push_str(&format!(". The nearest: {}", names.join(", ")));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{index, store};
    use std::path::{Path, PathBuf};

    struct Made(PathBuf);

    impl Drop for Made {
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

    /// A copy of the invented repositories, with more files when a test needs them, and its map
    fn made(test: &str, more: &[(&str, &str)]) -> (Made, Connection) {
        let folder = std::env::temp_dir().join(format!("codemozo-like-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let code = folder.join("code");
        copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/like"), &code);
        for (path, text) in more {
            std::fs::create_dir_all(code.join(path).parent().unwrap()).unwrap();
            std::fs::write(code.join(path), text).unwrap();
        }
        let map = folder.join(store::FILE);
        index::run(&[code], "", &map, &folder.join("codemozo.answers.toml"), true, None).unwrap();
        let db = store::open(&map).unwrap();
        (Made(folder), db)
    }

    fn ask(word: &str) -> Ask<'_> {
        Ask { word, repository: None, inside: None, code: false }
    }

    fn find(db: &Connection, ask: &Ask) -> Result<(Graph, Feature)> {
        let graph = Graph::load(db)?;
        let found = feature(db, &graph, ask)?;
        Ok((graph, found))
    }

    /// The classes and functions of a feature. Its fields are left to the lines.
    fn own(graph: &Graph, found: &Feature) -> Vec<String> {
        let mut names: Vec<String> = found.own.iter().map(|s| graph.target(*s)).filter(|t| t.kind != "variable").map(|t| t.name).collect();
        names.sort();
        names
    }

    #[test]
    fn the_parts_of_a_feature_are_found() {
        let (_made, db) = made("parts", &[]);
        let (graph, tags) = find(&db, &ask("tags")).unwrap();
        assert_eq!(own(&graph, &tags), ["Tag", "TagIn", "create_tag", "delete_tag", "list_tags"]);
        assert_eq!(tags.repository, "yard-api");
        // `main.py` uses the file of the routes, and nothing in it by the name of a tag.
        assert!(tags.lines["app/main.py"].contains(&3) && tags.lines["app/main.py"].contains(&6), "{:?}", tags.lines);
        let (graph, remarks) = find(&db, &ask("remark")).unwrap();
        assert_eq!(
            own(&graph, &remarks),
            ["CreateRemarkDto", "Remark", "VoyageController.createRemark", "VoyageController.listRemarks", "VoyageService.addRemark", "VoyageService.findRemarks"]
        );
    }

    #[test]
    fn a_name_alone_does_not_make_it_a_part() {
        let (_made, db) = made("name", &[]);
        let (graph, tags) = find(&db, &ask("tags")).unwrap();
        assert!(tags.own.iter().all(|s| graph.target(*s).name != "Crane.tag_colour"));
        assert!(!tags.lines.contains_key("app/cranes.py"), "{:?}", tags.lines);
    }

    #[test]
    fn tests_and_migrations_are_left_out() {
        let (_made, db) = made("left-out", &[]);
        let (_, tags) = find(&db, &ask("tags")).unwrap();
        assert!(tags.lines.keys().all(|f| f.starts_with("app/")), "{:?}", tags.lines);
        assert_eq!(tags.left_out, 2);
    }

    #[test]
    fn an_empty_list_that_starts_the_feature_is_found() {
        let (_made, db) = made("empty", &[]);
        let (_, remarks) = find(&db, &ask("remarks")).unwrap();
        assert!(remarks.lines["src/voyage.service.ts"].contains(&24), "{:?}", remarks.lines);
    }

    #[test]
    fn a_class_in_two_repositories_asks_which() {
        let (_made, db) = made("two", &[("shop-api/app/models.py", "class Tag:\n    price = 0\n")]);
        let said = find(&db, &ask("tags")).err().unwrap().to_string();
        for part in ["shop-api", "yard-api", "--repository"] {
            assert!(said.contains(part), "{said}");
        }
        let (_, one) = find(&db, &Ask { repository: Some("shop-api"), ..ask("tags") }).unwrap();
        assert_eq!(one.lines.keys().collect::<Vec<_>>(), ["app/models.py"]);
    }

    #[test]
    fn a_folder_narrows_the_answer() {
        let (_made, db) = made("folder", &[("yard-api/web/tag.ts", "export class Tag {\n  name: string;\n}\n")]);
        let (_, all) = find(&db, &ask("tags")).unwrap();
        assert!(all.lines.contains_key("web/tag.ts"));
        for inside in ["app", "app/", "./app"] {
            let (_, app) = find(&db, &Ask { inside: Some(inside), ..ask("tags") }).unwrap();
            assert!(app.lines.keys().all(|f| f.starts_with("app/")) && app.lines.len() == 3, "{:?}", app.lines);
        }
    }

    #[test]
    fn a_file_edited_after_the_map_stops_the_answer() {
        let (made, db) = made("edited", &[]);
        let models = made.0.join("code/yard-api/app/models.py");
        std::fs::write(&models, format!("import os\n{}", std::fs::read_to_string(&models).unwrap())).unwrap();
        let said = find(&db, &ask("tags")).err().unwrap().to_string();
        assert!(said.contains("app/models.py") && said.contains("codemozo index"), "{said}");
        // The other feature has none of its code in that file.
        assert!(find(&db, &ask("remarks")).is_ok());
    }
}
