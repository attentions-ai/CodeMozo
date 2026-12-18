//! Reads PHP with tree-sitter, into the same facts as Python.
//!
//! The linker finds PHP code the way it finds Java: by namespace, written with dots, as `A.B`.
//! - a file sees its own namespace first. `use A\B\C;` is `from A.B import C`, with another name
//!   after `as`, and `use A\{B, C}` imports both. Functions of a namespace are found the same way.
//! - PHP decides what a name means from the file alone, so the reader writes a qualified name such
//!   as `Sub\Thing` in full, from the root: in the namespace of the file, or of what its first
//!   part imports. A name in full starts with `\`, as `\Harbor.Sub.Thing`.
//! - a method gets `this` as its first parameter; a static method is marked `classmethod`;
//!   `__construct` is named `constructor`; `parent::x()` is `super().x()`, and `self::` and
//!   `static::` name the class itself;
//! - `$x` keeps its `$`, so a variable never hides a function or a constant, but `$this` is
//!   `this`. A property keeps it too, as `$this->$name`, so it never hides a method `name()`;
//! - the traits a class uses are parents of it, and a constructor
//!   parameter with `private` or `public` is also a property;
//! - types written in doc comments (`@var`, `@param`, `@return`) count where the code writes none
//!   or only `array`, `mixed` or `object`.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use tree_sitter::{Node, Parser};
use super::{Spec, one};

pub static SPEC: Spec = Spec {
    name: "PHP",
    claims: |name| name.ends_with(".php"),
    read: |source, _| one(read(source)),
    // A file's `use` statements count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    loose_fields: true,
    settings: &["getenv", "env"],
    setting_maps: &["$_ENV", "$_SERVER"],
    ..Spec::DEFAULT
};


pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_php::LANGUAGE_PHP.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, ..Reader::default() };
    let mut body = Vec::new();
    let mut spaces = Vec::new();
    let mut first = true;
    reader.top(root, &mut body, &mut spaces, &mut first);
    if first {
        body.insert(0, Stmt::From { dotted: String::new(), up: 0, names: Vec::new(), all: true, line: 1 });
    }
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        shared: Vec::new(),
        package: None,
        ..Module::default()
    })
}

#[derive(Default)]
struct Reader<'s> {
    source: &'s str,
    /// The namespace being read, with dots
    space: RefCell<String>,
    /// What `use` imports, by the name it has in the file: the full name, with dots
    aliases: RefCell<HashMap<String, String>>,
    /// The classes being read, inside out: `self::` and `static::` name the last
    classes: RefCell<Vec<String>>,
    /// Anonymous classes, written before the statement that makes them
    anonymous: RefCell<Vec<Stmt>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| n.kind() != "comment").collect()
}

/// The children, doc comments included
fn all_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line) -> Param {
    Param { name: "this".into(), line, hint: None, default: None, spread: false }
}

fn is_class(kind: &str) -> bool {
    matches!(kind, "class_declaration" | "interface_declaration" | "trait_declaration" | "enum_declaration")
}

