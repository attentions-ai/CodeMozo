//! GraphQL: a schema says which fields a service answers, and a document asks for some of them.
//!
//! A schema file holds types with fields, as `type Ship { name: String }`. The fields of `Query`,
//! `Mutation` and `Subscription` are the calls that the service answers. A document, as
//! `query ShipList { ships { name } }`, picks fields of the schema, and a `fragment` picks fields of
//! one type. One file can hold both. `graphql.rs` links the code and the documents to the schema.

use super::{Ask, Config, Field, Pick, Shape, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "GraphQL", claims, read, home: super::folder, largest: 4 << 20 };

fn claims(name: &str) -> bool {
    name.ends_with(".graphql") || name.ends_with(".graphqls") || name.ends_with(".gql")
}

/// The types whose fields are calls
pub const ROOTS: [&str; 3] = ["Query", "Mutation", "Subscription"];

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_graphql::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let text = |n: Node| n.utf8_text(source.as_bytes()).unwrap_or_default().to_string();
    let mut shapes: Vec<Shape> = Vec::new();
    let mut asks = Vec::new();
    let mut todo = vec![tree.root_node()];
    while let Some(node) = todo.pop() {
        match node.kind() {
            // `extend type Ship` adds fields to the type.
            "object_type_definition" | "interface_type_definition" | "input_object_type_definition" | "object_type_extension" | "interface_type_extension" | "input_object_type_extension" => {
                // A description can be written before the name: the line is the line of the name.
                let Some(named_at) = child(node, "name") else { continue };
                let name = text(named_at);
                let list = child(node, "fields_definition").or_else(|| child(node, "input_fields_definition"));
                let field = |f: Node| {
                    let gives = child(f, "type").and_then(named).map(text);
                    child(f, "name").map(|n| Field { name: text(n), line: line(n), wire: None, gives })
                };
                let fields: Vec<Field> = list.map_or(Vec::new(), |l| l.named_children(&mut l.walk()).filter_map(field).collect());
                match shapes.iter_mut().find(|s| s.name == name) {
                    Some(shape) => shape.fields.extend(fields),
                    None => shapes.push(Shape { calls: ROOTS.contains(&name.as_str()), name, line: line(named_at), fields, sets: Vec::new() }),
                }
            }
            "operation_definition" => {
                let kind = child(node, "operation_type").map_or("query".to_string(), text);
                let on = ROOTS.iter().find(|r| r.to_lowercase() == kind).map_or(String::new(), |r| r.to_string());
                let name = child(node, "name").map_or(kind.clone(), |n| format!("{kind} {}", text(n)));
                let picks = child(node, "selection_set").map_or(Vec::new(), |set| picks(set, None, &text));
                asks.push(Ask { name, line: line(node), on, picks });
            }
            "fragment_definition" => {
                let name = child(node, "fragment_name").map(text).unwrap_or_default();
                let Some(on) = child(node, "type_condition").and_then(named).map(text) else { continue };
                let picks = child(node, "selection_set").map_or(Vec::new(), |set| picks(set, None, &text));
                asks.push(Ask { name: format!("fragment {name}"), line: line(node), on, picks });
            }
            // The last one is taken first, so they are read in the order of the file.
            _ => todo.extend(node.named_children(&mut node.walk()).collect::<Vec<_>>().into_iter().rev()),
        }
    }
    shapes.sort_by_key(|s| s.line);
    asks.sort_by_key(|a| a.line);
    Config { shapes, asks, ..Config::default() }
}

fn line(node: Node) -> Line {
    node.start_position().row as Line + 1
}

fn child<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    node.named_children(&mut node.walk()).find(|n| n.kind() == kind)
}

/// The name inside a type, as `Ship` in `[Ship!]!`
fn named(node: Node) -> Option<Node> {
    if node.kind() == "named_type" {
        return child(node, "name");
    }
    node.named_children(&mut node.walk()).find_map(named)
}

