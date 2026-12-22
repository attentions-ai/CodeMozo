//! OpenAPI, also called Swagger: a contract that says which web calls a service answers. Each
//! operation, as `GET /ships/{id}`, is a place that the service's code serves and that other code
//! calls. Version 2 and version 3 are read, written in YAML or in JSON.
//!
//! A contract has any name, so every YAML and JSON file is looked at, and a file that is no contract
//! holds nothing. A path can point to another place with `$ref`: one of the same file is read here,
//! and one of another file, as `./paths/ships.yaml#/ship`, is kept in `elsewhere` until the world
//! reads that file and calls [`read_elsewhere`]. The operations of such a path are at the line of the
//! contract that names it.

use super::yaml::{self, Node};
use super::{Config, Elsewhere, Operation, Spec};
use crate::facts::Line;

pub static SPEC: Spec = Spec { name: "OpenAPI", claims, read, home: super::folder, largest: LARGEST };

/// A tool writes the contract of a large service, as a file of several megabytes.
const LARGEST: u64 = 32 << 20;

fn claims(name: &str) -> bool {
    name.ends_with(".yaml") || name.ends_with(".yml") || name.ends_with(".json")
}

/// The keys of a path that are operations. The others, as `parameters`, are not.
const METHODS: &[&str] = &["get", "put", "post", "delete", "options", "head", "patch", "trace"];

fn read(source: &str) -> Config {
    // Most YAML and JSON files are something else, and some are large: look before reading.
    if !source.contains("openapi") && !source.contains("swagger") {
        return Config::default();
    }
    let Some(top) = yaml::read(source).into_iter().next() else { return Config::default() };
    let version = top.get("openapi").or_else(|| top.get("swagger"));
    if version.and_then(Node::text).is_none() {
        return Config::default();
    }
    let bases = bases(&top);
    let mut operations = Vec::new();
    let mut elsewhere = Vec::new();
    for (path, _, item) in top.get("paths").map_or(&[][..], Node::entries) {
        if !path.starts_with('/') {
            continue;
        }
        let full: Vec<String> = bases.iter().map(|base| format!("{base}{path}")).collect();
        match item.get("$ref").and_then(Node::text) {
            // Another place of this file
            Some((place, line)) if place.starts_with('#') => {
                if let Some(item) = at(&top, &place[1..]) {
                    operations.extend(item_operations(item, path, &full, Some(line)));
                }
            }
            Some((place, line)) => {
                let (file, at) = place.split_once('#').unwrap_or((place, ""));
                elsewhere.push(Elsewhere { path: path.clone(), full, file: file.to_string(), at: at.to_string(), line });
            }
            None => operations.extend(item_operations(item, path, &full, None)),
        }
    }
    Config { operations, elsewhere, ..Config::default() }
}

/// The operations of one path. With `line` they are all at that line, as those of a path that
/// another place writes; otherwise each is at its own.
fn item_operations(item: &Node, path: &str, full: &[String], line: Option<Line>) -> Vec<Operation> {
    let methods = item.entries().iter().filter(|(m, ..)| METHODS.contains(&m.as_str()));
    methods
        .map(|(method, own, operation)| {
            let id = operation.get("operationId").and_then(Node::text).map(|(id, _)| id.to_string());
            Operation { method: method.to_uppercase(), path: path.to_string(), full: full.to_vec(), id, line: line.unwrap_or(*own) }
        })
        .collect()
}

/// What is at a place of a file, as `/paths/ship`. In a name, `~1` is `/` and `~0` is `~`.
fn at<'n>(top: &'n Node, place: &str) -> Option<&'n Node> {
    let mut node = top;
    for name in place.split('/').filter(|name| !name.is_empty()) {
        node = node.get(&name.replace("~1", "/").replace("~0", "~"))?;
    }
    Some(node)
}

/// The operations of a path that another file writes, from the text of that file
pub fn read_elsewhere(part: &Elsewhere, source: &str) -> Vec<Operation> {
    let Some(top) = yaml::read(source).into_iter().next() else { return Vec::new() };
    at(&top, &part.at).map_or(Vec::new(), |item| item_operations(item, &part.path, &part.full, Some(part.line)))
}

