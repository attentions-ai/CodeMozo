//! Reads Python with tree-sitter.

use crate::facts::*;
use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};
use super::{Spec, one};

pub static SPEC: Spec = Spec {
    name: "Python",
    claims: |name| name.ends_with(".py"),
    read: |source, cx| {
        one(read(source).map(|module| Module { test: is_tests(cx.path, &module), ..module }))
    },
    mark: "  # ",
    builtin: |name| BUILTINS.contains(name),
    // `from a import *` passes on no name that starts with `_`.
    hides: |name, _| name.starts_with('_'),
    loose_fields: true,
    settings: &["os.getenv", "os.environ.get"],
    setting_maps: &["os.environ"],
    ..Spec::DEFAULT
};

/// The names that Python itself gives, as `len`
static BUILTINS: std::sync::LazyLock<std::collections::HashSet<&str>> =
    std::sync::LazyLock::new(|| include_str!("builtins.txt").lines().collect());


/// Whether a file is Django's `tests.py`. The name alone does not say it: a program can have
/// functions for its templates in a file of this name. A class with a test in it does.
fn is_tests(path: &str, module: &Module) -> bool {
    let has_test = |class: &Class| class.body.iter().any(|s| matches!(s, Stmt::Function(f) if f.name.starts_with("test")));
    path.rsplit('/').next() == Some("tests.py") && module.body.iter().any(|s| matches!(s, Stmt::Class(class) if has_test(class)))
}

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_python::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, shift: 0 };
    Ok(Module {
        doc: reader.doc(root),
        body: reader.block(root),
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: None,
        spaces: Vec::new(),
        shared: Vec::new(),
        package: None,
        ..Module::default()
    })
}

struct Reader<'s> {
    source: &'s str,
    /// Added to every line, for type hints written as text inside another file.
    shift: Line,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| n.kind() != "comment").collect()
}

