//! Dockerfiles: how an image is built. Its `ENV` lines are settings of the code that runs in it, as
//! `ENV LOG_LEVEL=info`. Only the stages of the image that runs count: a stage that only builds
//! something for a later one gives its settings to nothing that runs.

use super::{Config, Setting, Spec};
use crate::facts::Line;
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

/// One stage: its name, the stage or image it starts from, and its settings
struct Stage {
    alias: Option<String>,
    from: String,
    settings: Vec<Setting>,
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_containerfile::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let text = |n: Node| n.utf8_text(source.as_bytes()).unwrap_or_default().to_string();
    let mut stages: Vec<Stage> = Vec::new();
    let root = tree.root_node();
    for line in root.named_children(&mut root.walk()) {
        match line.kind() {
            "from_instruction" => {
                let from = line.named_children(&mut line.walk()).find(|n| n.kind() == "image_spec");
                let from = from.and_then(|s| s.child_by_field_name("name")).map(text).unwrap_or_default();
                let alias = line.child_by_field_name("as").map(|a| text(a).to_lowercase());
                stages.push(Stage { alias, from: from.to_lowercase(), settings: Vec::new() });
            }
            "env_instruction" => {
                let Some(stage) = stages.last_mut() else { continue };
                for pair in line.named_children(&mut line.walk()).filter(|n| n.kind() == "env_pair") {
                    let Some(name) = pair.child_by_field_name("name") else { continue };
                    let words: Vec<String> = pair.children_by_field_name("value", &mut pair.walk()).map(|v| unquoted(&text(v))).collect();
                    let value = (!words.is_empty()).then(|| words.join(" "));
                    let line = pair.start_position().row as Line + 1;
                    stage.settings.push(Setting { name: text(name), line, value, service: None, group: None });
                }
            }
            _ => {}
        }
    }
    // The stage that runs is the last one, with each stage that it starts from.
    let mut settings = Vec::new();
    let mut at = stages.len().checked_sub(1);
    let mut seen = Vec::new();
    while let Some(i) = at.filter(|i| !seen.contains(i)) {
        seen.push(i);
        settings.splice(0..0, stages[i].settings.drain(..));
        let from = stages[i].from.clone();
        at = stages[..i].iter().rposition(|s| s.alias.as_deref() == Some(from.as_str()));
    }
    Config { settings, ..Config::default() }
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
    fn the_names_of_a_dockerfile() {
        for name in ["Dockerfile", "Dockerfile.dev", "api.Dockerfile", "api.dockerfile", "Containerfile"] {
            assert!(claims(name), "{name}");
        }
        for name in ["Dockerfiles", "dockerfile.md", "Dockerfile.md", "Dockerfile_notes.txt", "my-dockerfile"] {
            assert!(!claims(name), "{name}");
        }
    }
}
