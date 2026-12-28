//! Answers of the user about addresses that are not in the code. Every answer is optional.
//!
//! ```toml
//! [cargo]
//! papers_url = "document-store/document-desk"
//! weather_url = "outside"
//! ```
//!
//! The table is the repository that uses the setting. The value is the repository that the address
//! belongs to, with the start of the path if the address already has one.

use crate::store::SavedQuestion;
use crate::secrets;
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Somebody else's service
    Outside,
    Goes { repo: String, path: String },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answers(BTreeMap<String, BTreeMap<String, Answer>>);

const OUTSIDE: &str = "outside";

impl Answer {
    pub fn read(text: &str) -> Result<Answer> {
        let text = text.trim();
        let (repo, path) = text.split_once('/').unwrap_or((text, ""));
        match (repo, path) {
            ("", _) => bail!("an answer is `{OUTSIDE}`, or a repository and the start of the path"),
            (OUTSIDE, "") => Ok(Answer::Outside),
            _ => Ok(Answer::Goes { repo: repo.to_string(), path: path.to_string() }),
        }
    }

    fn write(&self) -> String {
        match self {
            Answer::Outside => OUTSIDE.to_string(),
            Answer::Goes { repo, path } if path.is_empty() => repo.clone(),
            Answer::Goes { repo, path } => format!("{repo}/{path}"),
        }
    }
}

impl Answers {
    /// A file that does not exist holds no answers.
    pub fn load(path: &Path) -> Result<Answers> {
        if !path.exists() {
            return Ok(Answers::default());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        Answers::parse(&text).with_context(|| format!("{} is not a file with answers", path.display()))
    }

    pub fn parse(text: &str) -> Result<Answers> {
        let mut out = Answers::default();
        for (repo, settings) in text.parse::<toml::Table>()? {
            for (name, answer) in settings.as_table().context("each repository needs its own [table]")? {
                let answer = answer.as_str().with_context(|| format!("the answer for {name} is not text"))?;
                out.set(&repo, name, Answer::read(answer)?);
            }
        }
        Ok(out)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut table = toml::Table::new();
        for (repo, settings) in &self.0 {
            let all = settings.iter().map(|(k, v)| (k.clone(), toml::Value::String(v.write()))).collect();
            table.insert(repo.clone(), toml::Value::Table(all));
        }
        let start = "# Where addresses go that are not in the code. CodeMozo reads it when you run `codemozo index`.\n\n";
        std::fs::write(path, format!("{start}{}", toml::to_string(&table)?))
            .with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn get(&self, repo: &str, name: &str) -> Option<&Answer> {
        let answers = self.0.get(repo)?;
        // An address with a password has another name in a map that hides it.
        answers.get(name).or_else(|| {
            let hidden = secrets::hide_in_address(name);
            answers.iter().find(|(old, _)| (hidden != name || old.contains(secrets::HIDDEN) || name.contains(secrets::HIDDEN)) && secrets::hide_in_address(old) == hidden).map(|(_, a)| a)
        })
    }

    pub fn set(&mut self, repo: &str, name: &str, answer: Answer) {
        self.0.entry(repo.to_string()).or_default().insert(name.to_string(), answer);
    }

    /// Repositories that an answer names but that were not read
    pub fn not_read(&self, repos: &[String]) -> Vec<String> {
        let goes = |a: &Answer| if let Answer::Goes { repo, .. } = a { Some(repo.clone()) } else { None };
        let mut out: Vec<String> =
            self.0.values().flat_map(|s| s.values()).filter_map(goes).filter(|r| !repos.contains(r)).collect();
        out.sort();
        out.dedup();
        out
    }
}

/// Asks one question after another. Returns how many got an answer.
pub fn ask(
    questions: &[SavedQuestion],
    repos: &[String],
    answers: &mut Answers,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Result<usize> {
    const USES: usize = 3;
    let mut given = 0;
    for (i, q) in questions.iter().enumerate() {
        let database = q.name == crate::tables::DATABASE;
        match database {
            true => writeln!(out, "\n{} of {}: whose tables does the SQL in {} use?", i + 1, questions.len(), q.repository)?,
            false => writeln!(out, "\n{} of {}: where does `{}` in {} go?", i + 1, questions.len(), q.name, q.repository)?,
        }
        for used in q.uses.iter().take(USES) {
            writeln!(out, "     {}  {}:{}", used.call, used.file, used.line)?;
        }
        if q.uses.len() > USES {
            writeln!(out, "     and {} more", q.uses.len() - USES)?;
        }
        for (i, choice) in q.choices.iter().enumerate() {
            writeln!(out, "  {}  {choice}", i + 1)?;
        }
        writeln!(out, "  o  {}", if database { "a database that none of these repositories defines" } else { "an outside service" })?;
        loop {
            write!(out, "Number, o, another repository{}, or Enter to skip: ", if database { "" } else { "[/path]" })?;
            out.flush()?;
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                writeln!(out)?;
                return Ok(given);
            }
            let line = line.trim();
            if line.is_empty() {
                break;
            }
            let chosen = line.parse::<usize>().ok().and_then(|n| q.choices.get(n.checked_sub(1)?));
            let answer = match line {
                "o" => Answer::Outside,
                _ => Answer::read(chosen.map_or(line, |c| c))?,
            };
            if let Answer::Goes { repo, .. } = &answer
                && !repos.contains(repo)
            {
                writeln!(out, "There is no repository named {repo}.")?;
                continue;
            }
            answers.set(&q.repository, &q.name, answer);
            given += 1;
            break;
        }
    }
    Ok(given)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(name: &str, choices: &[&str]) -> SavedQuestion {
        let choices = choices.iter().map(|c| c.to_string()).collect();
        SavedQuestion { repository: "cargo".into(), name: name.into(), uses: Vec::new(), choices }
    }

    #[test]
    fn answers_are_optional() {
        let questions = [question("a", &["berths", "cranes/lifts"]), question("b", &[]), question("c", &[]), question("d", &[])];
        let mut answers = Answers::default();
        let repos = ["berths".to_string(), "cranes".to_string()];
        let mut input = "2\n\nnowhere\no\n".as_bytes();
        assert_eq!(ask(&questions, &repos, &mut answers, &mut input, &mut Vec::new()).unwrap(), 2);
        assert_eq!(answers.get("cargo", "a"), Some(&Answer::Goes { repo: "cranes".into(), path: "lifts".into() }));
        assert_eq!(answers.get("cargo", "b"), None);
        assert_eq!(answers.get("cargo", "c"), Some(&Answer::Outside));
        assert_eq!(answers.get("cargo", "d"), None);
    }

    #[test]
    fn the_file_keeps_every_answer() {
        let text = "[cargo]\npapers_url = \"document-store/document-desk\"\nweather_url = \"outside\"\n";
        let answers = Answers::parse(text).unwrap();
        let path = std::env::temp_dir().join(format!("codemozo-answers-{}.toml", std::process::id()));
        answers.save(&path).unwrap();
        assert_eq!(Answers::load(&path).unwrap(), answers);
        std::fs::remove_file(&path).unwrap();
        assert!(Answers::parse("papers_url = \"x\"").is_err());
        assert_eq!(answers.not_read(&["cargo".into()]), ["document-store"]);
    }
}
