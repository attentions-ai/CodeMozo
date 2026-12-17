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

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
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
        let start = "# Where addresses go that are not in the code. CodeZen reads it when you run `codezen index`.\n\n";
        std::fs::write(path, format!("{start}{}", toml::to_string(&table)?))
            .with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn get(&self, repo: &str, name: &str) -> Option<&Answer> {
        self.0.get(repo)?.get(name)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_keeps_every_answer() {
        let text = "[cargo]\npapers_url = \"document-store/document-desk\"\nweather_url = \"outside\"\n";
        let answers = Answers::parse(text).unwrap();
        let path = std::env::temp_dir().join(format!("codezen-answers-{}.toml", std::process::id()));
        answers.save(&path).unwrap();
        assert_eq!(Answers::load(&path).unwrap(), answers);
        std::fs::remove_file(&path).unwrap();
        assert!(Answers::parse("papers_url = \"x\"").is_err());
        assert_eq!(answers.not_read(&["cargo".into()]), ["document-store"]);
    }
}
