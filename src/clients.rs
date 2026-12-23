//! Clients that a tool writes from a contract when the code is built, so that they are often not in
//! the repository. The settings of the tool say for each client the contract it is made from and where
//! its code goes: `orval.config.ts` for orval, `openapi-ts.config.ts` for hey-api, and for
//! openapi-generator the script of `package.json` that runs it, or `openapitools.json`. A file of the
//! code that imports from there uses the client, and the tool names each function of the client after
//! an operation of the contract.

use crate::facts::Line;
use crate::world::RepoId;
use tree_sitter::{Node, Parser};

/// The tool that writes the client, which also says how it names its functions
pub const ORVAL: &str = "orval";
/// hey-api's `@hey-api/openapi-ts`
pub const HEY_API: &str = "hey-api";
/// openapi-generator, for its clients in TypeScript: `typescript-axios` and `typescript-fetch`
pub const GENERATOR: &str = "openapi-generator";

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
    /// Whether it writes a file or a folder for each tag of the contract, in the folder of `output`
    pub by_tags: bool,
    /// Whether its functions come from a function that makes them, as `getShips().readShip()` with
    /// orval's `axios` client
    pub factory: bool,
    pub writes: Writes,
}

/// What the functions of a client are
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Writes {
    /// Functions that send the calls, named after the operations
    Calls,
    /// Functions that send the calls, with names that the settings make, or made from a contract that
    /// the settings change first
    Renamed,
    /// Code that sends no call, as checks of values
    Other,
}

