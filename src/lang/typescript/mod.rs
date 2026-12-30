//! Reads TypeScript and JavaScript with tree-sitter, into the same facts as Python.
//!
//! The linker knows Python, so this reader writes TypeScript in its terms:
//! - a method gets `this` as its first parameter, as Python's `self`; a static method is marked
//!   `classmethod` and a getter `property`;
//! - `super.f()` is `super().f()`, and `new Ship()` is a call of the class;
//! - `import x from "m"` imports the name `default`, `import * as m from "m"` the whole module;
//! - `require("m")` is an import when it gives a name its value;
//! - `module.exports = x` sets the name `default` of the file, and `exports.a = x` the name `a`;
//! - a function made with `Ship.prototype.sail = function` is a method of the class `Ship`.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::BTreeSet;
use tree_sitter::{Node, Parser};
use super::{Modules, Spec, ends, large, one};

pub static SPEC: Spec = Spec {
    name: "TypeScript and JavaScript",
    claims: |name| ends(name, &[".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]) && !name.ends_with(".min.js"),
    skip: |path, file| crate::world::is_built(path) || large(file),
    read: |source, cx| one(read(source, cx.path)),
    builtin: |name| BUILTINS.contains(name),
    // `export * from` passes on every name, but never `default`.
    hides: |name, _| name == "default",
    modules: Modules::Script,
    loose_fields: true,
    setting_maps: &["process.env"],
    setting_objects: &["process.env", "import.meta.env"],
    ..Spec::DEFAULT
};

/// The names that JavaScript and its hosts give, as `Promise`
static BUILTINS: std::sync::LazyLock<std::collections::HashSet<&str>> =
    std::sync::LazyLock::new(|| include_str!("builtins.txt").lines().collect());


/// The name that a type argument of a call has, as `Ship` in `http.get<Ship>(url)`
pub const TYPE_ARG: &str = "<type>";

pub fn read(source: &str, path: &str) -> Result<Module> {
    let mut parser = Parser::new();
    let plain_ts = [".ts", ".mts", ".cts"].iter().any(|e| path.ends_with(e));
    let language =
        if plain_ts { tree_sitter_typescript::LANGUAGE_TYPESCRIPT } else { tree_sitter_typescript::LANGUAGE_TSX };
    parser.set_language(&language.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, exports: RefCell::default(), declared: RefCell::default() };
    let mut body = reader.block(root, true);
    prototypes(&mut body);
    // A file that exports nothing that this reader knows may use a way it does not know.
    let exports = Some(reader.exports.take()).filter(|e| !e.is_empty());
    let lines = source.lines().count() as Line;
    Ok(Module { doc: None, body, lines, has_errors: root.has_error(), exports, spaces: Vec::new(), shared: Vec::new(), package: None, ..Module::default() })
}

struct Reader<'s> {
    source: &'s str,
    /// The names that the file exports
    exports: RefCell<BTreeSet<String>>,
    /// Names declared with `let`, `const` or `var` in each function being read, the innermost last
    declared: RefCell<Vec<BTreeSet<String>>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "comment" | "html_comment")).collect()
}

fn fields<'t>(node: Node<'t>, name: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(name, &mut cursor).collect()
}

/// Whether a keyword such as `static`, `get` or `default` is written in the node itself
fn has_word(node: Node, word: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| !c.is_named() && c.kind() == word)
}

fn is_function(node: Node) -> bool {
    matches!(node.kind(), "arrow_function" | "function_expression" | "function" | "generator_function")
}

