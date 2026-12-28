//! What looks like a password or a key in a text, in any language. It is found by the name beside
//! it, as `api_key = "..."`, or by its form, as the keys of well-known services have.
//!
//! It looks like one: a real password can be missed, and a harmless text can be found. Nothing
//! here keeps or prints a value. Only the user decides whether answers hide them.

use crate::lang::Lang;
use crate::search::words;
use crate::store;
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::Connection;
use serde::Serialize;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What stands in the place of a value
pub const HIDDEN: &str = "[hidden]";

/// How a value was found
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The name beside it, as `password`
    Name,
    /// The form of the value itself
    Shape,
    /// Its place in an address, as `scheme://user:password@host`
    Address,
}

/// A value that looks like a password. It says where, and never what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub line: u32,
    pub name: Option<String>,
    pub why: Why,
    /// The bytes of the value in the text, without its quotes
    pub at: Range<usize>,
}

/// How the keys of well-known services start
const STARTS: [&str; 8] = ["sk-", "ghp_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "xoxs-", "AIza"];
/// The least letters after such a start
const SHAPE: usize = 16;
/// The least letters of a value that is found by its name
const LEAST: usize = 6;
/// The names that say that their value is one
const NAMES: [&str; 8] = ["password", "passwd", "pwd", "pass", "passphrase", "secret", "token", "credential"];
/// What stands for a password in the address of an example
const EXAMPLES: [&str; 5] = ["password", "passwd", "pass", "pwd", "secret"];
/// What the name is about when it ends so, as `token_url` or `secret_name`
const ABOUT: [&str; 16] =
    ["url", "uri", "path", "file", "name", "type", "field", "header", "label", "length", "prefix", "regex", "pattern", "format", "algorithm", "version"];

/// Whether the values of a file need no quotes: every file that is of no language, and a script of a shell
pub fn settings(path: &str) -> bool {
    Lang::of(path).is_none_or(|lang| lang == Lang::Bash)
}

/// Everything in `text` that looks like a password or a key, in the order of the text. `settings`
/// is for a file as `.env` or Docker Compose, where a value needs no quotes.
pub fn find(text: &str, settings: bool) -> Vec<Found> {
    let mut all = Vec::new();
    private_keys(text, &mut all);
    let (mut start, mut named) = (0, None);
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let number = i as u32 + 1;
        let mut add = |why, name: Option<String>, at: Range<usize>| all.push(Found { line: number, name, why, at: start + at.start..start + at.end });
        shapes(line, &mut add);
        addresses(line, &mut add);
        quoted(line, &mut add);
        if settings {
            setting(line, &mut named, &mut add);
            pairs(line, 0, &mut add);
        }
        start += line.len();
    }
    // Two rules can find the same value. The one that covers more stays.
    all.sort_by_key(|f| (f.at.start, std::cmp::Reverse(f.at.end)));
    let mut end = 0;
    all.retain(|f| {
        let new = f.at.start >= end;
        end = if new { f.at.end } else { end };
        new
    });
    all
}

/// The text with [`HIDDEN`] in the place of each value. It has as many lines as before.
pub fn hide(text: &str, settings: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for f in find(text, settings) {
        out.push_str(&text[from..f.at.start]);
        out.push_str(HIDDEN);
        out.extend(text[f.at.clone()].matches('\n'));
        from = f.at.end;
    }
    out.push_str(&text[from..]);
    out
}

/// The line of an answer that says how many values it hides. Empty when it hides none.
pub fn hidden(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "\n1 value hidden\n".into(),
        n => format!("\n{n} values hidden\n"),
    }
}

/// For JSON: an answer that hides nothing does not say so.
pub fn none(count: &usize) -> bool {
    *count == 0
}

// ---------- in all the code of a map ----------

/// Where a value is that looks like a password. It never holds the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub repository: String,
    pub file: String,
    pub line: u32,
    /// The name beside the value, or what gave it away
    pub name: String,
    /// It is in a file of tests
    pub test: bool,
}

