//! Protocol Buffers: a contract that says which calls a service answers over gRPC, and what the
//! messages that go with them hold. Each `rpc` of a `service` is a call, as `GetShip` of
//! `ShipService`, and each `message` is a type with fields.
//!
//! The package of the file and the names of the service and the rpc make the name of the call between
//! the services, as `/harbor.v1.ShipService/GetShip`. `rpc.rs` links the code to it.

use super::{Config, Field, Shape, Spec};
use crate::facts::Line;
use tree_sitter::{Node, Parser};

pub static SPEC: Spec = Spec { name: "Protocol Buffers", claims, read, home: super::folder, largest: 1 << 20 };

fn claims(name: &str) -> bool {
    name.ends_with(".proto")
}

fn read(source: &str) -> Config {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_proto::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(source, None)) else {
        return Config::default();
    };
    let text = |n: Node| n.utf8_text(source.as_bytes()).unwrap_or_default().to_string();
    let root = tree.root_node();
    let tops: Vec<Node> = root.named_children(&mut root.walk()).collect();
    let package = tops.iter().find(|n| n.kind() == "package").and_then(|p| child(*p, "full_ident")).map(text);
    let mut shapes = Vec::new();
    for top in tops {
        match top.kind() {
            "service" => {
                let Some(name) = child(top, "service_name").map(text) else { continue };
                let space = package.as_ref().map_or(name.clone(), |p| format!("{p}.{name}"));
                let rpc = |r: Node| {
                    let rpc = child(r, "rpc_name").map(text)?;
                    Some(Field { wire: Some(format!("/{space}/{rpc}")), name: rpc, line: line(r), gives: None })
                };
                let fields = top.named_children(&mut top.walk()).filter(|n| n.kind() == "rpc").filter_map(rpc).collect();
                shapes.push(Shape { name, line: line(top), fields, calls: true, sets: Vec::new() });
            }
            "message" => message(top, "", &text, &mut shapes),
            _ => {}
        }
    }
    Config { shapes, ..Config::default() }
}

fn line(node: Node) -> Line {
    node.start_position().row as Line + 1
}

fn child<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    node.named_children(&mut node.walk()).find(|n| n.kind() == kind)
}

/// A message, and the messages written inside it, which have its name before their own
fn message(node: Node, outer: &str, text: &dyn Fn(Node) -> String, shapes: &mut Vec<Shape>) {
    let (Some(name), Some(body)) = (child(node, "message_name").map(text), child(node, "message_body")) else { return };
    let name = format!("{outer}{name}");
    let field = |f: Node| child(f, "identifier").map(|n| Field { name: text(n), line: line(f), wire: None, gives: None });
    let at = shapes.len();
    shapes.push(Shape { name: name.clone(), line: line(node), fields: Vec::new(), calls: false, sets: Vec::new() });
    let mut fields = Vec::new();
    let mut sets = Vec::new();
    for part in body.named_children(&mut body.walk()) {
        match part.kind() {
            "field" | "map_field" => fields.extend(field(part)),
            // The fields of a `oneof` are fields of the message.
            "oneof" => {
                sets.extend(child(part, "identifier").map(text));
                fields.extend(part.named_children(&mut part.walk()).filter(|n| n.kind() == "oneof_field").filter_map(field));
            }
            "message" => message(part, &format!("{name}."), text, shapes),
            _ => {}
        }
    }
    shapes[at].fields = fields;
    shapes[at].sets = sets;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_services_and_the_messages() {
        let text = "syntax = \"proto3\";\npackage harbor.bell.v1;\nimport \"other.proto\";\n\nservice BellService {\n  rpc RingBell(RingRequest) returns (stream harbor.bell.v1.Bell) {}\n  rpc ListBells(Empty) returns (Bell);\n}\n\nmessage Bell {\n  string bell_id = 1;\n  message Rope {\n    int32 length = 1;\n  }\n  oneof kind {\n    string brass = 3;\n  }\n  map<string, Rope> ropes = 5;\n  enum Tone { LOW = 0; }\n  optional Tone tone = 6;\n}\nenum Top { A = 0; }\n";
        let shapes = read(text).shapes;
        let seen: Vec<(&str, Line, bool, Vec<(&str, Line)>)> =
            shapes.iter().map(|s| (s.name.as_str(), s.line, s.calls, s.fields.iter().map(|f| (f.name.as_str(), f.line)).collect())).collect();
        assert_eq!(
            seen,
            [
                ("BellService", 5, true, vec![("RingBell", 6), ("ListBells", 7)]),
                ("Bell", 10, false, vec![("bell_id", 11), ("brass", 16), ("ropes", 18), ("tone", 20)]),
                ("Bell.Rope", 12, false, vec![("length", 13)]),
            ]
        );
        assert_eq!(shapes[1].sets, ["kind"]);
        assert_eq!(shapes[0].fields[0].wire.as_deref(), Some("/harbor.bell.v1.BellService/RingBell"));
        // A file with no package
        let wire = read("service Horn { rpc Blow(A) returns (A); }").shapes[0].fields[0].wire.clone();
        assert_eq!(wire.as_deref(), Some("/Horn/Blow"));
        assert_eq!(read("syntax = \"proto3\";\n"), Config::default());
    }
}
