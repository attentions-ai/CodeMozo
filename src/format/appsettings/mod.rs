//! .NET's `appsettings.json`, with one file for each environment, as `appsettings.Development.json`.
//! Each value is a setting by its full name, with a colon between the sections: `Ships:Port` for
//! `{"Ships": {"Port": 8080}}`, and `Hosts:0` for the first item of a list. .NET finds them in any
//! case, and the setting `Ships__Port` of a `.env` file is the same setting.

use super::{Config, Setting, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "appsettings.json", claims, read, home: super::folder, largest: super::LARGEST };

/// `appsettings.json` and `appsettings.Development.json`
fn claims(name: &str) -> bool {
    name.strip_prefix("appsettings").and_then(|rest| rest.strip_suffix(".json")).is_some_and(|middle| {
        middle.is_empty() || middle.strip_prefix('.').is_some_and(|env| !env.is_empty() && !env.starts_with('.'))
    })
}

/// Read with the grammar of JSON, which also takes the comments that these files often have
fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_json::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let mut settings = Vec::new();
    let root = tree.root_node();
    for value in named(root) {
        values(value, source, "", &mut settings);
    }
    Config { settings, ..Config::default() }
}

fn named(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).filter(|n| n.kind() != "comment").collect()
}

/// The words of a string, without its quotes
fn words(node: Node, source: &str) -> String {
    let text = node.utf8_text(source.as_bytes()).unwrap_or_default();
    match node.kind() {
        "string" => text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).to_string(),
        _ => text.to_string(),
    }
}

/// Every value, by its full name
fn values(node: Node, source: &str, name: &str, out: &mut Vec<Setting>) {
    let full = |key: &str| if name.is_empty() { key.to_string() } else { format!("{name}:{key}") };
    let line = |n: Node| n.start_position().row as Line + 1;
    match node.kind() {
        "object" => {
            for pair in named(node).into_iter().filter(|p| p.kind() == "pair") {
                let (Some(key), Some(value)) = (pair.child_by_field_name("key"), pair.child_by_field_name("value")) else { continue };
                let key_name = full(&words(key, source));
                match value.kind() {
                    "object" | "array" => values(value, source, &key_name, out),
                    _ => out.push(Setting { name: key_name, line: line(key), value: Some(words(value, source)), service: None, group: None }),
                }
            }
        }
        "array" => {
            for (at, item) in named(node).into_iter().enumerate() {
                match item.kind() {
                    "object" | "array" => values(item, source, &full(&at.to_string()), out),
                    _ => out.push(Setting { name: full(&at.to_string()), line: line(item), value: Some(words(item, source)), service: None, group: None }),
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(source: &str) -> Vec<(String, Line, Option<String>)> {
        read(source).settings.into_iter().map(|s| (s.name, s.line, s.value)).collect()
    }

    #[test]
    fn each_value_by_its_full_name() {
        let text = "{\n  \"Ships\": {\n    \"Port\": 8080,\n    \"Hosts\": [\"north\", \"south\"]\n  },\n  \"ConnectionStrings\": { \"Default\": \"Host=db\" }\n}\n";
        let some = |n: &str, line, v: &str| (n.to_string(), line, Some(v.to_string()));
        assert_eq!(
            names(text),
            [some("Ships:Port", 3, "8080"), some("Ships:Hosts:0", 4, "north"), some("Ships:Hosts:1", 4, "south"), some("ConnectionStrings:Default", 6, "Host=db")]
        );
    }

    #[test]
    fn comments_are_no_settings() {
        let text = "{\n  // the mail\n  \"Mail\": {\n    /* no TLS */\n    \"Port\": 25\n  }\n}\n";
        assert_eq!(names(text), [("Mail:Port".to_string(), 5, Some("25".to_string()))]);
    }

    #[test]
    fn the_names_of_the_files() {
        for name in ["appsettings.json", "appsettings.Development.json"] {
            assert!(claims(name), "{name}");
        }
        for name in ["appsettings.json.bak", "appsettings..json", "settings.json", "appsettings.yml"] {
            assert!(!claims(name), "{name}");
        }
    }
}
