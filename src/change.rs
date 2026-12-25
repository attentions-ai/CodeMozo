//! Answers `breaks` about a whole change, for the person who reviews a merge request.
//!
//! The change comes as a patch: what `git diff` prints, for a range of commits or for the working
//! folder. CodeMozo reads the patch and never runs git. The lines of the patch say which functions,
//! classes, fields, routes, columns, settings and commands the change removes or touches, and
//! each of them gets the answer of `breaks`.
//!
//! The map must be of the code before the change. That is checked: the old lines of the patch
//! must be in the file that the map read. When the working folder has the change already, the
//! change is taken out again in memory, and the result must be the file that the map read.

use crate::breaks::{self, Breaks, Graph, Show, Target};
use crate::signature::{self, Edit};
use crate::{cache, hook, world};
use anyhow::{Result, bail};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What a change does to one thing, the worst first
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Every line of it is taken out, and its name is not written again in the file
    Removed,
    /// The line with its name is taken out, and its name is not written again in the file
    Renamed,
    /// A parameter that must be given was added, or a parameter was taken out, moved or retyped
    Parameters,
    /// It gives back another type, or a field or a column has another type
    Returns,
    /// The line with its name changed, and the text does not show how: the name, the parameters
    /// or the value may be different
    FirstLine,
    /// Only parameters that a caller may leave out were added
    Optional,
    /// Only lines inside it changed, or its value
    Inside,
    /// The line with its name changed in a way that no use can see: a comment, spacing, a type
    /// hint that the language does not check, or a keyword as `var` to `const`
    NoEffect,
}

impl How {
    /// The heading of the changes of this kind
    pub fn title(self) -> &'static str {
        match self {
            How::Removed => "REMOVED: every use breaks",
            How::Renamed => "NEW NAME: every use breaks",
            How::Parameters => "PARAMETERS CHANGED: callers break",
            How::Returns => "GIVES BACK ANOTHER TYPE: what reads it may break",
            How::FirstLine => "FIRST LINE CHANGED: uses break when the name, the parameters or the value changed",
            How::Optional => "NEW PARAMETER THAT MAY BE LEFT OUT: callers keep working",
            How::Inside => "CHANGED INSIDE: uses may behave differently",
            How::NoEffect => "NOTHING THAT A USE CAN SEE: a comment, spacing, a type hint that is not checked, or a keyword",
        }
    }

    /// The kind of change to ask `breaks` about. None when the text does not show it.
    fn change(self) -> Option<breaks::Change> {
        match self {
            How::Removed => Some(breaks::Change::Remove),
            How::Renamed => Some(breaks::Change::Rename),
            How::Parameters => Some(breaks::Change::Parameters),
            How::Returns => Some(breaks::Change::Returns),
            How::Optional | How::Inside | How::NoEffect => Some(breaks::Change::Body),
            How::FirstLine => None,
        }
    }
}

/// One thing that the change touches and that other code uses
#[derive(Debug, Serialize)]
pub struct Change {
    pub how: How,
    /// The new path, when the change moves the file
    pub moved_to: Option<String>,
    /// How many of the direct uses, outside tests, are on lines that this change edits too
    pub changed_too: usize,
    pub breaks: Breaks,
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub version: u32,
    /// The repository that the patch is of
    pub repository: String,
    /// How many files the patch changes
    pub files: usize,
    pub changes: Vec<Change>,
    /// What the change touches and nothing that was read uses
    pub unused: Vec<Target>,
    /// What the change touches only in a way that no use can see, as a comment on its first line
    pub no_effect: Vec<Target>,
    /// Files that the patch adds: nothing can use them yet
    pub new_files: Vec<String>,
    /// Files of the patch that the map does not hold, as text for people
    pub not_in_map: Vec<String>,
    /// What could not be checked
    pub notes: Vec<String>,
    /// The lines of the code before the change that the patch edits, by file
    #[serde(skip)]
    pub(crate) edited: BTreeMap<String, BTreeSet<u32>>,
    /// The files of the patch, as they were named before the change
    #[serde(skip)]
    pub(crate) paths: BTreeSet<String>,
}

// ---------- reading a patch ----------

#[derive(Debug, Default)]
struct FilePatch {
    old: Option<String>,
    new: Option<String>,
    hunks: Vec<Hunk>,
    deleted: bool,
    /// Whether the `---` and `+++` lines were read
    named: bool,
    /// A patch without line numbers, as Codex writes it: the old text of each hunk
    texts: Option<Vec<String>>,
}

#[derive(Debug, Default)]
struct Hunk {
    old_start: u32,
    new_start: u32,
    /// Each line with ` `, `-` or `+` before it
    lines: Vec<(char, String)>,
    /// The old file, or the new one, does not end with a new line
    old_open: bool,
    new_open: bool,
}

/// A path as a patch writes it: without the `a/` or `b/` of git, and without the time of `diff`
fn path_of(text: &str, side: &str) -> Option<String> {
    let path = text.split('\t').next().unwrap_or(text).trim();
    if path == "/dev/null" {
        return None;
    }
    Some(path.strip_prefix(side).unwrap_or(path).trim_start_matches("./").to_string())
}