/// Types that say less than a doc comment can
fn is_vague(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Plain) || matches!(&e.kind, ExprKind::Name(n) if matches!(n.as_str(), "array" | "iterable" | "mixed" | "object"))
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

    // ---------- the file ----------

    /// The statements of a file, or of a namespace written with braces
    fn top(&self, node: Node, body: &mut Vec<Stmt>, spaces: &mut Vec<(String, String, usize)>, first: &mut bool) {
        for child in all_children(node) {
            match child.kind() {
                "namespace_definition" => {
                    let space = child.child_by_field_name("name").map(|n| self.text(n).replace('\\', ".")).unwrap_or_default();
                    *self.space.borrow_mut() = space.clone();
                    self.aliases.borrow_mut().clear();
                    // The classes and functions of the file's own namespace come first.
                    body.push(Stmt::From { dotted: space, up: 0, names: Vec::new(), all: true, line: self.line(child) });
                    *first = false;
                    if let Some(inner) = child.child_by_field_name("body") {
                        self.top(inner, body, spaces, first);
                    }
                }
                "namespace_use_declaration" => body.extend(self.uses(child)),
                kind if is_class(kind) => {
                    if let Some(class) = self.class(child) {
                        spaces.push((class.name.clone(), self.space.borrow().clone(), 0));
                        body.extend(self.anonymous.take());
                        body.push(Stmt::Class(class));
                    }
                }
                "function_definition" => {
                    let f = self.function(child, None);
                    spaces.push((f.name.clone(), self.space.borrow().clone(), 0));
                    body.extend(self.anonymous.take());
                    body.push(Stmt::Function(f));
                }
                "php_tag" | "text_interpolation" | "text" | "declare_statement" | "comment" => {}
                _ => self.statement(child, body),
            }
        }
    }

    /// `use A\B\C;`, `use A\B\C as D;`, `use function A\b;` and `use A\{B, C as D};`
    fn uses(&self, node: Node) -> Vec<Stmt> {
        let line = self.line(node);
        let kind = |n: Node| children(n).into_iter().find(|c| c.kind() == "const" || self.text(*c) == "const").map(|_| ());
        if kind(node).is_some() || self.text(node).trim_start_matches("use").trim_start().starts_with("const ") {
            return Vec::new();
        }
        let group = node.child_by_field_name("body");
        let prefix = match group {
            Some(_) => children(node).into_iter().find(|n| n.kind() == "namespace_name").map(|n| self.text(n)).unwrap_or_default(),
            None => String::new(),
        };
        let clauses: Vec<Node> = match group {
            Some(g) => children(g).into_iter().filter(|n| n.kind() == "namespace_use_clause").collect(),
            None => children(node).into_iter().filter(|n| n.kind() == "namespace_use_clause").collect(),
        };
        let mut out = Vec::new();
        for clause in clauses {
            let parts = children(clause);
            let Some(name) = parts.iter().find(|n| matches!(n.kind(), "qualified_name" | "name")) else { continue };
            let full = match prefix.is_empty() {
                true => self.text(*name),
                false => format!("{prefix}\\{}", self.text(*name)),
            };
            let full = full.trim_start_matches('\\').replace('\\', ".");
            let (space, last) = full.rsplit_once('.').map_or((String::new(), full.clone()), |(s, l)| (s.to_string(), l.to_string()));
            let alias = clause.child_by_field_name("alias").map(|a| self.text(a)).unwrap_or_else(|| last.clone());
            self.aliases.borrow_mut().insert(alias.to_lowercase(), full.clone());
            let imported = Imported { name: last, known_as: alias, line: self.line(clause) };
            out.push(Stmt::From { dotted: space, up: 0, names: vec![imported], all: false, line });
        }
        out
    }

    /// A class name as the code writes it, in full from the root when it is qualified
    fn class_name(&self, node: Node) -> Expr {
        let line = self.line(node);
        let text = self.text(node);
        match text.to_lowercase().as_str() {
            "self" | "static" => return self.this_class(line),
            "parent" => return Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) },
            _ => {}
        }
        self.full_name(&text, line)
    }

    /// The class being read
    fn this_class(&self, line: Line) -> Expr {
        match self.classes.borrow().last() {
            Some(name) => name_expr(name, line),
            None => Expr { line, kind: ExprKind::Plain },
        }
    }

    /// `Thing`, or `Sub\Thing` and `\A\Thing` in full from the root, as `\A.Thing`
    fn full_name(&self, text: &str, line: Line) -> Expr {
        let text = text.trim();
        let parts: Vec<String> = if let Some(rest) = text.strip_prefix('\\') {
            rest.split('\\').map(str::to_string).collect()
        } else if text.contains('\\') {
            let (head, rest) = text.split_once('\\').unwrap_or((text, ""));
            let start = match head.to_lowercase().as_str() {
                "namespace" => self.space.borrow().clone(),
                lower => match self.aliases.borrow().get(lower) {
                    Some(full) => full.clone(),
                    None => {
                        let space = self.space.borrow();
                        if space.is_empty() { head.to_string() } else { format!("{space}.{head}") }
                    }
                },
            };
            start.split('.').map(str::to_string).chain(rest.split('\\').map(str::to_string)).collect()
        } else {
            return name_expr(text, line);
        };
        let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        match parts.is_empty() {
            true => Expr { line, kind: ExprKind::Plain },
            false => name_expr(&format!("\\{}", parts.join(".")), line),
        }
    }

    // ---------- classes ----------

    fn class(&self, node: Node) -> Option<Class> {
        let name_node = node.child_by_field_name("name")?;
        let name = self.text(name_node);
        self.classes.borrow_mut().push(name.clone());
        let class = self.class_inside(node, name, self.line(name_node));
        self.classes.borrow_mut().pop();
        Some(class)
    }

    fn class_inside(&self, node: Node, name: String, at: Line) -> Class {
        let mut bases = Vec::new();
        for part in children(node) {
            if matches!(part.kind(), "base_clause" | "class_interface_clause") {
                for t in children(part) {
                    bases.push(Arg { name: None, spread: false, value: self.class_name(t) });
                }
            }
        }
        let decorators = self.attributes(node);
        let mut body = Vec::new();
        // The methods of a trait are copied into the class: they come before those of its parent.
        let mut traits = Vec::new();
        if let Some(members) = node.child_by_field_name("body") {
            self.members(members, &name, &mut traits, &mut body);
        }
        traits.extend(bases);
        Class { name, line: at, end: self.end(node), bases: traits, decorators, body, doc: None }
    }

    fn members(&self, members: Node, class: &str, bases: &mut Vec<Arg>, body: &mut Vec<Stmt>) {
        for m in children(members) {
            let line = self.line(m);
            match m.kind() {
                // `use Blinks;`: the methods of a trait are the class's own
                "use_declaration" => {
                    for t in children(m).into_iter().filter(|n| matches!(n.kind(), "name" | "qualified_name")) {
                        bases.push(Arg { name: None, spread: false, value: self.class_name(t) });
                    }
                }
                "const_declaration" => {
                    for c in children(m).into_iter().filter(|n| n.kind() == "const_element") {
                        let parts = children(c);
                        let Some(n) = parts.iter().find(|p| p.kind() == "name") else { continue };
                        let value = parts.iter().rfind(|p| p.kind() != "name").map(|v| self.expr(*v));
                        body.push(Stmt::Assign { targets: vec![name_expr(&self.text(*n), self.line(*n))], hint: None, value });
                    }
                }
                "property_declaration" => {
                    let hint = m.child_by_field_name("type").map(|t| self.hint(t));
                    let hint = self.better_hint(hint, self.doc_var(m));
                    for p in children(m).into_iter().filter(|n| n.kind() == "property_element") {
                        let Some(n) = p.child_by_field_name("name") else { continue };
                        let value = p.child_by_field_name("default_value").map(|v| self.expr(v));
                        let target = name_expr(&self.text(n), self.line(n));
                        body.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value });
                    }
                }
                "enum_case" => {
                    let Some(n) = m.child_by_field_name("name") else { continue };
                    let mut parts = vec![];
                    if let Some(v) = m.child_by_field_name("value") {
                        parts.push(self.expr(v));
                    }
                    let value = Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(parts) }), Box::new(name_expr(class, line))) };
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: None, value: Some(value) });
                }
                "method_declaration" => {
                    let f = self.function(m, Some(body));
                    body.extend(self.anonymous.take());
                    body.push(Stmt::Function(f));
                }
                _ => {}
            }
        }
    }

    /// `#[Audited]`: uses of the classes, with their arguments
    fn attributes(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for list in children(node).into_iter().filter(|n| n.kind() == "attribute_list") {
            for group in children(list) {
                for a in children(group).into_iter().filter(|n| n.kind() == "attribute") {
                    let parts = children(a);
                    let Some(n) = parts.iter().find(|p| matches!(p.kind(), "name" | "qualified_name")) else { continue };
                    let mut values = vec![self.class_name(*n)];
                    for args in parts.iter().filter(|p| p.kind() == "arguments") {
                        values.extend(self.args(*args).into_iter().map(|a| a.value));
                    }
                    out.push(Expr { line: self.line(a), kind: ExprKind::Other(values) });
                }
            }
        }
        out
    }

    // ---------- functions ----------

    /// A function or a method. A method's promoted parameters are also properties of the class.
    fn function(&self, node: Node, mut class_body: Option<&mut Vec<Stmt>>) -> Function {
        let name_node = node.child_by_field_name("name");
        let at = name_node.map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut name = name_node.map(|n| self.text(n)).unwrap_or_default();
        let doc = self.doc(node);
        let mut decorators = self.attributes(node);
        let mut params = Vec::new();
        if class_body.is_some() {
            if name.eq_ignore_ascii_case("__construct") {
                name = "constructor".into();
            }
            params.push(this_param(at));
            if children(node).iter().any(|n| n.kind() == "static_modifier") {
                decorators.push(name_expr("classmethod", at));
            }
        }
        if let Some(list) = node.child_by_field_name("parameters") {
            for p in children(list) {
                let Some(param) = self.param(p, &doc) else { continue };
                if p.kind() == "property_promotion_parameter"
                    && let Some(body) = class_body.as_deref_mut()
                {
                    body.push(Stmt::Assign { targets: vec![name_expr(&param.name, param.line)], hint: param.hint.clone(), value: None });
                }
                params.push(param);
            }
        }
        let returns = node.child_by_field_name("return_type").map(|t| self.hint(t));
        let returns = self.better_hint(returns, doc.as_deref().and_then(|d| self.doc_type(d, "@return", None, at)));
        let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
        Function { name, line: at, end: self.end(node), params, returns, decorators, body, doc: None }
    }

    fn param(&self, node: Node, doc: &Option<String>) -> Option<Param> {
        if !matches!(node.kind(), "simple_parameter" | "variadic_parameter" | "property_promotion_parameter") {
            return None;
        }
        let name_node = node.child_by_field_name("name")?;
        let name = variable(&self.text(name_node));
        let line = self.line(name_node);
        let hint = node.child_by_field_name("type").map(|t| self.hint(t));
        let hint = self.better_hint(hint, doc.as_deref().and_then(|d| self.doc_type(d, "@param", Some(&name), line)));
        let default = node.child_by_field_name("default_value").map(|v| self.expr(v));
        let spread = node.kind() == "variadic_parameter";
        let hint = match (spread, hint) {
            (true, Some(h)) => Some(Expr { line: h.line, kind: ExprKind::Index(Box::new(name_expr("array", h.line)), vec![h]) }),
            (_, h) => h,
        };
        Some(Param { name, line, hint, default, spread })
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        if let Some(list) = node.child_by_field_name("parameters") {
            for p in children(list) {
                params.extend(self.param(p, &None));
            }
        }
        let returns = node.child_by_field_name("return_type").map(|t| self.hint(t));
        let body = match node.child_by_field_name("body") {
            Some(b) if b.kind() == "compound_statement" => self.block(b),
            Some(b) => vec![Stmt::Return(Some(self.expr(b)), self.line(b))],
            None => Vec::new(),
        };
        Function { name: String::new(), line: at, end: self.end(node), params, returns, decorators: Vec::new(), body, doc: None }
    }

    // ---------- doc comments ----------

    /// The doc comment just before a declaration
    fn doc(&self, node: Node) -> Option<String> {
        let before = node.prev_named_sibling().filter(|n| n.kind() == "comment")?;
        let text = self.text(before);
        text.starts_with("/**").then_some(text)
    }

    fn doc_var(&self, node: Node) -> Option<Expr> {
        let doc = self.doc(node)?;
        self.doc_type(&doc, "@var", None, self.line(node))
    }

    /// The type that a tag such as `@param Ship $ship` gives, for that name when there is one
    fn doc_type(&self, doc: &str, tag: &str, name: Option<&str>, line: Line) -> Option<Expr> {
        for at in doc.match_indices(tag).map(|(i, _)| i) {
            let rest = &doc[at + tag.len()..];
            // `@param-out` and `@returns-x` are other tags.
            if !rest.starts_with([' ', '\t']) {
                continue;
            }
            let rest = rest.trim_start();
            let ty = doc_type_text(rest);
            if let Some(name) = name {
                let after = rest[ty.len()..].trim_start();
                let variable = after.split_whitespace().next().unwrap_or("").trim_start_matches("...").trim_start_matches('&');
                if variable != name {
                    continue;
                }
            }
            return self.doc_type_expr(ty, line);
        }
        None
    }

    /// `Ship|null`, `?Ship`, `Ship[]`, `array<int, Ship>` and `list<Ship>`
    fn doc_type_expr(&self, text: &str, line: Line) -> Option<Expr> {
        let text = text.trim().trim_start_matches('?');
        let parts = split_top(text, '|');
        let parts: Vec<&str> = parts.into_iter().filter(|p| !matches!(p.trim().to_lowercase().as_str(), "null" | "false" | "true" | "void")).collect();
        let first = *parts.first()?;
        let first = first.trim().trim_start_matches('(').trim_end_matches(')');
        if let Some(inner) = first.strip_suffix("[]") {
            let item = self.doc_type_expr(inner, line)?;
            return Some(Expr { line, kind: ExprKind::Index(Box::new(name_expr("array", line)), vec![item]) });
        }
        if let Some((base, rest)) = first.split_once('<') {
            let args = rest.strip_suffix('>').unwrap_or(rest);
            let keys: Vec<Expr> = split_top(args, ',').into_iter().filter_map(|a| self.doc_type_expr(a, line)).collect();
            let base = self.doc_name(base, line)?;
            return Some(Expr { line, kind: ExprKind::Index(Box::new(base), keys) });
        }
        self.doc_name(first, line)
    }

    fn doc_name(&self, name: &str, line: Line) -> Option<Expr> {
        let name = name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\\' || c == '$' || c == '-') {
            return None;
        }
        Some(match name.to_lowercase().as_str() {
            "$this" | "self" | "static" => self.this_class(line),
            "string" | "non-empty-string" | "class-string" | "numeric-string" => name_expr("string", line),
            "array" | "list" | "iterable" | "non-empty-array" | "non-empty-list" => name_expr("array", line),
            "int" | "float" | "bool" | "mixed" | "object" | "callable" | "resource" | "scalar" | "never" | "positive-int" | "negative-int" => {
                Expr { line, kind: ExprKind::Plain }
            }
            _ => self.full_name(name, line),
        })
    }

    fn better_hint(&self, written: Option<Expr>, doc: Option<Expr>) -> Option<Expr> {
        match (written, doc) {
            (Some(w), Some(d)) if is_vague(&w) => Some(d),
            (None, d) => d,
            (w, _) => w,
        }
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "compound_statement" | "colon_block" | "declaration_list" => {
                let mut pending: Option<(String, Expr)> = None;
                for child in all_children(node) {
                    if child.kind() == "comment" {
                        // `/** @var Ship $ship */` before a statement
                        let text = self.text(child);
                        if let Some((name, ty)) = text.starts_with("/**").then(|| self.inline_var(&text, self.line(child))).flatten() {
                            if let Some((name, ty)) = pending.take() {
                                out.push(annotation(&name, ty));
                            }
                            pending = Some((name, ty));
                        }
                        continue;
                    }
                    let mut here = Vec::new();
                    self.statement(child, &mut here);
                    if let Some((name, ty)) = pending.take() {
                        match here.first_mut() {
                            Some(Stmt::Assign { targets, hint, .. })
                                if hint.is_none() && matches!(targets.as_slice(), [Expr { kind: ExprKind::Name(n), .. }] if *n == name) =>
                            {
                                *hint = Some(ty);
                            }
                            _ => out.push(annotation(&name, ty)),
                        }
                    }
                    out.extend(here);
                }
                if let Some((name, ty)) = pending {
                    out.push(annotation(&name, ty));
                }
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    /// `/** @var Ship $ship */`: the name and the type
    fn inline_var(&self, doc: &str, line: Line) -> Option<(String, Expr)> {
        let at = doc.find("@var")?;
        let rest = doc[at + 4..].trim_start();
        let ty = doc_type_text(rest);
        let name = rest[ty.len()..].split_whitespace().next().filter(|n| n.starts_with('$'))?.to_string();
        Some((name, self.doc_type_expr(ty, line)?))
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b)).unwrap_or_default()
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
            "compound_statement" | "colon_block" => out.extend(self.block(node)),
            "expression_statement" => {
                for e in children(node) {
                    self.expression_statement(e, out);
                }
            }
            "if_statement" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = self.field_block(node, "body");
                let mut other = Vec::new();
                // `elseif` and `else`, the last first
                let mut cursor = node.walk();
                let alternatives: Vec<Node> = node.children_by_field_name("alternative", &mut cursor).collect();
                for alt in alternatives.into_iter().rev() {
                    match alt.kind() {
                        "else_if_clause" => {
                            let test = alt.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(alt));
                            let body = self.field_block(alt, "body");
                            other = vec![Stmt::If { test, body, other }];
                        }
                        _ => other = self.field_block(alt, "body"),
                    }
                }
                out.push(Stmt::If { test, body, other });
            }
            "while_statement" | "do_statement" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                out.push(Stmt::While { test, body: self.field_block(node, "body"), other: Vec::new() });
            }
            "for_statement" => {
                let mut body = Vec::new();
                for part in children(node) {
                    if part.kind() != "compound_statement" && part.kind() != "colon_block" && Some(part) != node.child_by_field_name("body") {
                        self.expression_statement(part, out);
                    }
                }
                body.extend(self.field_block(node, "body"));
                out.push(Stmt::While { test: self.plain(node), body, other: Vec::new() });
            }
            "foreach_statement" => {
                let parts = children(node);
                let over = parts.first().map(|e| self.expr(*e)).unwrap_or(self.plain(node));
                let target = match parts.get(1) {
                    Some(p) if p.kind() == "pair" => children(*p).last().map(|v| self.target(*v)),
                    Some(p) if Some(*p) != node.child_by_field_name("body") => Some(self.target(*p)),
                    _ => None,
                }
                .unwrap_or(self.plain(node));
                out.push(Stmt::For { target, over, body: self.field_block(node, "body"), other: Vec::new() });
            }
            "switch_statement" => {
                let subject = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let mut cases = Vec::new();
                if let Some(b) = node.child_by_field_name("body") {
                    for case in children(b) {
                        let value = case.child_by_field_name("value").map(|v| self.expr(v));
                        let mut body = Vec::new();
                        for s in children(case).into_iter().filter(|s| Some(*s) != case.child_by_field_name("value")) {
                            self.statement(s, &mut body);
                        }
                        cases.push((value.into_iter().collect(), body));
                    }
                }
                out.push(Stmt::Match { subject, cases });
            }
            "try_statement" => {
                let body = self.field_block(node, "body");
                let mut catches = Vec::new();
                let mut last = Vec::new();
                for part in children(node) {
                    match part.kind() {
                        "catch_clause" => {
                            let error = part.child_by_field_name("type").and_then(|t| children(t).first().map(|n| self.hint(*n)));
                            let known_as = part.child_by_field_name("name").map(|n| variable(&self.text(n)));
                            catches.push(Catch { error, known_as, body: self.field_block(part, "body") });
                        }
                        "finally_clause" => last = self.field_block(part, "body"),
                        _ => {}
                    }
                }
                out.push(Stmt::Try { body, catches, other: Vec::new(), last });
            }
            "return_statement" => out.push(Stmt::Return(children(node).first().map(|e| self.expr(*e)), line)),
            "throw_expression" => out.push(Stmt::Raise(children(node).into_iter().map(|e| self.expr(e)).collect())),
            "unset_statement" => out.push(Stmt::Delete(children(node).into_iter().map(|e| self.expr(e)).collect())),
            "global_declaration" => {
                out.push(Stmt::Global(children(node).into_iter().map(|n| variable(&self.text(n))).collect()))
            }
            "static_variable_declaration" => {
                for v in children(node) {
                    let Some(n) = v.child_by_field_name("name") else { continue };
                    let value = v.child_by_field_name("value").map(|e| self.expr(e));
                    out.push(Stmt::Assign { targets: vec![self.target(n)], hint: None, value });
                }
            }
            "const_declaration" => {
                for c in children(node).into_iter().filter(|n| n.kind() == "const_element") {
                    let parts = children(c);
                    let Some(n) = parts.iter().find(|p| p.kind() == "name") else { continue };
                    let value = parts.iter().rfind(|p| p.kind() != "name").map(|v| self.expr(*v));
                    out.push(Stmt::Assign { targets: vec![name_expr(&self.text(*n), self.line(*n))], hint: None, value });
                }
            }
            "function_definition" => out.push(Stmt::Function(self.function(node, None))),
            kind if is_class(kind) => out.extend(self.class(node).map(Stmt::Class)),
            "namespace_use_declaration" => out.extend(self.uses(node)),
            "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            "echo_statement" | "print_intrinsic" | "exit_statement" => {
                out.push(Stmt::Expr(Expr { line, kind: ExprKind::Other(children(node).into_iter().map(|e| self.expr(e)).collect()) }))
            }
            "empty_statement" | "comment" | "text_interpolation" | "named_label_statement" | "goto_statement" | "php_tag" | "text" => {}
            "declare_statement" => {
                for s in children(node).into_iter().filter(|n| n.kind() != "declare_directive") {
                    self.statement(s, out);
                }
            }
            _ => self.expression_statement(node, out),
        }
    }

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        match node.kind() {
            "assignment_expression" | "reference_assignment_expression" => {
                let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else { return };
                out.push(Stmt::Assign { targets: vec![self.target(left)], hint: None, value: Some(self.expr(right)) });
            }
            "augmented_assignment_expression" => {
                let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else { return };
                out.push(Stmt::Change(self.target(left), self.expr(right)));
            }
            "throw_expression" => out.push(Stmt::Raise(children(node).into_iter().map(|e| self.expr(e)).collect())),
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// The left side of `=`
    fn target(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "list_literal" | "array_creation_expression" => {
                let items = children(node)
                    .into_iter()
                    .map(|i| match i.kind() {
                        "array_element_initializer" => children(i).last().map(|v| self.target(*v)).unwrap_or(self.plain(i)),
                        _ => self.target(i),
                    })
                    .collect();
                Expr { line, kind: ExprKind::Tuple(items) }
            }
            "by_ref" => children(node).first().map(|v| self.target(*v)).unwrap_or(self.plain(node)),
            _ => self.expr(node),
        }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in children(list) {
            match a.kind() {
                "argument" => {
                    // `f(ship: $s)` names the parameter `$ship`.
                    let name = a.child_by_field_name("name").map(|n| format!("${}", self.text(n)));
                    let spread = self.text(a).trim_start().starts_with("...");
                    let value = children(a).into_iter().rfind(|n| Some(*n) != a.child_by_field_name("name")).map(|v| self.expr(v)).unwrap_or(self.plain(a));
                    out.push(Arg { name, spread, value });
                }
                "variadic_placeholder" => {}
                _ => out.push(Arg { name: None, spread: false, value: self.expr(a) }),
            }
        }
        out
    }

    fn call_args(&self, node: Node) -> Vec<Arg> {
        node.child_by_field_name("arguments").or_else(|| children(node).into_iter().find(|n| n.kind() == "arguments")).map(|a| self.args(a)).unwrap_or_default()
    }

    /// The part after `->` or `::`: a name, or a value that the code works out. A property is
    /// `$name`, as it is declared.
    fn member(&self, base: Expr, name: Option<Node>, line: Line, property: bool) -> Expr {
        match name {
            Some(n) if matches!(n.kind(), "name" | "variable_name") => {
                let at = self.line(n);
                let text = self.text(n);
                let text = if property && !text.starts_with('$') { format!("${text}") } else { text };
                Expr { line: at, kind: ExprKind::Attr(Box::new(base), text) }
            }
            Some(n) => Expr { line, kind: ExprKind::Other(vec![base, self.expr(n)]) },
            None => base,
        }
    }

    /// What is left of `::`
    fn scope(&self, node: Option<Node>, line: Line) -> Expr {
        match node {
            Some(s) if matches!(s.kind(), "relative_scope" | "name" | "qualified_name") => self.class_name(s),
            Some(s) => self.expr(s),
            None => Expr { line, kind: ExprKind::Plain },
        }
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "variable_name" => Name(variable(&self.text(node))),
            "name" => match self.text(node).to_lowercase().as_str() {
                "true" | "false" => Plain,
                "null" => Nothing,
                _ => Name(self.text(node)),
            },
            "qualified_name" => return self.full_name(&self.text(node), line),
            "parenthesized_expression" | "clone_expression" | "error_suppression_expression" | "reference_modifier" | "by_ref" => {
                return children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node));
            }
            "member_access_expression" | "nullsafe_member_access_expression" => {
                let base = node.child_by_field_name("object").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                return self.member(base, node.child_by_field_name("name"), line, true);
            }
            "member_call_expression" | "nullsafe_member_call_expression" => {
                let base = node.child_by_field_name("object").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let callee = self.member(base, node.child_by_field_name("name"), line, false);
                Call(Box::new(callee), self.call_args(node))
            }
            "scoped_call_expression" => {
                let base = self.scope(node.child_by_field_name("scope"), line);
                let name = node.child_by_field_name("name");
                // `parent::__construct()`
                let callee = match name {
                    Some(n) if self.text(n).eq_ignore_ascii_case("__construct") => {
                        Expr { line: self.line(n), kind: Attr(Box::new(base), "constructor".into()) }
                    }
                    _ => self.member(base, name, line, false),
                };
                Call(Box::new(callee), self.call_args(node))
            }
            "scoped_property_access_expression" => {
                let base = self.scope(node.child_by_field_name("scope"), line);
                return self.member(base, node.child_by_field_name("name"), line, true);
            }
            "class_constant_access_expression" => {
                let parts = children(node);
                let base = self.scope(parts.first().copied(), line);
                match parts.get(1) {
                    // `Ship::class` names the class.
                    Some(n) if self.text(*n).eq_ignore_ascii_case("class") => Other(vec![base]),
                    Some(n) => return self.member(base, Some(*n), line, false),
                    None => return base,
                }
            }
            "function_call_expression" => {
                let callee = node.child_by_field_name("function").map(|f| self.expr(f)).unwrap_or(self.plain(node));
                Call(Box::new(callee), self.call_args(node))
            }
            "object_creation_expression" => {
                let args = self.call_args(node);
                let parts = children(node);
                if let Some(anonymous) = parts.iter().find(|n| n.kind() == "anonymous_class") {
                    return self.anonymous_class(*anonymous);
                }
                let class = match parts.first() {
                    Some(c) if matches!(c.kind(), "name" | "qualified_name" | "relative_scope") => self.class_name(*c),
                    Some(c) => self.expr(*c),
                    None => self.plain(node),
                };
                Call(Box::new(class), args)
            }
            "anonymous_function" | "arrow_function" => {
                let f = self.lambda(node);
                Func(Box::new(f))
            }
            "array_creation_expression" => {
                let mut items = Vec::new();
                for i in children(node) {
                    match i.kind() {
                        "array_element_initializer" => {
                            let parts = children(i);
                            items.extend(parts.iter().map(|v| self.expr(*v)));
                        }
                        _ => items.push(self.expr(i)),
                    }
                }
                List(items)
            }
            "list_literal" => return self.target(node),
            "conditional_expression" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let yes = node.child_by_field_name("body").map(|c| self.expr(c)).unwrap_or_else(|| test.clone());
                let no = node.child_by_field_name("alternative").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) }
            }
            "binary_expression" => {
                let left = node.child_by_field_name("left").map(|l| self.expr(l)).unwrap_or(self.plain(node));
                let operator = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                let right = node.child_by_field_name("right");
                match operator.to_lowercase().as_str() {
                    // As Python's `isinstance(x, Ship)`, which says what `x` is where it holds
                    "instanceof" => {
                        let class = right.map(|r| self.scope(Some(r), line)).unwrap_or(self.plain(node));
                        let args = [left, class].map(|value| Arg { name: None, spread: false, value });
                        Call(Box::new(name_expr("isinstance", line)), args.into())
                    }
                    "&&" | "and" => Binary("and".into(), Box::new(left), Box::new(right.map(|r| self.expr(r)).unwrap_or(self.plain(node)))),
                    "||" | "or" => Binary("or".into(), Box::new(left), Box::new(right.map(|r| self.expr(r)).unwrap_or(self.plain(node)))),
                    "??" | "?:" => {
                        let no = right.map(|r| self.expr(r)).unwrap_or(self.plain(node));
                        Choice { yes: Box::new(left.clone()), test: Box::new(left), no: Box::new(no) }
                    }
                    _ => Binary(operator, Box::new(left), Box::new(right.map(|r| self.expr(r)).unwrap_or(self.plain(node)))),
                }
            }
            "assignment_expression" | "reference_assignment_expression" => {
                let left = node.child_by_field_name("left");
                let right = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
                match left {
                    Some(l) if l.kind() == "variable_name" => Named(variable(&self.text(l)), Box::new(right)),
                    Some(l) => Other(vec![self.target(l), right]),
                    None => Other(vec![right]),
                }
            }
            "string" | "string_content" => Text(self.text(node).trim_matches(['\'', '"']).to_string()),
            "integer" => Int(self.text(node).parse().unwrap_or(0)),
            "float" | "boolean" => Plain,
            "null" => Nothing,
            "yield_expression" => Yield(children(node).last().map(|e| Box::new(self.expr(*e)))),
            "subscript_expression" => {
                let parts = children(node);
                let base = parts.first().map(|b| self.expr(*b)).unwrap_or(self.plain(node));
                Index(Box::new(base), parts.iter().skip(1).map(|k| self.expr(*k)).collect())
            }
            "match_expression" => {
                let mut parts = Vec::new();
                if let Some(c) = node.child_by_field_name("condition") {
                    parts.push(self.expr(c));
                }
                if let Some(b) = node.child_by_field_name("body") {
                    for arm in children(b) {
                        parts.extend(children(arm).into_iter().flat_map(|p| match p.kind() {
                            "match_condition_list" => children(p).into_iter().map(|c| self.expr(c)).collect::<Vec<_>>(),
                            _ => vec![self.expr(p)],
                        }));
                    }
                }
                Other(parts)
            }
            "cast_expression" => {
                return node.child_by_field_name("value").map(|v| Expr { line, kind: Other(vec![self.expr(v)]) }).unwrap_or(self.plain(node));
            }
            "throw_expression" => Other(children(node).into_iter().map(|e| self.expr(e)).collect()),
            _ => Other(children(node).into_iter().map(|e| self.expr(e)).collect()),
        };
        Expr { line, kind }
    }

    /// `new class(...) extends Base { ... }`: a class of its own, defined before the statement
    fn anonymous_class(&self, node: Node) -> Expr {
        let line = self.line(node);
        let base = children(node)
            .into_iter()
            .find(|n| n.kind() == "base_clause")
            .and_then(|b| children(b).first().map(|n| self.text(*n)))
            .map(|t| t.rsplit('\\').next().unwrap_or("class").to_string())
            .unwrap_or_else(|| "class".into());
        let name = format!("{base}${line}");
        self.classes.borrow_mut().push(name.clone());
        let class = self.class_inside(node, name.clone(), line);
        self.classes.borrow_mut().pop();
        let args = self.call_args(node);
        self.anonymous.borrow_mut().push(Stmt::Class(class));
        let made = Expr { line, kind: ExprKind::Call(Box::new(name_expr(&name, line)), args) };
        Expr { line, kind: ExprKind::Cast(Box::new(made), Box::new(name_expr(&name, line))) }
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "named_type" => children(node).first().map(|n| self.class_name(*n)).unwrap_or(self.plain(node)),
            "name" | "qualified_name" | "relative_scope" => self.class_name(node),
            "optional_type" => children(node).first().map(|t| self.hint(*t)).unwrap_or(self.plain(node)),
            "primitive_type" => match self.text(node).to_lowercase().as_str() {
                "string" => name_expr("string", line),
                "array" | "iterable" => name_expr("array", line),
                "static" | "self" => self.this_class(line),
                _ => self.plain(node),
            },
            "union_type" | "disjunctive_normal_form_type" | "intersection_type" => {
                let parts: Vec<Expr> = children(node).into_iter().map(|t| self.hint(t)).filter(|e| !matches!(e.kind, ExprKind::Plain | ExprKind::Nothing)).collect();
                match parts.len() {
                    1 => parts.into_iter().next().unwrap_or(self.plain(node)),
                    _ => Expr { line, kind: ExprKind::Other(parts) },
                }
            }
            _ => self.plain(node),
        }
    }
}

