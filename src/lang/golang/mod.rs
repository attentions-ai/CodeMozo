//! Reads Go with tree-sitter, into the same facts as Python.
//!
//! The linker finds Go code the way it finds Java code: by namespace, here the import path of a
//! package, which the loader works out from `go.mod`.
//! - `import "a/b/ship"` is `import a/b/ship as ship`, under the name that the package gives
//!   itself: the loader puts it in once it has read every package. `import . "a/b"` is
//!   `from a/b import *`. A file also sees its own package, first.
//! - a type is a class with the methods that the file declares for it. The methods of a type
//!   declared in another file of the package make a part of the class, marked `methods`, which
//!   names nothing: the parts are one class, as with C#'s partial classes. A method gets its
//!   receiver as its first parameter, as Python's `self`.
//! - an embedded field is a parent, and a field named after its type;
//! - `T{...}` is a call of the class, `x.(T)` a cast, and a type switch checks the value in each
//!   case, as `isinstance` does;
//! - a function with more than one result returns `tuple[A, B]`, and `range` gives pairs;
//! - slices, arrays and channels are lists of their items, maps are dicts.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::BTreeSet;
use tree_sitter::{Node, Parser};
use super::{Spec, one};

pub static SPEC: Spec = Spec {
    name: "Go",
    claims: |name| name.ends_with(".go"),
    // Folders that the Go tool leaves out
    skip: |path, _| path.split('/').rev().skip(1).any(|d| d == "testdata" || d.starts_with('_') || d.starts_with('.')),
    read: |source, cx| one(read(source, &package(cx.repo, cx.go_mods, cx.path))),
    builtin: |name| BUILTINS.contains(&name),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    names_spaces: false,
    space_variables: true,
    partial_classes: true,
    declares: true,
    settings: &["os.Getenv", "os.LookupEnv"],
    ..Spec::DEFAULT
};

/// The import path of the package of a file, from the nearest `go.mod` above it
pub fn package(repo: &str, mods: &[(String, String)], path: &str) -> String {
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let above = mods.iter().filter(|(d, _)| d.is_empty() || dir == d || dir.starts_with(&format!("{d}/"))).max_by_key(|(d, _)| d.len());
    match above {
        Some((d, module)) => {
            let rest = dir.strip_prefix(d.as_str()).unwrap_or(dir).trim_start_matches('/');
            if rest.is_empty() { module.clone() } else { format!("{module}/{rest}") }
        }
        // Code outside any module is known by its folder.
        None if dir.is_empty() => repo.to_string(),
        None => format!("{repo}/{dir}"),
    }
}


/// The names that Go itself gives, and the names this reader writes for its own types: `[]` for
/// a slice, `map`, `chan`, `tuple` for the results of a function, and `range!` for what a loop
/// over a value gets.
pub const BUILTINS: &[&str] = &[
    "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int", "int8", "int16", "int32", "int64",
    "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "any", "comparable", "append", "cap",
    "clear", "close", "complex", "copy", "delete", "imag", "len", "make", "max", "min", "new", "panic", "print",
    "println", "real", "recover", "[]", "map", "chan", "tuple", "range!", DECLARES,
];

/// The type hint of a declaration without a type, as `x := f()`: the variable gets the type of
/// its value, which a later `x = y` does not change.
pub const DECLARES: &str = "var!";

/// `path` is the import path of the file's package.
pub fn read(source: &str, path: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_go::LANGUAGE.into())?;
    let tree = parser.parse(readable(source).as_ref(), None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, generics: RefCell::default() };
    let mut package = String::new();
    let mut package_line = 1;
    let mut imports = Vec::new();
    let mut decls = Vec::new();
    let mut methods: Vec<(String, Function)> = Vec::new();
    for child in children(root) {
        match child.kind() {
            "package_clause" => {
                package = children(child).first().map(|n| reader.text(*n)).unwrap_or_default();
                package_line = reader.line(child);
            }
            "import_declaration" => reader.imports(child, &mut imports),
            "function_declaration" => decls.push(Stmt::Function(reader.function(child, None))),
            "method_declaration" => {
                if let Some(receiver) = child.child_by_field_name("receiver") {
                    let owner = reader.receiver_type(receiver);
                    methods.push((owner, reader.function(child, Some(receiver))));
                }
            }
            _ => reader.statement(child, &mut decls),
        }
    }
    // A variable of the package is declared once: it needs no mark.
    for stmt in &mut decls {
        if let Stmt::Assign { hint: hint @ Some(_), .. } = stmt
            && matches!(hint, Some(Expr { kind: ExprKind::Name(n), .. }) if n == DECLARES)
        {
            *hint = None;
        }
    }
    // An external test package, as `ship_test`, is a package of its own.
    let space = match package.ends_with("_test") {
        true => format!("{path}_test"),
        false => path.to_string(),
    };
    // Each method goes into the class of its type, or into a part of that class.
    let mut parts: Vec<Class> = Vec::new();
    for (owner, method) in methods {
        let class = decls.iter_mut().find_map(|s| match s {
            Stmt::Class(c) if c.name == owner => Some(c),
            _ => None,
        });
        if let Some(class) = class {
            class.body.push(Stmt::Function(method));
            continue;
        }
        match parts.iter_mut().find(|p| p.name == owner) {
            Some(part) => {
                part.end = part.end.max(method.end);
                part.body.push(Stmt::Function(method));
            }
            None => parts.push(Class {
                name: owner,
                line: method.line,
                end: method.end,
                bases: Vec::new(),
                decorators: vec![name_expr("partial", method.line), name_expr("methods", method.line)],
                body: vec![Stmt::Function(method)],
                doc: None,
            }),
        }
    }
    let mut spaces = Vec::new();
    for stmt in &decls {
        match stmt {
            Stmt::Function(f) => spaces.push((f.name.clone(), space.clone(), 0)),
            Stmt::Class(c) => spaces.push((c.name.clone(), space.clone(), 0)),
            Stmt::Assign { targets, .. } => {
                for target in targets {
                    for (name, _) in crate::names::target_names(target) {
                        spaces.push((name.to_string(), space.clone(), 0));
                    }
                }
            }
            _ => {}
        }
    }
    let exports: BTreeSet<String> = spaces.iter().map(|(name, ..)| name.clone()).collect();
    let mut body = vec![Stmt::From { dotted: space.clone(), up: 0, names: Vec::new(), all: true, line: package_line }];
    body.extend(imports);
    body.extend(decls);
    body.extend(parts.into_iter().map(Stmt::Class));
    Ok(Module {
        doc: None,
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        shared: Vec::new(),
        package: Some((space, package)),
        ..Module::default()
    })
}