/// How a function sees `this`
#[derive(Clone, Copy, PartialEq)]
enum This {
    /// A plain function, or an arrow function, which sees the `this` around it
    None,
    /// A method of an object
    Object,
    /// A static method, where `this` is the class
    Class,
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line) -> Param {
    Param { name: "this".into(), line, hint: None, default: None, spread: false }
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

    /// The text inside quotes
    fn unquoted(&self, node: Node) -> String {
        let text = self.text(node);
        let inner = text.get(1..text.len().saturating_sub(1)).unwrap_or("");
        unescape(inner)
    }

    fn plain(&self, node: Node) -> Expr {
        Expr { line: self.line(node), kind: ExprKind::Plain }
    }

    // ---------- statements ----------

    /// The statements of a file, a block or a body. `top` is set at the top level of a file.
    fn block(&self, node: Node, top: bool) -> Vec<Stmt> {
        let mut out = Vec::new();
        if node.kind() == "statement_block" || node.kind() == "program" || node.kind() == "ERROR" {
            for child in children(node) {
                self.statement(child, top, &mut out);
            }
        } else {
            self.statement(node, top, &mut out);
        }
        out
    }

    fn field_block(&self, node: Node, name: &str, top: bool) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b, top)).unwrap_or_default()
    }

    fn statement(&self, node: Node, top: bool, out: &mut Vec<Stmt>) {
        match node.kind() {
            "import_statement" => self.import(node, out),
            "export_statement" => self.export(node, top, out),
            "expression_statement" => {
                for child in children(node) {
                    self.expression_statement(child, top, out);
                }
            }
            "lexical_declaration" | "variable_declaration" => {
                for d in children(node).into_iter().filter(|n| n.kind() == "variable_declarator") {
                    self.declarator(d, top, out);
                }
            }
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                out.push(Stmt::Function(self.function(node, name, This::None, Vec::new())));
            }
            "class_declaration" | "abstract_class_declaration" => {
                out.push(Stmt::Class(self.class(node, Vec::new())));
            }
            "interface_declaration" => out.push(Stmt::Class(self.interface(node))),
            "enum_declaration" => out.push(Stmt::Class(self.enumeration(node))),
            "type_alias_declaration" => {
                if let (Some(name), Some(value)) = (node.child_by_field_name("name"), node.child_by_field_name("value"))
                {
                    out.push(Stmt::Assign {
                        targets: vec![name_expr(&self.text(name), self.line(name))],
                        hint: None,
                        value: Some(self.hint(value)),
                    });
                }
            }
            "internal_module" | "module" => {
                // `declare module "x" {}` describes a package from outside.
                let Some(name) = node.child_by_field_name("name") else { return };
                if name.kind() == "string" {
                    return;
                }
                out.push(Stmt::Class(self.namespace(node, name)));
            }
            "ambient_declaration" => {
                for child in children(node) {
                    if child.kind() != "statement_block" {
                        self.statement(child, top, out);
                    }
                }
            }
            "if_statement" => {
                let other = node
                    .child_by_field_name("alternative")
                    .map(|e| children(e).into_iter().flat_map(|s| self.block(s, top)).collect())
                    .unwrap_or_default();
                out.push(Stmt::If {
                    test: self.condition(node),
                    body: self.field_block(node, "consequence", top),
                    other,
                });
            }
            "for_statement" => {
                if let Some(init) = node.child_by_field_name("initializer") {
                    self.statement(init, false, out);
                }
                let mut body = self.field_block(node, "body", false);
                if let Some(step) = node.child_by_field_name("increment") {
                    body.push(Stmt::Expr(self.expr(step)));
                }
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "for_in_statement" => {
                let target = node.child_by_field_name("left").map(|n| self.pattern(n)).unwrap_or(self.plain(node));
                // `for (const ship of ships)`
                if node.child_by_field_name("kind").is_some() {
                    self.declare(&target);
                }
                let right = node.child_by_field_name("right").map(|n| self.expr(n)).unwrap_or(self.plain(node));
                // `for (const key in object)` goes over names, which are text.
                let over = match has_word(node, "in") {
                    true => Expr { line: right.line, kind: ExprKind::Other(vec![right]) },
                    false => right,
                };
                out.push(Stmt::For { target, over, body: self.field_block(node, "body", false), other: Vec::new() });
            }
            "while_statement" | "do_statement" => out.push(Stmt::While {
                test: self.condition(node),
                body: self.field_block(node, "body", false),
                other: Vec::new(),
            }),
            "try_statement" => {
                let mut catches = Vec::new();
                if let Some(handler) = node.child_by_field_name("handler") {
                    let known_as = handler.child_by_field_name("parameter").filter(|p| p.kind() == "identifier");
                    catches.push(Catch {
                        error: None,
                        known_as: known_as.map(|n| self.text(n)),
                        body: self.field_block(handler, "body", top),
                    });
                }
                let last =
                    node.child_by_field_name("finalizer").map(|f| self.field_block(f, "body", top)).unwrap_or_default();
                out.push(Stmt::Try { body: self.field_block(node, "body", top), catches, other: Vec::new(), last });
            }
            "switch_statement" => {
                let subject = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let mut cases = Vec::new();
                for case in node.child_by_field_name("body").map(children).unwrap_or_default() {
                    let value = case.child_by_field_name("value");
                    let mut body = Vec::new();
                    for s in children(case).into_iter().filter(|s| Some(*s) != value) {
                        self.statement(s, false, &mut body);
                    }
                    cases.push((value.map(|v| self.expr(v)).into_iter().collect(), body));
                }
                out.push(Stmt::Match { subject, cases });
            }
            "return_statement" => {
                let value = children(node).first().map(|n| self.expr(*n));
                out.push(Stmt::Return(value, self.line(node)));
            }
            "throw_statement" => out.push(Stmt::Raise(children(node).into_iter().map(|n| self.expr(n)).collect())),
            "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            "labeled_statement" => {
                if let Some(body) = node.child_by_field_name("body") {
                    self.statement(body, top, out);
                }
            }
            "statement_block" | "ERROR" | "program" => {
                for child in children(node) {
                    self.statement(child, top, out);
                }
            }
            "empty_statement" | "debugger_statement" | "hash_bang_line" | "comment" | "import_alias" => {}
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    fn condition(&self, node: Node) -> Expr {
        node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node))
    }

    fn import(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let Some(source) = node.child_by_field_name("source").map(|s| self.unquoted(s)) else {
            // `import x = require("m")`
            for clause in children(node).into_iter().filter(|n| n.kind() == "import_require_clause") {
                let name = clause.child_by_field_name("name").or_else(|| clause.named_child(0));
                let from = clause.child_by_field_name("source").or_else(|| clause.named_child(1));
                if let (Some(name), Some(from)) = (name, from) {
                    out.push(Stmt::Import { dotted: self.unquoted(from), known_as: Some(self.text(name)), line });
                }
            }
            return;
        };
        let Some(clause) = children(node).into_iter().find(|n| n.kind() == "import_clause") else {
            // `import "./polyfills"`
            out.push(Stmt::Expr(Expr { line, kind: ExprKind::Require(source) }));
            return;
        };
        let mut names = Vec::new();
        for part in children(clause) {
            match part.kind() {
                "identifier" => {
                    names.push(Imported { name: "default".into(), known_as: self.text(part), line: self.line(part) })
                }
                "namespace_import" => {
                    if let Some(n) = children(part).into_iter().find(|n| n.kind() == "identifier") {
                        out.push(Stmt::Import { dotted: source.clone(), known_as: Some(self.text(n)), line });
                    }
                }
                "named_imports" => {
                    for spec in children(part).into_iter().filter(|n| n.kind() == "import_specifier") {
                        let Some(name) = spec.child_by_field_name("name") else { continue };
                        let alias = spec.child_by_field_name("alias");
                        names.push(Imported {
                            name: self.specifier(name),
                            known_as: alias.map(|a| self.specifier(a)).unwrap_or_else(|| self.specifier(name)),
                            line: self.line(name),
                        });
                    }
                }
                _ => {}
            }
        }
        if !names.is_empty() {
            out.push(Stmt::From { dotted: source, up: 0, names, all: false, line });
        }
    }

    /// A name in `import { a as "b" }`, which can be written as text
    fn specifier(&self, node: Node) -> String {
        if node.kind() == "string" { self.unquoted(node) } else { self.text(node) }
    }

    /// `let`, `const` and `var` make a name local to the function.
    fn declare(&self, target: &Expr) {
        if let Some(names) = self.declared.borrow_mut().last_mut() {
            names.extend(crate::names::target_names(target).into_iter().map(|(n, _)| n.to_string()));
        }
    }

    fn exported(&self, name: &str) {
        self.exports.borrow_mut().insert(name.to_string());
    }

    fn export(&self, node: Node, top: bool, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let is_default = has_word(node, "default");
        if is_default {
            self.exported("default");
        }
        let decorators: Vec<Expr> = fields(node, "decorator").into_iter().filter_map(|d| self.decorator(d)).collect();
        if let Some(decl) = node.child_by_field_name("declaration") {
            let before = out.len();
            match decl.kind() {
                "class_declaration" | "abstract_class_declaration" => {
                    out.push(Stmt::Class(self.class(decl, decorators)))
                }
                _ => self.statement(decl, top, out),
            }
            for stmt in &out[before..] {
                match stmt {
                    Stmt::Function(f) => self.exported(&f.name),
                    Stmt::Class(c) => self.exported(&c.name),
                    Stmt::Assign { targets, .. } => {
                        for (name, _) in targets.iter().flat_map(crate::names::target_names) {
                            self.exported(name);
                        }
                    }
                    Stmt::Import { known_as: Some(name), .. } => self.exported(name),
                    _ => {}
                }
            }
            if is_default {
                let name = out[before..].iter().find_map(|s| match s {
                    Stmt::Function(f) => Some(f.name.clone()),
                    Stmt::Class(c) => Some(c.name.clone()),
                    _ => None,
                });
                if let Some(name) = name {
                    out.push(own(&name, "default", line));
                }
            }
            return;
        }
        if let Some(value) = node.child_by_field_name("value") {
            self.set_export("default", value, out);
            return;
        }
        // `export = Router`, as CommonJS in TypeScript
        if has_word(node, "=")
            && let Some(value) = children(node).into_iter().find(|n| n.kind() != "decorator")
        {
            self.set_export("default", value, out);
            return;
        }
        let source = node.child_by_field_name("source").map(|s| self.unquoted(s));
        let mut names = Vec::new();
        let mut star = has_word(node, "*");
        for part in children(node) {
            match part.kind() {
                "export_clause" => {
                    for spec in children(part).into_iter().filter(|n| n.kind() == "export_specifier") {
                        let Some(name) = spec.child_by_field_name("name") else { continue };
                        let alias = spec.child_by_field_name("alias").map(|a| self.specifier(a));
                        names.push((
                            self.specifier(name),
                            alias.unwrap_or_else(|| self.specifier(name)),
                            self.line(name),
                        ));
                    }
                }
                "namespace_export" => {
                    star = false;
                    if let (Some(source), Some(n)) = (&source, children(part).first()) {
                        self.exported(&self.specifier(*n));
                        out.push(Stmt::Import { dotted: source.clone(), known_as: Some(self.specifier(*n)), line });
                    }
                }
                _ => {}
            }
        }
        for (_, known_as, _) in &names {
            self.exported(known_as);
        }
        match source {
            Some(source) => {
                if star {
                    out.push(Stmt::From { dotted: source.clone(), up: 0, names: Vec::new(), all: true, line });
                }
                if !names.is_empty() {
                    let names =
                        names.into_iter().map(|(name, known_as, line)| Imported { name, known_as, line }).collect();
                    out.push(Stmt::From { dotted: source, up: 0, names, all: false, line });
                }
            }
            None => {
                // `export { a as b }` gives `a` another name.
                for (name, known_as, line) in names.into_iter().filter(|(n, k, _)| n != k) {
                    out.push(own(&name, &known_as, line));
                }
            }
        }
    }

    fn expression_statement(&self, node: Node, top: bool, out: &mut Vec<Stmt>) {
        // `(function () { ... })()` around a whole file is the file itself.
        if top
            && node.kind() == "call_expression"
            && node.child_by_field_name("arguments").is_some_and(|a| children(a).is_empty())
            && let Some(f) = node.child_by_field_name("function")
            && let Some(f) = std::iter::successors(Some(f), |n| {
                (n.kind() == "parenthesized_expression").then(|| children(*n).into_iter().next()).flatten()
            })
            .last()
            && matches!(f.kind(), "function_expression" | "arrow_function")
            && let Some(body) = f.child_by_field_name("body").filter(|b| b.kind() == "statement_block")
        {
            out.extend(self.block(body, true));
            return;
        }
        match node.kind() {
            "parenthesized_expression" => {
                for child in children(node) {
                    self.expression_statement(child, top, out);
                }
            }
            "assignment_expression" => self.assignment(node, top, out),
            "augmented_assignment_expression" => {
                let left = node.child_by_field_name("left").map(|n| self.expr(n)).unwrap_or(self.plain(node));
                let right = node.child_by_field_name("right").map(|n| self.expr(n)).unwrap_or(self.plain(node));
                out.push(Stmt::Change(left, right));
            }
            "sequence_expression" => {
                for child in children(node) {
                    self.expression_statement(child, top, out);
                }
            }
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    fn assignment(&self, node: Node, top: bool, out: &mut Vec<Stmt>) {
        let mut targets = Vec::new();
        let mut value = Some(node);
        while let Some(n) = value.filter(|n| n.kind() == "assignment_expression") {
            targets.extend(n.child_by_field_name("left"));
            value = n.child_by_field_name("right");
        }
        let Some(value) = value else { return };
        if top {
            let mut plain = Vec::new();
            for target in targets {
                match self.text(target).as_str() {
                    "module.exports" => self.set_export("default", value, out),
                    "exports" => {}
                    t if t.starts_with("exports.") || t.starts_with("module.exports.") => {
                        let name = t.rsplit('.').next().unwrap_or(t).to_string();
                        self.set_export(&name, value, out);
                    }
                    _ => plain.push(self.pattern(target)),
                }
            }
            if !plain.is_empty() {
                out.push(Stmt::Assign { value: Some(self.set_on(&plain, self.expr(value))), targets: plain, hint: None });
            }
            return;
        }
        let targets: Vec<Expr> = targets.into_iter().map(|t| self.pattern(t)).collect();
        out.push(Stmt::Assign { value: Some(self.set_on(&targets, self.expr(value))), targets, hint: None });
    }

    /// A function set on an object, as in `app[verb] = function () { this.route() }`, sees the
    /// object as `this`.
    fn set_on(&self, targets: &[Expr], mut value: Expr) -> Expr {
        if let ([target], ExprKind::Func(f)) = (targets, &mut value.kind)
            && let ExprKind::Attr(object, _) | ExprKind::Index(object, _) = &target.kind
            && f.params.first().is_none_or(|p| p.name != "this")
        {
            let mut this = this_param(target.line);
            this.default = Some((**object).clone());
            f.params.insert(0, this);
        }
        value
    }

    /// `module.exports = value` or `exports.name = value`
    fn set_export(&self, name: &str, value: Node, out: &mut Vec<Stmt>) {
        let line = self.line(value);
        self.exported(name);
        match value.kind() {
            _ if is_function(value) => {
                out.push(Stmt::Function(self.function(value, name.into(), This::None, Vec::new())))
            }
            "class" => out.push(Stmt::Class(self.class_named(value, name.into(), Vec::new()))),
            "identifier" if self.text(value) != name => out.push(own(&self.text(value), name, line)),
            "identifier" => {}
            "object" if name == "default" => {
                for part in children(value) {
                    match part.kind() {
                        "shorthand_property_identifier" => self.exported(&self.text(part)),
                        "pair" => {
                            let (Some(key), Some(v)) =
                                (part.child_by_field_name("key"), part.child_by_field_name("value"))
                            else { continue };
                            let key = if key.kind() == "string" { self.unquoted(key) } else { self.text(key) };
                            self.set_export(&key, v, out);
                        }
                        "method_definition" => {
                            let name = part.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                            out.push(Stmt::Function(self.function(part, name, This::None, Vec::new())));
                        }
                        _ => {}
                    }
                }
            }
            _ => match self.required(value) {
                Some((source, None)) => out.push(Stmt::Import { dotted: source, known_as: Some(name.into()), line }),
                Some((source, Some(inner))) => out.push(Stmt::From {
                    dotted: source,
                    up: 0,
                    names: vec![Imported { name: inner, known_as: name.into(), line }],
                    all: false,
                    line,
                }),
                None => out.push(Stmt::Assign {
                    targets: vec![name_expr(name, line)],
                    hint: None,
                    value: Some(self.expr(value)),
                }),
            },
        }
    }

    /// `require("m")` gives `("m", None)`, `require("m").a` gives `("m", Some("a"))`.
    fn required(&self, node: Node) -> Option<(String, Option<String>)> {
        match node.kind() {
            "call_expression" => {
                let function = node.child_by_field_name("function")?;
                let args = node.child_by_field_name("arguments").map(children).unwrap_or_default();
                match (self.text(function).as_str(), &args[..]) {
                    ("require", [arg]) if arg.kind() == "string" => Some((self.unquoted(*arg), None)),
                    _ => None,
                }
            }
            "member_expression" => {
                let (source, None) = self.required(node.child_by_field_name("object")?)? else { return None };
                Some((source, Some(self.text(node.child_by_field_name("property")?))))
            }
            "parenthesized_expression" => self.required(children(node).into_iter().next()?),
            _ => None,
        }
    }

    fn declarator(&self, node: Node, top: bool, out: &mut Vec<Stmt>) {
        let Some(name) = node.child_by_field_name("name") else { return };
        self.declare(&self.pattern(name));
        let line = self.line(name);
        let hint = node.child_by_field_name("type").map(|t| self.hint(t));
        let Some(value) = node.child_by_field_name("value") else {
            out.push(Stmt::Assign { targets: vec![self.pattern(name)], hint, value: None });
            return;
        };
        // `var app = exports = module.exports = {}`
        let mut value = value;
        let mut more = Vec::new();
        while value.kind() == "assignment_expression"
            && let (Some(left), Some(right)) = (value.child_by_field_name("left"), value.child_by_field_name("right"))
        {
            more.push(left);
            value = right;
        }
        for left in more {
            match self.text(left).as_str() {
                "module.exports" if top => self.set_export("default", value, out),
                "exports" => {}
                t if top && (t.starts_with("exports.") || t.starts_with("module.exports.")) => {
                    self.set_export(t.rsplit('.').next().unwrap_or(t), value, out)
                }
                _ => out.push(Stmt::Assign { targets: vec![self.pattern(left)], hint: None, value: Some(self.expr(value)) }),
            }
        }
        let simple = name.kind() == "identifier";
        match value.kind() {
            _ if simple && is_function(value) => {
                let mut f = self.function(value, self.text(name), This::None, Vec::new());
                f.line = line;
                out.push(Stmt::Function(f));
            }
            "class" if simple => out.push(Stmt::Class(self.class_named(value, self.text(name), Vec::new()))),
            _ => match (self.required(value), name.kind()) {
                (Some((source, None)), "identifier") => {
                    out.push(Stmt::Import { dotted: source, known_as: Some(self.text(name)), line });
                }
                (Some((source, Some(inner))), "identifier") => out.push(Stmt::From {
                    dotted: source,
                    up: 0,
                    names: vec![Imported { name: inner, known_as: self.text(name), line }],
                    all: false,
                    line,
                }),
                (Some((source, None)), "object_pattern") => {
                    let names = self.destructured(name);
                    let names =
                        names.into_iter().map(|(name, known_as, line)| Imported { name, known_as, line }).collect();
                    out.push(Stmt::From { dotted: source, up: 0, names, all: false, line });
                }
                _ => {
                    let _ = top;
                    out.push(Stmt::Assign { targets: vec![self.pattern(name)], hint, value: Some(self.expr(value)) });
                }
            },
        }
    }

    /// `{ a, b: c }` as (name, name it gets, line)
    fn destructured(&self, node: Node) -> Vec<(String, String, Line)> {
        let mut out = Vec::new();
        for part in children(node) {
            match part.kind() {
                "shorthand_property_identifier_pattern" => {
                    out.push((self.text(part), self.text(part), self.line(part)))
                }
                "pair_pattern" => {
                    let (Some(key), Some(value)) = (part.child_by_field_name("key"), part.child_by_field_name("value"))
                    else { continue };
                    if value.kind() == "identifier" {
                        out.push((self.text(key), self.text(value), self.line(key)));
                    }
                }
                "object_assignment_pattern" => {
                    if let Some(left) = part.child_by_field_name("left") {
                        out.push((self.text(left), self.text(left), self.line(left)));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The target of an assignment, a loop or a declaration
    fn pattern(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => Name(self.text(node)),
            "object_pattern" => Dict(
                children(node)
                    .into_iter()
                    .filter_map(|part| match part.kind() {
                        "shorthand_property_identifier_pattern" => {
                            let key = Expr { line: self.line(part), kind: Text(self.text(part)) };
                            Some((Some(key), self.pattern(part)))
                        }
                        "pair_pattern" => {
                            let key = part.child_by_field_name("key")?;
                            let key = Expr { line: self.line(key), kind: Text(self.text(key)) };
                            Some((Some(key), self.pattern(part.child_by_field_name("value")?)))
                        }
                        "object_assignment_pattern" => {
                            let left = part.child_by_field_name("left")?;
                            let key = Expr { line: self.line(left), kind: Text(self.text(left)) };
                            Some((Some(key), self.pattern(left)))
                        }
                        _ => None,
                    })
                    .collect(),
            ),
            "array_pattern" => List(children(node).into_iter().map(|n| self.pattern(n)).collect()),
            "assignment_pattern" => {
                return node.child_by_field_name("left").map(|n| self.pattern(n)).unwrap_or(self.plain(node));
            }
            "rest_pattern" => {
                return children(node).first().map(|n| self.pattern(*n)).unwrap_or(self.plain(node));
            }
            "lexical_declaration" | "variable_declaration" => {
                let d = children(node).into_iter().find(|n| n.kind() == "variable_declarator");
                let target = d.and_then(|d| d.child_by_field_name("name")).map(|n| self.pattern(n));
                let target = target.unwrap_or(self.plain(node));
                self.declare(&target);
                return target;
            }
            _ => return self.expr(node),
        };
        Expr { line, kind }
    }

    // ---------- functions and classes ----------

    fn decorator(&self, node: Node) -> Option<Expr> {
        children(node).into_iter().next().map(|n| self.expr(n))
    }

    fn function(&self, node: Node, name: String, this: This, mut decorators: Vec<Expr>) -> Function {
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut params = Vec::new();
        let mut first = Vec::new();
        if this != This::None {
            params.push(this_param(at));
        }
        if this == This::Class {
            decorators.push(name_expr("classmethod", at));
        }
        if has_word(node, "get") {
            decorators.push(name_expr("property", at));
        }
        self.declared.borrow_mut().push(BTreeSet::new());
        if let Some(list) = node.child_by_field_name("parameters") {
            for p in children(list) {
                self.param(p, &mut params, &mut first);
            }
        } else if let Some(p) = node.child_by_field_name("parameter") {
            params.push(Param { name: self.text(p), line: self.line(p), hint: None, default: None, spread: false });
        }
        let mut body = first;
        match node.child_by_field_name("body") {
            Some(b) if b.kind() == "statement_block" => body.extend(self.block(b, false)),
            Some(b) => body.push(Stmt::Return(Some(self.expr(b)), self.line(b))),
            None => {}
        }
        // A name that the function sets without declaring it belongs to the code around it.
        let declared = self.declared.borrow_mut().pop().unwrap_or_default();
        let mut outer = BTreeSet::new();
        assigned(&body, &mut outer);
        outer.retain(|n| !declared.contains(n) && !params.iter().any(|p| &p.name == n));
        if !outer.is_empty() {
            body.insert(0, Stmt::Global(outer.into_iter().collect()));
        }
        Function {
            name,
            line: at,
            end: self.end(node),
            params,
            returns: node.child_by_field_name("return_type").map(|t| self.hint(t)),
            decorators,
            body,
            doc: None,
        }
    }

    /// One parameter. A parameter that is also a field, as in `constructor(private ships: Ships)`,
    /// sets `this.ships` first thing. Decorators on parameters are run there too.
    fn param(&self, node: Node, params: &mut Vec<Param>, first: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "required_parameter" | "optional_parameter" => {
                for d in fields(node, "decorator")
                    .into_iter()
                    .chain(children(node).into_iter().filter(|n| n.kind() == "decorator"))
                {
                    if let Some(e) = self.decorator(d) {
                        first.push(Stmt::Expr(e));
                    }
                }
                let pattern = node.child_by_field_name("pattern").or_else(|| node.child_by_field_name("name"));
                let Some(pattern) = pattern else { return };
                let hint = node.child_by_field_name("type").map(|t| self.hint(t));
                let default = node.child_by_field_name("value").map(|v| self.expr(v));
                let is_field = children(node)
                    .iter()
                    .any(|n| n.kind() == "accessibility_modifier" || n.kind() == "override_modifier")
                    || has_word(node, "readonly");
                let (name, spread) = match pattern.kind() {
                    "identifier" | "this" => (self.text(pattern), false),
                    "rest_pattern" => (children(pattern).first().map(|n| self.text(*n)).unwrap_or_default(), true),
                    _ => {
                        // `{ a, b }: Options` is one parameter whose parts get names.
                        let name = format!("{{{line}}}");
                        let value = Expr { line, kind: ExprKind::Name(name.clone()) };
                        self.declare(&self.pattern(pattern));
                        first.push(Stmt::Assign {
                            targets: vec![self.pattern(pattern)],
                            hint: None,
                            value: Some(value),
                        });
                        (name, false)
                    }
                };
                if is_field {
                    let target = Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), name.clone()) };
                    first.push(Stmt::Assign {
                        targets: vec![target],
                        hint: hint.clone(),
                        value: Some(name_expr(&name, line)),
                    });
                }
                params.push(Param { name, line, hint, default, spread });
            }
            "identifier" => {
                params.push(Param { name: self.text(node), line, hint: None, default: None, spread: false })
            }
            "assignment_pattern" => {
                let name = node.child_by_field_name("left").map(|n| self.text(n)).unwrap_or_default();
                let default = node.child_by_field_name("right").map(|v| self.expr(v));
                params.push(Param { name, line, hint: None, default, spread: false });
            }
            "rest_pattern" => {
                let name = children(node).first().map(|n| self.text(*n)).unwrap_or_default();
                params.push(Param { name, line, hint: None, default: None, spread: true });
            }
            _ => {}
        }
    }

    fn class(&self, node: Node, mut decorators: Vec<Expr>) -> Class {
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_else(|| "default".into());
        decorators.extend(fields(node, "decorator").into_iter().filter_map(|d| self.decorator(d)));
        self.class_named(node, name, decorators)
    }

    fn class_named(&self, node: Node, name: String, decorators: Vec<Expr>) -> Class {
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut bases = Vec::new();
        for heritage in children(node).into_iter().filter(|n| n.kind() == "class_heritage") {
            for clause in children(heritage) {
                match clause.kind() {
                    "extends_clause" => {
                        for value in fields(clause, "value") {
                            bases.push(Arg { name: None, spread: false, value: self.expr(value) });
                        }
                    }
                    "implements_clause" => {
                        for t in children(clause) {
                            bases.push(Arg { name: None, spread: false, value: self.hint(t) });
                        }
                    }
                    // JavaScript: `class A extends B`
                    _ => bases.push(Arg { name: None, spread: false, value: self.expr(clause) }),
                }
            }
        }
        let mut body = Vec::new();
        if let Some(members) = node.child_by_field_name("body") {
            let mut waiting: Vec<Expr> = Vec::new();
            for m in children(members) {
                self.member(m, &mut waiting, &mut body);
            }
        }
        Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None }
    }

    fn member(&self, m: Node, waiting: &mut Vec<Expr>, body: &mut Vec<Stmt>) {
        let is_static = has_word(m, "static");
        let mut decorators: Vec<Expr> = std::mem::take(waiting);
        decorators.extend(fields(m, "decorator").into_iter().filter_map(|d| self.decorator(d)));
        decorators
            .extend(children(m).into_iter().filter(|n| n.kind() == "decorator").filter_map(|d| self.decorator(d)));
        match m.kind() {
            "decorator" => waiting.extend(self.decorator(m)),
            "method_definition" | "method_signature" | "abstract_method_signature" => {
                let Some(name) = m.child_by_field_name("name") else { return };
                if has_word(m, "set") {
                    return;
                }
                let this = if is_static { This::Class } else { This::Object };
                body.push(Stmt::Function(self.function(m, self.member_name(name), this, decorators)));
            }
            "public_field_definition" | "field_definition" | "property_signature" => {
                let Some(name) = m.child_by_field_name("name").or_else(|| m.child_by_field_name("property")) else { return };
                let value = m.child_by_field_name("value");
                if let Some(v) = value.filter(|v| is_function(*v)) {
                    let this = if is_static { This::Class } else { This::Object };
                    // An arrow function in a field sees the object as `this`.
                    let mut f = self.function(v, self.member_name(name), this, decorators);
                    f.line = self.line(name);
                    body.push(Stmt::Function(f));
                    return;
                }
                for d in decorators {
                    body.push(Stmt::Expr(d));
                }
                body.push(Stmt::Assign {
                    targets: vec![name_expr(&self.member_name(name), self.line(name))],
                    hint: m.child_by_field_name("type").map(|t| self.hint(t)),
                    value: value.map(|v| self.expr(v)),
                });
            }
            "class_static_block" => {
                if let Some(b) = m.child_by_field_name("body") {
                    body.extend(self.block(b, false));
                }
            }
            _ => {}
        }
    }

    fn member_name(&self, node: Node) -> String {
        match node.kind() {
            "string" => self.unquoted(node),
            "computed_property_name" => self.text(node),
            _ => self.text(node),
        }
    }

    fn interface(&self, node: Node) -> Class {
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut bases = Vec::new();
        for clause in children(node).into_iter().filter(|n| n.kind() == "extends_type_clause") {
            for t in children(clause) {
                bases.push(Arg { name: None, spread: false, value: self.hint(t) });
            }
        }
        let mut body = Vec::new();
        if let Some(members) = node.child_by_field_name("body") {
            let mut waiting = Vec::new();
            for m in children(members) {
                self.member(m, &mut waiting, &mut body);
            }
        }
        Class { name, line: at, end: self.end(node), bases, decorators: Vec::new(), body, doc: None }
    }

    fn enumeration(&self, node: Node) -> Class {
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut body = Vec::new();
        for m in node.child_by_field_name("body").map(children).unwrap_or_default() {
            let (key, value) = match m.kind() {
                "enum_assignment" => (m.child_by_field_name("name"), m.child_by_field_name("value")),
                "property_identifier" | "string" => (Some(m), None),
                _ => continue,
            };
            let Some(key) = key else { continue };
            body.push(Stmt::Assign {
                targets: vec![name_expr(&self.member_name(key), self.line(key))],
                hint: None,
                value: Some(value.map(|v| self.expr(v)).unwrap_or(self.plain(m))),
            });
        }
        Class { name, line: at, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body, doc: None }
    }

    /// `namespace N { export function f() }`: a class whose functions need no object
    fn namespace(&self, node: Node, name: Node) -> Class {
        let mut body = node.child_by_field_name("body").map(|b| self.block(b, false)).unwrap_or_default();
        for stmt in &mut body {
            if let Stmt::Function(f) = stmt {
                f.decorators.push(name_expr("staticmethod", f.line));
            }
        }
        Class {
            name: self.text(name),
            line: self.line(name),
            end: self.end(node),
            bases: Vec::new(),
            decorators: Vec::new(),
            body,
            doc: None,
        }
    }

    // ---------- expressions ----------

    fn args(&self, node: Option<Node>) -> Vec<Arg> {
        let Some(node) = node else { return Vec::new() };
        if node.kind() == "template_string" {
            return vec![Arg { name: None, spread: false, value: self.expr(node) }];
        }
        children(node)
            .into_iter()
            .map(|n| match n.kind() {
                "spread_element" => Arg {
                    name: None,
                    spread: true,
                    value: children(n).first().map(|v| self.expr(*v)).unwrap_or(self.plain(n)),
                },
                _ => Arg { name: None, spread: false, value: self.expr(n) },
            })
            .collect()
    }

    fn exprs(&self, node: Node) -> Vec<Expr> {
        children(node).into_iter().map(|n| self.expr(n)).collect()
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let mut line = self.line(node);
        let field = |name: &str| node.child_by_field_name(name).map(|n| self.expr(n)).unwrap_or(self.plain(node));
        let kind = match node.kind() {
            "identifier" | "shorthand_property_identifier" | "property_identifier" | "type_identifier" => {
                Name(self.text(node))
            }
            "this" => Name("this".into()),
            "super" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "null" | "undefined" => Nothing,
            "number" => self.text(node).parse().map(Int).unwrap_or(Plain),
            "true" | "false" | "regex" => Plain,
            "string" => Text(self.unquoted(node)),
            "template_string" => self.template(node),
            "member_expression" => match node.child_by_field_name("property") {
                Some(p) => {
                    line = self.line(p);
                    Attr(Box::new(field("object")), self.text(p))
                }
                None => Other(self.exprs(node)),
            },
            "subscript_expression" => Index(
                Box::new(field("object")),
                node.child_by_field_name("index").map(|i| self.expr(i)).into_iter().collect(),
            ),
            "call_expression" => {
                let Some(function) = node.child_by_field_name("function") else { return Expr { line, kind: Other(self.exprs(node)) } };
                if let Some((source, inner)) = self.required(node) {
                    let module = Expr { line, kind: Require(source) };
                    return match inner {
                        Some(name) => Expr { line, kind: Attr(Box::new(module), name) },
                        None => module,
                    };
                }
                let mut args = self.args(node.child_by_field_name("arguments"));
                // `http.get<Ship>(url)`: the type comes last, by a name that no parameter has.
                let types = node.child_by_field_name("type_arguments").map(children).unwrap_or_default();
                args.extend(types.into_iter().map(|t| Arg { name: Some(TYPE_ARG.into()), spread: false, value: self.hint(t) }));
                match function.kind() {
                    "import" => match args.first().map(|a| &a.value.kind) {
                        Some(Text(source)) => Require(source.clone()),
                        _ => Other(args.into_iter().map(|a| a.value).collect()),
                    },
                    "super" => {
                        let parent = Expr { line, kind: Call(Box::new(name_expr("super", line)), Vec::new()) };
                        Call(Box::new(Expr { line, kind: Attr(Box::new(parent), "constructor".into()) }), args)
                    }
                    _ => {
                        let function = self.expr(function);
                        line = function.line;
                        Call(Box::new(function), args)
                    }
                }
            }
            "new_expression" => {
                let constructor = field("constructor");
                line = constructor.line;
                Call(Box::new(constructor), self.args(node.child_by_field_name("arguments")))
            }
            "await_expression" => match children(node).first() {
                Some(n) => Await(Box::new(self.expr(*n))),
                None => Plain,
            },
            _ if is_function(node) => Func(Box::new(self.function(node, String::new(), This::None, Vec::new()))),
            "class" => Other(self.exprs(node)),
            "object" => Dict(
                children(node)
                    .into_iter()
                    .map(|part| match part.kind() {
                        "pair" => {
                            let key = part.child_by_field_name("key").map(|k| match k.kind() {
                                "property_identifier" => Expr { line: self.line(k), kind: Text(self.text(k)) },
                                "computed_property_name" => {
                                    children(k).first().map(|c| self.expr(*c)).unwrap_or(self.plain(k))
                                }
                                _ => self.expr(k),
                            });
                            let value =
                                part.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(part));
                            (key, value)
                        }
                        "shorthand_property_identifier" => {
                            (Some(Expr { line: self.line(part), kind: Text(self.text(part)) }), self.expr(part))
                        }
                        "method_definition" => {
                            let name =
                                part.child_by_field_name("name").map(|n| self.member_name(n)).unwrap_or_default();
                            let key = Expr { line: self.line(part), kind: Text(name.clone()) };
                            (
                                Some(key),
                                Expr {
                                    line: self.line(part),
                                    kind: Func(Box::new(self.function(part, name, This::None, Vec::new()))),
                                },
                            )
                        }
                        "spread_element" => {
                            (None, children(part).first().map(|v| self.expr(*v)).unwrap_or(self.plain(part)))
                        }
                        _ => (None, self.expr(part)),
                    })
                    .collect(),
            ),
            "array" => List(self.exprs(node)),
            "spread_element"
            | "non_null_expression"
            | "jsx_expression"
            | "parenthesized_expression"
            | "satisfies_expression"
            | "instantiation_expression" => match children(node).first() {
                Some(n) => return self.expr(*n),
                None => Plain,
            },
            "binary_expression" => {
                let op = node.child_by_field_name("operator").map(|n| self.text(n)).unwrap_or_default();
                let left = Box::new(field("left"));
                let right = Box::new(field("right"));
                match op.as_str() {
                    "instanceof" => Call(
                        Box::new(name_expr("isinstance", line)),
                        vec![
                            Arg { name: None, spread: false, value: *left },
                            Arg { name: None, spread: false, value: *right },
                        ],
                    ),
                    "||" | "??" => Binary("or".into(), left, right),
                    "&&" => Binary("and".into(), left, right),
                    _ => Binary(op, left, right),
                }
            }
            "ternary_expression" => Choice {
                test: Box::new(field("condition")),
                yes: Box::new(field("consequence")),
                no: Box::new(field("alternative")),
            },
            "as_expression" | "type_assertion" => {
                // `value as Type` and `<Type>value`
                let parts = children(node);
                let (value, hint) = match node.kind() {
                    "as_expression" => (parts.first(), parts.get(1)),
                    _ => (parts.get(1), parts.first()),
                };
                match (value, hint) {
                    (Some(v), Some(h)) => Cast(Box::new(self.expr(*v)), Box::new(self.hint(*h))),
                    (Some(v), None) => return self.expr(*v),
                    _ => Plain,
                }
            }
            "yield_expression" => Yield(children(node).first().map(|n| Box::new(self.expr(*n)))),
            "jsx_element" => {
                let mut all = Vec::new();
                for part in children(node) {
                    all.push(self.expr(part));
                }
                Other(all)
            }
            "jsx_opening_element" | "jsx_self_closing_element" => {
                let Some(tag) = node.child_by_field_name("name") else { return Expr { line, kind: Other(self.exprs(node)) } };
                let args: Vec<Arg> = fields(node, "attribute")
                    .into_iter()
                    .chain(children(node).into_iter().filter(|n| n.kind() == "jsx_attribute"))
                    .filter_map(|a| {
                        let value = children(a).into_iter().nth(1)?;
                        Some(Arg {
                            name: children(a).first().map(|n| self.text(*n)),
                            spread: false,
                            value: self.expr(value),
                        })
                    })
                    .collect();
                // `<div>` is no call of ours, `<Ship>` is.
                if self.text(tag).starts_with(|c: char| c.is_lowercase()) && !self.text(tag).contains('.') {
                    Other(args.into_iter().map(|a| a.value).collect())
                } else {
                    Call(Box::new(self.expr(tag)), args)
                }
            }
            "nested_identifier" | "member_expression_in_jsx" => {
                let text = self.text(node);
                let mut parts = text.split('.');
                let first = name_expr(parts.next().unwrap_or(""), line);
                return parts.fold(first, |base, name| Expr { line, kind: Attr(Box::new(base), name.to_string()) });
            }
            // `import.meta`, whose `env` has the settings that Vite gives the code
            "meta_property" => Name(self.text(node).to_string()),
            _ => Other(self.exprs(node)),
        };
        Expr { line, kind }
    }

    fn template(&self, node: Node) -> ExprKind {
        let mut parts = Vec::new();
        let start = node.start_byte() + 1;
        // The last quote is missing in a broken file.
        let end = node.end_byte() - usize::from(self.source[..node.end_byte()].ends_with('`'));
        let mut at = start;
        for sub in children(node).into_iter().filter(|n| n.kind() == "template_substitution") {
            if sub.start_byte() > at {
                parts.push(Part::Text(unescape(&self.source[at..sub.start_byte()])));
            }
            if let Some(value) = children(sub).first() {
                parts.push(Part::Value(self.expr(*value)));
            }
            at = sub.end_byte();
        }
        if end > at {
            parts.push(Part::Text(unescape(&self.source[at..end])));
        }
        match &mut parts[..] {
            [] => ExprKind::Text(String::new()),
            [Part::Text(t)] => ExprKind::Text(std::mem::take(t)),
            _ => ExprKind::Format(parts),
        }
    }

    // ---------- types ----------

    /// Reads a type in the shape of a Python type hint.
    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type_annotation"
            | "parenthesized_type"
            | "readonly_type"
            | "optional_type"
            | "rest_type"
            | "asserts_annotation"
            | "opting_type_annotation"
            | "omitting_type_annotation"
            | "adding_type_annotation" => {
                return children(node).first().map(|n| self.hint(*n)).unwrap_or(self.plain(node));
            }
            "type_identifier" | "identifier" => Name(self.text(node)),
            "nested_type_identifier" | "member_expression" => {
                let text = self.text(node);
                let mut parts = text.split('.');
                let first = name_expr(parts.next().unwrap_or(""), line);
                return parts
                    .fold(first, |base, name| Expr { line, kind: Attr(Box::new(base), name.trim().to_string()) });
            }
            "generic_type" => {
                let base = node.child_by_field_name("name").map(|n| self.hint(n)).unwrap_or(self.plain(node));
                let keys = node.child_by_field_name("type_arguments").map(children).unwrap_or_default();
                Index(Box::new(base), keys.into_iter().map(|k| self.hint(k)).collect())
            }
            "array_type" => {
                let inner = children(node).first().map(|n| self.hint(*n)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("Array", line)), vec![inner])
            }
            "union_type" | "intersection_type" => {
                let mut sides = children(node).into_iter().map(|n| self.hint(n));
                let first = sides.next().unwrap_or(self.plain(node));
                return sides.fold(first, |left, right| Expr {
                    line,
                    kind: Binary("|".into(), Box::new(left), Box::new(right)),
                });
            }
            "type_query" => match children(node).first() {
                // `typeof Ship` is the class itself.
                Some(n) => Index(Box::new(name_expr("type", line)), vec![self.hint(*n)]),
                None => Plain,
            },
            _ => Plain,
        };
        Expr { line, kind }
    }
}