/// A variable's name, with its `$`, but `$this` is `this`
fn variable(text: &str) -> String {
    match text {
        "$this" => "this".into(),
        _ => text.to_string(),
    }
}

/// `@var Ship $ship` as a statement: `$ship: Ship`
fn annotation(name: &str, ty: Expr) -> Stmt {
    Stmt::Assign { targets: vec![name_expr(name, ty.line)], hint: Some(ty), value: None }
}

/// The type at the start of a doc tag, which can hold spaces inside `<>` and `()`
fn doc_type_text(text: &str) -> &str {
    let mut depth = 0i32;
    for (i, c) in text.char_indices() {
        match c {
            '<' | '(' | '{' => depth += 1,
            '>' | ')' | '}' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => return &text[..i],
            _ => {}
        }
    }
    text.trim_end_matches("*/").trim_end()
}

/// The parts of a type between `|` or `,`, outside `<>`
fn split_top(text: &str, by: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in text.char_indices() {
        match c {
            '<' | '(' | '{' => depth += 1,
            '>' | ')' | '}' => depth -= 1,
            c if c == by && depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ok(source: &str) -> Module {
        let module = read(source).unwrap();
        assert!(!module.has_errors);
        module
    }

    fn classes(body: &[Stmt]) -> Vec<&Class> {
        body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect()
    }

    fn functions(body: &[Stmt]) -> Vec<&Function> {
        body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    #[test]
    fn namespaces_and_uses() {
        let m = read_ok(
            "<?php\nnamespace Harbor\\Buoy;\n\nuse Psr\\Log\\LoggerInterface;\nuse Harbor\\{Lamp, Keeper as K};\nuse function Harbor\\helper;\nuse const Harbor\\LIMIT;\n\nclass Beacon extends Lamp {}\nfunction light() {}\n",
        );
        let froms: Vec<(String, Vec<(String, String)>, bool)> = m
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::From { dotted, names, all, .. } => Some((dotted.clone(), names.iter().map(|n| (n.name.clone(), n.known_as.clone())).collect(), *all)),
                _ => None,
            })
            .collect();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            froms,
            [
                ("Harbor.Buoy".to_string(), vec![], true),
                ("Psr.Log".to_string(), vec![pair("LoggerInterface", "LoggerInterface")], false),
                ("Harbor".to_string(), vec![pair("Lamp", "Lamp")], false),
                ("Harbor".to_string(), vec![pair("Keeper", "K")], false),
                ("Harbor".to_string(), vec![pair("helper", "helper")], false),
            ]
        );
        assert_eq!(m.spaces, [("Beacon".to_string(), "Harbor.Buoy".to_string(), 0), ("light".to_string(), "Harbor.Buoy".to_string(), 0)]);
    }

    #[test]
    fn classes_methods_and_doc_types() {
        let m = read_ok(
            "<?php\nnamespace A;\nuse B\\Lens;\n\nclass Beacon extends Base implements Light\n{\n    use Blinks;\n    const RED = 'r';\n    /** @var Lens[] */\n    private array $lenses = [];\n\n    public function __construct(private Lens $lens) { parent::__construct(); }\n\n    /** @return static */\n    public static function make(Sub\\Thing $t): self { return new static(); }\n}\n",
        );
        let c = classes(&m.body)[0];
        let bases: Vec<&Expr> = c.bases.iter().map(|b| &b.value).collect();
        assert_eq!(bases.len(), 3);
        let names: Vec<String> = c
            .body
            .iter()
            .map(|s| match s {
                Stmt::Function(f) => format!("def {}", f.name),
                Stmt::Assign { targets, hint, .. } => format!("{:?} {}", targets[0].kind, hint.is_some()),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(names, [r#"Name("RED") false"#, r#"Name("$lenses") true"#, r#"Name("$lens") true"#, "def constructor", "def make"]);
        let make = functions(&c.body)[1];
        assert_eq!(make.decorators.len(), 1);
        // `Sub\Thing` is `\A.Sub.Thing`.
        let hint = make.params[1].hint.as_ref().unwrap();
        assert!(matches!(&hint.kind, ExprKind::Name(n) if n == "\\A.Sub.Thing"), "{hint:?}");
        assert!(matches!(&make.returns.as_ref().unwrap().kind, ExprKind::Name(n) if n == "Beacon"));
        // `@var Lens[]` says more than `array`.
        let Stmt::Assign { hint: Some(h), .. } = &c.body[1] else { panic!() };
        assert!(matches!(&h.kind, ExprKind::Index(..)));
        let constructor = functions(&c.body)[0];
        let Stmt::Expr(Expr { kind: ExprKind::Call(callee, _), .. }) = &constructor.body[0] else { panic!() };
        assert!(matches!(&callee.kind, ExprKind::Attr(base, n) if n == "constructor" && matches!(&base.kind, ExprKind::Call(..))));
    }

    #[test]
    fn statements_and_expressions() {
        let m = read_ok(
            "<?php\nfunction f($list) {\n    /** @var Ship $s */\n    $s = make();\n    foreach ($list as $k => $v) { $v->go(); }\n    $x = $s?->sail(1)->dock();\n    $g = fn(Ship $b) => $b->sail();\n    $anon = new class(1) extends Lamp {};\n    try { a(); } catch (Ex | Other $e) { b(); } finally { c(); }\n    return Ship::class;\n}\n",
        );
        let f = functions(&m.body)[0];
        let kinds: Vec<&str> = f
            .body
            .iter()
            .map(|s| match s {
                Stmt::Assign { hint: Some(_), .. } => "typed",
                Stmt::Assign { .. } => "assign",
                Stmt::For { .. } => "for",
                Stmt::Class(_) => "class",
                Stmt::Try { .. } => "try",
                Stmt::Return(..) => "return",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["typed", "for", "assign", "assign", "class", "assign", "try", "return"]);
        assert_eq!(classes(&f.body)[0].name, "Lamp$8");
    }
}
