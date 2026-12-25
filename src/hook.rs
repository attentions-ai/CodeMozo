//! Tells an AI assistant what the map knows, from its hooks. One call reads one event as JSON and
//! gives what to add to what the assistant knows, or nothing.
//!
//! - **SessionStart, SubagentStart:** where the map is, and when to ask what breaks.
//! - **PreToolUse** of Edit, MultiEdit or Write (Claude Code) or `apply_patch` (Codex) on a file of
//!   code in a language that CodeMozo reads: what other code uses the functions and classes that the
//!   edit changes.
//!
//! It never stops the assistant, and when anything goes wrong it says nothing.

use crate::breaks::{Breaks, Graph};
use crate::fresh;
use crate::store;
use crate::world::Lang;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// The most symbols that one edit reports. Ask `breaks` for the rest.
const MOST: usize = 5;

/// The answer to one hook event, as the JSON that the hook prints. `map` is the one to use, if any.
pub fn hook(event: &str, map: Option<&Path>) -> Option<String> {
    let event: Value = serde_json::from_str(event).ok()?;
    let name = event.get("hook_event_name")?.as_str()?;
    let here = event.get("cwd").and_then(Value::as_str).map(PathBuf::from).or_else(|| std::env::current_dir().ok())?;
    let near = |folder: &Path| map.map(Path::to_path_buf).or_else(|| store::nearest(folder));
    let context = match name {
        "SessionStart" => start(near(&here), &here, true),
        "SubagentStart" => start(near(&here), &here, false),
        "PreToolUse" => before_edit(&event, &here, near),
        _ => None,
    }?;
    let out = json!({ "hookSpecificOutput": { "hookEventName": name, "additionalContext": context } });
    Some(out.to_string())
}

/// How a hook says to make the map again
const AGAIN: &str = "Run the codemozo `index` tool again";

fn start(map: Option<PathBuf>, here: &Path, session: bool) -> Option<String> {
    let Some(map) = map else {
        // Only a session in code that CodeMozo reads hears about a map it does not have.
        return (session && has_code(here)).then(|| {
            format!(
                "CodeMozo: there is no map in {} or a folder above it. To learn what breaks in every repository \
                 when the code changes, make one with the codemozo `index` tool. Give it a repository, or a \
                 folder of repositories.",
                here.display()
            )
        });
    };
    let db = match store::open(&map) {
        Ok(db) => db,
        Err(e) => return Some(format!("CodeMozo: {e:#}")),
    };
    let c = store::counts(&db).ok()?;
    let older = fresh::check(&db).warning(AGAIN).map(|w| format!(" {w}")).unwrap_or_default();
    Some(format!(
        "CodeMozo map: {} ({} repositories, {} files, {} links, {} of them between repositories), made {} ago. \
         Before you change a function, class, method or file that other code may use, call the codemozo \
         `context` tool first: one answer with the definition, what breaks, the tests and what is not proven. \
         Ask the `breaks` tool for every use of one thing. Name it as `Class.method`, `path/file::name`, `path/file:line` or \
         `path/file`. \
         DIRECT uses can break when the name or the parameters change, INDIRECT places may behave differently, \
         and NOT PROVEN uses must be checked by hand. After your edits, before you say that you are done, \
         run `git diff HEAD | codemozo check` once (for several repositories, the diff of each one after the \
         other): it lists the uses that your change left as they were. Run `index` again only after that \
         check.{older}",
        map.display(),
        c.repositories,
        c.files,
        c.links,
        c.between,
        store::age(&map)
    ))
}

fn before_edit(event: &Value, here: &Path, near: impl Fn(&Path) -> Option<PathBuf>) -> Option<String> {
    let mut said = Vec::new();
    let mut age = None;
    let mut older = None;
    for change in changes(event, here)? {
        let Some((map, lines)) = uses(&change, here, &near) else { continue };
        if age.is_none() {
            age = Some(store::age(&map));
            // When the code changed since the map was made, the lines of the map may have moved.
            older = store::open(&map).ok().and_then(|db| fresh::check(&db).warning(AGAIN));
        }
        said.extend(lines);
    }
    if said.is_empty() {
        return None;
    }
    let mut out = format!("CodeMozo: this edit changes code that other code uses. The map was made {} ago.\n", age?);
    let more = said.len().saturating_sub(MOST);
    for line in said.into_iter().take(MOST) {
        out.push_str(&format!("- {line}\n"));
    }
    if more > 0 {
        out.push_str(&format!("- and {more} more\n"));
    }
    out.push_str(
        "If the edit changes a name or the parameters, ask the codemozo `context` tool about it, or `breaks` with \
         `proof`, and change those places too.",
    );
    if let Some(older) = older {
        out.push_str(&format!(" {older}"));
    }
    Some(out)
}

