//! Says, after an edit, which uses of what the change breaks the change did not edit.
//!
//! An assistant that changes a function often changes the callers it sees and leaves the ones in
//! another file or another repository. This answer lists only those, as file and line, so that it
//! stays short: an assistant reads every answer again on each turn after it.
//!
//! The change comes as patches, one after the other for each repository, as `git diff HEAD`
//! prints them. The map must be of the code before the change, so the map is not made again
//! between the edit and the check.

use crate::breaks::{self, Place};
use crate::change::{self, How};
use crate::fresh;
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// How many files are listed, each with its lines on one row, before the rest is counted
pub const MOST: usize = 12;

/// What changed, as the map names it
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Thing {
    pub repository: String,
    pub file: String,
    pub line: u32,
    pub name: String,
    pub kind: String,
}

/// One use that breaks and that the change did not edit
#[derive(Debug, Clone, Serialize)]
pub struct Left {
    pub target: Thing,
    pub how: How,
    pub at: Place,
    /// certain or likely
    pub sureness: &'static str,
    /// The change edits other lines of the file of this use
    pub in_change: bool,
    /// The use is proven, and whether the change breaks it is not: why, in a few words. A caller
    /// that gets what a function gives back breaks only when it reads the part that changed.
    pub why: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub version: u32,
    /// The repositories that the change is in
    pub repositories: Vec<String>,
    /// How many things changed so that their uses break
    pub breaking: usize,
    /// How many of their uses are on lines that the change edits
    pub edited: usize,
    /// How many uses that may break are in a function that the change edits on other lines
    pub looked_at: usize,
    /// Their uses that the change did not edit: code first, then tests
    pub left: Vec<Left>,
    /// Uses in a file that changed after the map was made, in a repository that gave no patch.
    /// The change may have edited them: without the patch of that repository nothing says so.
    pub unseen: Vec<Left>,
    /// Places in tests that use what changed and may break, as `left` has them for code
    pub tests_may: usize,
    /// Uses that may be of what changed, which the map could not tie to it
    pub not_proven: usize,
    /// How many things changed only inside, so that no use breaks
    pub inside: usize,
    /// What could not be checked
    pub notes: Vec<String>,
    /// Whether the code changed since the map was made. After an edit it did.
    pub map: fresh::Fresh,
}

/// The kinds of change that break a use
fn breaks_uses(how: How) -> bool {
    matches!(how, How::Removed | How::Renamed | How::Parameters | How::Returns | How::FirstLine)
}

/// What the change left undone. `patch` is the text of the patches, and `here` the working folder.
pub fn check(db: &Connection, patch: &str, here: &Path) -> Result<Check> {
    let reviews = change::reviews(db, patch, here)?;
    let graph = breaks::Graph::load(db)?;
    // The lines of the function that a place is in, when the map has one function of that name there
    let function = |at: &Place| match graph.find(&format!("{}/{}::{}", at.repository, at.file, at.name))[..] {
        [one] if !at.name.is_empty() => Some(graph.target(one)).map(|t| (t.line, t.end_line)),
        _ => None,
    };
    let by_name: BTreeMap<&str, &change::Review> = reviews.iter().map(|r| (&*r.repository, r)).collect();
    // The files that are not as the map has them. After an edit these are the files of the change,
    // also in a repository whose patch was not given.
    let (map, changed) = fresh::changes(db).unwrap_or_default();
    let changed: BTreeSet<(&str, &str)> = changed.iter().filter(|c| c.how != fresh::How::New).map(|c| (&*c.repository, &*c.path)).collect();
    let mut check = Check {
        version: breaks::VERSION,
        repositories: reviews.iter().map(|r| r.repository.clone()).collect(),
        breaking: 0,
        edited: 0,
        looked_at: 0,
        left: Vec::new(),
        unseen: Vec::new(),
        tests_may: 0,
        not_proven: 0,
        inside: 0,
        notes: reviews.iter().flat_map(|r| r.notes.iter().cloned()).collect(),
        map,
    };
    for change in reviews.iter().flat_map(|r| &r.changes) {
        if !breaks_uses(change.how) {
            check.inside += 1;
            continue;
        }
        check.breaking += 1;
        check.not_proven += change.breaks.not_proven.iter().filter(|n| !n.linked).count();
        let t = &change.breaks.target;
        let target = Thing { repository: t.repository.clone(), file: t.file.clone(), line: t.line, name: t.name.clone(), kind: t.kind.clone() };
        let mut seen = BTreeSet::new();
        // The uses that break, then the uses that are proven and may break
        let breaks = change.breaks.direct.iter().map(|d| (&d.hop.at, d.hop.sureness, None));
        let may = change.breaks.not_proven.iter().filter(|n| n.linked).map(|n| (&n.at, "certain", n.reason.split(':').next().map(str::to_string)));
        for (at, sureness, why) in breaks.chain(may) {
            if !seen.insert((&at.repository, &at.file, at.line)) {
                continue;
            }
            let review = by_name.get(&*at.repository);
            if review.is_some_and(|r| r.edited.get(&at.file).is_some_and(|lines| lines.contains(&at.line))) {
                check.edited += 1;
                continue;
            }
            // Many tests call what changed. The ones that only may break are counted.
            if why.is_some() && at.is_test {
                check.tests_may += 1;
                continue;
            }
            let in_change = review.is_some_and(|r| r.paths.contains(&at.file));
            if review.is_none() && changed.contains(&(&*at.repository, &*at.file)) {
                check.unseen.push(Left { target: target.clone(), how: change.how, at: at.clone(), sureness, in_change, why });
                continue;
            }
            // A use that only may break is looked at when the change edits its function.
            let lines = review.filter(|_| why.is_some() && in_change).and_then(|r| r.edited.get(&at.file));
            if lines.is_some_and(|lines| function(at).is_some_and(|(from, to)| lines.range(from..=to).next().is_some())) {
                check.looked_at += 1;
                continue;
            }
            check.left.push(Left { target: target.clone(), how: change.how, at: at.clone(), sureness, in_change, why });
        }
    }
    // Code before tests, what breaks before what may break, other files before the files of the change
    let key = |l: &Left| (l.at.is_test, l.target.clone(), l.why.is_some(), l.in_change, l.at.repository.clone(), l.at.file.clone(), l.at.line);
    check.left.sort_by_key(key);
    check.unseen.sort_by_key(key);
    Ok(check)
}

