//! Reads Dart with tree-sitter, into the same facts as Python.
//!
//! - `import 'x.dart'` is `from x.dart import *`, with `show` it imports only those names, and
//!   with `as p` it is `import x.dart as p`. The core finds the file: a path from the file, or
//!   `package:name/x.dart` in the `lib` folder of the package that a `pubspec.yaml` names;
//! - `export 'x.dart'` and `part 'x.dart'` pass the names of that file on, as [`PASSES_ON`], and
//!   `part of 'x.dart'` shares the scope of its library, as [`SHARES_SCOPE`]. A library gives the
//!   names it declares that do not start with `_`, and those it exports by name;
//! - a method gets `this` as its first parameter; a static method is a `classmethod`, and a
//!   getter or a setter a `property`;
//! - the unnamed constructor is named `constructor`. A named constructor, as `Ship.small()`, is a
//!   method that gives back `this`, and a factory is a `classmethod`. `this.x` in the parameters
//!   sets the field, and `super(...)` is `super().constructor(...)`;
//! - a mixin's `on` types are its parents;
//! - an extension is a class whose methods are marked `extension`, with a `this` of the type it
//!   extends;
//! - `a..b()..c = 1` is `a.b()` and `a.c = 1` on the same object;
//! - `x is Ship` says that `x` is a ship from there on, and a pattern of a `case` sets its names;
//! - `Future<Ship>` is read as `Ship`, as the core reads TypeScript's `Promise<Ship>`, since
//!   `await` gives the ship.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use tree_sitter::{Node, Parser};
use super::{Modules, Spec, one};

pub static SPEC: Spec = Spec {
    name: "Dart",
    claims: |name| name.ends_with(".dart"),
    read: |source, _| one(read(source)),
    builtin: is_builtin,
    // An import counts in its file only. An export passes its names on.
    hides: |_, outside| outside,
    modules: Modules::Dart,
    members_bare: true,
    extensions: true,
    declares: true,
    java_types: true,
    // A field of a class is what its name means there, also when a parent declares a getter of that name.
    fields_apart: true,
    methods: Some(method),
    passes_items: Some(passes_items),
    // A method that a class and its parents lack is never one of its children.
    typed: true,
    // The settings of the environment, as `Platform.environment['PORT']`. `String.fromEnvironment` is
    // not one: it gives a value fixed when the code is compiled.
    settings: &["Platform.environment.containsKey"],
    setting_maps: &["Platform.environment"],
    ..Spec::DEFAULT
};

/// The names of `dart:core`, which every file sees, and the annotations it gives
pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "int" | "double" | "num" | "bool" | "String" | "Object" | "dynamic" | "Null" | "Never" | "Function" | "Type"
            | "Symbol" | "Record" | "Enum" | "List" | "Map" | "Set" | "Iterable" | "Iterator" | "MapEntry"
            | "Comparable" | "Comparator" | "Pattern" | "Match" | "RegExp" | "RegExpMatch" | "Future" | "Stream"
            | "Duration" | "DateTime" | "Uri" | "UriData" | "StringBuffer" | "StringSink" | "Sink" | "BigInt" | "Runes"
            | "RuneIterator" | "Stopwatch" | "Expando" | "WeakReference" | "Finalizer" | "StackTrace" | "Invocation"
            | "BidirectionalIterator" | "Exception" | "Error" | "FormatException" | "StateError" | "ArgumentError"
            | "RangeError" | "IndexError" | "TypeError" | "AssertionError" | "UnimplementedError" | "UnsupportedError"
            | "ConcurrentModificationError" | "NoSuchMethodError" | "OutOfMemoryError" | "StackOverflowError"
            | "IntegerDivisionByZeroException" | "print" | "identical" | "identityHashCode" | "override" | "deprecated"
            | "Deprecated" | "pragma"
    )
}

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter::Language::new(tree_sitter_dart::LANGUAGE))?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, generics: RefCell::default(), temps: Cell::new(0) };
    let mut body = Vec::new();
    let mut exports = BTreeSet::new();
    let mut part = false;
    for child in children(root) {
        let start = body.len();
        reader.top(child, &mut body, &mut exports, &mut part);
        for stmt in &body[start..] {
            let names = match stmt {
                Stmt::Class(c) => vec![c.name.clone()],
                Stmt::Function(f) => vec![f.name.clone()],
                Stmt::Assign { targets, .. } => targets.iter().filter_map(|t| if let ExprKind::Name(n) = &t.kind { Some(n.clone()) } else { None }).collect(),
                _ => Vec::new(),
            };
            exports.extend(names.into_iter().filter(|n| !n.starts_with('_')));
        }
    }
    Ok(Module {
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        // The names of a part are its library's, which passes them on.
        exports: if part { None } else { Some(exports) },
        ..Module::default()
    })
}

struct Reader<'s> {
    source: &'s str,
    /// The type parameters of the classes and functions being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// How many names were made for the objects of cascades
    temps: Cell<usize>,
}

/// The class whose members are being read
struct Owner {
    /// It extends another class, whose constructor its own call.
    has_parent: bool,
    /// The type that it extends
    parent: Option<Expr>,
    /// An extension: the type it extends
    on: Option<Expr>,
    /// How many constructors it writes
    constructors: Cell<usize>,
    /// The types of its fields, which `this.x` in a constructor's parameters has too
    fields: HashMap<String, Expr>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "comment" | "documentation_comment")).collect()
}

/// The named children of a node, each with the name of its field
fn fields<'t>(node: Node<'t>) -> Vec<(Option<&'t str>, Node<'t>)> {
    let mut cursor = node.walk();
    let mut out = Vec::new();
    for (i, c) in node.children(&mut cursor).enumerate() {
        if c.is_named() && !matches!(c.kind(), "comment" | "documentation_comment") {
            out.push((node.field_name_for_child(i as u32), c));
        }
    }
    out
}

/// Whether a word such as `static` is written among the node's children
fn has_word(node: Node, word: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == word)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line, hint: Option<Expr>) -> Param {
    Param { name: "this".into(), line, hint, default: None, spread: false }
}

fn declares(line: Line) -> Expr {
    name_expr(DECLARES, line)
}

fn is_type(kind: &str) -> bool {
    matches!(kind, "class_declaration" | "mixin_declaration" | "enum_declaration" | "extension_declaration" | "extension_type_declaration")
}

fn is_pattern(kind: &str) -> bool {
    kind.ends_with("_pattern")
}

fn is_signature(kind: &str) -> bool {
    matches!(
        kind,
        "function_signature" | "getter_signature" | "setter_signature" | "operator_signature" | "constructor_signature"
            | "constant_constructor_signature" | "factory_constructor_signature" | "redirecting_factory_constructor_signature"
    )
}

/// The call of a parent's constructor: `Boat(args)` or `Boat.named(args)` for `class Ship extends Boat<T>`,
/// so that a parent which writes no constructor is called too. `super().name(args)` when the parent is not known.
fn super_call(parent: Option<&Expr>, name: &str, args: Vec<Arg>, line: Line) -> Stmt {
    let callee = match parent.and_then(|p| class_at(p, line)) {
        Some(class) if name == "constructor" => class,
        Some(class) => Expr { line, kind: ExprKind::Attr(Box::new(class), name.to_string()) },
        None => {
            let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
            Expr { line, kind: ExprKind::Attr(Box::new(parent), name.to_string()) }
        }
    };
    Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) })
}

/// The class that a type names, without its type arguments, written on `line`
fn class_at(t: &Expr, line: Line) -> Option<Expr> {
    match &t.kind {
        ExprKind::Name(n) => Some(name_expr(n, line)),
        ExprKind::Attr(base, n) => Some(Expr { line, kind: ExprKind::Attr(Box::new(class_at(base, line)?), n.clone()) }),
        ExprKind::Index(base, _) => class_at(base, line),
        _ => None,
    }
}

