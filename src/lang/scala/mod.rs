//! Reads Scala with tree-sitter, into the same facts as Java and Kotlin.
//!
//! The linker finds Scala code as it finds Java code, by package, and the languages of the JVM see
//! each other.
//! - a package holds classes, traits and objects, and in Scala 3 functions and values of its own.
//!   `package a.b` and then `package c` is the package `a.b.c`, which also sees what `a.b` holds;
//! - `import a.b.Ship`, `import a.b._`, `import a.b.*`, `import a.b.{Ship, Berth => B}` and
//!   `import a.b.Ship.make` are read as in Kotlin. An import whose first name the file knows, as
//!   `import Ship._`, starts from what that name is. An import in a class or a function counts there;
//! - an `object` is a class whose members are marked `classmethod`, as Java's static methods. The
//!   members and parents of a companion object join its class;
//! - each parameter of a class is a field. The primary constructor is `constructor`: it calls the
//!   parent's constructor and runs the statements of the class body. `def this(...)` is another one;
//! - a `def` without parameters, as `def size: Int`, is a `property`;
//! - an `extension (s: Ship)` gives its methods the ship as their first parameter, marked
//!   `extension`;
//! - a lambda is a function written in place, and so is `_.name`, with a parameter for each `_`;
//! - in a `case` of a `match`, `s: Ship` declares `s` as a ship, and `Some(s)` takes `s` out of an
//!   option;
//! - Scala's own lists, sets and options are read as Java's `List`, and its maps as Java's `Map`,
//!   which the linker knows.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use crate::lang::kotlin::FUNCTION_TYPE;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use tree_sitter::{Node, Parser};
use super::{Spec, one};

pub static SPEC: Spec = Spec {
    name: "Scala",
    claims: |name| super::ends(name, &[".scala", ".sc"]),
    read: |source, _| one(read(source)),
    builtin: |name| BUILTINS.contains(&name),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    space_variables: true,
    members_bare: true,
    extensions: true,
    declares: true,
    counted_calls: true,
    java_types: true,
    jvm: true,
    methods: Some(|container, name| method(container, name).or_else(|| crate::lang::java::method(container, name))),
    // The settings of the environment, as `sys.env("PORT")`. `sys.props` holds the properties of the
    // Java machine instead.
    settings: &[
        "sys.env",
        "sys.env.get",
        "sys.env.getOrElse",
        "sys.env.contains",
        "scala.sys.env",
        "scala.sys.env.get",
        "scala.sys.env.getOrElse",
        "scala.sys.env.contains",
        "System.getenv",
        "java.lang.System.getenv",
    ],
    ..Spec::DEFAULT
};

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_scala::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader {
        source,
        generics: RefCell::default(),
        anonymous: RefCell::default(),
        pending: RefCell::default(),
        holes: RefCell::default(),
        known: RefCell::default(),
        selves: RefCell::default(),
        stars: RefCell::default(),
        package: RefCell::default(),
        opened: RefCell::default(),
    };
    let mut unit = Unit::default();
    reader.unit(root, String::new(), &mut unit);
    let mut out = Vec::new();
    // The names of the file's own package come first: they hide those of an `import *`. A package
    // that the file is inside also counts, as `a.b` for `package a.b` and then `package c`.
    if unit.packages.is_empty() {
        unit.packages.push((String::new(), 1));
    }
    for (package, line) in unit.packages.iter().rev() {
        out.push(Stmt::From { dotted: package.clone(), up: 0, names: Vec::new(), all: true, line: *line });
    }
    out.extend(unit.imports);
    out.extend(reader.stars.take());
    out.extend(unit.body);
    let exports = unit.spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body: out,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces: unit.spaces,
        ..Module::default()
    })
}

/// What a file holds, as it is read
#[derive(Default)]
struct Unit {
    /// Each package that the file is in, with its line, the outermost first
    packages: Vec<(String, Line)>,
    imports: Vec<Stmt>,
    body: Vec<Stmt>,
    spaces: Vec<(String, String, usize)>,
}

/// Where a declaration is: at the top of a file, in a class, in an object, or in a function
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
    /// The classes of `new Base { ... }`, written before the statement that makes them
    anonymous: RefCell<Vec<Stmt>>,
    /// The types given to a method, as `Ship` in `decode[Ship](text)`: uses, written before the
    /// statement, so that the call keeps what it gives back
    pending: RefCell<Vec<Expr>>,
    /// For each argument being read, how many `_` it has: `_.name` is a function of one parameter
    holes: RefCell<Vec<usize>>,
    /// What each name that the file imports or defines is, for an import that starts with it
    known: RefCell<HashMap<String, String>>,
    /// The names that a class gives itself, as `self` in `self: Ship =>`, which mean `this`
    selves: RefCell<Vec<String>>,
    /// The imports of all the names of something, written in a class or a function. The linker
    /// looks for such names only in the imports of the file, so they count in the whole file.
    stars: RefCell<Vec<Stmt>>,
    /// The package of the code being read. An import may start with a name of it.
    package: RefCell<String>,
    /// The packages and objects that the file imports all of, as `a.b` for `import a.b._`. An
    /// import may start with a name of one of them, as `import NoWhitespace._` after `import a._`.
    opened: RefCell<Vec<String>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "comment" | "block_comment")).collect()
}

fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    children(node).into_iter().find(|n| n.kind() == kind)
}

/// The named children of a node in one field, as each list of parameters
fn fields<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).filter(|n| n.is_named()).collect()
}

/// Whether a node has a word among its own, as `case` in `case class`
fn has_word(node: Node, word: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| !c.is_named() && c.kind() == word)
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
        "type_identifier" | "stable_type_identifier" | "generic_type" | "projected_type" | "function_type" | "tuple_type"
            | "compound_type" | "infix_type" | "annotated_type" | "lazy_parameter_type" | "repeated_parameter_type"
            | "applied_constructor_type" | "existential_type" | "capturing_type" | "named_tuple_type" | "match_type"
            | "type_lambda" | "structural_type" | "literal_type" | "singleton_type"
    )
}

/// Whether a node declares something in a class or a file, and is no statement
fn is_definition(kind: &str) -> bool {
    matches!(
        kind,
        "class_definition" | "trait_definition" | "object_definition" | "enum_definition" | "function_definition"
            | "function_declaration" | "val_definition" | "var_definition" | "val_declaration" | "var_declaration"
            | "type_definition" | "extension_definition" | "given_definition" | "import_declaration" | "package_object"
    )
}

/// An operator that sets what is on its left, as `+=`
fn is_assigning(op: &str) -> bool {
    op.len() >= 2 && op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=" | "===" | "=!=")
}

/// The operators that compare and join truths, and `-`. Every other operator is a method, which a
/// class of the code may have, as `path / "a"` or `str ++ other`. The test framework utest writes
/// `test("a") - { ... }`, where `-` is a method of what `test.apply` gives: the linker takes calling
/// an object for making one, and would link the `-` of `test` itself.
fn is_plain_operator(op: &str) -> bool {
    matches!(op, "==" | "!=" | "eq" | "ne" | "&&" | "||" | "-")
}

/// Whether an expression is text written in the code, as `"a"` or `s"a $b"`
fn is_text(node: Node) -> bool {
    matches!(node.kind(), "string" | "interpolated_string_expression")
}