fn many(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// A kind of change in a few words
fn title(how: How) -> &'static str {
    match how {
        How::Removed => "REMOVED",
        How::Renamed => "NEW NAME",
        How::Parameters => "PARAMETERS CHANGED",
        How::Returns => "GIVES BACK ANOTHER TYPE",
        _ => "FIRST LINE CHANGED",
    }
}

/// The places of one file on one row: `file:12  who`, or `file:12, 40, 41` for several
fn row(places: &[&Left], more: &str) -> String {
    let at = &places[0].at;
    let lines: Vec<String> = places.iter().map(|l| l.at.line.to_string()).collect();
    let who = if places.len() == 1 { format!("  {}", breaks::who(at)) } else { String::new() };
    let likely = if places.iter().any(|l| l.sureness == "likely") { "  (likely)" } else { "" };
    format!("    {}/{}:{}{who}{more}{likely}\n", at.repository, at.file, lines.join(", "))
}

impl Check {
    /// The answer for people and assistants. `all` lists every place.
    pub fn text(&self, all: bool) -> String {
        let mut out = format!("CodeMozo check of the change in {}: ", self.repositories.join(", "));
        let sure = self.left.iter().filter(|l| l.why.is_none()).count();
        let maybe = self.left.len() - sure;
        if self.breaking == 0 {
            out.push_str("nothing changed in a way that breaks a use.");
            if self.inside > 0 {
                out.push_str(&format!(" {} changed only inside.", many(self.inside, "thing")));
            }
            out.push('\n');
        } else {
            let their = if self.breaking == 1 { "its" } else { "their" };
            out.push_str(&format!("{} changed so that {their} uses break. ", many(self.breaking, "thing")));
            let may = match maybe {
                0 => String::new(),
                1 => "1 more may break. ".to_string(),
                n => format!("{n} more may break. "),
            };
            let unseen = match self.unseen.len() {
                0 => String::new(),
                n => format!("{} could not be checked.", many(n, "use")),
            };
            out.push_str(&match (sure, maybe, self.edited) {
                (0, 0, 0) if !unseen.is_empty() => String::new(),
                (0, 0, 0) => "No use of it that was read breaks.".to_string(),
                (0, 0, 1) => "The use is on a line that the change edits. Nothing is left.".to_string(),
                (0, 0, 2) => "Both uses are on lines that the change edits. Nothing is left.".to_string(),
                (0, 0, n) => format!("All {n} uses are on lines that the change edits. Nothing is left."),
                (0, 1, _) => "1 use that the change did not edit may break.".to_string(),
                (0, n, _) => format!("{n} uses that the change did not edit may break."),
                (1, _, _) => format!("1 use is not changed. {may}").trim_end().to_string(),
                (n, _, _) => format!("{n} uses are not changed. {may}").trim_end().to_string(),
            });
            if !unseen.is_empty() {
                out = format!("{} {unseen}", out.trim_end());
            }
            out.push('\n');
        }
        // One row for each file. The rows are counted, not the places.
        let mut rows: Vec<Vec<&Left>> = Vec::new();
        for left in &self.left {
            match rows.last_mut() {
                Some(row) if { let f = row[0]; f.target == left.target && f.at.is_test == left.at.is_test && f.in_change == left.in_change && f.why == left.why && f.at.repository == left.at.repository && f.at.file == left.at.file } => row.push(left),
                _ => rows.push(vec![left]),
            }
        }
        let most = if all || rows.len() == MOST + 1 { usize::MAX } else { MOST };
        let (mut target, mut group) = (None, None);
        let mut in_tests = false;
        for places in rows.iter().take(most) {
            let left = places[0];
            // The tests come last, in a part of their own, each with what it uses.
            if left.at.is_test {
                if !std::mem::replace(&mut in_tests, true) {
                    out.push_str("\nIN TESTS\n");
                }
                let name = if left.target.name.is_empty() { &left.target.file } else { &left.target.name };
                out.push_str(&row(places, &format!("  uses {name}")));
                continue;
            }
            if target != Some(&left.target) {
                let t = &left.target;
                let named = if t.name.is_empty() { format!("file {}/{}", t.repository, t.file) } else { format!("{} {}  {}/{}:{}", t.kind, t.name, t.repository, t.file, t.line) };
                out.push_str(&format!("\n{named}  {}\n", title(left.how)));
                (target, group) = (Some(&left.target), None);
            }
            if group != Some((left.in_change, &left.why)) {
                let may = left.why.as_ref().map(|why| format!("may break ({why}), ")).unwrap_or_default();
                out.push_str(&format!("  {may}{}\n", if left.in_change { "in files of the change, on lines that it leaves" } else { "in files that the change does not touch" }));
                group = Some((left.in_change, &left.why));
            }
            out.push_str(&row(places, ""));
        }
        if rows.len() > most {
            let places: usize = rows[most..].iter().map(Vec::len).sum();
            out.push_str(&format!("\nand {} in {} more. `all` shows them.\n", many(places, "place"), many(rows.len() - most, "file")));
        }
        if !self.left.is_empty() && self.edited > 0 {
            let are = if self.edited == 1 { "use is on a line" } else { "uses are on lines" };
            out.push_str(&format!("\n{} other {are} that the change edits.\n", self.edited));
        }
        if self.looked_at > 0 {
            let are = if self.looked_at == 1 { "use that may break is in a function" } else { "uses that may break are in functions" };
            out.push_str(&format!("\n{} {are} that the change edits.\n", self.looked_at));
        }
        if self.tests_may > 0 {
            out.push_str(&format!("\nTESTS that may break: {}. `codemozo tests` lists them.\n", many(self.tests_may, "place")));
        }
        if self.not_proven > 0 {
            out.push_str(&format!("\nNOT PROVEN: {} of a name that may mean what changed. `breaks` lists them.\n", many(self.not_proven, "use")));
        }
        if !self.unseen.is_empty() {
            let repositories: BTreeSet<&str> = self.unseen.iter().map(|l| &*l.at.repository).collect();
            let repositories = repositories.into_iter().collect::<Vec<_>>().join(", ");
            let are = if self.unseen.len() == 1 { "use is in a file" } else { "uses are in files" };
            out.push_str(&format!("\nNOT SEEN: {} {are} that changed after the map was made, and {repositories} gave no patch. It may be done.\n", self.unseen.len()));
            let mut rows: Vec<Vec<&Left>> = Vec::new();
            for left in &self.unseen {
                match rows.last_mut() {
                    Some(row) if row[0].at.repository == left.at.repository && row[0].at.file == left.at.file => row.push(left),
                    _ => rows.push(vec![left]),
                }
            }
            rows.iter().take(if all { usize::MAX } else { MOST }).for_each(|places| out.push_str(&row(places, "")));
            out.push_str(&format!("  Give the patch of {repositories} too, after this one.\n"));
        }
        if !self.notes.is_empty() {
            out.push_str("\nNOT CHECKED\n");
            self.notes.iter().take(MOST).for_each(|note| out.push_str(&format!("  {note}\n")));
        }
        out
    }
}
