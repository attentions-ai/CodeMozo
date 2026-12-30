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
    /// The lines of a private key
    Key,
}

/// A value that looks like a password. It says where, and never what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub line: u32,
    pub name: Option<String>,
    pub why: Why,
    /// The bytes of the value in the text, without its quotes
    pub at: Range<usize>,
    /// It goes on with the value before it, as the second text of `"..." + "..."`, and is not one more
    pub part: bool,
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

/// Pages with code in them, whose values have quotes as in every code
const PAGES: [&str; 5] = [".html", ".htm", ".vue", ".svelte", ".astro"];

/// Whether the values of a file need no quotes: every file that is of no language, and a script of a shell
pub fn settings(path: &str) -> bool {
    Lang::of(path).is_none_or(|lang| lang == Lang::Bash) && !PAGES.iter().any(|end| path.ends_with(end))
}

/// Whether a value of a line needs quotes to be one
#[derive(Clone, Copy, PartialEq)]
enum Quotes {
    /// It is code.
    Needed,
    /// Nobody says what it is. A value without them must look like no code.
    Unsure,
    /// It is a file of settings.
    Free,
}

/// Everything in `text` that looks like a password or a key, in the order of the text. `settings`
/// is for a file as `.env` or Docker Compose, where a value needs no quotes.
pub fn find(text: &str, settings: bool) -> Vec<Found> {
    find_by(text, |_| if settings { Quotes::Free } else { Quotes::Needed })
}

/// As [`find`], where `quotes` says it for each line
fn find_by(text: &str, quotes: impl Fn(&str) -> Quotes) -> Vec<Found> {
    let mut all = Vec::new();
    private_keys(text, &mut all);
    let (mut start, mut named, mut goes_on) = (0, None, None);
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let number = i as u32 + 1;
        let mut add = |why, name: Option<String>, at: Range<usize>, part| all.push(Found { line: number, name, why, at: start + at.start..start + at.end, part });
        shapes(line, &mut add);
        addresses(line, &mut add);
        bearer(line, &mut add);
        escaped(line, &mut add);
        quoted(line, &mut goes_on, &mut add);
        let quotes = quotes(line);
        if quotes != Quotes::Needed {
            marked(line, &mut add);
            options(line, &mut add);
            tags(line, &mut add);
        }
        if quotes == Quotes::Free {
            setting(line, &mut named, &mut add);
            pairs(line, 0, false, &mut add);
            flow(line, &mut add);
        }
        start += line.len();
    }
    merged(all)
}

/// Rules can find the same value, or parts of it. What any of them covers is one value.
fn merged(mut all: Vec<Found>) -> Vec<Found> {
    all.sort_by_key(|f| (f.at.start, std::cmp::Reverse(f.at.end)));
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        match out.last_mut() {
            Some(last) if f.at.start < last.at.end => last.at.end = last.at.end.max(f.at.end),
            _ => out.push(f),
        }
    }
    out
}

/// The text with [`HIDDEN`] in the place of each value. It has as many lines as before.
pub fn hide(text: &str, settings: bool) -> String {
    hide_count(text, settings).0
}

/// As [`hide`], and how many values it hid
pub fn hide_count(text: &str, settings: bool) -> (String, usize) {
    replace(text, find(text, settings))
}

fn replace(text: &str, all: Vec<Found>) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let count = all.iter().filter(|f| !f.part).count();
    let mut from = 0;
    for f in all {
        out.push_str(&text[from..f.at.start]);
        match f.why {
            Why::Key => hide_key(&text[f.at.clone()], &mut out),
            _ => out.push_str(HIDDEN),
        }
        from = f.at.end;
    }
    out.push_str(&text[from..]);
    (out, count)
}

/// An address without its scheme, as a question names it, with its password hidden
pub fn hide_in_address(name: &str) -> String {
    hide(&format!("://{name}"), false).split_off(3)
}