/// What a constructor's parameters say besides themselves
#[derive(Default)]
struct Params {
    params: Vec<Param>,
    /// `this.x`: the field that each one sets
    sets: Vec<Stmt>,
    /// `super.x`: what each one gives the parent's constructor
    passes: Vec<Arg>,
    /// Which of the parameters are `this.x`
    of_fields: Vec<usize>,
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].to_string()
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

    /// A new name for the object of a cascade, which no code can write
    fn temp(&self) -> String {
        let n = self.temps.get();
        self.temps.set(n + 1);
        format!("..{n}")
    }

    // ---------- the top of a file ----------

    fn top(&self, node: Node, body: &mut Vec<Stmt>, exports: &mut BTreeSet<String>, part: &mut bool) {
        let line = self.line(node);
        match node.kind() {
            "import_or_export" => {
                for c in children(node) {
                    match c.kind() {
                        "library_import" => body.extend(self.import(c)),
                        "library_export" => body.extend(self.export(c, exports)),
                        _ => {}
                    }
                }
            }
            "part_directive" => {
                if let Some(uri) = self.uri(node) {
                    body.push(Stmt::From { dotted: uri, up: PASSES_ON, names: Vec::new(), all: true, line });
                }
            }
            "part_of_directive" => {
                *part = true;
                // `part of a.b;` names the library, not its file: it is not followed.
                if let Some(uri) = self.uri(node) {
                    body.push(Stmt::From { dotted: uri, up: SHARES_SCOPE, names: Vec::new(), all: true, line });
                }
            }
            kind if is_type(kind) => body.extend(self.type_declaration(node).map(Stmt::Class)),
            // `external int f();` has its code in another language.
            "function_declaration" | "getter_declaration" | "setter_declaration" | "external_function_declaration" | "external_getter_declaration"
            | "external_setter_declaration" => {
                let decorators = self.annotations(node);
                if let Some(sig) = node.child_by_field_name("signature") {
                    body.extend(self.function_of(sig, node.child_by_field_name("body"), decorators, None, false).map(Stmt::Function));
                }
            }
            "top_level_variable_declaration" => {
                for e in self.annotations(node) {
                    body.push(Stmt::Expr(e));
                }
                self.fields(node, body);
            }
            "type_alias" => body.extend(self.type_alias(node)),
            _ => {}
        }
    }

    /// The text of the address in `import 'x.dart'`, the first of a conditional import
    fn uri(&self, node: Node) -> Option<String> {
        let mut todo = vec![node];
        while let Some(n) = todo.pop() {
            if n.kind() == "uri" {
                let text = self.text(n);
                let text = text.trim().trim_start_matches('r');
                return Some(text.trim_matches(|c| c == '\'' || c == '"').to_string());
            }
            let mut inner = children(n);
            inner.reverse();
            todo.extend(inner);
        }
        None
    }

    /// The names of `show A, B`, if it is written. `hide` is not followed: all names count.
    fn shown(&self, node: Node) -> Option<Vec<(String, Line)>> {
        let mut out: Option<Vec<(String, Line)>> = None;
        for c in children(node).into_iter().filter(|c| c.kind() == "combinator") {
            if has_word(c, "show") {
                let names = children(c).into_iter().filter(|n| n.kind() == "identifier").map(|n| (self.text(n), self.line(n)));
                out.get_or_insert_with(Vec::new).extend(names);
            }
        }
        out
    }

    fn import(&self, node: Node) -> Option<Stmt> {
        let spec = children(node).into_iter().find(|n| n.kind() == "import_specification")?;
        let line = self.line(node);
        let uri = self.uri(spec)?;
        if let Some(alias) = spec.child_by_field_name("alias") {
            return Some(Stmt::Import { dotted: uri, known_as: Some(self.text(alias)), line });
        }
        Some(match self.shown(spec) {
            Some(names) => {
                let names = names.into_iter().map(|(name, line)| Imported { known_as: name.clone(), name, line }).collect();
                Stmt::From { dotted: uri, up: 0, names, all: false, line }
            }
            None => Stmt::From { dotted: uri, up: 0, names: Vec::new(), all: true, line },
        })
    }

    /// `export 'x.dart'` passes on all its names, and `export 'x.dart' show A` the ones it names.
    fn export(&self, node: Node, exports: &mut BTreeSet<String>) -> Option<Stmt> {
        let line = self.line(node);
        let uri = self.uri(node)?;
        Some(match self.shown(node) {
            Some(names) => {
                exports.extend(names.iter().map(|(n, _)| n.clone()));
                let names = names.into_iter().map(|(name, line)| Imported { known_as: name.clone(), name, line }).collect();
                Stmt::From { dotted: uri, up: 0, names, all: false, line }
            }
            None => Stmt::From { dotted: uri, up: PASSES_ON, names: Vec::new(), all: true, line },
        })
    }

    /// `typedef Boarding = void Function(Ticket);` and `typedef void Boarding(Ticket t);`: a name
    /// for a type
    fn type_alias(&self, node: Node) -> Option<Stmt> {
        let parts = children(node);
        let name = parts.iter().find(|n| n.kind() == "type_identifier")?;
        let line = self.line(*name);
        let names = parts.iter().find(|n| n.kind() == "type_parameters").map(|p| self.type_params(*p)).unwrap_or_default();
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let value = match parts.iter().find(|n| n.kind() == "formal_parameter_list") {
            // The old way: a function type with its return type first
            Some(list) => {
                let mut types = Vec::new();
                if let Some(ret) = parts.iter().find(|n| n.kind() == "type") {
                    types.extend(self.hint(*ret));
                }
                self.types_in(*list, &mut types);
                Expr { line, kind: ExprKind::Other(types) }
            }
            None => parts.iter().rfind(|n| n.kind() == "type").and_then(|t| self.hint(*t)).unwrap_or(Expr { line, kind: ExprKind::Plain }),
        };
        self.generics.borrow_mut().truncate(depth);
        Some(Stmt::Assign { targets: vec![name_expr(&self.text(*name), line)], hint: None, value: Some(value) })
    }

    // ---------- classes ----------

    /// Annotations are uses: `@JsonKey(name: 'x')` uses `JsonKey`.
    fn annotations(&self, node: Node) -> Vec<Expr> {
        children(node).into_iter().filter(|n| n.kind() == "annotation").map(|a| self.annotation(a)).collect()
    }

    fn annotation(&self, a: Node) -> Expr {
        let line = self.line(a);
        let mut parts = Vec::new();
        let mut name: Option<Expr> = None;
        for c in children(a) {
            match c.kind() {
                "identifier" => {
                    let at = self.line(c);
                    name = Some(match name {
                        Some(base) => Expr { line: at, kind: ExprKind::Attr(Box::new(base), self.text(c)) },
                        None => name_expr(&self.text(c), at),
                    });
                }
                "annotation_arguments" | "arguments" => parts.extend(self.args(c).into_iter().map(named_part)),
                _ => {}
            }
        }
        parts.splice(0..0, name);
        Expr { line, kind: ExprKind::Other(parts) }
    }

    /// The names in `<T, U>`
    fn type_params(&self, node: Node) -> Vec<String> {
        children(node)
            .into_iter()
            .filter(|p| p.kind() == "type_parameter")
            .filter_map(|p| p.child_by_field_name("name").or_else(|| children(p).into_iter().find(|n| matches!(n.kind(), "type_identifier" | "identifier"))))
            .map(|n| self.text(n))
            .collect()
    }

    fn type_declaration(&self, node: Node) -> Option<Class> {
        let names = node.child_by_field_name("type_parameters").map(|p| self.type_params(p)).unwrap_or_default();
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let class = self.type_declaration_inside(node);
        self.generics.borrow_mut().truncate(depth);
        class
    }

    fn base(&self, t: Node, bases: &mut Vec<Arg>) {
        if let Some(value) = self.hint(t) {
            bases.push(Arg { name: None, spread: false, value });
        }
    }

    /// The types of a `with` or an `implements`
    fn bases_in(&self, node: Node, bases: &mut Vec<Arg>) {
        for t in children(node) {
            match t.kind() {
                "type" => self.base(t, bases),
                "mixins" | "interfaces" => self.bases_in(t, bases),
                _ => {}
            }
        }
    }

    fn type_declaration_inside(&self, node: Node) -> Option<Class> {
        let kind = node.kind();
        let decorators = self.annotations(node);
        // `class Ship = Boat with Sails;`
        if let Some(app) = children(node).into_iter().find(|n| n.kind() == "mixin_application_class") {
            let name = children(app).into_iter().find(|n| n.kind() == "identifier")?;
            let mut bases = Vec::new();
            for m in children(app).into_iter().filter(|n| n.kind() == "mixin_application") {
                self.bases_in(m, &mut bases);
            }
            self.bases_in(app, &mut bases);
            let at = self.line(name);
            return Some(Class { name: self.text(name), line: at, end: self.end(node), bases, decorators, body: Vec::new(), doc: None });
        }
        let name_node = match kind {
            "extension_type_declaration" => node.child_by_field_name("name").and_then(|n| children(n).into_iter().find(|c| c.kind() == "identifier")),
            _ => node.child_by_field_name("name"),
        };
        let (name, at) = match name_node {
            Some(n) => (self.text(n), self.line(n)),
            // An extension without a name: only the code that uses its members finds it.
            None if kind == "extension_declaration" => (format!("extension${}", self.line(node)), self.line(node)),
            None => return None,
        };
        let mut bases = Vec::new();
        let mut body = Vec::new();
        let mut on = None;
        let mut parent = None;
        for (field, part) in fields(node) {
            match (field, part.kind()) {
                (_, "superclass") => {
                    for t in children(part) {
                        match t.kind() {
                            "type" => {
                                self.base(t, &mut bases);
                                parent = bases.last().map(|b| b.value.clone());
                            }
                            "mixins" => self.bases_in(t, &mut bases),
                            _ => {}
                        }
                    }
                }
                (_, "mixins" | "interfaces") => self.bases_in(part, &mut bases),
                // An extension's type: a use, and the `this` of its methods
                (Some("class"), _) if kind == "extension_declaration" => {
                    if let Some(t) = self.hint(part) {
                        body.push(Stmt::Expr(Expr { line: t.line, kind: ExprKind::Other(vec![t.clone()]) }));
                        on = Some(t);
                    }
                }
                // A mixin's `on` types: the classes it is used on, whose members it uses
                (_, "type") if kind == "mixin_declaration" => self.base(part, &mut bases),
                _ => {}
            }
        }
        let mut known = Vec::new();
        for m in node.child_by_field_name("body").map(children).unwrap_or_default().into_iter().filter(|m| m.kind() == "member_declaration") {
            for d in children(m).into_iter().filter(|d| d.kind() == "declaration" && !children(*d).iter().any(|n| is_signature(n.kind()))) {
                self.fields(d, &mut known);
            }
        }
        let fields = known
            .into_iter()
            .filter_map(|s| match s {
                Stmt::Assign { targets, hint: Some(hint), .. } => match &targets[..] {
                    [Expr { kind: ExprKind::Name(n), .. }] => Some((n.clone(), hint)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let owner = Owner { has_parent: children(node).iter().any(|p| p.kind() == "superclass"), parent, on, constructors: Cell::new(0), fields };
        // `extension type Meters(int value)`: a field, and a constructor that sets it
        if let Some(rep) = node.child_by_field_name("representation")
            && let Some(field) = rep.child_by_field_name("name")
        {
            let hint = rep.child_by_field_name("type").and_then(|t| self.hint(t));
            let line = self.line(field);
            let name = self.text(field);
            body.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: hint.clone(), value: None });
            let this = name_expr("this", line);
            let set = Stmt::Assign { targets: vec![Expr { line, kind: ExprKind::Attr(Box::new(this), name.clone()) }], hint: None, value: Some(name_expr(&name, line)) };
            body.push(Stmt::Function(Function {
                name: "constructor".into(),
                line: at,
                end: self.end(rep),
                params: vec![this_param(at, None), Param { name, line, hint, default: None, spread: false }],
                returns: None,
                decorators: Vec::new(),
                body: vec![set],
                doc: None,
            }));
            owner.constructors.set(1);
        }
        if let Some(members) = node.child_by_field_name("body") {
            for m in children(members) {
                match m.kind() {
                    "enum_entry" => body.push(self.enum_entry(m, &name)),
                    "member_declaration" => self.member(m, &owner, &mut body),
                    _ => {}
                }
            }
        }
        // A class with no constructor has one that calls its parent's.
        if kind == "class_declaration" && owner.has_parent && owner.constructors.get() == 0 {
            body.push(Stmt::Function(Function {
                name: "constructor".into(),
                line: at,
                end: at,
                params: vec![this_param(at, None)],
                returns: None,
                decorators: Vec::new(),
                body: vec![super_call(owner.parent.as_ref(), "constructor", Vec::new(), at)],
                doc: None,
            }));
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    /// `calm(1)` of `enum Weather`: an object that its constructor makes
    fn enum_entry(&self, m: Node, enum_name: &str) -> Stmt {
        let name = m.child_by_field_name("name");
        let line = name.map_or(self.line(m), |n| self.line(n));
        let args = children(m).into_iter().find(|n| n.kind() == "arguments").map(|a| self.args(a)).unwrap_or_default();
        let class = name_expr(enum_name, line);
        // `gale.strong(9)` calls a named constructor.
        let callee = match children(m).into_iter().filter(|n| n.kind() == "identifier").nth(1) {
            Some(ctor) => Expr { line, kind: ExprKind::Attr(Box::new(class), self.text(ctor)) },
            None => class,
        };
        let made = Expr { line, kind: ExprKind::Call(Box::new(callee), args) };
        let target = name_expr(&name.map(|n| self.text(n)).unwrap_or_default(), line);
        Stmt::Assign { targets: vec![target], hint: None, value: Some(made) }
    }

    fn member(&self, m: Node, owner: &Owner, body: &mut Vec<Stmt>) {
        let outer = self.annotations(m);
        for c in children(m) {
            let mut decorators = outer.clone();
            decorators.extend(self.annotations(c));
            match c.kind() {
                "method_declaration" => {
                    if let Some(sig) = c.child_by_field_name("signature") {
                        body.extend(self.signature(sig, c.child_by_field_name("body"), decorators, owner));
                    }
                }
                "declaration" => {
                    let has_signature = children(c).into_iter().any(|n| is_signature(n.kind()) || n.kind() == "external");
                    match has_signature {
                        true => body.extend(self.signature(c, None, decorators, owner)),
                        false => {
                            for e in decorators {
                                body.push(Stmt::Expr(e));
                            }
                            self.fields(c, body);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// A method, a getter, a setter, an operator or a constructor. `node` holds its signature,
    /// with `static` and the initializers of a constructor beside it.
    fn signature(&self, node: Node, code: Option<Node>, decorators: Vec<Expr>, owner: &Owner) -> Option<Stmt> {
        let is_static = has_word(node, "static");
        let parts = children(node);
        // `external void f();` writes the signature inside.
        let sig = parts
            .iter()
            .find(|n| is_signature(n.kind()))
            .copied()
            .or_else(|| parts.iter().filter(|n| n.kind() == "external").flat_map(|e| children(*e)).find(|n| is_signature(n.kind())))?;
        let extra: Vec<Node> = parts.iter().filter(|n| matches!(n.kind(), "initializers" | "redirection")).copied().collect();
        match sig.kind() {
            "constructor_signature" | "constant_constructor_signature" => {
                owner.constructors.set(owner.constructors.get() + 1);
                Some(Stmt::Function(self.constructor(sig, &extra, code, decorators, owner)))
            }
            "factory_constructor_signature" | "redirecting_factory_constructor_signature" => {
                owner.constructors.set(owner.constructors.get() + 1);
                Some(Stmt::Function(self.factory(sig, code, decorators)))
            }
            _ => self.function_of(sig, code, decorators, Some(owner), is_static).map(Stmt::Function),
        }
    }

    /// A function, a method, a getter or a setter. `owner` is the class of a method.
    fn function_of(&self, sig: Node, code: Option<Node>, mut decorators: Vec<Expr>, owner: Option<&Owner>, is_static: bool) -> Option<Function> {
        let names = children(sig).into_iter().find(|n| n.kind() == "type_parameters").map(|p| self.type_params(p)).unwrap_or_default();
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let f = self.function_inside(sig, code, &mut decorators, owner, is_static);
        self.generics.borrow_mut().truncate(depth);
        f
    }

    fn function_inside(&self, sig: Node, code: Option<Node>, decorators: &mut Vec<Expr>, owner: Option<&Owner>, is_static: bool) -> Option<Function> {
        let (name, at) = match sig.kind() {
            "operator_signature" => {
                let op = sig.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                (format!("operator {op}"), self.line(sig))
            }
            _ => {
                let n = sig.child_by_field_name("name")?;
                (self.text(n), self.line(n))
            }
        };
        if matches!(sig.kind(), "getter_signature" | "setter_signature") {
            decorators.push(name_expr("property", at));
        }
        let mut params = Vec::new();
        if let Some(owner) = owner {
            match (is_static, &owner.on) {
                (true, _) => decorators.push(name_expr("classmethod", at)),
                (false, Some(_)) => decorators.push(name_expr("extension", at)),
                _ => {}
            }
            let on = owner.on.clone().filter(|_| !is_static);
            params.push(this_param(at, on));
        }
        let mut first = Vec::new();
        if let Some(list) = children(sig).into_iter().find(|n| n.kind() == "formal_parameter_list") {
            let mut ps = Params::default();
            self.params(list, &mut ps, &mut first);
            params.extend(ps.params);
        }
        let mut body = first;
        if let Some(code) = code {
            body.extend(self.function_body(code));
        }
        Some(Function {
            name,
            line: at,
            end: self.end(code.unwrap_or(sig)),
            params,
            returns: sig.child_by_field_name("return_type").and_then(|t| self.hint(t)),
            decorators: std::mem::take(decorators),
            body,
            doc: None,
        })
    }

    /// The names of a constructor, as `Ship` and `small` in `Ship.small(...)`
    fn constructor_names<'t>(&self, sig: Node<'t>) -> Vec<Node<'t>> {
        fields(sig).into_iter().filter(|(f, n)| *f == Some("name") && n.kind() == "identifier").map(|(_, n)| n).collect()
    }

    fn formal_list<'t>(&self, sig: Node<'t>) -> Option<Node<'t>> {
        children(sig).into_iter().find(|n| n.kind() == "formal_parameter_list")
    }

    fn constructor(&self, sig: Node, extra: &[Node], code: Option<Node>, decorators: Vec<Expr>, owner: &Owner) -> Function {
        let names = self.constructor_names(sig);
        let at = names.first().map_or(self.line(sig), |n| self.line(*n));
        let named = names.get(1).map(|n| self.text(*n));
        let mut params = vec![this_param(at, None)];
        let mut ps = Params::default();
        let mut first = Vec::new();
        if let Some(list) = self.formal_list(sig) {
            self.params(list, &mut ps, &mut first);
        }
        // `this.x` without a type has the type of the field.
        for i in &ps.of_fields {
            if let Some(p) = ps.params.get_mut(*i).filter(|p| p.hint.is_none()) {
                p.hint = owner.fields.get(&p.name).cloned();
            }
        }
        params.extend(ps.params);
        let mut body = first;
        body.extend(ps.sets);
        let mut passes = Some(ps.passes);
        let mut calls_other = false;
        for e in extra {
            match e.kind() {
                "initializers" => {
                    for entry in children(*e) {
                        self.initializer(entry, owner, &mut passes, &mut calls_other, &mut body);
                    }
                }
                // `: this(...)` and `: this.named(...)`
                "redirection" => {
                    let line = self.line(*e);
                    let ctor = children(*e).into_iter().find(|n| n.kind() == "identifier").map_or("constructor".to_string(), |n| self.text(n));
                    let args = children(*e).into_iter().find(|n| n.kind() == "arguments").map(|a| self.args(a)).unwrap_or_default();
                    let callee = Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), ctor) };
                    body.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }));
                    calls_other = true;
                }
                _ => {}
            }
        }
        // A constructor that calls no other calls the parent's unnamed one.
        if !calls_other && owner.has_parent {
            body.insert(0, super_call(owner.parent.as_ref(), "constructor", passes.take().unwrap_or_default(), at));
        }
        if let Some(code) = code {
            body.extend(self.function_body(code));
        }
        // A named constructor gives the object it made.
        if named.is_some() {
            body.push(Stmt::Return(Some(name_expr("this", at)), at));
        }
        Function {
            name: named.unwrap_or_else(|| "constructor".into()),
            line: at,
            end: self.end(code.unwrap_or(sig)),
            params,
            returns: None,
            decorators,
            body,
            doc: None,
        }
    }

    /// One entry of `: x = 1, super(y), assert(z)`
    fn initializer(&self, entry: Node, owner: &Owner, passes: &mut Option<Vec<Arg>>, calls_other: &mut bool, body: &mut Vec<Stmt>) {
        let line = self.line(entry);
        if has_word(entry, "super") {
            let ctor = children(entry).into_iter().find(|n| n.kind() == "identifier").map_or("constructor".to_string(), |n| self.text(n));
            // What `super.x` parameters give comes first.
            let mut args = passes.take().unwrap_or_default();
            args.extend(children(entry).into_iter().find(|n| n.kind() == "arguments").map(|a| self.args(a)).unwrap_or_default());
            body.push(super_call(owner.parent.as_ref(), &ctor, args, line));
            *calls_other = true;
            return;
        }
        for c in children(entry) {
            match c.kind() {
                "field_initializer" => {
                    let Some(name) = c.child_by_field_name("name").or_else(|| children(c).into_iter().find(|n| n.kind() == "identifier")) else { continue };
                    let at = self.line(name);
                    let target = Expr { line: at, kind: ExprKind::Attr(Box::new(name_expr("this", at)), self.text(name)) };
                    let value = c.child_by_field_name("value").map(|v| self.expr(v));
                    body.push(Stmt::Assign { targets: vec![target], hint: None, value });
                }
                "assertion" => {
                    for e in children(c) {
                        body.push(Stmt::Expr(self.expr(e)));
                    }
                }
                _ => body.push(Stmt::Expr(self.expr(c))),
            }
        }
    }

    /// `factory Ship.make(...) { ... }` and `factory Ship.other() = Boat;`: a class method
    fn factory(&self, sig: Node, code: Option<Node>, mut decorators: Vec<Expr>) -> Function {
        let names = self.constructor_names(sig);
        let at = names.first().map_or(self.line(sig), |n| self.line(*n));
        let named = names.get(1).map(|n| self.text(*n));
        decorators.push(name_expr("classmethod", at));
        let mut params = vec![this_param(at, None)];
        let mut first = Vec::new();
        if let Some(list) = self.formal_list(sig) {
            let mut ps = Params::default();
            self.params(list, &mut ps, &mut first);
            params.extend(ps.params);
        }
        let mut body = first;
        // `= Boat` and `= Boat.named`: the constructor that makes the object
        if let Some(target_node) = sig.child_by_field_name("target")
            && let Some(target) = self.hint(target_node)
        {
            let line = target.line;
            let after = children(sig).into_iter().filter(|n| n.kind() == "identifier" && n.start_byte() > target_node.start_byte()).last();
            let callee = match after {
                Some(ctor) => Expr { line, kind: ExprKind::Attr(Box::new(target), self.text(ctor)) },
                None => target,
            };
            body.push(Stmt::Return(Some(Expr { line, kind: ExprKind::Call(Box::new(callee), Vec::new()) }), line));
        }
        if let Some(code) = code {
            body.extend(self.function_body(code));
        }
        Function {
            name: named.unwrap_or_else(|| "constructor".into()),
            line: at,
            end: self.end(code.unwrap_or(sig)),
            params,
            returns: None,
            decorators,
            body,
            doc: None,
        }
    }

    /// Fields and variables: `final int a = 1, b;`
    fn fields(&self, node: Node, out: &mut Vec<Stmt>) {
        let ty = node.child_by_field_name("type").or_else(|| children(node).into_iter().find(|n| n.kind() == "type"));
        let hint = ty.and_then(|t| self.hint(t));
        for list in children(node).into_iter().filter(|n| matches!(n.kind(), "initialized_identifier_list" | "static_final_declaration_list")) {
            for item in children(list) {
                let Some(name) = item.child_by_field_name("name") else { continue };
                let line = self.line(name);
                let value = item.child_by_field_name("value").map(|v| self.expr(v));
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: hint.clone(), value });
            }
        }
    }

    /// The parameters of a function. Their annotations are uses, at the start of `first`.
    fn params(&self, list: Node, out: &mut Params, first: &mut Vec<Stmt>) {
        for c in children(list) {
            match c.kind() {
                "formal_parameter" => self.param(c, false, out, first),
                "optional_formal_parameters" => {
                    let named = self.text(c).starts_with('{');
                    for (field, p) in fields(c) {
                        match (field, p.kind()) {
                            (Some("default_value"), _) => {
                                let value = self.expr(p);
                                if let Some(last) = out.params.last_mut() {
                                    last.default = Some(value);
                                }
                            }
                            (_, "formal_parameter") => self.param(p, named, out, first),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn param(&self, node: Node, named: bool, out: &mut Params, first: &mut Vec<Stmt>) {
        for e in self.annotations(node) {
            first.push(Stmt::Expr(e));
        }
        let parts = children(node);
        let ty = parts.iter().find(|n| n.kind() == "type").copied();
        // `this.x` sets a field, and `super.x` is given to the parent's constructor.
        if let Some(special) = parts.iter().find(|n| matches!(n.kind(), "field_formal_parameter" | "super_formal_parameter")) {
            let Some(name) = special.child_by_field_name("name") else { return };
            let line = self.line(name);
            let text = self.text(name);
            let hint = children(*special).into_iter().find(|n| n.kind() == "type").and_then(|t| self.hint(t));
            match special.kind() {
                "field_formal_parameter" => {
                    let target = Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), text.clone()) };
                    out.sets.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(name_expr(&text, line)) });
                    out.of_fields.push(out.params.len());
                }
                _ => out.passes.push(Arg { name: named.then(|| text.clone()), spread: false, value: name_expr(&text, line) }),
            }
            out.params.push(Param { name: text, line, hint, default: None, spread: false });
            return;
        }
        let name = node.child_by_field_name("name").or_else(|| parts.iter().rfind(|n| n.kind() == "identifier").copied());
        let Some(name) = name else { return };
        // `int old(int x)`: a function, written the old way
        let hint = match parts.iter().find(|n| n.kind() == "formal_parameter_list") {
            Some(list) => {
                let mut types = Vec::new();
                types.extend(ty.and_then(|t| self.hint(t)));
                self.types_in(*list, &mut types);
                Some(Expr { line: self.line(name), kind: ExprKind::Other(types) })
            }
            None => ty.and_then(|t| self.hint(t)),
        };
        out.params.push(Param { name: self.text(name), line: self.line(name), hint, default: None, spread: false });
    }

    // ---------- statements ----------

    /// The code of a function: a block, or `=> value`
    fn function_body(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for c in children(node) {
            match c.kind() {
                "block" => out.extend(self.block(c)),
                _ => {
                    let line = self.line(c);
                    let value = self.value(c, &mut out);
                    out.push(Stmt::Return(Some(value), line));
                }
            }
        }
        out
    }

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "block" => {
                for c in children(node) {
                    self.statement(c, &mut out);
                }
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b)).unwrap_or_default()
    }

    /// The value of an expression, with the statements that a cascade in it needs written first
    fn value(&self, node: Node, out: &mut Vec<Stmt>) -> Expr {
        match node.kind() {
            "cascade" => self.cascade(node, None, out),
            _ => self.expr(node),
        }
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "block" => out.extend(self.block(node)),
            "local_variable_declaration" => {
                for c in children(node) {
                    match c.kind() {
                        "initialized_variable_declaration" => self.locals(c, out),
                        "pattern_variable_declaration" => {
                            let parts = children(c);
                            let value = parts.iter().rfind(|n| !is_pattern(n.kind())).map(|v| self.value(*v, out)).unwrap_or(self.plain(c));
                            let mut set = Vec::new();
                            let mut uses = Vec::new();
                            for p in parts.iter().filter(|n| is_pattern(n.kind())) {
                                uses.push(self.pattern(*p, &value, &mut set));
                            }
                            uses.insert(0, value);
                            out.push(Stmt::Expr(Expr { line, kind: ExprKind::Other(uses) }));
                            out.extend(set);
                        }
                        _ => {}
                    }
                }
            }
            "local_function_declaration" => {
                let parts = children(node);
                if let Some(sig) = parts.iter().find(|n| n.kind() == "function_signature") {
                    let code = parts.iter().find(|n| n.kind() == "function_body").copied();
                    out.extend(self.function_of(*sig, code, self.annotations(node), None, false).map(Stmt::Function));
                }
            }
            "expression_statement" => {
                for e in children(node) {
                    self.expression_statement(e, out);
                }
            }
            "return_statement" => {
                let value = children(node).first().map(|e| self.value(*e, out));
                out.push(Stmt::Return(value, line));
            }
            "if_statement" => {
                let cond = node.child_by_field_name("condition");
                let subject = cond.map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let mut test = vec![subject.clone()];
                let mut body = Vec::new();
                // `if (x case Ship s when s.big)`
                for (field, c) in fields(node) {
                    match field {
                        Some("guard") => body.push(Stmt::Expr(self.expr(c))),
                        _ if is_pattern(c.kind()) => test.push(self.pattern(c, &subject, &mut body)),
                        _ => {}
                    }
                }
                let test = match test.len() {
                    1 => subject,
                    _ => Expr { line, kind: ExprKind::Other(test) },
                };
                body.extend(self.field_block(node, "consequence"));
                out.push(Stmt::If { test, body, other: self.field_block(node, "alternative") });
            }
            "for_statement" => self.for_statement(node, out),
            "while_statement" | "do_statement" => out.push(Stmt::While {
                test: node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node)),
                body: self.field_block(node, "body"),
                other: Vec::new(),
            }),
            "switch_statement" => out.push(Stmt::Expr(self.switch(node))),
            "try_statement" => self.try_statement(node, out),
            "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            "rethrow_statement" => out.push(Stmt::Raise(Vec::new())),
            "yield_statement" | "yield_each_statement" => {
                for e in children(node) {
                    let value = self.expr(e);
                    out.push(Stmt::Expr(Expr { line, kind: ExprKind::Yield(Some(Box::new(value))) }));
                }
            }
            "assert_statement" => {
                for a in children(node) {
                    for e in children(a) {
                        out.push(Stmt::Expr(self.expr(e)));
                    }
                }
            }
            "labeled_statement" => {
                for c in children(node).into_iter().skip(1) {
                    self.statement(c, out);
                }
            }
            "empty_statement" => {}
            _ => self.expression_statement(node, out),
        }
    }

    /// `final Ship a = x, b;` in a function. A name without a type is declared all the same.
    fn locals(&self, node: Node, out: &mut Vec<Stmt>) {
        let ty = children(node).into_iter().find(|n| n.kind() == "type");
        let hint = match ty {
            Some(t) => self.hint(t).or_else(|| Some(declares(self.line(t)))),
            None => Some(declares(self.line(node))),
        };
        let mut items = vec![node];
        items.extend(children(node).into_iter().filter(|n| n.kind() == "initialized_identifier"));
        for item in items {
            let Some(name) = item.child_by_field_name("name") else { continue };
            let target = name_expr(&self.text(name), self.line(name));
            match item.child_by_field_name("value") {
                Some(v) if v.kind() == "cascade" => {
                    self.cascade(v, Some((target, hint.clone())), out);
                }
                value => out.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value: value.map(|v| self.expr(v)) }),
            }
        }
    }

    fn for_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        // `for (final ship in ships)`
        if let Some(over) = node.child_by_field_name("value") {
            let target = node.child_by_field_name("name").map(|n| name_expr(&self.text(n), self.line(n))).unwrap_or(self.plain(node));
            let mut body = Vec::new();
            if let Some(hint) = children(node).into_iter().find(|n| n.kind() == "type").and_then(|t| self.hint(t)) {
                body.push(Stmt::Assign { targets: vec![target.clone()], hint: Some(hint), value: None });
            }
            body.extend(self.field_block(node, "body"));
            out.push(Stmt::For { target, over: self.expr(over), body, other: Vec::new() });
            return;
        }
        let mut updates = Vec::new();
        for (field, c) in fields(node) {
            match (field, c.kind()) {
                (Some("init"), "local_variable_declaration") => self.statement(c, out),
                (Some("init"), _) => self.expression_statement(c, out),
                (Some("update"), _) => self.expression_statement(c, &mut updates),
                _ => {}
            }
        }
        let mut body = self.field_block(node, "body");
        body.extend(updates);
        out.push(Stmt::While {
            test: node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node)),
            body,
            other: Vec::new(),
        });
    }

    /// `try { } on Error catch (e) { } catch (e) { } finally { }`
    fn try_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let body = self.field_block(node, "body");
        let mut catches = Vec::new();
        let mut last = Vec::new();
        let mut error = None;
        let mut known_as = None;
        for (field, c) in fields(node) {
            match (field, c.kind()) {
                (Some("body"), _) => {}
                (_, "type") => error = self.hint(c),
                (_, "catch_clause") => known_as = c.child_by_field_name("exception").map(|e| self.text(e)),
                (_, "block") => catches.push(Catch { error: error.take(), known_as: known_as.take(), body: self.block(c) }),
                (_, "finally_clause") => {
                    for b in children(c) {
                        last.extend(self.block(b));
                    }
                }
                _ => {}
            }
        }
        out.push(Stmt::Try { body, catches, other: Vec::new(), last });
    }

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        match node.kind() {
            "assignment_expression" => {
                let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
                    out.push(Stmt::Expr(self.expr(node)));
                    return;
                };
                let operator = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_else(|| "=".into());
                let target = self.expr(left);
                if operator != "=" {
                    out.push(Stmt::Change(target, self.expr(right)));
                } else if right.kind() == "cascade" && matches!(target.kind, ExprKind::Name(_)) {
                    self.cascade(right, Some((target, None)), out);
                } else {
                    let value = self.value(right, out);
                    out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) });
                }
            }
            "postfix_expression" => {
                let target = node.child_by_field_name("argument").map(|a| self.expr(a)).unwrap_or(self.plain(node));
                out.push(Stmt::Change(target, self.plain(node)));
            }
            "cascade" => {
                self.cascade(node, None, out);
            }
            "throw_expression" => out.push(Stmt::Raise(children(node).into_iter().map(|e| self.expr(e)).collect())),
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    // ---------- cascades ----------

    /// `ship..sail()..speed = 3` as statements on one object. `into` names the variable that
    /// gets the object, with its type. Gives the object.
    fn cascade(&self, node: Node, into: Option<(Expr, Option<Expr>)>, out: &mut Vec<Stmt>) -> Expr {
        let parts = children(node);
        let Some(first) = parts.first() else { return self.plain(node) };
        let target = self.expr(*first);
        let object = match into {
            Some((name, hint)) => {
                out.push(Stmt::Assign { targets: vec![name.clone()], hint, value: Some(target) });
                name
            }
            None if matches!(&target.kind, ExprKind::Name(_)) => target,
            None => {
                let name = name_expr(&self.temp(), target.line);
                out.push(Stmt::Assign { targets: vec![name.clone()], hint: Some(declares(target.line)), value: Some(target) });
                name
            }
        };
        for section in parts.iter().skip(1).filter(|n| n.kind() == "cascade_section") {
            out.push(self.cascade_section(*section, &object));
        }
        object
    }

    /// A cascade inside an expression: its object gets a name, and its sections are uses.
    fn cascade_expr(&self, node: Node) -> ExprKind {
        let parts = children(node);
        let Some(first) = parts.first() else { return ExprKind::Plain };
        let target = self.expr(*first);
        let line = target.line;
        let name = self.temp();
        let object = name_expr(&name, line);
        let mut uses = vec![Expr { line, kind: ExprKind::Named(name, Box::new(target)) }];
        for section in parts.iter().skip(1).filter(|n| n.kind() == "cascade_section") {
            match self.cascade_section(*section, &object) {
                Stmt::Assign { targets, value, .. } => uses.extend(targets.into_iter().chain(value)),
                Stmt::Change(a, b) => uses.extend([a, b]),
                Stmt::Expr(e) => uses.push(e),
                _ => {}
            }
        }
        ExprKind::Other(uses)
    }

    fn cascade_section(&self, section: Node, object: &Expr) -> Stmt {
        let parts = children(section);
        let Some(first) = parts.first() else { return Stmt::Expr(self.plain(section)) };
        let part = self.cascade_part(*first, object);
        match parts.get(1) {
            Some(value) => {
                let mut cursor = section.walk();
                let operator = section
                    .children(&mut cursor)
                    .filter(|c| !c.is_named())
                    .map(|c| self.text(c))
                    .find(|t| t.ends_with('=') && !matches!(t.as_str(), "==" | "!=" | "<=" | ">="))
                    .unwrap_or_else(|| "=".into());
                let value = self.expr(*value);
                match operator.as_str() {
                    "=" => Stmt::Assign { targets: vec![part], hint: None, value: Some(value) },
                    _ => Stmt::Change(part, value),
                }
            }
            None => Stmt::Expr(part),
        }
    }

    /// One section of a cascade, on its object
    fn cascade_part(&self, node: Node, object: &Expr) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let field = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "cascade_selector" => match children(node).first() {
                Some(id) if id.kind() == "identifier" => Expr { line: self.line(*id), kind: Attr(Box::new(object.clone()), self.text(*id)) },
                Some(index) => Expr { line, kind: Index(Box::new(object.clone()), vec![self.expr(*index)]) },
                None => object.clone(),
            },
            "cascade_member_expression" | "cascade_null_aware_member_expression" => {
                let base = field("object").map(|o| self.cascade_part(o, object)).unwrap_or_else(|| object.clone());
                match field("property") {
                    Some(p) => Expr { line: self.line(p), kind: Attr(Box::new(base), self.text(p)) },
                    None => base,
                }
            }
            "cascade_null_assertion_expression" => field("value").map(|v| self.cascade_part(v, object)).unwrap_or_else(|| object.clone()),
            "cascade_index_expression" => {
                let base = field("object").map(|o| self.cascade_part(o, object)).unwrap_or_else(|| object.clone());
                Expr { line, kind: Index(Box::new(base), field("index").map(|i| vec![self.expr(i)]).unwrap_or_default()) }
            }
            "cascade_call_expression" => {
                let callee = match (field("function"), field("property")) {
                    (Some(f), _) => self.cascade_part(f, object),
                    (None, Some(p)) => Expr { line: self.line(p), kind: Attr(Box::new(object.clone()), self.text(p)) },
                    (None, None) => object.clone(),
                };
                let args = field("arguments").map(|a| self.args(a)).unwrap_or_default();
                Expr { line: callee.line, kind: Call(Box::new(callee), args) }
            }
            _ => self.expr(node),
        }
    }

    // ---------- switch and patterns ----------

    /// `switch (x) { case A: ...; case Ship s: ... }` and `switch (x) { A => 1, _ => 2 }`. The
    /// code of each case runs inside a function written in place, which sees the names around it.
    fn switch(&self, node: Node) -> Expr {
        let line = self.line(node);
        let subject = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
        let mut parts = vec![subject.clone()];
        let mut cases = Vec::new();
        for (field, c) in fields(node) {
            match c.kind() {
                "switch_block" => cases.extend(children(c)),
                _ if field == Some("body") => cases.push(c),
                _ => {}
            }
        }
        for case in cases {
            let mut code = Vec::new();
            let items = fields(case);
            let is_expression = case.kind() == "switch_expression_case";
            for (i, (field, c)) in items.iter().enumerate() {
                let last = i + 1 == items.len();
                if *field == Some("guard") {
                    code.push(Stmt::Expr(self.expr(*c)));
                } else if is_expression && last {
                    let value = self.value(*c, &mut code);
                    code.push(Stmt::Return(Some(value), self.line(*c)));
                } else if is_pattern(c.kind()) {
                    parts.push(self.pattern(*c, &subject, &mut code));
                } else {
                    self.statement(*c, &mut code);
                }
            }
            let at = self.line(case);
            let f = Function { name: String::new(), line: at, end: self.end(case), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
            parts.push(Expr { line: at, kind: ExprKind::Call(Box::new(Expr { line: at, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) });
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    /// A pattern, on the value it matches. A name that it declares is set in `body`. Gives
    /// what the pattern uses.
    fn pattern(&self, node: Node, subject: &Expr, body: &mut Vec<Stmt>) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        match node.kind() {
            // `Weather.gale`, `_`, `1`
            "constant_pattern" => {
                let parts = children(node);
                if !parts.is_empty() && parts.iter().all(|n| matches!(n.kind(), "identifier" | "type_identifier")) {
                    if parts.len() == 1 && self.text(parts[0]) == "_" {
                        return self.plain(node);
                    }
                    let mut iter = parts.into_iter();
                    let Some(first) = iter.next() else { return self.plain(node) };
                    let base = name_expr(&self.text(first), self.line(first));
                    return iter.fold(base, |base, n| Expr { line: self.line(n), kind: Attr(Box::new(base), self.text(n)) });
                }
                Expr { line, kind: Other(parts.into_iter().map(|e| self.expr(e)).collect()) }
            }
            // `Ship s`, `final s`, `var _`
            "variable_pattern" => {
                let hint = children(node).into_iter().find(|n| n.kind() == "type").and_then(|t| self.hint(t));
                if let Some(name) = node.child_by_field_name("name").filter(|n| self.text(*n) != "_") {
                    let value = match &hint {
                        Some(h) => Expr { line, kind: Cast(Box::new(subject.clone()), Box::new(h.clone())) },
                        None => subject.clone(),
                    };
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: Some(declares(line)), value: Some(value) });
                }
                Expr { line, kind: Other(hint.into_iter().collect()) }
            }
            // `Ship(:final name, size: var s)`: each field is read from the ship.
            "object_pattern" => {
                let parts = children(node);
                let names: Vec<Node> = parts.iter().take_while(|n| n.kind() == "type_identifier").copied().collect();
                let mut iter = names.into_iter();
                let Some(first) = iter.next() else { return self.plain(node) };
                let base = name_expr(&self.text(first), self.line(first));
                let class = iter.fold(base, |base, n| Expr { line: self.line(n), kind: Attr(Box::new(base), self.text(n)) });
                let object = Expr { line, kind: Cast(Box::new(subject.clone()), Box::new(class.clone())) };
                let mut uses = vec![class];
                let mut label = None;
                for p in parts.into_iter().skip_while(|n| n.kind() == "type_identifier") {
                    if p.kind() == "label" {
                        label = children(p).into_iter().find(|n| n.kind() == "identifier");
                        continue;
                    }
                    // `:final name` reads the field of the same name.
                    let field = label.take().or_else(|| match p.kind() {
                        "variable_pattern" => p.child_by_field_name("name"),
                        _ => None,
                    });
                    let inner = match field {
                        Some(f) => Expr { line: self.line(f), kind: Attr(Box::new(object.clone()), self.text(f)) },
                        None => self.plain(p),
                    };
                    uses.push(inner.clone());
                    uses.push(self.pattern(p, &inner, body));
                }
                Expr { line, kind: Other(uses) }
            }
            _ if is_pattern(node.kind()) => {
                let unknown = Expr { line, kind: Plain };
                let mut uses = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        k if is_pattern(k) => uses.push(self.pattern(c, &unknown, body)),
                        "type" => uses.extend(self.hint(c)),
                        "label" => {}
                        _ => uses.push(self.expr(c)),
                    }
                }
                Expr { line, kind: Other(uses) }
            }
            _ => self.expr(node),
        }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        children(list)
            .into_iter()
            .map(|a| match a.kind() {
                "named_argument" => {
                    let label = children(a).into_iter().find(|n| n.kind() == "label").and_then(|l| children(l).into_iter().next()).map(|n| self.text(n));
                    let value = children(a).into_iter().rfind(|n| n.kind() != "label").map(|v| self.expr(v)).unwrap_or(self.plain(a));
                    Arg { name: label, spread: false, value }
                }
                _ => Arg { name: None, spread: false, value: self.expr(a) },
            })
            .collect()
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let field = |name: &str| node.child_by_field_name(name);
        let kind = match node.kind() {
            "identifier" | "type_identifier" | "identifier_dollar_escaped" => Name(self.text(node)),
            "this" => Name("this".into()),
            "super" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "member_expression" | "null_aware_member_expression" | "assignable_expression" if field("property").is_some() => {
                let base = field("object").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let Some(p) = field("property") else { return base };
                return Expr { line: self.line(p), kind: Attr(Box::new(base), self.text(p)) };
            }
            "index_expression" | "assignable_expression" if field("index").is_some() => {
                let base = field("object").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                Index(Box::new(base), field("index").map(|i| vec![self.expr(i)]).unwrap_or_default())
            }
            "assignable_expression" | "parenthesized_expression" => {
                return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node));
            }
            "call_expression" => {
                let callee = field("function").map(|f| self.expr(f)).unwrap_or(self.plain(node));
                let args = field("arguments").map(|a| self.args(a)).unwrap_or_default();
                return Expr { line: callee.line, kind: Call(Box::new(callee), args) };
            }
            "instantiation_expression" => return field("function").map(|f| self.expr(f)).unwrap_or(self.plain(node)),
            // `new Ship()`, `const Ship.named()`
            "new_expression" | "const_object_expression" => {
                let class = field("type").and_then(|t| self.hint(t)).unwrap_or(self.plain(node));
                let callee = match children(node).into_iter().find(|n| n.kind() == "identifier") {
                    Some(ctor) => Expr { line: self.line(ctor), kind: Attr(Box::new(class), self.text(ctor)) },
                    None => class,
                };
                let args = field("arguments").or_else(|| children(node).into_iter().find(|n| n.kind() == "arguments")).map(|a| self.args(a)).unwrap_or_default();
                return Expr { line: callee.line, kind: Call(Box::new(callee), args) };
            }
            // `Box<int>.of(1)` and `p.Box<int>.of(1)`, a named constructor of a class with its types
            "constructor_invocation" => {
                let parts = children(node);
                let names: Vec<Node> = parts.iter().filter(|n| n.kind() == "type_identifier").copied().collect();
                let (Some(first), Some(ctor)) = (names.first(), field("constructor")) else { return Expr { line, kind: Other(parts.into_iter().map(|e| self.expr(e)).collect()) } };
                let class = names[1..].iter().fold(name_expr(&self.text(*first), self.line(*first)), |base, n| Expr { line: self.line(*n), kind: Attr(Box::new(base), self.text(*n)) });
                let types: Vec<Expr> = parts.iter().filter(|n| n.kind() == "type_arguments").flat_map(|a| children(*a)).map(|t| self.hint(t).unwrap_or(self.plain(t))).collect();
                let class = match types.is_empty() {
                    true => class,
                    false => Expr { line: class.line, kind: Index(Box::new(class), types) },
                };
                let callee = Expr { line: self.line(ctor), kind: Attr(Box::new(class), self.text(ctor)) };
                let args = field("arguments").map(|a| self.args(a)).unwrap_or_default();
                return Expr { line: callee.line, kind: Call(Box::new(callee), args) };
            }
            // `Ship.new` and `Ship.named`, a constructor not called
            "constructor_tearoff" => {
                let parts = children(node);
                let Some(class) = parts.first() else { return self.plain(node) };
                let ctor = parts.iter().skip(1).find(|n| n.kind() == "identifier").map_or("constructor".to_string(), |n| self.text(*n));
                Attr(Box::new(name_expr(&self.text(*class), self.line(*class))), ctor)
            }
            "await_expression" => Await(Box::new(children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)))),
            "unary_expression" | "prefix_expression" => {
                let operand = fields(node).into_iter().filter(|(f, _)| *f != Some("operator")).map(|(_, n)| n).last();
                return operand.map(|e| self.expr(e)).unwrap_or(self.plain(node));
            }
            "postfix_expression" => return field("argument").or_else(|| children(node).into_iter().next()).map(|e| self.expr(e)).unwrap_or(self.plain(node)),
            "null_assertion_expression" => return field("value").or_else(|| children(node).into_iter().next()).map(|e| self.expr(e)).unwrap_or(self.plain(node)),
            "throw_expression" => Other(children(node).into_iter().map(|e| self.expr(e)).collect()),
            "conditional_expression" => {
                let test = children(node).into_iter().next().map(|c| self.expr(c)).unwrap_or(self.plain(node));
                Choice {
                    yes: Box::new(field("consequence").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                    test: Box::new(test),
                    no: Box::new(field("alternative").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                }
            }
            "additive_expression" | "multiplicative_expression" | "relational_expression" | "equality_expression"
            | "logical_and_expression" | "logical_or_expression" | "bitwise_and_expression" | "bitwise_or_expression"
            | "bitwise_xor_expression" | "shift_expression" | "if_null_expression" => {
                let op = match node.kind() {
                    "logical_and_expression" => "and".to_string(),
                    "logical_or_expression" | "if_null_expression" => "or".to_string(),
                    _ => field("operator").map(|o| self.text(o)).unwrap_or_else(|| "+".into()),
                };
                let mut operands = fields(node).into_iter().filter(|(f, _)| *f != Some("operator")).map(|(_, n)| self.expr(n));
                let Some(first) = operands.next() else { return self.plain(node) };
                return operands.fold(first, |left, right| Expr { line, kind: Binary(op.clone(), Box::new(left), Box::new(right)) });
            }
            // `x is Ship`: from here on `x` is a ship.
            "type_test_expression" => {
                let value = children(node).into_iter().next().map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let test = children(node).into_iter().find(|n| n.kind() == "type_test");
                let negated = test.is_some_and(|t| children(t).into_iter().any(|n| n.kind() == "is_operator" && self.text(n).contains('!')));
                let hint = test.and_then(|t| children(t).into_iter().find(|n| n.kind() == "type")).and_then(|t| self.hint(t));
                let mut parts = vec![value.clone()];
                if let Some(hint) = hint {
                    if let (false, Name(name)) = (negated, &value.kind) {
                        let cast = Expr { line, kind: Cast(Box::new(value.clone()), Box::new(hint.clone())) };
                        parts.push(Expr { line, kind: Named(name.clone(), Box::new(cast)) });
                    }
                    parts.push(Expr { line, kind: Other(vec![hint]) });
                }
                Other(parts)
            }
            "type_cast_expression" => {
                let value = children(node).into_iter().next().map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let hint = children(node).into_iter().find(|n| n.kind() == "type_cast").and_then(|t| children(t).into_iter().find(|n| n.kind() == "type")).and_then(|t| self.hint(t));
                match hint {
                    Some(h) => Cast(Box::new(value), Box::new(h)),
                    None => return value,
                }
            }
            "function_expression" => Func(Box::new(self.lambda(node))),
            "list_literal" => List(children(node).into_iter().filter(|n| n.kind() != "type_arguments").map(|e| self.expr(e)).collect()),
            "set_or_map_literal" => {
                let items: Vec<Node> = children(node).into_iter().filter(|n| n.kind() != "type_arguments").collect();
                match items.iter().any(|n| n.kind() == "map_element") {
                    true => Dict(
                        items
                            .into_iter()
                            .map(|e| match e.kind() {
                                "map_element" => (e.child_by_field_name("key").map(|k| self.expr(k)), e.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(e))),
                                _ => (None, self.expr(e)),
                            })
                            .collect(),
                    ),
                    false => List(items.into_iter().map(|e| self.expr(e)).collect()),
                }
            }
            "record_literal" => Tuple(children(node).into_iter().map(|f| children(f).into_iter().rfind(|n| n.kind() != "label").map(|v| self.expr(v)).unwrap_or(self.plain(f))).collect()),
            "spread_element" => return field("value").or_else(|| children(node).into_iter().next()).map(|v| self.expr(v)).unwrap_or(self.plain(node)),
            "if_element" => Choice {
                yes: Box::new(field("consequence").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                test: Box::new(field("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                no: Box::new(field("alternative").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: Nothing })),
            },
            // `[for (final s in ships) s.name]`
            "for_element" if field("value").is_some() => {
                let target = field("name").map(|n| name_expr(&self.text(n), self.line(n))).unwrap_or(self.plain(node));
                let over = field("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let item = field("body").map(|b| self.expr(b)).unwrap_or(self.plain(node));
                Comprehension { shape: Shape::List, items: vec![item], parts: vec![CompPart::For(target, over)] }
            }
            "string_literal" => {
                let mut parts = Vec::new();
                self.string_parts(node, &mut parts);
                match parts.iter().all(|p| matches!(p, Part::Text(_))) {
                    true => Text(parts.into_iter().map(|p| if let Part::Text(t) = p { t } else { String::new() }).collect()),
                    false => Format(parts),
                }
            }
            "decimal_integer_literal" => match self.text(node).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "null_literal" => Nothing,
            "cascade" => self.cascade_expr(node),
            "switch_expression" => return self.switch(node),
            "assignment_expression" => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "true" | "false" | "hex_integer_literal" | "decimal_floating_point_literal" | "symbol_literal" => Plain,
            "type" => return self.hint(node).unwrap_or(self.plain(node)),
            _ => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    /// The text and the values of a string, as `'$name at ${ship.speed}'`
    fn string_parts(&self, node: Node, parts: &mut Vec<Part>) {
        for c in children(node) {
            match c.kind() {
                k if k.starts_with("template_chars") || k == "escape_sequence" => {
                    let text = self.text(c);
                    match parts.last_mut() {
                        Some(Part::Text(t)) => t.push_str(&text),
                        _ => parts.push(Part::Text(text)),
                    }
                }
                "template_substitution" => {
                    for e in children(c) {
                        parts.push(Part::Value(self.expr(e)));
                    }
                }
                _ => self.string_parts(c, parts),
            }
        }
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut ps = Params::default();
        let mut body = Vec::new();
        if let Some(list) = node.child_by_field_name("parameters") {
            self.params(list, &mut ps, &mut body);
        }
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.function_body(b));
        }
        Function { name: String::new(), line: at, end: self.end(node), params: ps.params, returns: None, decorators: Vec::new(), body, doc: None }
    }

    // ---------- types ----------

    /// What a type says a value is. None for `dynamic`, `var` and `void`, which say nothing.
    fn hint(&self, node: Node) -> Option<Expr> {
        use ExprKind::*;
        let line = self.line(node);
        match node.kind() {
            "type" | "type_not_void" => {
                let parts = children(node);
                if let Some(f) = parts.iter().find(|n| n.kind() == "function_type") {
                    return self.hint(*f);
                }
                if parts.iter().any(|n| n.kind() == "record_type") {
                    return Some(self.plain(node));
                }
                let names: Vec<Node> = parts.iter().filter(|n| n.kind() == "type_identifier").copied().collect();
                let last = names.last()?;
                let text = self.text(*last);
                if matches!(text.as_str(), "dynamic" | "var") {
                    return None;
                }
                let arguments: Vec<Node> = parts.iter().filter(|n| n.kind() == "type_arguments").flat_map(|a| children(*a)).collect();
                // `Future<Ship>` gives a ship to `await`.
                if matches!(text.as_str(), "Future" | "FutureOr") && names.len() == 1 {
                    return arguments.first().and_then(|t| self.hint(*t));
                }
                if names.len() == 1 && self.generics.borrow().contains(&text) {
                    return Some(self.plain(node));
                }
                let args: Vec<Expr> = arguments.into_iter().map(|t| self.hint(t).unwrap_or(self.plain(t))).collect();
                let mut iter = names.into_iter();
                let first = iter.next()?;
                let base = name_expr(&self.text(first), self.line(first));
                let base = iter.fold(base, |base, n| Expr { line: self.line(n), kind: Attr(Box::new(base), self.text(n)) });
                match args.is_empty() {
                    true => Some(base),
                    false => Some(Expr { line: base.line, kind: Index(Box::new(base), args) }),
                }
            }
            "type_identifier" | "identifier" => {
                let text = self.text(node);
                match text.as_str() {
                    "dynamic" | "var" => None,
                    _ if self.generics.borrow().contains(&text) => Some(self.plain(node)),
                    _ => Some(name_expr(&text, line)),
                }
            }
            // `void Function(Ship)`: the types it names are uses, and it is no type that the
            // linker follows.
            "function_type" => {
                let mut types = Vec::new();
                self.types_in(node, &mut types);
                Some(Expr { line, kind: Other(types) })
            }
            "void_type" => None,
            _ => Some(self.plain(node)),
        }
    }

    /// The types written inside a node, as those of a function type's parameters
    fn types_in(&self, node: Node, out: &mut Vec<Expr>) {
        for c in children(node) {
            match c.kind() {
                "type" => out.extend(self.hint(c)),
                "type_parameters" => {}
                _ => self.types_in(c, out),
            }
        }
    }
}

/// What a method of a Dart list or map gives back, when it is one of its things or the list
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, one};
    Some(match (container, name) {
        (
            Ty::Each(_),
            "where" | "toList" | "toSet" | "skip" | "take" | "skipWhile" | "takeWhile" | "sublist" | "getRange" | "followedBy",
        ) => one(container.clone()),
        (Ty::Each(v), "firstWhere" | "lastWhere" | "singleWhere" | "elementAt" | "removeAt" | "removeLast" | "reduce") => v.clone(),
        (Ty::Dict(_, v), "putIfAbsent" | "remove" | "update") => v.clone(),
        _ => return None,
    })
}