fn fields<'t>(node: Node<'t>, name: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(name, &mut cursor).filter(|n| n.kind() != "comment").collect()
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].to_string()
    }

    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1 + self.shift
    }

    /// A dotted name without any spaces written inside it.
    fn dotted(&self, node: Node) -> String {
        self.text(node).split_whitespace().collect()
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for child in children(node) {
            self.statement(child, &mut out);
        }
        out
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b)).unwrap_or_default()
    }

    /// The `else` part of a statement.
    fn other(&self, node: Node) -> Vec<Stmt> {
        children(node)
            .into_iter()
            .filter(|n| n.kind() == "else_clause")
            .flat_map(|n| self.field_block(n, "body"))
            .collect()
    }

    fn doc(&self, block: Node) -> Option<String> {
        let first = children(block).into_iter().next()?;
        let text = first.named_child(0).filter(|_| first.kind() == "expression_statement")?;
        match self.expr(text).kind {
            ExprKind::Text(t) if text.kind() == "string" => Some(t.trim().to_string()),
            _ => None,
        }
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        match node.kind() {
            "import_statement" => {
                for name in fields(node, "name") {
                    let (dotted, known_as) = self.import_name(name);
                    out.push(Stmt::Import { dotted, known_as, line: self.line(name) });
                }
            }
            "import_from_statement" => out.push(self.import_from(node)),
            "expression_statement" => {
                let parts = children(node);
                if parts.len() == 1 {
                    match parts[0].kind() {
                        "assignment" => return out.push(self.assignment(parts[0])),
                        "augmented_assignment" => {
                            return out.push(Stmt::Change(
                                self.field(parts[0], "left"),
                                self.field(parts[0], "right"),
                            ));
                        }
                        _ => {}
                    }
                }
                out.extend(parts.into_iter().map(|p| Stmt::Expr(self.expr(p))));
            }
            "return_statement" => {
                let value = node.named_child(0).map(|n| self.expr(n));
                out.push(Stmt::Return(value, self.line(node)));
            }
            "raise_statement" => out.push(Stmt::Raise(self.exprs(node))),
            "assert_statement" => out.push(Stmt::Expr(self.other_expr(node))),
            "delete_statement" => {
                // `del a, b` is one list of two things.
                let targets = self.exprs(node).into_iter().flat_map(|e| match e.kind {
                    ExprKind::Tuple(all) | ExprKind::List(all) | ExprKind::Other(all) => all,
                    _ => vec![e],
                });
                out.push(Stmt::Delete(targets.collect()));
            }
            "global_statement" | "nonlocal_statement" => {
                out.push(Stmt::Global(children(node).into_iter().map(|n| self.text(n)).collect()));
            }
            "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            "if_statement" => {
                let mut other = self.other(node);
                for part in fields(node, "alternative").into_iter().rev() {
                    if part.kind() == "elif_clause" {
                        other = vec![Stmt::If {
                            test: self.field(part, "condition"),
                            body: self.field_block(part, "consequence"),
                            other,
                        }];
                    }
                }
                out.push(Stmt::If {
                    test: self.field(node, "condition"),
                    body: self.field_block(node, "consequence"),
                    other,
                });
            }
            "while_statement" => out.push(Stmt::While {
                test: self.field(node, "condition"),
                body: self.field_block(node, "body"),
                other: self.other(node),
            }),
            "for_statement" => out.push(Stmt::For {
                target: self.field(node, "left"),
                over: self.field(node, "right"),
                body: self.field_block(node, "body"),
                other: self.other(node),
            }),
            "with_statement" => {
                let clause = children(node).into_iter().find(|n| n.kind() == "with_clause");
                let items = clause.map(children).unwrap_or_default();
                // `with (a as x, b as y):` is read as one tuple
                let items = match items.as_slice() {
                    [one] => match one.child_by_field_name("value") {
                        Some(v) if v.kind() == "tuple" => children(v),
                        _ => items,
                    },
                    _ => items,
                };
                out.push(Stmt::With {
                    items: items.into_iter().map(|n| self.with_item(n)).collect(),
                    body: self.field_block(node, "body"),
                });
            }
            "try_statement" => out.push(self.try_statement(node)),
            "match_statement" => out.push(self.match_statement(node)),
            "function_definition" => out.push(Stmt::Function(self.function(node, Vec::new()))),
            "class_definition" => out.push(Stmt::Class(self.class(node, Vec::new()))),
            "decorated_definition" => {
                let decorators: Vec<Expr> = children(node)
                    .into_iter()
                    .filter(|n| n.kind() == "decorator")
                    .filter_map(|n| children(n).into_iter().next())
                    .map(|n| self.expr(n))
                    .collect();
                match node.child_by_field_name("definition") {
                    Some(d) if d.kind() == "class_definition" => {
                        out.push(Stmt::Class(self.class(d, decorators)));
                    }
                    Some(d) => out.push(Stmt::Function(self.function(d, decorators))),
                    None => {}
                }
            }
            "type_alias_statement" => {
                if let [name, value] = children(node)[..] {
                    out.push(Stmt::Assign {
                        targets: vec![self.hint(name)],
                        hint: None,
                        value: Some(self.hint(value)),
                    });
                }
            }
            "future_import_statement" | "pass_statement" => {}
            // Broken syntax: read what can be read inside it.
            "ERROR" => {
                for child in children(node) {
                    self.statement(child, out);
                }
            }
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    fn import_name(&self, node: Node) -> (String, Option<String>) {
        match (node.child_by_field_name("name"), node.child_by_field_name("alias")) {
            (Some(name), Some(alias)) => (self.dotted(name), Some(self.text(alias))),
            _ => (self.dotted(node), None),
        }
    }

    fn import_from(&self, node: Node) -> Stmt {
        let from = node.child_by_field_name("module_name").map(|n| self.dotted(n)).unwrap_or_default();
        let up = from.chars().take_while(|c| *c == '.').count();
        let names = fields(node, "name")
            .into_iter()
            .map(|n| {
                let (name, known_as) = self.import_name(n);
                Imported { known_as: known_as.unwrap_or_else(|| name.clone()), name, line: self.line(n) }
            })
            .collect();
        Stmt::From {
            dotted: from[up..].to_string(),
            up,
            names,
            all: children(node).iter().any(|n| n.kind() == "wildcard_import"),
            line: self.line(node),
        }
    }

    fn assignment(&self, node: Node) -> Stmt {
        let hint = node.child_by_field_name("type").map(|n| self.hint(n));
        let mut targets = vec![self.field(node, "left")];
        let mut value = node.child_by_field_name("right");
        // a = b = c
        while let Some(next) = value.filter(|n| n.kind() == "assignment") {
            targets.push(self.field(next, "left"));
            value = next.child_by_field_name("right");
        }
        Stmt::Assign { targets, hint, value: value.map(|n| self.expr(n)) }
    }

    fn with_item(&self, node: Node) -> (Expr, Option<Expr>) {
        let value = node.child_by_field_name("value").unwrap_or(node);
        if value.kind() == "as_pattern" {
            let target = value
                .child_by_field_name("alias")
                .and_then(|n| n.named_child(0))
                .map(|n| self.expr(n));
            if let Some(first) = value.named_child(0) {
                return (self.expr(first), target);
            }
        }
        (self.expr(value), None)
    }

    fn try_statement(&self, node: Node) -> Stmt {
        let mut catches = Vec::new();
        let mut last = Vec::new();
        for part in children(node) {
            match part.kind() {
                "except_clause" | "except_group_clause" => {
                    let mut catch = Catch { error: None, known_as: None, body: Vec::new() };
                    for n in children(part) {
                        match n.kind() {
                            "block" => catch.body = self.block(n),
                            "as_pattern" => {
                                catch.error = n.named_child(0).map(|e| self.expr(e));
                                catch.known_as = n.child_by_field_name("alias").map(|a| self.text(a));
                            }
                            // `except E as e` in grammar versions that name the parts
                            _ if catch.error.is_some() => catch.known_as = Some(self.text(n)),
                            _ => catch.error = Some(self.expr(n)),
                        }
                    }
                    catches.push(catch);
                }
                "finally_clause" => {
                    last = children(part)
                        .into_iter()
                        .filter(|n| n.kind() == "block")
                        .flat_map(|n| self.block(n))
                        .collect();
                }
                _ => {}
            }
        }
        Stmt::Try { body: self.field_block(node, "body"), catches, other: self.other(node), last }
    }

    fn match_statement(&self, node: Node) -> Stmt {
        let body = node.child_by_field_name("body").map(children).unwrap_or_default();
        let cases = body
            .into_iter()
            .filter(|n| n.kind() == "case_clause")
            .map(|case| {
                let patterns = children(case)
                    .into_iter()
                    .filter(|n| n.kind() != "block")
                    .map(|n| self.other_expr(n))
                    .collect();
                (patterns, self.field_block(case, "consequence"))
            })
            .collect();
        Stmt::Match { subject: self.field(node, "subject"), cases }
    }

    fn function(&self, node: Node, decorators: Vec<Expr>) -> Function {
        let body = node.child_by_field_name("body");
        Function {
            name: node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default(),
            line: self.line(node),
            end: node.end_position().row as Line + 1,
            params: node.child_by_field_name("parameters").map(|n| self.params(n)).unwrap_or_default(),
            returns: node.child_by_field_name("return_type").map(|n| self.hint(n)),
            decorators,
            doc: body.and_then(|b| self.doc(b)),
            body: body.map(|b| self.block(b)).unwrap_or_default(),
        }
    }

    fn class(&self, node: Node, decorators: Vec<Expr>) -> Class {
        let body = node.child_by_field_name("body");
        Class {
            name: node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default(),
            line: self.line(node),
            end: node.end_position().row as Line + 1,
            bases: node.child_by_field_name("superclasses").map(|n| self.args(n)).unwrap_or_default(),
            decorators,
            doc: body.and_then(|b| self.doc(b)),
            body: body.map(|b| self.block(b)).unwrap_or_default(),
        }
    }

    fn params(&self, node: Node) -> Vec<Param> {
        children(node)
            .into_iter()
            .filter_map(|n| {
                let named = n.child_by_field_name("name").unwrap_or(n);
                let inner = match n.kind() {
                    "typed_parameter" => n.named_child(0)?,
                    "identifier" | "list_splat_pattern" | "dictionary_splat_pattern" => n,
                    "default_parameter" | "typed_default_parameter" => named,
                    _ => return None,
                };
                let spread = inner.kind().ends_with("splat_pattern");
                let name = if spread { inner.named_child(0)? } else { inner };
                Some(Param {
                    name: self.text(name),
                    line: self.line(n),
                    hint: n.child_by_field_name("type").map(|t| self.hint(t)),
                    default: n.child_by_field_name("value").map(|v| self.expr(v)),
                    spread,
                })
            })
            .collect()
    }

    // ---------- expressions ----------

    fn field(&self, node: Node, name: &str) -> Expr {
        match node.child_by_field_name(name) {
            Some(n) => self.expr(n),
            None => Expr { line: self.line(node), kind: ExprKind::Plain },
        }
    }

    fn exprs(&self, node: Node) -> Vec<Expr> {
        children(node).into_iter().map(|n| self.expr(n)).collect()
    }

    fn other_expr(&self, node: Node) -> Expr {
        Expr { line: self.line(node), kind: ExprKind::Other(self.exprs(node)) }
    }

    fn args(&self, node: Node) -> Vec<Arg> {
        if node.kind() == "generator_expression" {
            return vec![Arg { name: None, spread: false, value: self.expr(node) }];
        }
        children(node)
            .into_iter()
            .map(|n| match n.kind() {
                "keyword_argument" => Arg {
                    name: n.child_by_field_name("name").map(|n| self.text(n)),
                    spread: false,
                    value: self.field(n, "value"),
                },
                "list_splat" | "dictionary_splat" => Arg {
                    name: None,
                    spread: true,
                    value: n.named_child(0).map(|v| self.expr(v)).unwrap_or(self.other_expr(n)),
                },
                _ => Arg { name: None, spread: false, value: self.expr(n) },
            })
            .collect()
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let mut line = self.line(node);
        let boxed = |name: &str| Box::new(self.field(node, name));
        let kind = match node.kind() {
            "identifier" => Name(self.text(node)),
            "none" => Nothing,
            "integer" => self.text(node).parse().map(Int).unwrap_or(Plain),
            "float" | "true" | "false" | "ellipsis" => Plain,
            "slice" => Slice(self.exprs(node)),
            "attribute" => {
                if let Some(n) = node.child_by_field_name("attribute") {
                    line = self.line(n);
                    Attr(boxed("object"), self.text(n))
                } else {
                    Other(self.exprs(node))
                }
            }
            "call" => {
                let function = self.field(node, "function");
                line = function.line;
                let args = node.child_by_field_name("arguments").map(|n| self.args(n));
                Call(Box::new(function), args.unwrap_or_default())
            }
            "subscript" => {
                let keys = fields(node, "subscript").into_iter().map(|n| self.expr(n)).collect();
                Index(boxed("value"), keys)
            }
            "string" => self.string(node),
            "concatenated_string" => {
                let mut parts = Vec::new();
                for n in children(node) {
                    match self.string(n) {
                        Text(t) => parts.push(Part::Text(t)),
                        Format(more) => parts.extend(more),
                        _ => {}
                    }
                }
                joined(parts)
            }
            "await" => match node.named_child(0) {
                Some(n) => Await(Box::new(self.expr(n))),
                None => Plain,
            },
            "list" | "set" => List(self.exprs(node)),
            "tuple" | "pattern_list" | "expression_list" | "tuple_pattern" | "list_pattern" => {
                Tuple(self.exprs(node))
            }
            "dictionary" => Dict(
                children(node)
                    .into_iter()
                    .filter_map(|n| match n.kind() {
                        "pair" => Some((Some(self.field(n, "key")), self.field(n, "value"))),
                        _ => n.named_child(0).map(|v| (None, self.expr(v))),
                    })
                    .collect(),
            ),
            "binary_operator" | "boolean_operator" => {
                let op = node.child_by_field_name("operator").map(|n| self.text(n));
                Binary(op.unwrap_or_default(), boxed("left"), boxed("right"))
            }
            // `key in names`: whether the names hold the key
            "comparison_operator" => {
                let mut walk = node.walk();
                let ops: Vec<String> = node.children(&mut walk).filter(|n| !n.is_named()).map(|n| self.text(n)).collect();
                let op = ops.iter().flat_map(|o| o.split_whitespace()).collect::<Vec<_>>().join(" ");
                match (&children(node)[..], op.as_str()) {
                    ([left, right], "in" | "not in") => Binary(op, Box::new(self.expr(*left)), Box::new(self.expr(*right))),
                    _ => Other(self.exprs(node)),
                }
            }
            "conditional_expression" => match children(node)[..] {
                [yes, test, no] => Choice {
                    yes: Box::new(self.expr(yes)),
                    test: Box::new(self.expr(test)),
                    no: Box::new(self.expr(no)),
                },
                _ => Other(self.exprs(node)),
            },
            "lambda" => {
                let params = node.child_by_field_name("parameters").map(|n| self.params(n));
                Lambda(params.unwrap_or_default(), boxed("body"))
            }
            "list_comprehension" | "set_comprehension" | "generator_expression"
            | "dictionary_comprehension" => self.comprehension(node),
            "named_expression" => Named(
                node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default(),
                boxed("value"),
            ),
            "parenthesized_expression" => match children(node)[..] {
                [one] => return self.expr(one),
                _ => Other(self.exprs(node)),
            },
            "yield" => Yield(children(node).first().map(|n| Box::new(self.expr(*n)))),
            "type" => return self.hint(node),
            "keyword_argument" => return self.field(node, "value"),
            _ => Other(self.exprs(node)),
        };
        Expr { line, kind }
    }

    fn string(&self, node: Node) -> ExprKind {
        let mut parts = Vec::new();
        for n in children(node) {
            match n.kind() {
                "string_content" => {
                    parts.push(Part::Text(self.text(n).replace("{{", "{").replace("}}", "}")));
                }
                "interpolation" => {
                    if let Some(v) = n.child_by_field_name("expression") {
                        parts.push(Part::Value(self.expr(v)));
                    }
                }
                _ => {}
            }
        }
        joined(parts)
    }

    fn comprehension(&self, node: Node) -> ExprKind {
        let shape = if node.kind() == "dictionary_comprehension" { Shape::Dict } else { Shape::List };
        let items = match node.child_by_field_name("body") {
            Some(n) if n.kind() == "pair" => vec![self.field(n, "key"), self.field(n, "value")],
            Some(n) => vec![self.expr(n)],
            None => Vec::new(),
        };
        let parts = children(node)
            .into_iter()
            .filter_map(|n| match n.kind() {
                "for_in_clause" => Some(CompPart::For(self.field(n, "left"), self.field(n, "right"))),
                "if_clause" => n.named_child(0).map(|t| CompPart::If(self.expr(t))),
                _ => None,
            })
            .collect();
        ExprKind::Comprehension { shape, items, parts }
    }

    // ---------- type hints ----------

    /// Reads a type hint. Text inside it, as in `Optional["Ship"]`, is a type too.
    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type" | "parenthesized_expression" => match children(node)[..] {
                [one] => return self.hint(one),
                _ => Other(children(node).into_iter().map(|n| self.hint(n)).collect()),
            },
            "generic_type" => match children(node)[..] {
                [base, params] => {
                    let base = self.hint(base);
                    let keys = children(params);
                    let literal = last_name(&base) == Some("Literal");
                    let annotated = last_name(&base) == Some("Annotated");
                    let keys = keys
                        .into_iter()
                        .enumerate()
                        .map(|(i, n)| if literal || (annotated && i > 0) { self.plain_type(n) } else { self.hint(n) })
                        .collect();
                    Index(Box::new(base), keys)
                }
                _ => Other(children(node).into_iter().map(|n| self.hint(n)).collect()),
            },
            "subscript" => {
                let base = self.field(node, "value");
                let literal = last_name(&base) == Some("Literal");
                let annotated = last_name(&base) == Some("Annotated");
                let mut keys = fields(node, "subscript");
                if let [one] = keys[..]
                    && one.kind() == "tuple"
                {
                    keys = children(one);
                }
                let keys = keys
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| if literal || (annotated && i > 0) { self.expr(n) } else { self.hint(n) })
                    .collect();
                Index(Box::new(base), keys)
            }
            "union_type" => {
                let mut sides = children(node).into_iter().map(|n| self.hint(n));
                let first = sides.next();
                return sides.fold(first.unwrap_or(Expr { line, kind: Plain }), |left, right| Expr {
                    line,
                    kind: Binary("|".into(), Box::new(left), Box::new(right)),
                });
            }
            "binary_operator" => {
                let side = |name| match node.child_by_field_name(name) {
                    Some(n) => Box::new(self.hint(n)),
                    None => Box::new(Expr { line, kind: Plain }),
                };
                Binary("|".into(), side("left"), side("right"))
            }
            "member_type" => match children(node)[..] {
                [base, name] => Attr(Box::new(self.hint(base)), self.text(name)),
                _ => Plain,
            },
            "list" => List(children(node).into_iter().map(|n| self.hint(n)).collect()),
            "string" => match self.string(node) {
                Text(inner) => return self.hint_text(&inner, line),
                other => other,
            },
            _ => return self.expr(node),
        };
        Expr { line, kind }
    }

    fn plain_type(&self, node: Node) -> Expr {
        match (node.kind(), &children(node)[..]) {
            ("type", [one]) => self.expr(*one),
            _ => self.expr(node),
        }
    }

    fn hint_text(&self, text: &str, line: Line) -> Expr {
        let nothing = Expr { line, kind: ExprKind::Plain };
        let mut parser = Parser::new();
        if parser.set_language(&tree_sitter_python::LANGUAGE.into()).is_err() {
            return nothing;
        }
        // Written as a hint so that the same grammar rules apply.
        let source = format!("x: {}", text.trim());
        let Some(tree) = parser.parse(&source, None) else { return nothing };
        if tree.root_node().has_error() {
            return nothing;
        }
        let reader = Reader { source: &source, shift: line - 1 };
        match reader.block(tree.root_node()).pop() {
            Some(Stmt::Assign { hint: Some(hint), .. }) => hint,
            _ => nothing,
        }
    }
}

