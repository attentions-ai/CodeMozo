//! Reads Swift with tree-sitter, into the same facts as Kotlin and Java.
//!
//! The linker finds Swift code by module, as it finds Java code by package:
//! - a module is the folder of a SwiftPM target, as `JettyKit` in `Sources/JettyKit/Jetty.swift`, or
//!   the folder that its `path:` names in `Package.swift`, or else the first folder of the file. Its files see each other's names without an import, and
//!   `import JettyKit` brings in its names elsewhere;
//! - a method gets `this` as its first parameter, and `self` is `this`. A `static` or `class` member
//!   is marked `classmethod`;
//! - `init` is the `constructor`. `super.init(...)` calls the parent's, and `self.init(...)` another
//!   of the same type;
//! - an `extension` is a part of its type, marked `methods`, as a Rust `impl` block is. Its members
//!   are marked `extension` and take the type as `this`, so that the members of an extension of a
//!   type that the code does not define, as `extension String`, are found too. Every type is
//!   `partial`, as in C#: the parts of a type in one module are one type. `extension Ship.Deck` is
//!   a part `Deck` inside a part `Ship`, so that it has the full name of its type;
//! - a property with code, as `var size: Int { area * 2 }`, is a `property`: a function of its type;
//! - a case of an enum is a field of the enum that holds one of its objects. A case that holds
//!   values, as `case tied(Boat, to: Post)`, is a class of the enum, as a Rust variant is: its fields
//!   `0` and `1` have the types of the values, and `case .tied(let boat, _)` takes them apart;
//! - `.low`, a member of a type that the code does not write there, is read as a member of the type
//!   that the code says is there: of the variable, of what the function gives back, of the other
//!   side of `==`, or of the value of a `switch`;
//! - a closure that names no parameters gets `$0`, `$1` and so on, as many as it uses.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use crate::lang::kotlin::FUNCTION_TYPE;
use anyhow::{Context, Result};
use std::cell::RefCell;
use tree_sitter::{Node, Parser};
use super::{Spec, large, one};

pub static SPEC: Spec = Spec {
    name: "Swift",
    claims: |name| name.ends_with(".swift"),
    skip: |path, file| is_manifest(path) || large(file),
    read: |source, cx| one(read(source, &module_of(cx.path, cx.repo, cx.swift_targets))),
    builtin: |name| BUILTINS.contains(&name),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    space_variables: true,
    members_bare: true,
    classes_in_parts: true,
    partial_classes: true,
    extensions: true,
    declares: true,
    methods: Some(method),
    ..Spec::DEFAULT
};

/// Whether a file describes a package for SwiftPM, as `Package.swift`. It says how to build the code
/// and is no part of it.
fn is_manifest(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "Package.swift" || name.starts_with("Package@swift")
}

/// The module of a file: the SwiftPM target whose `path:` names a folder that holds it, as
/// `JettyCleats` for `Sources/Cleats/Cleat.swift`; else the folder of its target, as `JettyKit` in
/// `Sources/JettyKit/Jetty.swift`, or else its first folder, or else the repository
pub fn module_of(path: &str, repo: &str, targets: &[(String, String)]) -> String {
    let holds = |folder: &str| folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    if let Some((_, name)) = targets.iter().filter(|(folder, _)| holds(folder)).max_by_key(|(folder, _)| folder.len()) {
        return name.clone();
    }
    let parts: Vec<&str> = path.split('/').collect();
    let folders = &parts[..parts.len().saturating_sub(1)];
    let target = folders.iter().position(|f| matches!(*f, "Sources" | "Tests")).and_then(|at| folders.get(at + 1));
    match (target, folders.first()) {
        (Some(module), _) | (None, Some(module)) => module.to_string(),
        (None, None) => repo.to_string(),
    }
}

pub fn read(source: &str, module: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_swift::LANGUAGE.into())?;
    let plain = blank(source);
    let source = plain.as_str();
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, generics: RefCell::default(), types: RefCell::default(), returns: RefCell::default() };
    let mut imports = Vec::new();
    let mut body = Vec::new();
    for child in children(root) {
        match child.kind() {
            "import_declaration" => imports.extend(reader.import(child)),
            _ => reader.declaration(child, Place::Top, &mut body),
        }
    }
    let mut spaces = Vec::new();
    for stmt in &body {
        for name in top_names(stmt) {
            spaces.push((name, module.to_string(), 0));
        }
    }
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    // An extension is listed too, though it declares no name: then only files that import its
    // module call its methods.
    for stmt in &body {
        if let Stmt::Class(c) = stmt
            && c.decorators.iter().any(|d| is_name(d, "methods"))
        {
            spaces.push((c.name.clone(), module.to_string(), 0));
        }
    }
    let mut out = Vec::new();
    // The names of the file's own module come first: they hide those of an import.
    out.push(Stmt::From { dotted: module.to_string(), up: 0, names: Vec::new(), all: true, line: 1 });
    out.extend(imports);
    out.extend(body);
    Ok(Module {
        doc: None,
        body: out,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        ..Module::default()
    })
}

/// The source with what the grammar does not know written in spaces, or as a word it knows of the
/// same length, so that every line and column stays. None of it names code: marks of ownership and
/// of concurrency, as `__owned`, `unsafe` and `nonisolated(unsafe)`, the attribute `@_lifetime(...)`,
/// the label of a second trailing closure, accessors as `unsafeAddress`, read as `get`, and `()` as
/// a value, written `0`.
fn blank(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let word_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let line_start = |i: usize| bytes[..i].iter().rev().take_while(|b| **b != b'\n').all(|b| *b == b' ' || *b == b'\t');
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        let starts_word = i == 0 || !(word_char(bytes[i - 1]) || matches!(bytes[i - 1], b'.' | b'@' | b'#'));
        // `@_lifetime(borrow self)`, `nonisolated(unsafe)`: a mark with words in parentheses
        let marked = [&b"@_lifetime("[..], b"nonisolated("].into_iter().find(|m| rest.starts_with(m) && (m[0] == b'@' || starts_word));
        if let Some(mark) = marked {
            let mut depth = 0;
            let mut end = i + mark.len() - 1;
            while end < bytes.len() {
                match bytes[end] {
                    b'(' => depth += 1,
                    b')' if depth == 1 => {
                        end += 1;
                        break;
                    }
                    b')' => depth -= 1,
                    _ => {}
                }
                end += 1;
            }
            out[i..end].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
            i = end;
            continue;
        }
        if starts_word {
            for word in [&b"__owned "[..], b"__shared ", b"__consuming ", b"@_inheritActorContext ", b"@_implicitSelfCapture "] {
                if rest.starts_with(word) {
                    out[i..i + word.len()].fill(b' ');
                }
            }
            // Before a value or a type, as `unsafe x`, but not as a name, as `let copy = x`
            for word in [&b"unsafe "[..], b"sending ", b"consume ", b"copy ", b"isolated "] {
                let next = bytes.get(i + word.len()).copied().unwrap_or(b' ');
                if rest.starts_with(word) && (word_char(next) || matches!(next, b'(' | b'[' | b'&' | b'.' | b'!')) {
                    out[i..i + word.len()].fill(b' ');
                }
            }
        }
        if line_start(i) {
            // `f { ... } label: { ... }`: the label of a second trailing closure
            let end = i + rest.iter().take_while(|b| word_char(**b)).count();
            let closed = bytes[..i].iter().rev().find(|b| !b.is_ascii_whitespace()) == Some(&b'}');
            if end > i && !bytes[i].is_ascii_digit() && closed && bytes[end..].starts_with(b": {") {
                out[i..=end].fill(b' ');
            }
            for (word, like) in [(&b"unsafeMutableAddress {"[..], &b"set"[..]), (b"unsafeAddress {", b"get"), (b"borrow {", b"get"), (b"mutate {", b"set")] {
                if rest.starts_with(word) {
                    out[i..i + word.len() - 2].fill(b' ');
                    out[i..i + like.len()].copy_from_slice(like);
                }
            }
        }
        // `()` as a value, as in `resume(returning: ())`, but not as the parameters of a function type
        if rest.starts_with(b"()") && i > 0 {
            let before = bytes[..i].iter().rev().find(|b| **b != b' ').copied();
            let after_word = bytes[..i].ends_with(b"return ") || bytes[..i].ends_with(b" in ");
            let next: Vec<u8> = bytes[i + 2..].iter().copied().skip_while(|b| *b == b' ').take(8).collect();
            let a_type = [&b"->"[..], b"async", b"throws", b"rethrows"].iter().any(|w| next.starts_with(w));
            if (matches!(before, Some(b':' | b'(' | b',' | b'=')) || after_word) && !a_type {
                out[i..i + 2].copy_from_slice(b"0 ");
            }
        }
        i += 1;
    }
    // Only ASCII is written, over ASCII: the text stays UTF-8.
    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

/// The names that a statement at the top of a file declares in its module. An extension declares
/// none: it adds to a type.
fn top_names(stmt: &Stmt) -> Vec<String> {
    match stmt {
        Stmt::Class(c) if !c.decorators.iter().any(|d| is_name(d, "methods")) => vec![c.name.clone()],
        Stmt::Function(f) => vec![f.name.clone()],
        Stmt::Assign { targets, .. } => targets.iter().flat_map(names_in).collect(),
        _ => Vec::new(),
    }
}

fn names_in(target: &Expr) -> Vec<String> {
    match &target.kind {
        ExprKind::Name(n) => vec![n.clone()],
        ExprKind::Tuple(parts) => parts.iter().flat_map(names_in).collect(),
        _ => Vec::new(),
    }
}

fn is_name(e: &Expr, name: &str) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if n == name)
}

/// Where a declaration is: at the top of a file, in a type, or in a function
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Top,
    Type,
    Local,
}

/// A type being read, with the names of the types declared in it
struct Scope {
    path: Vec<String>,
    inner: Vec<String>,
}

struct Reader<'s> {
    source: &'s str,
    /// The type parameters of the types and functions being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// The types being read, outermost first
    types: RefCell<Vec<Scope>>,
    /// What each function being read gives back, innermost last
    returns: RefCell<Vec<Option<Expr>>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "comment" | "multiline_comment")).collect()
}