/// Every plain name that the statements set, outside the functions and classes inside them
fn assigned(body: &[Stmt], out: &mut BTreeSet<String>) {
    let mut add = |target: &Expr| out.extend(crate::names::target_names(target).into_iter().map(|(n, _)| n.to_string()));
    let mut inner: Vec<&[Stmt]> = Vec::new();
    for stmt in body {
        match stmt {
            Stmt::Assign { targets, .. } => targets.iter().for_each(&mut add),
            Stmt::Change(target, _) => add(target),
            Stmt::For { target, body, other, .. } => {
                add(target);
                inner.extend([&body[..], &other[..]]);
            }
            Stmt::If { body, other, .. } | Stmt::While { body, other, .. } => inner.extend([&body[..], &other[..]]),
            Stmt::Try { body, catches, other, last } => {
                inner.extend([&body[..], &other[..], &last[..]]);
                inner.extend(catches.iter().map(|c| &c.body[..]));
            }
            Stmt::Match { cases, .. } => inner.extend(cases.iter().map(|(_, b)| &b[..])),
            Stmt::With { body, .. } => inner.push(body),
            _ => {}
        }
    }
    for block in inner {
        assigned(block, out);
    }
}

/// `name` in this file gets another name, as with `export { a as b }`
fn own(name: &str, known_as: &str, line: Line) -> Stmt {
    Stmt::From {
        dotted: String::new(),
        up: 0,
        names: vec![Imported { name: name.into(), known_as: known_as.into(), line }],
        all: false,
        line,
    }
}