/// Code that gives the value of its last statement: a function written there and called at once,
/// which sees the names around it
fn returns_last(code: &mut Vec<Stmt>) {
    if let Some(Stmt::Expr(e)) = code.last().cloned() {
        code.pop();
        code.push(Stmt::Return(Some(e.clone()), e.line));
    }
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

    /// The anonymous classes and the uses of types that the statement just read made, which come
    /// before it
    fn before(&self) -> Vec<Stmt> {
        let mut out: Vec<Stmt> = self.anonymous.take();
        let uses = self.pending.take();
        if let Some(first) = uses.first() {
            let line = first.line;
            out.push(Stmt::Expr(Expr { line, kind: ExprKind::Other(uses) }));
        }
        out
    }

    // ---------- files and packages ----------

    /// The definitions of a file, or of a package written with braces, in `package`
    fn unit(&self, node: Node, package: String, unit: &mut Unit) {
        let mut package = package;
        // What the classes of this level are, for an import that starts with one
        let mut at = package.clone();
        for c in children(node) {
            match c.kind() {
                "package_clause" if c.child_by_field_name("body").is_none() => {
                    let name = c.child_by_field_name("name").map(|n| self.dotted(n)).unwrap_or_default();
                    at = if at.is_empty() { name } else { format!("{at}.{name}") };
                }
                "class_definition" | "trait_definition" | "object_definition" | "enum_definition" => {
                    if let Some(name) = c.child_by_field_name("name") {
                        let name = self.text(name);
                        let full = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
                        self.known.borrow_mut().insert(name, full);
                    }
                }
                _ => {}
            }
        }
        let mut here = Vec::new();
        let mut objects = Vec::new();
        for c in children(node) {
            *self.package.borrow_mut() = package.clone();
            match c.kind() {
                "package_clause" => {
                    let name = c.child_by_field_name("name").map(|n| self.dotted(n)).unwrap_or_default();
                    let full = if package.is_empty() { name } else { format!("{package}.{name}") };
                    unit.packages.push((full.clone(), self.line(c)));
                    match c.child_by_field_name("body") {
                        Some(body) => self.unit(body, full, unit),
                        None => package = full,
                    }
                }
                // `package object rope { ... }` holds what the package `rope` holds.
                "package_object" => {
                    let Some(name) = c.child_by_field_name("name") else { continue };
                    let name = self.text(name);
                    let full = if package.is_empty() { name } else { format!("{package}.{name}") };
                    unit.packages.push((full.clone(), self.line(c)));
                    if let Some(body) = c.child_by_field_name("body") {
                        self.unit(body, full, unit);
                    }
                }
                "import_declaration" => unit.imports.extend(self.imports(c)),
                _ => {
                    let mut stmts = Vec::new();
                    self.declaration(c, Place::Top, &mut stmts, &mut objects);
                    here.extend(self.before());
                    here.extend(stmts);
                }
            }
        }
        merge_companions(&mut here, &objects);
        for stmt in &here {
            for name in top_names(stmt) {
                unit.spaces.push((name, package.clone(), 0));
            }
        }
        unit.body.extend(here);
    }

    // ---------- imports ----------

    /// `import a.b.Ship`, `import a.b._`, `import a.b.{Ship, Berth => B, Dock => _}`, and several
    /// of them, with commas
    fn imports(&self, node: Node) -> Vec<Stmt> {
        let line = self.line(node);
        let mut out = Vec::new();
        let mut path: Vec<String> = Vec::new();
        let mut done = false;
        let mut cursor = node.walk();
        let parts: Vec<Node> = node.children(&mut cursor).collect();
        for c in parts {
            match c.kind() {
                "identifier" | "operator_identifier" => path.push(self.text(c)),
                "," => {
                    if !done && !path.is_empty() {
                        out.extend(self.import(&path, None, false, line));
                    }
                    path.clear();
                    done = false;
                }
                "namespace_wildcard" | "wildcard" => {
                    out.extend(self.import(&path, None, true, line));
                    done = true;
                }
                "namespace_selectors" => {
                    for s in children(c) {
                        match s.kind() {
                            "identifier" | "operator_identifier" => {
                                let mut full = path.clone();
                                full.push(self.text(s));
                                out.extend(self.import(&full, None, false, line));
                            }
                            "arrow_renamed_identifier" | "as_renamed_identifier" => {
                                let (Some(name), Some(alias)) = (s.child_by_field_name("name"), s.child_by_field_name("alias")) else { continue };
                                // `Dock => _` hides `Dock`.
                                if alias.kind() == "wildcard" {
                                    continue;
                                }
                                let mut full = path.clone();
                                full.push(self.text(name));
                                out.extend(self.import(&full, Some(self.text(alias)), false, line));
                            }
                            "namespace_wildcard" | "wildcard" => out.extend(self.import(&path, None, true, line)),
                            _ => {}
                        }
                    }
                    done = true;
                }
                // `import a.b.Ship as S`
                "as_renamed_identifier" => {
                    let (Some(name), Some(alias)) = (c.child_by_field_name("name"), c.child_by_field_name("alias")) else { continue };
                    let mut full = path.clone();
                    full.push(self.text(name));
                    if alias.kind() != "wildcard" {
                        out.extend(self.import(&full, Some(self.text(alias)), false, line));
                    }
                    done = true;
                }
                _ => {}
            }
        }
        if !done && !path.is_empty() {
            out.extend(self.import(&path, None, false, line));
        }
        out
    }

    /// One import, by its path. A package is written in lower case and a class or an object in
    /// upper case: `a.b` and `Outer.Inner`. `a.b.syntax._` may also be all of the object `syntax`
    /// of the package `a.b`, and `a.b.syntax.f` the `f` of that object: the one of the two that
    /// the code has counts.
    ///
    /// The import of all of a path that starts with a name that the file does not know may start in
    /// the package of the code, or in a package or object that the file imports all of:
    /// `import Common._` in the package `a.b` may be `a.b.Common._`. Each of them is given too. The
    /// linker looks in such imports in order, and takes the first that has the name.
    fn import(&self, path: &[String], alias: Option<String>, all: bool, line: Line) -> Vec<Stmt> {
        let parts = self.full_path(path);
        if parts.is_empty() {
            return Vec::new();
        }
        if !all && let Some(name) = parts.last() {
            let known_as = alias.clone().unwrap_or_else(|| name.clone());
            self.known.borrow_mut().insert(known_as, parts.join("."));
        }
        let mut out = self.import_at(&parts, alias.clone(), all, line);
        let package = self.package.borrow().clone();
        // `import harbor.knot._` in the package `harbor.rope` starts at the top.
        let top = |first: &String| matches!(first.as_str(), "scala" | "java" | "javax") || package.split('.').next() == Some(first.as_str());
        let relative = all && parts == path && path.first().is_some_and(|first| !top(first));
        if relative {
            let opened = self.opened.borrow().clone();
            let mut starts: Vec<String> = opened.into_iter().rev().collect();
            starts.insert(0, package.clone());
            starts.retain(|s| !s.is_empty());
            starts.dedup();
            for start in starts {
                let mut inner: Vec<String> = start.split('.').map(String::from).collect();
                inner.extend(parts.iter().cloned());
                out.extend(self.import_at(&inner, alias.clone(), all, line));
            }
        }
        if all {
            self.opened.borrow_mut().push(parts.join("."));
        }
        out
    }

    /// One import, by its whole path
    fn import_at(&self, parts: &[String], alias: Option<String>, all: bool, line: Line) -> Vec<Stmt> {
        let class_at = parts.iter().position(|p| p.starts_with(char::is_uppercase));
        let (space, rest) = match class_at {
            Some(at) => (parts[..at].join("."), parts[at..].to_vec()),
            None if all => (parts.join("."), Vec::new()),
            None => (parts[..parts.len() - 1].join("."), parts[parts.len() - 1..].to_vec()),
        };
        if all {
            let star = |dotted| Stmt::From { dotted, up: 0, names: Vec::new(), all: true, line };
            if let (true, [around @ .., object]) = (rest.is_empty(), &parts[..])
                && !around.is_empty()
            {
                return vec![star(space), star(format!("{}\u{0}{object}", around.join(".")))];
            }
            let dotted = match rest.is_empty() {
                true => space,
                false => format!("{space}\u{0}{}", rest.join(".")),
            };
            return vec![star(dotted)];
        }
        let Some((name, around)) = rest.split_last() else { return Vec::new() };
        let dotted = match around.is_empty() {
            true => space,
            false => format!("{space}\u{0}{}", around.join(".")),
        };
        let known_as = alias.unwrap_or_else(|| name.to_string());
        let from = |dotted| Stmt::From { dotted, up: 0, names: vec![Imported { name: name.to_string(), known_as: known_as.clone(), line }], all: false, line };
        if let (None, [around @ .., object, _]) = (class_at, &parts[..])
            && !around.is_empty()
        {
            return vec![from(dotted), from(format!("{}\u{0}{object}", around.join(".")))];
        }
        vec![from(dotted)]
    }

    /// The whole path of an import: `_root_.a.b` is `a.b`, and `Ship._` is the path of the `Ship`
    /// that the file imports or defines
    fn full_path(&self, path: &[String]) -> Vec<String> {
        let Some(first) = path.first() else { return Vec::new() };
        if first == "_root_" {
            return path[1..].to_vec();
        }
        match self.known.borrow().get(first) {
            Some(full) => full.split('.').map(String::from).chain(path[1..].iter().cloned()).collect(),
            None => path.to_vec(),
        }
    }

    // ---------- declarations ----------

    /// A declaration or a statement, at the top of a file, in a class or in a function.
    /// `objects` gets the line of each object, whose members may join a class.
    fn declaration(&self, node: Node, place: Place, out: &mut Vec<Stmt>, objects: &mut Vec<Line>) {
        match node.kind() {
            "class_definition" | "trait_definition" | "object_definition" | "enum_definition" => {
                if let Some(class) = self.class(node) {
                    if node.kind() == "object_definition" {
                        objects.push(class.line);
                    }
                    out.extend(self.before());
                    out.push(Stmt::Class(class));
                }
            }
            "function_definition" | "function_declaration" => {
                if let Some(f) = self.function(node, place, &[]) {
                    out.extend(self.before());
                    out.push(Stmt::Function(f));
                }
            }
            "val_definition" | "var_definition" | "val_declaration" | "var_declaration" => self.value(node, place, out),
            "type_definition" => {
                let Some(name) = node.child_by_field_name("name") else { return };
                let line = self.line(name);
                let value = node.child_by_field_name("type").map(|t| self.hint(t));
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: Some(name_expr(DECLARES, line)), value });
            }
            "extension_definition" => self.extension(node, place, out),
            "given_definition" => self.given(node, place, out),
            "import_declaration" => {
                for import in self.imports(node) {
                    match import {
                        Stmt::From { all: true, .. } => self.stars.borrow_mut().push(import),
                        one => out.push(one),
                    }
                }
            }
            "end_marker" => {}
            _ if place == Place::Local || place == Place::Top => self.statement(node, out),
            _ => {}
        }
    }

    /// Annotations are uses of their types: `@Test` is a use of `Test`.
    fn annotations(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for a in children(node).into_iter().filter(|n| n.kind() == "annotation") {
            out.push(self.annotation(a));
        }
        if let Some(m) = child(node, "modifiers") {
            for a in children(m).into_iter().filter(|n| n.kind() == "annotation") {
                out.push(self.annotation(a));
            }
        }
        out
    }

    fn annotation(&self, a: Node) -> Expr {
        let line = self.line(a);
        let mut parts = Vec::new();
        if let Some(name) = a.child_by_field_name("name") {
            parts.push(self.hint(name));
        }
        for list in fields(a, "arguments") {
            parts.extend(self.args(list).into_iter().map(named_part));
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    /// Whether a definition has a modifier, as `implicit`
    fn has_modifier(&self, node: Node, word: &str) -> bool {
        child(node, "modifiers").is_some_and(|m| self.source[m.byte_range()].split_whitespace().any(|w| w == word))
    }

    /// The names in `[T, +U]` of a class or a function
    fn type_params(&self, node: Node) -> Vec<String> {
        let mut out = Vec::new();
        for list in fields(node, "type_parameters").into_iter().filter(|n| n.kind() == "type_parameters") {
            for name in fields(list, "name") {
                out.push(self.text(name));
            }
            for p in children(list) {
                if let Some(name) = p.child_by_field_name("name").filter(|_| p.kind() != "identifier") {
                    out.push(self.text(name));
                }
            }
        }
        out
    }

    /// Reads what `inside` reads, with the type parameters of `node` known as such
    fn with_generics<T>(&self, node: Node, inside: impl FnOnce() -> T) -> T {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let out = inside();
        self.generics.borrow_mut().truncate(depth);
        out
    }

    fn class(&self, node: Node) -> Option<Class> {
        self.with_generics(node, || self.class_inside(node))
    }

    fn class_inside(&self, node: Node) -> Option<Class> {
        let name_node = node.child_by_field_name("name")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let is_object = node.kind() == "object_definition";
        let decorators = self.annotations(node);
        let mut bases = Vec::new();
        // What the primary constructor runs: the parent's constructor first
        let mut start = Vec::new();
        if let Some(extend) = node.child_by_field_name("extend") {
            self.extends(extend, &mut bases, &mut start);
        }
        let mut body = Vec::new();
        let mut params = Vec::new();
        let lists = fields(node, "class_parameters");
        let primary = !lists.is_empty();
        for list in lists {
            let mut first = Vec::new();
            for p in self.params(list, &mut first) {
                // Each parameter of a class is a field that its code reads.
                body.push(Stmt::Assign { targets: vec![name_expr(&p.name, p.line)], hint: p.hint.clone(), value: None });
                params.push(p);
            }
            body.extend(first);
        }
        let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut init = start;
        let selves = self.selves.borrow().len();
        if let Some(members) = node.child_by_field_name("body") {
            let place = if is_object { Place::Object } else { Place::Class };
            self.members(members, place, &name, &mut body, &names, &mut init);
        }
        self.selves.borrow_mut().truncate(selves);
        body.extend(self.before());
        // `implicit class Rich(s: Ship) { def sail() = ... }` gives each ship the method `sail`.
        // The ship comes first, with a name of its own: `s` in the method is still the field.
        if node.kind() == "class_definition"
            && self.has_modifier(node, "implicit")
            && let [receiver] = &params[..]
        {
            for m in body.iter_mut() {
                if let Stmt::Function(f) = m
                    && f.name != "constructor"
                    && f.params.first().is_some_and(|p| p.name == "this")
                {
                    f.params[0] = Param { name: "receiver!".into(), default: None, spread: false, ..receiver.clone() };
                    f.decorators.push(name_expr("extension", f.line));
                }
            }
        }
        if primary || !init.is_empty() {
            let mut all = vec![param("this", at, None)];
            all.extend(params);
            let header_end = node.child_by_field_name("body").map_or(self.end(node), |b| self.line(b));
            body.push(Stmt::Function(Function {
                name: if primary { "constructor".into() } else { "initializer".into() },
                line: at,
                end: header_end.max(at),
                params: all,
                returns: None,
                decorators: if is_object { vec![name_expr("classmethod", at)] } else { Vec::new() },
                body: init,
                doc: None,
            }));
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    /// `extends Base(x) with Face`: the parents, and the call of the parent's constructor
    fn extends(&self, node: Node, bases: &mut Vec<Arg>, start: &mut Vec<Stmt>) {
        let mut last: Option<Line> = None;
        for part in children(node) {
            match part.kind() {
                "arguments" => {
                    let line = last.unwrap_or(self.line(part));
                    let args = self.args(part);
                    let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                    let callee = Expr { line, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) };
                    start.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }));
                }
                kind if is_type(kind) => {
                    let base = self.base_type(part);
                    last = Some(self.line(part));
                    bases.push(Arg { name: None, spread: false, value: base });
                }
                _ => {}
            }
        }
    }

    /// A parent as written after `extends`: `Base`, `Base[T]` or `Base(x)` in Scala 3
    fn base_type(&self, node: Node) -> Expr {
        match node.kind() {
            "applied_constructor_type" => children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node)),
            _ => self.hint(node),
        }
    }

    /// The members of a class, an object, a trait or an enum. `params` are the names of the class's
    /// parameters: a field whose value uses one is set by the constructor, in `init`.
    fn members(&self, node: Node, place: Place, class: &str, body: &mut Vec<Stmt>, params: &[String], init: &mut Vec<Stmt>) {
        let mut here = Vec::new();
        let mut objects = Vec::new();
        for m in children(node) {
            match m.kind() {
                "val_definition" | "var_definition"
                    if !params.is_empty() && m.child_by_field_name("value").is_some_and(|v| self.uses_any(v, params)) =>
                {
                    let mut got = Vec::new();
                    self.value(m, place, &mut got);
                    for stmt in got {
                        match stmt {
                            // The field is the class's, and its value is the constructor's.
                            Stmt::Assign { targets, hint, value } => {
                                here.push(Stmt::Assign { targets, hint, value: None });
                                init.extend(value.map(Stmt::Expr));
                            }
                            other => here.push(other),
                        }
                    }
                }
                "function_definition" if m.child_by_field_name("name").is_some_and(|n| self.text(n) == "this") => {
                    here.extend(self.before());
                    here.push(Stmt::Function(self.auxiliary(m)));
                }
                "enum_case_definitions" => self.cases_of_enum(m, class, &mut here),
                // `self: Ship =>` names the object `self`, and says what it must also be.
                "self_type" => {
                    if let Some(alias) = child(m, "identifier") {
                        self.selves.borrow_mut().push(self.text(alias));
                    }
                    for t in children(m).into_iter().filter(|n| is_type(n.kind())) {
                        here.push(Stmt::Expr(self.hint(t)));
                    }
                }
                kind if is_definition(kind) => self.declaration(m, place, &mut here, &mut objects),
                "end_marker" => {}
                _ => {
                    let mut code = Vec::new();
                    self.statement(m, &mut code);
                    init.extend(code);
                }
            }
        }
        here.extend(self.before());
        merge_companions(&mut here, &objects);
        share_imports(&mut here, init);
        body.extend(here);
    }

    /// The cases of an enum: `case High, Low` are its values, and `case Tow(n: Int)` a class
    /// inside it, whose parent is the enum
    fn cases_of_enum(&self, node: Node, enum_name: &str, out: &mut Vec<Stmt>) {
        for case in children(node) {
            let Some(name_node) = case.child_by_field_name("name") else { continue };
            let name = self.text(name_node);
            let line = self.line(name_node);
            let mut bases = Vec::new();
            let mut start = Vec::new();
            if let Some(extend) = case.child_by_field_name("extend") {
                self.extends(extend, &mut bases, &mut start);
            }
            match case.kind() {
                "full_enum_case" => {
                    let mut body = Vec::new();
                    let mut params = vec![param("this", line, None)];
                    for list in fields(case, "class_parameters") {
                        let mut first = Vec::new();
                        for p in self.params(list, &mut first) {
                            body.push(Stmt::Assign { targets: vec![name_expr(&p.name, p.line)], hint: p.hint.clone(), value: None });
                            params.push(p);
                        }
                        body.extend(first);
                    }
                    if bases.is_empty() {
                        bases.push(Arg { name: None, spread: false, value: name_expr(enum_name, line) });
                    }
                    body.push(Stmt::Function(Function {
                        name: "constructor".into(),
                        line,
                        end: self.end(case),
                        params,
                        returns: None,
                        decorators: Vec::new(),
                        body: start,
                        doc: None,
                    }));
                    out.push(Stmt::Class(Class { name, line, end: self.end(case), bases, decorators: Vec::new(), body, doc: None }));
                }
                _ => {
                    // `case High extends Tide(5)` makes a `Tide` with 5.
                    let args = start
                        .into_iter()
                        .find_map(|s| match s {
                            Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. }) => Some(args),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let made = Expr { line, kind: ExprKind::Call(Box::new(name_expr(enum_name, line)), args) };
                    out.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: None, value: Some(made) });
                }
            }
        }
    }

    /// Whether code uses one of the names, not as the name of a member
    fn uses_any(&self, node: Node, names: &[String]) -> bool {
        let mut todo = vec![node];
        while let Some(n) = todo.pop() {
            let member = n.parent().is_some_and(|p| p.kind() == "field_expression" && p.child_by_field_name("field").is_some_and(|f| f.id() == n.id()));
            if n.kind() == "identifier" && !member && names.contains(&self.text(n)) {
                return true;
            }
            todo.extend(children(n));
        }
        false
    }

    /// `def this(x: Int) = this("a", x)`: another constructor of the class
    fn auxiliary(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut first = Vec::new();
        let mut params = vec![param("this", at, None)];
        for list in fields(node, "parameters").into_iter().filter(|n| n.kind() == "parameters") {
            params.extend(self.params(list, &mut first));
        }
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.function_body(b).into_iter().map(|s| match s {
                Stmt::Return(Some(e), _) => Stmt::Expr(e),
                other => other,
            }));
        }
        let decorators = self.annotations(node);
        Function { name: "constructor".into(), line: at, end: self.end(node), params, returns: None, decorators, body, doc: None }
    }

    /// The parameters of a list, with their default values. Annotations are uses, at the start of
    /// the body. A parameter of `implicit` or `using` is given by the compiler, so a call may leave
    /// it out.
    fn params(&self, list: Node, first: &mut Vec<Stmt>) -> Vec<Param> {
        let given = has_word(list, "implicit") || has_word(list, "using");
        let mut out = Vec::new();
        for p in children(list) {
            match p.kind() {
                "parameter" | "class_parameter" => {
                    let Some(name) = p.child_by_field_name("name") else { continue };
                    for e in self.annotations(p) {
                        first.push(Stmt::Expr(e));
                    }
                    let ty = p.child_by_field_name("type");
                    let spread = ty.is_some_and(|t| t.kind() == "repeated_parameter_type");
                    let hint = ty.map(|t| self.hint(t));
                    let default = p.child_by_field_name("default_value").map(|v| self.expr(v));
                    let default = default.or_else(|| given.then(|| self.plain(p)));
                    out.push(Param { name: self.text(name), line: self.line(name), hint, default, spread });
                }
                // `(using Ordering[Ship])`: a parameter without a name
                kind if is_type(kind) => {
                    let line = self.line(p);
                    let name = format!("using!{}", out.len());
                    out.push(Param { name, line, hint: Some(self.hint(p)), default: Some(self.plain(p)), spread: false });
                }
                _ => {}
            }
        }
        out
    }

    /// A function or a method. `receiver` is the parameter of an `extension`, which comes first.
    fn function(&self, node: Node, place: Place, receiver: &[Param]) -> Option<Function> {
        self.with_generics(node, || self.function_inside(node, place, receiver))
    }

    fn function_inside(&self, node: Node, place: Place, receiver: &[Param]) -> Option<Function> {
        let name_node = node.child_by_field_name("name")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let mut decorators = self.annotations(node);
        let mut params = Vec::new();
        if !receiver.is_empty() {
            params.extend(receiver.iter().cloned());
            decorators.push(name_expr("extension", at));
        } else if matches!(place, Place::Class | Place::Object) {
            params.push(param("this", at, None));
            if place == Place::Object {
                decorators.push(name_expr("classmethod", at));
            }
        }
        let lists: Vec<Node> = fields(node, "parameters").into_iter().filter(|n| n.kind() == "parameters").collect();
        // `def size: Int` is read without parentheses, as a field is.
        if lists.is_empty() && place != Place::Local {
            decorators.push(name_expr("property", at));
        }
        let mut first = Vec::new();
        for list in lists {
            params.extend(self.params(list, &mut first));
        }
        let returns = node.child_by_field_name("return_type").map(|t| self.hint(t));
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.function_body(b));
        }
        Some(Function { name, line: at, end: self.end(node), params, returns, decorators, body, doc: None })
    }

    /// `= value` or `= { ... }`: the value of the last statement is what the function gives back.
    fn function_body(&self, node: Node) -> Vec<Stmt> {
        match node.kind() {
            "block" | "indented_block" => {
                let mut code = self.block(node);
                returns_last(&mut code);
                code
            }
            _ => {
                let value = self.expr(node);
                let mut out = self.before();
                out.push(Stmt::Return(Some(value), self.line(node)));
                out
            }
        }
    }

    /// `extension (s: Ship) def sail(): Unit = ...`: each method takes the ship first.
    fn extension(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        self.with_generics(node, || {
            let mut first = Vec::new();
            let mut receiver = Vec::new();
            for list in fields(node, "parameters").into_iter().filter(|n| n.kind() == "parameters") {
                receiver.extend(self.params(list, &mut first));
            }
            let mut defs = Vec::new();
            for b in fields(node, "body") {
                match b.kind() {
                    "function_definition" | "function_declaration" => defs.push(b),
                    _ => defs.extend(children(b).into_iter().filter(|n| matches!(n.kind(), "function_definition" | "function_declaration"))),
                }
            }
            for d in defs {
                if let Some(mut f) = self.function(d, place, &receiver) {
                    f.body.splice(0..0, first.iter().cloned());
                    out.extend(self.before());
                    out.push(Stmt::Function(f));
                }
            }
        });
    }

    /// `given ord: Ordering[Ship] = ...` is a value, and `given Ordering[Ship] with { ... }` an
    /// object of that type.
    fn given(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_else(|| format!("given!{line}"));
        let ty = node.child_by_field_name("return_type").filter(|t| is_type(t.kind())).map(|t| self.hint(t));
        let body = node.child_by_field_name("body");
        match body {
            Some(b) if matches!(b.kind(), "template_body" | "with_template_body") => {
                let mut members = Vec::new();
                let mut init = Vec::new();
                self.members(b, Place::Object, &name, &mut members, &[], &mut init);
                let bases = ty.into_iter().map(|value| Arg { name: None, spread: false, value }).collect();
                out.push(Stmt::Class(Class { name, line, end: self.end(node), bases, decorators: Vec::new(), body: members, doc: None }));
            }
            _ => {
                let value = body.map(|b| self.expr(b));
                let hint = if place == Place::Local { Some(ty.unwrap_or_else(|| name_expr(DECLARES, line))) } else { ty };
                out.extend(self.before());
                out.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint, value });
            }
        }
    }

    /// `val name: Type = value`, `var a, b = 0`, `val (a, b) = pair`, and `val name: Type` without
    /// a value in a trait
    fn value(&self, node: Node, place: Place, out: &mut Vec<Stmt>) {
        for e in self.annotations(node) {
            out.push(Stmt::Expr(e));
        }
        let local = place == Place::Local;
        let hint = node.child_by_field_name("type").map(|t| self.hint(t));
        let value = node.child_by_field_name("value").map(|v| self.expr(v));
        let target = node.child_by_field_name("pattern").or_else(|| node.child_by_field_name("name"));
        let Some(target) = target else { return };
        let declares = |line: Line| if local { Some(hint.clone().unwrap_or_else(|| name_expr(DECLARES, line))) } else { hint.clone() };
        let names: Vec<Node> = match target.kind() {
            "identifier" | "operator_identifier" => vec![target],
            "identifiers" => children(target),
            _ => Vec::new(),
        };
        out.extend(self.before());
        // `val name = value`, or `val a, b = value` for each of them
        if !names.is_empty() {
            for n in names {
                let line = self.line(n);
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), line)], hint: declares(line), value: value.clone() });
            }
            return;
        }
        let line = self.line(target);
        // `val (a, b) = pair` takes the pair apart.
        if target.kind() == "tuple_pattern" && children(target).iter().all(|p| p.kind() == "identifier") {
            let parts: Vec<Expr> = children(target).into_iter().map(|n| name_expr(&self.text(n), self.line(n))).collect();
            match local {
                true => {
                    let tuple = Expr { line, kind: ExprKind::Tuple(parts) };
                    out.push(Stmt::Assign { targets: vec![tuple], hint: Some(name_expr(DECLARES, line)), value });
                }
                false => {
                    out.extend(value.map(Stmt::Expr));
                    for p in parts {
                        out.push(Stmt::Assign { targets: vec![p], hint: None, value: None });
                    }
                }
            }
            return;
        }
        // Any other pattern: the value, then the names it declares
        let subject = value.unwrap_or(self.plain(target));
        let mut uses = Vec::new();
        let mut code = Vec::new();
        self.pattern(target, &subject, &mut uses, &mut code);
        out.push(Stmt::Expr(Expr { line, kind: ExprKind::Other(uses) }));
        for stmt in code {
            match (stmt, local) {
                (Stmt::Assign { targets, hint, value }, false) => {
                    out.extend(value.map(Stmt::Expr));
                    out.push(Stmt::Assign { targets, hint: hint.filter(|h| !matches!(&h.kind, ExprKind::Name(n) if n == DECLARES)), value: None });
                }
                (other, _) => out.push(other),
            }
        }
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "block" | "indented_block" | "template_body" => {
                let mut objects = Vec::new();
                for c in children(node) {
                    if is_definition(c.kind()) {
                        self.declaration(c, Place::Local, &mut out, &mut objects);
                    } else {
                        self.statement(c, &mut out);
                    }
                }
                merge_companions(&mut out, &objects);
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let mut here = Vec::new();
        self.statement_inside(node, &mut here);
        // An anonymous class made in the statement is defined just before it.
        out.extend(self.before());
        out.extend(here);
    }

    fn statement_inside(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "block" | "indented_block" => out.extend(self.block(node)),
            kind if is_definition(kind) => self.declaration(node, Place::Local, out, &mut Vec::new()),
            "if_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("consequence").map(|b| self.block(b)).unwrap_or_default();
                let other = node.child_by_field_name("alternative").map(|b| self.block(b)).unwrap_or_default();
                out.push(Stmt::If { test, body, other });
            }
            "while_expression" | "do_while_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "for_expression" => out.extend(self.for_loop(node)),
            "try_expression" => out.push(self.try_statement(node)),
            "return_expression" => {
                let value = children(node).first().map(|e| self.expr(*e));
                out.push(Stmt::Return(value, line));
            }
            "throw_expression" => out.push(Stmt::Raise(children(node).first().map(|e| self.expr(*e)).into_iter().collect())),
            "assignment_expression" => self.assignment(node, out),
            "infix_expression" if node.child_by_field_name("operator").is_some_and(|o| is_assigning(&self.text(o))) => {
                let left = node.child_by_field_name("left").map(|l| self.expr(l)).unwrap_or(self.plain(node));
                let right = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
                out.push(Stmt::Change(left, right));
            }
            "end_marker" => {}
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// `a = b`, `a.b = c`, and `a(i) = c`, which sets a place of a list or a map
    fn assignment(&self, node: Node, out: &mut Vec<Stmt>) {
        let Some(left) = node.child_by_field_name("left") else { return };
        let target = match left.kind() {
            "call_expression" => {
                let base = left.child_by_field_name("function").map(|f| self.expr(f)).unwrap_or(self.plain(left));
                let keys = left.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                Expr { line: base.line, kind: ExprKind::Index(Box::new(base), keys.into_iter().map(|a| a.value).collect()) }
            }
            _ => self.expr(left),
        };
        let value = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
        out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) });
    }

    /// `for (s <- ships if s.ready; b = s.berth) body`: a loop in a loop for each `<-`
    fn for_loop(&self, node: Node) -> Vec<Stmt> {
        let enumerators: Vec<Node> = fields(node, "enumerators").into_iter().filter(|n| n.kind() == "enumerators").flat_map(children).collect();
        let mut code = match node.child_by_field_name("body") {
            Some(b) => self.block(b),
            None => Vec::new(),
        };
        for e in enumerators.iter().rev() {
            code = self.enumerator(*e, code);
        }
        code
    }

    fn enumerator(&self, node: Node, inner: Vec<Stmt>) -> Vec<Stmt> {
        let parts: Vec<Node> = children(node).into_iter().filter(|n| n.kind() != "guard").collect();
        let mut body = inner;
        for g in children(node).into_iter().filter(|n| n.kind() == "guard").rev() {
            let test = g.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(g));
            body = vec![Stmt::If { test, body, other: Vec::new() }];
        }
        let (Some(pattern), Some(value)) = (parts.first(), parts.get(1)) else { return body };
        let line = self.line(*pattern);
        let over = self.expr(*value);
        if !has_word(node, "<-") {
            // `b = s.berth` declares `b` for the rest.
            let mut uses = Vec::new();
            let mut code = Vec::new();
            self.pattern(*pattern, &over, &mut uses, &mut code);
            let mut out = vec![Stmt::Expr(Expr { line, kind: ExprKind::Other(uses) })];
            out.extend(code);
            out.extend(body);
            return out;
        }
        let target = match pattern.kind() {
            "identifier" => name_expr(&self.text(*pattern), line),
            "tuple_pattern" if children(*pattern).iter().all(|p| p.kind() == "identifier") => {
                let parts = children(*pattern).into_iter().map(|n| name_expr(&self.text(n), self.line(n))).collect();
                Expr { line, kind: ExprKind::Tuple(parts) }
            }
            _ => {
                // Any other pattern takes apart each thing of the list.
                let hidden = format!("part!{line}");
                let mut uses = Vec::new();
                let mut code = vec![];
                self.pattern(*pattern, &name_expr(&hidden, line), &mut uses, &mut code);
                code.insert(0, Stmt::Expr(Expr { line, kind: ExprKind::Other(uses) }));
                code.extend(body);
                body = code;
                name_expr(&hidden, line)
            }
        };
        vec![Stmt::For { target, over, body, other: Vec::new() }]
    }

    fn try_statement(&self, node: Node) -> Stmt {
        let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
        let mut catches = Vec::new();
        let mut last = Vec::new();
        for c in children(node) {
            match c.kind() {
                "catch_clause" => {
                    let cases: Vec<Node> = children(c).into_iter().filter(|n| matches!(n.kind(), "case_block" | "indented_cases")).flat_map(children).collect();
                    if cases.is_empty() {
                        // `catch handler`: a function that gets the error
                        let code = children(c).into_iter().map(|e| Stmt::Expr(self.expr(e))).collect();
                        catches.push(Catch { error: None, known_as: None, body: code });
                    }
                    for case in cases.into_iter().filter(|n| n.kind() == "case_clause") {
                        let pattern = case.child_by_field_name("pattern");
                        let (error, known_as) = match pattern {
                            Some(p) if p.kind() == "typed_pattern" => {
                                let error = p.child_by_field_name("type").map(|t| self.hint(t));
                                let name = p.child_by_field_name("pattern").filter(|n| n.kind() == "identifier").map(|n| self.text(n));
                                (error, name)
                            }
                            Some(p) if p.kind() == "identifier" => (None, Some(self.text(p))),
                            _ => (None, None),
                        };
                        let mut code = Vec::new();
                        if let Some(g) = child(case, "guard").and_then(|g| g.child_by_field_name("condition")) {
                            code.push(Stmt::Expr(self.expr(g)));
                        }
                        for b in fields(case, "body") {
                            code.extend(self.block(b));
                        }
                        catches.push(Catch { error, known_as, body: code });
                    }
                }
                "finally_clause" => {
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
        returns_last(&mut code);
        if let [Stmt::Return(Some(e), _)] = &code[..] {
            return e.clone();
        }
        let f = Function { name: String::new(), line, end: self.end(node), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
        Expr { line, kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) }
    }

    // ---------- patterns ----------

    /// What a pattern uses, as the class `Crate` of `Crate(w)`, and the names it declares, with
    /// what `subject` gives each of them
    fn pattern(&self, node: Node, subject: &Expr, uses: &mut Vec<Expr>, code: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            // A name in upper case is a value to compare with, and one in lower case a new name.
            "identifier" => {
                let name = self.text(node);
                match name.starts_with(char::is_uppercase) || self.source[node.byte_range()].starts_with('`') {
                    true => uses.push(name_expr(&name, line)),
                    false => code.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: Some(name_expr(DECLARES, line)), value: Some(subject.clone()) }),
                }
            }
            "stable_identifier" | "field_expression" => uses.push(self.expr(node)),
            "typed_pattern" => {
                let ty = node.child_by_field_name("type").map(|t| self.hint(t));
                if let Some(ty) = &ty {
                    uses.push(Expr { line: ty.line, kind: ExprKind::Other(vec![ty.clone()]) });
                }
                match node.child_by_field_name("pattern") {
                    Some(p) if p.kind() == "identifier" => {
                        let hint = ty.unwrap_or_else(|| name_expr(DECLARES, line));
                        code.push(Stmt::Assign { targets: vec![name_expr(&self.text(p), self.line(p))], hint: Some(hint), value: None });
                    }
                    Some(p) => self.pattern(p, subject, uses, code),
                    None => {}
                }
            }
            "case_class_pattern" => {
                let ty = node.child_by_field_name("type");
                let some = ty.is_some_and(|t| matches!(self.text(t).as_str(), "Some" | "Option"));
                if let Some(t) = ty {
                    uses.push(Expr { line: self.line(t), kind: ExprKind::Other(vec![self.hint(t)]) });
                }
                for p in fields(node, "pattern") {
                    // `Some(s)` takes `s` out of an option, which is read as a list.
                    let inner = match some {
                        true => Expr { line, kind: ExprKind::Index(Box::new(subject.clone()), vec![Expr { line, kind: ExprKind::Int(0) }]) },
                        false => Expr { line, kind: ExprKind::Plain },
                    };
                    self.pattern(p, &inner, uses, code);
                }
            }
            "capture_pattern" => {
                if let Some(name) = node.child_by_field_name("name").filter(|n| n.kind() == "identifier") {
                    code.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: Some(name_expr(DECLARES, line)), value: Some(subject.clone()) });
                }
                if let Some(p) = node.child_by_field_name("pattern") {
                    self.pattern(p, subject, uses, code);
                }
            }
            "tuple_pattern" => {
                for (i, p) in children(node).into_iter().enumerate() {
                    let part = Expr { line, kind: ExprKind::Index(Box::new(subject.clone()), vec![Expr { line, kind: ExprKind::Int(i) }]) };
                    self.pattern(p, &part, uses, code);
                }
            }
            // `head :: rest`
            "infix_pattern" => {
                let first = Expr { line, kind: ExprKind::Index(Box::new(subject.clone()), vec![Expr { line, kind: ExprKind::Int(0) }]) };
                if let Some(l) = node.child_by_field_name("left") {
                    self.pattern(l, &first, uses, code);
                }
                if let Some(r) = node.child_by_field_name("right") {
                    self.pattern(r, subject, uses, code);
                }
            }
            "alternative_pattern" | "named_pattern" | "repeat_pattern" | "parenthesized_pattern" => {
                for p in children(node) {
                    self.pattern(p, subject, uses, code);
                }
            }
            "given_pattern" => uses.extend(node.child_by_field_name("type").map(|t| self.hint(t))),
            _ => {}
        }
    }

    /// `subject match { case ... => ... }`: each case runs in place, with the names its pattern
    /// declares.
    fn matching(&self, node: Node) -> Expr {
        let line = self.line(node);
        let value = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
        let mut parts = Vec::new();
        // A subject that is more than a name is worked out once.
        let subject = match &value.kind {
            ExprKind::Name(_) => value,
            _ => {
                let hidden = format!("match!{line}");
                parts.push(Expr { line, kind: ExprKind::Named(hidden.clone(), Box::new(value)) });
                name_expr(&hidden, line)
            }
        };
        if let Some(body) = node.child_by_field_name("body") {
            parts.extend(self.cases(body, &subject));
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    fn cases(&self, node: Node, subject: &Expr) -> Vec<Expr> {
        let mut parts = Vec::new();
        for clause in children(node).into_iter().filter(|n| n.kind() == "case_clause") {
            let mut uses = Vec::new();
            let mut code = Vec::new();
            if let Some(p) = clause.child_by_field_name("pattern") {
                self.pattern(p, subject, &mut uses, &mut code);
            }
            if let Some(g) = child(clause, "guard").and_then(|g| g.child_by_field_name("condition")) {
                code.push(Stmt::Expr(self.expr(g)));
            }
            for b in fields(clause, "body") {
                code.extend(self.block(b));
            }
            if !uses.is_empty() {
                parts.push(Expr { line: self.line(clause), kind: ExprKind::Other(uses) });
            }
            parts.push(self.run_in_place(clause, code));
        }
        parts
    }

    /// `{ case Ship(n) => ... }` given as an argument: a function of one value, which it matches
    fn partial(&self, node: Node) -> Function {
        let line = self.line(node);
        let hidden = format!("case!{line}");
        let subject = name_expr(&hidden, line);
        let parts = self.cases(node, &subject);
        let body = vec![Stmt::Return(Some(Expr { line, kind: ExprKind::Other(parts) }), line)];
        Function { name: String::new(), line, end: self.end(node), params: vec![param(&hidden, line, None)], returns: None, decorators: vec![name_expr("lambda", line)], body, doc: None }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in children(list) {
            match a.kind() {
                // `copy(knots = 2)`
                "assignment_expression" => {
                    let name = a.child_by_field_name("left").filter(|l| l.kind() == "identifier").map(|l| self.text(l));
                    match name {
                        Some(name) => {
                            let value = a.child_by_field_name("right").map(|r| self.argument(r)).unwrap_or(self.plain(a));
                            out.push(Arg { name: Some(name), spread: false, value });
                        }
                        None => out.push(Arg { name: None, spread: false, value: self.argument(a) }),
                    }
                }
                // `ships: _*`
                "vararg" => {
                    let value = children(a).first().map(|v| self.expr(*v)).unwrap_or(self.plain(a));
                    out.push(Arg { name: None, spread: true, value });
                }
                "ascription_expression" if a.child_by_field_name("type").is_none_or(|t| self.text(t).starts_with('_')) => {
                    let value = children(a).first().map(|v| self.expr(*v)).unwrap_or(self.plain(a));
                    out.push(Arg { name: None, spread: true, value });
                }
                _ => out.push(Arg { name: None, spread: false, value: self.argument(a) }),
            }
        }
        out
    }

    /// An argument. One with `_` in it, as `_.name` or `_ + 1`, is a function of a value for each
    /// `_`; `_` alone belongs to the expression around.
    fn argument(&self, node: Node) -> Expr {
        if node.kind() == "wildcard" {
            return self.expr(node);
        }
        self.holes.borrow_mut().push(0);
        let value = self.expr(node);
        let count = self.holes.borrow_mut().pop().unwrap_or(0);
        if count == 0 {
            return value;
        }
        let line = value.line;
        let params = (0..count).map(|i| param(&format!("_!{i}"), line, None)).collect();
        let body = vec![Stmt::Return(Some(value), line)];
        let f = Function { name: String::new(), line, end: self.end(node), params, returns: None, decorators: vec![name_expr("lambda", line)], body, doc: None };
        Expr { line, kind: ExprKind::Func(Box::new(f)) }
    }

    /// What a call gets in place of its parentheses: `{ ... }`, `{ case ... }`, or `: x => ...`
    fn call_args(&self, node: Node) -> Vec<Arg> {
        let line = self.line(node);
        let arg = |value| vec![Arg { name: None, spread: false, value }];
        match node.kind() {
            "arguments" => self.args(node),
            "case_block" | "indented_cases" => arg(Expr { line, kind: ExprKind::Func(Box::new(self.partial(node))) }),
            "colon_argument" => {
                let start = fields(node, "lambda_start");
                let body = children(node).into_iter().find(|n| matches!(n.kind(), "indented_block" | "indented_cases"));
                match body {
                    Some(b) if b.kind() == "indented_cases" => arg(Expr { line, kind: ExprKind::Func(Box::new(self.partial(b))) }),
                    Some(b) if !start.is_empty() => arg(Expr { line, kind: ExprKind::Func(Box::new(self.lambda_of(node, &start, Some(b)))) }),
                    Some(b) => arg(self.argument(b)),
                    None => Vec::new(),
                }
            }
            _ => arg(self.argument(node)),
        }
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" | "operator_identifier" => {
                let name = self.text(node);
                match name.as_str() {
                    "super" => Call(Box::new(name_expr("super", line)), Vec::new()),
                    _ if self.selves.borrow().contains(&name) => Name("this".into()),
                    _ => Name(name),
                }
            }
            "wildcard" => {
                let mut holes = self.holes.borrow_mut();
                match holes.last_mut() {
                    Some(count) => {
                        let name = format!("_!{count}");
                        *count += 1;
                        Name(name)
                    }
                    None => Plain,
                }
            }
            "field_expression" => {
                let (Some(value), Some(field)) = (node.child_by_field_name("value"), node.child_by_field_name("field")) else { return self.plain(node) };
                let name = self.text(field);
                // `Outer.this` is the object of the class around.
                if name == "this" {
                    return Expr { line, kind: Cast(Box::new(Expr { line, kind: Plain }), Box::new(self.hint(value))) };
                }
                return Expr { line: self.line(field), kind: Attr(Box::new(self.expr(value)), name) };
            }
            "call_expression" => return self.call(node),
            "generic_function" => return self.generic(node, None),
            "instance_expression" => return self.instance(node),
            "infix_expression" => return self.infix(node),
            "prefix_expression" => return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            // `ships sorted`
            "postfix_expression" => {
                let parts = children(node);
                match &parts[..] {
                    [value, op] => {
                        let callee = Expr { line: self.line(*op), kind: Attr(Box::new(self.expr(*value)), self.text(*op)) };
                        return Expr { line: callee.line, kind: Call(Box::new(callee), Vec::new()) };
                    }
                    _ => Other(parts.into_iter().map(|p| self.expr(p)).collect()),
                }
            }
            "parenthesized_expression" => return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "tuple_expression" => Tuple(children(node).into_iter().map(|e| self.expr(e)).collect()),
            "lambda_expression" => Func(Box::new(self.lambda(node))),
            "block" | "indented_block" => {
                let parts = children(node);
                // `{ s => s.sail() }`
                if let [only] = &parts[..]
                    && only.kind() == "lambda_expression"
                {
                    return self.expr(*only);
                }
                return self.run_in_place(node, self.block(node));
            }
            "case_block" | "indented_cases" => Func(Box::new(self.partial(node))),
            "match_expression" => return self.matching(node),
            "if_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let yes = node.child_by_field_name("consequence").map(|b| self.run_in_place(b, self.block(b))).unwrap_or(self.plain(node));
                let no = node.child_by_field_name("alternative").map(|b| self.run_in_place(b, self.block(b))).unwrap_or(Expr { line, kind: Nothing });
                Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) }
            }
            "try_expression" => return self.run_in_place(node, vec![self.try_statement(node)]),
            "for_expression" | "while_expression" | "do_while_expression" | "assignment_expression" | "throw_expression"
            | "return_expression" => {
                let mut code = Vec::new();
                self.statement_inside(node, &mut code);
                return self.run_in_place(node, code);
            }
            "ascription_expression" => {
                let value = children(node).first().map(|v| self.expr(*v)).unwrap_or(self.plain(node));
                match node.child_by_field_name("type") {
                    Some(t) if is_type(t.kind()) => Cast(Box::new(value), Box::new(self.hint(t))),
                    _ => return value,
                }
            }
            "string" => Text(unquote(&self.source[node.byte_range()]).to_string()),
            "interpolated_string_expression" => return self.interpolated(node),
            "integer_literal" => match self.text(node).replace('_', "").trim_end_matches(['L', 'l']).parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "null_literal" => Nothing,
            "boolean_literal" | "character_literal" | "floating_point_literal" | "unit" | "symbol_literal" => Plain,
            kind if is_type(kind) => return self.hint(node),
            _ => Other(children(node).into_iter().filter(|n| !is_type(n.kind())).map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    /// `f(x)`, `ship.sail(x)`, `List(a, b)`, and `this(x)` in a constructor
    fn call(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let Some(function) = node.child_by_field_name("function") else { return self.plain(node) };
        let args = node.child_by_field_name("arguments").map(|a| self.call_args(a)).unwrap_or_default();
        if function.kind() == "identifier" {
            let name = self.text(function);
            let at = self.line(function);
            // `this(...)` calls another constructor of the class.
            if name == "this" {
                let callee = Expr { line: at, kind: Attr(Box::new(name_expr("this", at)), "constructor".into()) };
                return Expr { line: at, kind: Call(Box::new(callee), args) };
            }
            if let Some(made) = self.made(&name, &args, at) {
                return made;
            }
        }
        if function.kind() == "generic_function" {
            return self.generic(function, Some(args));
        }
        let callee = self.expr(function);
        let at = if callee.line == 0 { line } else { callee.line };
        Expr { line: at, kind: Call(Box::new(callee), args) }
    }

    /// `List(a, b)`, `Some(a)` and `Map(k -> v)` of Scala itself make a list or a map of these.
    fn made(&self, name: &str, args: &[Arg], line: Line) -> Option<Expr> {
        if !self.is_own(name) {
            return None;
        }
        let kind = match () {
            _ if is_seq(name) => ExprKind::List(args.iter().map(|a| a.value.clone()).collect()),
            _ if is_map(name) => ExprKind::Dict(
                args.iter()
                    .map(|a| match &a.value.kind {
                        ExprKind::Tuple(pair) if pair.len() == 2 => (Some(pair[0].clone()), pair[1].clone()),
                        _ => (None, a.value.clone()),
                    })
                    .collect(),
            ),
            _ => return None,
        };
        Some(Expr { line, kind })
    }

    /// Whether a name is Scala's own, and not one that the file imports from other code or defines
    fn is_own(&self, name: &str) -> bool {
        self.known.borrow().get(name).is_none_or(|full| full.starts_with("scala.") || full.starts_with("java."))
    }

    /// `f[T]`, called with `args` or not: `x.asInstanceOf[Ship]` is a ship, `ListBuffer[Ship]()` a
    /// list of ships, and `Box[Ship](x)` a box of ships. The types given to another function, as
    /// in `decode[Ship](text)`, are uses of them.
    fn generic(&self, node: Node, args: Option<Vec<Arg>>) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let Some(function) = node.child_by_field_name("function") else { return self.plain(node) };
        let keys: Vec<Expr> = node.child_by_field_name("type_arguments").map(children).unwrap_or_default().into_iter().map(|k| self.hint(k)).collect();
        let last = match function.kind() {
            "field_expression" => function.child_by_field_name("field").map(|f| self.text(f)),
            "identifier" => Some(self.text(function)),
            _ => None,
        };
        let base = match function.kind() {
            "field_expression" => function.child_by_field_name("value"),
            _ => None,
        };
        let at = function.child_by_field_name("field").map_or(self.line(function), |f| self.line(f));
        let typed = |value: Expr, as_map: bool| {
            let shape = name_expr(if as_map { "Map" } else { "List" }, at);
            Expr { line: at, kind: Cast(Box::new(value), Box::new(Expr { line: at, kind: Index(Box::new(shape), keys.clone()) })) }
        };
        // What the values are does not count, only what the type says. A cast of nothing would be
        // a control of PowerBuilder.
        let values = |args: &Option<Vec<Arg>>| match args.iter().flatten().map(|a| a.value.clone()).collect::<Vec<_>>() {
            all if all.is_empty() => Expr { line: at, kind: Plain },
            all => Expr { line: at, kind: Other(all) },
        };
        match (last.as_deref(), base) {
            (Some("asInstanceOf"), Some(b)) if keys.len() == 1 => return Expr { line: at, kind: Cast(Box::new(self.expr(b)), Box::new(keys[0].clone())) },
            (Some("isInstanceOf"), Some(b)) => {
                let mut parts = vec![self.expr(b)];
                parts.extend(keys);
                return Expr { line: at, kind: Other(parts) };
            }
            (Some("classOf"), None) => return Expr { line: at, kind: Other(keys) },
            // `implicitly[Ordering[Ship]]` gives what the type says.
            (Some("implicitly" | "summon"), None) if keys.len() == 1 => {
                return Expr { line: at, kind: Cast(Box::new(Expr { line: at, kind: Plain }), Box::new(keys[0].clone())) };
            }
            // `List.empty[Ship]`, `mutable.Map.empty[String, Ship]`
            (Some("empty"), Some(b)) => {
                let owner = self.last_name(b);
                if is_seq(&owner) || is_map(&owner) {
                    return typed(values(&args), is_map(&owner));
                }
            }
            // `ListBuffer[Ship]()`, `mutable.Map[String, Ship]()`
            (Some(name), _) if (base.is_some() || self.is_own(name)) && (is_seq(name) || is_map(name)) => {
                return typed(values(&args), is_map(name));
            }
            _ => {}
        }
        let callee = self.expr(function);
        let constructs = matches!(&callee.kind, Name(n) if n.starts_with(char::is_uppercase));
        let callee = match constructs {
            true => Expr { line: callee.line, kind: Index(Box::new(callee), keys) },
            false => {
                self.pending.borrow_mut().extend(keys);
                callee
            }
        };
        match args {
            Some(args) => Expr { line: callee.line.max(line.min(callee.line)), kind: Call(Box::new(callee), args) },
            None => callee,
        }
    }

    /// The last name of a path, as `Map` of `mutable.Map`
    fn last_name(&self, node: Node) -> String {
        match node.kind() {
            "field_expression" => node.child_by_field_name("field").map(|f| self.text(f)).unwrap_or_default(),
            _ => self.text(node),
        }
    }

    /// `new Ship(x)`, or `new Base(x) { ... }`, which makes an object of a class of its own
    fn instance(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let types: Vec<Node> = children(node).into_iter().filter(|n| is_type(n.kind())).collect();
        let args = child(node, "arguments").map(|a| self.args(a));
        let Some(body) = child(node, "template_body") else {
            let ty = types.first().map(|t| self.base_type(*t)).unwrap_or(self.plain(node));
            let at = ty.line;
            return Expr { line: at, kind: Call(Box::new(ty), args.unwrap_or_default()) };
        };
        let bases: Vec<Expr> = types.iter().map(|t| self.base_type(*t)).collect();
        let first = bases.first().map_or("Object".to_string(), plain_type);
        let name = format!("{first}${line}");
        let mut init = Vec::new();
        if let Some(args) = args {
            let parent = Expr { line, kind: Call(Box::new(name_expr("super", line)), Vec::new()) };
            let callee = Expr { line, kind: Attr(Box::new(parent), "constructor".into()) };
            init.push(Stmt::Expr(Expr { line, kind: Call(Box::new(callee), args) }));
        }
        let mut members = Vec::new();
        self.members(body, Place::Class, &name, &mut members, &[], &mut init);
        if !init.is_empty() {
            members.push(Stmt::Function(Function {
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
        let bases = bases.into_iter().map(|value| Arg { name: None, spread: false, value }).collect();
        let own = Class { name: name.clone(), line, end: self.end(node), bases, decorators: Vec::new(), body: members, doc: None };
        self.anonymous.borrow_mut().push(Stmt::Class(own));
        Expr { line, kind: Cast(Box::new(Expr { line, kind: Other(vec![name_expr(&name, line)]) }), Box::new(name_expr(&name, line))) }
    }

    /// `a + b` of numbers or text, `a -> b`, and `ships contains s`, which calls a method of the
    /// left side, or of the right side when the operator ends with `:`
    fn infix(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let (Some(left), Some(op), Some(right)) =
            (node.child_by_field_name("left"), node.child_by_field_name("operator"), node.child_by_field_name("right"))
        else {
            return Expr { line, kind: Other(children(node).into_iter().map(|c| self.expr(c)).collect()) };
        };
        let name = self.text(op);
        if name == "->" {
            return Expr { line, kind: Tuple(vec![self.expr(left), self.expr(right)]) };
        }
        if is_assigning(&name) {
            return Expr { line, kind: Other(vec![self.expr(left), self.expr(right)]) };
        }
        // `"a" + b` joins texts, and the linker knows what text it gives.
        if is_plain_operator(&name) || name == "+" && (is_text(left) || is_text(right)) {
            let op = match name.as_str() {
                "&&" => "and".to_string(),
                "||" => "or".to_string(),
                _ => name,
            };
            return Expr { line, kind: Binary(op, Box::new(self.expr(left)), Box::new(self.expr(right))) };
        }
        let at = self.line(op);
        // A `_` on either side belongs to the expression around: `_ + _.size` takes two values.
        let (object, arg) = match name.ends_with(':') {
            true => (self.expr(right), self.expr(left)),
            false => (self.expr(left), self.expr(right)),
        };
        let callee = Expr { line: at, kind: Attr(Box::new(object), name) };
        Expr { line: at, kind: Call(Box::new(callee), vec![Arg { name: None, spread: false, value: arg }]) }
    }

    /// `s"tug ${t.name} at $place"`: the text, with the values put in
    fn interpolated(&self, node: Node) -> Expr {
        let line = self.line(node);
        let Some(text) = child(node, "interpolated_string") else { return self.plain(node) };
        let mut parts = Vec::new();
        let mut at = text.start_byte();
        for i in children(text).into_iter().filter(|n| n.kind() == "interpolation") {
            parts.push(Part::Text(self.source[at..i.start_byte()].to_string()));
            if let Some(value) = children(i).first() {
                parts.push(Part::Value(self.expr(*value)));
            }
            at = i.end_byte();
        }
        parts.push(Part::Text(self.source[at..text.end_byte()].to_string()));
        // Without the quotes around
        if let Some(Part::Text(first)) = parts.first_mut() {
            *first = first.trim_start_matches('"').to_string();
        }
        if let Some(Part::Text(last)) = parts.last_mut() {
            *last = last.trim_end_matches('"').to_string();
        }
        match &parts[..] {
            [Part::Text(only)] => Expr { line, kind: ExprKind::Text(only.clone()) },
            _ => Expr { line, kind: ExprKind::Format(parts) },
        }
    }

    fn lambda(&self, node: Node) -> Function {
        let start: Vec<Node> = node.child_by_field_name("parameters").into_iter().collect();
        let body = children(node).into_iter().rfind(|n| start.iter().all(|s| s.id() != n.id()));
        self.lambda_of(node, &start, body)
    }

    /// A lambda: `s => s.sail()`, `(a, b) => ...`, `(s: Ship) => ...` or `_ => ...`
    fn lambda_of(&self, node: Node, start: &[Node], body: Option<Node>) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        for p in start {
            match p.kind() {
                "identifier" => params.push(param(&self.text(*p), self.line(*p), None)),
                "wildcard" => params.push(param("_", self.line(*p), None)),
                "bindings" => {
                    for b in children(*p).into_iter().filter(|n| n.kind() == "binding") {
                        let name = b.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_else(|| "_".into());
                        let hint = b.child_by_field_name("type").map(|t| self.hint(t));
                        params.push(param(&name, self.line(b), hint));
                    }
                }
                _ => {}
            }
        }
        let mut code = body.map(|b| self.block(b)).unwrap_or_default();
        returns_last(&mut code);
        Function { name: String::new(), line: at, end: self.end(node), params, returns: None, decorators: vec![name_expr("lambda", at)], body: code, doc: None }
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type_identifier" | "identifier" if self.generics.borrow().contains(&self.text(node)) => Plain,
            "type_identifier" | "identifier" => Name(self.text(node)),
            "stable_type_identifier" | "stable_identifier" => {
                let mut base: Option<Expr> = None;
                for part in self.path(node) {
                    base = Some(match base {
                        None => name_expr(&part, line),
                        Some(b) => Expr { line, kind: Attr(Box::new(b), part) },
                    });
                }
                return base.unwrap_or(self.plain(node));
            }
            "generic_type" => {
                let base = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                let keys: Vec<Expr> = node.child_by_field_name("type_arguments").map(children).unwrap_or_default().into_iter().map(|k| self.hint(k)).collect();
                if matches!(base.kind, Plain) {
                    return base;
                }
                // Scala's own lists and maps, as Java's that the linker knows
                let last = plain_type(&base);
                let own = match &base.kind {
                    Name(n) => self.is_own(n),
                    Attr(..) => true,
                    _ => false,
                };
                let base = match () {
                    _ if own && is_seq(&last) => name_expr("List", base.line),
                    _ if own && is_map(&last) => name_expr("Map", base.line),
                    _ => base,
                };
                // The linker reads the type arguments only of lists, maps and the like. Without
                // them, it also follows a type name set in the code: `P[Int]`, with
                // `type P[+T] = Run[T]`, is a `Run`.
                let last = plain_type(&base);
                let listed = matches!(last.as_str(), "List" | "Map") || crate::lang::java::is_collection(&last) || crate::lang::java::is_map(&last);
                if !listed {
                    return base;
                }
                Index(Box::new(base), keys)
            }
            "projected_type" => {
                let base = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                match node.child_by_field_name("selector") {
                    Some(s) => Attr(Box::new(base), self.text(s)),
                    None => return base,
                }
            }
            // `(A, B) => C` takes an `A` and a `B`: as Kotlin's `fun![receiver, A, B, C]`
            "function_type" => {
                let mut keys = vec![Expr { line, kind: Nothing }];
                if let Some(list) = node.child_by_field_name("parameter_types") {
                    for p in children(list) {
                        keys.push(self.hint(p));
                    }
                }
                keys.push(node.child_by_field_name("return_type").map(|t| self.hint(t)).unwrap_or(self.plain(node)));
                Index(Box::new(name_expr(FUNCTION_TYPE, line)), keys)
            }
            "tuple_type" => Tuple(children(node).into_iter().map(|t| self.hint(t)).collect()),
            // `A with B`, `A & B`, `A | B`
            "compound_type" | "infix_type" => {
                let parts: Vec<Expr> = children(node).into_iter().filter(|n| is_type(n.kind())).map(|t| self.hint(t)).collect();
                let mut all = parts.into_iter();
                let Some(first) = all.next() else { return self.plain(node) };
                return all.fold(first, |a, b| Expr { line, kind: Binary("&".into(), Box::new(a), Box::new(b)) });
            }
            "annotated_type" | "lazy_parameter_type" | "existential_type" | "capturing_type" | "applied_constructor_type" => {
                return children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node));
            }
            // `ships: Ship*` gives a list of ships.
            "repeated_parameter_type" => {
                let inner = children(node).into_iter().find(|n| is_type(n.kind())).map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("List", line)), vec![inner])
            }
            _ => Plain,
        };
        Expr { line, kind }
    }

    /// The names of `a.b.Ship`
    fn path(&self, node: Node) -> Vec<String> {
        let mut out = Vec::new();
        for c in children(node) {
            match c.kind() {
                "stable_identifier" | "stable_type_identifier" => out.extend(self.path(c)),
                _ => out.push(self.text(c)),
            }
        }
        out
    }
}

