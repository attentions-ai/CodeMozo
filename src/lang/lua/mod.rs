//! Reads Lua with tree-sitter.
//!
//! Lua has no classes and no import of names: a file runs and gives one value, and a table holds
//! functions. The reader writes what the code means:
//! - `require("a.b")` gives what the file `a/b.lua` returns ([`Modules::Lua`]): `local Boat =
//!   require("a.b")` imports the name `default` of that file as `Boat`, and the `return` at the end of
//!   a file gives that name. A file that returns a table written in place passes on its keys instead;
//! - a table of the file that gets functions or fields, as `function Boat:weigh()` or `Boat.size = 1`,
//!   is a class. `function Boat:weigh()` is a method, whose first parameter `self` is the object, and
//!   `function Boat.new()` a function of the class itself, marked `staticmethod`;
//! - `setmetatable(t, Boat)` and `setmetatable(t, { __index = Boat })` give `t` as an object of `Boat`.
//!   A table made that way, which then gets functions, is a class whose parent is `Boat`;
//! - a class has the fields that its functions set on an object they make, and the keys of a table
//!   that becomes its object. What its methods set on `self` the linker finds itself;
//! - the annotations of the Lua language server give types: `---@param`, `---@return` and `---@type`,
//!   and `---@class` and `---@field` for a class.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use anyhow::{Context as _, Result};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use tree_sitter::{Node, Parser};
use super::{Modules, Spec, one};

pub static SPEC: Spec = Spec {
    name: "Lua",
    claims: |name| super::ends(name, &[".lua"]),
    // A larger file is made by a tool, or is data.
    skip: |_, file| super::large(file),
    read: |source, _| one(read(source)),
    mark: "  -- ",
    builtin: |name| BUILTINS.contains(&name),
    modules: Modules::Lua,
    loose_fields: true,
    declares: true,
    settings: &["os.getenv"],
    ..Spec::DEFAULT
};

/// Names that Lua itself gives every file
const BUILTINS: &[&str] = &[
    "assert", "collectgarbage", "dofile", "error", "getmetatable", "ipairs", "load", "loadfile", "loadstring", "next", "pairs",
    "pcall", "print", "rawequal", "rawget", "rawlen", "rawset", "require", "select", "setmetatable", "getfenv", "setfenv",
    "tonumber", "tostring", "type", "unpack", "xpcall", "module", "_G", "_ENV", "_VERSION", "arg", "coroutine", "debug", "io",
    "math", "os", "package", "string", "table", "utf8", "bit", "bit32", "jit",
];

/// The name of what a file returns, which `require` gives
const DEFAULT: &str = "default";

/// The types of the annotations that are no class of the code
const PLAIN_TYPES: &[&str] = &[
    "string", "number", "integer", "boolean", "table", "function", "nil", "any", "unknown", "thread", "userdata",
    "lightuserdata", "self", "true", "false", "void",
];

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_lua::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let mut reader = Reader { source, own_assert: false, classes: HashMap::new(), noted: RefCell::default(), owner: RefCell::default() };
    reader.classes = reader.class_names(root);
    reader.own_assert = reader.sets(root, "assert");
    let mut body = reader.block(root);
    classes(&mut body, &reader.noted.borrow());
    let exports = value(&mut body);
    Ok(Module {
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        ..Module::default()
    })
}

/// An annotation of the Lua language server, as `---@param boat Boat`
#[derive(Debug, Clone)]
enum Note {
    Param(String, Option<Expr>),
    Return(Option<Expr>),
    Type(Option<Expr>),
    /// `---@class Boat : Hull`: its parents
    Class(Vec<Expr>),
    /// `---@field name string`
    Field(String, Option<Expr>, Line),
}

/// What the annotations say of a table that is a class
#[derive(Debug, Default)]
struct Noted {
    bases: Vec<Expr>,
    fields: Vec<(String, Option<Expr>, Line)>,
}

struct Reader<'s> {
    source: &'s str,
    /// Whether the file sets its own `assert`, as `local assert = require("luassert.assert")`
    own_assert: bool,
    /// The tables that a `---@class` names otherwise, as `harbor.Boat` for `Boat`
    classes: HashMap<String, String>,
    /// What the annotations say of each table that they name a class
    noted: RefCell<HashMap<String, Noted>>,
    /// The table whose method is being read, which `setmetatable(o, self)` makes `o` an object of
    owner: RefCell<Option<String>>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| n.kind() != "comment").collect()
}

fn fields<'t>(node: Node<'t>, name: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(name, &mut cursor).collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

/// `a.b.C` as a name and its attributes
fn dotted(name: &str, line: Line) -> Expr {
    let mut parts = name.split('.');
    let first = name_expr(parts.next().unwrap_or(name), line);
    parts.fold(first, |e, part| Expr { line, kind: ExprKind::Attr(Box::new(e), part.to_string()) })
}

/// A name of this file that another name of it stands for, as what the file returns
fn own(name: &str, known_as: &str, line: Line) -> Stmt {
    Stmt::From {
        dotted: String::new(),
        up: 0,
        names: vec![Imported { name: name.into(), known_as: known_as.into(), line }],
        all: false,
        line,
    }
}

fn param(name: &str, line: Line, hint: Option<Expr>) -> Param {
    Param { name: name.to_string(), line, hint, default: None, spread: false }
}

