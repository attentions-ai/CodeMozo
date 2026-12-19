//! Spring Boot's files of settings: `application.yml` and `application.properties`, with their
//! profiles, as `application-dev.yml`. Each key is a setting by its full name, as `ships.port`
//! for `port` inside `ships`. Spring finds them by its relaxed names, so code that reads
//! `ships.maxLoad` gets `ships.max-load`, and the setting `SHIPS_MAXLOAD` of a `.env` file too.
//!
//! In the usual layout the file is in `src/main/resources`, and its settings count for the code of
//! the module around it.

use super::yaml::{self, Node};
use super::{Config, Setting, Spec};
use crate::facts::Line;
use tree_sitter::{Node as TreeNode, Parser};

pub static YAML: Spec = Spec { name: "Spring YAML", claims: claims_yaml, read: read_yaml, home, largest: super::LARGEST };
pub static PROPERTIES: Spec = Spec { name: "Spring properties", claims: claims_properties, read: read_properties, home, largest: super::LARGEST };

/// `application.yml`, `application-dev.yaml` and `bootstrap.yml`
fn claims_yaml(name: &str) -> bool {
    [".yml", ".yaml"].iter().any(|end| name.strip_suffix(end).is_some_and(is_spring))
}

/// `application.properties` and `application-dev.properties`
fn claims_properties(name: &str) -> bool {
    name.strip_suffix(".properties").is_some_and(is_spring)
}

/// `application`, `application-dev`, `bootstrap` and `bootstrap-dev`
fn is_spring(stem: &str) -> bool {
    ["application", "bootstrap"].iter().any(|start| {
        stem.strip_prefix(start).is_some_and(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(|p| !p.is_empty()))
    })
}

/// `app/src/main/resources/application.yml` counts for the code of `app`. A file elsewhere
/// counts for its own folder.
fn home(path: &str) -> &str {
    for resources in ["src/main/resources/", "src/test/resources/"] {
        if path.starts_with(resources) {
            return "";
        }
        if let Some(at) = path.find(&format!("/{resources}")) {
            return &path[..at];
        }
    }
    super::folder(path)
}

fn read_yaml(source: &str) -> Config {
    let mut settings = Vec::new();
    for document in yaml::read(source) {
        keys(&document, "", &mut settings);
    }
    Config { settings, ..Config::default() }
}

/// Every key that has a value, by its full name
fn keys(node: &Node, prefix: &str, out: &mut Vec<Setting>) {
    for (key, line, value) in node.entries() {
        let name = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        match value {
            Node::Map(_) => keys(value, &name, out),
            Node::Text(text, _) => out.push(Setting { name, line: *line, value: Some(text.clone()), service: None, group: None }),
            Node::List(_) | Node::Other => out.push(Setting { name, line: *line, value: None, service: None, group: None }),
        }
    }
}

fn read_properties(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_properties::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let text = |n: TreeNode| n.utf8_text(source.as_bytes()).unwrap_or_default().trim().to_string();
    let mut settings = Vec::new();
    let root = tree.root_node();
    for property in root.named_children(&mut root.walk()).filter(|n| n.kind() == "property") {
        let parts: Vec<TreeNode> = property.named_children(&mut property.walk()).collect();
        let Some(key) = parts.iter().find(|n| n.kind() == "key").copied() else { continue };
        let value = parts.iter().find(|n| n.kind() == "value").map(|v| text(*v));
        let line = key.start_position().row as Line + 1;
        settings.push(Setting { name: text(key), line, value, service: None, group: None });
    }
    Config { settings, ..Config::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(config: Config) -> Vec<(String, Line, Option<String>)> {
        config.settings.into_iter().map(|s| (s.name, s.line, s.value)).collect()
    }

    #[test]
    fn a_yaml_file_gives_each_key_by_its_full_name() {
        let text = "ships:\n  port: 8080\n  max-load: ${SHIPS_LOAD:40}\n  names:\n    - Ark\n---\nspring.application.name: harbor\n";
        let some = |n: &str, line, v: &str| (n.to_string(), line, Some(v.to_string()));
        assert_eq!(
            names(read_yaml(text)),
            [
                some("ships.port", 2, "8080"),
                some("ships.max-load", 3, "${SHIPS_LOAD:40}"),
                ("ships.names".to_string(), 4, None),
                some("spring.application.name", 7, "harbor"),
            ]
        );
    }

    #[test]
    fn a_properties_file_gives_each_key() {
        let text = "# the ships\nships.port=8080\nships.max-load = 40\nships.name: Ark\n";
        let some = |n: &str, line, v: &str| (n.to_string(), line, Some(v.to_string()));
        assert_eq!(
            names(read_properties(text)),
            [some("ships.port", 2, "8080"), some("ships.max-load", 3, "40"), some("ships.name", 4, "Ark")]
        );
    }

    #[test]
    fn the_names_of_spring_files() {
        for name in ["application.yml", "application-dev.yaml", "bootstrap.yml"] {
            assert!(claims_yaml(name), "{name}");
        }
        for name in ["application.properties", "application-prod.properties"] {
            assert!(claims_properties(name), "{name}");
        }
        for name in ["applications.yml", "application-.yml", "app.yml", "application.json", "log4j.properties"] {
            assert!(!claims_yaml(name) && !claims_properties(name), "{name}");
        }
    }

    #[test]
    fn the_settings_of_resources_count_for_their_module() {
        assert_eq!(home("buoy-app/src/main/resources/application.yml"), "buoy-app");
        assert_eq!(home("src/main/resources/application.yml"), "");
        assert_eq!(home("config/application.yml"), "config");
    }
}