/// The text inside the quotes
fn unquote(text: &str) -> &str {
    let inner = text.strip_prefix("\"\"\"").and_then(|t| t.strip_suffix("\"\"\""));
    inner.unwrap_or_else(|| text.trim_matches('"'))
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

/// An import in a class counts from its line to the end of the class: in each method after it, in
/// the classes inside, and in the constructor.
fn share_imports(members: &mut [Stmt], init: &mut Vec<Stmt>) {
    fn into_class(class: &mut Class, seen: &[Stmt]) {
        for m in class.body.iter_mut() {
            match m {
                Stmt::Function(f) => {
                    f.body.splice(0..0, seen.iter().cloned());
                }
                Stmt::Class(inner) => into_class(inner, seen),
                _ => {}
            }
        }
    }
    let mut seen: Vec<Stmt> = Vec::new();
    for m in members.iter_mut() {
        match m {
            Stmt::Import { .. } | Stmt::From { .. } => seen.push(m.clone()),
            Stmt::Function(f) if !seen.is_empty() => {
                f.body.splice(0..0, seen.iter().cloned());
            }
            Stmt::Class(c) if !seen.is_empty() => into_class(c, &seen),
            _ => {}
        }
    }
    if !init.is_empty() {
        init.splice(0..0, seen);
    }
}

/// The members and parents of a companion object join its class, as Kotlin's companion objects
/// do: `Ship.make` is a method of the class `Ship`. `objects` are the lines of the objects.
fn merge_companions(stmts: &mut Vec<Stmt>, objects: &[Line]) {
    let mut i = 0;
    while i < stmts.len() {
        let name = match &stmts[i] {
            Stmt::Class(c) if objects.contains(&c.line) => c.name.clone(),
            _ => {
                i += 1;
                continue;
            }
        };
        let class_at = stmts.iter().position(|s| matches!(s, Stmt::Class(c) if c.name == name && !objects.contains(&c.line)));
        let Some(at) = class_at else {
            i += 1;
            continue;
        };
        let Stmt::Class(object) = stmts.remove(i) else { continue };
        let at = if at > i { at - 1 } else { at };
        if let Stmt::Class(class) = &mut stmts[at] {
            class.bases.extend(object.bases);
            class.decorators.extend(object.decorators);
            class.body.extend(object.body);
            class.end = class.end.max(object.end);
        }
    }
}

/// Scala's own lists, sets and options, read as Java's `List`
fn is_seq(name: &str) -> bool {
    matches!(
        name,
        "Seq" | "IndexedSeq" | "LinearSeq" | "Iterable" | "IterableOnce" | "Traversable" | "List" | "Vector" | "Set" | "SortedSet"
            | "ListSet" | "HashSet" | "TreeSet" | "Buffer" | "ListBuffer" | "ArrayBuffer" | "ArraySeq" | "LazyList" | "Stream"
            | "Iterator" | "Array" | "Option" | "Some" | "NonEmptyList" | "NonEmptyVector" | "NonEmptySeq" | "NonEmptySet"
            | "NonEmptyChain" | "Chunk"
    )
}

/// Scala's own maps, read as Java's `Map`
fn is_map(name: &str) -> bool {
    matches!(name, "Map" | "HashMap" | "TreeMap" | "SortedMap" | "ListMap" | "LinkedHashMap" | "TrieMap" | "VectorMap" | "SeqMap" | "NonEmptyMap")
}

/// What a method of a Scala list or map gives back, when it is the list or one of its things. An
/// option is read as a list of one thing.
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, each, one};
    Some(match (container, name) {
        (
            Ty::Each(_),
            "filter" | "filterNot" | "sortBy" | "sortWith" | "sorted" | "take" | "drop" | "takeRight" | "dropRight" | "takeWhile"
            | "dropWhile" | "distinct" | "distinctBy" | "slice" | "reverse" | "tail" | "init" | "toList" | "toSeq" | "toVector"
            | "toSet" | "toArray" | "toIndexedSeq" | "toBuffer" | "orElse" | "padTo" | "updated" | "appended" | "prepended"
            | "concat" | "diff" | "intersect" | "union" | "withFilter" | "find" | "headOption" | "lastOption" | "maxByOption"
            | "minByOption" | "lift" | "view" | "iterator" | "tapEach" | "++" | ":+" | "+:" | "::" | ":::" | "++:" | ":++"
            | "--" | "-" | "+" | "&" | "|",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "head" | "last" | "apply" | "get" | "getOrElse" | "maxBy" | "minBy" | "max" | "min" | "reduce" | "reduceLeft"
            | "reduceRight" | "orNull",
        ) => v.clone(),
        (Ty::Each(_), "grouped" | "sliding") => each(one(container.clone())),
        (Ty::Each(_), "partition" | "span" | "splitAt") => one(Ty::Tuple(vec![one(container.clone()), one(container.clone())])),
        (Ty::Each(v), "groupBy") => one(Ty::Dict(Vec::new(), each(v.clone()))),
        (Ty::Dict(_, v), "apply" | "getOrElse" | "getOrElseUpdate" | "remove" | "put") => v.clone(),
        (Ty::Dict(_, v), "get") => each(v.clone()),
        (Ty::Dict(_, v), "values" | "valuesIterator") => each(v.clone()),
        (Ty::Dict(k, _), "keys" | "keySet" | "keysIterator") => each(k.clone()),
        (Ty::Dict(..), "filter" | "filterNot" | "filterKeys" | "view" | "toMap" | "updated" | "removed" | "concat" | "++" | "+" | "-" | "--") => {
            one(container.clone())
        }
        _ => return None,
    })
}