/// Every place in the files that a map was made from, those in tests last. It reads the code as
/// it is now. A file that is gone is left out.
pub fn in_map(db: &Connection) -> Result<Vec<Place>> {
    let mut files = db.prepare(
        "SELECT r.name, o.path, s.path, coalesce(f.is_test, 0) FROM source s JOIN repository r ON r.id = s.repository
         JOIN root o ON o.repository = r.id LEFT JOIN file f ON f.repository = s.repository AND f.path = s.path
         ORDER BY r.name, s.path",
    )?;
    let files = files.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<Vec<(String, String, String, bool)>>>()?;
    let mut places: Vec<Place> = files
        .par_iter()
        .flat_map_iter(|(repository, root, file, test)| {
            let bytes = std::fs::read(PathBuf::from(root).join(file)).unwrap_or_default();
            find(&String::from_utf8_lossy(&bytes), settings(file)).into_iter().map(|f| Place {
                repository: repository.clone(),
                file: file.clone(),
                line: f.line,
                name: f.name.unwrap_or_else(|| if f.why == Why::Address { "an address with a password" } else { "the form of a key" }.into()),
                test: *test || of_tests(file),
            })
        })
        .collect();
    places.sort_by_key(|p| p.test);
    Ok(places)
}

/// Whether the folders of a file say that it is for tests. The map says it only for files of code.
fn of_tests(file: &str) -> bool {
    let mut folders = file.split('/').rev().skip(1);
    folders.any(|f| matches!(f, "test" | "tests" | "__tests__" | "testdata" | "fixtures" | "e2e" | "spec" | "specs") || f.ends_with("Test"))
}

/// How many there are, and whether answers show them. Nothing when there are none.
pub fn told(places: &[Place], hidden: bool) -> Option<String> {
    let tests = places.iter().filter(|p| p.test).count();
    let (count, place) = match places.len() - tests {
        0 => (tests, "tests"),
        code => (code, "your code"),
    };
    let more = if count < places.len() { format!(", and {tests} more in tests") } else { String::new() };
    let answers = match (hidden, places.len()) {
        (true, _) => "Answers hide them",
        (false, 1) => "Answers with code can show it",
        (false, _) => "Answers with code can show them",
    };
    match count {
        0 => None,
        1 => Some(format!("1 value in {place} looks like a password or a key{more}. {answers}.\n")),
        n => Some(format!("{n} values in {place} look like passwords or keys{more}. {answers}.\n")),
    }
}

/// What `index` says at its end, for a person: how many, and the two commands. Empty when there are none.
pub fn report(map: &Path) -> Result<String> {
    let db = store::open(map)?;
    let hidden = store::hides_passwords(&db);
    let Some(mut said) = told(&in_map(&db)?, hidden) else { return Ok(String::new()) };
    if !hidden {
        said.push_str(&format!("See where they are:  codemozo passwords{}\n{}", named(map), how_to_hide(map)));
    }
    Ok(said)
}

/// The line with the command that hides them
pub fn how_to_hide(map: &Path) -> String {
    format!("Hide them:           codemozo index --no-password{}\n", named(map))
}

/// The option that names the map, when it is not the usual one
fn named(map: &Path) -> String {
    if map == Path::new(store::FILE) { String::new() } else { format!(" --map {}", map.display()) }
}

// ---------- by the form ----------

/// The lines between the two marks of a private key. A mark alone, as in code that looks for one, is no key.
fn private_keys(text: &str, all: &mut Vec<Found>) {
    let mut from = 0;
    while let Some(at) = text[from..].find("-----BEGIN ") {
        let begin = from + at;
        from = begin + 11;
        let head = text[from..].split(['\n', '"', '\'']).next().unwrap_or_default();
        let Some(kind) = head.find("PRIVATE KEY") else { continue };
        let Some(close) = head[kind..].find("-----") else { continue };
        let first = from + kind + close + 5;
        let Some(length) = text[first..].find("-----END ") else { continue };
        let body = &text[first..first + length];
        // Code that writes or looks for a key has code between the marks.
        if body.contains("-----BEGIN ") || body.contains('(') || body.chars().filter(|c| c.is_ascii_alphanumeric()).count() < SHAPE {
            continue;
        }
        let head = body.len() - body.trim_start().len();
        let at = first + head..first + body.trim_end().len();
        all.push(Found { line: line_of(text, at.start), name: None, why: Why::Shape, at });
        from = first + length;
    }
}

fn line_of(text: &str, at: usize) -> u32 {
    text[..at].matches('\n').count() as u32 + 1
}

