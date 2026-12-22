//! Lock files: the exact version of each package that a tool picked for the code, as `harbor-kit`
//! at `1.2.0`. `package-lock.json` of npm, and `poetry.lock` and `uv.lock` of Python, are read.
//! A package that the lock takes from a folder of the code has no version there and is left out.

use super::{Config, Need, Spec};
use crate::facts::Line;
use toml::de::DeTable;
use tree_sitter::{Node, Parser};

/// A lock file lists every package below the ones that the code asks for, so it is large.
const LARGEST: u64 = 16 << 20;

pub static NPM: Spec = Spec { name: "package-lock.json", claims: claims_npm, read: read_npm, home: super::folder, largest: LARGEST };
pub static PYTHON: Spec = Spec { name: "Python lock file", claims: claims_python, read: read_python, home: super::folder, largest: LARGEST };

fn claims_npm(name: &str) -> bool {
    name == "package-lock.json"
}

fn claims_python(name: &str) -> bool {
    matches!(name, "poetry.lock" | "uv.lock")
}

/// `"packages": { "node_modules/@harbor/kit": { "version": "1.2.0" } }`
fn read_npm(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_json::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let root = tree.root_node();
    let Some(lock) = root.named_children(&mut root.walk()).find(|n| n.kind() == "object") else { return Config::default() };
    let mut needs = Vec::new();
    for (_, _, packages) in pairs(lock, source).into_iter().filter(|(key, ..)| key == "packages") {
        for (place, line, about) in pairs(packages, source) {
            // A package below another one, as `node_modules/a/node_modules/b`, is `b`.
            let Some((_, name)) = place.rsplit_once("node_modules/") else { continue };
            let version = pairs(about, source).into_iter().find(|(key, _, value)| key == "version" && value.kind() == "string");
            if let Some((.., version)) = version {
                needs.push(Need { name: name.to_string(), version: text(version, source), line, locked: true });
            }
        }
    }
    Config { needs, ..Config::default() }
}

/// `[[package]]` with `name = "harbor-kit"` and `version = "1.2.0"`
fn read_python(source: &str) -> Config {
    let Ok(root) = DeTable::parse(source) else { return Config::default() };
    let root = root.into_inner();
    let line = |start: usize| source[..start.min(source.len())].matches('\n').count() as Line + 1;
    let mut needs = Vec::new();
    for package in root.get("package").and_then(|p| p.get_ref().as_array()).into_iter().flat_map(|a| a.iter()) {
        let Some(about) = package.get_ref().as_table() else { continue };
        let Some((key, name)) = about.get_key_value("name") else { continue };
        let (Some(name), Some(version)) = (name.get_ref().as_str(), about.get("version").and_then(|v| v.get_ref().as_str())) else { continue };
        // uv: a package of the code itself, taken from its folder
        let own = about.get("source").and_then(|s| s.get_ref().as_table()).is_some_and(|s| ["editable", "virtual", "directory"].iter().any(|k| s.contains_key(*k)));
        if !own {
            needs.push(Need { name: name.to_string(), version: version.to_string(), line: line(key.span().start), locked: true });
        }
    }
    Config { needs, ..Config::default() }
}

/// Each key of an object, with its line and its value
fn pairs<'a>(object: Node<'a>, source: &str) -> Vec<(String, Line, Node<'a>)> {
    if object.kind() != "object" {
        return Vec::new();
    }
    let pairs = object.named_children(&mut object.walk()).filter(|p| p.kind() == "pair").collect::<Vec<_>>();
    let one = |pair: Node<'a>| {
        let (key, value) = (pair.child_by_field_name("key")?, pair.child_by_field_name("value")?);
        Some((text(key, source), key.start_position().row as Line + 1, value))
    };
    pairs.into_iter().filter_map(one).collect()
}

/// The words of a string, without its quotes
fn text(node: Node, source: &str) -> String {
    let text = node.utf8_text(source.as_bytes()).unwrap_or_default();
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(config: Config) -> Vec<(String, String, Line)> {
        assert!(config.needs.iter().all(|n| n.locked));
        config.needs.into_iter().map(|n| (n.name, n.version, n.line)).collect()
    }

    #[test]
    fn the_lock_of_npm_names_each_package_by_its_place() {
        let text = "{\n  \"name\": \"deck-ui\",\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"\": { \"name\": \"deck-ui\", \"version\": \"1.0.0\" },\n    \"node_modules/@harbor/kit\": { \"version\": \"1.2.0\" },\n    \"node_modules/a/node_modules/knot\": { \"version\": \"2.0.1\" },\n    \"node_modules/tide\": { \"resolved\": \"packages/tide\", \"link\": true },\n    \"packages/tide\": { \"version\": \"0.1.0\" }\n  }\n}\n";
        let one = |name: &str, version: &str, line| (name.to_string(), version.to_string(), line);
        assert_eq!(picked(read_npm(text)), [one("@harbor/kit", "1.2.0", 6), one("knot", "2.0.1", 7)]);
        assert_eq!(read_npm("[1, 2]"), Config::default());
    }

    #[test]
    fn the_locks_of_python_list_each_package() {
        let text = "version = 1\n\n[[package]]\nname = \"harbor-kit\"\nversion = \"1.2.0\"\n\n[[package]]\nname = \"rope-app\"\nversion = \"0.3.0\"\nsource = { editable = \".\" }\n";
        assert_eq!(picked(read_python(text)), [("harbor-kit".to_string(), "1.2.0".to_string(), 4)]);
    }

    #[test]
    fn only_lock_files_are_their_own() {
        assert!(claims_npm("package-lock.json") && !claims_npm("package.json"));
        assert!(claims_python("poetry.lock") && claims_python("uv.lock") && !claims_python("Cargo.lock"));
    }
}