/// Names of Scala itself that any file sees without an import
pub const BUILTINS: &[&str] = &[
    "println", "print", "printf", "require", "assert", "assume", "implicitly", "summon", "identity", "locally", "classOf", "???",
    "Some", "None", "Option", "List", "Nil", "Seq", "IndexedSeq", "Vector", "Map", "Set", "Array", "Iterator", "Range", "LazyList",
    "Stream", "Left", "Right", "Either", "String", "Int", "Long", "Short", "Byte", "Double", "Float", "Boolean", "Char", "Unit",
    "Any", "AnyRef", "AnyVal", "Nothing", "Null", "BigInt", "BigDecimal", "StringBuilder", "Ordering", "Ordered", "Product",
    "Serializable", "Equals", "Throwable", "Exception", "Error", "RuntimeException", "IllegalArgumentException",
    "IllegalStateException", "IndexOutOfBoundsException", "NoSuchElementException", "UnsupportedOperationException",
    "NullPointerException", "ArithmeticException", "ClassCastException", "NumberFormatException", "Function", "PartialFunction",
    "Tuple2", "Tuple3", "math", "sys", "Console", "App", "Enumeration", "Iterable", "Comparable", "Object", "Class",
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
        f.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == decorator))
    }

    fn imported(m: &Module) -> Vec<(String, String, String)> {
        m.body
            .iter()
            .filter_map(|s| match s {
                Stmt::From { dotted, names, .. } => Some(names.iter().map(|i| (dotted.replace('\u{0}', "#"), i.name.clone(), i.known_as.clone())).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn reads_imports_that_start_in_the_package() {
        let m = read("package harbor.rope\n\nimport fastrope._\nimport Splice._\n").unwrap();
        let stars: Vec<String> = m.body.iter().filter_map(|s| if let Stmt::From { dotted, all: true, .. } = s { Some(dotted.replace('\u{0}', "#")) } else { None }).collect();
        // `Splice` may be an object of the package `harbor.rope`, or of the package `fastrope`.
        assert!(stars.contains(&"harbor.rope#Splice".to_string()), "{stars:?}");
        assert!(stars.contains(&"fastrope#Splice".to_string()), "{stars:?}");
        assert!(stars.contains(&"harbor.rope.fastrope".to_string()), "{stars:?}");
    }

    #[test]
    fn reads_packages_imports_and_companions() {
        let m = read(
            "package harbor\npackage rope\n\nimport harbor.knot.{Knot, Hitch => H, Bend => _, _}\nimport harbor.knot.Knot.tie\n\nclass Rope(val kind: String, n: Int) extends Spool(n) with Coiled {\n  val total = n + 1\n  def coil: Int = kind.length\n  def this(kind: String) = this(kind, 1)\n}\n\nobject Rope {\n  def make(): Rope = new Rope(\"a\")\n}\n",
        )
        .unwrap();
        assert!(m.spaces.iter().any(|(n, s, _)| n == "Rope" && s == "harbor.rope"));
        let stars: Vec<&str> = m.body.iter().filter_map(|s| if let Stmt::From { dotted, all: true, .. } = s { Some(dotted.as_str()) } else { None }).collect();
        // `harbor.knot._` may be all of a package, or of the object `knot` of `harbor`.
        assert_eq!(stars, ["harbor.rope", "harbor", "harbor.knot", "harbor\u{0}knot"]);
        let names = imported(&m);
        assert!(names.contains(&("harbor.knot".into(), "Knot".into(), "Knot".into())));
        assert!(names.contains(&("harbor.knot".into(), "Hitch".into(), "H".into())));
        assert!(names.contains(&("harbor.knot#Knot".into(), "tie".into(), "tie".into())));
        assert!(!names.iter().any(|(_, n, _)| n == "Bend"));
        let rope = class(&m.body, "Rope");
        assert_eq!(m.body.iter().filter(|s| matches!(s, Stmt::Class(_))).count(), 1);
        assert_eq!(rope.bases.len(), 2);
        assert!(has(function(&rope.body, "make"), "classmethod"));
        assert!(has(function(&rope.body, "coil"), "property"));
        // Every parameter is a field, and `total`'s value runs in the constructor.
        for field in ["kind", "n", "total"] {
            assert!(rope.body.iter().any(|s| matches!(s, Stmt::Assign { targets, value: None, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == field))));
        }
        let constructors: Vec<&Function> = rope.body.iter().filter_map(|s| if let Stmt::Function(f) = s { (f.name == "constructor").then_some(f) } else { None }).collect();
        assert_eq!(constructors.len(), 2);
    }

    #[test]
    fn placeholders_and_lambdas_are_functions() {
        let m = read("object F {\n  def f(xs: List[Rope]) = {\n    xs.map(_.coil)\n    xs.map { r => r.kind }\n    xs.foldLeft(0)(_ + _.size)\n    g(_)\n  }\n}\n").unwrap();
        let f = function(&class(&m.body, "F").body, "f");
        let lambdas: Vec<usize> = f
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. }) | Stmt::Return(Some(Expr { kind: ExprKind::Call(_, args), .. }), _) => {
                    args.last().and_then(|a| match &a.value.kind {
                        ExprKind::Func(f) => Some(f.params.len()),
                        _ => None,
                    })
                }
                _ => None,
            })
            .collect();
        assert_eq!(lambdas, [1, 1, 2]);
    }

    #[test]
    fn a_match_declares_what_its_patterns_name() {
        let m = read("object F {\n  def f(x: Any) = x match {\n    case s: Ship => s.sail()\n    case Berth(n, _) => n\n    case Some(k) => k\n    case Calm => 0\n  }\n}\n").unwrap();
        let f = function(&class(&m.body, "F").body, "f");
        let text = format!("{:?}", f.body);
        assert!(text.contains("Name(\"Ship\")") && text.contains("Name(\"Berth\")") && text.contains("Name(\"Calm\")"));
        assert!(text.contains("Name(\"s\")") && text.contains("Name(\"n\")") && text.contains("Name(\"k\")"));
    }

    #[test]
    fn extensions_take_their_object_first() {
        let m = read("package harbor\n\nextension (s: Ship)\n  def sail(n: Int): Int = s.speed * n\n").unwrap();
        let sail = function(&m.body, "sail");
        assert!(has(sail, "extension"));
        assert_eq!(sail.params[0].name, "s");
        assert!(m.spaces.iter().any(|(n, s, _)| n == "sail" && s == "harbor"));
    }

    #[ignore]
    #[test]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("SCALA_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_scala::LANGUAGE.into()).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if c.is_named() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }

    #[ignore]
    #[test]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("SCALA_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source).unwrap().body);
    }
}
