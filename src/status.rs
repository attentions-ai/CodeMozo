//! What a person or an assistant needs to know to trust the map: how new it is, what was read,
//! how sure the links are, and what stayed open.

use crate::ask::Answers;
use crate::fresh::{self, Fresh};
use crate::store;
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

/// The most reasons of unresolved uses that are listed
const MOST_REASONS: usize = 5;

#[derive(Debug, Serialize)]
pub struct Status {
    pub map: String,
    /// The version of CodeMozo that made the map
    pub made_by: String,
    /// How long ago the map was made, as `3 hours`
    pub age: String,
    pub fresh: Fresh,
    pub repositories: Vec<String>,
    pub files: usize,
    /// Files with syntax that could not be read in full
    pub unreadable: usize,
    /// How many files were read as each language and each format, the most first
    pub kinds: Vec<Count>,
    pub symbols: usize,
    pub links: Links,
    pub unresolved: Unresolved,
    /// Questions that no answer was given to: addresses, and databases
    pub questions: Questions,
    /// The user asked that answers hide what looks like a password
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hides_passwords: bool,
}

#[derive(Debug, Serialize)]
pub struct Count {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub struct Links {
    pub all: usize,
    pub certain: usize,
    pub likely: usize,
    /// Links from one repository to another
    pub between: usize,
    pub kinds: Vec<Count>,
}

#[derive(Debug, Serialize)]
pub struct Unresolved {
    pub all: usize,
    /// The reasons that most uses have, the most first
    pub reasons: Vec<Count>,
}

#[derive(Debug, Serialize)]
pub struct Questions {
    pub addresses: usize,
    pub databases: usize,
}

fn counts(db: &Connection, sql: &str) -> Result<Vec<Count>> {
    let mut query = db.prepare(sql)?;
    let rows = query.query_map([], |r| Ok(Count { name: r.get(0)?, count: r.get::<_, i64>(1)? as usize }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn status(map: &Path, answers: &Path) -> Result<Status> {
    let db = store::open(map)?;
    let c = store::counts(&db)?;
    let one = |sql: &str| -> Result<usize> { Ok(db.query_row(sql, [], |r| r.get::<_, i64>(0))? as usize) };
    let answers = Answers::load(answers)?;
    let mut questions = store::questions(&db)?;
    questions.retain(|q| answers.get(&q.repository, &q.name).is_none());
    let databases = questions.iter().filter(|q| q.name == crate::tables::DATABASE).count();
    let made_by = db.query_row("SELECT value FROM made WHERE name = 'by'", [], |r| r.get(0)).unwrap_or_default();
    Ok(Status {
        map: map.display().to_string(),
        made_by,
        age: store::age(map),
        fresh: fresh::check(&db),
        repositories: store::repositories(&db)?,
        files: c.files,
        unreadable: c.unreadable,
        kinds: counts(&db, "SELECT kind, count(*) FROM file GROUP BY kind ORDER BY count(*) DESC, kind")?,
        symbols: c.symbols,
        links: Links {
            all: c.links,
            certain: one("SELECT count(*) FROM link WHERE sureness = 'certain'")?,
            likely: one("SELECT count(*) FROM link WHERE sureness = 'likely'")?,
            between: c.between,
            kinds: counts(&db, "SELECT kind, count(*) FROM link GROUP BY kind ORDER BY count(*) DESC, kind")?,
        },
        unresolved: Unresolved {
            all: c.unresolved,
            reasons: counts(&db, &format!("SELECT reason, count(*) FROM unresolved GROUP BY reason ORDER BY count(*) DESC, reason LIMIT {MOST_REASONS}"))?,
        },
        questions: Questions { addresses: questions.len() - databases, databases },
        hides_passwords: store::hides_passwords(&db),
    })
}

impl Status {
    /// The status as a few lines of text. `index` is how to make the map again, as "Run `codemozo
    /// index` again", and `ask` is what to do about open questions.
    pub fn text(&self, index: &str, ask: &str) -> String {
        let list = |counts: &[Count]| counts.iter().map(|c| format!("{} {}", c.name, c.count)).collect::<Vec<_>>().join(", ");
        let by = if self.made_by.is_empty() { String::new() } else { format!(" by codemozo {}", self.made_by) };
        let mut out = format!("Map: {}\nMade {} ago{by}\n", self.map, self.age);
        match self.fresh.warning(index) {
            Some(warning) => {
                out.push_str(&format!("{warning}\n"));
                if !self.fresh.files.is_empty() {
                    out.push_str(&format!("  as {}\n", self.fresh.files.join(", ")));
                }
            }
            None if self.fresh.known => out.push_str("The code did not change since then\n"),
            None => out.push_str("The map does not say where its code is, so whether the code changed is not known\n"),
        }
        let repos = if self.repositories.len() > 12 {
            format!("{}, and {} more", self.repositories[..10].join(", "), self.repositories.len() - 10)
        } else {
            self.repositories.join(", ")
        };
        out.push_str(&format!("{} repositories: {repos}\n", self.repositories.len()));
        out.push_str(&format!("{} files: {}\n", self.files, list(&self.kinds)));
        if self.unreadable > 0 {
            out.push_str(&format!("{} files have syntax that could not be read in full\n", self.unreadable));
        }
        let l = &self.links;
        out.push_str(&format!(
            "{} symbols, {} links: {} certain, {} likely, {} between repositories\n  {}\n",
            self.symbols,
            l.all,
            l.certain,
            l.likely,
            l.between,
            list(&l.kinds)
        ));
        out.push_str(&format!("{} unresolved uses\n", self.unresolved.all));
        let listed: usize = self.unresolved.reasons.iter().map(|r| r.count).sum();
        for r in &self.unresolved.reasons {
            out.push_str(&format!("  {}  {}\n", r.count, r.name));
        }
        if self.unresolved.all > listed {
            out.push_str(&format!("  {}  other reasons\n", self.unresolved.all - listed));
        }
        match not_in_code(self.questions.addresses, self.questions.databases) {
            Some(said) => out.push_str(&format!("{said}. {ask}\n")),
            None => out.push_str("No question waits for an answer\n"),
        }
        if self.hides_passwords {
            out.push_str("Answers hide what looks like a password or a key\n");
        }
        out
    }
}

/// What the code does not say and waits for an answer: addresses of web calls, and the database
/// of a repository's SQL. Nothing when there is none.
pub fn not_in_code(addresses: usize, databases: usize) -> Option<String> {
    let many = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    match (addresses, databases) {
        (0, 0) => None,
        (a, 0) => Some(format!("{} not in the code", many(a, "address is", "addresses are"))),
        (0, d) => Some(format!("For {}, which database is used is not in the code", many(d, "repository", "repositories"))),
        (a, d) => Some(format!(
            "{} and the database of {} are not in the code",
            many(a, "address", "addresses"),
            many(d, "repository", "repositories")
        )),
    }
}
