//! Reads Elixir with tree-sitter, into the same facts as the objects of Scala.
//!
//! - A module is a class named in full, as `Wharf.Ship`, which code finds by that name from any
//!   file. A module written inside another one is named after both, and the outer one names it by
//!   its last part.
//! - A function belongs to its module, as a static method, and is named with how many arguments it
//!   takes, as `sail/1`: Elixir tells functions apart that way. A default, `knots \\ 10`, makes one
//!   more function that leaves the argument out. Each clause of a function is one definition of it.
//! - The reader writes the names that `alias` gives in full, as Elixir does when it compiles.
//!   `alias`, `require` and `use` import the module, and `import` its functions. `use` also calls
//!   the module's `__using__/1`.
//! - `defstruct` gives the class its fields. `%Ship{name: x}` makes a ship and sets its field, and
//!   `%{ship | name: x}` sets the field of a ship. In a pattern, `%Ship{name: n} = ship` says that
//!   `ship` is a Ship and reads its field.
//! - `x |> f(y)` is `f(x, y)`, and `&Ship.label/1` is the function, passed as a value.
//! - `@behaviour Dock` makes `Dock` a parent, and `@callback moor(term)` a function of it.
//!   `defimpl Floats, for: Ship` is the module `Floats.Ship`, whose parent is the protocol and whose
//!   functions take a ship first. `defdelegate` makes a function that calls the one it names.
//! - The code of a `do` block given to a call, as `case`, `with` or `test`, is a function written in
//!   place, with the names that its patterns bind.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use tree_sitter::{Node, Parser};
use super::{Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "Elixir",
    claims: |name| ends(name, &[".ex", ".exs"]),
    // The packages that Mix fetches, and what it builds
    skip: |path, _| path.split('/').rev().skip(1).any(|d| d == "deps" || d == "_build"),
    read: |source, _| one(read(source)),
    mark: "  # ",
    builtin: is_builtin,
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    // A module is named in full: a part of its name names nothing.
    names_spaces: false,
    members_bare: true,
    settings: &["System.get_env/1", "System.get_env/2", "System.fetch_env/1", "System.fetch_env!/1"],
    ..Spec::DEFAULT
};

/// The modules of Elixir and of the libraries that come with it
const MODULES: &[&str] = &[
    "Kernel", "Access", "Agent", "Application", "Atom", "Base", "Bitwise", "Calendar", "Code", "Collectable", "Config",
    "Date", "DateTime", "Duration", "DynamicSupervisor", "EEx", "Enum", "Enumerable", "Exception", "ExUnit", "File",
    "Float", "Function", "GenServer", "IEx", "IO", "Inspect", "Integer", "JSON", "Keyword", "List", "List.Chars",
    "Logger", "Macro", "Map", "MapSet", "Mix", "Module", "NaiveDateTime", "Node", "OptionParser", "PartitionSupervisor",
    "Path", "Port", "Process", "Protocol", "Range", "Record", "Regex", "Registry", "Stream", "String", "StringIO",
    "Supervisor", "System", "Task", "Time", "Tuple", "URI", "Version", "ArgumentError", "ArithmeticError",
    "BadArityError", "BadBooleanError", "BadFunctionError", "BadMapError", "BadStructError", "CaseClauseError",
    "CompileError", "CondClauseError", "ErlangError", "FunctionClauseError", "KeyError", "MatchError", "RuntimeError",
    "SyntaxError", "SystemLimitError", "TokenMissingError", "TryClauseError", "UndefinedFunctionError",
    "UnicodeConversionError", "WithClauseError",
];

/// The functions and macros of `Kernel`, and those that `use ExUnit.Case` gives a test, which code
/// calls by their name alone
const KERNEL: &[&str] = &[
    "abs", "alias!", "apply", "binary_part", "binary_slice", "binding", "bit_size", "byte_size", "ceil", "dbg", "def",
    "defdelegate", "defexception", "defguard", "defguardp", "defimpl", "defmacro", "defmacrop", "defmodule",
    "defoverridable", "defp", "defprotocol", "defstruct", "destructure", "div", "elem", "exit", "floor",
    "function_exported?", "get_and_update_in", "get_in", "hd", "if", "inspect", "is_atom", "is_binary", "is_bitstring",
    "is_boolean", "is_exception", "is_float", "is_function", "is_integer", "is_list", "is_map", "is_map_key", "is_nil",
    "is_non_struct_map", "is_number", "is_pid", "is_port", "is_reference", "is_struct", "is_tuple", "length",
    "macro_exported?", "make_ref", "map_size", "match?", "max", "min", "node", "not", "pop_in", "put_elem", "put_in",
    "raise", "rem", "reraise", "round", "self", "send", "spawn", "spawn_link", "spawn_monitor", "struct", "struct!",
    "tap", "then", "throw", "tl", "to_charlist", "to_string", "trunc", "tuple_size", "unless", "update_in", "use",
    "var!", "alias", "case", "cond", "for", "fn", "import", "quote", "receive", "require", "super", "try", "unquote",
    "unquote_splicing", "with", "sigil_c", "sigil_C", "sigil_D", "sigil_N", "sigil_r", "sigil_R", "sigil_s",
    "sigil_S", "sigil_T", "sigil_U", "sigil_w", "sigil_W", "assert", "assert_in_delta", "assert_raise",
    "assert_receive", "assert_received", "catch_error", "catch_exit", "catch_throw", "describe", "doctest", "flunk",
    "on_exit", "refute", "refute_in_delta", "refute_receive", "refute_received", "setup", "setup_all",
    "start_supervised", "start_supervised!", "stop_supervised", "test",
];

/// A name that Elixir gives: a function of `Kernel`, a module of Elixir, or an Erlang module, as
/// `:ets`
pub fn is_builtin(name: &str) -> bool {
    let name = without_arity(name);
    let top = name.split('.').next().unwrap_or(name);
    name.starts_with(':') || KERNEL.contains(&name) || MODULES.contains(&top)
}

/// `sail` for `sail/1`
fn without_arity(name: &str) -> &str {
    match name.rsplit_once('/') {
        Some((base, n)) if !base.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => name,
    }
}

/// The words that define a function
const DEFINES: &[&str] = &["def", "defp", "defmacro", "defmacrop", "defguard", "defguardp", "defn", "defnp"];

/// The calls whose block is a module of its own, or code that writes code
const OWN_BLOCK: &[&str] = &["defmodule", "defprotocol", "defimpl", "quote"];