/// The paths that come before each path of the contract: version 2's `basePath`, or the path of
/// each address in version 3's `servers`, as `/v1` for `https://ships.example.org/v1`
fn bases(top: &Node) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |base: &str| {
        let base = base.trim_end_matches('/').to_string();
        if !out.contains(&base) {
            out.push(base);
        }
    };
    if let Some((base, _)) = top.get("basePath").and_then(Node::text) {
        add(base);
    }
    for server in top.get("servers").map_or(&[][..], Node::items) {
        let Some((url, _)) = server.get("url").and_then(Node::text) else { continue };
        // `https://{region}.ships.example.org/{version}`: each part with a name takes its default.
        let mut url = url.to_string();
        for (name, _, variable) in server.get("variables").map_or(&[][..], Node::entries) {
            if let Some((default, _)) = variable.get("default").and_then(Node::text) {
                url = url.replace(&format!("{{{name}}}"), default);
            }
        }
        let path = match url.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("", |at| &rest[at..]),
            None => url.as_str(),
        };
        add(path);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ops(source: &str) -> Vec<(String, String, Vec<String>, u32)> {
        read(source).operations.into_iter().map(|o| (o.method, o.path, o.full, o.line)).collect()
    }

    #[test]
    fn keeps_the_name_of_each_operation() {
        let source = "openapi: 3.0.3\npaths:\n  /ships/{id}:\n    get:\n      operationId: readShip\n    delete: {}\n";
        let ids: Vec<Option<String>> = read(source).operations.into_iter().map(|o| o.id).collect();
        assert_eq!(ids, [Some("readShip".into()), None]);
    }

    #[test]
    fn reads_the_operations_of_version_3() {
        let source = "openapi: 3.0.3\nservers:\n  - url: https://ships.example.org/v1/\n  - url: http://localhost:8000\n\
            paths:\n  /ships/{id}:\n    parameters: []\n    get:\n      operationId: readShip\n    delete: {}\n";
        assert_eq!(read_ops(source), [
            ("GET".into(), "/ships/{id}".into(), vec!["/v1/ships/{id}".into(), "/ships/{id}".into()], 8),
            ("DELETE".into(), "/ships/{id}".into(), vec!["/v1/ships/{id}".into(), "/ships/{id}".into()], 10),
        ]);
    }

    #[test]
    fn reads_version_2_in_json() {
        let source = "{\n  \"swagger\": \"2.0\",\n  \"basePath\": \"/v2\",\n  \"paths\": {\n    \"/berths\": {\n      \"post\": {}\n    }\n  }\n}\n";
        assert_eq!(read_ops(source), [("POST".into(), "/berths".into(), vec!["/v2/berths".into()], 6)]);
    }

    #[test]
    fn a_server_address_takes_the_defaults_of_its_parts() {
        let source = "openapi: 3.1.0\nservers:\n  - url: '{scheme}://ships.example.org/{version}'\n    variables:\n      \
            scheme:\n        default: https\n      version:\n        default: v3\npaths:\n  /ships:\n    get: {}\n";
        assert_eq!(read_ops(source)[0].2, ["/v3/ships"]);
    }

    #[test]
    fn a_path_can_be_written_at_another_place() {
        let source = "openapi: 3.0.3\nservers:\n  - url: /v1\npaths:\n  /ships/{id}:\n    $ref: './paths/ships.yaml#/ship'\n  \
            /berths:\n    $ref: paths/berths.yaml\n  /docks:\n    $ref: '#/x-paths/docks'\nx-paths:\n  docks:\n    get: {}\n";
        let config = read(source);
        // A path of the same file is read at once, at the line that names it.
        assert_eq!(read_ops(source), [("GET".into(), "/docks".into(), vec!["/v1/docks".into()], 10)]);
        let parts: Vec<(&str, &str, &str, u32)> = config.elsewhere.iter().map(|e| (e.path.as_str(), e.file.as_str(), e.at.as_str(), e.line)).collect();
        assert_eq!(parts, [("/ships/{id}", "./paths/ships.yaml", "/ship", 6), ("/berths", "paths/berths.yaml", "", 8)]);
        let ships = "ship:\n  parameters: []\n  get:\n    operationId: readShip\n  put: {}\nother:\n  get: {}\n";
        let found: Vec<(String, Option<String>, Vec<String>, u32)> =
            read_elsewhere(&config.elsewhere[0], ships).into_iter().map(|o| (o.method, o.id, o.full, o.line)).collect();
        assert_eq!(found, [("GET".into(), Some("readShip".into()), vec!["/v1/ships/{id}".into()], 6), ("PUT".into(), None, vec!["/v1/ships/{id}".into()], 6)]);
        // The whole file is the path. A place that the file does not have holds nothing.
        assert_eq!(read_elsewhere(&config.elsewhere[1], "get: {}\n").len(), 1);
        assert!(read_elsewhere(&config.elsewhere[0], "boat:\n  get: {}\n").is_empty());
    }

    #[test]
    fn other_files_hold_nothing() {
        for source in ["apiVersion: v1\nkind: ConfigMap\n", "{\"name\": \"swagger-ui\", \"version\": \"1.0.0\"}", "openapi:\n  enabled: true\n"] {
            assert_eq!(read(source), Config::default(), "{source}");
        }
    }
}