/// One file of code that an edit changes: the lines of the old text, or the whole file
struct Change {
    file: PathBuf,
    whole: bool,
    lines: Vec<(u32, u32)>,
}

/// The files of code that an edit changes, in the languages that CodeMozo reads. Claude Code edits
/// with Edit, MultiEdit and Write, and Codex with a patch, through `apply_patch`. A new file is
/// left out: nothing can use it yet.
fn changes(event: &Value, here: &Path) -> Option<Vec<Change>> {
    let input = event.get("tool_input")?;
    let code = |path: &str| Some(here.join(path)).filter(|f| Lang::of(&f.to_string_lossy()).is_some());
    let whole = match event.get("tool_name")?.as_str()? {
        "Edit" | "MultiEdit" => false,
        "Write" => true,
        "apply_patch" => {
            let text = ["command", "input", "patch"].iter().find_map(|key| match input.get(key)? {
                Value::String(text) => Some(text.as_str()),
                Value::Array(parts) => parts.iter().filter_map(Value::as_str).find(|p| p.contains("*** Begin Patch")),
                _ => None,
            })?;
            let changes = patch(text)
                .into_iter()
                .filter_map(|(path, hunks)| {
                    let file = code(&path)?;
                    let source = std::fs::read_to_string(&file).ok()?;
                    let lines = hunks.iter().flatten().flat_map(|old| spans(&source, old, false)).collect();
                    Some(Change { file, whole: hunks.is_none(), lines })
                })
                .collect();
            return Some(changes);
        }
        _ => return None,
    };
    let file = code(input.get("file_path")?.as_str()?)?;
    let source = std::fs::read_to_string(&file).ok()?;
    let edits: Vec<&Value> = match input.get("edits").and_then(Value::as_array) {
        Some(edits) => edits.iter().collect(),
        None => vec![input],
    };
    let lines = edits
        .iter()
        .flat_map(|e| {
            let old = e.get("old_string").and_then(Value::as_str).unwrap_or("");
            spans(&source, old, e.get("replace_all").and_then(Value::as_bool).unwrap_or(false))
        })
        .collect();
    Some(vec![Change { file, whole, lines }])
}

/// What other code uses in one changed file, one line for each symbol, with the map that says so
fn uses(change: &Change, here: &Path, near: &impl Fn(&Path) -> Option<PathBuf>) -> Option<(PathBuf, Vec<String>)> {
    if !change.whole && change.lines.is_empty() {
        return None;
    }
    let map = near(change.file.parent()?).or_else(|| near(here))?;
    let db = store::open(&map).ok()?;
    // The map writes every path with `/`. An assistant on Windows names the file with `\\`.
    let path = crate::world::slashes(&change.file);
    if !store::has_file(&db, &path).ok()? {
        return None;
    }
    let graph = Graph::load(&db).ok()?;
    let symbols = if change.whole { graph.find(&path) } else { graph.around(&path, &change.lines) };
    let mut said = Vec::new();
    for symbol in symbols {
        let answer = graph.breaks(&db, symbol).ok()?;
        // Lines outside every function and class are imports and the like, not a change to the file.
        if !change.whole && answer.target.kind == "module" {
            continue;
        }
        if let Some(line) = summary(&answer) {
            said.push(line);
        }
    }
    Some((map, said))
}

/// The files that a patch for `apply_patch` changes, each with the old text of its hunks. A file
/// that the patch deletes has no hunks: all of it changes. Files that it adds are left out.
pub(crate) fn patch(text: &str) -> Vec<(String, Option<Vec<String>>)> {
    type Files = Vec<(String, Option<Vec<String>>)>;
    /// Keeps the hunk that was read, unless it is empty
    fn end(files: &mut Files, hunk: &mut Option<Vec<&str>>) {
        if let (Some(lines), Some((_, Some(hunks)))) = (hunk.as_mut(), files.last_mut()) {
            if lines.iter().any(|l| !l.trim().is_empty()) {
                hunks.push(lines.join("\n"));
            }
            lines.clear();
        }
    }
    let mut files: Files = Vec::new();
    // The old lines of the hunk being read, in the last file that the patch updates
    let mut hunk: Option<Vec<&str>> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("*** Update File: ") {
            end(&mut files, &mut hunk);
            files.push((path.trim().to_string(), Some(Vec::new())));
            hunk = Some(Vec::new());
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            end(&mut files, &mut hunk);
            files.push((path.trim().to_string(), None));
            hunk = None;
        } else if line.starts_with("*** Move to: ") || line.starts_with("*** End of File") {
            // The same file, under a new name or at its end
        } else if line.starts_with("*** ") {
            end(&mut files, &mut hunk);
            hunk = None;
        } else if line.starts_with("@@") {
            end(&mut files, &mut hunk);
        } else if let Some(lines) = hunk.as_mut() {
            match line.chars().next() {
                Some(' ' | '-') => lines.push(&line[1..]),
                None => lines.push(""),
                _ => {}
            }
        }
    }
    end(&mut files, &mut hunk);
    files
}