/// `Ship.prototype.sail = function () {}` makes `sail` a method of `Ship`, and `Ship.make =
/// function` a static one. A function that gets methods this way becomes a class. So does an
/// object written in the code, as in `const app = {}` or `const app = { route() {} }`: its
/// functions become functions of a class that is never made into objects.
fn prototypes(body: &mut Vec<Stmt>) {
    let owner_of = |stmt: &Stmt| match stmt {
        Stmt::Class(c) => Some(c.name.clone()),
        Stmt::Function(f) => Some(f.name.clone()),
        Stmt::Assign { targets, hint: None, value: Some(Expr { kind: ExprKind::Dict(_), .. }) } => match &targets[..] {
            [Expr { kind: ExprKind::Name(n), .. }] => Some(n.clone()),
            _ => None,
        },
        _ => None,
    };
    let owners: BTreeSet<String> = body.iter().filter_map(owner_of).collect();
    // (owner, method, static)
    let mut methods: Vec<(String, Function, bool)> = Vec::new();
    body.retain_mut(|stmt| {
        let Stmt::Assign { targets, value: Some(value), .. } = stmt else { return true };
        let ExprKind::Func(f) = &mut value.kind else { return true };
        let mut found = Vec::new();
        for target in targets.iter() {
            let ExprKind::Attr(base, name) = &target.kind else { return true };
            let (owner, is_static) = match &base.kind {
                ExprKind::Attr(owner, proto) if proto == "prototype" => match &owner.kind {
                    ExprKind::Name(owner) => (owner, false),
                    _ => return true,
                },
                ExprKind::Name(owner) => (owner, true),
                _ => return true,
            };
            if !owners.contains(owner) {
                return true;
            }
            found.push((owner.clone(), name.clone(), is_static, target.line));
        }
        if f.params.first().is_some_and(|p| p.name == "this") {
            f.params.remove(0);
        }
        for (owner, name, is_static, line) in found {
            let mut method = (**f).clone();
            method.name = name;
            method.line = line;
            methods.push((owner, method, is_static));
        }
        false
    });
    for stmt in body.iter_mut() {
        let Some(owner) = owner_of(stmt) else { continue };
        let mine: Vec<(Function, bool)> =
            methods.iter().filter(|(o, _, _)| *o == owner).map(|(_, f, s)| (f.clone(), *s)).collect();
        let class = match stmt {
            Stmt::Function(made) if !mine.is_empty() => {
                // The function becomes the constructor of a class of the same name.
                let mut constructor = made.clone();
                constructor.name = "constructor".into();
                constructor.params.insert(0, this_param(made.line));
                Class {
                    name: made.name.clone(),
                    line: made.line,
                    end: made.end,
                    bases: Vec::new(),
                    decorators: Vec::new(),
                    body: vec![Stmt::Function(constructor)],
                    doc: None,
                }
            }
            Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Dict(pairs), line, .. }), .. } => {
                let has_functions = pairs.iter().any(|(_, v)| matches!(v.kind, ExprKind::Func(_)));
                if mine.is_empty() && !has_functions {
                    continue;
                }
                let mut members = Vec::new();
                for (key, value) in std::mem::take(pairs) {
                    match (key, value) {
                        (Some(Expr { kind: ExprKind::Text(name), line }), Expr { kind: ExprKind::Func(mut f), .. }) => {
                            f.name = name;
                            f.line = line;
                            f.params.insert(0, this_param(line));
                            f.decorators.push(name_expr("classmethod", line));
                            members.push(Stmt::Function(*f));
                        }
                        (Some(Expr { kind: ExprKind::Text(name), line }), value) => members.push(Stmt::Assign {
                            targets: vec![name_expr(&name, line)],
                            hint: None,
                            value: Some(value),
                        }),
                        (_, value) => members.push(Stmt::Expr(value)),
                    }
                }
                let end = members.iter().map(|m| match m {
                    Stmt::Function(f) => f.end,
                    _ => 0,
                });
                Class {
                    name: owner.clone(),
                    line: targets[0].line,
                    end: end.max().unwrap_or(*line).max(*line),
                    bases: Vec::new(),
                    decorators: Vec::new(),
                    body: members,
                    doc: None,
                }
            }
            Stmt::Class(c) => std::mem::replace(
                c,
                Class { name: String::new(), line: 0, end: 0, bases: Vec::new(), decorators: Vec::new(), body: Vec::new(), doc: None },
            ),
            _ => continue,
        };
        let mut class = class;
        for (mut f, is_static) in mine {
            f.params.insert(0, this_param(f.line));
            if is_static {
                f.decorators.push(name_expr("classmethod", f.line));
            }
            class.end = class.end.max(f.end);
            class.body.push(Stmt::Function(f));
        }
        *stmt = Stmt::Class(class);
    }
}


