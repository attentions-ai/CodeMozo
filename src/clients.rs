//! Clients that a tool writes from a contract when the code is built, so that they are not in the
//! repository. orval's settings, in `orval.config.ts`, say for each client the contract it is made from
//! and where its code goes. A file of the code that imports from there uses the client, and orval
//! names each of its functions after an operation of the contract.

use crate::facts::Line;
use crate::world::RepoId;
use tree_sitter::{Node, Parser};

/// The tool that writes the client, which also says how it names its functions
pub const ORVAL: &str = "orval";

/// What a name that a file imports from a written client starts with, as the code knows it: then the
/// repository, the client and the name, as `\u{1}made:2:0.useReadShip`.
pub const MADE: &str = "\u{1}made:";

/// A client that a tool writes from a contract
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub tool: &'static str,
    /// The file of the settings that say so, in the repository, and the line of this client there
    pub file: String,
    pub line: Line,
    /// Where the tool writes the code, in the repository and without the ending, as `src/api/ships`
    pub output: String,
    /// The contract as the settings give it: a path from their folder, or an address
    pub contract: String,
    /// The contract's file, when it is in the code that was read: its repository and its path there
    pub found: Option<(RepoId, String)>,
}

impl Client {
    /// Whether the tool writes the file at this path, in the repository and without the ending. orval
    /// writes the client, the files next to it, and a file or a folder for each tag of the contract.
    pub fn writes(&self, path: &str) -> bool {
        let folder = self.output.rsplit_once('/').map_or("", |(folder, _)| folder);
        let under = |dir: &str| !dir.is_empty() && (path == dir || path.starts_with(&format!("{dir}/")));
        path == self.output || path.starts_with(&format!("{}.", self.output)) || under(&self.output) || under(folder)
    }
}

/// The name of an operation as orval writes it, in lower case and without anything but letters and
/// digits: its `operationId`, else its method and the parts of its path, as `getshipsshipid` for
/// `GET /ships/{shipId}`.
pub fn orval_operation(id: Option<&str>, method: &str, path: &str) -> String {
    match id {
        Some(id) => plain(id),
        None => plain(&format!("{method}{path}")),
    }
}

/// What a function that orval writes does with an operation, by the operation's name as
/// [`orval_operation`] gives it: `Some(true)` when it sends the call, as `readShip`, `useReadShip` and
/// `getReadShipQueryOptions` do, `Some(false)` when it only names the call, as `getReadShipQueryKey`
/// does, and `None` when it is about another operation.
pub fn orval_fits(name: &str, operation: &str) -> Option<bool> {
    const HOOKS: &[&str] = &["", "suspense", "infinite", "suspenseinfinite"];
    const SENDS: &[(&str, &[&str])] = &[
        ("", &["", "mutationoptions"]),
        ("use", HOOKS),
        ("create", HOOKS),
        ("inject", HOOKS),
        ("prefetch", &["", "query", "infinitequery"]),
        ("get", &["queryoptions", "infinitequeryoptions", "suspensequeryoptions", "suspenseinfinitequeryoptions", "mutationoptions"]),
    ];
    const NAMES: &[(&str, &[&str])] = &[("get", &["key", "querykey", "infinitequerykey", "mutationkey"])];
    let name = plain(name);
    let fits = |list: &[(&str, &[&str])]| {
        list.iter().any(|(start, ends)| {
            name.strip_prefix(start).and_then(|rest| rest.strip_prefix(operation)).is_some_and(|end| ends.contains(&end))
        })
    };
    if fits(SENDS) {
        Some(true)
    } else if fits(NAMES) {
        Some(false)
    } else {
        None
    }
}

fn plain(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// orval's settings, in JavaScript or TypeScript
pub fn is_orval(name: &str) -> bool {
    name.strip_prefix("orval.config.").is_some_and(|ending| matches!(ending, "ts" | "js" | "mjs" | "cjs" | "mts" | "cts"))
}

/// The clients that orval's settings make: for each one, its contract, where its code goes, and its
/// line. Settings that give the functions other names, with `operationName`, make none, and neither
/// does a client that only checks values, as `zod`, or that serves the calls, as `hono`.
pub fn read_orval(source: &str) -> Vec<(String, String, Line)> {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut objects = Vec::new();
    find_objects(tree.root_node(), &mut objects);
    for object in objects {
        let (Some(input), Some(output)) = (value(object, "input", source), value(object, "output", source)) else { continue };
        let contract = text(input, source).or_else(|| value(input, "target", source).and_then(|t| text(t, source)));
        let target = text(output, source).or_else(|| value(output, "target", source).and_then(|t| text(t, source)));
        let client = value(output, "client", source).and_then(|c| text(c, source));
        let renames = has_key(output, "operationName", source);
        let writes_calls = !matches!(client.as_deref(), Some("zod" | "hono" | "mcp"));
        if let (Some(contract), Some(target), true, false) = (contract, target, writes_calls, renames) {
            let line = object.parent().unwrap_or(object).start_position().row as Line + 1;
            out.push((contract, target, line));
        }
    }
    out
}

fn find_objects<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
    if node.kind() == "object" {
        out.push(node);
    }
    for child in node.named_children(&mut node.walk()) {
        find_objects(child, out);
    }
}