/// `-3,7` or `+3`: the first line and how many lines
fn range(text: &str) -> Option<(u32, u32)> {
    let text = &text[1..];
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// Reads a patch in the unified format, as `git diff`, `git show` and `diff -u` write it.
fn unified(text: &str) -> Vec<FilePatch> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut files: Vec<FilePatch> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end_matches('\r');
        i += 1;
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let (old, new) = rest.split_once(" b/").map_or((rest, None), |(a, b)| (a, Some(b)));
            files.push(FilePatch { old: path_of(old, "a/"), new: new.map(str::to_string), ..FilePatch::default() });
        } else if let (Some(path), Some(file)) = (line.strip_prefix("rename from "), files.last_mut()) {
            file.old = Some(path.to_string());
        } else if let (Some(path), Some(file)) = (line.strip_prefix("rename to "), files.last_mut()) {
            file.new = Some(path.to_string());
        } else if let (true, Some(file)) = (line.starts_with("deleted file mode"), files.last_mut()) {
            file.deleted = true;
        } else if line.starts_with("--- ") && lines.get(i).is_some_and(|next| next.starts_with("+++ ")) {
            // `diff -u` has no line before these two, so they start a file.
            if files.last().is_none_or(|f| f.named || !f.hunks.is_empty()) {
                files.push(FilePatch::default());
            }
            let file = files.last_mut().expect("a file was just added");
            file.old = path_of(&line[4..], "a/");
            file.new = path_of(lines[i].trim_end_matches('\r')[4..].trim_end(), "b/");
            file.deleted |= file.new.is_none();
            file.named = true;
            i += 1;
        } else if let (Some(rest), Some(file)) = (line.strip_prefix("@@ "), files.last_mut()) {
            let mut parts = rest.split(' ');
            let (Some(old), Some(new)) = (parts.next().and_then(range), parts.next().and_then(range)) else { continue };
            // With no lines on one side, the number is the line before.
            let start = |(start, count): (u32, u32)| if count == 0 { start + 1 } else { start };
            let mut hunk = Hunk { old_start: start(old), new_start: start(new), ..Hunk::default() };
            let (mut old_left, mut new_left) = (old.1, new.1);
            let mut last = ' ';
            while i < lines.len() {
                let body = lines[i];
                let tag = body.chars().next().unwrap_or(' ');
                match tag {
                    '\\' => match last {
                        '-' => hunk.old_open = true,
                        '+' => hunk.new_open = true,
                        _ => (hunk.old_open, hunk.new_open) = (true, true),
                    },
                    _ if old_left == 0 && new_left == 0 => break,
                    ' ' | '-' | '+' => {
                        old_left = old_left.saturating_sub(u32::from(tag != '+'));
                        new_left = new_left.saturating_sub(u32::from(tag != '-'));
                        hunk.lines.push((tag, body.get(1..).unwrap_or("").to_string()));
                        last = tag;
                    }
                    _ => break,
                }
                i += 1;
            }
            file.hunks.push(hunk);
        }
    }
    files.retain(|f| f.old.is_some() || f.new.is_some());
    files
}

/// Reads a patch as Codex writes it for `apply_patch`, which has no line numbers.
fn codex(text: &str) -> Vec<FilePatch> {
    hook::patch(text)
        .into_iter()
        .map(|(path, hunks)| FilePatch { new: hunks.is_some().then(|| path.clone()), deleted: hunks.is_none(), old: Some(path), texts: hunks, ..FilePatch::default() })
        .collect()
}

// ---------- which version of a file the map read ----------

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Old,
    New,
}

impl Hunk {
    /// The lines of one side, and where they start
    fn side(&self, side: Side) -> (u32, Vec<&str>) {
        let other = if side == Side::Old { '+' } else { '-' };
        let lines = self.lines.iter().filter(|(tag, _)| *tag != other).map(|(_, l)| l.as_str()).collect();
        (if side == Side::Old { self.old_start } else { self.new_start }, lines)
    }
}

/// Whether one side of every hunk is in the text, at the lines that the patch says
fn fits(text: &[&str], hunks: &[Hunk], side: Side) -> bool {
    hunks.iter().all(|hunk| {
        let (start, lines) = hunk.side(side);
        let from = start as usize - 1;
        lines.is_empty() || text.get(from..from + lines.len()).is_some_and(|there| there == &lines[..])
    })
}

/// The file before the change, from the file after it
fn before(new: &[&str], hunks: &[Hunk]) -> String {
    let mut old: Vec<&str> = Vec::new();
    let mut at = 0;
    for hunk in hunks {
        let (start, new_lines) = hunk.side(Side::New);
        let from = (start as usize - 1).min(new.len());
        old.extend(&new[at.min(from)..from]);
        old.extend(hunk.side(Side::Old).1);
        at = from + new_lines.len();
    }
    old.extend(&new[at.min(new.len())..]);
    // The lines come from a text split at every new line, so a text that ends with one has an
    // empty last line.
    let (old_open, new_open) = hunks.last().map_or((false, false), |h| (h.old_open, h.new_open));
    match (old_open, new_open) {
        (true, false) if old.last() == Some(&"") => drop(old.pop()),
        (false, true) => old.push(""),
        _ => {}
    }
    old.join("\n")
}

