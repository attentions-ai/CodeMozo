//! Reads Kotlin with tree-sitter, into the same facts as Java.
//!
//! The linker finds Kotlin code as it finds Java code, by package, and the two see each other.
//! - a package holds classes and also functions and properties of its own, at the top of a file;
//! - `import a.b.Ship` and `import a.b.*` are read as in Java, and `import a.b.Ship as S` names it
//!   `S`. `import a.b.Ship.Companion.make` imports from the class: its companion is part of it;
//! - a method gets `this` as its first parameter; the members of an `object` and of a `companion
//!   object` are marked `classmethod`, as Java's static methods;
//! - an extension function, `fun Ship.sail()`, is marked `extension` and takes the ship as `this`;
//! - the primary constructor is `constructor`. It runs the `init` blocks and the values of the
//!   properties that use its parameters. A parameter written with `val` or `var` is a field;
//! - a property with a getter or a setter is also a `property`, which runs that code;
//! - a lambda is a function written in place. One that names no parameter gets `it`, when it
//!   uses it;
//! - `x is Ship` in a condition says that `x` is a ship from there on, as a smart cast does.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use anyhow::{Context, Result};
use std::cell::RefCell;
use tree_sitter::{Node, Parser};
use super::{Spec, one};

pub static SPEC: Spec = Spec {
    name: "Kotlin",
    claims: |name| name.ends_with(".kt"),
    read: |source, _| one(read(source)),
    builtin: |name| BUILTINS.contains(&name),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    members_bare: true,
    fields_apart: true,
    extensions: true,
    declares: true,
    counted_calls: true,
    java_types: true,
    jvm: true,
    methods: Some(|container, name| method(container, name).or_else(|| crate::lang::java::method(container, name))),
    settings: &[
        "System.getenv",
        "java.lang.System.getenv",
        // All the settings, as a map
        "System.getenv().get",
        "System.getenv().getOrDefault",
        "System.getenv().containsKey",
        "java.lang.System.getenv().get",
        "java.lang.System.getenv().getOrDefault",
        "java.lang.System.getenv().containsKey",
    ],
    setting_maps: &["System.getenv()", "java.lang.System.getenv()"],
    setting_annotations: &["Value"],
    settings_classes: &["ConfigurationProperties"],
    ..Spec::DEFAULT
};


/// How a function type is written as a hint: `A.(B) -> C` is `fun![A, B, C]`, with
/// [`ExprKind::Nothing`] where there is no receiver.
pub const FUNCTION_TYPE: &str = "fun!";

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_kotlin_codanna::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, generics: RefCell::default(), anonymous: RefCell::default() };
    let mut package = String::new();
    let mut package_line = 1;
    let mut imports = Vec::new();
    let mut body = Vec::new();
    let mut spaces = Vec::new();
    for child in children(root) {
        match child.kind() {
            "package_header" => {
                if let Some(name) = children(child).into_iter().find(|n| n.kind() == "identifier") {
                    package = reader.dotted(name);
                    package_line = reader.line(child);
                }
            }
            "import_list" => imports.extend(children(child).into_iter().filter_map(|i| reader.import(i))),
            "import_header" => imports.extend(reader.import(child)),
            "file_annotation" | "shebang_line" => {}
            _ => {
                let mut here = Vec::new();
                reader.declaration(child, Place::Top, &mut here);
                for stmt in &here {
                    for name in top_names(stmt) {
                        spaces.push((name, package.clone(), 0));
                    }
                }
                body.extend(reader.anonymous.take());
                body.extend(here);
            }
        }
    }
    let mut out = Vec::new();
    // The names of the file's own package come first: they hide those of an `import *`.
    out.push(Stmt::From { dotted: package, up: 0, names: Vec::new(), all: true, line: package_line });
    out.extend(imports);
    out.extend(body);
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body: out,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        shared: Vec::new(),
        package: None,
        ..Module::default()
    })
}

/// The names that a statement at the top of a file declares in its package
fn top_names(stmt: &Stmt) -> Vec<String> {
    match stmt {
        Stmt::Class(c) => vec![c.name.clone()],
        Stmt::Function(f) => vec![f.name.clone()],
        Stmt::Assign { targets, .. } => targets
            .iter()
            .filter_map(|t| match &t.kind {
                ExprKind::Name(n) => Some(n.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where a declaration is: at the top of a file, in a class, in an `object` or a companion, or
/// in a function
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Top,
    Class,
    Object,
    Local,
}

struct Reader<'s> {
    source: &'s str,
    /// The type parameters of the classes and functions being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// The classes of `object : Base() { ... }`, written before the statement that makes them
    anonymous: RefCell<Vec<Stmt>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "line_comment" | "multiline_comment" | "comment")).collect()
}

fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    children(node).into_iter().find(|n| n.kind() == kind)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn param(name: &str, line: Line, hint: Option<Expr>) -> Param {
    Param { name: name.to_string(), line, hint, default: None, spread: false }
}

fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "user_type" | "nullable_type" | "function_type" | "parenthesized_type" | "non_nullable_type" | "definitely_non_nullable_type"
            | "dynamic" | "type_reference"
    )
}

