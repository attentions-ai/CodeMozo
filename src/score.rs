//! Compares the map with right answers. Strict: a link that is not in the answers is wrong.

use crate::map::{LinkKind, Map};
use crate::names::SymId;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One use and what it uses. `name` is empty for a whole module.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Answer {
    /// `repository/path/file.py`
    pub from: String,
    /// The line does not count when it is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub kind: String,
    pub to: String,
    pub name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Answers {
    /// The kinds of link that the list is complete for. Other kinds are not scored.
    pub kinds: Vec<String>,
    /// Files that were checked. Empty means every file.
    #[serde(default)]
    pub files: BTreeSet<String>,
    pub links: BTreeSet<Answer>,
    /// `(file, line)` of each use that must be reported as unresolved
    #[serde(default)]
    pub unresolved: BTreeSet<(String, u32)>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Count {
    pub right: usize,
    pub found: usize,
    pub wrong: usize,
}

impl Count {
    pub fn found_share(self) -> f64 {
        if self.right == 0 { 1.0 } else { self.found as f64 / self.right as f64 }
    }

    /// Wrong links among all links that CodeMozo made
    pub fn wrong_share(self) -> f64 {
        let made = self.found + self.wrong;
        if made == 0 { 0.0 } else { self.wrong as f64 / made as f64 }
    }
}

#[derive(Debug, Default)]
pub struct Score {
    /// By kind, then inside a repository (`false`) or across repositories (`true`)
    pub counts: BTreeMap<(String, bool), Count>,
    pub missed: Vec<Answer>,
    pub wrong: Vec<Answer>,
    pub missed_unresolved: Vec<(String, u32)>,
}

/// `repository/path` of the file a symbol is in
pub fn place(map: &Map, symbol: SymId) -> String {
    let file = &map.files[map.symbols[symbol].file];
    format!("{}/{}", map.repos[file.repo], file.path)
}

pub fn score(map: &Map, answers: &Answers) -> Score {
    let with_lines = answers.links.iter().any(|a| a.line.is_some());
    let made: BTreeSet<Answer> = map
        .links
        .iter()
        .filter(|l| answers.kinds.iter().any(|k| k == l.kind.as_str()))
        .map(|l| Answer {
            from: place(map, l.from),
            line: with_lines.then_some(l.line),
            kind: l.kind.as_str().to_string(),
            to: place(map, l.to),
            name: map.symbols[l.to].qual.clone(),
        })
        .filter(|a| answers.files.is_empty() || answers.files.contains(&a.from))
        .collect();
    let mut score = Score::default();
    for kind in &answers.kinds {
        score.counts.insert((kind.clone(), false), Count::default());
        score.counts.insert((kind.clone(), true), Count::default());
    }
    let across = |a: &Answer| a.from.split('/').next() != a.to.split('/').next();
    for a in answers.links.iter().filter(|a| answers.kinds.contains(&a.kind)) {
        let count = score.counts.entry((a.kind.clone(), across(a))).or_default();
        count.right += 1;
        if made.contains(a) {
            count.found += 1;
        } else {
            score.missed.push(a.clone());
        }
    }
    for a in made.difference(&answers.links) {
        score.counts.entry((a.kind.clone(), across(a))).or_default().wrong += 1;
        score.wrong.push(a.clone());
    }
    let unresolved: BTreeSet<(String, u32)> =
        map.unresolved.iter().map(|u| (place(map, u.from), u.line)).collect();
    score.missed_unresolved = answers.unresolved.difference(&unresolved).cloned().collect();
    score
}

impl Score {
    pub fn total(&self, across: bool) -> Count {
        let mut total = Count::default();
        for ((_, a), c) in &self.counts {
            if *a == across {
                total.right += c.right;
                total.found += c.found;
                total.wrong += c.wrong;
            }
        }
        total
    }

    pub fn print(&self, show: usize) {
        println!("{:<11}{:<8}{:>8}{:>8}{:>9}{:>7}{:>9}", "kind", "", "right", "found", "", "wrong", "");
        let row = |kind: &str, across: bool, c: Count| {
            let side = if across { "across" } else { "inside" };
            let (found, wrong) = (c.found_share() * 100.0, c.wrong_share() * 100.0);
            println!("{kind:<11}{side:<8}{:>8}{:>8}{found:>8.1}%{:>7}{wrong:>8.2}%", c.right, c.found, c.wrong);
        };
        for ((kind, across), c) in self.counts.iter().filter(|(_, c)| **c != Count::default()) {
            row(kind, *across, *c);
        }
        row("all", false, self.total(false));
        row("all", true, self.total(true));
        for (what, list) in [("missed", &self.missed), ("wrong", &self.wrong)] {
            // Spread over the whole list, so that one repository does not fill the sample.
            for a in list.iter().step_by((list.len() / show.max(1)).max(1)).take(show) {
                let line = a.line.map(|l| format!(":{l}")).unwrap_or_default();
                println!("  {what}  {}{line}  {}  {}::{}", a.from, a.kind, a.to, a.name);
            }
        }
        for (file, line) in self.missed_unresolved.iter().take(show) {
            println!("  not reported as unresolved  {file}:{line}");
        }
    }
}

// ---------- answers written as comments ----------

/// Reads the `# =>` comments described in `tests/worlds/README.md`.
pub fn read_marks(folder: &Path) -> Result<Answers> {
    let mut answers = Answers { kinds: LinkKind::ALL.iter().map(|k| k.as_str().to_string()).collect(), ..Answers::default() };
    let mut repos: Vec<PathBuf> = folder.read_dir()?.map(|e| Ok(e?.path())).collect::<Result<_>>()?;
    repos.sort();
    for root in repos.iter().filter(|r| r.is_dir()) {
        let repo = root.file_name().context("no folder name")?.to_string_lossy().into_owned();
        for entry in walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            let inside = entry.path().strip_prefix(root)?.to_string_lossy().replace('\\', "/");
            // Marks are comments, written as the language writes them.
            let view = crate::lang::csharp::is_view(&inside);
            // A config file with `#` comments, as a Dockerfile or Docker Compose, has marks too.
            // In JSON, which has no comments, a mark is a key that starts with `//`, on the line
            // above: `"//start => runs src/main.ts": "why",`.
            let json = crate::format::Format::of(&inside).is_some() && inside.ends_with(".json");
            let config = crate::format::Format::of(&inside).is_some();
            let marker = match crate::lang::Lang::of(&inside) {
                // Razor: `<!-- => call ::Ship -->`, and C# comments in its code
                Some(_) if view => "  <!-- ",
                Some(lang) => lang.spec().mark,
                None if config => "  # ",
                None => continue,
            };
            let from = format!("{repo}/{inside}");
            let source = std::fs::read_to_string(entry.path())?;
            // In a config file a mark can be a line of its own, for the next line that is no comment:
            // a Dockerfile takes a `#` after a command as part of the command.
            let above = |text: &str| config && !json && (text.starts_with("# =>") || text.starts_with("# ??"));
            let key = |text: &str| -> Option<String> {
                let key = text.trim_start().strip_prefix("\"//").filter(|_| json)?.split('"').next()?;
                let at = key.find("=>").or_else(|| key.find("??"))?;
                Some(format!("  # {}", &key[at..]))
            };
            let next = |i: usize| source.lines().enumerate().skip(i + 1).find(|(_, t)| !t.trim_start().starts_with('#')).map_or(i, |(n, _)| n);
            for (i, text) in source.lines().enumerate() {
                let (i, text) = match key(text) {
                    Some(mark) => (i + 1, mark),
                    None if json => continue,
                    None if above(text) => (next(i), format!("  {text}")),
                    None => (i, text.to_string()),
                };
                let text = text.as_str();
                let line = i as u32 + 1;
                let found = text.rsplit_once(marker).or_else(|| text.rsplit_once("  // ").filter(|_| view));
                let Some((_, comment)) = found else { continue };
                let comment = if view { comment.trim_end().trim_end_matches("-->").trim_end() } else { comment };
                // OCaml: `(* => call ::f *)`
                let comment = comment.trim_end().strip_suffix("*)").map_or(comment, str::trim_end);
                if !comment.starts_with("=>") && !comment.starts_with("??") {
                    continue;
                }
                if comment.contains("??") {
                    answers.unresolved.insert((from.clone(), line));
                }
                let links = comment.trim_start_matches("=>").replace("??", "");
                for link in links.split(';').map(str::trim).filter(|l| !l.is_empty()) {
                    answers.links.insert(mark(link, &repo, &from, line).with_context(|| format!("{from}:{line}"))?);
                }
            }
        }
    }
    Ok(answers)
}

fn mark(text: &str, repo: &str, from: &str, line: u32) -> Result<Answer> {
    let (kind, target) = text.split_once(' ').context("a mark needs a kind and a target")?;
    if LinkKind::parse(kind).is_none() {
        bail!("there is no kind of link named {kind}");
    }
    let (file, name) = target.split_once("::").unwrap_or((target, ""));
    let to = match file.split_once(':') {
        _ if file.is_empty() => from.to_string(),
        Some((repo, path)) => format!("{repo}/{path}"),
        None => format!("{repo}/{file}"),
    };
    Ok(Answer { from: from.to_string(), line: Some(line), kind: kind.to_string(), to, name: name.to_string() })
}