/// How the map knows one file: its size and time, and the hash of a file of code
struct Known {
    size: u64,
    modified: i64,
    hash: Option<String>,
}

fn known(db: &Connection, repository: &str, path: &str) -> Option<Known> {
    db.query_row(
        "SELECT s.size, s.modified, s.hash FROM source s JOIN repository r ON r.id = s.repository WHERE r.name = ?1 AND s.path = ?2",
        [repository, path],
        |r| Ok(Known { size: r.get::<_, i64>(0)? as u64, modified: r.get(1)?, hash: r.get(2)? }),
    )
    .ok()
}

fn root(db: &Connection, repository: &str) -> Option<PathBuf> {
    let path: String = db
        .query_row("SELECT o.path FROM root o JOIN repository r ON r.id = o.repository WHERE r.name = ?1", [repository], |r| r.get(0))
        .ok()?;
    Some(PathBuf::from(path))
}

const OTHER: &str = "the map was made from another version of this file, so the lines may be off. Make the map from the code before the change";

/// Which side of the patch the map holds for one file, and what is not sure about it
fn place(db: &Connection, repository: &str, path: &str, file: &FilePatch, root: Option<&Path>) -> (Side, Option<String>) {
    let unsure = |why: &str| (Side::Old, Some(format!("{path}: {why}")));
    let Some(disk) = root.map(|r| r.join(path)) else { return unsure("the map does not say where the code is, so the patch was not checked against it") };
    let Ok(text) = std::fs::read_to_string(&disk) else {
        return unsure("the file is not in the working folder, so the patch was not checked against it");
    };
    let Some(known) = known(db, repository, path) else { return unsure(OTHER) };
    let lines: Vec<&str> = text.split('\n').collect();
    let same = match &known.hash {
        Some(hash) => cache::hash(text.as_bytes()) == *hash,
        None => world::stamp(&disk) == Some((known.size, known.modified)),
    };
    if let Some(texts) = &file.texts {
        // Without line numbers, the old text must be in the file that the map read.
        return if same && texts.iter().all(|old| text.contains(old.as_str())) { (Side::Old, None) } else { unsure(OTHER) };
    }
    match (same, fits(&lines, &file.hunks, Side::Old), fits(&lines, &file.hunks, Side::New)) {
        (true, true, _) => (Side::Old, None),
        (true, false, true) => {
            let note = "the map already has this change, so what the change removed is not in the map any more. Make the map from the code before the change";
            (Side::New, Some(format!("{path}: {note}")))
        }
        // The working folder has the change. Taking it out again must give the file that the map read.
        (false, _, true) if known.hash.as_ref().is_some_and(|hash| cache::hash(before(&lines, &file.hunks).as_bytes()) == *hash) => (Side::Old, None),
        _ => unsure(OTHER),
    }
}

// ---------- what the lines touch ----------

/// The lines of one side that the patch changes, and the places where it only adds or only takes
/// out: each as the line after the place
fn touched(file: &FilePatch, side: Side) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let (own, other) = if side == Side::Old { ('-', '+') } else { ('+', '-') };
    let (mut lines, mut places) = (BTreeSet::new(), BTreeSet::new());
    for hunk in &file.hunks {
        let mut at = if side == Side::Old { hunk.old_start } else { hunk.new_start };
        for (i, (tag, _)) in hunk.lines.iter().enumerate() {
            if *tag == other {
                // Lines that take the place of lines of this side are no place of their own.
                let from = hunk.lines[..i].iter().rposition(|(tag, _)| *tag == ' ').map_or(0, |i| i + 1);
                let to = hunk.lines[i..].iter().position(|(tag, _)| *tag == ' ').map_or(hunk.lines.len(), |n| i + n);
                if !hunk.lines[from..to].iter().any(|(tag, _)| *tag == own) {
                    places.insert(at);
                }
            } else {
                if *tag == own {
                    lines.insert(at);
                }
                at += 1;
            }
        }
    }
    (lines, places)
}

/// Whether a name is written in a line, as a word of its own
fn names(line: &str, name: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(name).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(part) && !line[at + name.len()..].chars().next().is_some_and(part)
    })
}

/// The declaration of something on both sides of a patch: its text on the side that the map
/// holds, whether the patch changes a line of it, and its text on the other side. The text goes
/// from the line with the name to the line where its brackets close.
struct Declared {
    own: String,
    changed: bool,
    /// None when no line that the patch puts in its place names it
    other: Option<String>,
    /// The last line of it, on the side that the map holds
    end: u32,
    /// The patch puts more lines in its place than the declaration itself
    more: bool,
    /// The patch puts more than one declaration with this name in its place, as the `@overload`
    /// lines of Python do. Then no one of them says what a caller may pass.
    several: bool,
}

/// The most lines that one declaration is read over
const LONGEST: usize = 30;

