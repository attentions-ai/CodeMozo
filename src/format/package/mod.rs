//! `package.json`: the commands of a package of JavaScript. Each script of `scripts` is a line of
//! the shell that runs in the folder of the file, as `"start": "node server.js"`, and each command
//! of `bin` is a file that the package installs as a program. A script that runs another script,
//! as `npm run start`, starts what that one starts.

use super::{Command, Config, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "package.json", claims, read, home: super::folder, largest: super::LARGEST };

fn claims(name: &str) -> bool {
    name == "package.json"
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_json::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let root = tree.root_node();
    let Some(package) = root.named_children(&mut root.walk()).find(|n| n.kind() == "object") else { return Config::default() };
    let scripts: Vec<(String, Line, String)> = pairs(package, source).into_iter().filter(|(key, ..)| key == "scripts").flat_map(|(.., value)| texts(value, source)).collect();
    let mut commands = Vec::new();
    for (name, line, _) in &scripts {
        let programs = programs(name, &scripts, &mut Vec::new());
        commands.push(Command { name: format!("scripts.{name}"), line: *line, programs, ..Command::default() });
    }
    for (_, line, bin) in pairs(package, source).into_iter().filter(|(key, ..)| key == "bin") {
        match bin.kind() {
            // `"bin": "./cli.js"` installs one command, with the name of the package.
            "string" => commands.push(Command { name: "bin".into(), line, programs: vec![vec![text(bin, source)]], ..Command::default() }),
            _ => commands.extend(texts(bin, source).into_iter().map(|(name, line, file)| Command {
                name: format!("bin.{name}"),
                line,
                programs: vec![vec![file]],
                ..Command::default()
            })),
        }
    }
    Config { commands, ..Config::default() }
}

/// The programs of a script. Where it runs another script of the file, as `npm run build` or
/// `yarn build`, the programs of that one take its place. `inside` holds the scripts that are being
/// read, because two scripts can run each other.
fn programs(name: &str, scripts: &[(String, Line, String)], inside: &mut Vec<String>) -> Vec<Vec<String>> {
    let Some((.., line)) = scripts.iter().find(|(n, ..)| n == name) else { return Vec::new() };
    inside.push(name.to_string());
    let mut out = Vec::new();
    for words in super::shell::programs(line) {
        let word = |i: usize| words.get(i).map(String::as_str).unwrap_or_default();
        let other = match (word(0), word(1)) {
            ("npm" | "pnpm" | "yarn" | "bun", "run" | "run-script") => word(2),
            ("yarn" | "pnpm", other) => other,
            _ => "",
        };
        match scripts.iter().any(|(n, ..)| n == other) {
            true if !inside.iter().any(|n| n == other) => out.extend(programs(other, scripts, inside)),
            true => {}
            false => out.push(words),
        }
    }
    inside.pop();
    out
}

/// Each key of an object, with its line and its value
fn pairs<'a>(object: Node<'a>, source: &str) -> Vec<(String, Line, Node<'a>)> {
    let pairs = object.named_children(&mut object.walk()).filter(|p| p.kind() == "pair").collect::<Vec<_>>();
    let one = |pair: Node<'a>| {
        let (key, value) = (pair.child_by_field_name("key")?, pair.child_by_field_name("value")?);
        Some((text(key, source), key.start_position().row as Line + 1, value))
    };
    pairs.into_iter().filter_map(one).collect()
}

/// Each key of an object whose value is a text, with its line. A key that starts with `//` is a
/// note for the reader.
fn texts(object: Node, source: &str) -> Vec<(String, Line, String)> {
    let texts = pairs(object, source).into_iter().filter(|(key, _, value)| value.kind() == "string" && !key.starts_with("//"));
    texts.map(|(key, line, value)| (key, line, text(value, source))).collect()
}

/// The words of a string, without its quotes
fn text(node: Node, source: &str) -> String {
    let text = node.utf8_text(source.as_bytes()).unwrap_or_default();
    let inside = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
    inside.replace("\\\"", "\"").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(source: &str) -> Vec<(String, Line, Vec<String>)> {
        read(source).commands.into_iter().map(|c| (c.name, c.line, c.programs.iter().map(|p| p.join(" ")).collect())).collect()
    }

    #[test]
    fn each_script_and_each_installed_command() {
        let text = "{\n  \"scripts\": {\n    \"start\": \"node server.js --port 80\",\n    \"// note\": \"not a script\"\n  },\n  \"bin\": { \"rope\": \"./bin/rope.js\" }\n}\n";
        let one = |name: &str, line, program: &str| (name.to_string(), line, vec![program.to_string()]);
        assert_eq!(commands(text), [one("scripts.start", 3, "node server.js --port 80"), one("bin.rope", 6, "./bin/rope.js")]);
        assert_eq!(commands("{\"bin\": \"cli.js\"}"), [one("bin", 1, "cli.js")]);
    }

    #[test]
    fn a_script_that_runs_another_starts_what_that_one_starts() {
        let text = r#"{"scripts": {"build": "tsc", "start": "npm run build && node dist/main.js", "dev": "yarn start", "a": "npm run b", "b": "pnpm a; echo \"hi\""}}"#;
        let got = commands(text);
        let of = |name: &str| got.iter().find(|(n, ..)| n == name).map(|(.., p)| p.clone()).unwrap();
        assert_eq!(of("scripts.start"), ["tsc", "node dist/main.js"]);
        assert_eq!(of("scripts.dev"), ["tsc", "node dist/main.js"]);
        // Two scripts that run each other end.
        assert_eq!(of("scripts.a"), ["echo hi"]);
    }

    #[test]
    fn only_package_json_is_its_own() {
        assert!(claims("package.json") && !claims("package-lock.json") && !claims("tsconfig.json"));
    }
}
