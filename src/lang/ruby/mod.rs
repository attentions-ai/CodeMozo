//! Reads Ruby with tree-sitter, into the same facts as Python.
//!
//! - A class and a module are classes; a module has the decorator `module`. The parent of a class
//!   comes last among its parents, after the modules it includes, the last included first, so
//!   that the order of its parents is Ruby's. A module that it extends is a parent named
//!   `extend`: it gives its methods to the class, not to its objects. `extend self` and
//!   `module_function` make a module extend itself.
//! - `class A::B::C` is the class `C` inside `B` inside `A`, which this file does not declare:
//!   `A` and `B` here have the decorator `path!`. A class that many files open is one class, of
//!   which each file holds a part.
//! - A method gets `self` as its first parameter, as Python's. A method of the class itself, as
//!   `def self.make` or one inside `class << self`, is named `self.make` and has the decorator
//!   `classmethod`, so that `Ship.make` and `ship.make` are told apart.
//! - A name that is no local variable calls a method of `self`. `@name` is the field `@name` of
//!   `self`, and `attr_reader :name` a method `name` that gives it.
//! - A constant is looked up the way Ruby does, by the linker: in the classes around the code,
//!   then in the parents of the nearest one, then at the top. `::Name` is only at the top.
//! - `Ship.new(...)` makes a ship: the linker calls `Ship.self.new` when there is one, and
//!   `initialize` otherwise.
//! - A block is a function written in place. The value of a method or a block is its last
//!   expression.
//! - The grammar does not know two forms of Ruby 3.1: a block passed on without a name, as
//!   `def each(&) = items.each(&)`, and a method of one line whose code is a call without
//!   brackets, as `def call = raise NotImplementedError`. When a file does not read in full, those
//!   are written as `&__block` and `def call = (raise NotImplementedError)` on the same line, and
//!   the file is read again.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use tree_sitter::{Node, Parser};
use super::{Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "Ruby",
    claims: |name| ends(name, &[".rb", ".rake"]),
    // Gems that Bundler installs into the project
    skip: |path, _| path.split('/').rev().skip(1).any(|d| d == "vendor" || d == ".bundle"),
    read: |source, _| one(read(source)),
    mark: "  # ",
    builtin: |name| BUILTINS.contains(&name.trim_start_matches(ROOT)),
    settings: &["ENV.fetch"],
    setting_maps: &["ENV"],
    ..Spec::DEFAULT
};


/// The object that code runs on
pub const SELF: &str = "self";

/// How a method of the class itself is named, as `self.make`
pub const OWN: &str = "self.";

/// How a name written from the top is written, as `::Ship`
pub const ROOT: &str = "::";

/// The decorator of a class that `class A::B` only passes through
pub const PATH: &str = "path!";

/// The name of a parent that a class extends
pub const EXTEND: &str = "extend";

/// The constants that Ruby and its standard library give
pub const BUILTINS: &[&str] = &[
    "Object", "BasicObject", "Module", "Class", "Kernel", "Comparable", "Enumerable", "Enumerator", "String", "Symbol",
    "Integer", "Float", "Numeric", "Rational", "Complex", "Array", "Hash", "Range", "Regexp", "MatchData", "Proc",
    "Method", "UnboundMethod", "NilClass", "TrueClass", "FalseClass", "Struct", "Data", "Time", "Date", "DateTime", "IO",
    "File", "Dir", "Exception", "StandardError", "RuntimeError", "ArgumentError", "TypeError", "NameError",
    "NoMethodError", "KeyError", "IndexError", "StopIteration", "NotImplementedError", "LoadError", "ScriptError",
    "SystemExit", "Interrupt", "SignalException", "ZeroDivisionError", "FrozenError", "RangeError", "IOError",
    "EOFError", "SecurityError", "SystemCallError", "Errno", "Encoding", "ObjectSpace", "GC", "Process", "Signal",
    "Thread", "Mutex", "Queue", "ConditionVariable", "Fiber", "Marshal", "Math", "Random", "Set", "JSON", "URI", "CGI",
    "ERB", "Logger", "StringIO", "Tempfile", "Pathname", "OpenStruct", "SecureRandom", "Digest", "Base64", "BigDecimal",
    "Forwardable", "Singleton", "Monitor", "MonitorMixin", "Timeout", "Benchmark", "YAML", "Psych", "Socket", "Net",
    "OpenSSL", "Zlib", "Ractor", "Warning", "ENV", "ARGV", "ARGF", "STDOUT", "STDERR", "STDIN", "DATA", "RUBY_VERSION",
    "RUBY_ENGINE", "RUBY_PLATFORM", "RUBY_PATCHLEVEL", "RUBY_RELEASE_DATE", "TOPLEVEL_BINDING", "Gem", "Bundler",
    "puts", "p", "pp", "print", "printf", "raise", "fail", "require", "require_relative", "load", "autoload", "loop",
    "lambda", "proc", "format", "sprintf", "catch", "throw", "sleep", "rand", "srand", "warn", "exit", "exit!", "abort",
    "at_exit", "binding", "block_given?", "caller", "caller_locations", "gets", "open", "system", "spawn", "trap",
    "Integer", "Float", "Array", "Hash", "Rational", "Complex", "__method__", "__dir__", "freeze", "frozen?", "is_a?",
    "kind_of?", "instance_of?", "respond_to?", "send", "public_send", "__send__", "method", "methods", "define_method",
    "instance_variable_get", "instance_variable_set", "instance_variable_defined?", "instance_variables", "class",
    "singleton_class", "tap", "then", "dup", "clone", "hash", "inspect", "to_s", "nil?", "equal?", "eql?", "object_id",
    "extend", "include", "prepend", "attr_reader", "attr_writer", "attr_accessor", "attr", "private", "public",
    "protected", "module_function", "alias_method", "private_constant", "private_class_method", "public_class_method",
    "instance_eval", "instance_exec", "class_eval", "class_exec", "module_eval", "const_get", "const_set",
    "const_defined?", "define_singleton_method", "remove_method", "undef_method", "method_missing",
    "respond_to_missing?", "ruby2_keywords", "using", "refine", "itself", "display", "enum_for", "to_enum",
];

/// Whether a file is the code of a gem, which other repositories load: it is in a `lib` folder,
/// and not in one of tests or examples. A repository sees its own files and the gems of others.
pub fn is_gem(path: &str) -> bool {
    let dirs: Vec<&str> = path.split('/').collect();
    let dirs = &dirs[..dirs.len().saturating_sub(1)];
    dirs.contains(&"lib") && !dirs.iter().any(|d| matches!(*d, "spec" | "test" | "tests" | "example" | "examples"))
}

pub fn has_decorator(c: &Class, name: &str) -> bool {
    c.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == name))
}

