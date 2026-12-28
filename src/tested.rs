//! Names the command that runs a test, from the files of the test's own repository: a script of
//! `package.json`, a task of a Makefile, or a step of a workflow. CodeMozo reads these files as
//! text and never runs a test.
//!
//! A command is of a test when its program is a tool that runs tests in the language of the
//! test's file, the test is in the folder that the command runs in, and the paths that the
//! command names, if any, hold the test.

use crate::breaks::{Test, TestCommand};
use crate::format::{self, Format};
use crate::secrets;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The most commands that one test gets
const MOST: usize = 3;

const SCRIPT: [&str; 9] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "vue"];
const JVM: [&str; 4] = ["java", "kt", "scala", "groovy"];

/// Tools that run tests, with the endings of the files that each runs
const TOOLS: [(&str, &[&str]); 12] = [
    ("pytest", &["py"]),
    ("py.test", &["py"]),
    ("jest", &SCRIPT),
    ("vitest", &SCRIPT),
    ("mocha", &SCRIPT),
    ("ava", &SCRIPT),
    ("jasmine", &SCRIPT),
    ("karma", &SCRIPT),
    ("rspec", &["rb"]),
    ("phpunit", &["php"]),
    ("mvn", &JVM),
    ("gradle", &JVM),
];

/// Tools that run tests when this word follows them
const WITH_WORD: [(&str, &str, &[&str]); 13] = [
    ("go", "test", &["go"]),
    ("cargo", "test", &["rs"]),
    ("cargo", "nextest", &["rs"]),
    ("dotnet", "test", &["cs", "fs"]),
    ("swift", "test", &["swift"]),
    ("mix", "test", &["ex", "exs"]),
    ("flutter", "test", &["dart"]),
    ("dart", "test", &["dart"]),
    ("rake", "test", &["rb"]),
    ("rake", "spec", &["rb"]),
    ("playwright", "test", &SCRIPT),
    ("cypress", "run", &SCRIPT),
    ("node", "--test", &SCRIPT),
];

/// Words of a tool that are no path
const NO_PATH: [&str; 10] = ["run", "test", "watch", "ci", "exec", "clean", "check", "verify", "install", "spec"];

fn program(word: &str) -> &str {
    let name = word.rsplit('/').next().unwrap_or(word);
    name.strip_suffix("w").filter(|n| matches!(*n, "mvn" | "gradle")).unwrap_or(name)
}

fn ending(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path).rsplit_once('.').map_or("", |(_, end)| end)
}

/// Where the tool that runs tests is among the words, and the endings of the files that it runs.
/// The first words may say how to start it, as `uv run` or `npx`.
fn tool(words: &[String]) -> Option<(usize, &'static [&'static str])> {
    for (i, word) in words.iter().enumerate().take(5) {
        let name = program(word);
        let next = words.get(i + 1).map(String::as_str).unwrap_or_default();
        if name.starts_with("python") && next == "-m" && matches!(words.get(i + 2).map(String::as_str), Some("pytest" | "unittest")) {
            return Some((i + 2, &["py"]));
        }
        // A script of the package runs the tests of the package.
        if matches!(name, "npm" | "pnpm" | "yarn" | "bun") {
            let script = if matches!(next, "run" | "run-script") { words.get(i + 2).map(String::as_str).unwrap_or_default() } else { next };
            if script == "test" || script.starts_with("test:") {
                return Some((words.len(), &SCRIPT));
            }
        }
        if let Some((_, _, endings)) = WITH_WORD.iter().find(|(tool, with, _)| name == *tool && next == *with) {
            return Some((i + 1, endings));
        }
        if let Some((tool, endings)) = TOOLS.iter().find(|(tool, _)| name == *tool) {
            // Maven and Gradle run tests only in the tasks that say so.
            let runs = !matches!(*tool, "mvn" | "gradle") || words[i + 1..].iter().any(|w| matches!(&**w, "test" | "verify" | "check"));
            return runs.then_some((i, endings));
        }
    }
    None
}