/// Whether a node is code that gives a value, and not a word, a type or a list of parts
fn is_value(node: Node) -> bool {
    node.is_named()
        && !is_type(node.kind())
        && !matches!(
            node.kind(),
            "modifiers" | "annotation" | "label" | "type_arguments" | "value_arguments" | "call_suffix" | "navigation_suffix"
                | "indexing_suffix" | "line_comment" | "multiline_comment" | "type_identifier"
        )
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

    fn dotted(&self, node: Node) -> String {
        self.source[node.byte_range()].chars().filter(|c| !c.is_whitespace() && *c != '`').collect()
    }

    // ---------- imports ----------

    /// `import a.b.Ship`, `import a.b.*`, `import a.b.Ship as S`, `import a.b.Ship.Companion.make`
    fn import(&self, node: Node) -> Option<Stmt> {
        let line = self.line(node);
        let path = child(node, "identifier")?;
        let all = children(node).into_iter().any(|n| n.kind() == "wildcard_import");
        let alias = child(node, "import_alias").and_then(|a| children(a).into_iter().next()).map(|a| self.text(a));
        let dotted = self.dotted(path);
        // A companion is part of its class.
        let parts: Vec<&str> = dotted.split('.').filter(|p| *p != "Companion").collect();
        // A package is written in lower case and a class in upper case: `a.b` and `Outer.Inner`.
        let class_at = parts.iter().position(|p| p.starts_with(char::is_uppercase));
        let (space, rest) = match class_at {
            Some(at) => (parts[..at].join("."), parts[at..].to_vec()),
            None if all => (parts.join("."), Vec::new()),
            None => (parts[..parts.len().saturating_sub(1)].join("."), parts[parts.len().saturating_sub(1)..].to_vec()),
        };
        if all {
            let dotted = match rest.is_empty() {
                true => space,
                false => format!("{space}\u{0}{}", rest.join(".")),
            };
            return Some(Stmt::From { dotted, up: 0, names: Vec::new(), all: true, line });
        }
        let (name, around) = rest.split_last()?;
        let dotted = match around.is_empty() {
            true => space,
            false => format!("{space}\u{0}{}", around.join(".")),
        };
        let known_as = alias.unwrap_or_else(|| name.to_string());
        Some(Stmt::From { dotted, up: 0, names: vec![Imported { name: name.to_string(), known_as, line }], all: false, line })
    }

    // ---------- declarations ----------

    /// A declaration or a statement, at the top of a file, in a class or in a function
    fn declaration(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        match node.kind() {
            // The property before reads its `get()` and `set()`.
            "getter" | "setter" if place != Place::Local && owner(node).is_some() => {}
            "class_declaration" | "object_declaration" => {
                if let Some(class) = self.class(node) {
                    out.extend(self.anonymous.take());
                    out.push(Stmt::Class(class));
                }
            }
            "function_declaration" => {
                if let Some(f) = self.function(node, place) {
                    out.extend(self.anonymous.take());
                    out.push(Stmt::Function(f));
                }
            }
            "property_declaration" => self.property(node, place, out),
            "type_alias" => {
                let Some(name) = child(node, "type_identifier") else { return };
                let line = self.line(name);
                let value = children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: Some(name_expr(DECLARES, line)), value });
            }
            _ if place == Place::Local || place == Place::Top => self.statement(node, out),
            _ => {}
        }
    }

    /// Annotations are uses of their types: `@Test` is a use of `Test`.
    fn annotations(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for m in children(node).into_iter().filter(|n| matches!(n.kind(), "modifiers" | "parameter_modifiers")) {
            for a in children(m).into_iter().filter(|n| n.kind() == "annotation") {
                out.push(self.annotation(a));
            }
        }
        out
    }

    fn annotation(&self, a: Node) -> Expr {
        let line = self.line(a);
        let mut parts = Vec::new();
        for c in children(a) {
            match c.kind() {
                "constructor_invocation" => {
                    for p in children(c) {
                        match p.kind() {
                            "value_arguments" => parts.extend(self.args(p).into_iter().map(named_part)),
                            _ => parts.push(self.hint(p)),
                        }
                    }
                }
                "annotation" => parts.push(self.annotation(c)),
                "use_site_target" => {}
                kind if is_type(kind) => parts.push(self.hint(c)),
                _ => parts.extend(children(c).into_iter().filter(|n| n.kind() == "annotation").map(|n| self.annotation(n))),
            }
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    /// The names in `<T, U>` of a class or a function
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

    fn class(&self, node: Node) -> Option<Class> {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let class = self.class_inside(node);
        self.generics.borrow_mut().truncate(depth);
        class
    }

    fn class_inside(&self, node: Node) -> Option<Class> {
        let name_node = child(node, "type_identifier")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let is_object = node.kind() == "object_declaration";
        let decorators = self.annotations(node);
        let mut bases = Vec::new();
        // What the primary constructor runs: the parent's constructor first
        let mut start = Vec::new();
        self.delegations(node, &mut bases, &mut start);
        let mut body = Vec::new();
        let mut params = Vec::new();
        let primary = child(node, "primary_constructor");
        if let Some(primary) = primary {
            for e in self.annotations(primary) {
                body.push(Stmt::Expr(e));
            }
            let list = child(primary, "class_parameters").unwrap_or(primary);
            for p in children(list).into_iter().filter(|n| n.kind() == "class_parameter") {
                let Some(pname) = child(p, "simple_identifier") else { continue };
                let line = self.line(pname);
                let hint = children(p).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                let default = children(p).into_iter().skip_while(|n| !is_type(n.kind())).skip(1).find(|n| is_value(*n)).map(|v| self.expr(v));
                for e in self.annotations(p) {
                    body.push(Stmt::Expr(e));
                }
                // `val name: String` is also a field.
                if child(p, "binding_pattern_kind").is_some() {
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(pname), line)], hint: hint.clone(), value: None });
                }
                params.push(Param { name: self.text(pname), line, hint, default, spread: false });
            }
        }
        let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut init = start;
        let members = children(node).into_iter().find(|n| matches!(n.kind(), "class_body" | "enum_class_body"));
        for m in members.map(children).unwrap_or_default() {
            match m.kind() {
                "enum_entry" => {
                    let Some(n) = child(m, "simple_identifier") else { continue };
                    let line = self.line(n);
                    let args = child(m, "value_arguments").map(|a| self.args(a)).unwrap_or_default();
                    let made = Expr { line, kind: ExprKind::Call(Box::new(name_expr(&name, line)), args) };
                    // An entry with a body is an object of a class of its own.
                    if let Some(own) = child(m, "class_body") {
                        let class = self.class_body_class(&format!("{name}${}", self.text(n)), vec![name_expr(&name, line)], own, line);
                        body.push(Stmt::Class(class));
                    }
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), line)], hint: None, value: Some(made) });
                }
                "anonymous_initializer" => {
                    for s in children(m) {
                        init.extend(self.block(s));
                    }
                }
                "companion_object" => {
                    for c in child(m, "class_body").map(children).unwrap_or_default() {
                        self.member(c, Place::Object, &mut body, &names, &mut init);
                    }
                }
                _ => self.member(m, if is_object { Place::Object } else { Place::Class }, &mut body, &names, &mut init),
            }
        }
        body.extend(self.anonymous.take());
        if primary.is_some() || !init.is_empty() {
            let mut all = vec![param("this", at, None)];
            all.extend(params);
            let header_end = members.map_or(self.end(node), |m| self.line(m));
            body.push(Stmt::Function(Function {
                name: if primary.is_some() { "constructor".into() } else { "initializer".into() },
                line: at,
                end: header_end.max(at),
                params: all,
                returns: None,
                decorators: Vec::new(),
                body: init,
                doc: None,
            }));
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    /// `: Base(x), Face, Other by thing`: the parents, and the call of the parent's constructor
    fn delegations(&self, node: Node, bases: &mut Vec<Arg>, start: &mut Vec<Stmt>) {
        for d in children(node).into_iter().filter(|n| n.kind() == "delegation_specifier") {
            for part in children(d) {
                match part.kind() {
                    "constructor_invocation" => {
                        let Some(ty) = children(part).into_iter().find(|n| is_type(n.kind())) else { continue };
                        let line = self.line(ty);
                        bases.push(Arg { name: None, spread: false, value: self.hint(ty) });
                        let args = child(part, "value_arguments").map(|a| self.args(a)).unwrap_or_default();
                        let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                        let callee = Expr { line, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) };
                        start.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }));
                    }
                    "explicit_delegation" => {
                        for c in children(part) {
                            match c.kind() {
                                kind if is_type(kind) => bases.push(Arg { name: None, spread: false, value: self.hint(c) }),
                                _ => start.push(Stmt::Expr(self.expr(c))),
                            }
                        }
                    }
                    kind if is_type(kind) => bases.push(Arg { name: None, spread: false, value: self.hint(part) }),
                    _ => {}
                }
            }
        }
    }

    /// The class of `object : Base() { ... }` or of an enum entry with a body
    fn class_body_class(&self, name: &str, parents: Vec<Expr>, body_node: Node, line: Line) -> Class {
        let mut body = Vec::new();
        let mut init = Vec::new();
        for m in children(body_node) {
            self.member(m, Place::Class, &mut body, &[], &mut init);
        }
        if !init.is_empty() {
            body.push(Stmt::Function(Function {
                name: "initializer".into(),
                line,
                end: line,
                params: vec![param("this", line, None)],
                returns: None,
                decorators: Vec::new(),
                body: init,
                doc: None,
            }));
        }
        let bases = parents.into_iter().map(|value| Arg { name: None, spread: false, value }).collect();
        Class { name: name.to_string(), line, end: self.end(body_node), bases, decorators: Vec::new(), body, doc: None }
    }

    /// A member of a class. `params` are the names of the primary constructor: a property whose
    /// value uses one is set by the constructor, in `init`.
    fn member(&self, m: Node, place: Place, body: &mut Vec<Stmt>, params: &[String], init: &mut Vec<Stmt>) {
        match m.kind() {
            "property_declaration" if !params.is_empty() && self.uses_any(m, params) => {
                let mut out = Vec::new();
                self.property(m, place, &mut out);
                for stmt in out {
                    match stmt {
                        // The field is the class's, and its value is the constructor's.
                        Stmt::Assign { targets, hint, value } => {
                            body.push(Stmt::Assign { targets, hint, value: None });
                            init.extend(value.map(Stmt::Expr));
                        }
                        other => body.push(other),
                    }
                }
            }
            "secondary_constructor" => {
                let f = self.secondary(m);
                body.extend(self.anonymous.take());
                body.push(Stmt::Function(f));
            }
            "anonymous_initializer" => {
                for s in children(m) {
                    init.extend(self.block(s));
                }
            }
            "companion_object" => {
                for c in child(m, "class_body").map(children).unwrap_or_default() {
                    self.member(c, Place::Object, body, params, init);
                }
            }
            _ => self.declaration(m, place, body),
        }
    }

    /// Whether code uses one of the names
    fn uses_any(&self, node: Node, names: &[String]) -> bool {
        let mut todo = vec![node];
        while let Some(n) = todo.pop() {
            if n.kind() == "simple_identifier" && names.contains(&self.text(n)) && n.parent().is_some_and(|p| p.kind() != "variable_declaration") {
                return true;
            }
            todo.extend(children(n));
        }
        false
    }

    /// `constructor(x: Int) : this("a", x) { ... }`
    fn secondary(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut first = Vec::new();
        let mut params = vec![param("this", at, None)];
        if let Some(list) = child(node, "function_value_parameters") {
            params.extend(self.params(list, &mut first));
        }
        let mut body = first;
        if let Some(call) = child(node, "constructor_delegation_call") {
            let line = self.line(call);
            let args = child(call, "value_arguments").map(|a| self.args(a)).unwrap_or_default();
            let is_super = self.source[call.byte_range()].trim_start().starts_with("super");
            let callee = match is_super {
                true => {
                    let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                    Expr { line, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) }
                }
                false => Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), "constructor".into()) },
            };
            body.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }));
        }
        if let Some(b) = child(node, "statements").or_else(|| child(node, "block")) {
            body.extend(self.block(b));
        }
        let decorators = self.annotations(node);
        Function { name: "constructor".into(), line: at, end: self.end(node), params, returns: None, decorators, body, doc: None }
    }

    /// The parameters of a function, with their default values. Annotations are uses, at the
    /// start of the body.
    fn params(&self, list: Node, first: &mut Vec<Stmt>) -> Vec<Param> {
        let mut out: Vec<Param> = Vec::new();
        let mut spread = false;
        for c in children(list) {
            match c.kind() {
                "parameter_modifiers" => {
                    spread |= children(c).into_iter().any(|m| self.text(m) == "vararg");
                    for a in children(c).into_iter().filter(|n| n.kind() == "annotation") {
                        first.push(Stmt::Expr(self.annotation(a)));
                    }
                }
                "parameter" => {
                    let Some(name) = child(c, "simple_identifier") else { continue };
                    let hint = children(c).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                    // `vararg names: String` takes any number of strings.
                    out.push(Param { name: self.text(name), line: self.line(name), hint, default: None, spread });
                    spread = false;
                }
                _ if is_value(c) => {
                    if let Some(last) = out.last_mut() {
                        last.default = Some(self.expr(c));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn function(&self, node: Node, place: Place) -> Option<Function> {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let f = self.function_inside(node, place);
        self.generics.borrow_mut().truncate(depth);
        f
    }

    fn function_inside(&self, node: Node, place: Place) -> Option<Function> {
        let name_node = child(node, "simple_identifier")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let mut decorators = self.annotations(node);
        let mut params = Vec::new();
        let receiver = node.child_by_field_name("receiver").or_else(|| child(node, "receiver_type"));
        match receiver {
            // `fun Ship.sail()`: the ship is `this`.
            Some(r) => {
                let hint = children(r).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                params.push(param("this", at, hint));
                decorators.push(name_expr("extension", at));
            }
            None if matches!(place, Place::Class | Place::Object) => params.push(param("this", at, None)),
            None => {}
        }
        if place == Place::Object {
            decorators.push(name_expr("classmethod", at));
        }
        let mut first = Vec::new();
        if let Some(list) = child(node, "function_value_parameters") {
            params.extend(self.params(list, &mut first));
        }
        let returns = children(node)
            .into_iter()
            .skip_while(|n| n.kind() != "function_value_parameters")
            .find(|n| is_type(n.kind()))
            .map(|t| self.hint(t));
        let mut body = first;
        if let Some(b) = child(node, "function_body") {
            body.extend(self.function_body(b));
        }
        Some(Function { name, line: at, end: self.end(node), params, returns, decorators, body, doc: None })
    }

    /// `{ ... }` or `= value`
    fn function_body(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for c in children(node) {
            match c.kind() {
                "statements" | "block" => out.extend(self.block(c)),
                _ => out.push(Stmt::Return(Some(self.expr(c)), self.line(c))),
            }
        }
        out
    }

    /// `val name: Type = value`, with a getter or a setter, or `val (a, b) = pair` in a function
    fn property(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        let receiver = child(node, "receiver_type");
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        for e in self.annotations(node) {
            out.push(Stmt::Expr(e));
        }
        let declared = child(node, "variable_declaration");
        let many = child(node, "multi_variable_declaration");
        let hint = declared.and_then(|d| children(d).into_iter().find(|n| is_type(n.kind()))).map(|t| self.hint(t));
        let value_node = children(node).into_iter().skip_while(|n| !matches!(n.kind(), "variable_declaration" | "multi_variable_declaration")).skip(1).find(|n| is_value(*n) && !matches!(n.kind(), "getter" | "setter" | "property_delegate" | "type_constraints"));
        let delegate = child(node, "property_delegate");
        let value = value_node.map(|v| self.expr(v));
        let delegated = delegate.map(|d| Expr { line: self.line(d), kind: ExprKind::Other(children(d).into_iter().map(|e| self.expr(e)).collect()) });
        let mut accessors: Vec<Node> = children(node).into_iter().filter(|n| matches!(n.kind(), "getter" | "setter")).collect();
        // The grammar puts a `get()` on its own line beside the property.
        let mut next = node.next_named_sibling();
        while let Some(n) = next {
            match n.kind() {
                "getter" | "setter" => accessors.push(n),
                k if k.contains("comment") => {}
                _ => break,
            }
            next = n.next_named_sibling();
        }
        // The setter first: the getter returns, and code after a return does not run.
        accessors.sort_by_key(|a| a.kind() == "getter");
        if let Some(many) = many {
            let parts: Vec<Expr> = children(many)
                .into_iter()
                .filter_map(|v| child(v, "simple_identifier"))
                .map(|n| name_expr(&self.text(n), self.line(n)))
                .collect();
            let line = self.line(many);
            let target = Expr { line, kind: ExprKind::Tuple(parts) };
            out.push(Stmt::Assign { targets: vec![target], hint: Some(name_expr(DECLARES, line)), value: value.or(delegated) });
            self.generics.borrow_mut().truncate(depth);
            return;
        }
        let Some(name) = declared.and_then(|d| child(d, "simple_identifier")) else {
            self.generics.borrow_mut().truncate(depth);
            return;
        };
        let text = self.text(name);
        let line = self.line(name);
        // An extension property is a function of the type it extends.
        if let Some(r) = receiver {
            let rhint = children(r).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
            // Its getter's code: a setter of an extension property is rare.
            let mut code = Vec::new();
            for a in accessors.iter().filter(|a| a.kind() == "getter") {
                code.extend(self.accessor(*a, &text, hint.clone(), Place::Top).map(|f| f.body).unwrap_or_default());
            }
            code.extend(value.map(|v| Stmt::Return(Some(v), line)));
            out.push(Stmt::Function(Function {
                name: text,
                line,
                end: self.end(node),
                params: vec![param("this", line, rhint)],
                returns: hint,
                decorators: vec![name_expr("extension", line), name_expr("property", line)],
                body: code,
                doc: None,
            }));
            self.generics.borrow_mut().truncate(depth);
            return;
        }
        let local = place == Place::Local;
        let declares = if local { Some(hint.clone().unwrap_or_else(|| name_expr(DECLARES, line))) } else { hint.clone() };
        let value = match (value, delegated) {
            (Some(v), _) => Some(v),
            (None, Some(d)) => Some(d),
            (None, None) => None,
        };
        out.push(Stmt::Assign { targets: vec![name_expr(&text, line)], hint: declares, value });
        // A `get()` and a `set()` are the methods `getName` and `setName` that Java sees.
        if !local {
            for a in &accessors {
                if let Some(f) = self.accessor(*a, &text, hint.clone(), place) {
                    out.push(Stmt::Function(f));
                }
            }
        }
        self.generics.borrow_mut().truncate(depth);
    }

    /// The method of `get() = ...` or `set(value) { ... }`. `field` is the value kept, and a
    /// setter gets the new one.
    fn accessor(&self, node: Node, name: &str, hint: Option<Expr>, place: Place) -> Option<Function> {
        let body = child(node, "function_body")?;
        let line = self.line(node);
        let getter = node.kind() == "getter";
        let mut params = if place == Place::Top { Vec::new() } else { vec![param("this", line, None)] };
        if !getter {
            let value = child(node, "parameter_with_optional_type").and_then(|p| child(p, "simple_identifier")).or_else(|| child(node, "simple_identifier"));
            let value = value.map(|v| self.text(v)).unwrap_or_else(|| "value".into());
            params.push(param(&value, line, hint.clone()));
        }
        let field = hint.clone().unwrap_or_else(|| name_expr(DECLARES, line));
        let mut code = vec![Stmt::Assign { targets: vec![name_expr("field", line)], hint: Some(field), value: None }];
        code.extend(self.function_body(body));
        let mut decorators = Vec::new();
        if place == Place::Object {
            decorators.push(name_expr("classmethod", line));
        }
        let name = jvm_name(name, getter);
        let returns = if getter { hint } else { None };
        Some(Function { name, line, end: self.end(node), params, returns, decorators, body: code, doc: None })
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "statements" | "block" | "control_structure_body" => {
                for c in children(node) {
                    match c.kind() {
                        "statements" | "block" => out.extend(self.block(c)),
                        _ => self.statement(c, &mut out),
                    }
                }
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let mut here = Vec::new();
        self.statement_inside(node, &mut here);
        // An anonymous class made in the statement is defined just before it.
        out.extend(self.anonymous.take());
        out.extend(here);
    }

    fn statement_inside(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "statements" | "block" | "control_structure_body" => out.extend(self.block(node)),
            "property_declaration" => self.property(node, Place::Local, out),
            "class_declaration" | "object_declaration" | "function_declaration" | "type_alias" => self.declaration(node, Place::Local, out),
            "assignment" => self.assignment(node, out),
            "for_statement" => {
                let mut target = self.plain(node);
                let mut hint = None;
                let mut over = self.plain(node);
                let mut body = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "variable_declaration" => {
                            if let Some(n) = child(c, "simple_identifier") {
                                target = name_expr(&self.text(n), self.line(n));
                            }
                            hint = children(c).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                        }
                        "multi_variable_declaration" => {
                            let parts = children(c).into_iter().filter_map(|v| child(v, "simple_identifier")).map(|n| name_expr(&self.text(n), self.line(n))).collect();
                            target = Expr { line: self.line(c), kind: ExprKind::Tuple(parts) };
                        }
                        "control_structure_body" => body = self.block(c),
                        "annotation" | "label" => {}
                        _ => over = self.expr(c),
                    }
                }
                if let Some(hint) = hint {
                    body.insert(0, Stmt::Assign { targets: vec![target.clone()], hint: Some(hint), value: None });
                }
                out.push(Stmt::For { target, over, body, other: Vec::new() });
            }
            "while_statement" | "do_while_statement" => {
                let mut test = self.plain(node);
                let mut body = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "control_structure_body" => body = self.block(c),
                        _ => test = self.expr(c),
                    }
                }
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "if_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("consequence").map(|b| self.block(b)).unwrap_or_default();
                let other = node.child_by_field_name("alternative").map(|b| self.block(b)).unwrap_or_default();
                out.push(Stmt::If { test, body, other });
            }
            "try_expression" => out.push(self.try_statement(node)),
            "jump_expression" => {
                let word = self.source[node.byte_range()].trim_start();
                let value = children(node).into_iter().find(|n| n.kind() != "label").map(|e| self.expr(e));
                if word.starts_with("return") {
                    out.push(Stmt::Return(value, line));
                } else if word.starts_with("throw") {
                    out.push(Stmt::Raise(value.into_iter().collect()));
                } else {
                    out.push(Stmt::Jump);
                }
            }
            "getter" | "setter" => {
                for b in children(node).into_iter().filter(|n| n.kind() == "function_body") {
                    out.extend(self.function_body(b).into_iter().map(|s| match s {
                        Stmt::Return(Some(e), _) => Stmt::Expr(e),
                        other => other,
                    }));
                }
            }
            "label" | "annotation" => {}
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// `a = b`, `a.b = c`, `a[i] = c`, `a += b`
    fn assignment(&self, node: Node, out: &mut Vec<Stmt>) {
        let Some(left) = child(node, "directly_assignable_expression") else { return };
        let right = children(node).into_iter().filter(|n| n.id() != left.id()).find(|n| is_value(*n));
        let target = self.assignable(left);
        let value = right.map(|r| self.expr(r)).unwrap_or(self.plain(node));
        let mut cursor = node.walk();
        let operator = node.children(&mut cursor).find(|c| !c.is_named()).map(|c| self.text(c)).unwrap_or_else(|| "=".into());
        match operator.as_str() {
            "=" => out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) }),
            _ => out.push(Stmt::Change(target, value)),
        }
    }

    fn assignable(&self, node: Node) -> Expr {
        let parts = children(node);
        match &parts[..] {
            [one] if one.kind() == "simple_identifier" => name_expr(&self.text(*one), self.line(*one)),
            [one] => self.expr(*one),
            [base @ .., last] => {
                let base_expr = match base {
                    [b] => self.expr(*b),
                    _ => self.plain(node),
                };
                self.suffixed(base_expr, *last)
            }
            [] => self.plain(node),
        }
    }

    /// `base.name`, `base[i]` or `base(...)`, by the suffix
    fn suffixed(&self, base: Expr, suffix: Node) -> Expr {
        let line = self.line(suffix);
        match suffix.kind() {
            "navigation_suffix" => match child(suffix, "simple_identifier") {
                Some(name) => Expr { line: self.line(name), kind: ExprKind::Attr(Box::new(base), self.text(name)) },
                None => Expr { line, kind: ExprKind::Other(vec![base]) },
            },
            "indexing_suffix" => Expr { line, kind: ExprKind::Index(Box::new(base), children(suffix).into_iter().map(|k| self.expr(k)).collect()) },
            _ => Expr { line, kind: ExprKind::Other(vec![base, self.expr(suffix)]) },
        }
    }

    fn try_statement(&self, node: Node) -> Stmt {
        let mut body = Vec::new();
        let mut catches = Vec::new();
        let mut last = Vec::new();
        for c in children(node) {
            match c.kind() {
                "statements" | "block" => body.extend(self.block(c)),
                "catch_block" => {
                    let known_as = child(c, "simple_identifier").map(|n| self.text(n));
                    let error = children(c).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                    let code = children(c).into_iter().filter(|n| matches!(n.kind(), "statements" | "block")).flat_map(|b| self.block(b)).collect();
                    catches.push(Catch { error, known_as, body: code });
                }
                "finally_block" => {
                    for b in children(c) {
                        last.extend(self.block(b));
                    }
                }
                _ => {}
            }
        }
        Stmt::Try { body, catches, other: Vec::new(), last }
    }

    /// Code run in place: a function written there and called at once, which sees the names
    /// around it. Its value is that of its last statement.
    fn run_in_place(&self, node: Node, mut code: Vec<Stmt>) -> Expr {
        let line = self.line(node);
        if let Some(Stmt::Expr(e)) = code.last().cloned() {
            code.pop();
            code.push(Stmt::Return(Some(e), line));
        }
        if let [Stmt::Return(Some(e), _)] = &code[..] {
            return e.clone();
        }
        let f = Function { name: String::new(), line, end: self.end(node), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
        Expr { line, kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in children(list) {
            match a.kind() {
                "value_argument" => {
                    let parts: Vec<Node> = children(a).into_iter().filter(|n| n.kind() != "annotation").collect();
                    let mut cursor = a.walk();
                    let named = a.children(&mut cursor).any(|c| !c.is_named() && c.kind() == "=");
                    match &parts[..] {
                        [name, value] if named => out.push(Arg { name: Some(self.text(*name)), spread: false, value: self.expr(*value) }),
                        [value, ..] => out.push(Arg { name: None, spread: value.kind() == "spread_expression", value: self.expr(*value) }),
                        [] => {}
                    }
                }
                "annotated_lambda" | "lambda_literal" => out.push(Arg { name: None, spread: false, value: self.expr(a) }),
                _ => {}
            }
        }
        out
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "simple_identifier" => Name(self.text(node)),
            "this_expression" => match child(node, "type_identifier") {
                // `this@Outer` is the object of the class around.
                Some(outer) => Cast(Box::new(Expr { line, kind: Other(Vec::new()) }), Box::new(self.hint(outer))),
                None => Name("this".into()),
            },
            "super_expression" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "navigation_expression" => {
                let parts = children(node);
                let (Some(base), Some(suffix)) = (parts.first(), parts.last()) else { return self.plain(node) };
                if parts.len() < 2 {
                    return self.expr(*base);
                }
                return self.suffixed(self.expr(*base), *suffix);
            }
            "call_expression" => {
                let parts = children(node);
                let Some(callee_node) = parts.first() else { return self.plain(node) };
                let callee = self.expr(*callee_node);
                let mut args = Vec::new();
                let mut keys = Vec::new();
                for suffix in parts.iter().skip(1).filter(|n| n.kind() == "call_suffix") {
                    for c in children(*suffix) {
                        match c.kind() {
                            "value_arguments" => args.extend(self.args(c)),
                            "annotated_lambda" | "lambda_literal" => args.push(Arg { name: None, spread: false, value: self.expr(c) }),
                            "type_arguments" => keys.extend(children(c).into_iter().map(|k| self.hint(k))),
                            _ => {}
                        }
                    }
                }
                let at = callee.line;
                let gets_lambda = args.last().is_some_and(|a| matches!(a.value.kind, Func(_)));
                let callee = match callee.kind {
                    // `apply { ... }` in a method is `this.apply { ... }`.
                    Name(ref n) if gets_lambda && matches!(n.as_str(), "apply" | "also" | "let" | "takeIf" | "takeUnless") => {
                        Expr { line: at, kind: Attr(Box::new(name_expr("this", at)), n.clone()) }
                    }
                    _ => callee,
                };
                // `listOf<Ship>()` is read as Java's `new ArrayList<Ship>()`, and `Box<Ship>(x)`
                // makes a box of ships. The types given to another function, as in
                // `moshi.adapter<Ship>()`, are left out: the call is what counts.
                let keeps = match &callee.kind {
                    Name(n) => n.starts_with(char::is_uppercase) || makes(n).is_some(),
                    _ => false,
                };
                let callee = match keeps && !keys.is_empty() {
                    true => Expr { line: at, kind: Index(Box::new(callee), keys) },
                    false => callee,
                };
                return Expr { line: at, kind: Call(Box::new(callee), args) };
            }
            "annotated_lambda" => {
                let parts: Vec<Expr> = children(node).into_iter().filter(|n| n.kind() == "annotation").map(|a| self.annotation(a)).collect();
                let Some(lambda) = child(node, "lambda_literal") else { return Expr { line, kind: Other(parts) } };
                if parts.is_empty() {
                    return self.expr(lambda);
                }
                let mut all = parts;
                all.push(self.expr(lambda));
                Other(all)
            }
            "lambda_literal" => Func(Box::new(self.lambda(node))),
            "anonymous_function" => {
                let mut first = Vec::new();
                let params = child(node, "function_value_parameters").map(|l| self.params(l, &mut first)).unwrap_or_default();
                let mut body = first;
                if let Some(b) = child(node, "function_body") {
                    body.extend(self.function_body(b));
                }
                Func(Box::new(Function { name: String::new(), line, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None }))
            }
            "string_literal" | "line_string_literal" | "multi_line_string_literal" => {
                let values: Vec<Expr> = children(node)
                    .into_iter()
                    .filter_map(|c| match c.kind() {
                        "interpolated_expression" => children(c).first().map(|e| self.expr(*e)),
                        "interpolated_identifier" => Some(name_expr(&self.text(c), self.line(c))),
                        _ => None,
                    })
                    .collect();
                match values.is_empty() {
                    true => Text(children(node).into_iter().filter(|c| c.kind() == "string_content").map(|c| self.text(c)).collect()),
                    false => Other(values),
                }
            }
            "integer_literal" => match self.text(node).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "null_literal" => Nothing,
            "boolean_literal" | "character_literal" | "real_literal" | "long_literal" | "hex_literal" | "bin_literal"
            | "unsigned_literal" => Plain,
            "parenthesized_expression" => return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "as_expression" => {
                let parts = children(node);
                let value = parts.first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                match parts.iter().find(|n| is_type(n.kind())) {
                    // `x as? Ship` may give null, but a ship is all it can be.
                    Some(t) => Cast(Box::new(value), Box::new(self.hint(*t))),
                    None => return value,
                }
            }
            "check_expression" => {
                let parts = children(node);
                let value = parts.first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                let ty = parts.iter().find(|n| is_type(n.kind()));
                let negated = self.source[node.byte_range()].contains("!is");
                let mut out = vec![value.clone()];
                match ty {
                    Some(t) => {
                        let hint = self.hint(*t);
                        // `x is Ship`: from here `x` is a ship.
                        if let (Name(name), false) = (&value.kind, negated) {
                            let cast = Expr { line, kind: Cast(Box::new(value.clone()), Box::new(hint.clone())) };
                            out.push(Expr { line, kind: Named(name.clone(), Box::new(cast)) });
                        }
                        out.push(Expr { line, kind: Other(vec![hint]) });
                    }
                    None => out.extend(parts.iter().skip(1).map(|p| self.expr(*p))),
                }
                Other(out)
            }
            "elvis_expression" => {
                let parts = children(node);
                let left = parts.first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                let right = parts.get(1).map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                Choice { yes: Box::new(left), test: Box::new(Expr { line, kind: Plain }), no: Box::new(right) }
            }
            "infix_expression" => {
                let parts = children(node);
                match &parts[..] {
                    [left, op, right] if op.kind() == "simple_identifier" => {
                        let name = self.text(*op);
                        let left = self.expr(*left);
                        let right = self.expr(*right);
                        match is_infix_builtin(&name) {
                            true => Other(vec![left, right]),
                            false => {
                                let callee = Expr { line: self.line(*op), kind: Attr(Box::new(left), name) };
                                Call(Box::new(callee), vec![Arg { name: None, spread: false, value: right }])
                            }
                        }
                    }
                    _ => Other(parts.into_iter().map(|p| self.expr(p)).collect()),
                }
            }
            "conjunction_expression" | "disjunction_expression" => {
                let parts = children(node);
                let op = if node.kind() == "conjunction_expression" { "and" } else { "or" };
                let left = parts.first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                let right = parts.get(1).map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                Binary(op.into(), Box::new(left), Box::new(right))
            }
            "additive_expression" | "multiplicative_expression" | "comparison_expression" | "equality_expression"
            | "range_expression" | "range_until_expression" => {
                let parts = children(node);
                let mut cursor = node.walk();
                let op = node.children(&mut cursor).find(|c| !c.is_named()).map(|c| self.text(c)).unwrap_or_default();
                let left = parts.first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                let right = parts.get(1).map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                Binary(op, Box::new(left), Box::new(right))
            }
            "prefix_expression" | "postfix_expression" | "spread_expression" => {
                return children(node).into_iter().find(|n| is_value(*n)).map(|e| self.expr(e)).unwrap_or(self.plain(node));
            }
            "indexing_expression" => {
                let parts = children(node);
                let base = parts.first().map(|b| self.expr(*b)).unwrap_or(self.plain(node));
                let keys = parts.iter().filter(|n| n.kind() == "indexing_suffix").flat_map(|s| children(*s)).map(|k| self.expr(k)).collect();
                Index(Box::new(base), keys)
            }
            "callable_reference" => {
                let parts = children(node);
                let name = parts.iter().rfind(|n| n.kind() == "simple_identifier");
                let base = parts.iter().find(|n| n.kind() != "simple_identifier");
                match (base, name) {
                    // `Ship::sail` is a use of the method, and `::sail` of the function.
                    (Some(b), Some(n)) => return Expr { line: self.line(*n), kind: Attr(Box::new(self.hint(*b)), self.text(*n)) },
                    (None, Some(n)) => return name_expr(&self.text(*n), self.line(*n)),
                    // `Ship::class` is a `KClass<Ship>`.
                    (Some(b), None) => {
                        let ty = self.hint(*b);
                        let kclass = Expr { line, kind: Index(Box::new(name_expr("KClass", line)), vec![ty.clone()]) };
                        Cast(Box::new(Expr { line, kind: Other(vec![ty]) }), Box::new(kclass))
                    }
                    (None, None) => Plain,
                }
            }
            "if_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let yes = node.child_by_field_name("consequence").map(|b| self.run_in_place(b, self.block(b))).unwrap_or(self.plain(node));
                let no = node.child_by_field_name("alternative").map(|b| self.run_in_place(b, self.block(b))).unwrap_or(Expr { line, kind: Nothing });
                Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) }
            }
            "when_expression" => return self.when(node),
            "try_expression" => return self.run_in_place(node, vec![self.try_statement(node)]),
            "jump_expression" => Other(children(node).into_iter().filter(|n| n.kind() != "label").map(|e| self.expr(e)).collect()),
            "object_literal" => {
                let mut bases = Vec::new();
                let mut start = Vec::new();
                self.delegations(node, &mut bases, &mut start);
                let first = bases.first().map_or("Object".to_string(), |b| plain_type(&b.value));
                let name = format!("{first}${line}");
                let own = match child(node, "class_body") {
                    Some(body) => self.class_body_class(&name, bases.into_iter().map(|b| b.value).collect(), body, line),
                    None => Class { name: name.clone(), line, end: line, bases, decorators: Vec::new(), body: Vec::new(), doc: None },
                };
                self.anonymous.borrow_mut().push(Stmt::Class(own));
                let mut parts: Vec<Expr> = start.into_iter().filter_map(|s| if let Stmt::Expr(e) = s { Some(e) } else { None }).collect();
                parts.push(name_expr(&name, line));
                Cast(Box::new(Expr { line, kind: Other(parts) }), Box::new(name_expr(&name, line)))
            }
            "collection_literal" => List(children(node).into_iter().map(|v| self.expr(v)).collect()),
            "annotated_expression" | "labeled_expression" => {
                let parts = children(node);
                let mut out: Vec<Expr> = parts.iter().filter(|n| n.kind() == "annotation").map(|a| self.annotation(*a)).collect();
                match parts.iter().rfind(|n| is_value(**n)) {
                    Some(e) if out.is_empty() => return self.expr(*e),
                    Some(e) => out.push(self.expr(*e)),
                    None => {}
                }
                Other(out)
            }
            "assignment" => {
                let mut out = Vec::new();
                self.assignment(node, &mut out);
                return self.run_in_place(node, out);
            }
            kind if is_type(kind) => return self.hint(node),
            "type_identifier" => return self.hint(node),
            "label" | "annotation" => Other(Vec::new()),
            _ => Other(children(node).into_iter().filter(|n| is_value(*n) || is_type(n.kind())).map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    /// `when (x) { is Ship -> x.sail(); else -> ... }`: each branch runs in place, where its
    /// type test says what `x` is.
    fn when(&self, node: Node) -> Expr {
        let line = self.line(node);
        let mut parts = Vec::new();
        let mut subject: Option<Expr> = None;
        let mut code_before = Vec::new();
        if let Some(s) = child(node, "when_subject") {
            let declared = child(s, "variable_declaration").and_then(|v| child(v, "simple_identifier"));
            let value = children(s).into_iter().find(|n| is_value(*n) && n.kind() != "variable_declaration").map(|v| self.expr(v));
            match (declared, value) {
                // `when (val s = load())` declares `s`.
                (Some(n), value) => {
                    let name = name_expr(&self.text(n), self.line(n));
                    code_before.push(Expr { line, kind: ExprKind::Named(self.text(n), Box::new(value.unwrap_or(self.plain(s)))) });
                    subject = Some(name);
                }
                (None, Some(v)) => {
                    parts.push(v.clone());
                    subject = Some(v);
                }
                (None, None) => {}
            }
        }
        parts.extend(code_before);
        for entry in children(node).into_iter().filter(|n| n.kind() == "when_entry") {
            let mut code = Vec::new();
            for part in children(entry) {
                match part.kind() {
                    "when_condition" => {
                        for c in children(part) {
                            match c.kind() {
                                "type_test" => {
                                    let Some(t) = children(c).into_iter().find(|n| is_type(n.kind())) else { continue };
                                    let hint = self.hint(t);
                                    let negated = self.source[c.byte_range()].trim_start().starts_with('!');
                                    if let (Some(Expr { kind: ExprKind::Name(name), line: at }), false) = (&subject, negated) {
                                        let cast = Expr { line: *at, kind: ExprKind::Cast(Box::new(name_expr(name, *at)), Box::new(hint.clone())) };
                                        code.push(Stmt::Expr(Expr { line: hint.line, kind: ExprKind::Named(name.clone(), Box::new(cast)) }));
                                    }
                                    parts.push(Expr { line: hint.line, kind: ExprKind::Other(vec![hint]) });
                                }
                                "range_test" => parts.extend(children(c).into_iter().map(|e| self.expr(e))),
                                _ => parts.push(self.expr(c)),
                            }
                        }
                    }
                    "control_structure_body" => code.extend(self.block(part)),
                    _ => {}
                }
            }
            parts.push(self.run_in_place(entry, code));
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        let mut body = Vec::new();
        match child(node, "lambda_parameters") {
            Some(list) => {
                for p in children(list) {
                    match p.kind() {
                        "variable_declaration" => {
                            let Some(n) = child(p, "simple_identifier") else { continue };
                            let hint = children(p).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t));
                            params.push(param(&self.text(n), self.line(n), hint));
                        }
                        // `{ (a, b) -> ... }` takes one value and names its parts.
                        "multi_variable_declaration" => {
                            let line = self.line(p);
                            let hidden = format!("part!{}", params.len());
                            params.push(param(&hidden, line, None));
                            let parts = children(p).into_iter().filter_map(|v| child(v, "simple_identifier")).map(|n| name_expr(&self.text(n), self.line(n))).collect();
                            body.push(Stmt::Assign {
                                targets: vec![Expr { line, kind: ExprKind::Tuple(parts) }],
                                hint: Some(name_expr(DECLARES, line)),
                                value: Some(name_expr(&hidden, line)),
                            });
                        }
                        _ => {}
                    }
                }
            }
            None if self.uses_it(node) => params.push(param("it", at, None)),
            None => {}
        }
        let mut code = Vec::new();
        if let Some(s) = child(node, "statements") {
            code = self.block(s);
        }
        // The last value is what the lambda gives back.
        if let Some(Stmt::Expr(e)) = code.last().cloned() {
            code.pop();
            code.push(Stmt::Return(Some(e.clone()), e.line));
        }
        body.extend(code);
        Function { name: String::new(), line: at, end: self.end(node), params, returns: None, decorators: vec![name_expr("lambda", at)], body, doc: None }
    }

    /// Whether a lambda uses `it`, not counting the lambdas inside it that have their own
    fn uses_it(&self, node: Node) -> bool {
        let mut todo = children(node);
        while let Some(n) = todo.pop() {
            match n.kind() {
                "simple_identifier" if &self.source[n.byte_range()] == "it" => return true,
                "lambda_literal" if child(n, "lambda_parameters").is_none() => {}
                _ => todo.extend(children(n)),
            }
        }
        false
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type_identifier" | "simple_identifier" if self.generics.borrow().contains(&self.text(node)) => Plain,
            "type_identifier" | "simple_identifier" => Name(self.text(node)),
            "user_type" => {
                let mut base: Option<Expr> = None;
                let mut keys = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "type_identifier" | "simple_user_type" => {
                            let name_node = if c.kind() == "simple_user_type" { child(c, "type_identifier").unwrap_or(c) } else { c };
                            let name = self.text(name_node);
                            base = Some(match base {
                                None if self.generics.borrow().contains(&name) => Expr { line, kind: Plain },
                                None => name_expr(&name, line),
                                Some(b) => Expr { line, kind: Attr(Box::new(b), name) },
                            });
                            keys.clear();
                            if c.kind() == "simple_user_type" {
                                keys.extend(child(c, "type_arguments").map(children).unwrap_or_default().into_iter().map(|k| self.hint(k)));
                            }
                        }
                        "type_arguments" => keys.extend(children(c).into_iter().map(|k| self.hint(k))),
                        _ => {}
                    }
                }
                let base = base.unwrap_or(self.plain(node));
                if keys.is_empty() || matches!(base.kind, Plain) {
                    return base;
                }
                Index(Box::new(base), keys)
            }
            "type_projection" => return children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node)),
            "nullable_type" | "parenthesized_type" | "non_nullable_type" | "definitely_non_nullable_type" | "type_reference" => {
                return children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node));
            }
            "function_type" => {
                let receiver = node
                    .child_by_field_name("receiver")
                    .or_else(|| child(node, "receiver_type"))
                    .and_then(|r| children(r).into_iter().find(|n| is_type(n.kind())))
                    .map(|t| self.hint(t))
                    .unwrap_or(Expr { line, kind: Nothing });
                let mut keys = vec![receiver];
                if let Some(list) = child(node, "function_type_parameters") {
                    for p in children(list) {
                        let ty = if is_type(p.kind()) { Some(p) } else { children(p).into_iter().find(|n| is_type(n.kind())) };
                        keys.push(ty.map(|t| self.hint(t)).unwrap_or(self.plain(p)));
                    }
                }
                let ret = children(node).into_iter().rfind(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node));
                keys.push(ret);
                Index(Box::new(name_expr(FUNCTION_TYPE, line)), keys)
            }
            _ => Plain,
        };
        Expr { line, kind }
    }
}