/// Whether a name is a constant's, as `Ship` or `::Ship`
pub fn is_constant(name: &str) -> bool {
    name.trim_start_matches(ROOT).starts_with(|c: char| c.is_ascii_uppercase())
}

/// What `self.name` is when the class has no method of that name: one that every object has
pub fn is_object_method(name: &str) -> bool {
    BUILTINS.contains(&name) && name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
}

pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_ruby::LANGUAGE.into())?;
    let mut tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let mended = tree.root_node().has_error().then(|| mend(source)).flatten();
    let mut source = source;
    if let Some(mended) = &mended
        && let Some(again) = parser.parse(mended, None)
        && errors(again.root_node()) < errors(tree.root_node())
    {
        tree = again;
        source = mended;
    }
    let root = tree.root_node();
    let reader = Reader { source, ..Reader::default() };
    reader.scopes.borrow_mut().push(Scope { gate: true, names: HashSet::new() });
    let body = reader.statements(root, Tail::Drop);
    let lines = source.lines().count() as Line;
    Ok(Module { body, doc: None, lines, has_errors: root.has_error(), ..Module::default() })
}

fn errors(node: Node) -> usize {
    let mut cursor = node.walk();
    let inner: usize = node.children(&mut cursor).map(errors).sum();
    inner + usize::from(node.is_error() || node.is_missing())
}

/// Writes the forms of Ruby 3.1 that the grammar does not know as forms that it does, on the
/// same lines: `(&)` as `(&__block)`, and `def x = call arg` as `def x = (call arg)`.
fn mend(source: &str) -> Option<String> {
    let mut changed = false;
    // `&` alone between `(` or `,` and `)` or `,`, which may be on the next line
    let chars: Vec<char> = source.chars().collect();
    let mut named = String::with_capacity(source.len() + 64);
    for (i, c) in chars.iter().enumerate() {
        named.push(*c);
        if *c != '&' {
            continue;
        }
        let before = chars[..i].iter().rev().find(|c| !c.is_whitespace());
        let after = chars[i + 1..].iter().find(|c| !c.is_whitespace());
        if matches!(before, Some('(' | ',')) && matches!(after, Some(')' | ',')) {
            named.push_str("__block");
            changed = true;
        }
    }
    let mut out = String::with_capacity(named.len() + 64);
    for line in named.split_inclusive('\n') {
        // `def name(params) = call arg, arg`
        let body = line.trim_end_matches(['\n', '\r']);
        let ending = &line[body.len()..];
        if let Some(at) = endless_body(body) {
            let (head, rest) = body.split_at(at);
            // A comment at the end stays after the bracket.
            let (rest, comment) = rest.split_at(comment_at(rest).unwrap_or(rest.len()));
            let ending = &format!("{comment}{ending}");
            let rest = rest.trim();
            let call = rest.split_once(' ').is_some_and(|(word, _)| {
                word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '?' | '!')) && word.starts_with(|c: char| c.is_ascii_lowercase())
            });
            if call && balanced(rest) && !rest.ends_with([',', '\\']) {
                out.push_str(&format!("{head}({rest}){ending}"));
                changed = true;
                continue;
            }
        }
        out.push_str(line);
    }
    changed.then_some(out)
}

/// Where the code of a method of one line starts, after `def name(params) =`
fn endless_body(line: &str) -> Option<usize> {
    let start = line.len() - line.trim_start().len();
    let rest = line[start..].strip_prefix("def ")?;
    let mut depth = 0i32;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '=' if depth == 0 => {
                let next = rest[i + 1..].chars().next();
                let prev = rest[..i].chars().last();
                // `def ==(other)` and `def x=(v)` are no endless methods.
                if matches!(next, Some(' ')) && matches!(prev, Some(' ' | ')')) {
                    return Some(start + 4 + i + 1);
                }
                return None;
            }
            '#' if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// Where a comment starts on a line of code, outside any string
fn comment_at(text: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => return Some(i),
            _ => {}
        }
    }
    None
}

fn balanced(text: &str) -> bool {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0 && quote.is_none()
}

#[derive(Clone, Copy, PartialEq)]
enum Tail {
    Drop,
    Return,
}

/// The local variables of a method or a block. A method sees none of the code around it.
struct Scope {
    gate: bool,
    names: HashSet<String>,
}

/// A class or a module being read: what it includes, extends and prepends
#[derive(Default)]
struct Opened {
    name: String,
    includes: Vec<Expr>,
    prepends: Vec<Expr>,
    extends: Vec<Expr>,
}

#[derive(Default)]
struct Reader<'s> {
    source: &'s str,
    scopes: RefCell<Vec<Scope>>,
    classes: RefCell<Vec<Opened>>,
    /// Inside `class << self`
    singleton: Cell<bool>,
    /// The number of methods around the code
    methods: Cell<usize>,
    /// The number of blocks around the code, inside the nearest method
    blocks: Cell<usize>,
    temps: Cell<usize>,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|c| c.kind() != "comment").collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn arg(value: Expr) -> Arg {
    Arg { name: None, spread: false, value }
}

fn decorator(name: &str, line: Line) -> Expr {
    name_expr(name, line)
}

