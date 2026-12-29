//! Dockerfiles: how an image is built. Its `ENV` lines are settings of the code that runs in it, as
//! `ENV LOG_LEVEL=info`. Only the stages of the image that runs count: a stage that only builds
//! something for a later one gives its settings to nothing that runs.
//!
//! `RUN`, `ENTRYPOINT` and `CMD` start programs. Each is kept with the image as it is at that
//! line: the folder that `WORKDIR` set, and the files of the code that `COPY` and `ADD` put there.
//! With these, a path that a command names in the image is found in the code.

use super::{Command, Config, Copied, Image, Setting, Spec};
use crate::facts::Line;
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "Dockerfile", claims, read, home: super::folder, largest: super::LARGEST };

/// `Dockerfile`, `Dockerfile.dev`, `api.Dockerfile` and the same with `Containerfile`, but not a
/// page about one, as `Dockerfile.md`
fn claims(name: &str) -> bool {
    !name.ends_with(".md") && ["Dockerfile", "Containerfile"].iter().any(|file| {
        let lower = file.to_lowercase();
        name == *file || name.starts_with(&format!("{file}.")) || name.ends_with(&format!(".{file}")) || name.ends_with(&format!(".{lower}"))
    })
}

/// One stage: its name, the stage or image it starts from, its settings, and what it runs
#[derive(Clone, Default)]
struct Stage {
    alias: Option<String>,
    from: String,
    /// The image that it starts from through all the stages before it. None when a variable without a value names it.
    base: Option<String>,
    settings: Vec<Setting>,
    /// The values of `ARG` and `ENV`, which later lines may use as `$NAME`
    values: HashMap<String, String>,
    image: Image,
    /// The programs of `ENTRYPOINT` and of `CMD`, their line, and whether they are written as a
    /// list of words, which no shell reads
    entry: Option<(Vec<Vec<String>>, Line, bool)>,
    cmd: Option<(Vec<Vec<String>>, Line, bool)>,
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_containerfile::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let text = |n: Node| n.utf8_text(source.as_bytes()).unwrap_or_default().to_string();
    let mut stages: Vec<Stage> = Vec::new();
    let mut commands = Vec::new();
    // `ARG` before the first `FROM` counts for every stage that names it again; here, for all.
    let mut first = HashMap::new();
    let root = tree.root_node();
    for line in root.named_children(&mut root.walk()) {
        let at = line.start_position().row as Line + 1;
        if line.kind() == "from_instruction" {
            let from = line.named_children(&mut line.walk()).find(|n| n.kind() == "image_spec");
            let from = from.and_then(|s| s.child_by_field_name("name")).map(text).unwrap_or_default();
            let base = Some(filled(&from, &first)).filter(|b| !b.is_empty() && !b.contains('$'));
            let from = from.to_lowercase();
            let alias = line.child_by_field_name("as").map(|a| text(a).to_lowercase());
            // A stage that starts from an earlier one has all that the earlier one has.
            let mut stage = match stages.iter().rfind(|s| s.alias.as_deref() == Some(from.as_str())) {
                Some(base) => Stage { settings: Vec::new(), ..base.clone() },
                None => Stage { base, values: first.clone(), image: Image { dir: "/".into(), ..Image::default() }, ..Stage::default() },
            };
            (stage.alias, stage.from) = (alias, from);
            stages.push(stage);
            continue;
        }
        if line.kind() == "arg_instruction" {
            let values = stages.last_mut().map_or(&mut first, |s| &mut s.values);
            for pair in line.named_children(&mut line.walk()).filter(|n| n.kind() == "arg_pair") {
                if let (Some(name), Some(default)) = (pair.child_by_field_name("name"), pair.child_by_field_name("default")) {
                    let value = filled(&unquoted(&text(default)), values);
                    values.insert(text(name), value);
                }
            }
            continue;
        }
        let Some(stage) = stages.last_mut() else { continue };
        let programs = |line: Node| -> Option<(Vec<Vec<String>>, bool)> {
            let body = line.named_children(&mut line.walk()).find(|n| matches!(n.kind(), "shell_command" | "json_string_array"))?;
            Some(match body.kind() {
                "json_string_array" => (vec![list(body, source)], true),
                _ => (super::shell::programs(&text(body)), false),
            })
        };
        match line.kind() {
            "env_instruction" => {
                for pair in line.named_children(&mut line.walk()).filter(|n| n.kind() == "env_pair") {
                    let Some(name) = pair.child_by_field_name("name") else { continue };
                    let words: Vec<String> = pair.children_by_field_name("value", &mut pair.walk()).map(|v| unquoted(&text(v))).collect();
                    let value = (!words.is_empty()).then(|| words.join(" "));
                    let line = pair.start_position().row as Line + 1;
                    if let Some(value) = &value {
                        let value = filled(value, &stage.values);
                        stage.values.insert(text(name), value);
                    }
                    stage.settings.push(Setting { name: text(name), line, value, service: None, group: None });
                }
            }
            "workdir_instruction" => {
                let Some(path) = line.named_child(0).map(|p| filled(&unquoted(&text(p)), &stage.values)) else { continue };
                stage.image.dir = inside(&stage.image.dir, &path);
            }
            "copy_instruction" | "add_instruction" => {
                let parts: Vec<Node> = line.named_children(&mut line.walk()).collect();
                // What `--from` copies comes from another image, not from the code.
                if parts.iter().any(|p| p.kind() == "param" && text(*p).starts_with("--from")) {
                    continue;
                }
                let mut paths: Vec<String> = match parts.iter().find(|p| p.kind() == "json_string_array") {
                    Some(array) => list(*array, source),
                    None => parts.iter().filter(|p| p.kind() == "path").map(|p| unquoted(&text(*p))).collect(),
                };
                paths.iter_mut().for_each(|p| *p = filled(p, &stage.values));
                let Some(to) = paths.pop().filter(|_| !paths.is_empty()) else { continue };
                if to.contains('$') || paths.iter().any(|p| p.contains("://")) {
                    continue;
                }
                let folder = to.ends_with('/') || matches!(to.as_str(), "." | "..") || paths.len() > 1;
                let mut to = inside(&stage.image.dir, &to);
                if folder && !to.ends_with('/') {
                    to.push('/');
                }
                stage.image.copies.push(Copied { from: paths, to, line: at });
            }
            "run_instruction" => {
                let Some((programs, _)) = programs(line) else { continue };
                let image = Some(Image { entry: None, ..stage.image.clone() });
                commands.push(Command { name: "RUN".into(), line: at, programs, image, ..Command::default() });
            }
            "entrypoint_instruction" => stage.entry = programs(line).map(|(p, list)| (p, at, list)),
            "cmd_instruction" => stage.cmd = programs(line).map(|(p, list)| (p, at, list)),
            _ => {}
        }
    }
    // The stage that runs is the last one, with each stage that it starts from.
    let mut settings = Vec::new();
    let bases = stages.iter().map(|s| (s.alias.clone(), s.base.clone())).collect();
    let mut at = stages.len().checked_sub(1);
    let mut seen = Vec::new();
    while let Some(i) = at.filter(|i| !seen.contains(i)) {
        seen.push(i);
        settings.splice(0..0, stages[i].settings.drain(..));
        let from = stages[i].from.clone();
        at = stages[..i].iter().rposition(|s| s.alias.as_deref() == Some(from.as_str()));
    }
    // What a container of each stage starts: `ENTRYPOINT` gives the first words and `CMD` the rest.
    // An `ENTRYPOINT` that a shell reads takes no more words, so `CMD` is not run. A stage that is
    // not the last one runs when it is the one asked for, as the stage for development.
    let mut image = None;
    let mut named = Vec::new();
    for stage in &stages {
        let entry = stage.entry.as_ref().filter(|(.., list)| *list).and_then(|(p, line, _)| Some((p.first()?.clone(), *line)));
        let now = Image { entry: None, ..stage.image.clone() };
        if let Some((programs, line, _)) = stage.entry.clone() {
            commands.push(Command { name: "ENTRYPOINT".into(), line, programs, image: Some(now.clone()), replaces_entry: true, ..Command::default() });
        }
        if let Some((programs, line, _)) = stage.cmd.clone().filter(|_| stage.entry.is_none() || entry.is_some()) {
            commands.push(Command { name: "CMD".into(), line, programs, entry: entry.clone(), image: Some(now.clone()), ..Command::default() });
        }
        // The image that the file builds is its last stage.
        image = (!now.copies.is_empty() || entry.is_some()).then(|| Image { entry, ..now });
        if let (Some(name), Some(image)) = (&stage.alias, &image) {
            named.push((name.clone(), image.clone()));
        }
    }
    // A stage that starts from another one has the same `ENTRYPOINT` and `CMD` until it sets its own.
    commands.sort_by(|a, b| (a.line, &a.name, a.entry.is_some()).cmp(&(b.line, &b.name, b.entry.is_some())));
    commands.dedup_by(|a, b| (a.line, &a.name) == (b.line, &b.name));
    Config { settings, commands, image, bases, stages: named, ..Config::default() }
}