/// The words that import a module
const IMPORTS: &[&str] = &["alias", "import", "require", "use"];

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter::Language::new(tree_sitter_elixir::LANGUAGE))?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader {
        source,
        aliases: RefCell::new(vec![HashMap::new()]),
        modules: RefCell::default(),
        imports: RefCell::default(),
        classes: RefCell::default(),
        temps: Cell::new(0),
    };
    let mut code = Vec::new();
    for child in children(root) {
        reader.statement(child, &mut code);
    }
    let mut body = reader.imports.take();
    let classes = reader.classes.take();
    let spaces = classes.iter().filter_map(|s| if let Stmt::Class(c) = s { Some((c.name.clone(), String::new(), 0)) } else { None }).collect();
    body.extend(classes);
    body.extend(code);
    Ok(Module { body, lines: source.lines().count() as Line, has_errors: root.has_error(), spaces, ..Module::default() })
}

struct Reader<'s> {
    source: &'s str,
    /// The names that `alias` gives in each scope around the code being read, the innermost last
    aliases: RefCell<Vec<HashMap<String, String>>>,
    /// The modules around the code being read, the innermost last
    modules: RefCell<Vec<String>>,
    /// The imports of the file. Each counts in all of it.
    imports: RefCell<Vec<Stmt>>,
    /// The modules of the file, each a class at its top
    classes: RefCell<Vec<Stmt>>,
    /// How many names were made for the values that patterns take apart
    temps: Cell<usize>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| n.kind() != "comment").collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn arg(value: Expr) -> Arg {
    Arg { name: None, spread: false, value }
}

fn assign(target: Expr, hint: Option<Expr>, value: Expr) -> Stmt {
    Stmt::Assign { targets: vec![target], hint, value: Some(value) }
}

/// What a call calls, its arguments, if it has brackets or arguments, and its `do` block
fn call_parts<'t>(node: Node<'t>) -> (Option<Node<'t>>, Option<Vec<Node<'t>>>, Option<Node<'t>>) {
    let mut args = None;
    let mut block = None;
    for c in children(node) {
        match c.kind() {
            "arguments" => args = Some(children(c)),
            "do_block" => block = Some(c),
            _ => {}
        }
    }
    (node.child_by_field_name("target"), args, block)
}