/// Every child, also the words that have no name, each with the name of its field
fn fielded<'t>(node: Node<'t>) -> Vec<(Option<&'t str>, Node<'t>)> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    if cursor.goto_first_child() {
        loop {
            let n = cursor.node();
            if !matches!(n.kind(), "comment" | "multiline_comment") {
                out.push((cursor.field_name(), n));
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    out
}

fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    children(node).into_iter().find(|n| n.kind() == kind)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

/// Whether a type is a function's, as `(Ship) -> Bool`
fn takes_function(hint: &Expr) -> bool {
    matches!(&hint.kind, ExprKind::Index(base, _) if matches!(&base.kind, ExprKind::Name(n) if n == FUNCTION_TYPE))
}

fn param(name: &str, line: Line, hint: Option<Expr>) -> Param {
    Param { name: name.to_string(), line, hint, default: None, spread: false }
}

fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "user_type" | "optional_type" | "array_type" | "dictionary_type" | "function_type" | "tuple_type" | "opaque_type"
            | "existential_type" | "protocol_composition_type" | "metatype" | "bracket_qualified_type" | "type_pack_expansion"
            | "type_parameter_pack"
    )
}

/// A value whose place is taken away: it gives its value, and no links of its own
fn unplaced(e: &Expr) -> Expr {
    let mut e = e.clone();
    e.unplace();
    e
}