/// Go 1.26 lets `new` take a value, as in `new("a")`, which the grammar does not know. The
/// grammar reads a copy in which such a `new(` is `New(`, an ordinary call of the same length;
/// the reader still takes every name from the source itself.
fn readable(source: &str) -> std::borrow::Cow<'_, str> {
    if !source.contains("new(") {
        return std::borrow::Cow::Borrowed(source);
    }
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut from = 0;
    while let Some(at) = source[from..].find("new(").map(|i| i + from) {
        let before = at.checked_sub(1).map(|i| bytes[i]);
        if !before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            out[at] = b'N';
        }
        from = at + 4;
    }
    std::borrow::Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| source.to_string()))
}

/// The name a package most likely gives itself, from its import path: `yaml` for
/// `gopkg.in/yaml.v3`, `hclog` for `github.com/hashicorp/go-hclog`.
pub fn guess_name(path: &str) -> String {
    let mut parts: Vec<&str> = path.split('/').collect();
    let is_version = |p: &str| p.len() > 1 && p.starts_with('v') && p[1..].chars().all(|c| c.is_ascii_digit());
    if parts.len() > 1 && parts.last().is_some_and(|p| is_version(p)) {
        parts.pop();
    }
    let mut last = parts.last().copied().unwrap_or(path);
    if let Some((base, version)) = last.rsplit_once('.')
        && is_version(version)
    {
        last = base;
    }
    let last = last.strip_prefix("go-").unwrap_or(last);
    let last = last.strip_suffix("-go").or_else(|| last.strip_suffix(".go")).unwrap_or(last);
    last.replace(['-', '.'], "_")
}

/// Puts in the name of each imported package that the file does not rename: its own name when
/// the code read declares it, as `names` gives, and the likely one otherwise.
pub fn name_imports(module: &mut Module, names: &std::collections::HashMap<String, String>) {
    for stmt in &mut module.body {
        if let Stmt::Import { dotted, known_as: known_as @ None, .. } = stmt {
            *known_as = Some(names.get(dotted.as_str()).cloned().unwrap_or_else(|| guess_name(dotted)));
        }
    }
}

struct Reader<'s> {
    source: &'s str,
    /// The type parameters of the functions and types being read: they name no type.
    generics: RefCell<Vec<String>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| n.kind() != "comment").collect()
}