/// The first word of an annotation, and the rest
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (&text[..end], &text[end..])
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].to_string()
    }

    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1
    }

    // ---------- annotations ----------

    /// The tables that a `---@class` above them names otherwise
    fn class_names(&self, root: Node) -> HashMap<String, String> {
        let mut names = HashMap::new();
        let mut class: Option<String> = None;
        let mut cursor = root.walk();
        for child in root.named_children(&mut cursor) {
            if child.kind() == "comment" {
                let text = self.text(child);
                if let Some(rest) = text.strip_prefix("---").map(str::trim_start).and_then(|t| t.strip_prefix("@class")) {
                    class = Some(class_name(rest).to_string());
                }
                continue;
            }
            if let Some(name) = class.take()
                && let Some(table) = self.declared_name(child)
                && name != table
            {
                names.insert(name, table);
            }
        }
        names
    }

    /// The one name that a statement sets, as `Boat` in `local Boat = {}`
    fn declared_name(&self, node: Node) -> Option<String> {
        let node = match node.kind() {
            "variable_declaration" => children(node).into_iter().next()?,
            _ => node,
        };
        let list = match node.kind() {
            "assignment_statement" => children(node).into_iter().find(|n| n.kind() == "variable_list")?,
            "variable_list" => node,
            _ => return None,
        };
        match &fields(list, "name")[..] {
            [one] if one.kind() == "identifier" => Some(self.text(*one)),
            _ => None,
        }
    }

    fn note(&self, node: Node) -> Option<Note> {
        let text = self.text(node);
        let rest = text.strip_prefix("---")?.trim_start().strip_prefix('@')?;
        let line = self.line(node);
        let (tag, rest) = word(rest);
        match tag {
            "param" => {
                let (name, rest) = word(rest);
                Some(Note::Param(name.trim_end_matches('?').to_string(), self.type_hint(rest, line)))
            }
            "return" => Some(Note::Return(self.type_hint(rest, line))),
            "type" => Some(Note::Type(self.type_hint(rest, line))),
            "class" => {
                let name = class_name(rest);
                let after = rest.trim_start();
                let after = after.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(after, |(_, r)| r).trim_start();
                let parents = after[name.len().min(after.len())..].trim_start();
                let bases = match parents.strip_prefix(':') {
                    Some(list) => list.split(',').filter_map(|p| self.type_hint(p, line)).collect(),
                    None => Vec::new(),
                };
                Some(Note::Class(bases))
            }
            "field" => {
                let (first, rest) = word(rest);
                let (name, rest) = match first {
                    "public" | "private" | "protected" | "package" => word(rest),
                    _ => (first, rest),
                };
                Some(Note::Field(name.trim_end_matches('?').to_string(), self.type_hint(rest, line), line))
            }
            _ => None,
        }
    }

    /// The class that an annotation's type names, as `Boat` in `Boat?` or `Boat|nil`. A list, a
    /// table, a function or a choice of two classes names none.
    fn type_hint(&self, text: &str, line: Line) -> Option<Expr> {
        let mut rest = text.trim_start();
        let mut found: Option<&str> = None;
        loop {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(rest.len());
            let name = &rest[..end];
            if name.is_empty() {
                return None;
            }
            let after = &rest[end..];
            let after = after.strip_prefix('?').unwrap_or(after);
            if after.starts_with("[]") || after.starts_with('<') || after.starts_with('(') {
                return None;
            }
            if name != "nil" {
                if found.is_some_and(|f| f != name) {
                    return None;
                }
                found = Some(name);
            }
            match after.trim_start().strip_prefix('|') {
                Some(more) => rest = more.trim_start(),
                None => break,
            }
        }
        let name = found?;
        if PLAIN_TYPES.contains(&name) {
            return None;
        }
        Some(dotted(self.classes.get(name).map_or(name, String::as_str), line))
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        self.block_with(node, Vec::new())
    }

    /// The statements of a block, the first with the annotations above it
    fn block_with(&self, node: Node, mut notes: Vec<Note>) -> Vec<Stmt> {
        let mut out = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "comment" {
                notes.extend(self.note(child));
                continue;
            }
            let above = std::mem::take(&mut notes);
            self.statement(child, &above, &mut out);
        }
        out
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        let Some(body) = node.child_by_field_name(name) else { return Vec::new() };
        // The annotations above the first statement are in the node around the block.
        let mut notes = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.id() == body.id() {
                break;
            }
            match child.kind() {
                "comment" => notes.extend(self.note(child)),
                _ => notes.clear(),
            }
        }
        self.block_with(body, notes)
    }

    fn statement(&self, node: Node, notes: &[Note], out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            // `local a, b = x, y`, or `local a` with no value
            "variable_declaration" => {
                let Some(first) = children(node).into_iter().next() else { return };
                let (targets, values) = match first.kind() {
                    "assignment_statement" => self.sides(first),
                    _ => (fields(first, "name").into_iter().map(|n| self.expr(n)).collect(), Vec::new()),
                };
                self.note_class(&targets, notes);
                self.assign(targets, values, true, notes, out);
            }
            "assignment_statement" => {
                let (targets, values) = self.sides(node);
                self.note_class(&targets, notes);
                self.assign(targets, values, false, notes, out);
            }
            "function_declaration" => self.function_declaration(node, notes, out),
            "function_call" => out.push(self.call_statement(node)),
            "return_statement" => {
                let values: Vec<Expr> = children(node)
                    .into_iter()
                    .filter(|n| n.kind() == "expression_list")
                    .flat_map(children)
                    .map(|n| self.expr(n))
                    .collect();
                out.push(Stmt::Return(several(values, line), line));
            }
            "if_statement" => {
                let mut other = Vec::new();
                for part in fields(node, "alternative").into_iter().rev() {
                    match part.kind() {
                        "else_statement" => other = self.field_block(part, "body"),
                        _ => {
                            other = vec![Stmt::If {
                                test: self.field(part, "condition"),
                                body: self.field_block(part, "consequence"),
                                other,
                            }]
                        }
                    }
                }
                out.push(Stmt::If { test: self.field(node, "condition"), body: self.field_block(node, "consequence"), other });
            }
            "while_statement" | "repeat_statement" => out.push(Stmt::While {
                test: self.field(node, "condition"),
                body: self.field_block(node, "body"),
                other: Vec::new(),
            }),
            "for_statement" => {
                let Some(clause) = node.child_by_field_name("clause") else { return };
                let plain = || Expr { line, kind: ExprKind::Plain };
                let (target, over) = match clause.kind() {
                    "for_numeric_clause" => {
                        let parts = ["start", "end", "step"].iter().filter_map(|f| clause.child_by_field_name(f));
                        (self.field(clause, "name"), Expr { line, kind: ExprKind::Other(parts.map(|n| self.expr(n)).collect()) })
                    }
                    _ => {
                        let (targets, values) = self.sides(clause);
                        let values = values.into_iter().map(|n| self.expr(n)).collect();
                        (several(targets, line).unwrap_or_else(plain), several(values, line).unwrap_or_else(plain))
                    }
                };
                out.push(Stmt::For { target, over, body: self.field_block(node, "body"), other: Vec::new() });
            }
            "do_statement" => out.extend(self.field_block(node, "body")),
            "break_statement" => out.push(Stmt::Jump),
            "goto_statement" | "label_statement" | "empty_statement" | "hash_bang_line" => {}
            // Broken syntax: read what can be read inside it.
            "ERROR" => {
                for child in children(node) {
                    self.statement(child, &[], out);
                }
            }
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// Whether the code sets this name anywhere: a local, a parameter, a loop variable, a function
    /// or a global
    fn sets(&self, node: Node, name: &str) -> bool {
        let named = |n: Node| n.kind() == "identifier" && self.text(n) == name;
        let here = match node.kind() {
            "variable_list" => node.children_by_field_name("name", &mut node.walk()).any(named),
            "parameters" => children(node).into_iter().any(named),
            "function_declaration" => node.child_by_field_name("name").is_some_and(named),
            "for_numeric_clause" => node.child_by_field_name("name").is_some_and(named),
            _ => false,
        };
        let mut cursor = node.walk();
        let found = here || node.named_children(&mut cursor).any(|c| self.sets(c, name));
        found
    }

    /// Whether an expression reads one of these names
    fn mentions(&self, node: Node, names: &HashSet<&str>) -> bool {
        if node.kind() == "identifier" {
            return names.contains(self.text(node).as_str());
        }
        let mut cursor = node.walk();
        let found = node.named_children(&mut cursor).any(|c| self.mentions(c, names));
        found
    }

    /// The names and the values of an assignment
    fn sides<'t>(&self, node: Node<'t>) -> (Vec<Expr>, Vec<Node<'t>>) {
        let mut targets = Vec::new();
        let mut values = Vec::new();
        for part in children(node) {
            match part.kind() {
                "variable_list" => targets = fields(part, "name").into_iter().map(|n| self.expr(n)).collect(),
                "expression_list" => values = children(part),
                _ => {}
            }
        }
        (targets, values)
    }

    /// Keeps what `---@class` and `---@field` say of the table that a statement makes
    fn note_class(&self, targets: &[Expr], notes: &[Note]) {
        let [Expr { kind: ExprKind::Name(name), .. }] = targets else { return };
        if !notes.iter().any(|n| matches!(n, Note::Class(_))) {
            return;
        }
        let mut noted = self.noted.borrow_mut();
        let entry = noted.entry(name.clone()).or_default();
        for note in notes {
            match note {
                Note::Class(bases) => entry.bases.extend(bases.iter().cloned()),
                Note::Field(name, hint, line) => entry.fields.push((name.clone(), hint.clone(), *line)),
                _ => {}
            }
        }
    }

    fn assign(&self, targets: Vec<Expr>, values: Vec<Node>, local: bool, notes: &[Note], out: &mut Vec<Stmt>) {
        // `local util, parse = {}, {}` gives each name its value, unless a value reads one of the
        // names, as `a, b = b, a`, where all values are read before any name is set.
        if targets.len() > 1 && targets.len() == values.len() {
            let names: HashSet<&str> = targets.iter().filter_map(|t| if let ExprKind::Name(n) = &t.kind { Some(n.as_str()) } else { None }).collect();
            if !values.iter().any(|v| self.mentions(*v, &names)) {
                for (target, value) in targets.into_iter().zip(values) {
                    self.assign(vec![target], vec![value], local, &[], out);
                }
                return;
            }
        }
        let line = targets.first().map_or(0, |t| t.line);
        if let ([target], [value]) = (&targets[..], &values[..]) {
            // `local Boat = require("wharf.boat")`: what that file returns
            if let ExprKind::Name(name) = &target.kind
                && let Some(spec) = self.required(*value)
            {
                let names = vec![Imported { name: DEFAULT.into(), known_as: name.clone(), line }];
                out.push(Stmt::From { dotted: spec, up: 0, names, all: false, line });
                return;
            }
            // `local pull = function(n) ... end` is `local function pull(n)`, and `Boat.knots =
            // function(speed) ... end` a function of the class `Boat`.
            if value.kind() == "function_definition" {
                match &target.kind {
                    ExprKind::Name(name) => {
                        out.push(Stmt::Function(self.function(*value, name, notes, None, false)));
                        return;
                    }
                    ExprKind::Attr(owner, name) => {
                        let owner = match &owner.kind {
                            ExprKind::Name(o) => Some(o.as_str()),
                            _ => None,
                        };
                        let f = self.function(*value, name, notes, owner, false);
                        let value = Expr { line, kind: ExprKind::Func(Box::new(f)) };
                        out.push(Stmt::Assign { targets, hint: None, value: Some(value) });
                        return;
                    }
                    _ => {}
                }
            }
        }
        let typed = notes.iter().find_map(|n| match n {
            Note::Type(t) => t.clone(),
            _ => None,
        });
        let hint = typed.or_else(|| local.then(|| name_expr(DECLARES, line)));
        let values = values.into_iter().map(|n| self.expr(n)).collect();
        let Some(target) = several(targets, line) else { return };
        out.push(Stmt::Assign { targets: vec![target], hint, value: several(values, line) });
    }

    fn function_declaration(&self, node: Node, notes: &[Note], out: &mut Vec<Stmt>) {
        let Some(name) = node.child_by_field_name("name") else { return };
        let line = self.line(node);
        match name.kind() {
            "dot_index_expression" | "method_index_expression" => {
                let colon = name.kind() == "method_index_expression";
                let Some(table) = name.child_by_field_name("table") else { return };
                let Some(member) = name.child_by_field_name(if colon { "method" } else { "field" }) else { return };
                let member = self.text(member);
                let owner = (table.kind() == "identifier").then(|| self.text(table));
                let f = self.function(node, &member, notes, owner.as_deref(), colon);
                let target = Expr { line: self.line(name), kind: ExprKind::Attr(Box::new(self.expr(table)), member) };
                let value = Expr { line, kind: ExprKind::Func(Box::new(f)) };
                out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) });
            }
            _ => out.push(Stmt::Function(self.function(node, &self.text(name), notes, None, false))),
        }
    }

    /// A function. `owner` is the table it is written on, as `Boat` in `function Boat:weigh()`, and
    /// `colon` whether it is written with `:`, which gives it `self`.
    fn function(&self, node: Node, name: &str, notes: &[Note], owner: Option<&str>, colon: bool) -> Function {
        let line = self.line(node);
        let mut params: Vec<Param> = node
            .child_by_field_name("parameters")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .map(|p| match p.kind() {
                "vararg_expression" => Param { spread: true, ..param("...", self.line(p), None) },
                _ => {
                    let name = self.text(p);
                    let hint = notes.iter().find_map(|n| match n {
                        Note::Param(n, hint) if *n == name => hint.clone(),
                        _ => None,
                    });
                    param(&name, self.line(p), hint)
                }
            })
            .collect();
        if colon {
            params.insert(0, param("self", line, None));
        }
        let method = colon || params.first().is_some_and(|p| p.name == "self");
        let decorators = match owner {
            Some(_) if !method => vec![name_expr("staticmethod", 0)],
            _ => Vec::new(),
        };
        let inside = match owner {
            Some(o) if method => Some(o.to_string()),
            _ => self.owner.borrow().clone(),
        };
        let before = self.owner.replace(inside);
        let mut body = self.field_block(node, "body");
        self.owner.replace(before);
        local_classes(&mut body);
        Function {
            name: name.to_string(),
            line,
            end: node.end_position().row as Line + 1,
            params,
            returns: notes.iter().find_map(|n| match n {
                Note::Return(hint) => hint.clone(),
                _ => None,
            }),
            decorators,
            body,
            doc: None,
        }
    }

    /// `setmetatable(o, Boat)` on its own gives `o` its metatable, as `o = setmetatable(o, Boat)`.
    fn call_statement(&self, node: Node) -> Stmt {
        let call = self.expr(node);
        if let ExprKind::Cast(object, _) = &call.kind
            && let ExprKind::Name(_) = &object.kind
        {
            return Stmt::Assign { targets: vec![(**object).clone()], hint: None, value: Some(call) };
        }
        Stmt::Expr(call)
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

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let mut line = self.line(node);
        let kind = match node.kind() {
            "identifier" => Name(self.text(node)),
            "nil" => Nothing,
            "true" | "false" | "vararg_expression" => Plain,
            "number" => self.text(node).parse().map(Int).unwrap_or(Plain),
            "string" => Text(self.string(node)),
            "dot_index_expression" | "method_index_expression" => {
                let part = if node.kind() == "dot_index_expression" { "field" } else { "method" };
                match (node.child_by_field_name("table"), node.child_by_field_name(part)) {
                    (Some(table), Some(name)) => {
                        line = self.line(name);
                        Attr(Box::new(self.expr(table)), self.text(name))
                    }
                    _ => Other(self.exprs(node)),
                }
            }
            "bracket_index_expression" => Index(Box::new(self.field(node, "table")), vec![self.field(node, "field")]),
            "function_call" => {
                let function = self.field(node, "name");
                line = function.line;
                return Expr { line, kind: self.call(node, function) };
            }
            "function_definition" => Func(Box::new(self.function(node, "", &[], None, false))),
            "parenthesized_expression" => match children(node)[..] {
                [one] => return self.expr(one),
                _ => Other(self.exprs(node)),
            },
            "binary_expression" => {
                let op = node.child_by_field_name("operator").map(|n| self.text(n)).unwrap_or_default();
                Binary(op, Box::new(self.field(node, "left")), Box::new(self.field(node, "right")))
            }
            "table_constructor" => self.table(node),
            _ => Other(self.exprs(node)),
        };
        Expr { line, kind }
    }

    fn string(&self, node: Node) -> String {
        node.child_by_field_name("content").map(|c| self.text(c)).unwrap_or_default()
    }

    /// The module that `require("a.b")` names
    fn required(&self, node: Node) -> Option<String> {
        if node.kind() != "function_call" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let args = node.child_by_field_name("arguments").map(children).unwrap_or_default();
        match &args[..] {
            [arg] if self.text(name) == "require" && arg.kind() == "string" => Some(self.string(*arg)).filter(|s| !s.is_empty()),
            _ => None,
        }
    }

    fn call(&self, node: Node, function: Expr) -> ExprKind {
        if let Some(spec) = self.required(node) {
            return ExprKind::Require(spec);
        }
        let args = node.child_by_field_name("arguments").map(children).unwrap_or_default();
        // `assert(v, message)` gives `v`. The message is read first, as the left side of `and`.
        if !self.own_assert
            && matches!(&function.kind, ExprKind::Name(n) if n == "assert")
            && let Some((value, rest)) = args.split_first()
        {
            let value = self.expr(*value);
            if rest.is_empty() {
                return value.kind;
            }
            let message = Expr { line: value.line, kind: ExprKind::Other(rest.iter().map(|a| self.expr(*a)).collect()) };
            return ExprKind::Binary("and".into(), Box::new(message), Box::new(value));
        }
        if matches!(&function.kind, ExprKind::Name(n) if n == "setmetatable")
            && let [object, meta] = args[..]
        {
            if let Some(class) = self.metatable(meta) {
                return ExprKind::Cast(Box::new(self.expr(object)), Box::new(class));
            }
            // `setmetatable(t, mt)` gives back `t`. The metatable is read first, as the left side of `and`.
            return ExprKind::Binary("and".into(), Box::new(self.expr(meta)), Box::new(self.expr(object)));
        }
        let args = args.into_iter().map(|a| Arg { name: None, spread: false, value: self.expr(a) }).collect();
        ExprKind::Call(Box::new(function), args)
    }

    /// The class whose objects have this metatable: `Boat`, or `{ __index = Boat }`. In a method,
    /// `self` is the class it is written on.
    fn metatable(&self, node: Node) -> Option<Expr> {
        let class = |n: Node| match n.kind() {
            "identifier" if self.text(n) == "self" => self.owner.borrow().as_deref().map(|o| name_expr(o, self.line(n))),
            "identifier" | "dot_index_expression" => Some(self.expr(n)),
            _ => None,
        };
        match node.kind() {
            "table_constructor" => children(node).into_iter().find_map(|f| {
                let name = f.child_by_field_name("name")?;
                (self.text(name) == "__index" && !is_bracketed(f)).then_some(())?;
                class(f.child_by_field_name("value")?)
            }),
            _ => class(node),
        }
    }

    /// A table written in place. A key with a name is text; an item without one has none.
    fn table(&self, node: Node) -> ExprKind {
        let mut pairs = Vec::new();
        for f in children(node).into_iter().filter(|f| f.kind() == "field") {
            let Some(value) = f.child_by_field_name("value") else { continue };
            let key = match f.child_by_field_name("name") {
                Some(name) if !is_bracketed(f) => {
                    let key = self.text(name);
                    let value = match value.kind() {
                        "function_definition" => {
                            Expr { line: self.line(value), kind: ExprKind::Func(Box::new(self.function(value, &key, &[], None, false))) }
                        }
                        _ => self.expr(value),
                    };
                    pairs.push((Some(Expr { line: self.line(name), kind: ExprKind::Text(key) }), value));
                    continue;
                }
                Some(name) => self.expr(name),
                None => Expr { line: self.line(value), kind: ExprKind::Plain },
            };
            pairs.push((Some(key), self.expr(value)));
        }
        ExprKind::Dict(pairs)
    }
}