fn declared(patch: &FilePatch, side: Side, line: u32, name: &str, path: &str) -> Option<Declared> {
    let (own_tag, other_tag) = if side == Side::Old { ('-', '+') } else { ('+', '-') };
    for hunk in &patch.hunks {
        let mut at = if side == Side::Old { hunk.old_start } else { hunk.new_start };
        let Some(first) = hunk.lines.iter().position(|(tag, _)| {
            let here = *tag != other_tag && at == line;
            at += u32::from(*tag != other_tag);
            here
        }) else {
            continue;
        };
        // The lines of one side from a place on, until the brackets close
        let gather = |from: usize, skip: char| -> Option<(String, u32, u32)> {
            let (mut text, mut changed, mut count) = (String::new(), 0, 0);
            for (tag, body) in hunk.lines[from..].iter().filter(|(tag, _)| *tag != skip).take(LONGEST) {
                text.push_str(body);
                text.push('\n');
                changed += u32::from(*tag != ' ');
                count += 1;
                // The bracket that opens the body is not part of the declaration.
                let read = signature::clean(&text, path);
                if signature::closed(read.strip_suffix('{').unwrap_or(&read)) {
                    return Some((text, changed, count));
                }
            }
            None
        };
        let (own, changed, count) = gather(first, other_tag)?;
        // The run of changed lines that the declaration starts in
        let from = hunk.lines[..first].iter().rposition(|(tag, _)| *tag == ' ').map_or(0, |i| i + 1);
        let to = hunk.lines[first..].iter().position(|(tag, _)| *tag == ' ').map_or(hunk.lines.len(), |i| first + i);
        let start = if hunk.lines[first].0 == ' ' {
            Some(first)
        } else {
            // The lines that the patch puts in the place of this one: the other side of the same
            // run of changed lines
            (from..to).find(|i| hunk.lines[*i].0 == other_tag && names(&hunk.lines[*i].1, name))
        };
        let other = start.and_then(|from| gather(from, own_tag));
        let put = hunk.lines[from..to].iter().filter(|(tag, _)| *tag == other_tag).count() as u32;
        let more = hunk.lines[first].0 != ' ' && other.as_ref().is_some_and(|(_, lines, _)| put > *lines);
        // What the line of the declaration starts with, up to the name, as `def moor`
        let opens = hunk.lines[first].1.trim_start();
        let opens = opens.find(name).map(|at| &opens[..at + name.len()]);
        let again = |i: &usize| hunk.lines[*i].0 == other_tag && opens.is_some_and(|o| hunk.lines[*i].1.trim_start().starts_with(o) && names(&hunk.lines[*i].1, name));
        let several = hunk.lines[first].0 != ' ' && (from..to).filter(again).count() > 1;
        return Some(Declared { own, changed: changed > 0, other: other.map(|(text, ..)| text), end: line + count - 1, more, several });
    }
    None
}

struct Found {
    symbol: usize,
    how: How,
    moved_to: Option<String>,
}

