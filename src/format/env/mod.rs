//! `.env` files: one setting a line, as `LOG_LEVEL=debug`. They are read with the grammar of the
//! shell, because a `.env` file is written as shell assignments, with `export` or without.

use super::{Config, Setting, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: ".env", claims, read, home: super::folder, largest: super::LARGEST };

/// `.env`, `.env.local`, `.env.example`, `lantern.env` and Flask's `.flaskenv`
fn claims(name: &str) -> bool {
    name == ".env" || name == ".flaskenv" || name.starts_with(".env.") || name.len() > 4 && name.ends_with(".env")
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_bash::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let mut settings = Vec::new();
    let root = tree.root_node();
    for line in root.named_children(&mut root.walk()) {
        for one in assignments(line) {
            let Some(name) = one.child_by_field_name("name") else { continue };
            let text = |n: Node| n.utf8_text(source.as_bytes()).unwrap_or_default().to_string();
            let value = one.child_by_field_name("value").map(|v| unquoted(&text(v)));
            settings.push(Setting { name: text(name), line: one.start_position().row as Line + 1, value, service: None, group: None });
        }
    }
    Config { settings, ..Config::default() }
}

/// The assignments of one line: `A=1`, `export A=1`, `A=1 B=2`, and `A=two words`, which the shell
/// reads as a command
fn assignments(line: Node) -> Vec<Node> {
    match line.kind() {
        "variable_assignment" => vec![line],
        "declaration_command" | "variable_assignments" | "command" => {
            line.named_children(&mut line.walk()).filter(|n| n.kind() == "variable_assignment").collect()
        }
        _ => Vec::new(),
    }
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
        let text = "# the lantern\nLOG_LEVEL=debug\nexport GLOW=\"warm white\"\n\nA=1 B='2'\nEMPTY=\nURL=http://signal-api:8000/x?y=1\n";
        let some = |n: &str, line, v: &str| (n.to_string(), line, Some(v.to_string()));
        assert_eq!(
            names(text),
            [
                some("LOG_LEVEL", 2, "debug"),
                some("GLOW", 3, "warm white"),
                some("A", 5, "1"),
                some("B", 5, "2"),
                ("EMPTY".to_string(), 6, None),
                some("URL", 7, "http://signal-api:8000/x?y=1"),
            ]
        );
    }

    #[test]
    fn claims_only_its_own_files() {
        for name in [".env", ".env.local", ".env.example", "lantern.env"] {
            assert!(claims(name), "{name}");
        }
        for name in [".envrc", "env", "environment.py", "envoy.yaml"] {
            assert!(!claims(name), "{name}");
        }
    }
}