/// `[key] = value`, whose key is an expression
fn is_bracketed(field: Node) -> bool {
    let mut cursor = field.walk();
    field.children(&mut cursor).any(|c| c.kind() == "[")
}

/// The name of the class that a `---@class` gives, after `(exact)`
fn class_name(rest: &str) -> &str {
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(rest, |(_, r)| r).trim_start();
    let end = rest.find(|c: char| c.is_whitespace() || c == ':').unwrap_or(rest.len());
    &rest[..end]
}

/// One expression, or a tuple of several
fn several(mut all: Vec<Expr>, line: Line) -> Option<Expr> {
    match all.len() {
        0 => None,
        1 => all.pop(),
        _ => Some(Expr { line, kind: ExprKind::Tuple(all) }),
    }
}

// ---------- classes ----------

/// Whether a value makes a table that can become a class
fn is_table(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Dict(_) => true,
        ExprKind::Cast(inner, _) => matches!(inner.kind, ExprKind::Dict(_)),
        _ => false,
    }
}

/// The names a statement gives a function or a value of a table inside the table `table`, as
/// `M.position.save = ...`
fn nested_member_of<'b>(stmt: &'b Stmt, table: &str) -> Option<(&'b str, &'b str)> {
    let Stmt::Assign { targets, value: Some(_), .. } = stmt else { return None };
    let [Expr { kind: ExprKind::Attr(owner, name), .. }] = &targets[..] else { return None };
    let ExprKind::Attr(top, inner) = &owner.kind else { return None };
    matches!(&top.kind, ExprKind::Name(n) if n == table).then_some((inner.as_str(), name.as_str()))
}