/// What one file of the patch touches in the map
fn in_file(graph: &Graph, file: usize, patch: &FilePatch, side: Side, source: Option<&str>) -> Vec<Found> {
    let symbols: Vec<(usize, Target)> = graph.symbols_in(file).into_iter().map(|s| (s, graph.target(s))).collect();
    let whole = |how: How, moved_to: Option<String>| -> Vec<Found> {
        // A file is its module. A file of settings has none, and is everything at its top.
        let module: Vec<usize> = symbols.iter().filter(|(_, t)| t.kind == "module").map(|(s, _)| *s).collect();
        let tops = || symbols.iter().filter(|(s, _)| graph.parent(*s).is_none()).map(|(s, _)| *s).collect();
        let all: Vec<usize> = if module.is_empty() { tops() } else { module };
        all.into_iter().map(|symbol| Found { symbol, how, moved_to: moved_to.clone() }).collect()
    };
    if patch.deleted {
        return whole(How::Removed, None);
    }
    if patch.new != patch.old {
        return whole(How::Removed, patch.new.clone());
    }
    let inner: Vec<&(usize, Target)> = symbols.iter().filter(|(_, t)| t.kind != "module").collect();
    let smallest = |line: u32| -> Option<&(usize, Target)> {
        inner.iter().filter(|(_, t)| (t.line..=t.end_line).contains(&line)).min_by_key(|(_, t)| t.end_line - t.line).copied()
    };
    let (lines, places) = match (&patch.texts, source) {
        (Some(texts), Some(source)) => {
            let spans = texts.iter().flat_map(|old| hook::spans(source, old, false));
            (spans.flat_map(|(from, to)| from..=to).collect(), BTreeSet::new())
        }
        _ => touched(patch, side),
    };
    let path = patch.old.as_deref().unwrap_or_default();
    // The declaration of each symbol that the patch shows, read once
    let mut declarations: BTreeMap<usize, Option<Declared>> = BTreeMap::new();
    let mut declaration = |symbol: usize, t: &Target| -> (u32, bool) {
        let name = t.name.rsplit('.').next().unwrap_or(&t.name);
        let read = || if patch.texts.is_some() { None } else { declared(patch, side, t.line, name, path) };
        let found = declarations.entry(symbol).or_insert_with(read);
        found.as_ref().map_or((t.line, false), |d| (d.end, d.changed))
    };
    // The symbol around each changed line: whether its declaration changed, and whether a line
    // after its declaration did
    let mut found: BTreeMap<usize, (bool, bool)> = BTreeMap::new();
    // A line that sets a field is also a line of the function around it.
    let function = |line: u32| -> Option<&(usize, Target)> {
        let callable = |t: &Target| matches!(&*t.kind, "function" | "method");
        inner.iter().filter(|(_, t)| callable(t) && (t.line..=t.end_line).contains(&line)).min_by_key(|(_, t)| t.end_line - t.line).copied()
    };
    for line in &lines {
        for (symbol, t) in smallest(*line).into_iter().chain(function(*line)) {
            let (end, _) = declaration(*symbol, t);
            let first = (t.line..=end).contains(line);
            let entry = found.entry(*symbol).or_default();
            entry.0 |= first;
            entry.1 |= !first;
        }
    }
    for place in places.iter().filter(|p| **p > 1) {
        if let (Some((before, _)), Some((after, _))) = (smallest(place - 1), smallest(*place))
            && before == after
        {
            found.entry(*before).or_default().1 = true;
        }
    }
    let gone = |symbol: usize| {
        let t = &symbols.iter().find(|(s, _)| *s == symbol).expect("a symbol of this file").1;
        side == Side::Old && patch.texts.is_none() && (t.line..=t.end_line).all(|line| lines.contains(&line))
    };
    let added: Vec<&str> = patch.hunks.iter().flat_map(|h| &h.lines).filter(|(tag, _)| *tag == '+').map(|(_, l)| l.as_str()).collect();
    let mut out: BTreeMap<usize, How> = BTreeMap::new();
    for (symbol, (first, inside)) in found {
        // A class that is taken out whole stands for everything in it.
        let mut top = symbol;
        while let Some(parent) = graph.parent(top).filter(|p| inner.iter().any(|(s, _)| s == p) && gone(*p)) {
            top = parent;
        }
        let target = &symbols.iter().find(|(s, _)| *s == top).expect("a symbol of this file").1;
        let name = target.name.rsplit('.').next().unwrap_or(&target.name);
        let written_again = added.iter().any(|line| names(line, name));
        // What the text of the declaration shows, before and after
        let edit = || -> Option<How> {
            let declared = declarations.get(&top)?.as_ref().filter(|_| side == Side::Old)?;
            let Some(other) = &declared.other else { return (!written_again).then_some(How::Renamed) };
            if declared.several {
                return Some(How::FirstLine);
            }
            Some(match signature::compare(&declared.own, other, name, &target.kind, path) {
                Edit::Same | Edit::Hint if inside || declared.more || top != symbol => How::Inside,
                Edit::Same | Edit::Hint => How::NoEffect,
                Edit::Value => How::Inside,
                Edit::Optional => How::Optional,
                Edit::Parameters => How::Parameters,
                Edit::Returns => How::Returns,
                Edit::Unknown => How::FirstLine,
            })
        };
        let how = match (patch.texts.is_some(), gone(top), first || top != symbol) {
            (true, ..) => How::Inside,
            (_, true, _) if !written_again => How::Removed,
            (_, true, _) | (_, _, true) => edit().unwrap_or(How::FirstLine),
            _ => How::Inside,
        };
        let old = out.entry(top).or_insert(how);
        *old = (*old).min(how);
    }
    out.into_iter().map(|(symbol, how)| Found { symbol, how, moved_to: None }).collect()
}

/// The repository that a patch is of: the one that is named, the one that the working folder is
/// in, or the only one that has files of the patch
fn repository_of(db: &Connection, graph: &Graph, files: &[FilePatch], named: Option<&str>, here: &Path) -> Result<String> {
    let all = graph.repositories();
    if let Some(name) = named {
        if !all.iter().any(|r| r == name) {
            let some: Vec<&str> = all.iter().take(12).map(String::as_str).collect();
            bail!("the map has no repository {name}. It has {}{}", some.join(", "), if all.len() > some.len() { ", and more" } else { "" });
        }
        return Ok(name.to_string());
    }
    let full = |path: &Path| crate::world::full(path).unwrap_or_else(|_| path.to_path_buf());
    let here = full(here);
    let inside = all.iter().filter(|name| root(db, name).is_some_and(|root| here.starts_with(full(&root)))).max_by_key(|name| root(db, name).map(|r| r.as_os_str().len()));
    if let Some(name) = inside {
        return Ok(name.clone());
    }
    let count = |name: &String| files.iter().filter_map(|f| f.old.as_ref()).filter(|path| graph.file_in(name, path).is_some()).count();
    let counts: Vec<(usize, &String)> = all.iter().map(|name| (count(name), name)).filter(|(n, _)| *n > 0).collect();
    let most = counts.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let best: Vec<&str> = counts.iter().filter(|(n, _)| *n == most).map(|(_, name)| name.as_str()).collect();
    match best[..] {
        [] => bail!("no file of this patch is in the map. The paths of a patch start at the top of its repository"),
        [one] => Ok(one.to_string()),
        _ => bail!("the files of this patch are in several repositories: {}. Say which one with --repository", best.join(", ")),
    }
}