/// A path of the image, whole: `app` in the folder `/srv` is `/srv/app`
fn inside(dir: &str, path: &str) -> String {
    let whole = if path.starts_with('/') { path.to_string() } else { format!("{dir}/{path}") };
    format!("/{}", crate::world::clean(&whole))
}

/// The text with each `$NAME` and `${NAME}` that has a known value filled in. One that has none
/// stays as it is written.
fn filled(text: &str, values: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let (name, taken) = match after.strip_prefix('{').and_then(|a| a.split_once('}')) {
            Some((name, _)) => (name, name.len() + 2),
            None => {
                let end = after.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(after.len());
                (&after[..end], end)
            }
        };
        match values.get(name) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[at..at + 1 + taken]),
        }
        rest = &after[taken..];
    }
    out + rest
}

/// The words of a list, as `["python", "app/main.py"]`
fn list(array: Node, source: &str) -> Vec<String> {
    let word = |n: Node| {
        let text = n.utf8_text(source.as_bytes()).unwrap_or_default();
        text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).replace("\\\"", "\"")
    };
    array.named_children(&mut array.walk()).filter(|n| n.kind() == "json_string").map(word).collect()
}

fn unquoted(value: &str) -> String {
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|v| v.strip_suffix(quote)) {
            return inner.to_string();
        }
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(source: &str) -> Vec<(String, Line, Option<String>)> {
        read(source).settings.into_iter().map(|s| (s.name, s.line, s.value)).collect()
    }

    #[test]
    fn every_way_of_writing_a_setting() {
        let text = "FROM python:3.12\nENV LOG_LEVEL=info\nENV GLOW=\"warm white\" A=1\nENV OLD the old way\nARG BUILD_ONLY=1\n";
        let some = |n: &str, line, v: &str| (n.to_string(), line, Some(v.to_string()));
        assert_eq!(
            names(text),
            [some("LOG_LEVEL", 2, "info"), some("GLOW", 3, "warm white"), some("A", 3, "1"), some("OLD", 4, "the old way")]
        );
    }

    #[test]
    fn only_the_stages_that_run_count() {
        let text = "FROM node:20 AS web\nENV WEB_ONLY=1\n\nFROM python:3.12 AS base\nENV FROM_BASE=1\n\nFROM base\nENV LAST=1\n";
        let all: Vec<String> = names(text).into_iter().map(|(n, ..)| n).collect();
        assert_eq!(all, ["FROM_BASE", "LAST"]);
    }

    #[test]
    fn the_image_that_the_last_stage_starts_from() {
        for (text, base) in [
            ("FROM rust:1 AS build\nFROM postgres:16\n", Some("postgres")),
            ("FROM postgres:16 AS pg\nFROM node AS web\nFROM pg\n", Some("postgres")),
            ("ARG STORE=harbor/valkey\nFROM ${STORE}:8\n", Some("harbor/valkey")),
            ("ARG STORE\nFROM $STORE\n", None),
            ("# nothing\n", None),
        ] {
            assert_eq!(read(text).bases.last().and_then(|(_, b)| b.as_deref()), base, "{text}");
        }
    }

    #[test]
    fn the_names_of_a_dockerfile() {
        for name in ["Dockerfile", "Dockerfile.dev", "api.Dockerfile", "api.dockerfile", "Containerfile"] {
            assert!(claims(name), "{name}");
        }
        for name in ["Dockerfiles", "dockerfile.md", "Dockerfile.md", "Dockerfile_notes.txt", "my-dockerfile"] {
            assert!(!claims(name), "{name}");
        }
    }
}