/// One line about what uses a symbol, or nothing when nothing does
fn summary(answer: &Breaks) -> Option<String> {
    let direct: Vec<_> = answer.direct.iter().map(|d| &d.hop.at).filter(|p| !p.is_test).collect();
    let indirect = answer.indirect.iter().filter(|i| !i.at.is_test).count();
    let all = answer.direct.iter().map(|d| &d.hop.at).chain(answer.indirect.iter().map(|i| &i.at));
    let tests: BTreeSet<_> = all.filter(|p| p.is_test && !p.name.is_empty()).map(|p| (&p.repository, &p.file, &p.name)).collect();
    let unproven = answer.not_proven.len();
    if direct.is_empty() && indirect == 0 && tests.is_empty() && unproven == 0 {
        return None;
    }
    let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut parts = Vec::new();
    if !direct.is_empty() {
        let repos: BTreeSet<&str> = direct.iter().map(|p| &*p.repository).collect();
        let repos: Vec<&str> = repos.into_iter().collect();
        parts.push(format!("{} in {}", many(direct.len(), "direct use"), repos.join(", ")));
    }
    if indirect > 0 {
        parts.push(many(indirect, "indirect place"));
    }
    if !tests.is_empty() {
        parts.push(many(tests.len(), "test"));
    }
    if unproven > 0 {
        parts.push(format!("{} not proven", many(unproven, "use")));
    }
    let t = &answer.target;
    let place = format!("{}/{}", t.repository, t.file);
    let (what, asked) = if t.name.is_empty() {
        ("the file".to_string(), place.clone())
    } else {
        (format!("{} {}", t.kind, t.name), format!("{place}::{}", t.name))
    };
    Some(format!("{what} at {place}:{}: {}. Ask `breaks` with `{asked}`", t.line, parts.join(", ")))
}

/// The first and last line of each place where `old` is in the source, counted from 1
pub(crate) fn spans(source: &str, old: &str, every: bool) -> Vec<(u32, u32)> {
    if old.is_empty() {
        return Vec::new();
    }
    let lines = old.trim_end_matches('\n').matches('\n').count() as u32;
    let found = source.match_indices(old).map(|(at, _)| {
        let first = source[..at].matches('\n').count() as u32 + 1;
        (first, first + lines)
    });
    if every { found.collect() } else { found.take(1).collect() }
}

/// Whether a folder has code that CodeMozo reads near the top. It looks at a few thousand files at
/// most.
fn has_code(folder: &Path) -> bool {
    let hidden = |name: &str| {
        name.starts_with('.') || ["node_modules", "venv", "target", "site-packages", "vendor", "dist", "build"].contains(&name)
    };
    WalkDir::new(folder)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !hidden(&e.file_name().to_string_lossy()))
        .take(5000)
        .filter_map(Result::ok)
        .any(|e| e.file_type().is_file() && Lang::of(&e.file_name().to_string_lossy()).is_some())
}

#[cfg(test)]
mod tests {
    use super::{patch, spans};

    #[test]
    fn an_edit_covers_the_lines_of_its_old_text() {
        let source = "a\nb\nc\nb\n";
        assert_eq!(spans(source, "b\nc\n", false), [(2, 3)]);
        assert_eq!(spans(source, "b", false), [(2, 2)]);
        assert_eq!(spans(source, "b", true), [(2, 2), (4, 4)]);
        assert!(spans(source, "", true).is_empty());
        assert!(spans(source, "x", true).is_empty());
    }

    #[test]
    fn a_patch_gives_the_old_text_of_each_hunk() {
        let text = "*** Begin Patch\n*** Update File: a.py\n@@ def f():\n     x = 1\n-    y = 2\n+    y = 3\n@@\n-z = 1\n+z = 2\n\
                    *** Add File: b.py\n+print(1)\n*** Delete File: c.py\n*** Update File: d.py\n*** Move to: e.py\n@@\n-a\n+b\n\
                    *** End of File\n*** End Patch\n";
        let hunks = |h: &[&str]| Some(h.iter().map(|h| h.to_string()).collect());
        assert_eq!(
            patch(text),
            [
                ("a.py".to_string(), hunks(&["    x = 1\n    y = 2", "z = 1"])),
                ("c.py".to_string(), None),
                ("d.py".to_string(), hunks(&["a"])),
            ]
        );
    }
}