fn in_a_key(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn shapes(line: &str, add: &mut impl FnMut(Why, Option<String>, Range<usize>)) {
    let whole = |from: usize| from + line[from..].find(|c| !in_a_key(c)).unwrap_or(line.len() - from);
    let alone = |at: usize| !line[..at].ends_with(in_a_key);
    for start in STARTS {
        for (at, _) in line.match_indices(start) {
            let end = whole(at);
            let rest = &line[at + start.len()..end];
            // `sk-fading-circle-large` is a name of a style. A key has digits.
            if alone(at) && rest.len() >= SHAPE && rest.contains(|c: char| c.is_ascii_digit()) {
                add(Why::Shape, None, at..end);
            }
        }
    }
    for (at, _) in line.match_indices("AKIA") {
        let end = whole(at);
        if alone(at) && end - at == 20 && line[at..end].chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            add(Why::Shape, None, at..end);
        }
    }
}

/// The password of an address, as in `postgres://crew:password@host`
fn addresses(line: &str, add: &mut impl FnMut(Why, Option<String>, Range<usize>)) {
    for (at, _) in line.match_indices("://") {
        let from = at + 3;
        let host = line[from..].split(|c: char| c.is_whitespace() || "/?#\"'`<>".contains(c)).next().unwrap_or_default();
        let Some((user, _)) = host.rsplit_once('@') else { continue };
        let Some((name, password)) = user.split_once(':') else { continue };
        if !password.is_empty() && password != HIDDEN && !to_fill_in(password) && !password.contains("***") && !EXAMPLES.contains(&password.to_lowercase().as_str()) {
            let start = from + name.len() + 1;
            add(Why::Address, None, start..start + password.len());
        }
    }
}

// ---------- by the name ----------

/// A quoted text straight after a name and `=`, `:`, `:=` or `=>`
fn quoted(line: &str, add: &mut impl FnMut(Why, Option<String>, Range<usize>)) {
    let (mut from, mut open) = (0, 0);
    while let Some(at) = line[from..].find(['"', '\'', '`']).map(|at| from + at) {
        let quote = line.as_bytes()[at];
        from = at + 1;
        let length = closes(&line[from..], quote);
        // A text can hold names of its own, as `"Server=db;Password=..."`.
        if let Some(length) = length.filter(|_| at >= open) {
            open = from + length + 1;
            pairs(&line[from..from + length], from, add);
        }
        // The letters before a quote, as in `f"..."` or `@"..."`, are not part of the name.
        let mark = line[..at].bytes().rev().take(2).take_while(|b| b.is_ascii_alphabetic() || *b == b'@' || *b == b'$').count();
        let Some(name) = name_before(&line[..at - mark]).or_else(|| name_before(&line[..at])) else { continue };
        let Some(length) = length else { continue };
        if is_one(&name, &line[from..from + length]) {
            add(Why::Name, Some(name), from..from + length);
        }
        from += length + 1;
    }
}

/// Each `name=value` without quotes, as in a command, an address or a connection. `start` is where
/// `text` is in its line.
fn pairs(text: &str, start: usize, add: &mut impl FnMut(Why, Option<String>, Range<usize>)) {
    for (at, _) in text.match_indices('=') {
        let from = at + 1;
        let length = text[from..].find(|c: char| c.is_whitespace() || "\"'`&;,)|".contains(c)).unwrap_or(text.len() - from);
        let before = &text[..at];
        let name = &before[before.trim_end_matches(in_a_name).len()..];
        if let Some(name) = sensitive(name.trim_start_matches('-'))
            && is_one(&name, &text[from..from + length])
        {
            add(Why::Name, Some(name), start + from..start + from + length);
        }
    }
}

/// How far the closing quote is. A quote after `\` closes nothing.
fn closes(text: &str, quote: u8) -> Option<usize> {
    let mut skip = false;
    text.bytes().position(|b| {
        let end = b == quote && !skip;
        skip = b == b'\\' && !skip;
        end
    })
}