/// The fields that a `{ ... }` picks. Those inside `... on Ship { }` are of the type `Ship`.
fn picks(set: Node, on: Option<&str>, text: &dyn Fn(Node) -> String) -> Vec<Pick> {
    let mut out = Vec::new();
    for selection in set.named_children(&mut set.walk()) {
        let Some(part) = selection.named_child(0) else { continue };
        let inside = child(part, "selection_set");
        match part.kind() {
            "field" => {
                // `first: ships` asks for `ships` by another name: the name of the field is the last one.
                let Some(name) = part.named_children(&mut part.walk()).filter(|n| n.kind() == "name").last().map(text) else { continue };
                let picks = inside.map_or(Vec::new(), |set| picks(set, None, text));
                out.push(Pick { name, line: line(part), on: on.map(str::to_string), picks });
            }
            "inline_fragment" => {
                let of = child(part, "type_condition").and_then(named).map(text);
                out.extend(inside.map_or(Vec::new(), |set| picks(set, of.as_deref().or(on), text)));
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_types_of_a_schema() {
        let text = "type Query {\n  flags(first: Int): [Flag!]!\n  flag(id: ID!): Flag\n}\ntype Flag implements Node @key(fields: \"id\") {\n  id: ID!\n  mast: Mast\n}\ninterface Node { id: ID! }\ninput FlagInput { colour: String }\nextend type Query {\n  masts: [Mast]\n}\nenum Tone { LOW }\nunion Any = Flag | Mast\nscalar Date\n";
        let config = read(text);
        let seen: Vec<(&str, Line, bool, Vec<(&str, Line, Option<&str>)>)> =
            config.shapes.iter().map(|s| (s.name.as_str(), s.line, s.calls, s.fields.iter().map(|f| (f.name.as_str(), f.line, f.gives.as_deref())).collect())).collect();
        assert_eq!(
            seen,
            [
                ("Query", 1, true, vec![("flags", 2, Some("Flag")), ("flag", 3, Some("Flag")), ("masts", 12, Some("Mast"))]),
                ("Flag", 5, false, vec![("id", 6, Some("ID")), ("mast", 7, Some("Mast"))]),
                ("Node", 9, false, vec![("id", 9, Some("ID"))]),
                ("FlagInput", 10, false, vec![("colour", 10, Some("String"))]),
            ]
        );
        assert!(config.asks.is_empty());
        let described = read("\"\"\"\nA mast\n\"\"\"\ntype Mast {\n  \" how high \"\n  height: Int\n}\n").shapes;
        assert_eq!((described[0].line, described[0].fields[0].line), (4, 6));
        assert_eq!(read("# nothing\n"), Config::default());
    }

    #[test]
    fn reads_the_fields_that_a_document_picks() {
        let text = "query FlagList($n: Int) {\n  flags(first: $n) {\n    id\n    ... on Flag {\n      colour\n    }\n    ...Parts\n  }\n  first: flag(id: 1) { id }\n}\nfragment Parts on Flag { mast { height } }\nmutation { raiseFlag(input: {colour: \"red\"}) { id } }\n{ masts { height } }\n";
        let asks = read(text).asks;
        fn flat(picks: &[Pick], depth: usize, out: &mut Vec<(usize, String, Line, Option<String>)>) {
            for p in picks {
                out.push((depth, p.name.clone(), p.line, p.on.clone()));
                flat(&p.picks, depth + 1, out);
            }
        }
        let seen: Vec<(&str, &str, Line, Vec<(usize, String, Line, Option<String>)>)> = asks
            .iter()
            .map(|a| {
                let mut out = Vec::new();
                flat(&a.picks, 0, &mut out);
                (a.name.as_str(), a.on.as_str(), a.line, out)
            })
            .collect();
        let pick = |depth, name: &str, line, on: Option<&str>| (depth, name.to_string(), line, on.map(str::to_string));
        assert_eq!(
            seen,
            [
                ("query FlagList", "Query", 1, vec![pick(0, "flags", 2, None), pick(1, "id", 3, None), pick(1, "colour", 5, Some("Flag")), pick(0, "flag", 9, None), pick(1, "id", 9, None)]),
                ("fragment Parts", "Flag", 11, vec![pick(0, "mast", 11, None), pick(1, "height", 11, None)]),
                ("mutation", "Mutation", 12, vec![pick(0, "raiseFlag", 12, None), pick(1, "id", 12, None)]),
                ("query", "Query", 13, vec![pick(0, "masts", 13, None), pick(1, "height", 13, None)]),
            ]
        );
    }
}