/// The value of a key of an object
fn value<'t>(object: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    if object.kind() != "object" {
        return None;
    }
    let pairs = object.named_children(&mut object.walk()).filter(|p| p.kind() == "pair").collect::<Vec<_>>();
    pairs.into_iter().find(|p| p.child_by_field_name("key").is_some_and(|k| key_name(k, source) == key))?.child_by_field_name("value")
}

/// Whether the key is anywhere in the object
fn has_key(node: Node, key: &str, source: &str) -> bool {
    if node.kind() == "pair" && node.child_by_field_name("key").is_some_and(|k| key_name(k, source) == key) {
        return true;
    }
    node.named_children(&mut node.walk()).any(|child| has_key(child, key, source))
}

fn key_name<'s>(key: Node, source: &'s str) -> &'s str {
    let name = key.utf8_text(source.as_bytes()).unwrap_or_default();
    name.trim_matches(|c| c == '"' || c == '\'')
}

/// The words of a string that holds nothing else
fn text(node: Node, source: &str) -> Option<String> {
    let has_values = node.named_children(&mut node.walk()).any(|c| c.kind() == "template_substitution");
    if !matches!(node.kind(), "string" | "template_string") || has_values {
        return None;
    }
    let words = node.utf8_text(source.as_bytes()).ok()?;
    Some(words[1..words.len() - 1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_client_of_orval() {
        let source = "import { defineConfig } from 'orval';\n\nexport default defineConfig({\n  ships: {\n    \
            input: '../ships-api/openapi.yaml',\n    output: { target: './src/api/ships.ts', client: 'react-query' },\n  },\n  \
            berths: {\n    input: { target: \"./berths.json\" },\n    output: `src/api/berths.ts`,\n  },\n});\n";
        assert_eq!(read_orval(source), [
            ("../ships-api/openapi.yaml".into(), "./src/api/ships.ts".into(), 4),
            ("./berths.json".into(), "src/api/berths.ts".into(), 8),
        ]);
    }

    #[test]
    fn other_names_and_other_clients_make_none() {
        let source = "module.exports = {\n  ships: {\n    input: './ships.yaml',\n    output: {\n      target: './src/ships.ts',\n      \
            override: { operationName: (op) => op.summary },\n    },\n  },\n  checks: { input: './ships.yaml', output: { target: './src/zod.ts', client: 'zod' } },\n};\n";
        assert_eq!(read_orval(source), []);
    }

    #[test]
    fn orval_names_its_functions_after_the_operation() {
        let ship = orval_operation(Some("read_ship"), "GET", "/ships/{shipId}");
        for name in ["readShip", "useReadShip", "useReadShipSuspenseInfinite", "getReadShipQueryOptions", "prefetchReadShipQuery"] {
            assert_eq!(orval_fits(name, &ship), Some(true), "{name}");
        }
        assert_eq!(orval_fits("getReadShipQueryKey", &ship), Some(false));
        for name in ["useReadShips", "readShipLog", "getReadShip"] {
            assert_eq!(orval_fits(name, &ship), None, "{name}");
        }
        // Without a name, orval names an operation after its method and its path.
        assert_eq!(orval_fits("useGetShipsShipId", &orval_operation(None, "GET", "/ships/{shipId}")), Some(true));
    }

    #[test]
    fn a_client_writes_its_file_and_the_files_beside_it() {
        let client = Client {
            tool: ORVAL,
            file: "orval.config.ts".into(),
            line: 1,
            output: "src/api/ships".into(),
            contract: String::new(),
            found: None,
        };
        for path in ["src/api/ships", "src/api/ships.schemas", "src/api/berths/berths", "src/api"] {
            assert!(client.writes(path), "{path}");
        }
        for path in ["src/apis", "src/app", "ships"] {
            assert!(!client.writes(path), "{path}");
        }
    }
}