impl Client {
    /// How much of the path the tool writes, in the repository and without the ending: the length of
    /// its own part, or `None` when it does not write it. orval writes the client, the files next to it,
    /// and, by tags, a file or a folder for each tag.
    pub fn writes_at(&self, path: &str) -> Option<usize> {
        let folder = self.output.rsplit_once('/').map_or("", |(folder, _)| folder);
        let settings = self.file.rsplit_once('/').map_or("", |(folder, _)| folder);
        let under = |dir: &str| !dir.is_empty() && (path == dir || path.starts_with(&format!("{dir}/")));
        if path == self.output || path.starts_with(&format!("{}.", self.output)) || under(&self.output) {
            Some(self.output.len())
        } else if self.by_tags && folder != settings && under(folder) {
            Some(folder.len())
        } else {
            None
        }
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
    // The address of the call, its key for the cache, and the mocks that a test can use
    const NAMES: &[(&str, &[&str])] =
        &[("get", &["url", "key", "querykey", "infinitequerykey", "mutationkey", "mock", "mockhandler", "responsemock"])];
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

/// What a name that the code calls does with an operation, by the operation's name as
/// [`orval_operation`] gives it, for the tool of the client. The name is a function, as `readShip`, a
/// function of an object that the client makes, as `ShipsApi().readShip`, or a function of a class of
/// the client or of an object that the code only says the class of, as `ShipsService.readShip`. `Some(true)` when it sends the call, `Some(false)` when it
/// only names the call, and `None` when it is about another operation.
pub fn fits(client: &Client, call: &str, operation: &str) -> Option<bool> {
    let (maker, made, name) = parts(call);
    match client.tool {
        HEY_API => {
            let end = plain(name).strip_prefix(operation)?.to_string();
            match end.as_str() {
                // The function, and what the plugin for TanStack Query makes of it
                "" | "options" | "infiniteoptions" | "mutation" => Some(true),
                "querykey" | "infinitequerykey" => Some(false),
                _ => None,
            }
        }
        // `new ShipsApi(settings).readShip(1)`, and `readShipRaw` of the `typescript-fetch` client
        GENERATOR => {
            let sends = maker.is_some_and(|m| m.ends_with("Api") || made && m.ends_with("ApiFactory"));
            let end = plain(name).strip_prefix(operation)?.to_string();
            (sends && matches!(end.as_str(), "" | "raw")).then_some(true)
        }
        // With orval's `axios` client, what the code calls is a function that makes the functions, as
        // `getShips()`, even when an operation has the same name.
        _ if client.factory != made => None,
        _ => orval_fits(name, operation),
    }
}

/// Whether a name that fits no operation is still a function that the tool names after one, so that
/// the code calls an operation that the contract does not have. The other names of a client, as its
/// classes and the code that sends its calls, say nothing.
pub fn names_operation(client: &Client, call: &str) -> bool {
    let (maker, made, name) = parts(call);
    match client.tool {
        HEY_API => match maker {
            Some(class) => !made && class.ends_with("Service"),
            None => !name.starts_with("create") && name != "client" && name.starts_with(|c: char| c.is_ascii_lowercase()),
        },
        GENERATOR => maker.is_some_and(|m| m.ends_with("Api")),
        _ => client.factory == made,
    }
}

/// The parts of a name that the code calls: what gives the function, whether that is the result of a
/// call, and the function, as `ShipsApi`, yes and `readShip` for `ShipsApi().readShip`
fn parts(call: &str) -> (Option<&str>, bool, &str) {
    match (call.split_once("()."), call.split_once('.')) {
        (Some((maker, name)), _) => (Some(maker), true, name),
        (None, Some((class, name))) => (Some(class), false, name),
        (None, None) => (None, false, call),
    }
}

fn plain(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// orval's settings, in JavaScript or TypeScript
pub fn is_orval(name: &str) -> bool {
    name.strip_prefix("orval.config.").is_some_and(is_script)
}

/// hey-api's settings, in JavaScript or TypeScript
pub fn is_hey_api(name: &str) -> bool {
    name.strip_prefix("openapi-ts.config.").is_some_and(is_script)
}

fn is_script(ending: &str) -> bool {
    matches!(ending, "ts" | "js" | "mjs" | "cjs" | "mts" | "cts")
}

/// The clients that a file of settings makes, by the name of the file, with their contract and their
/// output as the settings write them. Their file and the contract's file are for the caller to fill in.
/// Nothing for a file that is no settings of a tool that CodeMozo knows.
pub fn read(name: &str, source: &str) -> Vec<Client> {
    match name {
        "package.json" => read_scripts(source),
        "openapitools.json" => read_generators(source),
        _ if is_orval(name) => read_orval(source),
        _ if is_hey_api(name) => read_hey_api(source),
        _ => Vec::new(),
    }
}

/// Whether a file with this name may be the settings of a tool that writes clients
pub fn is_settings(name: &str) -> bool {
    matches!(name, "package.json" | "openapitools.json") || is_orval(name) || is_hey_api(name)
}

/// The clients that hey-api's settings make. `input` is the contract and `output` the folder of the
/// client, each as text or as an object with a `path`.
fn read_hey_api(source: &str) -> Vec<Client> {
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
        let path = |node: Node| text(node, source).or_else(|| value(node, "path", source).and_then(|t| text(t, source)));
        let Some(output) = path(output) else { continue };
        // A contract that the settings read or change themselves is not a file that they name.
        let contract = path(input).unwrap_or_else(|| "://".to_string());
        // Settings that name the functions themselves, or that drop the names of the contract
        let renames = ["methodNameBuilder", "methodName", "nameBuilder"].iter().any(|key| has_key(object, key, source));
        let unnamed = value_anywhere(object, "operationId", source).is_some_and(|v| v.kind() == "false");
        out.push(Client {
            tool: HEY_API,
            file: String::new(),
            line: object.start_position().row as Line + 1,
            output,
            contract,
            found: None,
            by_tags: false,
            factory: false,
            writes: if renames || unnamed { Writes::Renamed } else { Writes::Calls },
        });
    }
    out
}

/// The clients that the scripts of a `package.json` make: a script that runs openapi-generator, as
/// `openapi-generator-cli generate -i ../ships-api/openapi.yaml -g typescript-axios -o src/ships`, or
/// hey-api with its contract and its folder, as `openapi-ts -i ./openapi.json -o src/client`
fn read_scripts(source: &str) -> Vec<Client> {
    if !source.contains("openapi-generator") && !source.contains("openapi-ts") {
        return Vec::new();
    }
    let Ok(serde_json::Value::Object(package)) = serde_json::from_str(source) else { return Vec::new() };
    let Some(serde_json::Value::Object(scripts)) = package.get("scripts") else { return Vec::new() };
    let mut out = Vec::new();
    for (name, script) in scripts {
        let Some(script) = script.as_str() else { continue };
        for words in crate::format::shell::programs(script) {
            // The program can come after `npx` or `pnpm exec`.
            let Some(at) = words.iter().take(4).position(|w| is_generator(w) || w == "openapi-ts") else { continue };
            let tool = if words[at] == "openapi-ts" { HEY_API } else { GENERATOR };
            let option = |names: &[&str]| -> Option<&str> {
                let rest = &words[at + 1..];
                rest.iter().position(|w| names.contains(&w.as_str())).and_then(|i| rest.get(i + 1)).map(String::as_str).filter(|w| !w.is_empty())
            };
            let (contract, output) = match tool {
                GENERATOR if words.get(at + 1).is_some_and(|w| w == "generate") => (option(&["-i", "--input-spec"]), option(&["-o", "--output"])),
                HEY_API => (option(&["-i", "--input"]), option(&["-o", "--output"])),
                _ => continue,
            };
            let generator = option(&["-g", "--generator-name"]);
            if tool == GENERATOR && !generator.is_some_and(writes_calls) {
                continue;
            }
            let (Some(contract), Some(output)) = (contract, output) else { continue };
            let line = line_of(source, name);
            out.push(Client { tool, file: String::new(), line, output: output.into(), contract: contract.into(), found: None, by_tags: false, factory: false, writes: Writes::Calls });
        }
    }
    out
}

/// The clients of `openapitools.json`: each generator of `generator-cli.generators` with its
/// `generatorName`, `inputSpec` and `output`
fn read_generators(source: &str) -> Vec<Client> {
    let Ok(top) = serde_json::from_str::<serde_json::Value>(source) else { return Vec::new() };
    let Some(generators) = top.pointer("/generator-cli/generators").and_then(|g| g.as_object()) else { return Vec::new() };
    let mut out = Vec::new();
    for (name, generator) in generators {
        let text = |key: &str| generator.get(key).and_then(|v| v.as_str()).filter(|v| !v.contains(['#', '$', '*']));
        let (Some(kind), Some(contract), Some(output)) = (text("generatorName"), text("inputSpec"), text("output")) else { continue };
        if !writes_calls(kind) {
            continue;
        }
        let line = line_of(source, name);
        out.push(Client { tool: GENERATOR, file: String::new(), line, output: output.into(), contract: contract.into(), found: None, by_tags: false, factory: false, writes: Writes::Calls });
    }
    out
}

/// openapi-generator's own program, as npm installs it or as Homebrew does
fn is_generator(word: &str) -> bool {
    matches!(word.rsplit('/').next().unwrap_or(word), "openapi-generator-cli" | "openapi-generator")
}

/// The generators whose clients TypeScript code calls, and whose names CodeMozo knows
fn writes_calls(generator: &str) -> bool {
    matches!(generator, "typescript-axios" | "typescript-fetch")
}

/// The line of a key of a JSON file, as `"api:ships"`: the first one that has it. 1 when none has.
fn line_of(source: &str, key: &str) -> Line {
    let key = format!("\"{key}\"");
    source.lines().position(|l| l.trim_start().starts_with(&key)).map_or(1, |at| at as Line + 1)
}

/// The clients that orval's settings make, with their contract and their output as the settings write
/// them. Their file and the contract's file are for the caller to fill in.
pub fn read_orval(source: &str) -> Vec<Client> {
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
        let (Some(contract), Some(mut output_path)) = (contract, target) else { continue };
        // The files go in the workspace, when the settings give one.
        if let Some(workspace) = value(output, "workspace", source).and_then(|w| text(w, source)) {
            output_path = format!("{}/{output_path}", workspace.trim_end_matches('/'));
        }
        let client = value(output, "client", source).and_then(|c| text(c, source));
        let mode = value(output, "mode", source).and_then(|c| text(c, source));
        // A client that only checks values, as `zod`, or that serves the calls, as `hono`, sends none.
        let writes = match client.as_deref() {
            Some("zod" | "hono" | "mcp") => Writes::Other,
            _ if has_key(output, "operationName", source) || has_key(input, "transformer", source) => Writes::Renamed,
            _ => Writes::Calls,
        };
        out.push(Client {
            tool: ORVAL,
            file: String::new(),
            line: object.parent().unwrap_or(object).start_position().row as Line + 1,
            output: output_path,
            contract,
            found: None,
            by_tags: matches!(mode.as_deref(), Some("tags" | "tags-split")),
            factory: client.as_deref() == Some("axios"),
            writes,
        });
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

/// The value of a key anywhere in the object
fn value_anywhere<'t>(node: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    if node.kind() == "pair" && node.child_by_field_name("key").is_some_and(|k| key_name(k, source) == key) {
        return node.child_by_field_name("value");
    }
    let children: Vec<Node> = node.named_children(&mut node.walk()).collect();
    children.into_iter().find_map(|child| value_anywhere(child, key, source))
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

    fn read(source: &str) -> Vec<(String, String, Line, bool, Writes)> {
        read_orval(source).into_iter().map(|c| (c.contract, c.output, c.line, c.by_tags, c.writes)).collect()
    }

    #[test]
    fn reads_each_client_of_orval() {
        let source = "import { defineConfig } from 'orval';\n\nexport default defineConfig({\n  ships: {\n    \
            input: '../ships-api/openapi.yaml',\n    output: { target: './src/api/ships.ts', client: 'react-query', mode: 'tags-split' },\n  },\n  \
            berths: {\n    input: { target: \"./berths.json\" },\n    output: `src/api/berths.ts`,\n  },\n});\n";
        assert_eq!(read(source), [
            ("../ships-api/openapi.yaml".into(), "./src/api/ships.ts".into(), 4, true, Writes::Calls),
            ("./berths.json".into(), "src/api/berths.ts".into(), 8, false, Writes::Calls),
        ]);
    }

    #[test]
    fn knows_other_names_and_clients_that_send_nothing() {
        let source = "module.exports = {\n  ships: {\n    input: './ships.yaml',\n    output: {\n      target: './src/ships.ts',\n      \
            override: { operationName: (op) => op.summary },\n    },\n  },\n  checks: { input: './ships.yaml', output: { target: './src/zod.ts', client: 'zod' } },\n};\n";
        let writes: Vec<Writes> = read(source).into_iter().map(|c| c.4).collect();
        assert_eq!(writes, [Writes::Renamed, Writes::Other]);
    }

    #[test]
    fn a_client_writes_its_file_in_its_workspace() {
        let source = "module.exports = {\n  ships: {\n    input: './ships.yaml',\n    \
            output: { workspace: './src/api/ships', target: './ships-api.ts', mode: 'tags-split' },\n  },\n};\n";
        assert_eq!(read(source)[0].1, "./src/api/ships/./ships-api.ts");
    }

    #[test]
    fn orval_names_its_functions_after_the_operation() {
        let ship = orval_operation(Some("read_ship"), "GET", "/ships/{shipId}");
        for name in ["readShip", "useReadShip", "useReadShipSuspenseInfinite", "getReadShipQueryOptions", "prefetchReadShipQuery"] {
            assert_eq!(orval_fits(name, &ship), Some(true), "{name}");
        }
        for name in ["getReadShipQueryKey", "getReadShipUrl", "getReadShipMockHandler"] {
            assert_eq!(orval_fits(name, &ship), Some(false), "{name}");
        }
        for name in ["useReadShips", "readShipLog", "getReadShip"] {
            assert_eq!(orval_fits(name, &ship), None, "{name}");
        }
        // Without a name, orval names an operation after its method and its path.
        assert_eq!(orval_fits("useGetShipsShipId", &orval_operation(None, "GET", "/ships/{shipId}")), Some(true));
    }

    #[test]
    fn reads_the_clients_of_hey_api() {
        let source = "import { defineConfig } from '@hey-api/openapi-ts';\n\nexport default defineConfig([\n  {\n    input: '../ships-api/openapi.yaml',\n    \
            output: { path: 'src/client' },\n    plugins: ['@hey-api/client-fetch'],\n  },\n  {\n    input: { path: './berths.json' },\n    output: 'src/berths',\n    \
            plugins: [{ name: '@hey-api/sdk', methodNameBuilder: (operation) => operation.summary }],\n  },\n  { input: ships, output: 'src/ships' },\n]);\n";
        let clients: Vec<(String, String, Line, Writes)> = super::read("openapi-ts.config.ts", source).into_iter().map(|c| (c.contract, c.output, c.line, c.writes)).collect();
        assert_eq!(clients, [
            ("../ships-api/openapi.yaml".into(), "src/client".into(), 4, Writes::Calls),
            ("./berths.json".into(), "src/berths".into(), 9, Writes::Renamed),
            // A contract that the settings hold in a name is not a file that they name.
            ("://".into(), "src/ships".into(), 14, Writes::Calls),
        ]);
    }

    #[test]
    fn reads_the_clients_that_scripts_and_openapitools_make() {
        let source = "{\n  \"name\": \"deck\",\n  \"scripts\": {\n    \"build\": \"vite build\",\n    \
            \"api\": \"npx @openapitools/openapi-generator-cli generate -i ../ships-api/openapi.yaml -g typescript-axios -o src/ships\",\n    \
            \"api:py\": \"openapi-generator-cli generate -i ./ships.yaml -g python -o clients/python\",\n    \
            \"api:env\": \"openapi-generator generate -i $SHIPS -g typescript-fetch -o src/env\",\n    \
            \"sdk\": \"openapi-ts --input ./berths.json --output src/berths\"\n  }\n}\n";
        let clients: Vec<(&str, String, String, Line)> = super::read("package.json", source).into_iter().map(|c| (c.tool, c.contract, c.output, c.line)).collect();
        assert_eq!(clients, [
            (GENERATOR, "../ships-api/openapi.yaml".into(), "src/ships".into(), 5),
            (HEY_API, "./berths.json".into(), "src/berths".into(), 8),
        ]);
        let source = "{\n  \"generator-cli\": {\n    \"version\": \"7.0.0\",\n    \"generators\": {\n      \"ships\": {\n        \
            \"generatorName\": \"typescript-fetch\",\n        \"inputSpec\": \"ships.yaml\",\n        \"output\": \"src/ships\"\n      },\n      \
            \"docs\": { \"generatorName\": \"html2\", \"inputSpec\": \"ships.yaml\", \"output\": \"docs\" }\n    }\n  }\n}\n";
        let clients: Vec<(String, String, Line)> = super::read("openapitools.json", source).into_iter().map(|c| (c.contract, c.output, c.line)).collect();
        assert_eq!(clients, [("ships.yaml".into(), "src/ships".into(), 5)]);
        assert!(super::read("ships.json", source).is_empty());
    }

    #[test]
    fn each_tool_names_its_functions_in_its_own_way() {
        let client = |tool: &'static str| Client {
            tool,
            file: String::new(),
            line: 1,
            output: String::new(),
            contract: String::new(),
            found: None,
            by_tags: false,
            factory: false,
            writes: Writes::Calls,
        };
        let ship = orval_operation(Some("read_ship"), "GET", "/ships/{shipId}");
        let generator = client(GENERATOR);
        for name in ["ShipsApi().readShip", "ShipsApi().readShipRaw", "ShipsApi.readShip", "ShipsApiFactory().readShip"] {
            assert_eq!(fits(&generator, name, &ship), Some(true), "{name}");
        }
        // A class is no call, and the parts that only put a call together send none.
        for name in ["ShipsApi", "readShip", "ShipsApiFp().readShip", "ShipsApi().readShips", "Configuration"] {
            assert_eq!(fits(&generator, name, &ship), None, "{name}");
        }
        assert!(names_operation(&generator, "ShipsApi().readAnchor") && !names_operation(&generator, "ShipsApi"));
        let hey_api = client(HEY_API);
        for name in ["readShip", "ShipsService.readShip", "readShipOptions", "readShipMutation"] {
            assert_eq!(fits(&hey_api, name, &ship), Some(true), "{name}");
        }
        assert_eq!(fits(&hey_api, "readShipQueryKey", &ship), Some(false));
        assert_eq!(fits(&hey_api, "readShipLog", &ship), None);
        assert!(names_operation(&hey_api, "readAnchor") && names_operation(&hey_api, "ShipsService.readAnchor"));
        assert!(!names_operation(&hey_api, "createClient") && !names_operation(&hey_api, "client.setConfig"));
        // orval's functions are called by their name alone, or on what the function of its axios client gives.
        assert_eq!(fits(&client(ORVAL), "useReadShip", &ship), Some(true));
        assert_eq!(fits(&client(ORVAL), "getShips().readShip", &ship), None);
        assert_eq!(fits(&Client { factory: true, ..client(ORVAL) }, "getShips().readShip", &ship), Some(true));
    }

    #[test]
    fn a_client_writes_its_file_the_files_beside_it_and_by_tags_its_folder() {
        let mut client = Client {
            tool: ORVAL,
            file: "orval.config.ts".into(),
            line: 1,
            output: "src/api/ships".into(),
            contract: String::new(),
            found: None,
            by_tags: false,
            factory: false,
            writes: Writes::Calls,
        };
        for path in ["src/api/ships", "src/api/ships.schemas", "src/api/ships/model"] {
            assert_eq!(client.writes_at(path), Some(13), "{path}");
        }
        for path in ["src/api/berths/berths", "src/api", "src/apis", "ships"] {
            assert_eq!(client.writes_at(path), None, "{path}");
        }
        client.by_tags = true;
        for path in ["src/api/berths/berths", "src/api"] {
            assert_eq!(client.writes_at(path), Some(7), "{path}");
        }
        // A folder for each tag beside the settings would be every file of the app: only the file is known.
        client.file = "web/orval.config.ts".into();
        client.output = "web/ships".into();
        assert_eq!(client.writes_at("web/ships"), Some(9));
        assert_eq!(client.writes_at("web/src/berths"), None);
    }
}