/// The name that gets the value after `before`, when it says that the value is a password
fn name_before(before: &str) -> Option<String> {
    let before = before.trim_end();
    let left = before.strip_suffix("=>").or_else(|| before.strip_suffix(":=")).or_else(|| before.strip_suffix(':'));
    let typed = left.is_none() || before.ends_with(":=");
    let left = match left {
        Some(left) => left,
        // `==`, `!=` and the like compare, and give nothing.
        None => before.strip_suffix('=').filter(|l| !l.ends_with(['=', '!', '<', '>', '~']))?,
    };
    let left = left.trim_end();
    // A key in quotes, as in JSON or `env["PASSWORD"]`
    let key = left.strip_suffix(']').unwrap_or(left);
    if let Some(quote) = key.chars().last().filter(|c| matches!(c, '"' | '\'' | '`')) {
        let inside = &key[..key.len() - 1];
        return sensitive(&inside[inside.rfind(quote)? + 1..]);
    }
    let last = |text: &str| -> String { text[text.trim_end_matches(in_a_name).len()..].to_string() };
    let name = last(left);
    if let Some(name) = sensitive(&name) {
        return Some(name);
    }
    // With its type between: `secret: &str = "..."`, `password: Optional[str] = "..."`, and Go's `password string = "..."`
    if let Some((named, kind)) = left.rsplit_once(':').filter(|(_, kind)| typed && !kind.contains([',', '(', ')', '{', '}', '"', '\'', '='])) {
        return Some(kind).filter(|k| !k.trim().is_empty()).and_then(|_| sensitive(&last(named.trim_end().trim_end_matches('?'))));
    }
    if name == "string" { sensitive(&last(left[..left.len() - name.len()].trim_end())) } else { None }
}

fn in_a_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '$')
}

/// The name, when one of its words says that its value is a password
fn sensitive(name: &str) -> Option<String> {
    // The name of a file or of a package, as in a list of them
    if name.contains('/') {
        return None;
    }
    let words = words(name);
    let pair = |a: &str, b: &str| words.windows(2).any(|w| w[0] == a && w[1] == b);
    let says = words.iter().any(|w| NAMES.contains(&w.as_str()) || w == "apikey") || pair("api", "key") || pair("private", "key") || pair("access", "key");
    (says && words.last().is_none_or(|w| !ABOUT.contains(&w.as_str()))).then(|| name.to_string())
}

/// Whether the value of such a name can be a password: no word, no sentence, no place to fill in
fn is_one(name: &str, value: &str) -> bool {
    // `max_tokens: 100000` is a number of tokens.
    let amount = value.chars().all(|c| c.is_ascii_digit()) && words(name).iter().any(|w| w == "token");
    value.chars().count() >= LEAST
        && !amount
        && !value.contains(char::is_whitespace)
        && value.contains(|c: char| c.is_ascii_digit() || "!@#$%^&*+=".contains(c))
        && !to_fill_in(value)
        && value.chars().any(|c| Some(c) != value.chars().next())
        && !value.contains("***")
        && !is_version(value)
}

/// `^10.0.0` or `1.2.3-beta1`, beside the name of a package
fn is_version(value: &str) -> bool {
    let number = value.trim_start_matches(['^', '~', '=', '<', '>', 'v']);
    let number = number.split(['-', '+']).next().unwrap_or_default();
    number.matches('.').count() >= 2 && number.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `${NAME}`, `{name}`, `$(command)`, `%s` or `<your key>`: the value is somewhere else
fn to_fill_in(value: &str) -> bool {
    value.contains(['{', '<']) || value.contains("%s") || value.contains("$(") || value.starts_with('$')
}

/// A line of a file of settings, with a value that needs no quotes. `named` is the name of the
/// line before, for Kubernetes, which writes `name: X` and then `value: y`.
fn setting(line: &str, named: &mut Option<String>, add: &mut impl FnMut(Why, Option<String>, Range<usize>)) {
    let before = named.take();
    let mut text = line.trim();
    for start in ["- ", "export ", "ENV ", "ARG "] {
        text = text.strip_prefix(start).unwrap_or(text).trim_start();
    }
    if text.is_empty() || text.starts_with(['#', ';', '!']) {
        return;
    }
    let Some(cut) = text.find(['=', ':']) else { return };
    let key = text[..cut].trim().trim_matches(['"', '\'']);
    if key.contains(|c| !in_a_name(c)) {
        return;
    }
    let rest = &text[cut + 1..];
    let value = rest.split(" #").next().unwrap_or_default().trim();
    if key == "name" {
        *named = Some(value.trim_matches(['"', '\'']).to_string());
        return;
    }
    let Some(name) = sensitive(key).or_else(|| before.filter(|_| key == "value").and_then(|n| sensitive(&n))) else { return };
    let bare = match value.as_bytes().first() {
        Some(quote @ (b'"' | b'\'')) => closes(&value[1..], *quote).map_or(value, |end| &value[1..=end]),
        _ => value,
    };
    if is_one(&name, bare) {
        // Both are parts of `line`, so the distance between them is the place of the value.
        let at = bare.as_ptr() as usize - line.as_ptr() as usize;
        add(Why::Name, Some(name), at..at + bare.len());
    }
}