/// Whether a command runs a test: `folder` is the folder of the repository that the command runs
/// in, `words` one program of the command, and `test` the path of the test's file.
pub fn runs_test(folder: &str, words: &[String], test: &str) -> bool {
    let Some(inside) = (if folder.is_empty() { Some(test) } else { test.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/')) }) else {
        return false;
    };
    let Some((at, endings)) = tool(words) else { return false };
    if !endings.contains(&ending(test)) {
        return false;
    }
    // The paths that the command names. With none, it runs the tests of its folder.
    let (mut named, mut others, mut after_option) = (false, false, false);
    for word in words.iter().skip(at + 1) {
        let option = word.starts_with('-');
        let plain = word.trim_start_matches("./").trim_end_matches('/');
        let is_path = plain.contains('/') || !ending(plain).is_empty();
        let unclear = plain.is_empty() || plain == "." || word.contains(['*', '$', '=', '{']) || word.contains("...");
        if !option && !unclear {
            if inside == plain || inside.starts_with(&format!("{plain}/")) {
                named = true;
            } else if is_path || !after_option && !NO_PATH.contains(&plain) && !plain.chars().all(|c| c.is_ascii_digit()) {
                others = true;
            }
        }
        after_option = option && !word.contains('=');
    }
    named || !others
}

/// What to type for a command of a file
fn typed(format: Format, folder: &str, name: &str, words: &[String]) -> Option<String> {
    Some(match format {
        Format::Package => {
            let script = name.strip_prefix("scripts.")?;
            if script == "test" { "npm test".into() } else { format!("npm run {script}") }
        }
        Format::Makefile if folder.is_empty() => format!("make {name}"),
        Format::Makefile => format!("make -C {folder} {name}"),
        // A step of a workflow has no name to call it by: its words are the command.
        _ => words.join(" "),
    })
}

/// Gives each test the commands that the files of its repository write for it. A repository
/// whose folder the map does not know, or that has no such file, gets none.
pub fn commands(db: &Connection, tests: &mut [Test]) {
    let mut by_repo: BTreeMap<String, Vec<(Format, String, format::Command)>> = BTreeMap::new();
    for test in tests.iter_mut() {
        let found = by_repo.entry(test.repository.clone()).or_insert_with(|| read(db, &test.repository).unwrap_or_default());
        for (format, path, command) in found.iter() {
            let folder = match (&command.dir, format) {
                (Some(dir), Format::Workflow) => dir.trim_start_matches("./").trim_end_matches('/'),
                _ => format::folder(path),
            };
            for words in command.programs.iter().filter(|words| runs_test(folder, words, &test.file)) {
                let Some(run) = typed(*format, folder, &command.name, words) else { continue };
                if test.commands.len() < MOST && !test.commands.iter().any(|c| c.run == run) {
                    test.commands.push(TestCommand { run, file: path.clone(), line: command.line, words: words.join(" ") });
                }
            }
        }
    }
}

/// Every command of a repository that a script, a Makefile or a workflow gives: first the ones
/// that people type, then the steps of workflows
fn read(db: &Connection, repository: &str) -> Option<Vec<(Format, String, format::Command)>> {
    let root: String = db
        .query_row("SELECT o.path FROM root o JOIN repository r ON r.id = o.repository WHERE r.name = ?1", [repository], |r| r.get(0))
        .ok()?;
    let hide = crate::store::hides_passwords(db);
    let mut paths = db.prepare("SELECT s.path FROM source s JOIN repository r ON r.id = s.repository WHERE r.name = ?1 ORDER BY s.path").ok()?;
    let paths: Vec<String> = paths.query_map([repository], |r| r.get(0)).ok()?.filter_map(Result::ok).collect();
    let mut out = Vec::new();
    for path in paths {
        let Some(format) = Format::of(&path).filter(|f| matches!(f, Format::Package | Format::Makefile)).or_else(|| {
            // A workflow is one of the formats that look at any YAML file, and only runs from this folder.
            path.starts_with(".github/workflows/").then_some(Format::Workflow)
        }) else {
            continue;
        };
        let file = PathBuf::from(&root).join(&path);
        if file.metadata().map_or(true, |m| m.len() > format.spec().largest) {
            continue;
        }
        let Ok(mut text) = std::fs::read_to_string(&file) else { continue };
        if hide {
            text = secrets::hide(&text, true);
        }
        out.extend((format.spec().read)(&text).commands.into_iter().map(|c| (format, path.clone(), c)));
    }
    out.sort_by_key(|(format, ..)| *format == Format::Workflow);
    Some(out)
}