/// The infix functions of Kotlin itself, which make pairs, ranges and numbers
fn is_infix_builtin(name: &str) -> bool {
    matches!(name, "to" | "until" | "downTo" | "step" | "and" | "or" | "xor" | "shl" | "shr" | "ushr" | "inv" | "rangeTo" | "rangeUntil" | "zip")
}

/// The last name of a type, for the name of an anonymous class
fn plain_type(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Attr(_, n) => n.clone(),
        ExprKind::Index(base, _) => plain_type(base),
        _ => "Object".into(),
    }
}

/// The property that Java's `getName()`, `setName(x)` or `isOpen()` means
pub fn property_of(method: &str) -> Option<String> {
    if method.starts_with("is") && method[2..].starts_with(char::is_uppercase) {
        return Some(method.to_string());
    }
    let rest = method.strip_prefix("get").or_else(|| method.strip_prefix("set"))?;
    let mut chars = rest.chars();
    let first = chars.next().filter(|c| c.is_uppercase())?;
    Some(first.to_lowercase().chain(chars).collect())
}

/// The name Java gives the getter or setter of a property: `getName`, or `isOpen` for `isOpen`
fn jvm_name(name: &str, getter: bool) -> String {
    let is = name.strip_prefix("is").filter(|rest| rest.starts_with(char::is_uppercase));
    let mut cap = name.chars();
    let upper = cap.next().map(|c| c.to_uppercase().chain(cap).collect::<String>()).unwrap_or_default();
    match (getter, is) {
        (true, Some(_)) => name.to_string(),
        (true, None) => format!("get{upper}"),
        (false, Some(rest)) => format!("set{rest}"),
        (false, None) => format!("set{upper}"),
    }
}