/// The functions and values of a table written in place. A function whose first parameter is not
/// `self` is one of the table itself.
fn pair_members(pairs: Vec<(Option<Expr>, Expr)>) -> Vec<Stmt> {
    let mut out = Vec::new();
    for (key, value) in pairs {
        let Some(Expr { kind: ExprKind::Text(key), line: key_line }) = key else { continue };
        out.push(match value.kind {
            ExprKind::Func(f) => Stmt::Function(Function { name: key, ..static_unless_self(*f) }),
            _ => Stmt::Assign { targets: vec![name_expr(&key, key_line)], hint: None, value: Some(value) },
        });
    }
    out
}

/// A function of a table, marked `staticmethod` unless its first parameter is `self`
fn static_unless_self(f: Function) -> Function {
    let method = f.params.first().is_some_and(|p| p.name == "self");
    let decorators = if method { Vec::new() } else { vec![name_expr("staticmethod", 0)] };
    Function { decorators, ..f }
}

/// The name a statement gives a function or a value of the table `table`, as `Boat.new = ...`
fn member_of<'b>(stmt: &'b Stmt, table: &str) -> Option<&'b str> {
    let Stmt::Assign { targets, value: Some(_), .. } = stmt else { return None };
    match &targets[..] {
        [Expr { kind: ExprKind::Attr(owner, name), .. }] if matches!(&owner.kind, ExprKind::Name(n) if n == table) => Some(name),
        _ => None,
    }
}