/// The text of a string as it is: an escaped quote or backslash is itself, and `\n`, `\r` and `\t`
/// are a space, so that the lines of the text stay those of the code
fn unescape(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some(q @ ('`' | '\'' | '"' | '\\' | '$'))) => {
                out.push(q);
                chars.next();
            }
            ('\\', Some('n' | 'r' | 't')) => {
                out.push(' ');
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(source: &str) -> Vec<Stmt> {
        let module = read(source, "a.ts").unwrap();
        assert!(!module.has_errors, "{source}");
        module.body
    }

    fn one(source: &str) -> Stmt {
        all(source).into_iter().next().unwrap()
    }

    #[test]
    fn imports() {
        let Stmt::From { dotted, names, .. } = one("import Ship, { sail as go, type Port } from './ships';") else {
            panic!()
        };
        assert_eq!(dotted, "./ships");
        let got: Vec<(&str, &str)> = names.iter().map(|n| (n.name.as_str(), n.known_as.as_str())).collect();
        assert_eq!(got, [("default", "Ship"), ("sail", "go"), ("Port", "Port")]);
        assert!(
            matches!(one("import * as ships from 'ships'"), Stmt::Import { known_as: Some(ref k), .. } if k == "ships")
        );
        assert!(matches!(one("export * from './a'"), Stmt::From { all: true, .. }));
        assert!(
            matches!(one("const x = require('./x')"), Stmt::Import { ref dotted, known_as: Some(ref k), .. } if dotted == "./x" && k == "x")
        );
        let Stmt::From { names, .. } = one("const { a, b: c } = require('./x')") else { panic!() };
        assert_eq!((names[1].name.as_str(), names[1].known_as.as_str()), ("b", "c"));
    }

    #[test]
    fn exports() {
        let body = all("export default class Ship {}\nmodule.exports.sail = function () {}\nexports.go = sail;\n");
        assert!(matches!(&body[0], Stmt::Class(c) if c.name == "Ship"));
        assert!(matches!(&body[1], Stmt::From { names, .. } if names[0].known_as == "default"));
        assert!(matches!(&body[2], Stmt::Function(f) if f.name == "sail"));
        assert!(matches!(&body[3], Stmt::From { names, .. } if names[0].name == "sail" && names[0].known_as == "go"));
        let body = all("declare const Router: R;\nexport = Router\n");
        assert!(matches!(&body[1], Stmt::From { names, .. } if names[0].name == "Router" && names[0].known_as == "default"));
    }

    #[test]
    fn classes() {
        let source = "@Injectable()\nexport class Ships extends Base implements Port {\n  constructor(private readonly repo: Repo) { super(); }\n  static make() {}\n  get size(): number { return 1 }\n  go = () => this.repo.save();\n}";
        let Stmt::Class(c) = one(source) else { panic!() };
        assert_eq!((c.name.as_str(), c.bases.len(), c.decorators.len(), c.line), ("Ships", 2, 1, 2));
        let methods: Vec<&Function> =
            c.body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect();
        let names: Vec<&str> = methods.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["constructor", "make", "size", "go"]);
        assert_eq!(methods[0].params[0].name, "this");
        assert!(
            matches!(&methods[0].body[0], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Attr(_, n) if n == "repo"))
        );
        assert!(methods[1].decorators.iter().any(|d| d.kind == ExprKind::Name("classmethod".into())));
        assert!(methods[2].decorators.iter().any(|d| d.kind == ExprKind::Name("property".into())));
    }

    #[test]
    fn a_name_set_in_a_callback_belongs_outside() {
        let source = "function f() { let app; each(({ a }) => { app = 1; let x = 2; x = 3; a = 4; for (const s of x) {} }) }";
        let Stmt::Function(f) = one(source) else { panic!() };
        let Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. }) = &f.body[1] else { panic!("{:?}", f.body) };
        let ExprKind::Func(inner) = &args[0].value.kind else { panic!() };
        assert!(matches!(&inner.body[0], Stmt::Global(names) if names == &["app".to_string()]));
    }

    #[test]
    fn objects_and_wrapped_files() {
        let body = all("(function () {\n  var app = exports = module.exports = {};\n  app.route = function route() {};\n  const util = { format() {}, size: 1 };\n})();\n");
        let names: Vec<&str> = body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c.name.as_str()) } else { None }).collect();
        assert_eq!(names, ["app", "util"], "{body:?}");
        let source = "function A() {}\nA.prototype.type = A.prototype.types = function () {};\n";
        let [Stmt::Class(c)] = &all(source)[..] else { panic!() };
        assert_eq!(c.body.len(), 3);
    }

    #[test]
    fn prototype_methods_make_a_class() {
        let body = all(
            "function Ship(name) { this.name = name }\nShip.prototype.sail = function sail() {}\nShip.make = function () {}\n",
        );
        let [Stmt::Class(c)] = &body[..] else { panic!("{body:?}") };
        let names: Vec<&str> = c
            .body
            .iter()
            .filter_map(|s| if let Stmt::Function(f) = s { Some(f.name.as_str()) } else { None })
            .collect();
        assert_eq!(names, ["constructor", "sail", "make"]);
    }

    #[test]
    fn calls_and_types() {
        let Stmt::Expr(e) = one("new Ship<A>(a).sail(`/${x}/y`)") else { panic!() };
        let ExprKind::Call(f, args) = &e.kind else { panic!() };
        assert!(matches!(&f.kind, ExprKind::Attr(base, n) if n == "sail" && matches!(base.kind, ExprKind::Call(..))));
        assert!(matches!(&args[0].value.kind, ExprKind::Format(parts) if parts.len() == 3));
        let Stmt::Function(f) = one("async function go(a: Ship[] | null, b?: Promise<Port>): Promise<void> {}") else {
            panic!()
        };
        assert!(matches!(&f.params[0].hint.as_ref().unwrap().kind, ExprKind::Binary(..)));
        assert!(matches!(&f.params[1].hint.as_ref().unwrap().kind, ExprKind::Index(..)));
        let Stmt::Assign { value, .. } = one("const x = y as Ship;") else { panic!() };
        assert!(matches!(value.unwrap().kind, ExprKind::Cast(..)));
    }
}