fn joined(parts: Vec<Part>) -> ExprKind {
    let mut out: Vec<Part> = Vec::new();
    for part in parts {
        match (out.last_mut(), part) {
            (Some(Part::Text(a)), Part::Text(b)) => a.push_str(&b),
            (_, part) => out.push(part),
        }
    }
    match &mut out[..] {
        [] => ExprKind::Text(String::new()),
        [Part::Text(t)] => ExprKind::Text(std::mem::take(t)),
        _ => ExprKind::Format(out),
    }
}

/// `List` for both `List` and `typing.List`
pub fn last_name(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        ExprKind::Name(n) | ExprKind::Attr(_, n) => Some(n),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(source: &str) -> Stmt {
        let module = read(source).unwrap();
        assert!(!module.has_errors, "{source}");
        module.body.into_iter().next().unwrap()
    }

    fn name(n: &str) -> ExprKind {
        ExprKind::Name(n.into())
    }

    #[test]
    fn a_file_named_tests_is_a_test_when_a_class_in_it_has_tests() {
        let folder = std::env::temp_dir().join(format!("codemozo-tests-py-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for (path, text) in [
            ("yard/berths/tests.py", "from django.test import TestCase\n\n\nclass BerthTests(TestCase):\n    def test_free(self):\n        pass\n"),
            ("yard/ships/tests.py", "class Late:\n    async def test_free(self):\n        pass\n"),
            // What a template can ask about a value, as `x is odd`: code of the program
            ("yard/pages/tests.py", "def test_odd(value):\n    return value % 2 == 1\n"),
            ("yard/crew/tests.py", "class Medical:\n    def result(self):\n        return 1\n"),
            ("yard/crew/checks.py", "class Checks:\n    def test_free(self):\n        return 1\n"),
        ] {
            std::fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
            std::fs::write(folder.join(path), text).unwrap();
        }
        let world = crate::world::load(std::slice::from_ref(&folder), "").unwrap();
        let mut tests: Vec<&str> = world.files.iter().filter(|f| f.is_test).map(|f| f.path.as_str()).collect();
        tests.sort();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(tests, ["berths/tests.py", "ships/tests.py"]);
    }

    #[test]
    fn imports() {
        let Stmt::From { dotted, up, names, all, .. } = one("from ..a.b import (\n    c,\n    d as e,\n)\n") else { panic!() };
        assert_eq!((dotted.as_str(), up, all), ("a.b", 2, false));
        assert_eq!(names[1], Imported { name: "d".into(), known_as: "e".into(), line: 3 });
        assert!(matches!(one("from . import x"), Stmt::From { up: 1, ref dotted, .. } if dotted.is_empty()));
        assert!(matches!(one("from a import *"), Stmt::From { all: true, .. }));
        assert!(matches!(one("import a.b as c"), Stmt::Import { known_as: Some(ref c), .. } if c == "c"));
    }

    #[test]
    fn hints_written_as_text() {
        let Stmt::Function(f) = one("def f(a: 'Ship', b: Optional[\"x.Ship\"] = None, *rest: int, c: Literal['Ship']) -> 'list[Ship]': ...") else { panic!() };
        assert_eq!(f.params[0].hint.as_ref().unwrap().kind, name("Ship"));
        let ExprKind::Index(_, keys) = &f.params[1].hint.as_ref().unwrap().kind else { panic!() };
        assert!(matches!(&keys[0].kind, ExprKind::Attr(_, n) if n == "Ship"));
        assert!(f.params[2].spread && f.params[2].name == "rest");
        let ExprKind::Index(_, keys) = &f.params[3].hint.as_ref().unwrap().kind else { panic!() };
        assert_eq!(keys[0].kind, ExprKind::Text("Ship".into()));
        assert!(matches!(f.returns.unwrap().kind, ExprKind::Index(..)));
    }

    #[test]
    fn statements() {
        let Stmt::With { items, .. } = one("with (open(a) as x, b()):\n    pass\n") else { panic!() };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].1.as_ref().unwrap().kind, name("x"));
        let Stmt::Try { catches, last, .. } = one("try:\n    a()\nexcept (E, F) as e:\n    b()\nexcept G:\n    c()\nfinally:\n    d()\n") else { panic!() };
        assert_eq!(catches[0].known_as.as_deref(), Some("e"));
        assert_eq!(catches[1].error.as_ref().unwrap().kind, name("G"));
        assert_eq!((catches.len(), catches[0].body.len(), last.len()), (2, 1, 1));
        let Stmt::If { other, .. } = one("if a:\n    b()\nelif c:\n    d()\nelse:\n    e()\n") else { panic!() };
        assert!(matches!(&other[..], [Stmt::If { other, .. }] if other.len() == 1));
        let Stmt::Assign { targets, .. } = one("a = b.c = d") else { panic!() };
        assert_eq!(targets.len(), 2);
    }

    #[test]
    fn text_with_values() {
        let Stmt::Expr(e) = one("f'/a/{b}' f'/{c:>3}/d' 'x'") else { panic!() };
        let ExprKind::Format(parts) = e.kind else { panic!() };
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[4], Part::Text("/dx".into()));
    }

    #[test]
    fn a_call_is_on_the_line_of_its_name() {
        let Stmt::Expr(e) = one("(\n    a\n    .b(\n        1)\n)") else { panic!() };
        assert_eq!(e.line, 3);
    }
}