/// What a change breaks. `patch` is the text of the patch, `repository` the repository it is of
/// when that must be said, and `here` the working folder.
pub fn review(db: &Connection, patch: &str, repository: Option<&str>, here: &Path) -> Result<Review> {
    let files = read(patch)?;
    let graph = Graph::load(db)?;
    let repository = repository_of(db, &graph, &files, repository, here)?;
    review_of(db, &graph, repository, &files)
}

fn read(patch: &str) -> Result<Vec<FilePatch>> {
    let files = if patch.contains("*** Begin Patch") { codex(patch) } else { unified(patch) };
    if files.is_empty() {
        bail!("there is no patch in this text. A patch has lines such as `--- a/file` and `+++ b/file`, as `git diff` prints them");
    }
    Ok(files)
}

/// What a change of several repositories breaks: one review for each repository. `patch` holds
/// the patches one after the other, as `git diff` prints them in each repository.
///
/// A patch does not name its repository. A file that only one repository has is of that one. A
/// path that several have, as `main.go`, is of the one whose file has the lines of the patch. When
/// that does not say it, the file goes with the file before it.
pub(crate) fn reviews(db: &Connection, patch: &str, here: &Path) -> Result<Vec<Review>> {
    let files = read(patch)?;
    let graph = Graph::load(db)?;
    let all = graph.repositories();
    let mut of: Vec<Option<String>> = Vec::new();
    for file in &files {
        let before = of.last().cloned().flatten();
        let has: Vec<&String> = match &file.old {
            Some(path) => all.iter().filter(|name| graph.file_in(name, path).is_some()).collect(),
            None => Vec::new(),
        };
        let fits = |name: &&&String| file.old.as_ref().is_some_and(|path| place(db, name, path, file, root(db, name).as_deref()).1.is_none());
        let by_lines: Vec<&String> = if has.len() > 1 { has.iter().filter(fits).copied().collect() } else { Vec::new() };
        of.push(match (&has[..], &by_lines[..]) {
            ([one], _) | (_, [one]) => Some((*one).clone()),
            _ => before.filter(|b| has.is_empty() || has.contains(&b)).or_else(|| has.first().map(|name| (*name).clone())),
        });
    }
    // A file that no repository has, as a new file, goes with the next file that has one.
    for i in (0..of.len().saturating_sub(1)).rev() {
        if of[i].is_none() {
            of[i] = of[i + 1].clone();
        }
    }
    if of.iter().all(Option::is_none) {
        // The words of one repository's review say what is wrong.
        return Ok(vec![review_of(db, &graph, repository_of(db, &graph, &files, None, here)?, &files)?]);
    }
    let mut groups: BTreeMap<String, Vec<FilePatch>> = BTreeMap::new();
    for (file, repository) in files.into_iter().zip(of) {
        groups.entry(repository.expect("every file has a repository")).or_default().push(file);
    }
    groups.into_iter().map(|(repository, files)| review_of(db, &graph, repository, &files)).collect()
}

fn review_of(db: &Connection, graph: &Graph, repository: String, files: &[FilePatch]) -> Result<Review> {
    let root = root(db, &repository);
    let mut review = Review {
        version: breaks::VERSION,
        repository: repository.clone(),
        files: files.len(),
        changes: Vec::new(),
        unused: Vec::new(),
        no_effect: Vec::new(),
        new_files: Vec::new(),
        not_in_map: Vec::new(),
        notes: Vec::new(),
        edited: BTreeMap::new(),
        paths: files.iter().filter_map(|f| f.old.clone()).collect(),
    };
    let mut found: Vec<Found> = Vec::new();
    // The lines that the change edits, by file, to say which uses it edits too
    let mut edited: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for file in files {
        let Some(path) = &file.old else {
            review.new_files.extend(file.new.clone());
            continue;
        };
        let Some(in_map) = graph.file_in(&repository, path) else {
            review.not_in_map.push(path.clone());
            continue;
        };
        let moved = file.deleted || file.new != file.old;
        let (side, note) = if moved { (Side::Old, None) } else { place(db, &repository, path, file, root.as_deref()) };
        review.notes.extend(note);
        let source = file.texts.as_ref().and_then(|_| std::fs::read_to_string(root.as_ref()?.join(path)).ok());
        found.extend(in_file(graph, in_map, file, side, source.as_deref()));
        if side == Side::Old {
            edited.insert(path.clone(), touched(file, Side::Old).0);
        }
    }
    for Found { symbol, how, moved_to } in found {
        // The kind that the text shows narrows the answer. A kind that does not fit the thing,
        // as the parameters of a column, is asked about as any change.
        let answer = match graph.breaks_by(db, symbol, how.change()) {
            Ok(answer) => answer,
            Err(_) => graph.breaks(db, symbol)?,
        };
        if how == How::NoEffect {
            review.no_effect.push(answer.target);
            continue;
        }
        if answer.direct.is_empty() && answer.spared.is_empty() && answer.indirect.is_empty() && answer.not_proven.is_empty() {
            review.unused.push(answer.target);
            continue;
        }
        let in_change = |at: &&breaks::Place| !at.is_test && at.repository == repository && edited.get(&at.file).is_some_and(|lines| lines.contains(&at.line));
        let users = answer.direct.iter().map(|d| &d.hop.at).chain(answer.spared.iter().filter(|s| s.differs).map(|s| &s.hop.at));
        let changed_too = users.filter(in_change).count();
        review.changes.push(Change { how, moved_to, changed_too, breaks: answer });
    }
    review.changes.sort_by(|a, b| (a.how, &a.breaks.target.file, a.breaks.target.line).cmp(&(b.how, &b.breaks.target.file, b.breaks.target.line)));
    review.unused.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    review.no_effect.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    review.edited = edited;
    Ok(review)
}