/// A function of the module, as Java's static methods
fn function(name: String, line: Line, end: Line, params: Vec<Param>, body: Vec<Stmt>) -> Stmt {
    let decorators = vec![name_expr("staticmethod", line)];
    Stmt::Function(Function { name, line, end, params, returns: None, decorators, body, doc: None })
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

    /// What an operator works on. In `&(f(&1))` the bracket is in the field too, before it.
    fn operand<'t>(&self, node: Node<'t>) -> Option<Node<'t>> {
        let mut cursor = node.walk();
        node.children_by_field_name("operand", &mut cursor).find(|c| c.is_named())
    }

    fn operator(&self, node: Node) -> String {
        node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default()
    }

    fn temp(&self) -> String {
        self.temps.set(self.temps.get() + 1);
        format!("%{}", self.temps.get())
    }

    /// The module whose code is being read
    fn module(&self) -> Option<String> {
        self.modules.borrow().last().cloned()
    }

    fn alias(&self, short: &str, full: String) {
        if let Some(scope) = self.aliases.borrow_mut().last_mut() {
            scope.insert(short.to_string(), full);
        }
    }

    /// A module's name in full: after `alias Wharf.Ship`, `Ship.Hull` is `Wharf.Ship.Hull`.
    fn full(&self, written: &str) -> String {
        let written = written.strip_prefix("Elixir.").unwrap_or(written);
        let (first, rest) = match written.split_once('.') {
            Some((first, rest)) => (first, Some(rest)),
            None => (written, None),
        };
        let known = self.aliases.borrow().iter().rev().find_map(|s| s.get(first).cloned());
        match (known, rest) {
            (Some(full), Some(rest)) => format!("{full}.{rest}"),
            (Some(full), None) => full,
            (None, _) => written.to_string(),
        }
    }

    /// The module that a node names: `Ship`, `__MODULE__`, `__MODULE__.Hull`, or Erlang's `:ets`
    fn module_name(&self, node: Node) -> Option<String> {
        match node.kind() {
            "alias" => Some(self.full(&self.text(node))),
            "identifier" if self.text(node) == "__MODULE__" => self.module(),
            "atom" => Some(self.text(node)),
            "dot" => {
                let left = self.module_name(node.child_by_field_name("left")?)?;
                let right = node.child_by_field_name("right")?;
                (right.kind() == "alias").then(|| format!("{left}.{}", self.text(right)))
            }
            _ => None,
        }
    }

    /// The value of `key:` among the keywords of a call
    fn keyword<'t>(&self, args: &[Node<'t>], key: &str) -> Option<Node<'t>> {
        args.iter().filter(|a| a.kind() == "keywords").flat_map(|k| children(*k)).find_map(|pair| {
            let k = pair.child_by_field_name("key")?;
            let name = self.text(k);
            (name.trim_end().trim_end_matches(':') == key).then(|| pair.child_by_field_name("value")).flatten()
        })
    }

    /// The keys of a map or a struct, each with its line and its value
    fn pairs<'t>(&self, map: Node<'t>) -> Vec<(String, Line, Node<'t>)> {
        let content = children(map).into_iter().filter(|c| c.kind() == "map_content");
        let keywords = content.flat_map(children).flat_map(|c| match c.kind() {
            "keywords" => vec![c],
            // `%{ship | name: x}`
            "binary_operator" => c.child_by_field_name("right").filter(|r| r.kind() == "keywords").into_iter().collect(),
            _ => Vec::new(),
        });
        keywords
            .flat_map(children)
            .filter_map(|pair| {
                let key = pair.child_by_field_name("key")?;
                let value = pair.child_by_field_name("value")?;
                let name = self.text(key).trim_end().trim_end_matches(':').to_string();
                Some((name, self.line(key), value))
            })
            .collect()
    }

    /// The class of a struct, as `Ship` in `%Ship{}`
    fn struct_of(&self, map: Node) -> Option<Expr> {
        if map.kind() != "map" {
            return None;
        }
        let s = children(map).into_iter().find(|c| c.kind() == "struct")?;
        let name = children(s).into_iter().find_map(|c| self.module_name(c))?;
        Some(name_expr(&name, self.line(s)))
    }

    // ---------- modules ----------

    /// `defmodule`, `defprotocol` and `defimpl`, each read into a class. Whether the call is one.
    fn module_call(&self, node: Node) -> bool {
        let (Some(target), Some(args), block) = call_parts(node) else { return false };
        if target.kind() != "identifier" {
            return false;
        }
        match self.text(target).as_str() {
            "defmodule" | "defprotocol" => {
                let Some(&first) = args.first() else { return false };
                let name = match (first.kind(), self.module()) {
                    // A module inside another one is named after both, and the outer one names it
                    // by its first part.
                    ("alias", Some(outer)) => {
                        let written = self.text(first);
                        let head = written.split('.').next().unwrap_or(&written).to_string();
                        self.alias(&head, format!("{outer}.{head}"));
                        format!("{outer}.{written}")
                    }
                    _ => match self.module_name(first) {
                        Some(name) => name,
                        None => return false,
                    },
                };
                self.read_module(node, &name, self.line(first), Vec::new(), None, block);
                true
            }
            "defimpl" => {
                let Some(protocol) = args.first().and_then(|a| self.module_name(*a)) else { return false };
                let line = self.line(args[0]);
                let targets: Vec<(String, Line)> = match self.keyword(&args, "for") {
                    Some(f) if f.kind() == "list" => {
                        children(f).into_iter().filter_map(|t| Some((self.module_name(t)?, self.line(t)))).collect()
                    }
                    Some(f) => self.module_name(f).map(|n| (n, self.line(f))).into_iter().collect(),
                    None => self.module().map(|n| (n, line)).into_iter().collect(),
                };
                for (of, at) in targets {
                    let bases = vec![arg(name_expr(&protocol, line))];
                    self.read_module(node, &format!("{protocol}.{of}"), line, bases, Some(name_expr(&of, at)), block);
                }
                true
            }
            _ => false,
        }
    }

    /// The code of a module. `of` is the type that the functions of a `defimpl` take first.
    fn read_module(&self, node: Node, name: &str, line: Line, mut bases: Vec<Arg>, of: Option<Expr>, block: Option<Node>) {
        self.modules.borrow_mut().push(name.to_string());
        self.aliases.borrow_mut().push(HashMap::new());
        let items = block.map(children).unwrap_or_default();
        // A module inside this one is named by its first part in all of the code of this one.
        for item in &items {
            if let (Some(t), Some(args), _) = call_parts(*item)
                && item.kind() == "call"
                && matches!(self.text(t).as_str(), "defmodule" | "defprotocol")
                && let Some(first) = args.first().filter(|a| a.kind() == "alias")
            {
                let written = self.text(*first);
                let head = written.split('.').next().unwrap_or(&written).to_string();
                self.alias(&head, format!("{name}.{head}"));
            }
        }
        let mut body = Vec::new();
        let mut doc = None;
        if let Some(of) = &of {
            body.push(Stmt::Expr(of.clone()));
        }
        for item in items {
            self.member(item, of.as_ref(), &mut body, &mut bases, &mut doc);
        }
        self.aliases.borrow_mut().pop();
        self.modules.borrow_mut().pop();
        let class = Class { name: name.to_string(), line, end: self.end(node), bases, decorators: Vec::new(), body, doc };
        self.classes.borrow_mut().push(Stmt::Class(class));
    }

    /// One thing that the code of a module does
    fn member(&self, item: Node, of: Option<&Expr>, body: &mut Vec<Stmt>, bases: &mut Vec<Arg>, doc: &mut Option<String>) {
        match item.kind() {
            "call" => {
                let (target, args, block) = call_parts(item);
                let word = target.filter(|t| t.kind() == "identifier").map(|t| self.text(t)).unwrap_or_default();
                let args = args.unwrap_or_default();
                match word.as_str() {
                    w if DEFINES.contains(&w) => self.define(item, &args, block, of, body),
                    "defdelegate" => self.delegate(&args, body),
                    "defstruct" | "defexception" => self.fields(&args, body),
                    // `describe "x" do`, `if ... do` or `for ... do` around functions: they are the
                    // module's own.
                    w if !OWN_BLOCK.contains(&w) && block.is_some_and(|b| self.defines(b)) => {
                        for a in &args {
                            body.push(Stmt::Expr(self.expr(*a)));
                        }
                        for part in block.map(children).unwrap_or_default() {
                            let items = match part.kind().ends_with("_block") {
                                true => children(part),
                                false => vec![part],
                            };
                            for inner in items {
                                self.member(inner, of, body, bases, doc);
                            }
                        }
                    }
                    _ => self.statement(item, body),
                }
            }
            "unary_operator" if self.operator(item) == "@" => self.attribute(item, body, bases, doc),
            _ => self.statement(item, body),
        }
    }

    /// Whether a block defines functions, also inside the blocks in it
    fn defines(&self, block: Node) -> bool {
        children(block).into_iter().any(|item| match item.kind() {
            k if k.ends_with("_block") => self.defines(item),
            "call" => {
                let (target, _, inner) = call_parts(item);
                let word = target.filter(|t| t.kind() == "identifier").map(|t| self.text(t)).unwrap_or_default();
                DEFINES.contains(&word.as_str()) || word == "defdelegate" || (!OWN_BLOCK.contains(&word.as_str()) && inner.is_some_and(|b| self.defines(b)))
            }
            _ => false,
        })
    }

    /// `@name value`: what the module says of itself
    fn attribute(&self, item: Node, body: &mut Vec<Stmt>, bases: &mut Vec<Arg>, doc: &mut Option<String>) {
        let Some(operand) = self.operand(item).filter(|o| o.kind() == "call") else { return };
        let (Some(target), args, _) = call_parts(operand) else { return };
        let args = args.unwrap_or_default();
        match self.text(target).as_str() {
            "moduledoc" => {
                *doc = args.first().filter(|a| a.kind() == "string").map(|a| self.text(*a).trim_matches('"').trim().to_string());
            }
            "behaviour" => {
                if let Some(name) = args.first().and_then(|a| self.module_name(*a)) {
                    bases.push(arg(name_expr(&name, self.line(args[0]))));
                }
            }
            "callback" | "macrocallback" => {
                if let Some(head) = args.first().and_then(|a| self.spec_head(*a)) {
                    let (target, params, _) = call_parts(head);
                    let Some(target) = target else { return };
                    let params = params.unwrap_or_default();
                    let line = self.line(target);
                    let params = params.iter().enumerate().map(|(i, p)| self.declared(*p, i)).collect::<Vec<_>>();
                    body.push(function(format!("{}/{}", self.text(target), params.len()), line, line, params, Vec::new()));
                }
            }
            "doc" | "typedoc" | "spec" | "type" | "typep" | "opaque" | "impl" | "derive" | "enforce_keys" | "compile"
            | "dialyzer" | "since" | "deprecated" | "vsn" => {}
            // The value of an attribute is worked out when the module compiles.
            _ => {
                for a in args {
                    body.push(Stmt::Expr(self.expr(a)));
                }
            }
        }
    }

    /// The call that a type names, as `moor(ship :: term)` in `moor(ship :: term) :: :ok when ...`
    fn spec_head<'t>(&self, node: Node<'t>) -> Option<Node<'t>> {
        match node.kind() {
            "call" => Some(node),
            "binary_operator" if matches!(self.operator(node).as_str(), "::" | "when") => self.spec_head(node.child_by_field_name("left")?),
            _ => None,
        }
    }

    /// A parameter of a callback, as `ship :: term`
    fn declared(&self, node: Node, i: usize) -> Param {
        let name = match node.kind() {
            "binary_operator" => node.child_by_field_name("left").filter(|l| l.kind() == "identifier").map(|l| self.text(l)),
            _ => None,
        };
        Param { name: name.unwrap_or_else(|| format!("%arg{}", i + 1)), line: self.line(node), hint: None, default: None, spread: false }
    }

    /// `def name(params) do ... end`: one clause of a function. `of` is what a `defimpl` is for.
    fn define(&self, node: Node, args: &[Node], block: Option<Node>, of: Option<&Expr>, body: &mut Vec<Stmt>) {
        let Some(mut head) = args.first().copied() else { return };
        let mut guard = None;
        if head.kind() == "binary_operator" && self.operator(head) == "when" {
            guard = head.child_by_field_name("right");
            let Some(left) = head.child_by_field_name("left") else { return };
            head = left;
        }
        let (name, written) = match head.kind() {
            "identifier" => (head, Vec::new()),
            "call" => match call_parts(head) {
                (Some(t), params, _) if t.kind() == "identifier" => (t, params.unwrap_or_default()),
                _ => return,
            },
            _ => return,
        };
        let line = self.line(name);
        let name = self.text(name);
        self.aliases.borrow_mut().push(HashMap::new());
        let mut code = Vec::new();
        let mut params = Vec::new();
        for (i, p) in written.iter().enumerate() {
            params.push(self.param(*p, i, if i == 0 { of } else { None }, &mut code));
        }
        if let Some(g) = guard {
            code.push(Stmt::Expr(self.expr(g)));
        }
        match block {
            Some(b) => self.block(b, &mut code),
            None => {
                if let Some(value) = self.keyword(args, "do") {
                    code.push(Stmt::Return(Some(self.expr(value)), self.line(value)));
                }
            }
        }
        self.aliases.borrow_mut().pop();
        let count = params.len();
        // A default makes one more function, that leaves the argument out.
        let mut fewer = params.clone();
        while let Some(at) = fewer.iter().rposition(|p| p.default.is_some()) {
            fewer.remove(at);
            body.push(function(format!("{name}/{}", fewer.len()), line, line, fewer.clone(), Vec::new()));
        }
        body.push(function(format!("{name}/{count}"), line, self.end(node), params, code));
    }

    /// `defdelegate sail(ship), to: Wharf.Ship, as: :go`: the function `sail/1`, which calls
    /// `Wharf.Ship.go/1`
    fn delegate(&self, args: &[Node], body: &mut Vec<Stmt>) {
        let Some(head) = args.first().filter(|h| h.kind() == "call") else { return };
        let (Some(name), params, _) = call_parts(*head) else { return };
        let Some(to) = self.keyword(args, "to") else { return };
        let Some(module) = self.module_name(to) else { return };
        let line = self.line(name);
        let name = self.text(name);
        let mut code = Vec::new();
        let params: Vec<Param> = params.unwrap_or_default().iter().enumerate().map(|(i, p)| self.param(*p, i, None, &mut code)).collect();
        let called = self.keyword(args, "as").map(|a| self.text(a).trim_start_matches(':').to_string()).unwrap_or(name.clone());
        let given = params.iter().map(|p| arg(name_expr(&p.name, line))).collect();
        let callee = Expr { line, kind: ExprKind::Attr(Box::new(name_expr(&module, self.line(to))), format!("{called}/{}", params.len())) };
        code.push(Stmt::Return(Some(Expr { line, kind: ExprKind::Call(Box::new(callee), given) }), line));
        body.push(function(format!("{name}/{}", params.len()), line, line, params, code));
    }

    /// `defstruct [:name, decks: 2]`: the fields of the struct
    fn fields(&self, args: &[Node], body: &mut Vec<Stmt>) {
        let items = match args.first() {
            Some(list) if list.kind() == "list" => children(*list),
            _ => args.to_vec(),
        };
        for item in items {
            match item.kind() {
                "atom" => {
                    let name = self.text(item).trim_start_matches(':').to_string();
                    body.push(Stmt::Assign { targets: vec![name_expr(&name, self.line(item))], hint: None, value: None });
                }
                "keywords" => {
                    for pair in children(item) {
                        let (Some(key), Some(value)) = (pair.child_by_field_name("key"), pair.child_by_field_name("value")) else { continue };
                        let name = self.text(key).trim_end().trim_end_matches(':').to_string();
                        body.push(assign(name_expr(&name, self.line(key)), None, self.expr(value)));
                    }
                }
                _ => {}
            }
        }
    }

    /// `alias`, `import`, `require` and `use`
    fn import(&self, word: &str, args: &[Node], code: &mut Vec<Stmt>) {
        let Some(&first) = args.first() else { return };
        let mut modules = Vec::new();
        // `alias Wharf.{Ship, Rope}`
        let many = (first.kind() == "dot").then(|| first.child_by_field_name("right")).flatten().filter(|r| r.kind() == "tuple");
        match (many, first.child_by_field_name("left").and_then(|l| self.module_name(l))) {
            (Some(list), Some(base)) => {
                for item in children(list).into_iter().filter(|i| i.kind() == "alias") {
                    modules.push((format!("{base}.{}", self.text(item)), self.line(item)));
                }
            }
            _ => modules.extend(self.module_name(first).map(|m| (m, self.line(first)))),
        }
        for (module, line) in modules {
            let dotted = format!("\0{module}");
            match word {
                "alias" => {
                    let known = match self.keyword(args, "as") {
                        Some(a) => self.text(a),
                        None => module.rsplit('.').next().unwrap_or(&module).to_string(),
                    };
                    self.alias(&known, module.clone());
                }
                "require" => {
                    if let Some(a) = self.keyword(args, "as") {
                        self.alias(&self.text(a), module.clone());
                    }
                }
                _ => {}
            }
            let stmt = match word {
                "import" => {
                    let only = self.keyword(args, "only").filter(|o| o.kind() == "list");
                    let names: Vec<Imported> = only
                        .map(|o| children(o).into_iter().filter(|k| k.kind() == "keywords").flat_map(children).collect::<Vec<_>>())
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|pair| {
                            let key = pair.child_by_field_name("key")?;
                            let count = self.text(pair.child_by_field_name("value")?);
                            let name = format!("{}/{count}", self.text(key).trim_end().trim_end_matches(':'));
                            Some(Imported { name: name.clone(), known_as: name, line: self.line(key) })
                        })
                        .collect();
                    if !names.is_empty() {
                        self.imports.borrow_mut().push(Stmt::Import { dotted: dotted.clone(), known_as: Some(format!("{word} {module}")), line });
                    }
                    Stmt::From { dotted, up: 0, all: names.is_empty(), names, line }
                }
                // The name it is known by is none that code writes.
                _ => Stmt::Import { dotted, known_as: Some(format!("{word} {module}")), line },
            };
            self.imports.borrow_mut().push(stmt);
            if word == "use" {
                let opts = args.get(1).map(|o| self.expr(*o)).unwrap_or(Expr { line, kind: ExprKind::List(Vec::new()) });
                let callee = Expr { line, kind: ExprKind::Attr(Box::new(name_expr(&module, line)), "__using__/1".into()) };
                code.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), vec![arg(opts)]) }));
            }
        }
    }

    // ---------- patterns ----------

    /// A parameter, from its pattern. What the pattern takes apart goes into `code`. `of` is the
    /// type that it has when the pattern does not say.
    fn param(&self, node: Node, i: usize, of: Option<&Expr>, code: &mut Vec<Stmt>) -> Param {
        let line = self.line(node);
        let (pattern, default) = match node.kind() {
            "binary_operator" if self.operator(node) == "\\\\" => {
                (node.child_by_field_name("left").unwrap_or(node), node.child_by_field_name("right").map(|r| self.expr(r)))
            }
            _ => (node, None),
        };
        let (name, shape) = match pattern.kind() {
            "identifier" => (Some(self.text(pattern)), None),
            "binary_operator" if self.operator(pattern) == "=" => {
                let (l, r) = (pattern.child_by_field_name("left"), pattern.child_by_field_name("right"));
                match (l, r) {
                    (Some(l), Some(r)) if r.kind() == "identifier" => (Some(self.text(r)), Some(l)),
                    (Some(l), Some(r)) if l.kind() == "identifier" => (Some(self.text(l)), Some(r)),
                    _ => (None, Some(pattern)),
                }
            }
            _ => (None, Some(pattern)),
        };
        let name = name.unwrap_or_else(|| format!("%arg{}", i + 1));
        let mut hint = of.cloned();
        if let Some(shape) = shape {
            let value = name_expr(&name, line);
            match self.struct_of(shape) {
                Some(class) => {
                    hint = Some(class);
                    self.keys(shape, &value, code);
                }
                None => self.bind(shape, value, code),
            }
        }
        Param { name, line, hint, default, spread: false }
    }

    /// The names that a pattern binds when it takes a value apart
    fn bind(&self, p: Node, value: Expr, code: &mut Vec<Stmt>) {
        let line = self.line(p);
        match p.kind() {
            // `_ = f()` binds nothing, and still calls f.
            "identifier" => match self.text(p) {
                name if name.starts_with('_') => code.push(Stmt::Expr(value)),
                name => code.push(assign(name_expr(&name, line), None, value)),
            },
            "tuple" | "list" => {
                let items = children(p);
                if !items.is_empty() && items.iter().all(|i| i.kind() == "identifier") {
                    let names = items.iter().map(|i| name_expr(&self.text(*i), self.line(*i))).collect();
                    code.push(Stmt::Assign { targets: vec![Expr { line, kind: ExprKind::Tuple(names) }], hint: None, value: Some(value) });
                    return;
                }
                for (j, item) in items.into_iter().enumerate() {
                    let at = Expr { line, kind: ExprKind::Int(j) };
                    self.bind(item, Expr { line, kind: ExprKind::Index(Box::new(value.clone()), vec![at]) }, code);
                }
            }
            "map" => match self.struct_of(p) {
                Some(class) => {
                    let name = self.temp();
                    code.push(assign(name_expr(&name, line), Some(class), value));
                    self.keys(p, &name_expr(&name, line), code);
                }
                None => self.keys(p, &value, code),
            },
            "binary_operator" => match self.operator(p).as_str() {
                "=" => {
                    for side in [p.child_by_field_name("left"), p.child_by_field_name("right")].into_iter().flatten() {
                        self.bind(side, value.clone(), code);
                    }
                }
                "when" => {
                    if let Some(left) = p.child_by_field_name("left") {
                        self.bind(left, value, code);
                    }
                    if let Some(right) = p.child_by_field_name("right") {
                        code.push(Stmt::Expr(self.expr(right)));
                    }
                }
                // `"pier:" <> rest` and `[first | rest]` take a value apart.
                "<>" | "|" => {
                    for side in [p.child_by_field_name("left"), p.child_by_field_name("right")].into_iter().flatten() {
                        self.bind(side, Expr { line, kind: ExprKind::Nothing }, code);
                    }
                }
                // A test of `cond`, as `a > b`
                _ => code.push(Stmt::Expr(self.expr(p))),
            },
            // A test of `cond`, as `full?(ship)`
            "call" => code.push(Stmt::Expr(self.expr(p))),
            // `^ship` uses the ship.
            "unary_operator" => {
                if let Some(operand) = self.operand(p) {
                    code.push(Stmt::Expr(self.expr(operand)));
                }
            }
            _ => {}
        }
    }

    /// The keys of a map in a pattern, each a field that it reads of the value
    fn keys(&self, map: Node, value: &Expr, code: &mut Vec<Stmt>) {
        for (key, line, pattern) in self.pairs(map) {
            let read = Expr { line, kind: ExprKind::Attr(Box::new(value.clone()), key) };
            let before = code.len();
            self.bind(pattern, read.clone(), code);
            if code.len() == before {
                code.push(Stmt::Expr(read));
            }
        }
    }

    // ---------- code ----------

    fn statement(&self, node: Node, code: &mut Vec<Stmt>) {
        match node.kind() {
            "binary_operator" if self.operator(node) == "=" => {
                let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else { return };
                let value = self.expr(right);
                if left.kind() == "identifier" {
                    self.bind(left, value, code);
                    return;
                }
                let name = self.temp();
                let line = self.line(left);
                code.push(assign(name_expr(&name, line), None, value));
                self.bind(left, name_expr(&name, line), code);
            }
            "call" => {
                if self.module_call(node) {
                    return;
                }
                if let (Some(t), args, None) = call_parts(node)
                    && t.kind() == "identifier"
                    && IMPORTS.contains(&self.text(t).as_str())
                {
                    self.import(&self.text(t), &args.unwrap_or_default(), code);
                    return;
                }
                code.push(Stmt::Expr(self.expr(node)));
            }
            _ => code.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// The code of a `do` block, whose last value it gives back. Its `else`, `rescue` and other
    /// blocks are functions written in place, put first: the code after the value given back is
    /// not reached.
    fn block(&self, block: Node, code: &mut Vec<Stmt>) {
        let (others, items): (Vec<Node>, Vec<Node>) = children(block).into_iter().partition(|c| c.kind().ends_with("_block"));
        for other in others {
            let f = self.clauses(other, None);
            code.push(Stmt::Expr(Expr { line: self.line(other), kind: ExprKind::Func(Box::new(f)) }));
        }
        self.sequence(&items, None, code);
    }

    /// Statements one after the other, or the clauses `pattern -> code` of a `case`, which each
    /// take `subject` apart. Each clause is one branch, so that each one gives back its own value.
    fn sequence(&self, items: &[Node], subject: Option<&Expr>, code: &mut Vec<Stmt>) {
        let mut cases = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if item.kind() == "stab_clause" {
                let mut body = Vec::new();
                self.clause(*item, subject, &mut body);
                cases.push((Vec::new(), body));
            } else if i + 1 == items.len() && !matches!(item.kind(), "binary_operator" if self.operator(*item) == "=") {
                let is_import = item.kind() == "call"
                    && item.child_by_field_name("target").is_some_and(|t| IMPORTS.contains(&self.text(t).as_str()) || matches!(self.text(t).as_str(), "defmodule" | "defimpl" | "defprotocol"));
                match is_import {
                    true => self.statement(*item, code),
                    false => code.push(Stmt::Return(Some(self.expr(*item)), self.line(*item))),
                }
            } else {
                self.statement(*item, code);
            }
        }
        if let Some(first) = items.first().filter(|_| !cases.is_empty()) {
            let line = self.line(*first);
            code.push(Stmt::Match { subject: Expr { line, kind: ExprKind::Nothing }, cases });
        }
    }

    /// `pattern -> code`
    fn clause(&self, clause: Node, subject: Option<&Expr>, code: &mut Vec<Stmt>) {
        if let Some(left) = clause.child_by_field_name("left") {
            for pattern in children(left) {
                let value = subject.cloned().unwrap_or(Expr { line: self.line(pattern), kind: ExprKind::Nothing });
                self.bind(pattern, value, code);
            }
        }
        if let Some(right) = clause.child_by_field_name("right") {
            self.sequence(&children(right), None, code);
        }
    }

    /// A block of clauses as a function written in place
    fn clauses(&self, block: Node, subject: Option<&Expr>) -> Function {
        let line = self.line(block);
        let mut body = Vec::new();
        self.aliases.borrow_mut().push(HashMap::new());
        let (others, items): (Vec<Node>, Vec<Node>) = children(block).into_iter().partition(|c| c.kind().ends_with("_block"));
        for other in others {
            let f = self.clauses(other, None);
            body.push(Stmt::Expr(Expr { line: self.line(other), kind: ExprKind::Func(Box::new(f)) }));
        }
        self.sequence(&items, subject, &mut body);
        self.aliases.borrow_mut().pop();
        Function { name: "do".into(), line, end: self.end(block), params: Vec::new(), returns: None, decorators: Vec::new(), body, doc: None }
    }

    fn expr(&self, node: Node) -> Expr {
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => match self.text(node).as_str() {
                "__MODULE__" => return name_expr(&self.module().unwrap_or_default(), line),
                name => ExprKind::Name(name.to_string()),
            },
            "alias" => ExprKind::Name(self.full(&self.text(node))),
            "string" => {
                let mut parts = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "interpolation" => parts.extend(children(c).into_iter().map(|e| Part::Value(self.expr(e)))),
                        _ => parts.push(Part::Text(self.text(c))),
                    }
                }
                match parts.iter().all(|p| matches!(p, Part::Text(_))) {
                    true => ExprKind::Text(parts.into_iter().map(|p| if let Part::Text(t) = p { t } else { String::new() }).collect()),
                    false => ExprKind::Format(parts),
                }
            }
            "integer" => ExprKind::Int(self.text(node).replace('_', "").parse().unwrap_or(0)),
            "list" => ExprKind::List(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "tuple" => ExprKind::Tuple(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "keywords" => ExprKind::Dict(
                children(node)
                    .into_iter()
                    .filter_map(|pair| {
                        let key = pair.child_by_field_name("key")?;
                        let value = pair.child_by_field_name("value")?;
                        let name = self.text(key).trim_end().trim_end_matches(':').to_string();
                        Some((Some(Expr { line: self.line(key), kind: ExprKind::Text(name) }), self.expr(value)))
                    })
                    .collect(),
            ),
            "map" => return self.map(node),
            "call" => return self.call(node, None),
            "binary_operator" => return self.binary(node),
            "unary_operator" => return self.unary(node),
            "dot" => match self.module_name(node) {
                Some(name) => ExprKind::Name(name),
                None => ExprKind::Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
            },
            "access_call" => {
                let target = node.child_by_field_name("target").map(|t| self.expr(t)).unwrap_or(Expr { line, kind: ExprKind::Nothing });
                let key = node.child_by_field_name("key").map(|k| self.expr(k)).into_iter().collect();
                ExprKind::Index(Box::new(target), key)
            }
            "anonymous_function" => ExprKind::Func(Box::new(self.anonymous(node))),
            "block" => {
                let mut code = Vec::new();
                self.sequence(&children(node), None, &mut code);
                let f = Function { name: "do".into(), line, end: self.end(node), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
                ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new())
            }
            // `~s(<b>#{label(ship)}</b>)`: the code in it
            "sigil" => {
                let parts: Vec<Expr> = children(node).into_iter().filter(|c| c.kind() == "interpolation").flat_map(children).map(|e| self.expr(e)).collect();
                match parts.is_empty() {
                    true => ExprKind::Plain,
                    false => ExprKind::Format(parts.into_iter().map(Part::Value).collect()),
                }
            }
            "atom" | "quoted_atom" | "float" | "boolean" | "nil" | "char" | "charlist" => ExprKind::Plain,
            _ => ExprKind::Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    /// `%Ship{name: x}`, `%{ship | name: x}` and `%{a: 1}`
    fn map(&self, node: Node) -> Expr {
        let line = self.line(node);
        let fields: Vec<Arg> = self.pairs(node).into_iter().map(|(key, _, value)| Arg { name: Some(key), spread: false, value: self.expr(value) }).collect();
        let update = children(node)
            .into_iter()
            .filter(|c| c.kind() == "map_content")
            .flat_map(children)
            .find(|c| c.kind() == "binary_operator" && self.operator(*c) == "|")
            .and_then(|u| u.child_by_field_name("left"))
            .map(|o| self.expr(o));
        let object = match (self.struct_of(node), update) {
            (Some(class), Some(object)) => Expr { line, kind: ExprKind::Cast(Box::new(object), Box::new(class)) },
            (Some(class), None) => Expr { line: class.line, kind: ExprKind::Call(Box::new(class), Vec::new()) },
            (None, Some(object)) => object,
            (None, None) => {
                let items = children(node).into_iter().filter(|c| c.kind() == "map_content").flat_map(children).map(|c| (None, self.expr(c))).collect();
                return Expr { line, kind: ExprKind::Dict(items) };
            }
        };
        match fields.is_empty() {
            true => object,
            false => Expr { line, kind: ExprKind::Init(Box::new(object), fields) },
        }
    }

    /// A call. `piped` is the value that `|>` gives it first.
    fn call(&self, node: Node, piped: Option<Expr>) -> Expr {
        let line = self.line(node);
        let (target, args, block) = call_parts(node);
        let Some(target) = target else { return Expr { line, kind: ExprKind::Other(Vec::new()) } };
        let word = (target.kind() == "identifier").then(|| self.text(target)).unwrap_or_default();
        let written = args.clone().unwrap_or_default();
        let mut given: Vec<Arg> = piped.into_iter().map(arg).collect();
        // `with {:ok, s} <- find(x) do`: what each pattern binds, for the code of the block
        let mut bound = Vec::new();
        for a in &written {
            match a.kind() {
                "binary_operator" if self.operator(*a) == "<-" && matches!(word.as_str(), "with" | "for") => {
                    let (Some(left), Some(right)) = (a.child_by_field_name("left"), a.child_by_field_name("right")) else { continue };
                    let value = self.expr(right);
                    let value = match word.as_str() {
                        "for" => Expr { line: value.line, kind: ExprKind::Index(Box::new(value), vec![Expr { line, kind: ExprKind::Int(0) }]) },
                        _ => value,
                    };
                    // The value is read once, also when the pattern binds nothing, as `true <- full?(ship)`.
                    let (name, at) = (self.temp(), self.line(left));
                    bound.push(assign(name_expr(&name, at), None, value));
                    self.bind(left, name_expr(&name, at), &mut bound);
                    given.push(arg(Expr { line: self.line(*a), kind: ExprKind::Nothing }));
                }
                _ => given.push(arg(self.expr(*a))),
            }
        }
        if let Some(b) = block {
            let subject = match word.as_str() {
                "case" => given.first().map(|a| a.value.clone()),
                _ => None,
            };
            let mut f = self.clauses(b, subject.as_ref());
            bound.append(&mut f.body);
            f.body = bound;
            given.push(arg(Expr { line: self.line(b), kind: ExprKind::Func(Box::new(f)) }));
        } else if !bound.is_empty() {
            let f = Function { name: "do".into(), line, end: line, params: Vec::new(), returns: None, decorators: Vec::new(), body: bound, doc: None };
            given.push(arg(Expr { line, kind: ExprKind::Func(Box::new(f)) }));
        }
        let count = given.len();
        let kind = match target.kind() {
            "identifier" => ExprKind::Call(Box::new(name_expr(&format!("{word}/{count}"), self.line(target))), given),
            "dot" => {
                let left = target.child_by_field_name("left");
                match (left, target.child_by_field_name("right")) {
                    // `f.(x)`: the function that a name holds
                    (Some(left), None) => ExprKind::Call(Box::new(self.expr(left)), given),
                    (Some(left), Some(right)) => {
                        let module = self.module_name(left);
                        match module {
                            // `ship.name`: a field
                            None if args.is_none() && given.is_empty() => ExprKind::Attr(Box::new(self.expr(left)), self.text(right)),
                            _ => {
                                let object = match module {
                                    Some(m) => name_expr(&m, self.line(left)),
                                    None => self.expr(left),
                                };
                                let callee = Expr { line: self.line(right), kind: ExprKind::Attr(Box::new(object), format!("{}/{count}", self.text(right))) };
                                ExprKind::Call(Box::new(callee), given)
                            }
                        }
                    }
                    _ => ExprKind::Other(given.into_iter().map(|a| a.value).collect()),
                }
            }
            _ => {
                let mut parts = vec![self.expr(target)];
                parts.extend(given.into_iter().map(|a| a.value));
                ExprKind::Other(parts)
            }
        };
        Expr { line, kind }
    }

    fn binary(&self, node: Node) -> Expr {
        let line = self.line(node);
        let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
            return Expr { line, kind: ExprKind::Other(Vec::new()) };
        };
        let op = self.operator(node);
        match op.as_str() {
            // `x |> f(y)` is `f(x, y)`.
            "|>" => {
                let first = self.expr(left);
                match right.kind() {
                    "call" => self.call(right, Some(first)),
                    // The call is on the line of its name, which may be below the start of the pipe.
                    "identifier" => {
                        let (name, line) = (format!("{}/1", self.text(right)), self.line(right));
                        Expr { line, kind: ExprKind::Call(Box::new(name_expr(&name, line)), vec![arg(first)]) }
                    }
                    _ => Expr { line, kind: ExprKind::Other(vec![first, self.expr(right)]) },
                }
            }
            "=" | "<-" => self.expr(right),
            "\\\\" => self.expr(left),
            _ => Expr { line, kind: ExprKind::Binary(op, Box::new(self.expr(left)), Box::new(self.expr(right))) },
        }
    }

    fn unary(&self, node: Node) -> Expr {
        let line = self.line(node);
        let Some(operand) = self.operand(node) else { return Expr { line, kind: ExprKind::Plain } };
        match self.operator(node).as_str() {
            // `&Ship.label/1` and `&label/1`: the function itself
            "&" => {
                if operand.kind() == "binary_operator"
                    && self.operator(operand) == "/"
                    && let (Some(f), Some(n)) = (operand.child_by_field_name("left"), operand.child_by_field_name("right"))
                    && n.kind() == "integer"
                {
                    let count = self.text(n);
                    match f.kind() {
                        "identifier" => return name_expr(&format!("{}/{count}", self.text(f)), self.line(f)),
                        "call" => {
                            if let (Some(t), None, None) = call_parts(f)
                                && t.kind() == "dot"
                                && let (Some(left), Some(right)) = (t.child_by_field_name("left"), t.child_by_field_name("right"))
                            {
                                let object = match self.module_name(left) {
                                    Some(m) => name_expr(&m, self.line(left)),
                                    None => self.expr(left),
                                };
                                return Expr { line: self.line(right), kind: ExprKind::Attr(Box::new(object), format!("{}/{count}", self.text(right))) };
                            }
                        }
                        _ => {}
                    }
                }
                self.expr(operand)
            }
            // `@name` is a value that the module keeps.
            "@" => Expr { line, kind: ExprKind::Plain },
            _ => self.expr(operand),
        }
    }

    /// `fn x -> ... end`. Each clause after the first takes apart what the first one is given.
    /// Each clause is one branch, so that each one gives back its own value.
    fn anonymous(&self, node: Node) -> Function {
        let line = self.line(node);
        let mut params = Vec::new();
        let mut cases = Vec::new();
        self.aliases.borrow_mut().push(HashMap::new());
        for (n, clause) in children(node).into_iter().filter(|c| c.kind() == "stab_clause").enumerate() {
            let mut body = Vec::new();
            let patterns = clause.child_by_field_name("left").map(children).unwrap_or_default();
            for (i, p) in patterns.into_iter().enumerate() {
                let p = match p.kind() {
                    "binary_operator" if self.operator(p) == "when" => {
                        if let Some(g) = p.child_by_field_name("right") {
                            body.push(Stmt::Expr(self.expr(g)));
                        }
                        p.child_by_field_name("left").unwrap_or(p)
                    }
                    _ => p,
                };
                match (n, params.get(i)) {
                    (0, _) => params.push(self.param(p, i, None, &mut body)),
                    (_, Some(given)) => {
                        let value = name_expr(&given.name, self.line(p));
                        self.bind(p, value, &mut body);
                    }
                    _ => {}
                }
            }
            if let Some(right) = clause.child_by_field_name("right") {
                self.sequence(&children(right), None, &mut body);
            }
            cases.push((Vec::new(), body));
        }
        self.aliases.borrow_mut().pop();
        let body = match cases.len() {
            0 => Vec::new(),
            1 => cases.pop().map(|(_, body)| body).unwrap_or_default(),
            _ => vec![Stmt::Match { subject: Expr { line, kind: ExprKind::Nothing }, cases }],
        };
        Function { name: "fn".into(), line, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ok(source: &str) -> Module {
        let m = read(source).unwrap();
        assert!(!m.has_errors, "the test code does not read");
        m
    }

    fn classes(m: &Module) -> Vec<&Class> {
        m.body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect()
    }

    fn functions(c: &Class) -> Vec<&Function> {
        c.body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    /// Modules are named in full, nested ones too, and functions with how many arguments they take.
    #[test]
    fn modules_and_functions() {
        let m = read_ok(
            "defmodule Wharf.Ship do\n  defstruct [:name, decks: 2]\n  def sail(ship, knots \\\\ 10), do: ship\n  defp tie(a, :loose), do: a\n  defp tie(a, b), do: b\n  defmodule Hull do\n    def patch(n), do: n\n  end\nend\n",
        );
        let names: Vec<&str> = classes(&m).iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Wharf.Ship.Hull", "Wharf.Ship"]);
        assert!(m.spaces.iter().any(|(n, s, _)| n == "Wharf.Ship" && s.is_empty()));
        let ship = classes(&m)[1];
        let names: Vec<&str> = functions(ship).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["sail/1", "sail/2", "tie/2", "tie/2"]);
        let fields = ship.body.iter().filter(|s| matches!(s, Stmt::Assign { .. })).count();
        assert_eq!(fields, 2);
    }

    /// An alias is written in full, and a pipe gives the call its first argument.
    #[test]
    fn aliases_and_pipes() {
        let m = read_ok("defmodule Pier do\n  alias Wharf.Ship\n  def go(s), do: s |> Ship.sail(2)\nend\n");
        assert!(matches!(&m.body[0], Stmt::Import { dotted, .. } if dotted == "\0Wharf.Ship"));
        let pier = classes(&m)[0];
        let go = functions(pier)[0];
        let Some(Stmt::Return(Some(Expr { kind: ExprKind::Call(callee, args), .. }), _)) = go.body.last() else { panic!("no call") };
        assert_eq!(args.len(), 2);
        let ExprKind::Attr(module, name) = &callee.kind else { panic!("no attribute") };
        assert_eq!(name, "sail/2");
        assert!(matches!(&module.kind, ExprKind::Name(n) if n == "Wharf.Ship"));
    }

    /// `ELIXIR_FILE=<file> cargo test print_tree -- --ignored --nocapture` prints the syntax tree of one
    /// file, and `ELIXIR_ALL=1` its words too.
    #[test]
    #[ignore]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("ELIXIR_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter::Language::new(tree_sitter_elixir::LANGUAGE)).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if c.is_named() || std::env::var("ELIXIR_ALL").is_ok() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }
}