/// The last statement of a closure or a property gives its value, when it is one expression.
fn gives_last(mut code: Vec<Stmt>) -> Vec<Stmt> {
    if let Some(Stmt::Expr(e)) = code.last().cloned() {
        code.pop();
        code.push(Stmt::Return(Some(e.clone()), e.line));
    }
    code
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].trim_matches('`').to_string()
    }

    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1
    }

    fn end(&self, node: Node) -> Line {
        node.end_position().row as Line + 1
    }

    fn plain(&self, node: Node) -> Expr {
        Expr { line: self.line(node), kind: ExprKind::Plain }
    }

    // ---------- imports ----------

    /// `import JettyKit`, `@testable import JettyKit`, `import enum JettyKit.Tide`
    fn import(&self, node: Node) -> Option<Stmt> {
        let line = self.line(node);
        let path = child(node, "identifier")?;
        let parts: Vec<String> = children(path).into_iter().map(|p| self.text(p)).collect();
        // `import struct M.Ship` names one declaration of the module.
        let named = fielded(node).iter().any(|(_, n)| {
            !n.is_named() && matches!(n.kind(), "struct" | "class" | "enum" | "protocol" | "func" | "var" | "let" | "typealias" | "actor")
        });
        match (named, parts.split_last()) {
            (true, Some((name, module))) if !module.is_empty() => {
                let imported = Imported { name: name.clone(), known_as: name.clone(), line };
                Some(Stmt::From { dotted: module.join("."), up: 0, names: vec![imported], all: false, line })
            }
            _ => Some(Stmt::From { dotted: parts.join("."), up: 0, names: Vec::new(), all: true, line }),
        }
    }

    // ---------- declarations ----------

    /// A declaration or a statement, at the top of a file or in a function
    fn declaration(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        match node.kind() {
            "class_declaration" | "protocol_declaration" => out.extend(self.class(node).map(Stmt::Class)),
            "function_declaration" => out.push(Stmt::Function(self.function(node, place, None))),
            "property_declaration" => self.property(node, place, None, out),
            "typealias_declaration" => out.extend(self.typealias(node)),
            "import_declaration" | "directive" | "diagnostic" | "operator_declaration" | "precedence_group_declaration"
            | "associatedtype_declaration" => {}
            // A declaration that the reader does not know, as a macro's, says nothing to the linker.
            kind if place != Place::Type && !kind.ends_with("_declaration") => self.statement(node, out),
            _ => {}
        }
    }

    /// Attributes are uses of their types: `@Published` is a use of `Published`.
    fn attributes(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for m in children(node).into_iter().filter(|n| matches!(n.kind(), "modifiers" | "parameter_modifiers")) {
            for a in children(m).into_iter().filter(|n| n.kind() == "attribute") {
                if let Some(t) = children(a).into_iter().find(|n| is_type(n.kind())) {
                    out.push(Expr { line: self.line(a), kind: ExprKind::Other(vec![self.hint(t)]) });
                }
            }
        }
        out
    }

    /// Whether a member is `static` or `class`: one of the type itself
    fn is_static(&self, node: Node) -> bool {
        for (_, c) in fielded(node) {
            if matches!(c.kind(), "func" | "var" | "let" | "init" | "subscript" | "value_binding_pattern" | "simple_identifier") {
                break;
            }
            if c.kind() == "modifiers" || !c.is_named() {
                let text = &self.source[c.byte_range()];
                if text.split_whitespace().any(|w| w == "static" || w == "class") {
                    return true;
                }
            }
        }
        false
    }

    /// The names in `<T, U>` of a type or a function
    fn type_params(&self, node: Node) -> Vec<String> {
        child(node, "type_parameters")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.kind() == "type_parameter")
            .filter_map(|p| child(p, "type_identifier"))
            .map(|n| self.text(n))
            .collect()
    }

    fn with_generics<T>(&self, node: Node, read: impl FnOnce() -> T) -> T {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let out = read();
        self.generics.borrow_mut().truncate(depth);
        out
    }

    /// The path of the type being read, as an expression without a place
    fn own_type(&self) -> Option<Expr> {
        let types = self.types.borrow();
        let path = &types.last()?.path;
        Some(path_expr(path, 0))
    }

    fn class(&self, node: Node) -> Option<Class> {
        self.with_generics(node, || self.class_inside(node))
    }

    fn class_inside(&self, node: Node) -> Option<Class> {
        let kind = node.child_by_field_name("declaration_kind").map(|k| k.kind()).unwrap_or("class");
        let name_node = node.child_by_field_name("name")?;
        let extension = kind == "extension";
        // `extension Ship` adds to `Ship`, which may be declared in another file.
        let (name, extends, path) = match extension {
            true => {
                let names: Vec<String> = children(name_node).into_iter().filter(|n| n.kind() == "type_identifier").map(|n| self.text(n)).collect();
                let last = names.last()?.clone();
                let hint = self.hint(name_node);
                (last, Some(hint), names)
            }
            false => {
                let name = self.text(name_node);
                let mut path: Vec<String> = self.types.borrow().last().map(|s| s.path.clone()).unwrap_or_default();
                path.push(name.clone());
                (name, None, path)
            }
        };
        let at = self.line(name_node);
        let bases: Vec<Arg> = children(node)
            .into_iter()
            .filter(|n| n.kind() == "inheritance_specifier")
            .filter_map(|s| s.child_by_field_name("inherits_from"))
            .map(|t| Arg { name: None, spread: false, value: self.hint(t) })
            .collect();
        let mut decorators = self.attributes(node);
        decorators.push(name_expr("partial", at));
        if extension {
            decorators.push(name_expr("methods", at));
        }
        let members = node.child_by_field_name("body").map(children).unwrap_or_default();
        let inner = members
            .iter()
            .filter(|m| matches!(m.kind(), "class_declaration" | "protocol_declaration" | "typealias_declaration"))
            .filter(|m| m.child_by_field_name("declaration_kind").is_none_or(|k| k.kind() != "extension"))
            .filter_map(|m| m.child_by_field_name("name"))
            .map(|n| self.text(n))
            .collect();
        let own = path_expr(&path, 0);
        self.types.borrow_mut().push(Scope { path: path.clone(), inner });
        let mut body = Vec::new();
        for m in members {
            match m.kind() {
                "enum_entry" => self.enum_entry(m, &own, &mut body),
                _ => self.member(m, extends.as_ref(), &mut body),
            }
        }
        self.types.borrow_mut().pop();
        let end = self.end(node);
        let mut class = Class { name, line: at, end, bases, decorators, body, doc: None };
        // `extension Ship.Deck`: the part `Deck` goes inside a part `Ship`.
        if extension {
            for outer in path.iter().rev().skip(1) {
                let decorators = vec![name_expr("partial", at), name_expr("methods", at)];
                class = Class { name: outer.clone(), line: at, end, bases: Vec::new(), decorators, body: vec![Stmt::Class(class)], doc: None };
            }
        }
        Some(class)
    }

    /// `case low = 1`, `case mid, high`: each case is a field that holds an object of the enum.
    /// `case tied(Boat, to: Post)`, a case that holds values, is a class of the enum, as a Rust
    /// variant is: its fields `0`, `1` and on have the types of the values, which a pattern takes
    /// apart.
    fn enum_entry(&self, node: Node, own: &Expr, out: &mut Vec<Stmt>) {
        let mut cases: Vec<(String, Line, Option<Vec<Expr>>)> = Vec::new();
        for (field, c) in fielded(node) {
            match field {
                Some("name") => cases.push((self.text(c), self.line(c), None)),
                Some("data_contents") => {
                    if let Some(last) = cases.last_mut() {
                        last.2 = Some(self.payload(c));
                    }
                }
                _ => {}
            }
        }
        for (name, line, payload) in cases {
            match payload {
                None => {
                    let made = Expr { line: 0, kind: ExprKind::Call(Box::new(own.clone()), Vec::new()) };
                    out.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: None, value: Some(made) });
                }
                Some(types) => {
                    let fields = types
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| Stmt::Assign { targets: vec![name_expr(&i.to_string(), t.line)], hint: Some(t), value: None })
                        .collect();
                    let bases = vec![Arg { name: None, spread: false, value: own.clone() }];
                    out.push(Stmt::Class(Class { name, line, end: self.end(node), bases, decorators: Vec::new(), body: fields, doc: None }));
                }
            }
        }
    }

    /// The types of the values that a case holds, in their order
    fn payload(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for t in children(node) {
            match t.kind() {
                "enum_type_parameter" => out.extend(children(t).into_iter().filter(|x| is_type(x.kind())).map(|x| self.hint(x))),
                kind if is_type(kind) => out.push(self.hint(t)),
                _ => {}
            }
        }
        out
    }

    /// A member of a type. `extends` is the type that an extension adds to.
    fn member(&self, m: Node, extends: Option<&Expr>, out: &mut Vec<Stmt>) {
        match m.kind() {
            "function_declaration" | "protocol_function_declaration" => out.push(Stmt::Function(self.function(m, Place::Type, extends))),
            "init_declaration" => out.push(Stmt::Function(self.init(m, extends))),
            "deinit_declaration" => {
                let at = self.line(m);
                let body = m.child_by_field_name("body").map(|b| self.function_body(b)).unwrap_or_default();
                let params = vec![param("this", at, extends.cloned())];
                out.push(Stmt::Function(Function { name: "deinit".into(), line: at, end: self.end(m), params, returns: None, decorators: Vec::new(), body, doc: None }));
            }
            "subscript_declaration" => out.push(Stmt::Function(self.subscript(m, extends))),
            "property_declaration" | "protocol_property_declaration" => self.property(m, Place::Type, extends, out),
            "class_declaration" | "protocol_declaration" => out.extend(self.class(m).map(Stmt::Class)),
            "typealias_declaration" => out.extend(self.typealias(m)),
            _ => {}
        }
    }

    /// `typealias Fleet = [Ship]`: a name whose value is the type, as Rust's `type`
    fn typealias(&self, node: Node) -> Option<Stmt> {
        let name = node.child_by_field_name("name")?;
        let line = self.line(name);
        let value = self.with_generics(node, || children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)));
        Some(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: None, value })
    }

    /// The parameters of a function, with their default values
    fn params(&self, node: Node) -> Vec<Param> {
        let mut out: Vec<Param> = Vec::new();
        for (field, c) in fielded(node) {
            match (field, c.kind()) {
                (_, "parameter") => {
                    let Some(name) = c.child_by_field_name("name").filter(|n| n.kind() == "simple_identifier") else { continue };
                    let hint = children(c).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                    // `names: String...` takes any number of strings.
                    let spread = fielded(c).iter().any(|(_, n)| n.kind() == "...");
                    out.push(Param { name: self.text(name), line: self.line(name), hint, default: None, spread });
                }
                (Some("default_value"), _) => {
                    if let Some(last) = out.last_mut() {
                        last.default = Some(self.expr_as(c, last.hint.as_ref()));
                    }
                }
                _ => {}
            }
        }
        // A caller gives a parameter that has a default by its label, or leaves it out, and a
        // closure after the call skips it: `withBoat(named: "punt") { punt in ... }` gives the
        // closure to `work` in `withBoat(named:file:line:_ work:)`. Such parameters go last, so
        // that an argument without a label meets the parameter it is given to.
        let skipped = |p: &Param| p.default.is_some() && !p.hint.as_ref().is_some_and(takes_function);
        let (kept, defaulted): (Vec<Param>, Vec<Param>) = out.into_iter().partition(|p| !skipped(p));
        kept.into_iter().chain(defaulted).collect()
    }

    /// What a function gives back: the type after its parameters
    fn returns(&self, node: Node) -> Option<Expr> {
        children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t))
    }

    fn function(&self, node: Node, place: Place, extends: Option<&Expr>) -> Function {
        self.with_generics(node, || self.function_inside(node, place, extends))
    }

    fn function_inside(&self, node: Node, place: Place, extends: Option<&Expr>) -> Function {
        let name_node = node.child_by_field_name("name");
        let name = name_node.map(|n| self.text(n)).unwrap_or_default();
        let at = name_node.map_or(self.line(node), |n| self.line(n));
        let mut decorators = self.attributes(node);
        let mut params = Vec::new();
        if place == Place::Type {
            params.push(param("this", at, extends.cloned()));
            if self.is_static(node) {
                decorators.push(name_expr("classmethod", at));
            }
            if extends.is_some() {
                decorators.push(name_expr("extension", at));
            }
        }
        params.extend(self.params(node));
        let returns = self.returns(node);
        let body = self.code(returns.clone(), || node.child_by_field_name("body").map(|b| self.function_body(b)).unwrap_or_default());
        Function { name, line: at, end: self.end(node), params, returns, decorators, body, doc: None }
    }

    /// Reads code that gives back `returns`.
    fn code(&self, returns: Option<Expr>, read: impl FnOnce() -> Vec<Stmt>) -> Vec<Stmt> {
        self.returns.borrow_mut().push(returns);
        let out = read();
        self.returns.borrow_mut().pop();
        out
    }

    /// `init(name: String) { ... }`, the `constructor`
    fn init(&self, node: Node, extends: Option<&Expr>) -> Function {
        self.with_generics(node, || {
            let at = node.child_by_field_name("name").map_or(self.line(node), |n| self.line(n));
            let mut params = vec![param("this", at, extends.cloned())];
            params.extend(self.params(node));
            let body = self.code(None, || node.child_by_field_name("body").map(|b| self.function_body(b)).unwrap_or_default());
            let decorators = self.attributes(node);
            Function { name: "constructor".into(), line: at, end: self.end(node), params, returns: None, decorators, body, doc: None }
        })
    }

    /// `subscript(i: Int) -> Ship { ... }`
    fn subscript(&self, node: Node, extends: Option<&Expr>) -> Function {
        self.with_generics(node, || {
            let at = self.line(node);
            let mut params = vec![param("this", at, extends.cloned())];
            params.extend(self.params(node));
            let returns = self.returns(node);
            let computed = child(node, "computed_property");
            let (more, body) = computed.map(|c| self.accessors(c, returns.clone())).unwrap_or_default();
            params.extend(more);
            let mut decorators = self.attributes(node);
            if extends.is_some() {
                decorators.push(name_expr("extension", at));
            }
            Function { name: "subscript".into(), line: at, end: self.end(node), params, returns, decorators, body, doc: None }
        })
    }

    fn function_body(&self, node: Node) -> Vec<Stmt> {
        children(node).into_iter().flat_map(|c| self.block(c)).collect()
    }

    /// The code of a property: `{ value }`, or a `get` and a `set`. The setter comes first, with
    /// the new value: the getter gives back, and code after that does not run.
    fn accessors(&self, node: Node, hint: Option<Expr>) -> (Vec<Param>, Vec<Stmt>) {
        let line = self.line(node);
        if let Some(s) = child(node, "statements") {
            return (Vec::new(), self.code(hint, || gives_last(self.block(s))));
        }
        let mut params = Vec::new();
        let mut setter = Vec::new();
        let mut getter = Vec::new();
        for c in children(node) {
            let code = child(c, "statements");
            match c.kind() {
                "computed_setter" | "computed_modify" => {
                    let value = child(c, "simple_identifier").map(|n| self.text(n)).unwrap_or_else(|| "newValue".into());
                    params.push(param(&value, line, hint.clone()));
                    setter.extend(code.map(|s| self.code(None, || self.block(s))).unwrap_or_default());
                }
                "computed_getter" => getter.extend(code.map(|s| self.code(hint.clone(), || gives_last(self.block(s)))).unwrap_or_default()),
                _ => {}
            }
        }
        setter.extend(getter);
        (params, setter)
    }

    /// `let name: Type = value`, `var size: Int { ... }`, `let (a, b) = pair`, with what is set
    /// when it changes, as `didSet`
    fn property(&self, node: Node, place: Place, extends: Option<&Expr>, out: &mut Vec<Stmt>) {
        struct Binding<'t> {
            pattern: Node<'t>,
            hint: Option<Node<'t>>,
            value: Option<Node<'t>>,
            computed: Option<Node<'t>>,
            observers: Option<Node<'t>>,
        }
        let mut bindings: Vec<Binding> = Vec::new();
        for (field, c) in fielded(node) {
            match (field, c.kind()) {
                (Some("name"), _) => bindings.push(Binding { pattern: c, hint: None, value: None, computed: None, observers: None }),
                (_, "type_annotation") => {
                    if let Some(b) = bindings.last_mut() {
                        b.hint = children(c).into_iter().find(|n| is_type(n.kind()));
                    }
                }
                (Some("value"), _) => {
                    if let Some(b) = bindings.last_mut() {
                        b.value = Some(c);
                    }
                }
                (Some("computed_value"), _) | (_, "computed_property") | (_, "protocol_property_requirements") => {
                    if let Some(b) = bindings.last_mut() {
                        b.computed = Some(c).filter(|c| c.kind() != "protocol_property_requirements");
                    }
                }
                (_, "willset_didset_block") => {
                    if let Some(b) = bindings.last_mut() {
                        b.observers = Some(c);
                    }
                }
                _ => {}
            }
        }
        out.extend(self.attributes(node).into_iter().map(Stmt::Expr));
        let is_static = self.is_static(node);
        for b in bindings {
            let target = self.pattern_target(b.pattern);
            let line = target.line;
            let hint = b.hint.map(|t| self.hint(t));
            match (place, b.computed, &target.kind) {
                // A property with code is a function of its type.
                (Place::Top | Place::Type, Some(computed), ExprKind::Name(name)) => {
                    let mut params = Vec::new();
                    let mut decorators = vec![name_expr("property", line)];
                    if place == Place::Type {
                        params.push(param("this", line, extends.cloned()));
                        if is_static {
                            decorators.push(name_expr("classmethod", line));
                        }
                        if extends.is_some() {
                            decorators.push(name_expr("extension", line));
                        }
                    }
                    let (more, body) = self.accessors(computed, hint.clone());
                    params.extend(more);
                    out.push(Stmt::Function(Function { name: name.clone(), line, end: self.end(computed), params, returns: hint, decorators, body, doc: None }));
                }
                (_, Some(computed), _) => {
                    let (_, code) = self.accessors(computed, hint.clone());
                    let value = self.run_in_place(computed, code);
                    let declared = hint.unwrap_or_else(|| name_expr(DECLARES, line));
                    out.push(Stmt::Assign { targets: vec![target], hint: Some(declared), value: Some(value) });
                }
                (_, None, _) => {
                    let value = b.value.map(|v| self.expr_as(v, hint.as_ref()));
                    let declared = match place {
                        Place::Local => Some(hint.clone().unwrap_or_else(|| name_expr(DECLARES, line))),
                        _ => hint.clone(),
                    };
                    out.push(Stmt::Assign { targets: vec![target], hint: declared, value });
                    if let Some(o) = b.observers {
                        out.push(Stmt::Expr(self.observers(o, hint, extends)));
                    }
                }
            }
        }
    }

    /// What `willSet` and `didSet` run, in place: they see the object and the new or old value.
    fn observers(&self, node: Node, hint: Option<Expr>, extends: Option<&Expr>) -> Expr {
        let line = self.line(node);
        let this = extends.map(unplaced).or_else(|| self.own_type());
        let mut params = vec![param("this", line, this)];
        let mut body = Vec::new();
        for c in children(node) {
            let value = child(c, "simple_identifier").map(|n| self.text(n));
            let value = value.unwrap_or_else(|| if c.kind() == "willset_clause" { "newValue".into() } else { "oldValue".into() });
            params.push(param(&value, line, hint.clone()));
            if let Some(s) = child(c, "statements") {
                body.extend(self.code(None, || self.block(s)));
            }
        }
        let f = Function { name: String::new(), line, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None };
        Expr { line, kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) }
    }

    /// The name that a pattern binds, or the names of a tuple of them
    fn pattern_target(&self, node: Node) -> Expr {
        let line = self.line(node);
        if let Some(n) = node.child_by_field_name("bound_identifier") {
            return name_expr(&self.text(n), self.line(n));
        }
        let parts = children(node);
        let inner: Vec<&Node> = parts.iter().filter(|p| p.kind() == "pattern").collect();
        if !inner.is_empty() {
            return Expr { line, kind: ExprKind::Tuple(inner.into_iter().map(|p| self.pattern_target(*p)).collect()) };
        }
        match parts.iter().find(|p| p.kind() == "simple_identifier") {
            Some(n) => name_expr(&self.text(*n), self.line(*n)),
            None => name_expr("_", line),
        }
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        self.statement(node, &mut out);
        out
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "statements" => {
                for c in children(node) {
                    self.statement(c, out);
                }
            }
            "property_declaration" => self.property(node, Place::Local, None, out),
            "function_declaration" | "class_declaration" | "protocol_declaration" | "typealias_declaration" => self.declaration(node, Place::Local, out),
            "assignment" => self.assignment(node, out),
            "if_statement" => out.push(self.if_statement(node)),
            "guard_statement" => {
                let test = self.conditions(node);
                let other = children(node).into_iter().filter(|c| c.kind() == "statements").flat_map(|c| self.block(c)).collect();
                out.push(Stmt::If { test, body: Vec::new(), other });
            }
            "for_statement" => out.push(self.for_statement(node)),
            "while_statement" => {
                let test = self.conditions(node);
                let body = children(node).into_iter().filter(|c| c.kind() == "statements").flat_map(|c| self.block(c)).collect();
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "repeat_while_statement" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = children(node).into_iter().filter(|c| c.kind() == "statements").flat_map(|c| self.block(c)).collect();
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "switch_statement" => self.switch(node, out),
            "do_statement" => out.push(self.do_statement(node)),
            "control_transfer_statement" => out.push(self.jump(node)),
            // `defer { ... }` runs its code before the function ends.
            "call_expression" if self.is_defer(node) => {
                for lambda in children(node).into_iter().filter(|c| c.kind() == "call_suffix").flat_map(children) {
                    out.extend(child(lambda, "statements").map(|s| self.block(s)).unwrap_or_default());
                }
            }
            "labeled_statement" => {
                for c in children(node).into_iter().filter(|c| c.kind() != "statement_label") {
                    self.statement(c, out);
                }
            }
            "directive" | "diagnostic" | "import_declaration" | "throw_keyword" => {}
            kind if kind.ends_with("_declaration") => self.declaration(node, Place::Local, out),
            _ => {
                let e = self.expr(node);
                if !matches!(e.kind, ExprKind::Plain) || e.line != line {
                    out.push(Stmt::Expr(e));
                }
            }
        }
    }

    fn is_defer(&self, node: Node) -> bool {
        let parts = children(node);
        parts.first().is_some_and(|c| c.kind() == "simple_identifier" && &self.source[c.byte_range()] == "defer")
            && parts.get(1).is_some_and(|s| s.kind() == "call_suffix" && child(*s, "lambda_literal").is_some())
    }

    /// `a = b`, `a.b = c`, `a[i] = c`, `a += b`, `_ = f()`
    fn assignment(&self, node: Node, out: &mut Vec<Stmt>) {
        let Some(left) = node.child_by_field_name("target") else { return };
        let target = match children(left).first() {
            Some(t) => self.expr(*t),
            None => self.plain(left),
        };
        let value = match node.child_by_field_name("result") {
            Some(r) => self.expr_as(r, Some(&target)),
            None => self.plain(node),
        };
        if is_name(&target, "_") {
            out.push(Stmt::Expr(value));
            return;
        }
        let operator = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_else(|| "=".into());
        match operator.as_str() {
            "=" => out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) }),
            _ => out.push(Stmt::Change(target, value)),
        }
    }

    /// The conditions of an `if`, a `guard` or a `while`: values to test, and `let x = value`,
    /// which names the value from there on
    fn conditions(&self, node: Node) -> Expr {
        let line = self.line(node);
        let mut parts = Vec::new();
        // The name and the type of a `let` waiting for its value
        let mut binding: Option<(String, Option<Expr>)> = None;
        // The words of `case .some(let x) = value` before its value
        let mut case: Option<Vec<Node>> = None;
        let mut wants_value = false;
        for (field, c) in fielded(node) {
            match (field, c.kind()) {
                (Some("bound_identifier"), _) => binding = Some((self.text(c), None)),
                (Some("name"), kind) if is_type(kind) => {
                    if let Some((_, hint)) = binding.as_mut() {
                        *hint = Some(self.hint(c));
                    }
                }
                (Some("condition"), "case") => case = Some(Vec::new()),
                (Some("condition"), "=") => wants_value = true,
                (Some("condition"), _) if !wants_value && case.is_some() => {
                    if let Some(words) = case.as_mut() {
                        words.push(c);
                    }
                }
                (Some("condition"), "value_binding_pattern" | "availability_condition" | "," | "&&") => {}
                (Some("condition"), _) if wants_value => {
                    wants_value = false;
                    let value = self.expr(c);
                    if let Some(words) = case.take() {
                        let mut code = Vec::new();
                        self.pattern_words(&words, &unplaced(&value), &mut parts, &mut code);
                        parts.push(value);
                        for stmt in code {
                            if let Stmt::Assign { targets, value: v, .. } = stmt
                                && let Some(ExprKind::Name(n)) = targets.first().map(|t| &t.kind)
                            {
                                let v = v.unwrap_or(Expr { line, kind: ExprKind::Other(Vec::new()) });
                                parts.push(Expr { line, kind: ExprKind::Named(n.clone(), Box::new(v)) });
                            }
                        }
                        continue;
                    }
                    match binding.take() {
                        Some((name, hint)) => {
                            let value = match hint {
                                Some(h) => Expr { line: value.line, kind: ExprKind::Cast(Box::new(value), Box::new(h)) },
                                None => value,
                            };
                            parts.push(Expr { line: value.line, kind: ExprKind::Named(name, Box::new(value)) });
                        }
                        None => parts.push(value),
                    }
                }
                (Some("condition"), _) if c.is_named() => parts.push(self.expr(c)),
                _ => {}
            }
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    fn if_statement(&self, node: Node) -> Stmt {
        let test = self.conditions(node);
        let mut body = Vec::new();
        let mut other = Vec::new();
        let mut after_else = false;
        for (field, c) in fielded(node) {
            if field.is_some() {
                continue;
            }
            match c.kind() {
                "else" => after_else = true,
                "statements" if !after_else => body = self.block(c),
                "statements" => other = self.block(c),
                "if_statement" if after_else => other = vec![self.if_statement(c)],
                _ => {}
            }
        }
        Stmt::If { test, body, other }
    }

    /// `for x in xs where x.ok { ... }`, `for (i, x) in xs.enumerated() { ... }`
    fn for_statement(&self, node: Node) -> Stmt {
        let target = node.child_by_field_name("item").map(|p| self.pattern_target(p)).unwrap_or(name_expr("_", self.line(node)));
        let over = node.child_by_field_name("collection").map(|c| self.expr(c)).unwrap_or(self.plain(node));
        let mut body = Vec::new();
        for c in children(node) {
            match c.kind() {
                "where_clause" => body.extend(children(c).into_iter().filter(|w| w.kind() != "where_keyword").map(|w| Stmt::Expr(self.expr(w)))),
                "type_annotation" => {
                    let hint = children(c).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                    body.push(Stmt::Assign { targets: vec![target.clone()], hint, value: None });
                }
                "statements" => body.extend(self.block(c)),
                _ => {}
            }
        }
        Stmt::For { target, over, body, other: Vec::new() }
    }

    /// `switch value { case .low: ... case let s as Ship: ... default: ... }`. The value is kept
    /// in a name of its own, so that each case reads it without its links.
    fn switch(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let hidden = format!("switch!{line}");
        let subject = node.child_by_field_name("expr").map(|s| self.expr(s)).unwrap_or(self.plain(node));
        out.push(Stmt::Expr(Expr { line, kind: ExprKind::Named(hidden.clone(), Box::new(subject)) }));
        let base = name_expr(&hidden, 0);
        let mut cases = Vec::new();
        for entry in children(node).into_iter().filter(|e| e.kind() == "switch_entry") {
            let mut patterns = Vec::new();
            let mut code = Vec::new();
            let mut body = Vec::new();
            for c in children(entry) {
                match c.kind() {
                    "switch_pattern" => {
                        for p in children(c) {
                            self.pattern(p, &base, &mut patterns, &mut code);
                        }
                    }
                    "statements" => body.extend(self.block(c)),
                    "default_keyword" | "where_keyword" | "modifiers" => {}
                    _ => patterns.push(self.expr(c)),
                }
            }
            code.extend(body);
            cases.push((patterns, code));
        }
        out.push(Stmt::Match { subject: base, cases });
    }

    /// A pattern of a `case`, matched against `base`: `.low` is a member of its type, and `let x`
    /// names a value, of a type when it says `as Ship`
    fn pattern(&self, node: Node, base: &Expr, patterns: &mut Vec<Expr>, code: &mut Vec<Stmt>) {
        match node.kind() {
            "pattern" => {
                let words: Vec<Node> = fielded(node).into_iter().map(|(_, n)| n).collect();
                self.pattern_words(&words, base, patterns, code);
            }
            _ => patterns.push(self.expr_as(node, Some(base))),
        }
    }

    fn pattern_words(&self, words: &[Node], base: &Expr, patterns: &mut Vec<Expr>, code: &mut Vec<Stmt>) {
        self.pattern_in(words, base, false, patterns, code);
    }

    /// The words of a pattern. `binds` says that a `let` before them names their values. After a
    /// case, as `.tied` in `.tied(let boat, to: _)`, each pattern takes apart the next value that
    /// the case holds.
    fn pattern_in(&self, words: &[Node], base: &Expr, mut binds: bool, patterns: &mut Vec<Expr>, code: &mut Vec<Stmt>) {
        let mut names: Vec<(String, Line)> = Vec::new();
        let mut cast: Option<Expr> = None;
        let mut dot = false;
        let mut case: Option<String> = None;
        let mut at = 0;
        let unknown = Expr { line: 0, kind: ExprKind::Other(Vec::new()) };
        for w in words {
            match w.kind() {
                "." => {
                    dot = true;
                    continue;
                }
                "value_binding_pattern" => binds = true,
                "simple_identifier" if dot => {
                    let line = self.line(*w);
                    patterns.push(Expr { line, kind: ExprKind::Attr(Box::new(base.clone()), self.text(*w)) });
                    case = Some(self.text(*w));
                    at = 0;
                }
                // The label of a value of the case, as `to` in `.tied(let boat, to: _)`
                "simple_identifier" if case.is_some() => {}
                "simple_identifier" if binds => names.push((self.text(*w), self.line(*w))),
                "simple_identifier" => patterns.push(self.expr(*w)),
                "pattern" => {
                    let inner: Vec<Node> = fielded(*w).into_iter().map(|(_, n)| n).collect();
                    let value = match &case {
                        Some(c) => {
                            at += 1;
                            held(base, c, at - 1)
                        }
                        None => unknown.clone(),
                    };
                    let starts_bound = w.child_by_field_name("bound_identifier");
                    match starts_bound {
                        Some(n) if inner.len() == 1 || binds || inner.iter().any(|i| i.kind() == "value_binding_pattern") => match &case {
                            Some(_) => code.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: Some(name_expr(DECLARES, self.line(n))), value: Some(value) }),
                            None => names.push((self.text(n), self.line(n))),
                        },
                        _ => self.pattern_in(&inner, &value, binds, patterns, code),
                    }
                }
                kind if is_type(kind) => cast = Some(self.hint(*w)),
                _ if w.is_named() => patterns.push(self.expr(*w)),
                _ => {}
            }
            dot = false;
        }
        if names.is_empty() {
            if let Some(t) = cast {
                patterns.push(Expr { line: t.line, kind: ExprKind::Other(vec![t]) });
            }
            return;
        }
        // A value that a case holds is known; the value of a whole `case let x` is too.
        let known = !matches!(&base.kind, ExprKind::Other(o) if o.is_empty());
        for (name, line) in names {
            let (hint, value) = match &cast {
                Some(t) => (t.clone(), Some(base.clone())),
                None => (name_expr(DECLARES, line), known.then(|| base.clone())),
            };
            code.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: Some(hint), value });
        }
    }

    /// `do { ... } catch let e as RopeError { ... } catch { ... }`
    fn do_statement(&self, node: Node) -> Stmt {
        let mut body = Vec::new();
        let mut catches = Vec::new();
        for c in children(node) {
            match c.kind() {
                "statements" => body.extend(self.block(c)),
                "catch_block" => {
                    let mut known_as = Some("error".to_string());
                    let mut error = None;
                    if let Some(p) = c.child_by_field_name("error") {
                        let mut patterns = Vec::new();
                        let mut code = Vec::new();
                        self.pattern(p, &Expr { line: 0, kind: ExprKind::Other(Vec::new()) }, &mut patterns, &mut code);
                        known_as = None;
                        for stmt in code {
                            if let Stmt::Assign { targets, hint, .. } = stmt {
                                known_as = names_in(&targets[0]).into_iter().next();
                                error = hint.filter(|h| !is_name(h, DECLARES));
                            }
                        }
                        if error.is_none() && !patterns.is_empty() {
                            error = Some(Expr { line: self.line(p), kind: ExprKind::Other(patterns) });
                        }
                    }
                    let code = children(c).into_iter().filter(|s| s.kind() == "statements").flat_map(|s| self.block(s)).collect();
                    catches.push(Catch { error, known_as, body: code });
                }
                _ => {}
            }
        }
        Stmt::Try { body, catches, other: Vec::new(), last: Vec::new() }
    }

    /// `return x`, `throw e`, `break`, `continue`
    fn jump(&self, node: Node) -> Stmt {
        let line = self.line(node);
        let word = fielded(node).into_iter().map(|(_, n)| n.kind()).next().unwrap_or("");
        let value = node.child_by_field_name("result");
        match word {
            "return" => {
                let returns = self.returns.borrow().last().cloned().flatten();
                Stmt::Return(value.map(|v| self.expr_as(v, returns.as_ref())), line)
            }
            "throw_keyword" | "throw" => Stmt::Raise(value.map(|v| self.expr(v)).into_iter().collect()),
            _ => Stmt::Jump,
        }
    }

    /// Code run in place: a function written there and called at once, which sees the names
    /// around it. Its value is that of its last statement.
    fn run_in_place(&self, node: Node, code: Vec<Stmt>) -> Expr {
        let line = self.line(node);
        let code = gives_last(code);
        if let [Stmt::Return(Some(e), _)] = &code[..] {
            return e.clone();
        }
        let f = Function { name: String::new(), line, end: self.end(node), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
        Expr { line, kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) }
    }

    // ---------- expressions ----------

    /// An expression where the code says what type it has, which gives `.low` its type
    fn expr_as(&self, node: Node, expected: Option<&Expr>) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        match node.kind() {
            "prefix_expression" if self.is_implicit(node) => self.implicit(node, expected),
            "call_expression" if children(node).first().is_some_and(|c| self.is_implicit(*c)) => self.call(node, expected),
            "ternary_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let yes = node.child_by_field_name("if_true").map(|c| self.expr_as(c, expected)).unwrap_or(self.plain(node));
                let no = node.child_by_field_name("if_false").map(|c| self.expr_as(c, expected)).unwrap_or(self.plain(node));
                Expr { line, kind: Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) } }
            }
            "nil_coalescing_expression" => {
                let value = node.child_by_field_name("value").map(|v| self.expr_as(v, expected)).unwrap_or(self.plain(node));
                let other = expected.cloned().unwrap_or_else(|| unplaced(&value));
                let no = node.child_by_field_name("if_nil").map(|v| self.expr_as(v, Some(&other))).unwrap_or(self.plain(node));
                Expr { line, kind: Choice { yes: Box::new(value), test: Box::new(Expr { line, kind: Plain }), no: Box::new(no) } }
            }
            "try_expression" | "await_expression" | "unsafe_expression" | "consume_expression" => match node.child_by_field_name("expr") {
                Some(e) => self.expr_as(e, expected),
                None => self.plain(node),
            },
            "tuple_expression" if children(node).len() == 1 => self.expr_as(children(node)[0], expected),
            _ => self.expr(node),
        }
    }

    /// Whether a node is `.low`, a member of a type that the code does not write
    fn is_implicit(&self, node: Node) -> bool {
        node.kind() == "prefix_expression"
            && node.child_by_field_name("operation").is_some_and(|o| o.kind() == ".")
            && node.child_by_field_name("target").is_some_and(|t| t.kind() == "simple_identifier")
    }

    /// `.low` as a member of `expected`, the type or the value that the code says is there. With
    /// none, it is a member of what is not known. In `self = .init(...)` it is the type itself.
    fn implicit(&self, node: Node, expected: Option<&Expr>) -> Expr {
        let line = self.line(node);
        let name = node.child_by_field_name("target").map(|t| self.text(t)).unwrap_or_default();
        let base = match expected.map(unplaced) {
            Some(e) if is_name(&e, "Self") || is_name(&e, "this") => self.own_type().unwrap_or(e),
            Some(e) => e,
            None => Expr { line: 0, kind: ExprKind::Other(Vec::new()) },
        };
        // `.init(...)` calls a constructor of the type, as `self.init(...)` does.
        let name = if name == "init" { "constructor".to_string() } else { name };
        Expr { line, kind: ExprKind::Attr(Box::new(base), name) }
    }

    fn args(&self, list: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in children(list).into_iter().filter(|a| a.kind() == "value_argument") {
            if let Some(v) = a.child_by_field_name("value") {
                out.push(Arg { name: None, spread: false, value: self.expr(v) });
            }
        }
        out
    }

    /// `f(x)`, `a.b(x) { ... }`, and `a[i]`, which the grammar reads as a call too
    fn call(&self, node: Node, expected: Option<&Expr>) -> Expr {
        let mut args = Vec::new();
        let mut index = false;
        let Some(callee_node) = self.call_parts(node, &mut args, &mut index) else { return self.plain(node) };
        self.apply(callee_node, args, index, expected)
    }

    /// What a call calls, and its arguments. The grammar reads `f(x) { ... }` as a call of what
    /// `f(x)` gives, with the closure; the closure is the last argument of `f`.
    fn call_parts<'t>(&self, node: Node<'t>, args: &mut Vec<Arg>, index: &mut bool) -> Option<Node<'t>> {
        let parts = children(node);
        let first = *parts.first()?;
        let suffixes: Vec<Node> = parts.iter().skip(1).filter(|n| n.kind() == "call_suffix").copied().collect();
        let lists = |n: Node<'t>| children(n).into_iter().filter(|s| s.kind() == "call_suffix").flat_map(children).filter(|c| c.kind() == "value_arguments").collect::<Vec<_>>();
        let only_closures = suffixes.iter().all(|s| children(*s).iter().all(|c| c.kind() != "value_arguments"));
        let subscript = |n: Node<'t>| lists(n).iter().any(|c| self.source[c.byte_range()].starts_with('['));
        let callee = if first.kind() == "call_expression" && only_closures && !subscript(first) { self.call_parts(first, args, index)? } else { first };
        for suffix in suffixes {
            for c in children(suffix) {
                match c.kind() {
                    "value_arguments" => {
                        *index |= self.source[c.byte_range()].starts_with('[');
                        args.extend(self.args(c));
                    }
                    "lambda_literal" => args.push(Arg { name: None, spread: false, value: self.expr(c) }),
                    _ => {}
                }
            }
        }
        Some(callee)
    }

    /// A call of what `node` gives. The grammar reads `a + b(x)` and `!a.b(x)` as calls of `a + b`
    /// and of `!a.b`: there the call is the last operand's.
    fn apply(&self, node: Node, args: Vec<Arg>, index: bool, expected: Option<&Expr>) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        match node.kind() {
            "prefix_expression" if !self.is_implicit(node) => {
                if let Some(target) = node.child_by_field_name("target") {
                    return self.apply(target, args, index, expected);
                }
            }
            "additive_expression" | "multiplicative_expression" | "comparison_expression" | "equality_expression"
            | "conjunction_expression" | "disjunction_expression" | "infix_expression" | "bitwise_operation" => {
                if let (Some(l), Some(r)) = (node.child_by_field_name("lhs"), node.child_by_field_name("rhs")) {
                    let right = self.apply(r, args, index, None);
                    return Expr { line, kind: Binary(self.operator(node), Box::new(self.expr(l)), Box::new(right)) };
                }
            }
            _ => {}
        }
        let callee = match self.is_implicit(node) {
            true => self.implicit(node, expected),
            false => self.callee(node),
        };
        let at = callee.line.max(line);
        if index {
            return Expr { line: at, kind: Index(Box::new(callee), args.into_iter().map(|a| a.value).collect()) };
        }
        Expr { line: at, kind: Call(Box::new(callee), args) }
    }

    /// The operator of `a + b`, `a && b`, `a == b`
    fn operator(&self, node: Node) -> String {
        match node.kind() {
            "conjunction_expression" => "and".into(),
            "disjunction_expression" => "or".into(),
            _ => node.child_by_field_name("op").map(|o| self.text(o)).unwrap_or_default(),
        }
    }

    /// What a call calls: `Ship.init(...)` makes a ship as `Ship(...)` does, and `self.init(...)` and
    /// `super.init(...)` call a constructor.
    fn callee(&self, node: Node) -> Expr {
        if node.kind() == "navigation_expression"
            && let Some(suffix) = node.child_by_field_name("suffix").and_then(|s| s.child_by_field_name("suffix"))
            && &self.source[suffix.byte_range()] == "init"
            && let Some(target) = self.target(node)
        {
            let line = self.line(suffix);
            return match target.kind() {
                "self_expression" => Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), "constructor".into()) },
                "super_expression" => {
                    let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                    Expr { line, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) }
                }
                _ => self.expr(target),
            };
        }
        self.expr(node)
    }

    /// The value that `a.b` or `a?.b` reads from
    fn target<'t>(&self, node: Node<'t>) -> Option<Node<'t>> {
        fielded(node).into_iter().find(|(f, n)| *f == Some("target") && n.is_named()).map(|(_, n)| n)
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "simple_identifier" => match self.text(node).as_str() {
                "Self" => return self.own_type().map(|t| Expr { line, ..t }).unwrap_or(name_expr("Self", line)),
                "self" => Name("this".into()),
                text => Name(text.to_string()),
            },
            "self_expression" => Name("this".into()),
            "super_expression" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "navigation_expression" => {
                let Some(target) = self.target(node) else { return self.plain(node) };
                let base = match target.kind() {
                    // `\Ship.name` names the property of the type.
                    "key_path_expression" => match children(target).into_iter().find(|n| n.kind() == "type_identifier" || is_type(n.kind())) {
                        Some(t) => self.hint(t),
                        None => return Expr { line, kind: Other(Vec::new()) },
                    },
                    _ => self.expr(target),
                };
                let Some(suffix) = node.child_by_field_name("suffix").and_then(|s| s.child_by_field_name("suffix")) else {
                    return Expr { line, kind: Other(vec![base]) };
                };
                let name = self.text(suffix);
                let at = self.line(suffix);
                return match (suffix.kind(), name.as_str()) {
                    // `Ship.self` is the type itself.
                    (_, "self") => base,
                    (_, "init") => Expr { line: at, kind: Attr(Box::new(base), "constructor".into()) },
                    ("integer_literal", _) => Expr { line: at, kind: Index(Box::new(base), vec![Expr { line: at, kind: Int(name.parse().unwrap_or(0)) }]) },
                    _ => Expr { line: at, kind: Attr(Box::new(base), name) },
                };
            }
            "call_expression" => return self.call(node, None),
            "constructor_expression" => {
                let ty = children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node));
                let args = children(node).into_iter().filter(|n| n.kind() == "constructor_suffix").flat_map(children).filter(|n| n.kind() == "value_arguments").flat_map(|a| self.args(a)).collect();
                Call(Box::new(ty), args)
            }
            "prefix_expression" if self.is_implicit(node) => return self.implicit(node, None),
            "prefix_expression" | "postfix_expression" => match node.child_by_field_name("target") {
                Some(t) => return self.expr(t),
                None => Other(Vec::new()),
            },
            "try_expression" | "await_expression" | "unsafe_expression" | "consume_expression" => match node.child_by_field_name("expr") {
                Some(e) => return self.expr(e),
                None => Other(Vec::new()),
            },
            "lambda_literal" => Func(Box::new(self.lambda(node))),
            "line_string_literal" | "multi_line_string_literal" | "raw_string_literal" => {
                let mut parts = Vec::new();
                let mut values = false;
                for (field, c) in fielded(node) {
                    match field {
                        Some("text") => parts.push(Part::Text(self.source[c.byte_range()].to_string())),
                        Some("interpolation") => {
                            values = true;
                            if let Some(v) = c.child_by_field_name("value") {
                                parts.push(Part::Value(self.expr(v)));
                            }
                        }
                        _ => {}
                    }
                }
                match values {
                    true => Format(parts),
                    false => Text(parts.into_iter().map(|p| if let Part::Text(t) = p { t } else { String::new() }).collect()),
                }
            }
            "integer_literal" => match self.text(node).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "nil_literal" => Nothing,
            "real_literal" | "boolean_literal" | "hex_literal" | "oct_literal" | "bin_literal" | "special_literal"
            | "regex_literal" | "playground_literal" => Plain,
            "array_literal" => List(children(node).into_iter().map(|e| self.expr(e)).collect()),
            "dictionary_literal" => {
                let mut pairs = Vec::new();
                let mut key = None;
                for (field, c) in fielded(node) {
                    match field {
                        Some("key") => key = Some(self.expr(c)),
                        Some("value") => pairs.push((key.take(), self.expr(c))),
                        _ => {}
                    }
                }
                Dict(pairs)
            }
            "tuple_expression" => {
                let values: Vec<Node> = fielded(node).into_iter().filter(|(f, _)| *f == Some("value")).map(|(_, n)| n).collect();
                match &values[..] {
                    [one] => return self.expr(*one),
                    _ => Tuple(values.into_iter().map(|v| self.expr(v)).collect()),
                }
            }
            "as_expression" => {
                let value = node.child_by_field_name("expr").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                match children(node).into_iter().find(|n| is_type(n.kind())) {
                    // `x as? Ship` may give nil, but a ship is all it can be.
                    Some(t) => Cast(Box::new(value), Box::new(self.hint(t))),
                    None => return value,
                }
            }
            "check_expression" => {
                let value = node.child_by_field_name("target").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let ty = children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                Other(std::iter::once(value).chain(ty).collect())
            }
            "ternary_expression" | "nil_coalescing_expression" => return self.expr_as(node, None),
            "equality_expression" | "comparison_expression" | "additive_expression" | "multiplicative_expression"
            | "conjunction_expression" | "disjunction_expression" | "infix_expression" | "bitwise_operation" => {
                let op = self.operator(node);
                let (Some(l), Some(r)) = (node.child_by_field_name("lhs"), node.child_by_field_name("rhs")) else {
                    return Expr { line, kind: Other(children(node).into_iter().map(|c| self.expr(c)).collect()) };
                };
                // `tide == .high`: the case is one of the type of the other side.
                let (left, right) = match (self.is_implicit(l), self.is_implicit(r)) {
                    (false, true) => {
                        let left = self.expr(l);
                        let right = self.expr_as(r, Some(&left));
                        (left, right)
                    }
                    (true, false) => {
                        let right = self.expr(r);
                        (self.expr_as(l, Some(&right)), right)
                    }
                    _ => (self.expr(l), self.expr(r)),
                };
                Binary(op, Box::new(left), Box::new(right))
            }
            "range_expression" | "open_end_range_expression" | "open_start_range_expression" => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "key_path_expression" => Other(Vec::new()),
            "selector_expression" => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "assignment" => {
                let mut out = Vec::new();
                self.assignment(node, &mut out);
                return self.run_in_place(node, out);
            }
            "if_statement" | "switch_statement" | "do_statement" => {
                let code = self.block(node);
                return self.run_in_place(node, code);
            }
            "directly_assignable_expression" | "value_argument" => match children(node).last() {
                Some(e) => return self.expr(*e),
                None => Other(Vec::new()),
            },
            "statement_label" | "throw_keyword" | "where_keyword" | "default_keyword" => Plain,
            kind if is_type(kind) => return self.hint(node),
            "type_identifier" => return self.hint(node),
            _ => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        let mut returns = None;
        if let Some(ty) = node.child_by_field_name("type") {
            for list in children(ty).into_iter().filter(|n| n.kind() == "lambda_function_type_parameters") {
                for p in children(list).into_iter().filter(|n| n.kind() == "lambda_parameter") {
                    let mut cursor = p.walk();
                    let names: Vec<Node> = p.children_by_field_name("name", &mut cursor).collect();
                    let Some(name) = names.iter().find(|n| n.kind() == "simple_identifier") else { continue };
                    let hint = p.child_by_field_name("type").or_else(|| names.iter().copied().find(|n| is_type(n.kind()))).filter(|t| is_type(t.kind())).map(|t| self.hint(t));
                    params.push(param(&self.text(*name), self.line(*name), hint));
                }
            }
            returns = children(ty).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
        }
        if params.is_empty()
            && let Some(last) = self.shorthand(node)
        {
            for n in 0..=last {
                params.push(param(&format!("${n}"), at, None));
            }
        }
        let code = child(node, "statements").map(|s| self.code(returns.clone(), || self.block(s))).unwrap_or_default();
        let body = gives_last(code);
        Function { name: String::new(), line: at, end: self.end(node), params, returns, decorators: vec![name_expr("lambda", at)], body, doc: None }
    }

    /// The last of `$0`, `$1`, ... that a closure uses, not counting the closures inside it
    fn shorthand(&self, node: Node) -> Option<usize> {
        let mut last = None;
        let mut todo = children(node);
        while let Some(n) = todo.pop() {
            match n.kind() {
                "simple_identifier" => {
                    if let Some(at) = self.source[n.byte_range()].strip_prefix('$').and_then(|d| d.parse::<usize>().ok()) {
                        last = last.max(Some(at));
                    }
                }
                "lambda_literal" => {}
                _ => todo.extend(children(n)),
            }
        }
        last
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type_identifier" | "simple_identifier" => return self.named_type(&[self.text(node)], line),
            "user_type" => {
                let mut names = Vec::new();
                let mut keys = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "type_identifier" => {
                            names.push(self.text(c));
                            keys.clear();
                        }
                        "type_arguments" => keys.extend(children(c).into_iter().filter(|k| is_type(k.kind())).map(|k| self.hint(k))),
                        _ => {}
                    }
                }
                // `Ship.Type` is the type itself, not one of its objects.
                if names.len() > 1 && names.last().is_some_and(|n| n == "Type" || n == "Protocol") {
                    names.pop();
                    let ty = self.named_type(&names, line);
                    return Expr { line, kind: Index(Box::new(name_expr("type", line)), vec![ty]) };
                }
                let base = self.named_type(&names, line);
                if keys.is_empty() || matches!(base.kind, Plain) {
                    return base;
                }
                Index(Box::new(base), keys)
            }
            "optional_type" | "opaque_type" | "existential_type" | "type_pack_expansion" | "bracket_qualified_type" => {
                return node.child_by_field_name("wrapped").or_else(|| first(node)).map(|t| self.hint(t)).unwrap_or(self.plain(node));
            }
            "array_type" => {
                let item = first(node).map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("Array", line)), vec![item])
            }
            "dictionary_type" => {
                let types: Vec<Expr> = children(node).into_iter().filter(|c| is_type(c.kind())).map(|t| self.hint(t)).collect();
                Index(Box::new(name_expr("Dict", line)), types)
            }
            "metatype" => {
                let ty = first(node).map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("type", line)), vec![ty])
            }
            "protocol_composition_type" => {
                let mut types = children(node).into_iter().filter(|c| is_type(c.kind())).map(|t| self.hint(t));
                let Some(mut out) = types.next() else { return self.plain(node) };
                for t in types {
                    out = Expr { line, kind: Binary("&".into(), Box::new(out), Box::new(t)) };
                }
                return out;
            }
            "tuple_type" => {
                let items: Vec<Expr> = children(node).into_iter().filter(|c| c.kind() == "tuple_type_item").filter_map(|i| first(i)).map(|t| self.hint(t)).collect();
                match items.len() {
                    0 => Plain,
                    1 => return items.into_iter().next().unwrap_or(self.plain(node)),
                    _ => Index(Box::new(name_expr("tuple", line)), items),
                }
            }
            // `(Ship) -> Bool` is written as Kotlin's function types are.
            "function_type" => {
                let mut keys = vec![Expr { line, kind: Nothing }];
                if let Some(list) = node.child_by_field_name("params") {
                    keys.extend(children(list).into_iter().filter(|c| c.kind() == "tuple_type_item").map(|i| first(i).map(|t| self.hint(t)).unwrap_or(self.plain(i))));
                }
                let ret = children(node).into_iter().filter(|c| is_type(c.kind()) && Some(*c) != node.child_by_field_name("params")).last();
                keys.push(ret.map(|t| self.hint(t)).unwrap_or(self.plain(node)));
                Index(Box::new(name_expr(FUNCTION_TYPE, line)), keys)
            }
            _ => Plain,
        };
        Expr { line, kind }
    }

    /// A type by its names, as `Boat.Crate`. A type parameter names no type, and a type declared
    /// in a type being read is named from the outermost one.
    fn named_type(&self, names: &[String], line: Line) -> Expr {
        let Some(first) = names.first() else { return Expr { line, kind: ExprKind::Plain } };
        if self.generics.borrow().contains(first) {
            return Expr { line, kind: ExprKind::Plain };
        }
        let mut path: Vec<String> = Vec::new();
        for scope in self.types.borrow().iter().rev() {
            if scope.inner.contains(first) {
                path = scope.path.clone();
                break;
            }
        }
        let first = match first.as_str() {
            "Dictionary" => "Dict".to_string(),
            other => other.to_string(),
        };
        path.push(first);
        path.extend(names[1..].iter().cloned());
        path_expr(&path, line)
    }
}

