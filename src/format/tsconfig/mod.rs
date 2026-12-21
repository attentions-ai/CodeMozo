//! `tsconfig.json`: how TypeScript builds a package. `outDir` is the folder that the build writes,
//! and `rootDir` the folder of the source that it is made from: `dist/main.js` comes from
//! `src/main.ts`. A command names the file that is built, and the code holds its source.

use super::{Config, Made, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "tsconfig.json", claims, read, home: super::folder, largest: super::LARGEST };

/// `tsconfig.json`, and the others of a package, as `tsconfig.build.json`
fn claims(name: &str) -> bool {
    name.starts_with("tsconfig") && name.ends_with(".json")
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_json::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let root = tree.root_node();
    let Some(file) = root.named_children(&mut root.walk()).find(|n| n.kind() == "object") else { return Config::default() };
    let Some((_, options)) = texts_or_objects(file, source).into_iter().find(|(key, _)| key == "compilerOptions") else { return Config::default() };
    let text_of = |key: &str| {
        let (_, value) = texts_or_objects(options, source).into_iter().find(|(k, _)| k == key)?;
        (value.kind() == "string").then(|| (text(value, source), value.start_position().row as Line + 1))
    };
    // Without `rootDir` the build works the folder out from the files that it is given.
    let (Some((out, line)), Some((root, _))) = (text_of("outDir"), text_of("rootDir")) else { return Config::default() };
    if out.contains(['$', '*']) || root.contains(['$', '*']) {
        return Config::default();
    }
    Config { made: Some(Made { out, root, line }), ..Config::default() }
}

fn texts_or_objects<'a>(object: Node<'a>, source: &str) -> Vec<(String, Node<'a>)> {
    let pairs = object.named_children(&mut object.walk()).filter(|p| p.kind() == "pair").collect::<Vec<_>>();
    pairs.into_iter().filter_map(|pair| Some((text(pair.child_by_field_name("key")?, source), pair.child_by_field_name("value")?))).collect()
}

/// The words of a string, without its quotes
fn text(node: Node, source: &str) -> String {
    let text = node.utf8_text(source.as_bytes()).unwrap_or_default();
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_that_the_build_writes_and_its_source() {
        let text = "{\n  // how it is built\n  \"compilerOptions\": {\n    \"rootDir\": \"./src\",\n    \"outDir\": \"dist\",\n  },\n}\n";
        assert_eq!(read(text).made, Some(Made { out: "dist".into(), root: "./src".into(), line: 5 }));
        // Nothing says where the source is.
        assert_eq!(read("{ \"compilerOptions\": { \"outDir\": \"dist\" } }"), Config::default());
        assert!(claims("tsconfig.json") && claims("tsconfig.build.json") && !claims("package.json"));
    }
}