/// Makes a class of each table of the file that gets functions or fields, and of each other value
/// that gets functions, as what a class library makes: `local Buoy = Object("Buoy")`
fn classes(body: &mut Vec<Stmt>, noted: &HashMap<String, Noted>) {
    let mut seen = HashSet::new();
    let mut i = 0;
    while i < body.len() {
        let table = match &body[i] {
            Stmt::Assign { targets, value: Some(_), .. } => match &targets[..] {
                [Expr { kind: ExprKind::Name(name), .. }] => Some(name.clone()),
                _ => None,
            },
            _ => None,
        };
        if let Some(table) = table
            && seen.insert(table.clone())
        {
            make_class(body, i, &table, noted.get(&table));
        }
        i += 1;
    }
    let names: Vec<String> = body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c.name.clone()) } else { None }).collect();
    let mut found: HashMap<String, Vec<(String, Line)>> = HashMap::new();
    object_fields(body, &names, &mut HashMap::new(), &mut found);
    for stmt in body.iter_mut() {
        if let Stmt::Class(c) = stmt {
            let mut known: HashSet<String> = c.body.iter().flat_map(member_names).collect();
            for (name, line) in found.remove(&c.name).unwrap_or_default() {
                if known.insert(name.clone()) {
                    c.body.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint: None, value: None });
                }
            }
        }
    }
}

fn member_names(stmt: &Stmt) -> Vec<String> {
    match stmt {
        Stmt::Function(f) => vec![f.name.clone()],
        Stmt::Assign { targets, .. } => {
            targets.iter().filter_map(|t| if let ExprKind::Name(n) = &t.kind { Some(n.clone()) } else { None }).collect()
        }
        _ => Vec::new(),
    }
}

/// Makes the table that `body[at]` declares a class, with the functions and fields that the file
/// gives it at its top level, if it gets any
fn make_class(body: &mut Vec<Stmt>, at: usize, table: &str, noted: Option<&Noted>) {
    let mut bases: Vec<Expr> = noted.map(|n| n.bases.clone()).unwrap_or_default();
    let mut members: Vec<Stmt> = Vec::new();
    let mut taken: Vec<usize> = Vec::new();
    // `M.position.save = function`: a function of a table inside the class, by the index of its statement
    let mut nested: Vec<(usize, String, Stmt)> = Vec::new();
    for (i, stmt) in body.iter().enumerate().skip(at + 1) {
        if let Some((inner, name)) = nested_member_of(stmt, table)
            && let Stmt::Assign { targets, value: Some(value), .. } = stmt
        {
            let member = match &value.kind {
                ExprKind::Func(f) => Stmt::Function(Function { name: name.to_string(), ..static_unless_self((**f).clone()) }),
                _ => Stmt::Assign { targets: vec![name_expr(name, targets[0].line)], hint: None, value: Some(value.clone()) },
            };
            nested.push((i, inner.to_string(), member));
            continue;
        }
        // `setmetatable(Dinghy, { __index = Boat })`: a parent
        if let Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Cast(object, class), .. }), .. } = stmt
            && matches!(&targets[..], [Expr { kind: ExprKind::Name(n), .. }] if n == table)
            && matches!(&object.kind, ExprKind::Name(n) if n == table)
        {
            bases.push((**class).clone());
            taken.push(i);
            continue;
        }
        let Some(name) = member_of(stmt, table) else { continue };
        taken.push(i);
        if name == "__index" {
            continue;
        }
        let Stmt::Assign { targets, value: Some(value), .. } = stmt else { continue };
        let line = targets[0].line;
        members.push(match &value.kind {
            ExprKind::Func(f) => Stmt::Function(Function { name: name.to_string(), ..(**f).clone() }),
            _ => Stmt::Assign { targets: vec![name_expr(name, line)], hint: None, value: Some(value.clone()) },
        });
    }
    let Stmt::Assign { targets, value: Some(value), .. } = &body[at] else { return };
    let line = targets[0].line;
    let (pairs, parent) = match &value.kind {
        ExprKind::Dict(pairs) => (pairs.clone(), None),
        ExprKind::Cast(inner, class) => match &inner.kind {
            ExprKind::Dict(pairs) => (pairs.clone(), Some((**class).clone())),
            _ => (Vec::new(), None),
        },
        _ => (Vec::new(), None),
    };
    let has_functions = pairs.iter().any(|(_, v)| matches!(v.kind, ExprKind::Func(_)));
    let made = is_table(value);
    if !made && !members.iter().any(|m| matches!(m, Stmt::Function(_))) {
        return;
    }
    // A table written in place with named keys has those keys as fields, as `local u = { size = f }`.
    let has_keys = pairs.iter().any(|(k, _)| matches!(k, Some(Expr { kind: ExprKind::Text(_), .. })));
    if members.is_empty() && bases.is_empty() && !has_functions && !has_keys && noted.is_none() {
        return;
    }
    // The value that made it, as the call of a class library, is still read.
    let maker = (!made).then(|| Stmt::Expr(value.clone()));
    // A table made with a metatable is an object of that class, unless it gets functions of its own.
    bases.extend(parent);
    let mut inner: Vec<Stmt> = pair_members(pairs);
    for (name, hint, line) in noted.map(|n| n.fields.clone()).unwrap_or_default() {
        inner.push(Stmt::Assign { targets: vec![name_expr(&name, line)], hint, value: None });
    }
    inner.extend(members);
    // A table of the class that gets functions is a class inside it, as `M.position = {}` with
    // `M.position.save = function`.
    for stmt in inner.iter_mut() {
        let Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Dict(pairs), .. }), .. } = stmt else { continue };
        let [Expr { kind: ExprKind::Name(name), line }] = &targets[..] else { continue };
        let more: Vec<(usize, Stmt)> = nested.iter().filter(|(_, n, _)| n == name).map(|(i, _, m)| (*i, m.clone())).collect();
        let mut body = pair_members(pairs.clone());
        if !more.iter().any(|(_, m)| matches!(m, Stmt::Function(_))) && !body.iter().any(|m| matches!(m, Stmt::Function(_))) {
            continue;
        }
        taken.extend(more.iter().map(|(i, _)| *i));
        body.extend(more.into_iter().map(|(_, m)| m));
        let end = body.iter().map(stmt_end).max().unwrap_or(*line).max(*line);
        *stmt = Stmt::Class(Class { name: name.clone(), line: *line, end, bases: Vec::new(), decorators: Vec::new(), body, doc: None });
    }
    taken.sort_unstable();
    let end = inner.iter().map(stmt_end).max().unwrap_or(line).max(line);
    let class = Class {
        name: table.to_string(),
        line,
        end,
        bases: bases.into_iter().map(|value| Arg { name: None, spread: false, value }).collect(),
        decorators: Vec::new(),
        body: inner,
        doc: None,
    };
    body[at] = Stmt::Class(class);
    for i in taken.into_iter().rev() {
        body.remove(i);
    }
    if let Some(maker) = maker {
        body.insert(at + 1, maker);
    }
}