/// The property a `get()` or `set()` beside it belongs to
fn owner(node: Node) -> Option<Node> {
    let mut back = node.prev_named_sibling();
    while let Some(n) = back {
        match n.kind() {
            "property_declaration" => return Some(n),
            "getter" | "setter" => {}
            k if k.contains("comment") => {}
            _ => return None,
        }
        back = n.prev_named_sibling();
    }
    None
}

/// What an attribute of a reflection type gives: `Ship::class.java` is a Java `Class`.
pub fn class_attr(ty: &str, name: &str) -> Option<&'static str> {
    match (ty, name) {
        ("KClass", "java" | "javaObjectType" | "javaPrimitiveType") => Some("Class"),
        ("Class", "kotlin") => Some("KClass"),
        _ => None,
    }
}

/// The functions of Kotlin that run a lambda on a value: `x.let { it }`, `x.apply { this }`
pub fn is_scope_function(name: &str) -> bool {
    matches!(name, "let" | "also" | "apply" | "run" | "takeIf" | "takeUnless" | "use")
}

/// Whether a scope function gives its lambda the value as `this`, and not as `it`
pub fn gives_this(name: &str) -> bool {
    matches!(name, "apply" | "run" | "with")
}

/// Functions of Kotlin itself that any file sees without an import
pub const BUILTINS: &[&str] = &[
    "println", "print", "require", "requireNotNull", "check", "checkNotNull", "error", "TODO", "lazy", "repeat", "listOf",
    "mutableListOf", "arrayListOf", "emptyList", "setOf", "mutableSetOf", "emptySet", "hashSetOf", "linkedSetOf", "mapOf",
    "mutableMapOf", "emptyMap", "hashMapOf", "linkedMapOf", "arrayOf", "emptyArray", "intArrayOf", "byteArrayOf", "longArrayOf",
    "charArrayOf", "arrayOfNulls", "sequenceOf", "emptySequence", "sequence", "buildString", "buildList", "buildMap", "buildSet",
    "with", "run", "maxOf", "minOf", "assert", "synchronized", "runCatching", "Pair", "Triple", "IntArray", "ByteArray",
    "LongArray", "CharArray", "BooleanArray", "Array", "ArrayList", "HashMap", "LinkedHashMap", "HashSet", "LinkedHashSet",
    "StringBuilder", "Regex", "Result", "suspend", "lazyOf", "iterator", "generateSequence", "listOfNotNull", "setOfNotNull",
    "require", "use", "also", "apply", "let", "takeIf", "takeUnless", "Any", "Unit", "Nothing", "Int", "Long", "Short",
    "Byte", "Double", "Float", "Boolean", "Char", "String", "Comparable", "Iterable", "Collection", "List", "MutableList",
    "Set", "MutableSet", "Map", "MutableMap", "Sequence", "Throwable", "Exception", "RuntimeException",
    "IllegalArgumentException", "IllegalStateException", "IndexOutOfBoundsException", "NoSuchElementException",
    "UnsupportedOperationException", "NullPointerException", "ArithmeticException", "ClassCastException",
    "NumberFormatException", "AssertionError", "Error", "Annotation", "Enum", "Number", "CharSequence", "Lazy",
];