fn field<'t>(node: Node<'t>, name: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(name, &mut cursor).filter(|n| n.kind() != "comment").collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn arg(value: Expr) -> Arg {
    Arg { name: None, spread: false, value }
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

    fn other(&self, node: Node, parts: Vec<Expr>) -> Expr {
        Expr { line: self.line(node), kind: ExprKind::Other(parts) }
    }

    // ---------- imports ----------

    fn imports(&self, node: Node, out: &mut Vec<Stmt>) {
        for spec in children(node) {
            match spec.kind() {
                "import_spec_list" => self.imports(spec, out),
                "import_spec" => {
                    let Some(path) = spec.child_by_field_name("path") else { continue };
                    let dotted = self.text(path).trim_matches(['"', '`']).to_string();
                    let line = self.line(spec);
                    match spec.child_by_field_name("name") {
                        Some(n) if n.kind() == "dot" => out.push(Stmt::From { dotted, up: 0, names: Vec::new(), all: true, line }),
                        Some(n) if n.kind() == "blank_identifier" => {}
                        Some(n) => out.push(Stmt::Import { dotted, known_as: Some(self.text(n)), line }),
                        None => out.push(Stmt::Import { dotted, known_as: None, line }),
                    }
                }
                _ => {}
            }
        }
    }

    // ---------- functions ----------

    /// The type that a method belongs to, as `Ship` in `(s *Ship)` or `(s Set[T])`
    fn receiver_type(&self, receiver: Node) -> String {
        let Some(p) = children(receiver).into_iter().next() else { return String::new() };
        let mut t = p.child_by_field_name("type");
        while let Some(node) = t {
            match node.kind() {
                "pointer_type" | "parenthesized_type" => t = children(node).into_iter().next(),
                "generic_type" => t = node.child_by_field_name("type"),
                "type_identifier" | "identifier" => return self.text(node),
                _ => return String::new(),
            }
        }
        String::new()
    }

    /// The type parameters that a declaration brings in, as `T` in `[T any]` or in the receiver
    /// `(s *Set[T])`
    fn type_params(&self, node: Node) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(list) = node.child_by_field_name("type_parameters") {
            for d in children(list) {
                out.extend(field(d, "name").into_iter().map(|n| self.text(n)));
            }
        }
        if let Some(receiver) = node.child_by_field_name("receiver") {
            let mut todo: Vec<Node> = children(receiver);
            while let Some(n) = todo.pop() {
                if n.kind() == "type_arguments" {
                    let mut inner = children(n);
                    while let Some(m) = inner.pop() {
                        match m.kind() {
                            "type_identifier" | "identifier" => out.push(self.text(m)),
                            _ => inner.extend(children(m)),
                        }
                    }
                } else {
                    todo.extend(children(n));
                }
            }
        }
        out
    }

    fn function(&self, node: Node, receiver: Option<Node>) -> Function {
        let own = self.type_params(node);
        let count = own.len();
        self.generics.borrow_mut().extend(own);
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
        let line = node.child_by_field_name("name").map_or(self.line(node), |n| self.line(n));
        let mut params = Vec::new();
        if let Some(r) = receiver {
            let mut own = self.params(r);
            if own.is_empty() {
                own.push(Param { name: "_".into(), line: self.line(r), hint: None, default: None, spread: false });
            }
            params.extend(own.into_iter().take(1));
        }
        if let Some(p) = node.child_by_field_name("parameters") {
            params.extend(self.params(p));
        }
        let mut body = Vec::new();
        let returns = node.child_by_field_name("result").map(|r| self.result(r, &mut body));
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.block(b));
        }
        let mut generics = self.generics.borrow_mut();
        let keep = generics.len() - count;
        generics.truncate(keep);
        Function { name, line, end: self.end(node), params, returns, decorators: Vec::new(), body, doc: None }
    }

    fn params(&self, list: Node) -> Vec<Param> {
        let mut out = Vec::new();
        for p in children(list) {
            let variadic = p.kind() == "variadic_parameter_declaration";
            let hint = p.child_by_field_name("type").map(|t| {
                let inner = self.hint(t);
                match variadic {
                    true => Expr { line: inner.line, kind: ExprKind::Index(Box::new(name_expr("[]", inner.line)), vec![inner]) },
                    false => inner,
                }
            });
            let names = field(p, "name");
            if names.is_empty() {
                out.push(Param { name: "_".into(), line: self.line(p), hint: hint.clone(), default: None, spread: false });
            }
            for n in names {
                out.push(Param { name: self.text(n), line: self.line(n), hint: hint.clone(), default: None, spread: false });
            }
        }
        out
    }

    /// What a function returns. Named results are variables of the function too.
    fn result(&self, node: Node, body: &mut Vec<Stmt>) -> Expr {
        if node.kind() != "parameter_list" {
            return self.hint(node);
        }
        let params = self.params(node);
        for p in params.iter().filter(|p| p.name != "_") {
            body.push(Stmt::Assign { targets: vec![name_expr(&p.name, p.line)], hint: p.hint.clone(), value: None });
        }
        let mut hints: Vec<Expr> = params.into_iter().map(|p| p.hint.unwrap_or(self.plain(node))).collect();
        match hints.len() {
            1 => hints.remove(0),
            _ => Expr { line: self.line(node), kind: ExprKind::Index(Box::new(name_expr("tuple", self.line(node))), hints) },
        }
    }

    // ---------- types ----------

    fn type_spec(&self, spec: Node) -> Option<Stmt> {
        let name_node = spec.child_by_field_name("name")?;
        let name = self.text(name_node);
        let line = self.line(name_node);
        let ty = spec.child_by_field_name("type");
        if spec.kind() == "type_alias" {
            // `type Alias = Kind` declares `Alias`.
            let value = ty.map(|t| self.hint(t));
            return Some(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: Some(name_expr(DECLARES, line)), value });
        }
        let own = self.type_params(spec);
        let count = own.len();
        self.generics.borrow_mut().extend(own);
        let mut bases = Vec::new();
        let mut body = Vec::new();
        let mut decorators = vec![name_expr("partial", line)];
        match ty.map(|t| t.kind()) {
            Some("struct_type") => {
                let fields = ty.into_iter().flat_map(children).filter(|n| n.kind() == "field_declaration_list").flat_map(children);
                for f in fields.filter(|f| f.kind() == "field_declaration") {
                    let Some(t) = f.child_by_field_name("type") else { continue };
                    let hint = self.hint(t);
                    let names = field(f, "name");
                    if names.is_empty() {
                        // An embedded type: a parent, and a field of its name
                        if let Some(last) = last_name(&hint) {
                            body.push(Stmt::Assign { targets: vec![name_expr(&last, hint.line)], hint: Some(hint.clone()), value: None });
                        }
                        bases.push(arg(hint));
                        continue;
                    }
                    for n in names {
                        body.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: Some(hint.clone()), value: None });
                    }
                }
            }
            Some("interface_type") => {
                decorators.push(name_expr("interface", line));
                for m in ty.into_iter().flat_map(children) {
                    match m.kind() {
                        "method_elem" => {
                            let mut f = self.function(m, None);
                            f.params.insert(0, Param { name: "_".into(), line: f.line, hint: None, default: None, spread: false });
                            body.push(Stmt::Function(f));
                        }
                        "type_elem" => {
                            let parts = children(m);
                            if let [one] = &parts[..] {
                                let hint = self.hint(*one);
                                if last_name(&hint).is_some() {
                                    bases.push(arg(hint));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        let mut generics = self.generics.borrow_mut();
        let keep = generics.len() - count;
        generics.truncate(keep);
        Some(Stmt::Class(Class { name, line, end: self.end(spec), bases, decorators, body, doc: None }))
    }

    /// A type as the linker reads a type hint
    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let list = |name: &str, inner: Vec<Expr>| Expr { line, kind: Index(Box::new(name_expr(name, line)), inner) };
        let of = |f: &str| node.child_by_field_name(f).map(|t| self.hint(t)).unwrap_or(self.plain(node));
        match node.kind() {
            "type_identifier" | "identifier" if self.generics.borrow().contains(&self.text(node)) => self.plain(node),
            "type_identifier" | "identifier" => name_expr(&self.text(node), line),
            "qualified_type" => {
                let package = node.child_by_field_name("package").map(|p| self.text(p)).unwrap_or_default();
                let name = node.child_by_field_name("name").map(|p| self.text(p)).unwrap_or_default();
                Expr { line, kind: Attr(Box::new(name_expr(&package, line)), name) }
            }
            "selector_expression" => self.expr(node),
            "pointer_type" | "parenthesized_type" | "type_elem" | "type_constraint" => {
                children(node).into_iter().next().map(|t| self.hint(t)).unwrap_or(self.plain(node))
            }
            "slice_type" | "array_type" | "implicit_length_array_type" => list("[]", vec![of("element")]),
            "channel_type" => list("chan", vec![of("value")]),
            "map_type" => list("map", vec![of("key"), of("value")]),
            "generic_type" => {
                let base = of("type");
                let keys = node.child_by_field_name("type_arguments").into_iter().flat_map(children).map(|k| self.hint(k)).collect();
                Expr { line, kind: Index(Box::new(base), keys) }
            }
            _ => self.plain(node),
        }
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for c in children(node) {
            match c.kind() {
                "statement_list" => children(c).into_iter().for_each(|s| self.statement(s, &mut out)),
                _ => self.statement(c, &mut out),
            }
        }
        out
    }

    fn statement_list(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for c in children(node).into_iter().filter(|c| c.kind() == "statement_list") {
            children(c).into_iter().for_each(|s| self.statement(s, &mut out));
        }
        out
    }

    fn exprs(&self, list: Option<Node>) -> Vec<Expr> {
        list.map(children).unwrap_or_default().into_iter().map(|e| self.expr(e)).collect()
    }

    /// `a, b := x, y` and `a, err := f()`
    fn assign(&self, left: Vec<Expr>, right: Vec<Expr>, hint: Option<Expr>, out: &mut Vec<Stmt>) {
        if left.len() == right.len() {
            for (target, value) in left.into_iter().zip(right) {
                out.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value: Some(value) });
            }
            return;
        }
        if right.is_empty() {
            for target in left {
                out.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value: None });
            }
            return;
        }
        let value = right.into_iter().next();
        // `v, ok := m[k]`, `v, ok := x.(T)` and `v, ok := <-ch`: the value, and whether it was there
        let checked = value.as_ref().is_some_and(|v| matches!(v.kind, ExprKind::Index(..) | ExprKind::Cast(..)));
        if checked && left.len() == 2 {
            let mut left = left.into_iter();
            out.push(Stmt::Assign { targets: left.next().into_iter().collect(), hint, value });
            out.push(Stmt::Assign { targets: left.collect(), hint: None, value: None });
            return;
        }
        let line = left.first().map_or(0, |e| e.line);
        out.push(Stmt::Assign { targets: vec![Expr { line, kind: ExprKind::Tuple(left) }], hint, value });
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "block" => out.extend(self.block(node)),
            "expression_statement" | "go_statement" | "defer_statement" => {
                out.extend(children(node).into_iter().map(|e| Stmt::Expr(self.expr(e))));
            }
            "send_statement" => {
                let parts = ["channel", "value"].iter().filter_map(|f| node.child_by_field_name(f)).map(|e| self.expr(e)).collect();
                out.push(Stmt::Expr(self.other(node, parts)));
            }
            "inc_statement" | "dec_statement" => {
                if let Some(e) = children(node).into_iter().next() {
                    out.push(Stmt::Change(self.expr(e), self.plain(node)));
                }
            }
            "assignment_statement" | "short_var_declaration" => {
                let left = self.exprs(node.child_by_field_name("left"));
                let right = self.exprs(node.child_by_field_name("right"));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                let declares = (node.kind() == "short_var_declaration").then(|| name_expr(DECLARES, line));
                match op.as_str() {
                    "" | "=" | ":=" => self.assign(left, right, declares, out),
                    _ => {
                        if let (Some(target), Some(value)) = (left.into_iter().next(), right.into_iter().next()) {
                            out.push(Stmt::Change(target, value));
                        }
                    }
                }
            }
            "var_declaration" | "const_declaration" => {
                // A constant without a type or a value repeats those of the one before, as with `iota`.
                let mut before: (Option<Expr>, Vec<Expr>) = (None, Vec::new());
                for spec in children(node) {
                    let specs = match spec.kind() {
                        "var_spec_list" => children(spec),
                        _ => vec![spec],
                    };
                    for s in specs {
                        let mut hint = s.child_by_field_name("type").map(|t| self.hint(t));
                        let left: Vec<Expr> = field(s, "name").into_iter().map(|n| name_expr(&self.text(n), self.line(n))).collect();
                        let mut right = self.exprs(s.child_by_field_name("value"));
                        if node.kind() == "const_declaration" {
                            if hint.is_none() && right.is_empty() {
                                hint = before.0.clone();
                                right = before.1.iter().take(left.len()).cloned().collect();
                            } else {
                                before = (hint.clone(), right.clone());
                            }
                        }
                        let hint = hint.or_else(|| (!right.is_empty()).then(|| name_expr(DECLARES, line)));
                        self.assign(left, right, hint, out);
                    }
                }
            }
            "type_declaration" => {
                out.extend(children(node).into_iter().filter_map(|s| self.type_spec(s)));
            }
            "labeled_statement" => {
                for c in children(node).into_iter().filter(|c| c.kind() != "label_name") {
                    self.statement(c, out);
                }
            }
            "if_statement" => {
                if let Some(init) = node.child_by_field_name("initializer") {
                    self.statement(init, out);
                }
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("consequence").map(|b| self.block(b)).unwrap_or_default();
                let mut other = Vec::new();
                if let Some(alt) = node.child_by_field_name("alternative") {
                    self.statement(alt, &mut other);
                }
                out.push(Stmt::If { test, body, other });
            }
            "for_statement" => self.for_statement(node, out),
            "expression_switch_statement" => {
                if let Some(init) = node.child_by_field_name("initializer") {
                    self.statement(init, out);
                }
                let subject = node.child_by_field_name("value").map(|v| self.expr(v));
                out.extend(subject.map(Stmt::Expr));
                for case in children(node) {
                    let test = match case.kind() {
                        "expression_case" => self.other(case, self.exprs(case.child_by_field_name("value"))),
                        "default_case" => self.plain(case),
                        _ => continue,
                    };
                    out.push(Stmt::If { test, body: self.statement_list(case), other: Vec::new() });
                }
            }
            "type_switch_statement" => self.type_switch(node, out),
            "select_statement" => {
                for case in children(node) {
                    let mut body = Vec::new();
                    if let Some(c) = case.child_by_field_name("communication") {
                        match c.kind() {
                            "receive_statement" => {
                                let left = self.exprs(c.child_by_field_name("left"));
                                let right: Vec<Expr> = c.child_by_field_name("right").map(|r| self.expr(r)).into_iter().collect();
                                match left.is_empty() {
                                    true => body.extend(right.into_iter().map(Stmt::Expr)),
                                    false => self.assign(left, right, Some(name_expr(DECLARES, self.line(c))), &mut body),
                                }
                            }
                            _ => self.statement(c, &mut body),
                        }
                    }
                    body.extend(self.statement_list(case));
                    out.push(Stmt::If { test: self.plain(case), body, other: Vec::new() });
                }
            }
            "return_statement" => {
                let mut values = children(node).into_iter().flat_map(|l| self.exprs(Some(l))).collect::<Vec<_>>();
                let value = match values.len() {
                    0 => None,
                    1 => values.pop(),
                    _ => Some(Expr { line, kind: ExprKind::Tuple(values) }),
                };
                out.push(Stmt::Return(value, line));
            }
            "break_statement" | "continue_statement" | "fallthrough_statement" | "goto_statement" => out.push(Stmt::Jump),
            "empty_statement" | "comment" | "package_clause" | "import_declaration" => {}
            _ => {
                let e = self.expr(node);
                out.push(Stmt::Expr(e));
            }
        }
    }

    fn for_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let mut body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
        let head = children(node).into_iter().find(|c| c.kind() != "block");
        match head.map(|h| (h, h.kind())) {
            Some((h, "range_clause")) => {
                let targets = self.exprs(h.child_by_field_name("left"));
                let over = h.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(h));
                let line = over.line;
                let over = Expr { line, kind: ExprKind::Call(Box::new(name_expr("range!", line)), vec![arg(over)]) };
                let target = Expr { line: self.line(h), kind: ExprKind::Tuple(targets) };
                out.push(Stmt::For { target, over, body, other: Vec::new() });
            }
            Some((h, "for_clause")) => {
                if let Some(init) = h.child_by_field_name("initializer") {
                    self.statement(init, out);
                }
                if let Some(update) = h.child_by_field_name("update") {
                    self.statement(update, &mut body);
                }
                let test = h.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(h));
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            Some((h, _)) => out.push(Stmt::While { test: self.expr(h), body, other: Vec::new() }),
            None => out.push(Stmt::While { test: self.plain(node), body, other: Vec::new() }),
        }
    }

    /// `switch v := x.(type) { case *Ship: ... }`: in a case of one type, `v` is of that type.
    fn type_switch(&self, node: Node, out: &mut Vec<Stmt>) {
        if let Some(init) = node.child_by_field_name("initializer") {
            self.statement(init, out);
        }
        let value = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
        let alias = node.child_by_field_name("alias").and_then(|a| children(a).into_iter().next()).map(|a| self.text(a));
        match &alias {
            Some(name) => {
                let declares = Some(name_expr(DECLARES, value.line));
                out.push(Stmt::Assign { targets: vec![name_expr(name, value.line)], hint: declares, value: Some(value) });
            }
            None => out.push(Stmt::Expr(value)),
        }
        for case in children(node) {
            let line = self.line(case);
            let test = match case.kind() {
                "type_case" => {
                    let types: Vec<Node> = field(case, "type").into_iter().filter(|t| t.kind() != ",").collect();
                    let hints: Vec<Expr> = types.iter().filter(|t| t.kind() != "nil").map(|t| self.hint(*t)).collect();
                    match (&alias, &hints[..], types.len()) {
                        (Some(name), [one], 1) => {
                            let isinstance = name_expr("isinstance", line);
                            let args = vec![arg(name_expr(name, line)), arg(one.clone())];
                            Expr { line, kind: ExprKind::Call(Box::new(isinstance), args) }
                        }
                        _ => Expr { line, kind: ExprKind::Other(hints) },
                    }
                }
                "default_case" => self.plain(case),
                _ => continue,
            };
            out.push(Stmt::If { test, body: self.statement_list(case), other: Vec::new() });
        }
    }

    // ---------- expressions ----------

    fn args(&self, list: Option<Node>) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in list.map(children).unwrap_or_default() {
            let value = match a.kind() {
                "variadic_argument" => children(a).into_iter().next().map(|e| self.expr(e)).unwrap_or(self.plain(a)),
                kind if is_type(kind) => self.hint(a),
                _ => self.expr(a),
            };
            out.push(arg(value));
        }
        out
    }

    /// The values in `{...}`. A key that is a plain name is a field: it names no variable.
    fn literal(&self, body: Option<Node>, fields: bool) -> Vec<Arg> {
        let mut out = Vec::new();
        for e in body.map(children).unwrap_or_default() {
            match e.kind() {
                "keyed_element" => {
                    let key = e.child_by_field_name("key");
                    let value = e.child_by_field_name("value").map(|v| self.element(v)).unwrap_or(self.plain(e));
                    let key_name = key.and_then(|k| children(k).into_iter().next()).filter(|k| k.kind() == "identifier");
                    match (fields, key_name) {
                        (true, Some(k)) => out.push(Arg { name: Some(self.text(k)), spread: false, value }),
                        _ => {
                            let key = key.map(|k| self.element(k)).unwrap_or(self.plain(e));
                            out.push(arg(self.other(e, vec![key, value])));
                        }
                    }
                }
                _ => out.push(arg(self.element(e))),
            }
        }
        out
    }

    fn element(&self, node: Node) -> Expr {
        match node.kind() {
            "literal_element" => children(node).into_iter().next().map(|e| self.element(e)).unwrap_or(self.plain(node)),
            // `{...}` without its type, as in `[]Ship{{Name: "a"}}`
            "literal_value" => {
                let parts = self.literal(Some(node), true).into_iter().map(|a| a.value).collect();
                self.other(node, parts)
            }
            _ => self.expr(node),
        }
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" | "type_identifier" | "field_identifier" | "package_identifier" => Name(self.text(node)),
            "true" | "false" | "iota" | "float_literal" | "imaginary_literal" | "rune_literal" => Plain,
            "nil" => Nothing,
            "int_literal" => match self.text(node).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "interpreted_string_literal" | "raw_string_literal" => {
                let text = self.text(node);
                Text(text.get(1..text.len().saturating_sub(1)).unwrap_or_default().to_string())
            }
            "selector_expression" => {
                let base = node.child_by_field_name("operand").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let Some(name) = node.child_by_field_name("field") else { return base };
                return Expr { line: self.line(name), kind: Attr(Box::new(base), self.text(name)) };
            }
            "call_expression" => return self.call(node),
            "composite_literal" => {
                let ty = node.child_by_field_name("type");
                let body = node.child_by_field_name("body");
                match ty.map(|t| (t, t.kind())) {
                    Some((t, "type_identifier" | "qualified_type" | "generic_type")) => {
                        let class = match t.kind() {
                            "generic_type" => t.child_by_field_name("type").map(|b| self.hint(b)).unwrap_or(self.plain(t)),
                            _ => self.hint(t),
                        };
                        let (fields, items): (Vec<Arg>, Vec<Arg>) = self.literal(body, true).into_iter().partition(|a| a.name.is_some());
                        let made = Expr { line: class.line, kind: Call(Box::new(class), items) };
                        return match fields.is_empty() {
                            true => made,
                            false => Expr { line: made.line, kind: Init(Box::new(made), fields) },
                        };
                    }
                    Some((t, "map_type")) => {
                        let pairs = self.literal(body, false).into_iter().map(|a| (None, a.value)).collect();
                        let dict = Expr { line, kind: Dict(pairs) };
                        Cast(Box::new(dict), Box::new(self.hint(t)))
                    }
                    Some((t, "slice_type" | "array_type" | "implicit_length_array_type")) => {
                        let items = self.literal(body, false).into_iter().map(|a| a.value).collect();
                        Cast(Box::new(Expr { line, kind: List(items) }), Box::new(self.hint(t)))
                    }
                    _ => Other(self.literal(body, true).into_iter().map(|a| a.value).collect()),
                }
            }
            "func_literal" => Func(Box::new(self.function(node, None))),
            "index_expression" => {
                let base = node.child_by_field_name("operand").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let index = node.child_by_field_name("index").map(|i| self.expr(i)).unwrap_or(self.plain(node));
                Index(Box::new(base), vec![index])
            }
            "slice_expression" => {
                let base = node.child_by_field_name("operand").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let parts = ["start", "end", "capacity"].iter().filter_map(|f| node.child_by_field_name(f)).map(|e| self.expr(e)).collect();
                Index(Box::new(base), vec![Expr { line, kind: Slice(parts) }])
            }
            "type_assertion_expression" | "type_conversion_expression" => {
                let value = node.child_by_field_name("operand").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let ty = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Cast(Box::new(value), Box::new(ty))
            }
            "type_instantiation_expression" => {
                return node.child_by_field_name("type").map(|t| self.expr(t)).unwrap_or(self.plain(node));
            }
            "unary_expression" => {
                let operand = node.child_by_field_name("operand").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                match op.as_str() {
                    // A pointer is the value it points to.
                    "&" | "*" => return operand,
                    "<-" => Index(Box::new(operand), vec![self.plain(node)]),
                    _ => Other(vec![operand]),
                }
            }
            "binary_expression" => {
                let left = node.child_by_field_name("left").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let right = node.child_by_field_name("right").map(|o| self.expr(o)).unwrap_or(self.plain(node));
                let op = match node.child_by_field_name("operator").map(|o| self.text(o)).as_deref() {
                    Some("&&") => "and".to_string(),
                    Some("||") => "or".to_string(),
                    other => other.unwrap_or_default().to_string(),
                };
                Binary(op, Box::new(left), Box::new(right))
            }
            "parenthesized_expression" => {
                return children(node).into_iter().next().map(|e| self.expr(e)).unwrap_or(self.plain(node));
            }
            kind if is_type(kind) => return self.hint(node),
            _ => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    fn call(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let function = node.child_by_field_name("function");
        let list = node.child_by_field_name("arguments");
        let mut args = self.args(list);
        let builtin = function.filter(|f| f.kind() == "identifier").map(|f| self.text(f));
        // `new(Ship)` and `make([]Ship, n)` make a value of the type.
        if let Some("new" | "make") = builtin.as_deref()
            && !args.is_empty()
        {
            let ty = args.remove(0).value;
            let rest = args.into_iter().map(|a| a.value).collect();
            let line = function.map_or(line, |f| self.line(f));
            return Expr { line, kind: Cast(Box::new(Expr { line, kind: Other(rest) }), Box::new(ty)) };
        }
        let callee = function.map(|f| self.expr(f)).unwrap_or(self.plain(node));
        Expr { line: callee.line, kind: Call(Box::new(callee), args) }
    }
}

fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "slice_type" | "array_type" | "implicit_length_array_type" | "map_type" | "channel_type" | "pointer_type"
            | "function_type" | "struct_type" | "interface_type" | "qualified_type" | "generic_type" | "parenthesized_type"
            | "negated_type" | "type_identifier"
    )
}

/// The name a type ends in, as `Ship` in `pkg.Ship` or `Set[T]`
fn last_name(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Attr(_, n) => Some(n.clone()),
        ExprKind::Index(base, _) => last_name(base),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ok(source: &str) -> Module {
        let m = read(source, "example.com/harbor/dock").unwrap();
        assert!(!m.has_errors, "{source}");
        m
    }

    fn class<'m>(m: &'m Module, name: &str) -> &'m Class {
        m.body.iter().find_map(|s| match s {
            Stmt::Class(c) if c.name == name => Some(c),
            _ => None,
        }).unwrap()
    }

    #[test]
    fn packages_imports_and_types() {
        let m = read_ok(
            r#"package dock

import (
	"fmt"
	tide "example.com/harbor/tide/v2"
	. "example.com/harbor/knots"
	_ "example.com/harbor/side"
)

type Crane struct {
	*Winch
	Name string
	load []*Cargo
}

type Lifter interface {
	Lift(c *Cargo) (int, error)
	fmt.Stringer
}

type Alias = Crane

func (c *Crane) Lift(cargo *Cargo) (int, error) { return 0, nil }
func (h *Hull) Seal() {}
"#,
        );
        assert_eq!(m.package, Some(("example.com/harbor/dock".to_string(), "dock".to_string())));
        assert!(matches!(&m.body[0], Stmt::From { dotted, all: true, .. } if dotted == "example.com/harbor/dock"));
        assert!(matches!(&m.body[1], Stmt::Import { dotted, known_as: None, .. } if dotted == "fmt"));
        assert!(matches!(&m.body[2], Stmt::Import { known_as: Some(n), .. } if n == "tide"));
        assert!(matches!(&m.body[3], Stmt::From { dotted, all: true, .. } if dotted == "example.com/harbor/knots"));
        let crane = class(&m, "Crane");
        assert_eq!(crane.bases.len(), 1);
        assert_eq!(crane.body.len(), 4, "the embedded field, two fields and a method");
        assert!(matches!(&crane.body[3], Stmt::Function(f) if f.name == "Lift" && f.params[0].name == "c"));
        let lifter = class(&m, "Lifter");
        assert_eq!(lifter.bases.len(), 1);
        // The methods of a type declared elsewhere make a part that names nothing.
        let hull = class(&m, "Hull");
        assert!(hull.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "methods")));
        let names: Vec<&str> = m.spaces.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(names, ["Crane", "Lifter", "Alias"]);
        assert_eq!(guess_name("gopkg.in/yaml.v3"), "yaml");
        assert_eq!(guess_name("github.com/hashicorp/go-hclog"), "hclog");
        assert_eq!(guess_name("example.com/harbor/tide/v2"), "tide");
    }

    #[test]
    fn statements_and_expressions() {
        let m = read_ok(
            r#"package dock_test

func Load[T any](items []T, by map[string]*Crane) (n int, err error) {
	c, err := NewCrane()
	w := &Winch{Rope: 3, Hook: hook}
	for i, item := range items {
		c.Lift(item, i)
	}
	switch v := any(w).(type) {
	case *Crane:
		v.Lift(nil)
	case int, string:
	}
	if x, ok := by["a"]; ok && x != nil {
		x.Lift(nil)
	}
	go func() { defer w.Close() }()
	p := new(Crane)
	q := &Rope{Length: new(3.5)}
	return len(items), nil
}
"#,
        );
        assert_eq!(m.package.as_ref().unwrap().0, "example.com/harbor/dock_test");
        let Stmt::Function(f) = &m.body[1] else { panic!() };
        assert!(matches!(&f.returns, Some(Expr { kind: ExprKind::Index(..), .. })));
        // Named results, then `c, err := NewCrane()`
        assert!(matches!(&f.body[2], Stmt::Assign { targets, .. } if matches!(targets[0].kind, ExprKind::Tuple(_))));
        assert!(matches!(&f.body[3], Stmt::Assign { value: Some(Expr { kind: ExprKind::Init(_, args), .. }), .. } if args[0].name.as_deref() == Some("Rope")));
        assert!(matches!(&f.body[4], Stmt::For { over: Expr { kind: ExprKind::Call(..), .. }, .. }));
        assert!(matches!(&f.body[6], Stmt::If { test: Expr { kind: ExprKind::Call(..), .. }, .. }));
        assert!(matches!(&f.body[7], Stmt::If { test: Expr { kind: ExprKind::Other(_), .. }, .. }));
        // `x, ok := by["a"]` gives `x` the value.
        assert!(matches!(&f.body[8], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "x")));
        // `new(Crane)` makes a Crane, and Go 1.26's `new(3.5)` is read without an error.
        assert!(matches!(&f.body[12], Stmt::Assign { value: Some(Expr { kind: ExprKind::Cast(..), .. }), .. }));
    }
}