/// The lines of a private key without its letters. What code has between them stays, as quotes
/// and `+`, so that the code can still be read.
fn hide_key(key: &str, out: &mut String) {
    let of_key = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    let (mut rest, mut said) = (key, false);
    while let Some(c) = rest.chars().next() {
        if c == '\\' {
            // `\n` inside a text is one sign.
            let end = rest.char_indices().nth(2).map_or(rest.len(), |(i, _)| i);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest.find(|c| !of_key(c)).unwrap_or(rest.len());
        if rest[..end].contains(|c: char| c.is_ascii_alphanumeric()) {
            if !said {
                out.push_str(HIDDEN);
            }
            said = true;
            rest = &rest[end..];
        } else {
            let end = end.max(c.len_utf8());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
    }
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

// ---------- in the output of a command ----------

/// Commands that print settings with no file to name
const TELLERS: [&str; 15] =
    ["kubectl", "oc", "docker", "docker-compose", "podman", "helm", "vault", "aws", "gcloud", "az", "terraform", "tofu", "heroku", "sops", "doppler"];
/// Files of settings whose names have no ending
const NO_ENDING: [&str; 5] = ["Dockerfile", "credentials", ".netrc", ".pgpass", ".npmrc"];
/// How the names of files of settings end
const ENDINGS: [&str; 20] = [
    "env", "envrc", "yml", "yaml", "ini", "cfg", "cnf", "conf", "config", "toml", "json", "json5", "properties", "tfvars", "tfstate", "hcl", "xml", "plist", "sh", "bash",
];
/// How the names of files of private keys start or end
const KEYS: [&str; 4] = ["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"];
const KEY_ENDINGS: [&str; 4] = [".pem", ".key", ".p8", ".ppk"];

/// What a command printed, with [`HIDDEN`] in the place of each value, and how many it hid. The lines
/// can have marks before them, as the numbers of `cat -n`, the places of `grep -n`, and the signs of
/// `git diff`. What a line needs to count as a setting depends on the file that it is of. When it
/// hides something in a text with colours, the colours go.
pub fn hide_output(text: &str, command: &str) -> (String, usize) {
    if text.contains('\x1b') {
        let (hidden, count) = hide_plain(&without_colours(text), command);
        return if count == 0 { (text.to_string(), 0) } else { (hidden, count) };
    }
    hide_plain(text, command)
}

/// The text without the signs that a terminal takes for colours and links
fn without_colours(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split('\x1b');
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let rest = if let Some(colour) = part.strip_prefix('[') {
            colour.find(|c: char| ('@'..='~').contains(&c)).map(|end| &colour[end + 1..])
        } else if let Some(link) = part.strip_prefix(']') {
            // It ends with a bell, or with another escape and `\`.
            Some(link.split_once('\x07').map_or("", |(_, rest)| rest))
        } else {
            Some(part.strip_prefix('\\').unwrap_or(part))
        };
        out.push_str(rest.unwrap_or_default());
    }
    out
}

fn hide_plain(text: &str, command: &str) -> (String, usize) {
    let words: Vec<&str> = command.split(|c: char| c.is_whitespace() || "\"'`;|&<>()=".contains(c)).filter(|w| !w.is_empty()).collect();
    let has = |names: &[&str]| words.iter().any(|w| names.contains(&last_part(w)));
    let code = words.iter().any(|w| !w.starts_with('-') && !settings(w));
    let named = has(&TELLERS) || !code && words.iter().any(|w| is_settings_file(w));
    let key = words.iter().map(|w| last_part(w)).any(|w| KEYS.contains(&w) || KEY_ENDINGS.iter().any(|end| w.ends_with(end)));
    let (searches, blames) = (has(&["grep", "egrep", "rg", "zgrep"]), has(&["blame", "annotate"]));
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut diff = Diff::default();
    // Lines of one file that follow each other are read as one text: a private key has many lines.
    let mut groups: Vec<(Option<String>, Vec<(&str, &str)>)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let (mark, file) = match diff.mark(line, lines.get(i + 1).copied().unwrap_or_default()) {
            Some(mark) => (mark, diff.file_of(line)),
            None if blames => (blame(line), None),
            None => place_before(line, searches),
        };
        let cut = line.split_at(mark);
        match groups.last_mut() {
            Some((of, group)) if *of == file => group.push(cut),
            _ => groups.push((file, vec![cut])),
        }
    }
    let (mut out, mut count) = (String::with_capacity(text.len()), 0);
    for (file, group) in groups {
        let quotes = match file.as_deref() {
            None if named => Quotes::Free,
            None => Quotes::Unsure,
            Some(file) if settings(file) => Quotes::Free,
            Some(_) => Quotes::Needed,
        };
        let bare: String = group.iter().map(|(_, line)| *line).collect();
        let mut found = find_by(&bare, |line| if is_variable(line) { Quotes::Free } else { quotes });
        if key {
            lines_of_keys(&bare, &mut found);
            found = merged(found);
        }
        let (hidden, n) = replace(&bare, found);
        count += n;
        for ((mark, _), line) in group.iter().zip(hidden.split_inclusive('\n')) {
            out.push_str(mark);
            out.push_str(line);
        }
    }
    (out, count)
}

fn last_part(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether a word of a command names a file of settings, as `.env` or `conf/app.yml`
fn is_settings_file(word: &str) -> bool {
    let name = last_part(word);
    let ending = name.rsplit_once('.').is_some_and(|(_, end)| ENDINGS.contains(&end));
    !word.contains("://") && !word.starts_with('-') && (NO_ENDING.contains(&name) || name.starts_with(".env") || ending)
}

/// Where the text of a line of `git blame` starts: `3f2a91bc (Crew One 2026-12-01 10:00:00 +0530 3) text`
fn blame(line: &str) -> usize {
    let hash = line.trim_start_matches('^');
    if hash.len() - hash.trim_start_matches(|c: char| c.is_ascii_hexdigit()).len() < 7 {
        return 0;
    }
    let Some(open) = line.find('(') else { return 0 };
    let number = |at: usize| line[open..at].ends_with(|c: char| c.is_ascii_digit());
    line[open..].match_indices(") ").map(|(at, _)| open + at).find(|at| number(*at)).map_or(0, |at| at + 2)
}

/// `NAME=value`, as `printenv` writes it
fn is_variable(line: &str) -> bool {
    let line = line.strip_prefix("export ").unwrap_or(line);
    line.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

/// Where the text of a line starts, after the place or the number that a command writes before it,
/// and the file of that place
fn place_before(line: &str, searches: bool) -> (usize, Option<String>) {
    let digits = |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    // `     1<tab>` of `cat -n`
    let space = line.len() - line.trim_start_matches(' ').len();
    let number = digits(&line[space..]);
    if number > 0 && line[space + number..].starts_with('\t') {
        return (space + number + 1, None);
    }
    // `12:` or `12-` of a search in one file
    if searches && number > 0 && line[number..].starts_with([':', '-']) {
        return (number + 1, None);
    }
    let is_path = |path: &str| !path.is_empty() && path.contains(['.', '/']) && path.contains(char::is_alphabetic) && !path.contains(['"', '\'', '=', '(', '\t']);
    // `path:12:` or, for the lines around, `path-12-`
    for sign in [':', '-'] {
        if sign == '-' && !searches {
            continue;
        }
        for (at, _) in line.match_indices(sign).take(20) {
            let number = digits(&line[at + 1..]);
            if number > 0 && line[at + 1 + number..].starts_with(sign) && is_path(&line[..at]) {
                return (at + number + 2, Some(line[..at].to_string()));
            }
        }
    }
    // `path:`, which can also be the name of a setting, as `pier.db.password: ...`
    if searches && let Some((path, rest)) = line.split_once(':') {
        let is_name = rest.starts_with(' ') && sensitive(path).is_some();
        if is_path(path) && (!path.contains(' ') || is_settings_file(path)) && !is_name {
            return (path.len() + 1, Some(path.to_string()));
        }
    }
    // `path-`, for the lines around with no numbers
    if searches && let Some((at, _)) = line.match_indices('-').take(20).find(|(at, _)| is_path(&line[..*at]) && is_settings_file(&line[..*at])) {
        return (at + 1, Some(line[..at].to_string()));
    }
    (0, None)
}

/// Where a patch is, line by line
#[derive(Default)]
struct Diff {
    file: Option<String>,
    /// The file before, which can be another one
    old: Option<String>,
    inside: bool,
}

impl Diff {
    /// The file that a line of the patch is of
    fn file_of(&self, line: &str) -> Option<String> {
        let old = self.old.as_ref().filter(|_| self.inside && line.starts_with('-'));
        old.or(self.file.as_ref()).cloned()
    }

    /// How long the mark of a line of a patch is, or None when the line is of no patch
    fn mark(&mut self, line: &str, next: &str) -> Option<usize> {
        let name = |rest: &str| {
            let path = rest.trim_end().split('\t').next().unwrap_or_default();
            let path = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path);
            (path != "/dev/null").then(|| path.to_string())
        };
        if line.starts_with("diff ") || line.starts_with("--- ") && next.starts_with("+++ ") {
            let old = line.strip_prefix("--- ").and_then(name);
            *self = Diff { file: old.clone(), old, inside: false };
            return self.file.as_ref().map(|_| 0);
        }
        if !self.inside && let Some(rest) = line.strip_prefix("+++ ") {
            self.file = name(rest).or(self.file.take());
        }
        if line.starts_with("@@ ") {
            self.inside = self.file.is_some();
            return self.file.as_ref().map(|_| 0);
        }
        if !self.inside {
            return self.file.as_ref().map(|_| 0);
        }
        if line.starts_with(['+', '-', ' ', '\\']) {
            return Some(1);
        }
        if line.trim().is_empty() {
            return Some(0);
        }
        // The patch is over, as in `git log -p`.
        *self = Diff::default();
        None
    }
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
            find(&String::from_utf8_lossy(&bytes), settings(file)).into_iter().filter(|f| !f.part).map(|f| Place {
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

type Add<'a> = &'a mut dyn FnMut(Why, Option<String>, Range<usize>, bool);

/// The lines between the two marks of a private key. A mark alone, as in code that looks for one, is no key.
fn private_keys(text: &str, all: &mut Vec<Found>) {
    // `tail` cut its start off.
    if let Some(end) = text.find("-----END ").filter(|end| !text[..*end].contains("-----BEGIN "))
        && text[end..].lines().next().is_some_and(|l| l.contains("PRIVATE KEY-----"))
    {
        let run: usize = text[..end].split_inclusive('\n').rev().take_while(|l| l.ends_with('\n') && is_of_a_key(l)).map(str::len).sum();
        lines_of_a_key(text, end - run, all);
    }
    let (mut from, mut line, mut counted) = (0, 1, 0);
    while let Some(at) = text[from..].find("-----BEGIN ") {
        let begin = from + at;
        from = begin + 11;
        let head = text[from..].split(['\n', '"', '\'']).next().unwrap_or_default();
        let head = &head[..floor(head, 80)];
        let Some(kind) = head.find("PRIVATE KEY") else { continue };
        let Some(close) = head[kind..].find("-----") else { continue };
        let first = from + kind + close + 5;
        let Some(length) = text[first..].find("-----END ") else {
            // `head` cut its end off.
            let start = first + text[first..].find('\n').map_or(text.len() - first, |at| at + 1);
            lines_of_a_key(text, start, all);
            break;
        };
        let body = &text[first..first + length];
        // The next key starts before this one ends.
        if let Some(next) = body.find("-----BEGIN ") {
            from = first + next;
            continue;
        }
        from = first + length;
        // Code that writes or looks for a key has code between the marks. A line as `Version: GnuPG (Linux)` is of the key.
        let code = body.lines().filter(|l| !l.split_once(": ").is_some_and(|(name, _)| name.chars().all(|c| c.is_ascii_alphabetic() || c == '-')));
        if code.into_iter().any(|l| l.contains('(')) || body.chars().filter(|c| c.is_ascii_alphanumeric()).count() < SHAPE {
            continue;
        }
        let at = first + body.len() - body.trim_start().len()..first + body.trim_end().len();
        line += text[counted..at.start].matches('\n').count() as u32;
        counted = at.start;
        all.push(Found { line, name: None, why: Why::Key, at, part: false });
    }
}

/// Whether a line is of the letters of a key, and of nothing else
fn is_of_a_key(line: &str) -> bool {
    let line = line.trim_end();
    !line.is_empty() && line.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
}

/// The lines of a key from `start` on, without its marks. It gives where they end. A key has long lines.
fn lines_of_a_key(text: &str, start: usize, all: &mut Vec<Found>) -> usize {
    let (mut end, mut longest) = (start, 0);
    for line in text[start..].split_inclusive('\n').take_while(|l| is_of_a_key(l)) {
        end += line.len();
        longest = longest.max(line.trim_end().len());
    }
    if longest >= 40 {
        let line = text[..start].matches('\n').count() as u32 + 1;
        all.push(Found { line, name: None, why: Why::Key, at: start..start + text[start..end].trim_end().len(), part: false });
    }
    end
}

/// Every run of such lines, in what a command printed of the file of a key
fn lines_of_keys(text: &str, all: &mut Vec<Found>) {
    let mut at = 0;
    while at < text.len() {
        let end = lines_of_a_key(text, at, all);
        at = if end > at { end } else { at + text[at..].find('\n').map_or(text.len() - at, |n| n + 1) };
    }
}

/// The place of a letter, at `at` or just before it
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn in_a_key(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn shapes(line: &str, add: Add) {
    let whole = |from: usize| from + line[from..].find(|c| !in_a_key(c)).unwrap_or(line.len() - from);
    let alone = |at: usize| !line[..at].ends_with(in_a_key);
    for start in STARTS {
        for (at, _) in line.match_indices(start).filter(|(at, _)| alone(*at)) {
            let end = whole(at);
            let rest = &line[at + start.len()..end];
            // `sk-fading-circle-large` is a name of a style. A key has digits.
            if rest.len() >= SHAPE && rest.contains(|c: char| c.is_ascii_digit()) {
                add(Why::Shape, None, at..end, false);
            }
        }
    }
    for (at, _) in line.match_indices("AKIA").filter(|(at, _)| alone(*at)) {
        let end = whole(at);
        if end - at == 20 && line[at..end].chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            add(Why::Shape, None, at..end, false);
        }
    }
}

/// The password of an address, as in `postgres://crew:password@host`
fn addresses(line: &str, add: Add) {
    for (at, _) in line.match_indices("://") {
        let from = at + 3;
        let near = &line[from..from + floor(&line[from..], FAR)];
        let host = near.split(|c: char| c.is_whitespace() || "/?#\"'`<>".contains(c)).next().unwrap_or_default();
        let Some((user, _)) = host.rsplit_once('@') else { continue };
        let Some((name, password)) = user.split_once(':') else { continue };
        let example = EXAMPLES.contains(&password.to_lowercase().as_str()) || password.contains("***");
        if !password.is_empty() && password != HIDDEN && !to_fill_in(password) && !example {
            let start = from + name.len() + 1;
            add(Why::Address, None, start..start + password.len(), false);
        }
    }
}

// ---------- by the name ----------

/// A quoted text straight after a name and `=`, `:`, `:=` or `=>`, with the texts that are added to
/// it. `goes_on` says that the line before ended with such a value, and whether a sign as `+` came after it.
fn quoted(line: &str, goes_on: &mut Option<bool>, add: Add) {
    let bytes = line.as_bytes();
    let (mut from, mut open) = (0, 0);
    let start = line.len() - line.trim_start().len();
    let joined = |c: char| c == '+' || c == '.';
    let next = start + line[start..].find(|c: char| !(joined(c) || c == ' ')).unwrap_or(0);
    // The line before ended with a sign that adds, or this one starts with it.
    if goes_on.take().is_some_and(|sign| sign || line[start..].starts_with(joined)) {
        from = pieces(line, next, goes_on, add);
        open = from;
    }
    // The quotes that nothing closes, from here to the end of the line
    let mut dead = [false; 128];
    while let Some(at) = line[from..].find(['"', '\'', '`']).map(|at| from + at) {
        let quote = bytes[at];
        let triple = at >= open && quote != b'`' && bytes[at..].starts_with(&[quote; 3]);
        let mark = bytes[..at].iter().rev().take(2).take_while(|b| b.is_ascii_alphabetic() || **b == b'@' || **b == b'$').count();
        // The letters before a quote, as in `f"..."` or `@"..."`, are not part of the name.
        let name = name_before(near(line, at - mark)).or_else(|| name_before(near(line, at)));
        if name.is_none() && (at < open || dead[quote as usize]) {
            from = at + 1;
            continue;
        }
        let (first, wide) = if triple { (at + 3, 3) } else { (at + 1, 1) };
        let length = match triple {
            true => Some(line[first..].find(&line[at..first]).unwrap_or(line[first..].trim_end().len())),
            false => closes(&line[first..], quote),
        };
        let Some(length) = length else {
            dead[quote as usize] = true;
            from = at + 1;
            continue;
        };
        let mut end = first + length;
        // A text can hold names of its own, as `"Server=db;Password=..."`.
        if at >= open {
            pairs(&line[first..end], first, true, add);
            // A header, as in `'x-api-key: ...'`
            if let Some((name, value)) = line[first..end].split_once(": ")
                && name.chars().all(in_a_name)
                && let Some(name) = sensitive(name)
                && is_no_code(&name, value)
            {
                add(Why::Name, Some(name), end - value.len()..end, false);
            }
            open = (end + wide).min(line.len());
        }
        let Some(name) = name else {
            from = first;
            continue;
        };
        // A quote that is written twice is one quote in the text.
        while !triple && bytes.get(end + 1) == Some(&quote) {
            let Some(more) = closes(&line[end + 2..], quote) else { break };
            end += 2 + more;
        }
        from = (end + wide).min(line.len());
        if is_one(&name, &line[first..end]) {
            add(Why::Name, Some(name), first..end, false);
            from = pieces(line, from, goes_on, add);
        }
        open = open.max(from);
    }
}

/// As [`quoted`], for code in a text of its own, whose quotes are `\"`
fn escaped(line: &str, add: Add) {
    let mut quotes = line.match_indices("\\\"").map(|(at, _)| at).peekable();
    while let Some(at) = quotes.next() {
        let Some(end) = quotes.peek().copied() else { return };
        let value = &line[at + 2..end];
        if value.len() <= LONGEST
            && let Some(name) = name_before(&near(line, at).replace("\\\"", "\""))
            && is_one(&name, value)
        {
            add(Why::Name, Some(name), at + 2..end, false);
        }
    }
}

/// The texts that code adds to a value, as `+ "..."`, from `from` on. It gives where they end.
fn pieces(line: &str, mut from: usize, goes_on: &mut Option<bool>, add: Add) -> usize {
    loop {
        let rest = &line[from..];
        let gap = rest.len() - rest.trim_start_matches([' ', '\t', '+', '.', '\\']).len();
        let text = &rest[gap..];
        let Some(quote) = text.bytes().next().filter(|b| matches!(b, b'"' | b'\'' | b'`')) else {
            // The next line says whether it goes on.
            *goes_on = text.trim().is_empty().then(|| !rest[..gap].trim().is_empty());
            return from;
        };
        let Some(length) = closes(&text[1..], quote) else { return from };
        let first = from + gap + 1;
        if length > 0 && &line[first..first + length] != HIDDEN {
            add(Why::Name, None, first..first + length, true);
        }
        from = first + length + 1;
    }
}

/// How far a name can be from its value, and how long an address can be before its host
const FAR: usize = 200;

/// The part of a line just before `at`. Generated code can have very long lines.
fn near(line: &str, at: usize) -> &str {
    &line[floor(line, at.saturating_sub(FAR))..at]
}

/// Each `name=value` without quotes, as in a command, an address or a connection. `start` is where
/// `text` is in its line. `whole` says that the text is what quotes hold, so that a quote in it ends nothing.
fn pairs(text: &str, start: usize, whole: bool, add: Add) {
    // `Server=db;Password=...;` ends at `;` only.
    let connection = text.contains(';');
    let ends = |c: char| {
        c.is_whitespace()
            || c == ';'
            || matches!(c, '"' | '\'' | '`') && !(whole && connection)
            || matches!(c, '&' | '|') && !connection
            || c == ')' && !whole
    };
    // Where the last value ended, and the last one that was found. A long line can hold very many.
    let (mut end, mut found) = (0, 0);
    for (at, _) in text.match_indices('=') {
        let from = at + 1;
        if from < found {
            continue;
        }
        let before = near(text, at);
        let name = &before[before.trim_end_matches(in_a_name).len()..];
        // `$TOKEN=` puts the value of a variable there.
        let Some(name) = sensitive(name.trim_start_matches('-')).filter(|name| !name.starts_with('$')) else { continue };
        if end < from {
            end = from + text[from..].find(ends).unwrap_or(text.len() - from);
        }
        let value = &text[from..end];
        if value.len() > LONGEST {
            continue;
        }
        // `token=getToken1(user)` is code.
        let call = value.find('(').is_some_and(|open| open > 0 && value[..open].chars().all(in_a_name));
        if !call && is_one(&name, value) {
            add(Why::Name, Some(name), start + from..start + from + value.len(), false);
            found = end;
        }
    }
}

/// The most letters of a value in the middle of a line. More are the code of a page in one line.
const LONGEST: usize = 2048;

/// Whether a value without quotes can only be a value: `harbor-4472` is one, and `form.token1` or `tokens[0]` can be code
fn is_no_code(name: &str, value: &str) -> bool {
    let word = value.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    let lower = value.to_lowercase();
    let speaks = value.contains('.') || NAMES.iter().chain(&["sha", "base64", "key"]).any(|n| lower.contains(n));
    let random = value.len() >= 8 && value.chars().filter(char::is_ascii_digit).count() >= 2 && !speaks;
    is_one(name, value) && !value.contains(['(', ')', '[', ']', ',', ';', '"', '\'', '`']) && (!word || random)
}

/// The bytes of `part` in the line that it is cut from
fn place_in(line: &str, part: &str) -> Range<usize> {
    let at = part.as_ptr() as usize - line.as_ptr() as usize;
    at..at + part.len()
}

/// A token in a header: `Authorization: Bearer ...`
fn bearer(line: &str, add: Add) {
    for (at, word) in line.match_indices("Bearer ") {
        let from = at + word.len();
        let end = from + line[from..].find(|c: char| !(c.is_ascii_alphanumeric() || "-._~+/=".contains(c))).unwrap_or(line.len() - from);
        if end - from >= 12 && line[from..end].contains(|c: char| c.is_ascii_digit()) {
            add(Why::Name, Some("Bearer".into()), from..end, false);
        }
    }
}

/// `name: value` or `name = value` with no quotes, after any marks that a command writes before a line, as
/// `  12  ` or `| +`. A changed value of `git diff --word-diff` is as `[-old-]{+new+}`.
fn marked(line: &str, add: Add) {
    let Some(start) = line.find(|c: char| c.is_alphabetic() || c == '_') else { return };
    let text = line[start..].trim_end();
    // `password value`, as in `.netrc` and in what a vault prints
    let words: Vec<&str> = text.split_whitespace().take(8).collect();
    if let Some(i) = words.iter().position(|w| matches!(*w, "password" | "passwd"))
        && let Some(value) = words.get(i + 1)
        && (i == 0 || matches!(words[0], "machine" | "login" | "default"))
        && (i + 2 == words.len() || words[0] == "machine")
        && is_no_code(words[i], value)
    {
        add(Why::Name, Some(words[i].into()), place_in(line, value), false);
    }
    let Some(cut) = text.find([':', '=']) else { return };
    let (key, rest) = (text[..cut].trim_end(), &text[cut + 1..]);
    let gives = if text[cut..].starts_with(':') { rest.starts_with(' ') } else { !rest.starts_with(['=', '>', '~']) };
    if !gives || key.ends_with('-') || key.contains(|c| !in_a_name(c)) || text.ends_with([',', ';', '{']) {
        return;
    }
    let Some(name) = sensitive(key) else { return };
    let mut parts = vec![rest.trim()];
    for sign in ["[-", "-]", "{+", "+}"] {
        parts = parts.into_iter().flat_map(|p| p.split(sign)).filter(|p| !p.is_empty()).collect();
    }
    for value in parts.into_iter().filter(|v| is_no_code(&name, v)) {
        add(Why::Name, Some(name.clone()), place_in(line, value), false);
    }
}

/// The options of a command: `--password value`, `--password=value`, and `curl -u name:value`
fn options(line: &str, add: Add) {
    if !line.contains(" -") && !line.starts_with('-') {
        return;
    }
    let mut words = line.split_whitespace().peekable();
    let mut curl = false;
    while let Some(word) = words.next() {
        curl |= last_part(word) == "curl";
        let next = words.peek().map(|v| v.trim_matches(['"', '\'']));
        let (name, value) = match word.strip_prefix("--") {
            _ if curl && matches!(word, "-u" | "--user") => ("password", next.and_then(|v| Some(v.split_once(':')?.1))),
            Some(option) => match option.split_once('=') {
                Some((name, value)) => (name, Some(value.trim_matches(['"', '\'']))),
                None => (option, next),
            },
            None => continue,
        };
        if let Some(value) = value.filter(|v| !v.starts_with('-') && v.len() <= LONGEST)
            && let Some(name) = sensitive(name)
            && is_one(&name, value)
        {
            add(Why::Name, Some(name), place_in(line, value), false);
        }
    }
}

/// `<password>value</password>`
fn tags(line: &str, add: Add) {
    let mut from = 0;
    for (at, _) in line.match_indices("</") {
        let name = line[at + 2..].split(['>', '<']).next().unwrap_or_default();
        let value = &line[line[from..at].rfind('>').map_or(at, |open| from + open + 1)..at];
        from = at + 2;
        if let Some(name) = sensitive(name).filter(|name| is_one(name, value)) {
            add(Why::Name, Some(name), place_in(line, value), false);
        }
    }
}

/// `{password: value, port: 1}` of YAML
fn flow(line: &str, add: Add) {
    let Some(open) = line.find('{') else { return };
    for part in line[open..].split(['{', ',', '}']) {
        let Some((name, value)) = part.trim().split_once(": ") else { continue };
        if name.chars().all(in_a_name)
            && let Some(name) = sensitive(name)
            && is_no_code(&name, value)
        {
            add(Why::Name, Some(name), place_in(line, value), false);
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
    // What a parser says of a text that it cannot read
    if before.ends_with("nexpected token:") {
        return None;
    }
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
    // `PGPASSWORD` is one word.
    let is_name = |w: &String| NAMES.contains(&w.as_str()) || w == "apikey" || w.ends_with("password") || w.ends_with("passwd");
    let says = words.iter().any(is_name) || ["api", "private", "access", "encryption", "app", "signing", "master"].iter().any(|of| pair(of, "key"));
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
/// line before, for Kubernetes, which writes `name: X` and then `value: y`. With `true` the whole
/// line is its value, as after `password: |`.
fn setting(line: &str, named: &mut Option<(String, bool)>, add: Add) {
    let before = named.take();
    let mut text = line.trim();
    if let Some((name, true)) = &before {
        if is_one(name, text) {
            add(Why::Name, Some(name.clone()), place_in(line, text), false);
        }
        return;
    }
    for start in ["- ", "export ", "ENV ", "ARG "] {
        text = text.strip_prefix(start).unwrap_or(text).trim_start();
    }
    if text.is_empty() || text.starts_with(['#', ';', '!']) {
        return;
    }
    let Some(cut) = text.find(['=', ':']) else { return };
    // Quotes around the name and the value, as in `- "DB_PASSWORD=x"`. The closing one is not of the value.
    let around = text.bytes().next().filter(|q| matches!(q, b'"' | b'\'') && !text[1..cut].contains(*q as char));
    let end = around.and_then(|quote| end_of(&text[cut + 1..], quote));
    let key = text[..cut].trim().trim_matches(['"', '\'']);
    if key.contains(|c| !in_a_name(c)) {
        return;
    }
    let rest = text[cut + 1..end.map_or(text.len(), |end| cut + 1 + end)].trim();
    if key == "name" {
        *named = Some(rest.split(" #").next().unwrap_or_default().trim().trim_matches(['"', '\'']).to_string()).map(|name| (name, false));
        return;
    }
    let Some(name) = sensitive(key).or_else(|| before.filter(|_| key == "value").and_then(|(n, _)| sensitive(&n))) else { return };
    if matches!(rest, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
        *named = Some((name, true));
        return;
    }
    let bare = match rest.as_bytes().first() {
        Some(quote @ (b'"' | b'\'')) => {
            // A shell and YAML let a value go on after its quote, as in `'it''s'`.
            let word = &rest[..word(rest)];
            word[1..].strip_suffix(*quote as char).unwrap_or(word)
        }
        // A list or a table has values of its own.
        Some(b'[' | b'{') => return,
        _ => rest.split(" #").next().unwrap_or_default().trim_end().trim_end_matches(','),
    };
    if is_one(&name, bare) {
        add(Why::Name, Some(name), place_in(line, bare), false);
    }
}

/// Where a quoted text ends. A quote that is written twice is one quote in the text.
fn end_of(text: &str, quote: u8) -> Option<usize> {
    let mut end = closes(text, quote)?;
    while text.as_bytes().get(end + 1) == Some(&quote) {
        end += 2 + closes(&text[end + 2..], quote)?;
    }
    Some(end)
}

/// How long the first word is, with every quoted part that touches it
fn word(text: &str) -> usize {
    let (mut open, mut skip) = (None, false);
    for (i, b) in text.bytes().enumerate() {
        match (std::mem::take(&mut skip), open) {
            (true, _) => {}
            // In single quotes a shell takes `\` as it is, so `'\''` closes, and opens again after it.
            (_, Some(quote)) if b == quote => open = None,
            (_, Some(b'"')) | (_, None) if b == b'\\' => skip = true,
            (_, Some(_)) => {}
            (_, None) if matches!(b, b'"' | b'\'') => open = Some(b),
            (_, None) if b.is_ascii_whitespace() || b",;}])".contains(&b) => return i,
            _ => {}
        }
    }
    text.len()
}