/// The lists and maps that Kotlin's own functions make: `mutableListOf<Ship>()`
pub fn makes(name: &str) -> Option<bool> {
    match name {
        "listOf" | "mutableListOf" | "arrayListOf" | "emptyList" | "setOf" | "mutableSetOf" | "emptySet" | "hashSetOf"
        | "linkedSetOf" | "arrayOf" | "emptyArray" | "sequenceOf" | "emptySequence" | "listOfNotNull" | "buildList" | "buildSet" => Some(false),
        "mapOf" | "mutableMapOf" | "emptyMap" | "hashMapOf" | "linkedMapOf" | "buildMap" => Some(true),
        _ => None,
    }
}

/// What a method of a Kotlin list gives back, when it is the list or one of its things
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, each, one};
    Some(match (container, name) {
        (_, "apply" | "also" | "takeIf" | "takeUnless") => one(container.clone()),
        (
            Ty::Each(_),
            "filter" | "filterNot" | "filterNotNull" | "sortedBy" | "sortedByDescending" | "sortedWith" | "sorted" | "distinct"
            | "distinctBy" | "take" | "takeLast" | "drop" | "dropLast" | "takeWhile" | "dropWhile" | "reversed" | "asSequence"
            | "asIterable" | "toList" | "toMutableList" | "toSet" | "toMutableSet" | "onEach" | "shuffled" | "plus" | "minus"
            | "subList" | "asReversed" | "filterIsInstance" | "iterator" | "listIterator" | "toTypedArray" | "toHashSet",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "first" | "last" | "single" | "firstOrNull" | "lastOrNull" | "singleOrNull" | "find" | "findLast" | "get" | "getOrNull"
            | "elementAt" | "elementAtOrNull" | "random" | "randomOrNull" | "removeAt" | "removeFirst" | "removeLast"
            | "removeFirstOrNull" | "removeLastOrNull" | "maxBy" | "minBy" | "maxByOrNull" | "minByOrNull" | "maxWith" | "minWith"
            | "next" | "previous" | "getOrElse" | "max" | "min" | "maxOrNull" | "minOrNull" | "component1" | "component2",
        ) => v.clone(),
        (Ty::Each(_), "chunked" | "windowed") => each(one(container.clone())),
        (Ty::Dict(_, v), "get" | "getValue" | "getOrPut" | "getOrDefault" | "remove" | "put" | "getOrElse") => v.clone(),
        (Ty::Dict(_, v), "values") => each(v.clone()),
        (Ty::Dict(k, _), "keys") => each(k.clone()),
        (Ty::Dict(..), "filter" | "filterKeys" | "filterValues" | "toMap" | "toMutableMap" | "plus" | "minus" | "toSortedMap") => one(container.clone()),
        _ => return None,
    })
}