/// The value at `at` that the case `case` of `value` holds: field `0`, `1` and on of the case,
/// which is a class. It makes no link: the values of a case are no declarations.
fn held(value: &Expr, case: &str, at: usize) -> Expr {
    let class = Expr { line: 0, kind: ExprKind::Attr(Box::new(value.clone()), case.to_string()) };
    let object = Expr { line: 0, kind: ExprKind::Call(Box::new(class), Vec::new()) };
    Expr { line: 0, kind: ExprKind::Attr(Box::new(object), at.to_string()) }
}

/// The first type inside a node
fn first<'t>(node: Node<'t>) -> Option<Node<'t>> {
    children(node).into_iter().find(|c| is_type(c.kind()) || c.kind() == "type_identifier")
}

/// `a.b.c` as an expression
fn path_expr(path: &[String], line: Line) -> Expr {
    let mut parts = path.iter();
    let mut out = name_expr(parts.next().map_or("", |s| s.as_str()), line);
    for p in parts {
        out = Expr { line, kind: ExprKind::Attr(Box::new(out), p.clone()) };
    }
    out
}

/// What a method of a Swift array or dictionary gives back, when it is the array or one of its
/// things
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, one};
    Some(match (container, name) {
        (
            Ty::Each(_),
            "filter" | "sorted" | "reversed" | "shuffled" | "prefix" | "suffix" | "dropFirst" | "dropLast" | "drop" | "lazy"
            | "uniqued",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "first" | "last" | "randomElement" | "popLast" | "popFirst" | "removeFirst" | "removeLast" | "remove" | "min" | "max",
        ) => v.clone(),
        (Ty::Dict(_, v), "removeValue" | "updateValue") => v.clone(),
        _ => return None,
    })
}