// ---------- as text ----------

/// Lines for each repository, and things that nothing uses, before the rest is left out
const MOST: usize = 6;

fn many(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn repositories(count: usize) -> String {
    if count == 1 { "1 repository".into() } else { format!("{count} repositories") }
}

pub(crate) fn named(t: &Target) -> String {
    if t.kind == "module" || t.name.is_empty() { format!("file {}", t.file) } else { format!("{} {}  {}:{}", t.kind, t.name, t.file, t.line) }
}

/// Lines below the name of their repository, with what was left out
fn by_repository<'a, T: 'a>(out: &mut String, items: impl Iterator<Item = &'a T>, show: Show, repo: impl Fn(&T) -> &str, text: impl Fn(&T) -> String) {
    let mut repos: BTreeMap<&str, Vec<&T>> = BTreeMap::new();
    for item in items {
        repos.entry(repo(item)).or_default().push(item);
    }
    for (repo, items) in repos {
        out.push_str(&format!("      {repo}\n"));
        let most = if show.all || items.len() == MOST + 1 { usize::MAX } else { MOST };
        items.iter().take(most).for_each(|item| out.push_str(&text(item)));
        if items.len() > most {
            out.push_str(&format!("        and {} more here (--all shows them)\n", items.len() - most));
        }
    }
}

impl Review {
    /// The tests that reach anything that the change touches, each once, by its shortest way
    pub fn tests(&self) -> Vec<breaks::Test> {
        let mut all: Vec<&breaks::Test> = self.changes.iter().flat_map(|c| &c.breaks.tests).collect();
        all.sort_by_key(|t| (t.distance, t.how == "import", t.sureness == "likely"));
        let mut seen = BTreeSet::new();
        all.into_iter().filter(|t| seen.insert((&t.repository, &t.file, &t.name))).cloned().collect()
    }

    /// The first line of an answer about the change
    pub fn head(&self) -> String {
        let used = match self.changes.len() {
            0 => "nothing that other code uses".to_string(),
            n => format!("{} that other code uses", many(n, "thing")),
        };
        let unused = if self.unused.is_empty() { String::new() } else { format!(", {} that nothing uses", self.unused.len()) };
        format!("The change in {}: {}, {used}{unused}\n", self.repository, many(self.files, "file"))
    }

    pub fn text(&self, show: Show) -> String {
        let mut out = self.head();
        let titles = [How::Removed, How::Renamed, How::Parameters, How::Returns, How::FirstLine, How::Optional, How::Inside].map(|how| (how, how.title()));
        for (how, title) in titles {
            let changes: Vec<&Change> = self.changes.iter().filter(|c| c.how == how).collect();
            if changes.is_empty() {
                continue;
            }
            out.push_str(&format!("\n{title}\n"));
            for change in changes {
                let moved = change.moved_to.as_ref().map(|to| format!("  now {to}")).unwrap_or_default();
                out.push_str(&format!("  {}{moved}\n", named(&change.breaks.target)));
                change.lines(&mut out, show);
            }
        }
        if !self.unused.is_empty() {
            out.push_str("\nNOT USED by code that was read\n");
            let most = if show.all || self.unused.len() == MOST + 1 { usize::MAX } else { MOST };
            self.unused.iter().take(most).for_each(|t| out.push_str(&format!("  {}\n", named(t))));
            if self.unused.len() > most {
                out.push_str(&format!("  and {} more (--all shows them)\n", self.unused.len() - most));
            }
        }
        if !self.no_effect.is_empty() {
            out.push_str(&format!("\n{}\n", How::NoEffect.title()));
            let most = if show.all || self.no_effect.len() == MOST + 1 { usize::MAX } else { MOST };
            self.no_effect.iter().take(most).for_each(|t| out.push_str(&format!("  {}\n", named(t))));
            if self.no_effect.len() > most {
                out.push_str(&format!("  and {} more (--all shows them)\n", self.no_effect.len() - most));
            }
        }
        if !self.new_files.is_empty() || !self.not_in_map.is_empty() {
            out.push_str("\nNOT IN THE MAP\n");
            if !self.new_files.is_empty() {
                out.push_str(&format!("  {}: nothing can use them yet\n", many(self.new_files.len(), "new file")));
            }
            if !self.not_in_map.is_empty() {
                let some: Vec<&str> = self.not_in_map.iter().take(MOST).map(String::as_str).collect();
                let more = if self.not_in_map.len() > some.len() { ", and more" } else { "" };
                out.push_str(&format!("  {} that the map does not hold: {}{more}\n", many(self.not_in_map.len(), "file"), some.join(", ")));
            }
        }
        if !self.notes.is_empty() {
            out.push_str("\nNOT CHECKED\n");
            self.notes.iter().for_each(|note| out.push_str(&format!("  {note}\n")));
        }
        out
    }
}

impl Change {
    fn lines(&self, out: &mut String, show: Show) {
        let answer = &self.breaks;
        let maybe = |s: &str| if s == "likely" { "  (likely)" } else { "" };
        let direct: Vec<&breaks::Direct> = answer.direct.iter().filter(|d| !d.hop.at.is_test).collect();
        let in_tests = answer.direct.len() - direct.len();
        // With a kind of change, the uses that break are listed, and the others are counted.
        let label = if answer.change.is_some() { "BREAKS" } else { "DIRECT" };
        let too = if self.changed_too > 0 { format!(", {} on lines that this change edits too", self.changed_too) } else { String::new() };
        if direct.is_empty() {
            out.push_str(&match (answer.change, in_tests > 0) {
                (Some(breaks::Change::Body), _) => "    BREAKS: nothing\n".to_string(),
                (_, true) => format!("    {label}: only tests\n"),
                _ => format!("    {label}: nothing that was read\n"),
            });
        } else {
            let repos: BTreeSet<&str> = direct.iter().map(|d| &*d.hop.at.repository).collect();
            out.push_str(&format!("    {label}: {} in {}{too}\n", many(direct.len(), "use"), repositories(repos.len())));
            by_repository(out, direct.iter().copied(), show, |d| &d.hop.at.repository, |d| {
                let at = &d.hop.at;
                let mut text = format!("        {}:{}  {} {}{}\n", at.file, at.line, breaks::who(at), breaks::said(&d.hop), maybe(d.hop.sureness));
                for p in d.proof.iter().filter(|_| show.proof) {
                    text.push_str(&format!("            {}/{}:{}  {}\n", p.repository, p.file, p.line, p.reason));
                }
                text
            });
        }
        let runs: Vec<&breaks::Spared> = answer.spared.iter().filter(|s| s.differs && !s.hop.at.is_test).collect();
        if !runs.is_empty() {
            let repos: BTreeSet<&str> = runs.iter().map(|s| &*s.hop.at.repository).collect();
            let too = if direct.is_empty() { &*too } else { "" };
            out.push_str(&format!("    RUNS IT: {} in {}{too}\n", many(runs.len(), "use"), repositories(repos.len())));
            by_repository(out, runs.iter().copied(), show, |s| &s.hop.at.repository, |s| {
                let at = &s.hop.at;
                format!("        {}:{}  {} {}{}\n", at.file, at.line, breaks::who(at), breaks::said(&s.hop), maybe(s.hop.sureness))
            });
        }
        let names = answer.spared.iter().filter(|s| !s.differs && !s.hop.at.is_test).count();
        if names > 0 {
            out.push_str(&format!("    KEEPS WORKING: {}\n", many(names, "other use")));
        }
        let indirect: Vec<&breaks::Indirect> = answer.indirect.iter().filter(|i| !i.at.is_test).collect();
        if !indirect.is_empty() {
            let mut repos: BTreeMap<&str, usize> = BTreeMap::new();
            indirect.iter().for_each(|i| *repos.entry(&i.at.repository).or_default() += 1);
            let each: Vec<String> = repos.iter().map(|(repo, n)| format!("{repo} {n}")).collect();
            out.push_str(&format!("    INDIRECT: {} in {}: {}\n", many(indirect.len(), "place"), repositories(repos.len()), each.join(", ")));
        }
        let all = answer.direct.iter().map(|d| &d.hop.at).chain(answer.indirect.iter().map(|i| &i.at));
        let all = all.chain(answer.spared.iter().filter(|s| s.differs).map(|s| &s.hop.at));
        // A test at the top of its file has no name, and counts once for the file.
        let tests: BTreeSet<_> = all.filter(|p| p.is_test).map(|p| (&p.repository, &p.file, &p.name)).collect();
        if !tests.is_empty() {
            out.push_str(&format!("    TESTS: {} in tests {} it\n", many(tests.len(), "place"), if tests.len() == 1 { "reaches" } else { "reach" }));
        }
        if !answer.not_proven.is_empty() {
            out.push_str(&format!("    NOT PROVEN: {}, look at them yourself\n", many(answer.not_proven.len(), "use")));
            by_repository(out, answer.not_proven.iter(), show, |n| &n.at.repository, |n| {
                format!("        {}:{}  {} uses `{}`: {}\n", n.at.file, n.at.line, breaks::who(&n.at), n.text, n.reason)
            });
        }
    }
}