/// The methods of a Kotlin list or map whose lambda gets its things: each value the lambda takes
pub fn passes_items(container: &crate::types::Ty, name: &str) -> Option<Vec<crate::types::Val>> {
    use crate::types::{Ty, one};
    match (container, name) {
        (_, "let" | "also" | "takeIf" | "takeUnless" | "use") => Some(vec![one(container.clone())]),
        (
            Ty::Each(v),
            "forEach" | "map" | "mapNotNull" | "flatMap" | "filter" | "filterNot" | "any" | "all" | "none" | "count" | "first"
            | "firstOrNull" | "last" | "lastOrNull" | "find" | "findLast" | "single" | "singleOrNull" | "sortedBy"
            | "sortedByDescending" | "groupBy" | "associateBy" | "associateWith" | "associate" | "sumOf" | "maxByOrNull"
            | "minByOrNull" | "maxBy" | "minBy" | "maxOf" | "minOf" | "onEach" | "partition" | "takeWhile" | "dropWhile"
            | "distinctBy" | "indexOfFirst" | "indexOfLast" | "removeAll" | "retainAll" | "removeIf" | "mapTo" | "flatMapTo"
            | "filterTo" | "mapNotNullTo" | "sortBy" | "sortByDescending" | "joinToString" | "joinTo" | "chunked" | "forEachRemaining"
            | "toSortedSet" | "zipWithNext" | "takeLastWhile" | "dropLastWhile" | "firstNotNullOf" | "firstNotNullOfOrNull" | "flatten",
        ) => Some(vec![v.clone()]),
        (Ty::Each(v), "forEachIndexed" | "mapIndexed" | "filterIndexed" | "mapIndexedNotNull") => Some(vec![Vec::new(), v.clone()]),
        (Ty::Each(v), "fold") => Some(vec![Vec::new(), v.clone()]),
        (Ty::Each(v), "reduce" | "sortedWith" | "compareBy") => Some(vec![v.clone(), v.clone()]),
        (Ty::Dict(k, v), "forEach") => Some(vec![k.clone(), v.clone()]),
        (Ty::Dict(_, v), "getOrPut" | "mapValues" | "filterValues") => Some(vec![v.clone()]),
        (Ty::Dict(k, _), "filterKeys" | "mapKeys") => Some(vec![k.clone()]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class<'m>(m: &'m Module, name: &str) -> &'m Class {
        m.body.iter().find_map(|s| if let Stmt::Class(c) = s { (c.name == name).then_some(c) } else { None }).expect("class")
    }

    fn function<'m>(body: &'m [Stmt], name: &str) -> &'m Function {
        body.iter().find_map(|s| if let Stmt::Function(f) = s { (f.name == name).then_some(f) } else { None }).expect("function")
    }

    #[test]
    fn reads_packages_classes_and_extensions() {
        let m = read(
            "package harbor.rope\n\nimport harbor.knot.Knot as K\nimport harbor.knot.*\n\nclass Rope(val kind: String, n: Int) : Spool(n), Coiled {\n    val total = n + 1\n    companion object { fun make() = Rope(\"a\", 1) }\n    fun coil(): Int = kind.length\n}\nfun String.knotted(): K = K(this)\n",
        )
        .unwrap();
        assert!(m.spaces.iter().any(|(n, s, _)| n == "Rope" && s == "harbor.rope"));
        assert!(m.body.iter().any(|s| matches!(s, Stmt::From { names, .. } if names.first().is_some_and(|i| i.known_as == "K"))));
        let rope = class(&m, "Rope");
        assert_eq!(rope.bases.len(), 2);
        let make = function(&rope.body, "make");
        assert!(make.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "classmethod")));
        let constructor = function(&rope.body, "constructor");
        assert_eq!(constructor.params.len(), 3);
        assert!(rope.body.iter().any(|s| matches!(s, Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "kind"))));
        let knotted = function(&m.body, "knotted");
        assert_eq!(knotted.params[0].name, "this");
        assert!(knotted.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "extension")));
    }

    #[test]
    fn lambdas_get_it_only_when_they_use_it() {
        let m = read("fun f(xs: List<Rope>) {\n    xs.forEach { it.coil() }\n    xs.map { r -> r.kind }\n    run { g() }\n}\n").unwrap();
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
        assert_eq!(lambdas[0].params[0].name, "it");
        assert_eq!(lambdas[1].params[0].name, "r");
        assert!(lambdas[2].params.is_empty());
    }
}