/// Names that Swift itself gives every file
pub const BUILTINS: &[&str] = &[
    "print", "debugPrint", "dump", "fatalError", "precondition", "preconditionFailure", "assert", "assertionFailure", "min",
    "max", "abs", "zip", "stride", "repeatElement", "sequence", "type", "swap", "readLine", "withExtendedLifetime",
    "String", "Substring", "Character", "Int", "Int8", "Int16", "Int32", "Int64", "UInt", "UInt8", "UInt16", "UInt32",
    "UInt64", "Double", "Float", "Bool", "Array", "Dictionary", "Set", "Optional", "Result", "Error", "Never", "Void",
    "Any", "AnyObject", "Range", "ClosedRange", "Equatable", "Hashable", "Comparable", "Codable", "Encodable", "Decodable",
    "Identifiable", "CustomStringConvertible", "Sendable", "Sequence", "Collection", "IteratorProtocol",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn class<'m>(body: &'m [Stmt], name: &str) -> &'m Class {
        body.iter().find_map(|s| if let Stmt::Class(c) = s { (c.name == name).then_some(c) } else { None }).expect("class")
    }

    fn function<'m>(body: &'m [Stmt], name: &str) -> &'m Function {
        body.iter().find_map(|s| if let Stmt::Function(f) = s { (f.name == name).then_some(f) } else { None }).expect("function")
    }

    fn has(f: &Function, decorator: &str) -> bool {
        f.decorators.iter().any(|d| is_name(d, decorator))
    }

    #[test]
    fn a_module_is_the_folder_of_its_target() {
        assert_eq!(module_of("Sources/JettyKit/Jetty.swift", "jetty-kit", &[]), "JettyKit");
        assert_eq!(module_of("Packages/Dock/Tests/DockTests/A.swift", "x", &[]), "DockTests");
        assert_eq!(module_of("App/Views/Main.swift", "x", &[]), "App");
        assert_eq!(module_of("main.swift", "x", &[]), "x");
        // A target whose `path:` names its folder
        let targets = [("Sources/Cleats".to_string(), "JettyCleats".to_string()), ("Sources/Cleats/Horn".to_string(), "Horn".to_string())];
        assert_eq!(module_of("Sources/Cleats/Cleat.swift", "x", &targets), "JettyCleats");
        assert_eq!(module_of("Sources/Cleats/Horn/Horn.swift", "x", &targets), "Horn");
        assert_eq!(module_of("Sources/CleatsMore/A.swift", "x", &targets), "CleatsMore");
        assert!(is_manifest("Package.swift") && is_manifest("sub/Package@swift-5.9.swift") && !is_manifest("Packages.swift"));
    }

    #[test]
    fn reads_modules_types_and_their_members() {
        let m = read(
            "import Foundation\nimport enum JettyKit.Tide\n\nclass Ship: Hull, Sailing {\n    static let shared = Ship(name: \"a\")\n    let name: String\n    var size: Int { name.count }\n    init(name: String) { self.name = name }\n    static func make() -> Ship { Ship(name: \"b\") }\n    func sail(to port: Port, fast: Bool = false) {}\n}\n",
            "Fleet",
        )
        .unwrap();
        assert!(m.spaces.iter().any(|(n, s, _)| n == "Ship" && s == "Fleet"));
        assert!(matches!(&m.body[0], Stmt::From { dotted, all: true, .. } if dotted == "Fleet"));
        assert!(m.body.iter().any(|s| matches!(s, Stmt::From { dotted, names, .. } if dotted == "JettyKit" && names[0].name == "Tide")));
        let ship = class(&m.body, "Ship");
        assert_eq!(ship.bases.len(), 2);
        let init = function(&ship.body, "constructor");
        assert_eq!(init.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["this", "name"]);
        assert!(has(function(&ship.body, "make"), "classmethod"));
        assert!(has(function(&ship.body, "size"), "property"));
        let sail = function(&ship.body, "sail");
        assert_eq!(sail.params.len(), 3);
        assert!(sail.params[2].default.is_some());
    }

    #[test]
    fn an_extension_is_a_part_of_its_type() {
        let m = read("extension Ship: Mast {\n    func coil() -> Int { 1 }\n}\n", "M").unwrap();
        let part = class(&m.body, "Ship");
        assert!(part.decorators.iter().any(|d| is_name(d, "methods")));
        assert_eq!(part.bases.len(), 1);
        let coil = function(&part.body, "coil");
        assert!(has(coil, "extension"));
        assert!(coil.params[0].hint.as_ref().is_some_and(|h| is_name(h, "Ship")));
        // An extension declares no name of the module, but it is in the module.
        assert!(m.exports.as_ref().is_some_and(|e| e.is_empty()));
        assert!(m.spaces.iter().any(|(n, s, _)| n == "Ship" && s == "M"));
    }

    #[test]
    fn cases_are_fields_and_dots_take_the_type_the_code_says() {
        let m = read(
            "enum Tide { case low, high\n    func f() -> Tide { return .low }\n}\nfunc g(t: Tide) {\n    let x: Tide = .high\n    if t == .low {}\n    switch t {\n    case .high: break\n    default: break\n    }\n}\n",
            "M",
        )
        .unwrap();
        let tide = class(&m.body, "Tide");
        let cases: Vec<&str> = tide.body.iter().filter_map(|s| match s {
            Stmt::Assign { targets, .. } => names_in(&targets[0]).first().map(|_| match &targets[0].kind { ExprKind::Name(n) => n.as_str(), _ => "" }),
            _ => None,
        }).collect();
        assert_eq!(cases, ["low", "high"]);
        let returned = &function(&tide.body, "f").body[0];
        assert!(matches!(returned, Stmt::Return(Some(Expr { kind: ExprKind::Attr(base, n), .. }), _) if n == "low" && is_name(base, "Tide")));
        let g = function(&m.body, "g");
        assert!(matches!(&g.body[0], Stmt::Assign { value: Some(Expr { kind: ExprKind::Attr(base, n), .. }), .. } if n == "high" && is_name(base, "Tide")));
        assert!(g.body.iter().any(|s| matches!(s, Stmt::Match { cases, .. } if matches!(&cases[0].0[0].kind, ExprKind::Attr(_, n) if n == "high"))));
    }

    #[test]
    fn closures_get_their_shorthand_parameters() {
        let m = read("func f(xs: [Ship]) {\n    xs.reduce(0) { $0 + $1.size }\n    xs.map { s in s.name }\n    run { go() }\n}\n", "M").unwrap();
        let f = function(&m.body, "f");
        let lambdas: Vec<&Function> = f
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. }) => args.last().and_then(|a| match &a.value.kind {
                    ExprKind::Func(f) => Some(&**f),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        assert_eq!(lambdas.len(), 3);
        assert_eq!(lambdas[0].params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["$0", "$1"]);
        assert_eq!(lambdas[1].params[0].name, "s");
        assert!(lambdas[2].params.is_empty());
    }

    #[test]
    fn a_call_after_an_operator_is_the_last_operand_s() {
        let m = read("func f() -> Int {\n    return a + self.rest(1) + spin()\n}\nlet g = !s.ok(2)\n", "M").unwrap();
        let Stmt::Return(Some(sum), _) = &function(&m.body, "f").body[0] else { panic!("return") };
        let ExprKind::Binary(_, left, right) = &sum.kind else { panic!("sum") };
        assert!(matches!(&right.kind, ExprKind::Call(f, _) if is_name(f, "spin")));
        let ExprKind::Binary(_, _, rest) = &left.kind else { panic!("first sum") };
        assert!(matches!(&rest.kind, ExprKind::Call(f, _) if matches!(&f.kind, ExprKind::Attr(_, n) if n == "rest")));
        let g = m.body.iter().find_map(|s| if let Stmt::Assign { value: Some(v), .. } = s { Some(v) } else { None }).unwrap();
        assert!(matches!(&g.kind, ExprKind::Call(f, _) if matches!(&f.kind, ExprKind::Attr(_, n) if n == "ok")));
    }

    #[test]
    fn an_extension_of_a_nested_type_is_inside_a_part_of_the_outer_type() {
        let m = read("extension Ship.Deck {\n    func swab() {}\n}\nstruct Mast {}\n", "M").unwrap();
        let outer = class(&m.body, "Ship");
        assert!(outer.decorators.iter().any(|d| is_name(d, "methods")));
        let deck = class(&outer.body, "Deck");
        assert!(deck.decorators.iter().any(|d| is_name(d, "partial")));
        assert!(function(&deck.body, "swab").params[0].hint.as_ref().is_some_and(|h| matches!(&h.kind, ExprKind::Attr(_, d) if d == "Deck")));
        // Every type is a part, which other parts in the module join.
        assert!(class(&m.body, "Mast").decorators.iter().any(|d| is_name(d, "partial")));
    }

    #[test]
    fn a_case_that_holds_values_is_a_class_whose_fields_a_pattern_takes_apart() {
        let m = read("enum Mooring {\n    case tied(Boat, to: Post)\n}\nfunc f(m: Mooring) {\n    if case let .tied(boat, _) = m { boat.sail() }\n}\n", "M").unwrap();
        let tied = class(&class(&m.body, "Mooring").body, "tied");
        assert!(tied.bases.iter().any(|b| matches!(&b.value.kind, ExprKind::Name(n) if n == "Mooring")));
        let fields: Vec<String> = tied.body.iter().filter_map(|s| match s {
            Stmt::Assign { targets, hint: Some(_), .. } => targets.first().and_then(|t| if let ExprKind::Name(n) = &t.kind { Some(n.clone()) } else { None }),
            _ => None,
        }).collect();
        assert_eq!(fields, ["0", "1"]);
        // `boat` is field `0` of the case of `m`.
        let text = format!("{:?}", function(&m.body, "f").body);
        assert!(text.contains("Named(\"boat\"") && text.contains("Attr(Expr { line: 0, kind: Call("));
    }

    #[test]
    fn what_the_grammar_does_not_know_is_blanked_in_place() {
        let code = "@_lifetime(borrow self)\nfunc f(_ x: __owned Ship) -> Int {\n    if unsafe !x.ok { c.resume(returning: ()) }\n    let copy = x\n    nonisolated(unsafe) var n = 0\n    return 0\n}\n";
        let plain = blank(code);
        assert_eq!(plain.len(), code.len());
        assert_eq!(plain.lines().count(), code.lines().count());
        assert!(!plain.contains("@_lifetime") && !plain.contains("__owned") && !plain.contains("unsafe") && !plain.contains("()"));
        assert!(plain.contains("let copy = x"));
        assert!(plain.contains("func f(_ x:         Ship) -> Int {"));
    }

    #[test]
    fn a_declaration_it_does_not_know_is_left_out() {
        let m = read("init() {}\nmacro tied() = #externalMacro(module: \"M\", type: \"T\")\nfunc f() { deinit {} }\n", "M").unwrap();
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Function(f) if f.name == "f")));
    }

    #[test]
    fn a_closure_after_the_parentheses_is_the_last_argument_of_the_call() {
        let m = read("lend(named: \"punt\") { s in s.row() }\nlend { s in s.row() }\n", "M").unwrap();
        let calls: Vec<(String, usize)> = m
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Expr(Expr { kind: ExprKind::Call(f, args), .. }) => Some((format!("{:?}", f.kind), args.len())),
                _ => None,
            })
            .collect();
        assert_eq!(calls[0], (format!("{:?}", ExprKind::Name("lend".into())), 2));
        assert_eq!(calls[1], (format!("{:?}", ExprKind::Name("lend".into())), 1));
    }

    #[test]
    fn parameters_with_a_default_go_after_the_others() {
        let m = read("func lend(named name: String, file: String = #file, line: Int = #line, then: (Int) -> Int = { $0 }, _ work: (Ship) -> Bool) {}\n", "M").unwrap();
        let f = m.body.iter().find_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).unwrap();
        let names: Vec<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["name", "then", "work", "file", "line"]);
    }

    /// `SWIFT_FILE=x.swift cargo test print_tree -- --ignored --nocapture` shows the syntax tree.
    #[test]
    #[ignore]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("SWIFT_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_swift::LANGUAGE.into()).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                let field = n.field_name_for_child(i as u32);
                if c.is_named() || field.is_some() {
                    show(c, depth + 1, field, source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }

    /// `SWIFT_FILE=x.swift cargo test print_facts -- --ignored --nocapture` shows the facts.
    #[test]
    #[ignore]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("SWIFT_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source, "Module").unwrap().body);
    }
}