/// The methods of a Dart list or map whose function argument gets its things: for a map, the key
/// and the value. `fold` gives what it has so far first.
pub fn passes_items(container: &crate::types::Ty, name: &str) -> Option<Vec<crate::types::Val>> {
    use crate::types::Ty;
    match (container, name) {
        (
            Ty::Each(v),
            "where" | "any" | "every" | "firstWhere" | "lastWhere" | "singleWhere" | "indexWhere" | "lastIndexWhere" | "expand"
            | "removeWhere" | "retainWhere" | "forEach" | "map" | "takeWhile" | "skipWhile",
        ) => Some(vec![v.clone()]),
        (Ty::Each(v), "sort" | "reduce") => Some(vec![v.clone(), v.clone()]),
        (Ty::Each(v), "fold") => Some(vec![Vec::new(), v.clone()]),
        (Ty::Dict(k, v), "forEach" | "map" | "removeWhere" | "updateAll") => Some(vec![k.clone(), v.clone()]),
        (Ty::Dict(_, v), "update") => Some(vec![v.clone()]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ok(source: &str) -> Module {
        let module = read(source).unwrap();
        assert!(!module.has_errors, "{source}");
        module
    }

    fn classes(body: &[Stmt]) -> Vec<&Class> {
        body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect()
    }

    fn functions(body: &[Stmt]) -> Vec<&Function> {
        body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    fn has(f: &Function, decorator: &str) -> bool {
        f.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == decorator))
    }

    #[test]
    fn imports_exports_and_parts() {
        let m = read_ok(
            "import 'package:a/ship.dart';\nimport 'berth.dart' show Berth, Dock hide Pier;\nimport 'tide.dart' as tide;\nexport 'src/crew.dart';\nexport 'src/deck.dart' show Deck;\npart 'ship_part.dart';\nclass Ship {}\nclass _Hidden {}\nint count = 1;\n",
        );
        let imports: Vec<String> = m
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::From { dotted, up, names, all, .. } => Some(format!("{dotted} {up} {} {all}", names.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(","))),
                Stmt::Import { dotted, known_as, .. } => Some(format!("{dotted} as {}", known_as.clone().unwrap_or_default())),
                _ => None,
            })
            .collect();
        assert_eq!(
            imports,
            [
                "package:a/ship.dart 0  true".to_string(),
                "berth.dart 0 Berth,Dock false".into(),
                "tide.dart as tide".into(),
                format!("src/crew.dart {PASSES_ON}  true"),
                "src/deck.dart 0 Deck false".into(),
                format!("ship_part.dart {PASSES_ON}  true"),
            ]
        );
        let exports: Vec<&str> = m.exports.as_ref().unwrap().iter().map(String::as_str).collect();
        assert_eq!(exports, ["Deck", "Ship", "count"]);
        let part = read_ok("part of 'ship.dart';\nvoid _sail() {}\n");
        assert!(part.exports.is_none());
        assert!(matches!(&part.body[0], Stmt::From { up, .. } if *up == SHARES_SCOPE));
    }

    #[test]
    fn classes_constructors_and_members() {
        let m = read_ok(
            "class Ship extends Boat with Sails implements Bookable {\n  static const int most = 3;\n  final String name;\n  int _speed = 0;\n  Ship(super.hull, this.name);\n  Ship.small(String name) : this(1, name);\n  factory Ship.fromJson(Map<String, Object?> json) => Ship(1, json['name'] as String);\n  int get speed => _speed;\n  set speed(int v) { _speed = v; }\n  static Ship make() => Ship(1, 'a');\n  void sail();\n}\nmixin Sails on Boat {}\nclass Dinghy extends Boat {}\n",
        );
        let ship = classes(&m.body)[0];
        assert_eq!(ship.bases.len(), 3);
        let names: Vec<&str> = functions(&ship.body).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["constructor", "small", "fromJson", "speed", "speed", "make", "sail"]);
        let fs = functions(&ship.body);
        // `super.hull` is given to the parent's constructor, called by its class, and `this.name` sets the field.
        let text = format!("{:?}", fs[0].body);
        assert!(text.contains("Call(Expr { line: 5, kind: Name(\"Boat\") }, [Arg { name: None, spread: false, value: Expr { line: 5, kind: Name(\"hull\") } }])") && text.contains("Attr(Expr { line: 5, kind: Name(\"this\") }, \"name\")"), "{text}");
        // A named constructor gives back the object.
        assert!(matches!(fs[1].body.last(), Some(Stmt::Return(Some(Expr { kind: ExprKind::Name(n), .. }), _)) if n == "this"));
        assert!(has(fs[2], "classmethod") && has(fs[3], "property") && has(fs[5], "classmethod"));
        let sails = classes(&m.body)[1];
        assert_eq!(sails.bases.len(), 1);
        // A class with no constructor calls its parent's.
        let dinghy = classes(&m.body)[2];
        assert_eq!(functions(&dinghy.body)[0].name, "constructor");
    }

    #[test]
    fn enums_and_extensions() {
        let m = read_ok("enum Wind { calm(1), gale.strong(); const Wind(int f); const Wind.strong(); }\nextension Times on Route {\n  int get hours => miles ~/ 10;\n  static Route none() => Route();\n}\n");
        let wind = classes(&m.body)[0];
        assert!(matches!(&wind.body[1], Stmt::Assign { value: Some(Expr { kind: ExprKind::Call(callee, _), .. }), .. } if matches!(&callee.kind, ExprKind::Attr(_, n) if n == "strong")));
        let times = classes(&m.body)[1];
        let fs = functions(&times.body);
        assert!(has(fs[0], "extension") && has(fs[0], "property"));
        assert!(matches!(fs[0].params[0].hint.as_ref().map(|h| &h.kind), Some(ExprKind::Name(n)) if n == "Route"));
        assert!(has(fs[1], "classmethod") && !has(fs[1], "extension"));
    }

    #[test]
    fn statements_cascades_and_patterns() {
        let m = read_ok(
            "void f(Object x, List<Ship> ships) async {\n  final s = Ship()..speed = 2..sail();\n  for (final ship in ships) { ship.sail(); }\n  if (x is Ship) { x.sail(); }\n  switch (x) { case Ship(:final name): print(name); default: break; }\n  final t = await load();\n  try { go(); } on StateError catch (e) { print(e); } finally { stop(); }\n}\n",
        );
        let f = functions(&m.body)[0];
        // The cascade sets the variable, then works on it.
        assert!(matches!(&f.body[0], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "s")));
        assert!(matches!(&f.body[1], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Attr(_, n) if n == "speed")));
        assert!(matches!(&f.body[2], Stmt::Expr(Expr { kind: ExprKind::Call(..), .. })));
        assert!(matches!(f.body[3], Stmt::For { .. }));
        assert!(matches!(&f.body[4], Stmt::If { test: Expr { kind: ExprKind::Other(parts), .. }, .. } if matches!(parts[1].kind, ExprKind::Named(..))));
        let text = format!("{:?}", f.body[5]);
        assert!(text.contains("kind: Cast("), "{text}");
        assert!(matches!(&f.body[6], Stmt::Assign { value: Some(Expr { kind: ExprKind::Await(_), .. }), .. }));
        assert!(matches!(&f.body[7], Stmt::Try { catches, last, .. } if catches.len() == 1 && last.len() == 1));
    }

    #[test]
    fn types() {
        let m = read_ok("Future<Ship> a(dynamic d, kit.Berth b, Map<String, Ship> m, void Function(Ship) cb) async => d;\n");
        let f = functions(&m.body)[0];
        assert!(matches!(f.returns.as_ref().map(|r| &r.kind), Some(ExprKind::Name(n)) if n == "Ship"));
        assert!(f.params[0].hint.is_none());
        assert!(matches!(f.params[1].hint.as_ref().map(|h| &h.kind), Some(ExprKind::Attr(_, n)) if n == "Berth"));
        assert!(matches!(f.params[2].hint.as_ref().map(|h| &h.kind), Some(ExprKind::Index(_, keys)) if keys.len() == 2));
        assert!(matches!(f.params[3].hint.as_ref().map(|h| &h.kind), Some(ExprKind::Other(_))));
    }

    /// Prints the syntax tree of the file `DART_FILE`, with `DART_ALL=1` also the words that are
    /// not named: `cargo test print_tree -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("DART_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter::Language::new(tree_sitter_dart::LANGUAGE)).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if c.is_named() || std::env::var("DART_ALL").is_ok() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }

    /// Prints the facts of the file `DART_FILE`: `cargo test print_facts -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("DART_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source).unwrap().body);
    }

    /// Counts the kinds of syntax that the Dart files under `DART_DIR` hold at the top of a file,
    /// in the body of a type and as statements, to find what the reader skips:
    /// `cargo test survey -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn survey() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files(&p, out);
                } else if p.extension().is_some_and(|x| x == "dart") {
                    out.push(p);
                }
            }
        }
        let mut all = Vec::new();
        files(std::path::Path::new(&std::env::var("DART_DIR").unwrap()), &mut all);
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter::Language::new(tree_sitter_dart::LANGUAGE)).unwrap();
        let mut kinds: std::collections::BTreeMap<(&str, String), usize> = Default::default();
        let mut broken = 0;
        for path in &all {
            let Ok(source) = std::fs::read_to_string(path) else { continue };
            let tree = parser.parse(&source, None).unwrap();
            broken += tree.root_node().has_error() as usize;
            let mut todo = vec![tree.root_node()];
            while let Some(n) = todo.pop() {
                let place = match n.kind() {
                    "source_file" => Some("top"),
                    "class_body" | "enum_body" | "extension_body" => Some("type"),
                    "block" => Some("block"),
                    _ => None,
                };
                for c in children(n) {
                    if let Some(place) = place {
                        *kinds.entry((place, c.kind().to_string())).or_default() += 1;
                    }
                    todo.push(c);
                }
            }
        }
        println!("{} files, {broken} with errors", all.len());
        for ((place, kind), n) in kinds {
            println!("{place}\t{kind}\t{n}");
        }
    }
}