/// Makes a class of each table that a function writes in place and gives functions, as `local log =
/// {}` with `log.write = function`, so that the code that gets the table finds them. The class holds
/// only the functions: the other statements stay as they are.
fn local_classes(body: &mut Vec<Stmt>) {
    let mut at = 0;
    while at < body.len() {
        let table = match &body[at] {
            Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Dict(_), .. }), .. } => match &targets[..] {
                [Expr { kind: ExprKind::Name(name), .. }] => name.clone(),
                _ => {
                    at += 1;
                    continue;
                }
            },
            _ => {
                at += 1;
                continue;
            }
        };
        let functions: Vec<usize> = (at + 1..body.len())
            .filter(|i| member_of(&body[*i], &table).is_some())
            .filter(|i| matches!(&body[*i], Stmt::Assign { value: Some(Expr { kind: ExprKind::Func(_), .. }), .. }))
            .collect();
        // A table that the function sets again is not one table.
        let again = body[at + 1..].iter().any(|s| matches!(s, Stmt::Assign { targets, .. } if matches!(&targets[..], [Expr { kind: ExprKind::Name(n), .. }] if *n == table)));
        if functions.is_empty() || again {
            at += 1;
            continue;
        }
        let Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Dict(pairs), .. }), .. } = &body[at] else { unreachable!() };
        let line = targets[0].line;
        let mut inner = Vec::new();
        let mut values = Vec::new();
        for (key, value) in pairs.clone() {
            match (key, value.kind) {
                (Some(Expr { kind: ExprKind::Text(key), .. }), ExprKind::Func(f)) => {
                    inner.push(Stmt::Function(Function { name: key, ..static_unless_self(*f) }));
                }
                (key, kind) => values.extend(key.into_iter().chain([Expr { line: value.line, kind }])),
            }
        }
        for i in &functions {
            let Stmt::Assign { targets, value: Some(Expr { kind: ExprKind::Func(f), .. }), .. } = &body[*i] else { continue };
            let ExprKind::Attr(_, name) = &targets[0].kind else { continue };
            inner.push(Stmt::Function(Function { name: name.clone(), ..static_unless_self((**f).clone()) }));
        }
        let end = inner.iter().map(stmt_end).max().unwrap_or(line).max(line);
        for i in functions.into_iter().rev() {
            body.remove(i);
        }
        body[at] = Stmt::Class(Class { name: table, line, end, bases: Vec::new(), decorators: Vec::new(), body: inner, doc: None });
        // The other values of the table are still read.
        for (n, value) in values.into_iter().enumerate() {
            body.insert(at + 1 + n, Stmt::Expr(value));
        }
        at += 1;
    }
}

fn stmt_end(stmt: &Stmt) -> Line {
    match stmt {
        Stmt::Function(f) => f.end,
        Stmt::Class(c) => c.end,
        Stmt::Assign { targets, value, .. } => targets.iter().chain(value).map(Expr::last_line).max().unwrap_or(0),
        _ => 0,
    }
}

/// The fields that code sets on an object of a class it makes, as `self.name = name` after `local
/// self = setmetatable({}, Boat)`, and the keys of a table that becomes an object, by class
fn object_fields(
    body: &[Stmt],
    classes: &[String],
    objects: &mut HashMap<String, String>,
    found: &mut HashMap<String, Vec<(String, Line)>>,
) {
    let class_of = |e: &Expr| match &e.kind {
        ExprKind::Cast(_, class) => match &class.kind {
            ExprKind::Name(c) if classes.contains(c) => Some(c.clone()),
            _ => None,
        },
        _ => None,
    };
    for stmt in body {
        let (exprs, bodies) = stmt.parts();
        for e in exprs {
            table_keys(e, classes, found);
        }
        if let Stmt::Assign { targets, value, .. } = stmt {
            match (&targets[..], value.as_ref().and_then(class_of)) {
                ([Expr { kind: ExprKind::Name(name), .. }], Some(class)) => {
                    objects.insert(name.clone(), class);
                }
                (targets, _) => {
                    for t in targets {
                        if let ExprKind::Attr(object, field) = &t.kind
                            && let ExprKind::Name(name) = &object.kind
                            && let Some(class) = objects.get(name)
                        {
                            found.entry(class.clone()).or_default().push((field.clone(), t.line));
                        }
                    }
                }
            }
        }
        for inner in bodies {
            object_fields(inner, classes, objects, found);
        }
        // The functions written in place, as those of a class's own table
        if let Stmt::Assign { value: Some(value), .. } = stmt {
            for f in functions_in(value) {
                object_fields(&f.body, classes, &mut objects.clone(), found);
            }
        }
    }
}

