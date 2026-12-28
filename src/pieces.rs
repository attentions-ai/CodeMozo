//! A file cut into its statements, each with all the lines that belong to it: its decorators and
//! the comment directly above it. The map holds where a name is defined, and this says which
//! lines a person would copy to have that code whole.

use tree_sitter::{Language, Node, Parser};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Import,
    /// A class, and in TypeScript an interface, an enum or a type as well
    Class,
    /// A function, a method, a constructor, or a name that holds a function
    Function,
    /// Any other name that is given a value or a type
    Field,
    Other,
}

#[derive(Debug, Clone)]
pub struct Statement {
    pub kind: Kind,
    /// The plain name, as `addRemark`. None for an import or a bare call.
    pub name: Option<String>,
    /// The first line, with the decorators and the comment that belong to it, from 1
    pub first: u32,
    pub last: u32,
    /// Of a class: its members
    pub members: Vec<Statement>,
}

pub struct Cut {
    pub statements: Vec<Statement>,
    /// Every line of the file was understood
    pub clean: bool,
}

/// Cuts a file. None for a language that is not read yet.
pub fn cut(path: &str, source: &str) -> Option<Cut> {
    let language = match path.rsplit_once('.')?.1 {
        "py" => Language::new(tree_sitter_python::LANGUAGE),
        "ts" => Language::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT),
        "tsx" => Language::new(tree_sitter_typescript::LANGUAGE_TSX),
        _ => return None,
    };
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    let tree = parser.parse(source, None)?;
    let root = tree.root_node();
    let mut statements = Vec::new();
    join(children(root), source, false, &mut statements);
    Some(Cut { statements, clean: !root.has_error() })
}

fn children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn first_line(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

/// The last line that has something of the node. A node that ends at the start of a line ends on
/// the line before.
fn last_line(node: Node) -> u32 {
    let end = node.end_position();
    (end.row as u32 + u32::from(end.column > 0)).max(first_line(node))
}

/// Gives each statement the decorators and the comment that stand before it
fn join(nodes: Vec<Node>, source: &str, member: bool, out: &mut Vec<Statement>) {
    // The lines that wait for their statement, and whether a decorator is among them
    let mut before: Option<(u32, u32, bool)> = None;
    for node in nodes {
        let (first, last) = (first_line(node), last_line(node));
        match node.kind() {
            "comment" => {
                // A comment after something on the same line belongs to that.
                let line = source[..node.start_byte()].rsplit('\n').next().unwrap_or("");
                if !line.trim().is_empty() {
                    continue;
                }
                before = match before {
                    Some((from, to, marked)) if marked || first <= to + 1 => Some((from, last, marked)),
                    _ => Some((first, last, false)),
                };
            }
            "decorator" => {
                let from = before.filter(|(_, to, marked)| *marked || first <= to + 1).map_or(first, |b| b.0);
                before = Some((from, last, true));
            }
            // What is inside a broken part is still worth its statements.
            "ERROR" => {
                before = None;
                join(children(node).into_iter().filter(|n| !matches!(said(*n, source, member).0, Kind::Other)).collect(), source, member, out);
            }
            "empty_statement" => {}
            _ => {
                let from = before.take().filter(|(_, to, marked)| *marked || first <= to + 1).map_or(first, |b| b.0);
                let (kind, name, class) = said(node, source, member);
                let mut members = Vec::new();
                if let Some(class) = class {
                    join(inside(class), source, true, &mut members);
                }
                out.push(Statement { kind, name, first: from, last, members });
            }
        }
    }
}

/// The nodes in the body of a class. A comment before the first member may stand outside the body.
fn inside(class: Node) -> Vec<Node> {
    let body = class.child_by_field_name("body").or_else(|| class.child_by_field_name("value"));
    let Some(body) = body.filter(|b| matches!(b.kind(), "block" | "class_body" | "interface_body" | "object_type" | "enum_body")) else {
        return Vec::new();
    };
    let mut nodes: Vec<Node> = children(class).into_iter().filter(|n| n.kind() == "comment").collect();
    nodes.extend(children(body));
    nodes
}

/// What a node is, its name, and the class whose members it holds
fn said<'t>(node: Node<'t>, source: &str, member: bool) -> (Kind, Option<String>, Option<Node<'t>>) {
    let text = |n: Node| source.get(n.byte_range()).map(str::to_string);
    let named = |field: &str| node.child_by_field_name(field).and_then(text);
    let holds = |value: Option<Node>| match value.map(|v| v.kind()) {
        Some("arrow_function" | "function_expression" | "generator_function" | "lambda") => Kind::Function,
        _ => Kind::Field,
    };
    match node.kind() {
        "import_statement" | "import_from_statement" | "future_import_statement" | "import_alias" => (Kind::Import, None, None),
        "decorated_definition" => match node.child_by_field_name("definition") {
            Some(inner) => said(inner, source, member),
            None => (Kind::Other, None, None),
        },
        "export_statement" => match node.child_by_field_name("declaration") {
            Some(inner) => said(inner, source, member),
            None if node.child_by_field_name("source").is_some() => (Kind::Import, None, None),
            None => (Kind::Other, None, None),
        },
        "ambient_declaration" => match node.named_child(0) {
            Some(inner) => said(inner, source, member),
            None => (Kind::Other, None, None),
        },
        "class_definition" | "class_declaration" | "abstract_class_declaration" | "interface_declaration" | "enum_declaration" | "type_alias_declaration" => {
            (Kind::Class, named("name"), Some(node))
        }
        "function_definition" | "function_declaration" | "generator_function_declaration" | "function_signature" | "method_definition"
        | "method_signature" | "abstract_method_signature" => (Kind::Function, named("name"), None),
        "public_field_definition" => (holds(node.child_by_field_name("value")), named("name"), None),
        "property_signature" | "enum_assignment" => (Kind::Field, named("name"), None),
        "property_identifier" if member => (Kind::Field, text(node), None),
        "lexical_declaration" | "variable_declaration" => {
            let first = children(node).into_iter().find(|n| n.kind() == "variable_declarator");
            let name = first.and_then(|d| d.child_by_field_name("name")).filter(|n| n.kind() == "identifier").and_then(text);
            let kind = if name.is_some() { holds(first.and_then(|d| d.child_by_field_name("value"))) } else { Kind::Other };
            (kind, name, None)
        }
        "expression_statement" => {
            let given = node.named_child(0).filter(|n| n.kind() == "assignment");
            let name = given.and_then(|a| a.child_by_field_name("left")).filter(|n| n.kind() == "identifier").and_then(text);
            let kind = if name.is_some() { holds(given.and_then(|a| a.child_by_field_name("right"))) } else { Kind::Other };
            (kind, name, None)
        }
        _ => (Kind::Other, None, None),
    }
}