impl Reader<'_> {
    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].to_string()
    }

    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1
    }

    fn end(&self, node: Node) -> Line {
        node.end_position().row as Line + 1
    }

    fn other(&self, node: Node) -> Expr {
        let parts = children(node).into_iter().filter(|c| c.kind() != "heredoc_body").map(|c| self.expr(c)).collect();
        Expr { line: self.line(node), kind: ExprKind::Other(parts) }
    }

    /// The comments right above a definition
    fn doc(&self, node: Node) -> Option<String> {
        let mut lines = Vec::new();
        let mut below = node.start_position().row;
        let mut at = node.prev_sibling();
        while let Some(n) = at.filter(|n| n.kind() == "comment" && n.end_position().row + 1 == below) {
            let text = self.text(n);
            let Some(doc) = text.strip_prefix('#') else { break };
            lines.push(doc.trim().to_string());
            below = n.start_position().row;
            at = n.prev_sibling();
        }
        lines.reverse();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    // ---------- local variables ----------

    fn open_scope(&self, gate: bool) {
        self.scopes.borrow_mut().push(Scope { gate, names: HashSet::new() });
    }

    fn close_scope(&self) {
        self.scopes.borrow_mut().pop();
    }

    fn declare(&self, name: &str) {
        if let Some(scope) = self.scopes.borrow_mut().last_mut() {
            scope.names.insert(name.to_string());
        }
    }

    fn is_local(&self, name: &str) -> bool {
        for scope in self.scopes.borrow().iter().rev() {
            if scope.names.contains(name) {
                return true;
            }
            if scope.gate {
                break;
            }
        }
        // A block's own parameters without names: `it`, `_1`, `_2`, ...
        self.blocks.get() > 0 && (name == "it" || name.strip_prefix('_').is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit()))
    }

    fn temp(&self) -> String {
        let n = self.temps.get();
        self.temps.set(n + 1);
        format!("_tmp{n}")
    }

    // ---------- statements ----------

    fn statements(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let mut out = Vec::new();
        let all = children(node);
        let last = all.iter().rposition(|c| !matches!(c.kind(), "heredoc_body" | "empty_statement" | "uninterpreted"));
        for (i, child) in all.iter().enumerate() {
            let tail = if Some(i) == last { tail } else { Tail::Drop };
            out.extend(self.statement(*child, tail));
        }
        out
    }

    /// The code of a body that can hold `rescue`, `else` and `ensure`, as that of a method
    fn body(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let all = children(node);
        if !all.iter().any(|c| matches!(c.kind(), "rescue" | "ensure")) {
            return self.statements(node, tail);
        }
        let (mut body, mut catches, mut other, mut last) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let main: Vec<Node> = all.iter().copied().filter(|c| !matches!(c.kind(), "rescue" | "else" | "ensure")).collect();
        let has_else = all.iter().any(|c| c.kind() == "else");
        for (i, c) in main.iter().enumerate() {
            let tail = if i + 1 == main.len() && !has_else { tail } else { Tail::Drop };
            body.extend(self.statement(*c, tail));
        }
        for c in all {
            match c.kind() {
                "rescue" => catches.push(self.rescue(c, tail)),
                "else" => other = self.statements(c, tail),
                "ensure" => last = self.statements(c, Tail::Drop),
                _ => {}
            }
        }
        vec![Stmt::Try { body, catches, other, last }]
    }

    fn rescue(&self, node: Node, tail: Tail) -> Catch {
        let error = node.child_by_field_name("exceptions").map(|e| {
            let all: Vec<Expr> = children(e).into_iter().map(|c| self.expr(c)).collect();
            match all.len() {
                1 => all.into_iter().next().unwrap_or_else(|| name_expr("StandardError", self.line(e))),
                _ => Expr { line: self.line(e), kind: ExprKind::Tuple(all) },
            }
        });
        let known_as = node.child_by_field_name("variable").and_then(|v| children(v).into_iter().next()).map(|v| {
            let name = self.text(v);
            self.declare(&name);
            name
        });
        let body = node.child_by_field_name("body").map(|b| self.statements(b, tail)).unwrap_or_default();
        Catch { error, known_as, body }
    }

    fn statement(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        match node.kind() {
            "class" | "module" => vec![Stmt::Class(self.class(node))],
            "singleton_class" => self.singleton_class(node),
            "method" => vec![Stmt::Function(self.method(node))],
            "singleton_method" => vec![Stmt::Function(self.singleton_method(node))],
            // `module_function` alone, for the methods below it
            "identifier" if self.text(node) == "module_function" && self.in_class() && self.methods.get() == 0 && self.blocks.get() == 0 => {
                self.extend_itself(line);
                Vec::new()
            }
            "assignment" => self.assignment(node, tail),
            "operator_assignment" => self.operator_assignment(node, tail),
            "if" | "unless" => vec![self.if_statement(node, tail)],
            "if_modifier" | "unless_modifier" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                let body = node.child_by_field_name("body").map(|b| self.statement(b, tail)).unwrap_or_default();
                vec![Stmt::If { test, body, other: Vec::new() }]
            }
            "while" | "until" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                let body = node.child_by_field_name("body").map(|b| self.statements(b, Tail::Drop)).unwrap_or_default();
                vec![Stmt::While { test, body, other: Vec::new() }]
            }
            "while_modifier" | "until_modifier" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                let body = node.child_by_field_name("body").map(|b| self.statement(b, Tail::Drop)).unwrap_or_default();
                vec![Stmt::While { test, body, other: Vec::new() }]
            }
            "for" => {
                let over = node.child_by_field_name("value").and_then(|v| children(v).into_iter().next()).map(|v| self.expr(v));
                let target = node.child_by_field_name("pattern").map(|p| self.target(p)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                let body = node.child_by_field_name("body").map(|b| self.statements(b, Tail::Drop)).unwrap_or_default();
                vec![Stmt::For { target, over: over.unwrap_or(Expr { line, kind: ExprKind::Plain }), body, other: Vec::new() }]
            }
            "case" => vec![self.case(node, tail)],
            "case_match" => vec![self.case_match(node, tail)],
            "begin" => self.body(node, tail),
            "parenthesized_statements" | "begin_block" | "end_block" => self.statements(node, tail),
            "rescue_modifier" => {
                let body = node.child_by_field_name("body").map(|b| self.statement(b, tail)).unwrap_or_default();
                let handler = node.child_by_field_name("handler").map(|h| self.expr(h));
                let caught = handler.map(|h| if tail == Tail::Return { Stmt::Return(Some(h), line) } else { Stmt::Expr(h) });
                vec![Stmt::Try { body, catches: vec![Catch { error: None, known_as: None, body: caught.into_iter().collect() }], other: Vec::new(), last: Vec::new() }]
            }
            "return" => vec![Stmt::Return(self.values(node), line)],
            // `next x` gives `x` from a block.
            "next" if self.blocks.get() > 0 => vec![Stmt::Return(self.values(node), line)],
            "next" | "break" | "redo" | "retry" => {
                let mut out: Vec<Stmt> = self.values(node).into_iter().map(Stmt::Expr).collect();
                out.push(Stmt::Jump);
                out
            }
            "alias" => {
                let new = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                let old = node.child_by_field_name("alias").map(|n| self.text(n)).unwrap_or_default();
                self.alias(&new, &old, line).into_iter().collect()
            }
            "undef" | "comment" | "empty_statement" | "uninterpreted" => Vec::new(),
            "heredoc_body" => self.heredoc(node).into_iter().map(Stmt::Expr).collect(),
            "call" if let Some(stmts) = self.class_call(node) => stmts,
            _ => {
                let value = self.expr(node);
                match tail {
                    Tail::Return => vec![Stmt::Return(Some(value), line)],
                    Tail::Drop => vec![Stmt::Expr(value)],
                }
            }
        }
    }

    /// What `return`, `next` and `break` give
    fn values(&self, node: Node) -> Option<Expr> {
        let list = children(node).into_iter().find(|c| c.kind() == "argument_list")?;
        let mut all: Vec<Expr> = self.args(list).into_iter().map(|a| a.value).collect();
        match all.len() {
            0 => None,
            1 => all.pop(),
            _ => Some(Expr { line: self.line(list), kind: ExprKind::List(all) }),
        }
    }

    fn if_statement(&self, node: Node, tail: Tail) -> Stmt {
        let line = self.line(node);
        let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: ExprKind::Plain });
        let body = node.child_by_field_name("consequence").map(|b| self.statements(b, tail)).unwrap_or_default();
        let other = match node.child_by_field_name("alternative") {
            Some(a) if a.kind() == "elsif" => vec![self.if_statement(a, tail)],
            Some(a) => self.statements(a, tail),
            None => Vec::new(),
        };
        Stmt::If { test, body, other }
    }

    /// `case x when A then ... end`: each `when` is a test of `x`
    fn case(&self, node: Node, tail: Tail) -> Stmt {
        let line = self.line(node);
        let mut tests = Vec::new();
        if let Some(value) = node.child_by_field_name("value") {
            tests.push(self.expr(value));
        }
        let mut branches = Vec::new();
        let mut other = Vec::new();
        for c in children(node) {
            match c.kind() {
                "when" => {
                    let patterns: Vec<Expr> = children(c)
                        .into_iter()
                        .filter(|p| p.kind() == "pattern")
                        .flat_map(|p| children(p).into_iter().map(|x| self.expr(x)).collect::<Vec<_>>())
                        .collect();
                    let body = c.child_by_field_name("body").map(|b| self.statements(b, tail)).unwrap_or_default();
                    branches.push((Expr { line: self.line(c), kind: ExprKind::Other(patterns) }, body));
                }
                "else" => other = self.statements(c, tail),
                _ => {}
            }
        }
        let mut stmt = other;
        for (test, body) in branches.into_iter().rev() {
            stmt = vec![Stmt::If { test, body, other: stmt }];
        }
        let test = Expr { line, kind: ExprKind::Other(tests) };
        Stmt::If { test, body: stmt, other: Vec::new() }
    }

    /// `case x in pattern then ... end`: a pattern sets the names it binds.
    fn case_match(&self, node: Node, tail: Tail) -> Stmt {
        let line = self.line(node);
        let value = node.child_by_field_name("value").map(|v| self.expr(v));
        let mut branches = Vec::new();
        let mut other = Vec::new();
        for c in children(node) {
            match c.kind() {
                "in_clause" => {
                    let mut uses = Vec::new();
                    if let Some(p) = c.child_by_field_name("pattern") {
                        self.pattern(p, &mut uses);
                    }
                    if let Some(g) = c.child_by_field_name("guard") {
                        uses.extend(children(g).into_iter().map(|x| self.expr(x)));
                    }
                    let body = c.child_by_field_name("body").map(|b| self.statements(b, tail)).unwrap_or_default();
                    branches.push((Expr { line: self.line(c), kind: ExprKind::Other(uses) }, body));
                }
                "else" => other = self.statements(c, tail),
                _ => {}
            }
        }
        let mut stmt = other;
        for (test, body) in branches.into_iter().rev() {
            stmt = vec![Stmt::If { test, body, other: stmt }];
        }
        Stmt::If { test: Expr { line, kind: ExprKind::Other(value.into_iter().collect()) }, body: stmt, other: Vec::new() }
    }

    /// The constants and values that a pattern names; the names it binds become locals.
    fn pattern(&self, node: Node, uses: &mut Vec<Expr>) {
        match node.kind() {
            "identifier" => self.declare(&self.text(node)),
            "constant" | "scope_resolution" => uses.push(self.expr(node)),
            "keyword_pattern" => {
                match node.child_by_field_name("value") {
                    Some(v) => self.pattern(v, uses),
                    // `in {name:}` binds `name`.
                    None => {
                        if let Some(k) = node.child_by_field_name("key") {
                            self.declare(self.text(k).trim_end_matches(':'));
                        }
                    }
                }
            }
            "variable_reference_pattern" | "expression_reference_pattern" => uses.extend(children(node).into_iter().map(|c| self.expr(c))),
            "string" | "simple_symbol" | "integer" | "float" | "nil" | "true" | "false" | "regex" | "range" => {}
            _ => {
                for c in children(node) {
                    self.pattern(c, uses);
                }
            }
        }
    }

    fn heredoc(&self, node: Node) -> Vec<Expr> {
        children(node).into_iter().filter(|c| c.kind() == "interpolation").map(|c| self.interpolation(c)).collect()
    }

    // ---------- classes and methods ----------

    /// The constants of a class's name: `A::B::C` is `A`, `B` and `C`.
    fn segments(&self, node: Node) -> Vec<String> {
        match node.kind() {
            "scope_resolution" => {
                let mut out = match node.child_by_field_name("scope") {
                    Some(s) if matches!(s.kind(), "constant" | "scope_resolution") => self.segments(s),
                    _ => Vec::new(),
                };
                out.extend(node.child_by_field_name("name").map(|n| self.text(n)));
                out
            }
            _ => vec![self.text(node)],
        }
    }

    fn class(&self, node: Node) -> Class {
        let line = self.line(node);
        let end = self.end(node);
        let is_module = node.kind() == "module";
        let path = node.child_by_field_name("name").map(|n| self.segments(n)).unwrap_or_default();
        let name = path.last().cloned().unwrap_or_default();
        let parent = node
            .child_by_field_name("superclass")
            .and_then(|s| children(s).into_iter().next())
            .map(|s| self.expr(s));
        self.classes.borrow_mut().push(Opened { name: name.clone(), ..Opened::default() });
        self.open_scope(true);
        let (singleton, methods, blocks) = (self.singleton.replace(false), self.methods.replace(0), self.blocks.replace(0));
        let body = node.child_by_field_name("body").map(|b| self.body(b, Tail::Drop)).unwrap_or_default();
        self.singleton.set(singleton);
        self.methods.set(methods);
        self.blocks.set(blocks);
        self.close_scope();
        let opened = self.classes.borrow_mut().pop().unwrap_or_default();
        let mut bases: Vec<Arg> = opened.prepends.into_iter().rev().map(arg).collect();
        bases.extend(opened.includes.into_iter().rev().map(arg));
        bases.extend(parent.map(arg));
        bases.extend(opened.extends.into_iter().map(|value| Arg { name: Some(EXTEND.into()), spread: false, value }));
        let decorators = if is_module { vec![decorator("module", line)] } else { Vec::new() };
        let mut class = Class { name, line, end, bases, decorators, body, doc: self.doc(node) };
        // `class A::B` is `B` inside `A`, which only passes through here.
        for outer in path.iter().rev().skip(1) {
            let decorators = vec![decorator(PATH, line)];
            class = Class { name: outer.clone(), line, end, bases: Vec::new(), decorators, body: vec![Stmt::Class(class)], doc: None };
        }
        class
    }

    /// `class << self`: its methods are the class's own.
    fn singleton_class(&self, node: Node) -> Vec<Stmt> {
        let on_self = node.child_by_field_name("value").is_some_and(|v| v.kind() == "self");
        let Some(body) = node.child_by_field_name("body") else { return Vec::new() };
        if !on_self || self.classes.borrow().is_empty() {
            return self.statements(body, Tail::Drop);
        }
        let before = self.singleton.replace(true);
        let out = self.body(body, Tail::Drop);
        self.singleton.set(before);
        out
    }

    fn in_class(&self) -> bool {
        !self.classes.borrow().is_empty()
    }

    /// `module_function` and `extend self`: the methods of the module are its own too.
    fn extend_itself(&self, line: Line) {
        if let Some(opened) = self.classes.borrow_mut().last_mut()
            && !opened.extends.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if *n == opened.name))
        {
            opened.extends.push(name_expr(&opened.name, line));
        }
    }

    fn method(&self, node: Node) -> Function {
        let own = self.singleton.get();
        self.function(node, own)
    }

    /// `def self.make`, or `def Ship.make` inside `Ship`
    fn singleton_method(&self, node: Node) -> Function {
        let object = node.child_by_field_name("object");
        let own = object.is_some_and(|o| {
            o.kind() == "self" || self.classes.borrow().last().is_some_and(|c| c.name == self.text(o))
        });
        self.function(node, own && self.in_class())
    }

    fn function(&self, node: Node, own: bool) -> Function {
        let line = self.line(node);
        let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
        let in_class = self.in_class();
        let mut params = Vec::new();
        if in_class {
            params.push(Param { name: SELF.into(), line, hint: None, default: None, spread: false });
        }
        self.open_scope(true);
        let (methods, blocks) = (self.methods.get(), self.blocks.replace(0));
        self.methods.set(methods + 1);
        if let Some(list) = node.child_by_field_name("parameters") {
            params.extend(self.params(list));
        }
        let body = match node.child_by_field_name("body") {
            Some(b) if b.kind() == "body_statement" => self.body(b, Tail::Return),
            Some(b) => self.statement(b, Tail::Return),
            None => Vec::new(),
        };
        self.methods.set(methods);
        self.blocks.set(blocks);
        self.close_scope();
        let (name, decorators) = match own {
            true => (format!("{OWN}{name}"), vec![decorator("classmethod", line)]),
            false => (name, Vec::new()),
        };
        Function { name, line, end: self.end(node), params, returns: None, decorators, body, doc: self.doc(node) }
    }

    fn params(&self, list: Node) -> Vec<Param> {
        let mut out = Vec::new();
        for p in children(list) {
            let line = self.line(p);
            let named = |n: Option<Node>| n.map(|n| self.text(n));
            let (name, default, spread) = match p.kind() {
                "identifier" => (Some(self.text(p)), None, false),
                "optional_parameter" | "keyword_parameter" => {
                    let default = p.child_by_field_name("value").map(|v| self.expr(v));
                    (named(p.child_by_field_name("name")), default, false)
                }
                "splat_parameter" | "hash_splat_parameter" => (named(p.child_by_field_name("name")).or_else(|| Some(self.temp())), None, true),
                "block_parameter" => (named(p.child_by_field_name("name")).or_else(|| Some(self.temp())), None, false),
                "forward_parameter" => (Some("...".into()), None, true),
                "destructured_parameter" => {
                    for c in children(p) {
                        self.declare_all(c);
                    }
                    (Some(self.temp()), None, false)
                }
                _ => (None, None, false),
            };
            if let Some(name) = name {
                self.declare(&name);
                out.push(Param { name, line, hint: None, default, spread });
            }
        }
        out
    }

    /// Every name that a parameter or a target written as a list binds
    fn declare_all(&self, node: Node) {
        match node.kind() {
            "identifier" => self.declare(&self.text(node)),
            _ => {
                for c in children(node) {
                    self.declare_all(c);
                }
            }
        }
    }

    /// `alias_method :new, :old`: a method that calls the other one
    fn alias(&self, new: &str, old: &str, line: Line) -> Option<Stmt> {
        let clean = |s: &str| s.trim_start_matches(':').trim_matches('"').trim_matches('\'').to_string();
        let (new, old) = (clean(new), clean(old));
        if new.is_empty() || old.is_empty() || !self.in_class() {
            return None;
        }
        let own = self.singleton.get();
        let rest = Param { name: "args".into(), line, hint: None, default: None, spread: true };
        let callee = Expr { line, kind: ExprKind::Attr(Box::new(name_expr(SELF, line)), if own { format!("{OWN}{old}") } else { old }) };
        let args = vec![Arg { name: None, spread: true, value: name_expr("args", line) }];
        let body = vec![Stmt::Return(Some(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }), line)];
        let self_param = Param { name: SELF.into(), line, hint: None, default: None, spread: false };
        let (name, decorators) = match own {
            true => (format!("{OWN}{new}"), vec![decorator("classmethod", line)]),
            false => (new, Vec::new()),
        };
        Some(Stmt::Function(Function { name, line, end: line, params: vec![self_param, rest], returns: None, decorators, body, doc: None }))
    }

    /// The calls in a class's own code that declare something: `attr_reader`, `include`,
    /// `extend`, `alias_method`, and `private` before a method
    fn class_call(&self, node: Node) -> Option<Vec<Stmt>> {
        let receiver = node.child_by_field_name("receiver");
        if receiver.is_some_and(|r| r.kind() != "self") || node.child_by_field_name("block").is_some() {
            return None;
        }
        let method = self.text(node.child_by_field_name("method")?);
        let list = node.child_by_field_name("arguments");
        let given: Vec<Node> = list.map(children).unwrap_or_default();
        let at_top = self.methods.get() == 0 && self.blocks.get() == 0;
        let line = self.line(node);
        match method.as_str() {
            "attr_reader" | "attr_writer" | "attr_accessor" | "attr" if at_top && self.in_class() => {
                let mut out = Vec::new();
                for a in given.iter().filter(|a| matches!(a.kind(), "simple_symbol" | "string" | "delimited_symbol")) {
                    let name = self.text(*a).trim_start_matches(':').trim_matches('"').trim_matches('\'').to_string();
                    out.extend(self.accessors(&name, &method, self.line(*a)));
                }
                Some(out)
            }
            "include" | "prepend" | "extend" if at_top && self.in_class() => {
                let own = self.classes.borrow().last().map(|c| c.name.clone()).unwrap_or_default();
                // `include Dry::Equalizer(:keys)` includes what a method makes, which is not read.
                if given.iter().any(|a| !matches!(a.kind(), "self" | "constant" | "scope_resolution")) {
                    return None;
                }
                let values: Vec<Expr> = given
                    .into_iter()
                    .map(|a| match a.kind() {
                        "self" => name_expr(&own, self.line(a)),
                        _ => self.expr(a),
                    })
                    .collect();
                let mut classes = self.classes.borrow_mut();
                let opened = classes.last_mut()?;
                for value in values {
                    match method.as_str() {
                        "include" => opened.includes.push(value),
                        "prepend" => opened.prepends.push(value),
                        _ => opened.extends.push(value),
                    }
                }
                Some(Vec::new())
            }
            // A module whose methods are also its own
            "module_function" if at_top && self.in_class() => {
                self.extend_itself(line);
                let defs: Vec<Stmt> = given.into_iter().filter(|a| matches!(a.kind(), "method" | "singleton_method")).flat_map(|a| self.statement(a, Tail::Drop)).collect();
                Some(defs)
            }
            "alias_method" if at_top && given.len() == 2 => {
                Some(self.alias(&self.text(given[0]), &self.text(given[1]), line).into_iter().collect())
            }
            // `private def x`, `private :x` and `private`
            "private" | "public" | "protected" | "private_class_method" | "public_class_method" | "module_function" | "ruby2_keywords"
            | "memoize" => {
                let defs: Vec<Stmt> = given.iter().filter(|a| matches!(a.kind(), "method" | "singleton_method")).flat_map(|a| self.statement(*a, Tail::Drop)).collect();
                let rest = given.iter().any(|a| !matches!(a.kind(), "method" | "singleton_method" | "simple_symbol" | "string"));
                (!rest).then_some(defs)
            }
            _ => None,
        }
    }

    /// `attr_reader :name` gives a method `name`, and `attr_writer :name` one `name=`.
    fn accessors(&self, name: &str, kind: &str, line: Line) -> Vec<Stmt> {
        let own = self.singleton.get();
        let field = || Expr { line, kind: ExprKind::Attr(Box::new(name_expr(SELF, line)), format!("@{name}")) };
        let self_param = || Param { name: SELF.into(), line, hint: None, default: None, spread: false };
        let made = |name: String, params: Vec<Param>, body: Vec<Stmt>| {
            let (name, decorators) = match own {
                true => (format!("{OWN}{name}"), vec![decorator("classmethod", line)]),
                false => (name, Vec::new()),
            };
            Stmt::Function(Function { name, line, end: line, params, returns: None, decorators, body, doc: None })
        };
        let mut out = Vec::new();
        if matches!(kind, "attr_reader" | "attr_accessor" | "attr") {
            out.push(made(name.to_string(), vec![self_param()], vec![Stmt::Return(Some(field()), line)]));
        }
        if matches!(kind, "attr_writer" | "attr_accessor") {
            let value = Param { name: "value".into(), line, hint: None, default: None, spread: false };
            let body = vec![Stmt::Assign { targets: vec![field()], hint: None, value: Some(name_expr("value", line)) }];
            out.push(made(format!("{name}="), vec![self_param(), value], body));
        }
        out
    }

    // ---------- assignments ----------

    fn assignment(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
            return vec![Stmt::Expr(self.other(node))];
        };
        let value = match right.kind() {
            "right_assignment_list" => Expr { line: self.line(right), kind: ExprKind::Tuple(children(right).into_iter().map(|c| self.expr(c)).collect()) },
            _ => self.expr(right),
        };
        // `ship.name = x` calls `name=`.
        if left.kind() == "call"
            && let Some(method) = left.child_by_field_name("method")
        {
            let receiver = left.child_by_field_name("receiver").map(|r| self.expr(r)).unwrap_or_else(|| name_expr(SELF, line));
            let at = self.line(method);
            let callee = Expr { line: at, kind: ExprKind::Attr(Box::new(receiver), format!("{}=", self.text(method))) };
            let call = Expr { line: at, kind: ExprKind::Call(Box::new(callee), vec![arg(value)]) };
            return vec![match tail {
                Tail::Return => Stmt::Return(Some(call), line),
                Tail::Drop => Stmt::Expr(call),
            }];
        }
        let target = self.target(left);
        let mut out = vec![Stmt::Assign { targets: vec![target.clone()], hint: None, value: Some(value) }];
        if tail == Tail::Return {
            out.push(Stmt::Return(Some(target), line));
        }
        out
    }

    fn operator_assignment(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
            return vec![Stmt::Expr(self.other(node))];
        };
        let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
        let value = self.expr(right);
        let mut out = Vec::new();
        if left.kind() == "call" {
            let read = self.expr(left);
            out.push(Stmt::Expr(read));
            out.push(Stmt::Expr(value));
        } else if matches!(op.as_str(), "||=" | "&&=") {
            let target = self.target(left);
            out.push(Stmt::Assign { targets: vec![target.clone()], hint: None, value: Some(value) });
            if tail == Tail::Return {
                out.push(Stmt::Return(Some(target), line));
            }
            return out;
        } else {
            out.push(Stmt::Change(self.target(left), value));
        }
        if tail == Tail::Return {
            out.push(Stmt::Return(None, line));
        }
        out
    }

    /// What an assignment sets
    fn target(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "identifier" => {
                let name = self.text(node);
                self.declare(&name);
                name_expr(&name, line)
            }
            "instance_variable" => Expr { line, kind: ExprKind::Attr(Box::new(name_expr(SELF, line)), self.text(node)) },
            "class_variable" | "global_variable" | "constant" => name_expr(&self.text(node), line),
            "left_assignment_list" | "destructured_left_assignment" => {
                Expr { line, kind: ExprKind::Tuple(children(node).into_iter().map(|c| self.target(c)).collect()) }
            }
            "rest_assignment" => match children(node).into_iter().next() {
                Some(c) => self.target(c),
                None => Expr { line, kind: ExprKind::Plain },
            },
            _ => self.expr(node),
        }
    }

    // ---------- expressions ----------

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => {
                let name = self.text(node);
                if self.is_local(&name) {
                    Name(name)
                } else {
                    return self.self_call(&name, line, Vec::new());
                }
            }
            "constant" => Name(self.text(node)),
            "scope_resolution" => {
                let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                match node.child_by_field_name("scope") {
                    Some(scope) => Attr(Box::new(self.expr(scope)), name),
                    None => Name(format!("{ROOT}{name}")),
                }
            }
            "self" => Name(SELF.into()),
            "instance_variable" => Attr(Box::new(name_expr(SELF, line)), self.text(node)),
            "class_variable" | "global_variable" => Name(self.text(node)),
            "integer" => self.text(node).replace('_', "").parse().map_or(Plain, Int),
            "nil" => Nothing,
            "float" | "true" | "false" | "rational" | "complex" | "character" | "regex" | "line" | "file" | "encoding" => {
                return self.other(node);
            }
            "string" | "bare_string" | "delimited_symbol" | "bare_symbol" | "subshell" => self.string(node),
            "simple_symbol" | "hash_key_symbol" => Text(self.text(node).trim_start_matches(':').trim_end_matches(':').to_string()),
            "heredoc_beginning" => Text(String::new()),
            "heredoc_body" => Other(self.heredoc(node)),
            "interpolation" => return self.interpolation(node),
            "array" | "string_array" | "symbol_array" => List(self.args(node).into_iter().map(|a| a.value).collect()),
            "hash" => Dict(self.pairs(node)),
            "parenthesized_statements" => {
                let all = children(node);
                if all.len() == 1 {
                    return self.expr(all[0]);
                }
                return self.run_in_place(node, self.statements(node, Tail::Return));
            }
            "binary" => {
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                let left = node.child_by_field_name("left").map(|l| self.expr(l));
                let right = node.child_by_field_name("right").map(|r| self.expr(r));
                match (left, right) {
                    (Some(l), Some(r)) => Binary(op, Box::new(l), Box::new(r)),
                    _ => return self.other(node),
                }
            }
            "conditional" => {
                let get = |f: &str| node.child_by_field_name(f).map(|n| self.expr(n)).unwrap_or(Expr { line, kind: Plain });
                Choice { test: Box::new(get("condition")), yes: Box::new(get("consequence")), no: Box::new(get("alternative")) }
            }
            "call" => return self.call(node),
            "element_reference" => {
                let object = node.child_by_field_name("object").map(|o| self.expr(o)).unwrap_or(Expr { line, kind: Plain });
                let keys = children(node).into_iter().skip(1).filter(|c| c.kind() != "block" && c.kind() != "do_block").map(|c| self.expr(c)).collect();
                Index(Box::new(object), keys)
            }
            "lambda" => {
                let params = node.child_by_field_name("parameters");
                let body = node.child_by_field_name("body");
                return Expr { line, kind: Func(Box::new(self.block(node, params, body))) };
            }
            "yield" => Yield(self.values(node).map(Box::new)),
            "super" => Other(Vec::new()),
            "assignment" if node.child_by_field_name("left").is_some_and(|l| l.kind() == "identifier") => {
                let value = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(Expr { line, kind: Plain });
                let name = node.child_by_field_name("left").map(|l| self.text(l)).unwrap_or_default();
                self.declare(&name);
                Named(name, Box::new(value))
            }
            "if" | "unless" | "case" | "case_match" | "begin" | "while" | "until" | "if_modifier" | "unless_modifier"
            | "assignment" | "operator_assignment" | "rescue_modifier" | "for" => {
                return self.run_in_place(node, self.statement(node, Tail::Return));
            }
            "method" | "singleton_method" | "class" | "module" => return self.run_in_place(node, self.statement(node, Tail::Drop)),
            "splat_argument" | "hash_splat_argument" | "block_argument" | "pair" | "pattern" | "argument_list" => return self.other(node),
            _ => return self.other(node),
        };
        Expr { line, kind }
    }

    fn string(&self, node: Node) -> ExprKind {
        let parts: Vec<Node> = children(node);
        if !parts.iter().any(|p| p.kind() == "interpolation") {
            let text: String = parts.iter().filter(|p| p.kind() == "string_content").map(|p| self.text(*p)).collect();
            return ExprKind::Text(text);
        }
        let mut out = Vec::new();
        for p in parts {
            match p.kind() {
                "interpolation" => out.push(Part::Value(self.interpolation(p))),
                "string_content" => out.push(Part::Text(self.text(p))),
                _ => {}
            }
        }
        ExprKind::Format(out)
    }

    fn interpolation(&self, node: Node) -> Expr {
        let all = children(node);
        match all.len() {
            1 => self.expr(all[0]),
            _ => self.run_in_place(node, self.statements(node, Tail::Return)),
        }
    }

    fn pairs(&self, node: Node) -> Vec<(Option<Expr>, Expr)> {
        let mut out = Vec::new();
        for p in children(node) {
            match p.kind() {
                "pair" => {
                    let key = p.child_by_field_name("key").map(|k| self.expr(k));
                    let value = p.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or_else(|| match &key {
                        // `{name:}` is `{name: name}`.
                        Some(Expr { kind: ExprKind::Text(t), line }) => self.value_of_name(t, *line),
                        _ => Expr { line: self.line(p), kind: ExprKind::Plain },
                    });
                    out.push((key, value));
                }
                "hash_splat_argument" => out.push((None, self.other(p))),
                _ => {}
            }
        }
        out
    }

    fn value_of_name(&self, name: &str, line: Line) -> Expr {
        match self.is_local(name) {
            true => name_expr(name, line),
            false => self.self_call(name, line, Vec::new()),
        }
    }

    /// A call of a method of `self`, written without it. At the top of a file it is a call of a
    /// function of the file.
    fn self_call(&self, name: &str, line: Line, args: Vec<Arg>) -> Expr {
        let callee = match self.in_class() {
            true => Expr { line, kind: ExprKind::Attr(Box::new(name_expr(SELF, line)), name.to_string()) },
            false => name_expr(name, line),
        };
        Expr { line, kind: ExprKind::Call(Box::new(callee), args) }
    }

    fn args(&self, node: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        let mut loose = Vec::new();
        for c in children(node) {
            match c.kind() {
                "pair" if c.child_by_field_name("key").is_some_and(|k| k.kind() == "hash_key_symbol") => {
                    let key = c.child_by_field_name("key").map(|k| self.text(k)).unwrap_or_default();
                    let value = c.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or_else(|| self.value_of_name(&key, self.line(c)));
                    out.push(Arg { name: Some(key), spread: false, value });
                }
                "pair" => {
                    let key = c.child_by_field_name("key").map(|k| self.expr(k));
                    let value = c.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(Expr { line: self.line(c), kind: ExprKind::Plain });
                    loose.push((key, value));
                }
                "splat_argument" | "hash_splat_argument" => {
                    let value = children(c).into_iter().next().map(|v| self.expr(v)).unwrap_or(Expr { line: self.line(c), kind: ExprKind::Plain });
                    out.push(Arg { name: None, spread: true, value });
                }
                "block_argument" => {
                    let value = children(c).into_iter().next().map(|v| self.expr(v)).unwrap_or(Expr { line: self.line(c), kind: ExprKind::Plain });
                    out.push(arg(value));
                }
                "forward_argument" => out.push(Arg { name: None, spread: true, value: name_expr("...", self.line(c)) }),
                "heredoc_body" => out.push(arg(Expr { line: self.line(c), kind: ExprKind::Other(self.heredoc(c)) })),
                _ => out.push(arg(self.expr(c))),
            }
        }
        if !loose.is_empty() {
            let line = loose[0].1.line;
            out.push(arg(Expr { line, kind: ExprKind::Dict(loose) }));
        }
        out
    }

    /// A block or a lambda: a function written in place
    fn block(&self, node: Node, params: Option<Node>, body: Option<Node>) -> Function {
        let line = self.line(node);
        self.open_scope(false);
        self.blocks.set(self.blocks.get() + 1);
        let mut list = Vec::new();
        if let Some(p) = params {
            list = self.params(p);
            if let Some(locals) = p.child_by_field_name("locals") {
                self.declare(&self.text(locals));
            }
        }
        // A lambda's body is a block of its own.
        let code = match body {
            Some(b) if matches!(b.kind(), "block" | "do_block") => {
                let inner_params = b.child_by_field_name("parameters");
                if let Some(p) = inner_params {
                    list.extend(self.params(p));
                }
                b.child_by_field_name("body").map(|x| self.body(x, Tail::Return)).unwrap_or_default()
            }
            Some(b) => self.body(b, Tail::Return),
            None => Vec::new(),
        };
        self.blocks.set(self.blocks.get() - 1);
        self.close_scope();
        Function { name: String::new(), line, end: self.end(node), params: list, returns: None, decorators: Vec::new(), body: code, doc: None }
    }

    fn call(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let Some(method) = node.child_by_field_name("method") else {
            // `x.()` calls `call`.
            let receiver = node.child_by_field_name("receiver").map(|r| self.expr(r)).unwrap_or(Expr { line, kind: Plain });
            let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
            return Expr { line, kind: Call(Box::new(Expr { line, kind: Attr(Box::new(receiver), "call".into()) }), args) };
        };
        let name = self.text(method);
        let at = self.line(method);
        let receiver = node.child_by_field_name("receiver");
        let mut args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
        if let Some(b) = node.child_by_field_name("block") {
            let f = self.block(b, b.child_by_field_name("parameters"), b.child_by_field_name("body"));
            // `lambda { }` and `proc { }` are the block.
            if receiver.is_none() && matches!(name.as_str(), "lambda" | "proc") && args.is_empty() {
                return Expr { line: at, kind: Func(Box::new(f)) };
            }
            args.push(arg(Expr { line: f.line, kind: Func(Box::new(f)) }));
        }
        let callee = match receiver {
            None => return self.self_call(&name, at, args),
            Some(r) => Expr { line: at, kind: Attr(Box::new(self.expr(r)), name) },
        };
        // `ship.class` is the class of the object: no call of the class.
        if matches!(&callee.kind, Attr(_, n) if n == "class") && args.is_empty() {
            return callee;
        }
        Expr { line: at, kind: Call(Box::new(callee), args) }
    }

    /// Code that runs where it is written and gives a value: a function called in place
    fn run_in_place(&self, node: Node, mut code: Vec<Stmt>) -> Expr {
        let line = self.line(node);
        if let [Stmt::Return(Some(e), _)] = &code[..] {
            return e.clone();
        }
        if let Some(Stmt::Expr(e)) = code.last().cloned() {
            code.pop();
            code.push(Stmt::Return(Some(e), line));
        }
        let f = Function { name: String::new(), line, end: self.end(node), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
        Expr { line, kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn functions(body: &[Stmt]) -> Vec<&Function> {
        body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    fn classes(body: &[Stmt]) -> Vec<&Class> {
        body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect()
    }

    #[test]
    fn reads_classes_modules_and_methods() {
        let m = read(
            "module Harbor\n  class Ship < Base\n    include Sails\n    extend Builder\n    attr_reader :name\n    def self.make(n) = new(n)\n    def initialize(name)\n      @name = name\n    end\n    class << self\n      def fleet; end\n    end\n  end\nend\n",
        )
        .unwrap();
        let harbor = classes(&m.body)[0];
        assert_eq!(harbor.name, "Harbor");
        assert!(matches!(&harbor.decorators[0].kind, ExprKind::Name(n) if n == "module"));
        let ship = classes(&harbor.body)[0];
        assert_eq!(ship.name, "Ship");
        let parents: Vec<(Option<&str>, String)> =
            ship.bases.iter().map(|b| (b.name.as_deref(), format!("{:?}", b.value.kind))).collect();
        assert_eq!(parents.len(), 3);
        assert!(parents[0].1.contains("Sails") && parents[1].1.contains("Base"));
        assert_eq!(parents[2].0, Some(EXTEND));
        let names: Vec<&str> = functions(&ship.body).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["name", "self.make", "initialize", "self.fleet"]);
        let make = functions(&ship.body)[1];
        assert_eq!(make.params[0].name, SELF);
        assert!(matches!(&make.body[0], Stmt::Return(Some(Expr { kind: ExprKind::Call(f, _), .. }), _)
            if matches!(&f.kind, ExprKind::Attr(o, n) if n == "new" && matches!(&o.kind, ExprKind::Name(s) if s == SELF))));
    }

    #[test]
    fn reads_forms_of_ruby_3_1_the_grammar_does_not_know() {
        let m = read("module Harbor\n  class Ship\n    def each(&) = crew.each(&)\n    def sail = raise NotImplementedError, 'no'  # not yet\n    def dock; end\n  end\nend\n").unwrap();
        assert!(!m.has_errors);
        let ship = classes(&classes(&m.body)[0].body)[0];
        let names: Vec<&str> = functions(&ship.body).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["each", "sail", "dock"]);
        assert_eq!(functions(&ship.body)[2].line, 5);
    }

    #[test]
    fn a_class_written_with_its_path_is_inside_the_others() {
        let m = read("class Harbor::Docks::Crane\n  def lift; end\nend\n").unwrap();
        let harbor = classes(&m.body)[0];
        assert_eq!(harbor.name, "Harbor");
        assert!(matches!(&harbor.decorators[0].kind, ExprKind::Name(n) if n == PATH));
        let crane = classes(&classes(&harbor.body)[0].body)[0];
        assert_eq!(crane.name, "Crane");
        assert!(crane.decorators.is_empty());
    }

    #[test]
    fn a_name_that_is_no_variable_calls_a_method() {
        let m = read("class Ship\n  def sail(speed)\n    knots = speed\n    log(knots)\n    depth\n  end\nend\n").unwrap();
        let sail = functions(&classes(&m.body)[0].body)[0];
        // `log(knots)`: a call on self, with the local `knots`
        let Stmt::Expr(Expr { kind: ExprKind::Call(callee, args), .. }) = &sail.body[1] else { panic!("{:?}", sail.body[1]) };
        assert!(matches!(&callee.kind, ExprKind::Attr(_, n) if n == "log"));
        assert!(matches!(&args[0].value.kind, ExprKind::Name(n) if n == "knots"));
        // `depth` at the end is what the method gives.
        assert!(matches!(&sail.body[2], Stmt::Return(Some(Expr { kind: ExprKind::Call(..), .. }), _)));
    }
}