/// The keys of each table that `setmetatable` makes an object of a class, inside an expression
fn table_keys(e: &Expr, classes: &[String], found: &mut HashMap<String, Vec<(String, Line)>>) {
    if let ExprKind::Cast(inner, class) = &e.kind
        && let (ExprKind::Dict(pairs), ExprKind::Name(c)) = (&inner.kind, &class.kind)
        && classes.contains(c)
    {
        for (key, _) in pairs {
            if let Some(Expr { kind: ExprKind::Text(k), line }) = key {
                found.entry(c.clone()).or_default().push((k.clone(), *line));
            }
        }
    }
    for part in e.parts() {
        table_keys(part, classes, found);
    }
}

/// The functions written in place inside an expression, not those inside them
fn functions_in(e: &Expr) -> Vec<&Function> {
    match &e.kind {
        ExprKind::Func(f) => vec![f],
        _ => e.parts().into_iter().flat_map(functions_in).collect(),
    }
}

// ---------- what the file returns ----------

/// Writes what the file returns as its name `default`, or as its names when it returns a table
/// written in place. Gives the names that other files can import.
fn value(body: &mut Vec<Stmt>) -> BTreeSet<String> {
    let mut exports = BTreeSet::new();
    if !matches!(body.last(), Some(Stmt::Return(Some(_), _))) {
        return exports;
    }
    let Some(Stmt::Return(Some(value), line)) = body.pop() else { return exports };
    // `return setmetatable(M, mt)` returns `M` itself, with a metatable, which is still read.
    let value = match value.kind {
        ExprKind::Cast(inner, _) if matches!(inner.kind, ExprKind::Name(_)) => *inner,
        ExprKind::Binary(op, meta, inner) if op == "and" && matches!(inner.kind, ExprKind::Name(_)) => {
            body.push(Stmt::Expr(*meta));
            *inner
        }
        kind => Expr { line: value.line, kind },
    };
    match value.kind {
        ExprKind::Name(name) => {
            exports.insert(DEFAULT.to_string());
            body.push(own(&name, DEFAULT, line));
        }
        ExprKind::Dict(pairs) => {
            for (key, value) in pairs {
                let Some(Expr { kind: ExprKind::Text(key), line: key_line }) = key else { continue };
                exports.insert(key.clone());
                match value.kind {
                    ExprKind::Name(name) if name == key => {}
                    ExprKind::Name(name) => body.push(own(&name, &key, key_line)),
                    ExprKind::Func(f) => body.push(Stmt::Function(Function { name: key, ..*f })),
                    kind => body.push(Stmt::Assign {
                        targets: vec![name_expr(&key, key_line)],
                        hint: None,
                        value: Some(Expr { line: value.line, kind }),
                    }),
                }
            }
        }
        ExprKind::Func(f) => {
            exports.insert(DEFAULT.to_string());
            body.push(Stmt::Function(Function { name: DEFAULT.to_string(), ..*f }));
        }
        kind => {
            exports.insert(DEFAULT.to_string());
            body.push(Stmt::Assign {
                targets: vec![name_expr(DEFAULT, line)],
                hint: None,
                value: Some(Expr { line: value.line, kind }),
            });
        }
    }
    exports
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class<'m>(body: &'m [Stmt], name: &str) -> &'m Class {
        body.iter().find_map(|s| if let Stmt::Class(c) = s { (c.name == name).then_some(c) } else { None }).expect("class")
    }

    fn function<'m>(body: &'m [Stmt], name: &str) -> &'m Function {
        body.iter().find_map(|s| if let Stmt::Function(f) = s { (f.name == name).then_some(f) } else { None }).expect("function")
    }

    fn is_static(f: &Function) -> bool {
        f.decorators.iter().any(|d| d.kind == ExprKind::Name("staticmethod".into()))
    }

    #[test]
    fn a_table_that_gets_functions_is_a_class_that_the_file_returns() {
        let module = read("local Boat = {}\nBoat.__index = Boat\nfunction Boat.new(n)\n  local self = setmetatable({}, Boat)\n  self.name = n\n  return self\nend\nfunction Boat:weigh() return 1 end\nBoat.size = 2\nreturn Boat\n").unwrap();
        let boat = class(&module.body, "Boat");
        assert!(is_static(function(&boat.body, "new")));
        let weigh = function(&boat.body, "weigh");
        assert!(!is_static(weigh) && weigh.params[0].name == "self");
        let fields: Vec<String> = boat.body.iter().filter_map(|s| match s {
            Stmt::Assign { targets, .. } => match &targets[0].kind {
                ExprKind::Name(n) => Some(n.clone()),
                _ => None,
            },
            _ => None,
        }).collect();
        assert_eq!(fields, ["size", "name"]);
        assert!(matches!(module.body.last(), Some(Stmt::From { dotted, names, .. }) if dotted.is_empty() && names[0].name == "Boat" && names[0].known_as == DEFAULT));
        assert_eq!(module.exports, Some(BTreeSet::from([DEFAULT.to_string()])));
    }

    #[test]
    fn require_imports_what_the_file_returns() {
        let module = read("local Boat = require(\"wharf.boat\")\nlocal x = require 'wharf.tide'.ebb\n").unwrap();
        assert!(matches!(&module.body[0], Stmt::From { dotted, names, .. } if dotted == "wharf.boat" && names[0].name == DEFAULT && names[0].known_as == "Boat"));
        let Stmt::Assign { value: Some(value), .. } = &module.body[1] else { panic!() };
        assert!(matches!(&value.kind, ExprKind::Attr(inner, n) if n == "ebb" && inner.kind == ExprKind::Require("wharf.tide".into())));
    }

    #[test]
    fn a_metatable_gives_an_object_or_a_parent() {
        let module = read("local Dinghy = setmetatable({}, { __index = Boat })\nfunction Dinghy.new()\n  local o = {}\n  setmetatable(o, Dinghy)\n  return o\nend\n").unwrap();
        let dinghy = class(&module.body, "Dinghy");
        assert_eq!(dinghy.bases[0].value.kind, ExprKind::Name("Boat".into()));
        let new = function(&dinghy.body, "new");
        let Stmt::Assign { targets, value: Some(value), .. } = &new.body[1] else { panic!() };
        assert_eq!(targets[0].kind, ExprKind::Name("o".into()));
        assert!(matches!(&value.kind, ExprKind::Cast(_, class) if class.kind == ExprKind::Name("Dinghy".into())));
    }

    #[test]
    fn annotations_give_types() {
        let module = read("---@class harbor.Berth : Quay\n---@field depth integer\nlocal Berth = {}\n---@param boat Boat?\n---@return harbor.Berth\nfunction Berth.moor(boat)\n  ---@type Boat|nil\n  local b = boat\nend\n").unwrap();
        let berth = class(&module.body, "Berth");
        assert_eq!(berth.bases[0].value.kind, ExprKind::Name("Quay".into()));
        assert!(matches!(&berth.body[0], Stmt::Assign { targets, hint: None, .. } if targets[0].kind == ExprKind::Name("depth".into())));
        let moor = function(&berth.body, "moor");
        assert_eq!(moor.params[0].hint.as_ref().unwrap().kind, ExprKind::Name("Boat".into()));
        assert_eq!(moor.returns.as_ref().unwrap().kind, ExprKind::Name("Berth".into()));
        assert!(matches!(&moor.body[0], Stmt::Assign { hint: Some(h), .. } if h.kind == ExprKind::Name("Boat".into()) && h.line == 7));
        assert_eq!(Reader { source: "", own_assert: false, classes: HashMap::new(), noted: RefCell::default(), owner: RefCell::default() }.type_hint("Boat[]", 1), None);
    }

    #[test]
    fn what_a_class_library_makes_is_a_class_when_it_gets_functions() {
        let module = read("local Buoy = Object(\"Buoy\")\nfunction Buoy:light() return 1 end\nlocal n = count(\"x\")\nreturn Buoy\n").unwrap();
        let buoy = class(&module.body, "Buoy");
        assert!(buoy.bases.is_empty());
        function(&buoy.body, "light");
        assert!(matches!(&module.body[1], Stmt::Expr(Expr { kind: ExprKind::Call(..), .. })));
        assert!(matches!(&module.body[2], Stmt::Assign { .. }));
    }

    #[test]
    fn each_name_of_a_statement_gets_its_value_unless_they_swap() {
        let module = read("local util, parse = {}, {}\nutil.f = function() end\na, b = b, a\n").unwrap();
        class(&module.body, "util");
        assert!(matches!(&module.body[1], Stmt::Assign { targets, .. } if targets[0].kind == ExprKind::Name("parse".into())));
        assert!(matches!(&module.body[2], Stmt::Assign { targets, .. } if matches!(targets[0].kind, ExprKind::Tuple(_))));
    }

    #[test]
    fn a_table_of_a_class_that_gets_functions_is_a_class_inside_it() {
        let module = read("local M = {}\nM.position = {}\nM.position.save = function(s) end\nfunction M.position:clear() end\nM.data = { a = 1 }\nreturn M\n").unwrap();
        let m = class(&module.body, "M");
        let position = class(&m.body, "position");
        assert!(is_static(function(&position.body, "save")));
        let clear = function(&position.body, "clear");
        assert!(!is_static(clear) && clear.params[0].name == "self");
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Assign { targets, .. } if targets[0].kind == ExprKind::Name("data".into()))));
        assert_eq!(module.body.len(), 2);
    }

    #[test]
    fn a_file_with_its_own_assert_calls_it() {
        let module = read("local assert = require(\"check\")\nlocal a = assert(boat, \"no\")\n").unwrap();
        let Stmt::Assign { value: Some(a), .. } = &module.body[1] else { panic!() };
        assert!(matches!(&a.kind, ExprKind::Call(f, _) if f.kind == ExprKind::Name("assert".into())));
    }

    #[test]
    fn a_file_that_returns_its_table_with_a_metatable_returns_the_table() {
        let module = read("local M = {}\nfunction M.open() end\nreturn setmetatable(M, { __call = function() return M.open() end })\n").unwrap();
        assert!(matches!(module.body.last(), Some(Stmt::From { names, .. }) if names[0].name == "M" && names[0].known_as == DEFAULT));
        assert!(matches!(&module.body[module.body.len() - 2], Stmt::Expr(Expr { kind: ExprKind::Dict(_), .. })));
    }

    #[test]
    fn a_table_with_named_keys_has_them_as_fields() {
        let module = read("local u = { size = util.size, [k] = 1 }\nlocal empty = {}\n").unwrap();
        let u = class(&module.body, "u");
        assert!(matches!(&u.body[..], [Stmt::Assign { targets, .. }] if targets[0].kind == ExprKind::Name("size".into())));
        assert!(matches!(&module.body[1], Stmt::Assign { .. }));
    }

    #[test]
    fn a_table_that_a_function_writes_and_gives_functions_is_a_class() {
        let module = read("local function make(name)\n  local log = { level = 1, at = function() end }\n  log.lines = 0\n  log.write = function(line) end\n  return log\nend\n").unwrap();
        let Stmt::Function(make) = &module.body[0] else { panic!() };
        let log = class(&make.body, "log");
        assert!(is_static(function(&log.body, "write")) && is_static(function(&log.body, "at")));
        assert_eq!(log.body.len(), 2);
        assert!(matches!(&make.body[1], Stmt::Expr(Expr { kind: ExprKind::Text(_), .. })));
        assert!(matches!(&make.body[3], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Attr(_, n) if n == "lines")));
        assert!(matches!(make.body.last(), Some(Stmt::Return(..))));
    }

    #[test]
    fn setmetatable_with_a_metatable_that_names_no_class_gives_its_table() {
        let module = read("local m = setmetatable(require(\"tide\"), { __index = function(t, k) end })\n").unwrap();
        let Stmt::Assign { value: Some(m), .. } = &module.body[0] else { panic!() };
        let ExprKind::Binary(op, meta, inner) = &m.kind else { panic!() };
        assert!(op == "and" && matches!(meta.kind, ExprKind::Dict(_)) && matches!(&inner.kind, ExprKind::Require(r) if r == "tide"));
    }

    #[test]
    fn assert_gives_its_value() {
        let module = read("local a = assert(boat)\nlocal b = assert(boat, msg(1))\n").unwrap();
        let Stmt::Assign { value: Some(a), .. } = &module.body[0] else { panic!() };
        assert_eq!(a.kind, ExprKind::Name("boat".into()));
        let Stmt::Assign { value: Some(b), .. } = &module.body[1] else { panic!() };
        assert!(matches!(&b.kind, ExprKind::Binary(op, _, v) if op == "and" && v.kind == ExprKind::Name("boat".into())));
    }

    #[test]
    fn a_table_written_in_place_gives_its_keys() {
        let module = read("local function high() end\nreturn { high = high, ebb = function() end, flood = high, size = 2 }\n").unwrap();
        assert_eq!(module.exports, Some(BTreeSet::from(["ebb", "flood", "high", "size"].map(String::from))));
        function(&module.body, "ebb");
        assert!(module.body.iter().any(|s| matches!(s, Stmt::From { names, .. } if names[0].name == "high" && names[0].known_as == "flood")));
    }

    #[ignore]
    #[test]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("LUA_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_lua::LANGUAGE.into()).unwrap();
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
        let source = std::fs::read_to_string(std::env::var("LUA_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source).unwrap().body);
    }
}
