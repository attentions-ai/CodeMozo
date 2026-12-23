//! What a reader finds in one source file. Nothing here says what a name means:
//! that is the linker's job.

use serde::{Deserialize, Serialize};

pub type Line = u32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expr {
    /// The line of the part that matters: for `a.b(...)` it is the line of `b`.
    pub line: Line,
    pub kind: ExprKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExprKind {
    Name(String),
    Attr(Box<Expr>, String),
    Call(Box<Expr>, Vec<Arg>),
    Index(Box<Expr>, Vec<Expr>),
    Text(String),
    /// Text with values put in, such as `f"/{name}/x"`.
    Format(Vec<Part>),
    /// `None`
    Nothing,
    /// A whole number, as in `pair[0]`
    Int(usize),
    /// Any other number, `True`, `False` or `...`
    Plain,
    /// `a:b` in `value[a:b]`
    Slice(Vec<Expr>),
    Await(Box<Expr>),
    /// A list or a set
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    /// A pair without a key is `**other`
    Dict(Vec<(Option<Expr>, Expr)>),
    /// `left op right`
    Binary(String, Box<Expr>, Box<Expr>),
    /// `yes if test else no`
    Choice { yes: Box<Expr>, test: Box<Expr>, no: Box<Expr> },
    Lambda(Vec<Param>, Box<Expr>),
    Comprehension { shape: Shape, items: Vec<Expr>, parts: Vec<CompPart> },
    /// `name := value`
    Named(String, Box<Expr>),
    Yield(Option<Box<Expr>>),
    /// `value as Type`: the value, with what the code says it is
    Cast(Box<Expr>, Box<Expr>),
    /// An object and what is put in it, as C#'s `new Ship { Name = x }` or Go's `Ship{Name: x}`.
    /// A part with a name sets that field.
    Init(Box<Expr>, Vec<Arg>),
    /// A function written inside an expression, as in `items.map((x) => x.id)`
    Func(Box<Function>),
    /// `require("./x")`: the module that the text names
    Require(String),
    /// Anything else. Its parts are still uses.
    Other(Vec<Expr>),
}

/// A part of an annotation, as Java's `@Table(name = "x")`: with its name, a pair of a dict, so
/// that the name is kept and the value is still a use
pub fn named_part(arg: Arg) -> Expr {
    match arg.name {
        Some(name) => {
            let line = arg.value.line;
            Expr { line, kind: ExprKind::Dict(vec![(Some(Expr { line, kind: ExprKind::Text(name) }), arg.value)]) }
        }
        None => arg.value,
    }
}

impl Stmt {
    /// The expressions directly in this statement, and the bodies of statements inside it, the
    /// bodies of functions and classes too
    pub fn parts(&self) -> (Vec<&Expr>, Vec<&[Stmt]>) {
        let mut exprs: Vec<&Expr> = Vec::new();
        let mut bodies: Vec<&[Stmt]> = Vec::new();
        match self {
            Stmt::Import { .. } | Stmt::From { .. } | Stmt::Global(_) | Stmt::Jump => {}
            Stmt::Assign { targets, hint, value } => {
                exprs.extend(targets);
                exprs.extend(hint);
                exprs.extend(value);
            }
            Stmt::Change(a, b) => exprs.extend([a, b]),
            Stmt::Delete(all) | Stmt::Raise(all) => exprs.extend(all),
            Stmt::Expr(e) => exprs.push(e),
            Stmt::Return(e, _) => exprs.extend(e),
            Stmt::If { test, body, other } | Stmt::While { test, body, other } => {
                exprs.push(test);
                bodies.extend([&body[..], &other[..]]);
            }
            Stmt::For { target, over, body, other } => {
                exprs.extend([target, over]);
                bodies.extend([&body[..], &other[..]]);
            }
            Stmt::With { items, body } => {
                for (e, name) in items {
                    exprs.push(e);
                    exprs.extend(name);
                }
                bodies.push(body);
            }
            Stmt::Try { body, catches, other, last } => {
                bodies.extend([&body[..], &other[..], &last[..]]);
                for c in catches {
                    exprs.extend(&c.error);
                    bodies.push(&c.body);
                }
            }
            Stmt::Match { subject, cases } => {
                exprs.push(subject);
                for (patterns, body) in cases {
                    exprs.extend(patterns);
                    bodies.push(body);
                }
            }
            Stmt::Function(f) => {
                exprs.extend(f.decorators.iter());
                exprs.extend(f.params.iter().filter_map(|p| p.default.as_ref()));
                bodies.push(&f.body);
            }
            Stmt::Class(c) => {
                exprs.extend(c.decorators.iter());
                exprs.extend(c.bases.iter().map(|a| &a.value));
                bodies.push(&c.body);
            }
        }
        (exprs, bodies)
    }
}

impl Expr {
    /// The expressions directly inside this one
    pub fn parts(&self) -> Vec<&Expr> {
        use ExprKind::*;
        match &self.kind {
            Name(_) | Text(_) | Nothing | Int(_) | Plain | Yield(None) | Require(_) => Vec::new(),
            Cast(e, hint) => vec![e, hint],
            Func(f) => f.params.iter().filter_map(|p| p.default.as_ref()).collect(),
            Attr(e, _) | Await(e) | Named(_, e) | Yield(Some(e)) => vec![e],
            Call(f, args) | Init(f, args) => std::iter::once(&**f).chain(args.iter().map(|a| &a.value)).collect(),
            Index(e, keys) => std::iter::once(&**e).chain(keys).collect(),
            Format(parts) => parts.iter().filter_map(|p| if let Part::Value(e) = p { Some(e) } else { None }).collect(),
            Slice(all) | List(all) | Tuple(all) | Other(all) => all.iter().collect(),
            Dict(pairs) => pairs.iter().flat_map(|(key, value)| key.iter().chain([value])).collect(),
            Binary(_, left, right) => vec![left, right],
            Choice { yes, test, no } => vec![yes, test, no],
            Lambda(params, body) => params.iter().filter_map(|p| p.default.as_ref()).chain([&**body]).collect(),
            Comprehension { items, parts, .. } => {
                let inner = parts.iter().flat_map(|p| match p {
                    CompPart::For(target, over) => vec![target, over],
                    CompPart::If(test) => vec![test],
                });
                items.iter().chain(inner).collect()
            }
        }
    }

    /// Takes away the place of this expression and of the expressions inside it, for code that
    /// another file gives, as `_ViewImports.cshtml` gives each view: its links are that file's.
    pub fn unplace(&mut self) {
        use ExprKind::*;
        self.line = 0;
        match &mut self.kind {
            Name(_) | Text(_) | Nothing | Int(_) | Plain | Yield(None) | Require(_) | Lambda(..) | Comprehension { .. } | Func(_) => {}
            Attr(e, _) | Await(e) | Named(_, e) | Yield(Some(e)) => e.unplace(),
            Cast(a, b) | Binary(_, a, b) => {
                a.unplace();
                b.unplace();
            }
            Call(f, args) | Init(f, args) => {
                f.unplace();
                args.iter_mut().for_each(|a| a.value.unplace());
            }
            Index(e, keys) => {
                e.unplace();
                keys.iter_mut().for_each(Expr::unplace);
            }
            Format(parts) => parts.iter_mut().for_each(|p| {
                if let Part::Value(e) = p {
                    e.unplace();
                }
            }),
            Slice(all) | List(all) | Tuple(all) | Other(all) => all.iter_mut().for_each(Expr::unplace),
            Dict(pairs) => pairs.iter_mut().for_each(|(key, value)| {
                key.iter_mut().for_each(Expr::unplace);
                value.unplace();
            }),
            Choice { yes, test, no } => {
                yes.unplace();
                test.unplace();
                no.unplace();
            }
        }
    }

    pub fn last_line(&self) -> Line {
        self.parts().into_iter().map(Expr::last_line).max().unwrap_or(0).max(self.line)
    }

    /// Whether the value can hold what `name` means, as in `wrap(name)`. `name()` and `name.x` do not.
    pub fn passes_on(&self, name: &str) -> bool {
        let is_start = |e: &Expr| matches!(e.kind, ExprKind::Name(_));
        match &self.kind {
            ExprKind::Name(n) => n == name,
            ExprKind::Call(start, _) | ExprKind::Attr(start, _) | ExprKind::Index(start, _) if is_start(start) => {
                self.parts()[1..].iter().any(|e| e.passes_on(name))
            }
            _ => self.parts().into_iter().any(|e| e.passes_on(name)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Text(String),
    Value(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    List,
    Dict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CompPart {
    For(Expr, Expr),
    If(Expr),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arg {
    pub name: Option<String>,
    /// `*value` or `**value`
    pub spread: bool,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub line: Line,
    pub hint: Option<Expr>,
    pub default: Option<Expr>,
    /// `*args` or `**kwargs`
    pub spread: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub line: Line,
    pub end: Line,
    pub params: Vec<Param>,
    pub returns: Option<Expr>,
    pub decorators: Vec<Expr>,
    pub body: Vec<Stmt>,
    pub doc: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Class {
    pub name: String,
    pub line: Line,
    pub end: Line,
    pub bases: Vec<Arg>,
    pub decorators: Vec<Expr>,
    pub body: Vec<Stmt>,
    pub doc: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Imported {
    pub name: String,
    /// The name it gets in this file
    pub known_as: String,
    pub line: Line,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Stmt {
    /// `import a.b` or `import a.b as c`
    Import { dotted: String, known_as: Option<String>, line: Line },
    /// `from a.b import c`. `up` is the number of leading dots, or [`PASSES_ON`] or
    /// [`SHARES_SCOPE`]. `all` is `import *`.
    From { dotted: String, up: usize, names: Vec<Imported>, all: bool, line: Line },
    Assign { targets: Vec<Expr>, hint: Option<Expr>, value: Option<Expr> },
    /// `x += value`
    Change(Expr, Expr),
    /// `del x, y[0]`
    Delete(Vec<Expr>),
    Expr(Expr),
    Return(Option<Expr>, Line),
    Raise(Vec<Expr>),
    Global(Vec<String>),
    If { test: Expr, body: Vec<Stmt>, other: Vec<Stmt> },
    While { test: Expr, body: Vec<Stmt>, other: Vec<Stmt> },
    For { target: Expr, over: Expr, body: Vec<Stmt>, other: Vec<Stmt> },
    With { items: Vec<(Expr, Option<Expr>)>, body: Vec<Stmt> },
    Try { body: Vec<Stmt>, catches: Vec<Catch>, other: Vec<Stmt>, last: Vec<Stmt> },
    Match { subject: Expr, cases: Vec<(Vec<Expr>, Vec<Stmt>)> },
    Function(Function),
    Class(Class),
    /// `break` or `continue`
    Jump,
}

/// The `up` of an import of everything that passes its names on to the files that import this
/// one, also where the language's imports pass on nothing, as Dart's `export 'ship.dart'`
pub const PASSES_ON: usize = 1 << 16;

/// The `up` of an import of everything from a file whose names are this file's own, as Dart's
/// `part of 'ship.dart'`: this file sees all that the other one sees, its imports too.
pub const SHARES_SCOPE: usize = (1 << 16) + 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catch {
    pub error: Option<Expr>,
    pub known_as: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Module {
    pub body: Vec<Stmt>,
    pub doc: Option<String>,
    pub lines: Line,
    /// The file has syntax the reader does not understand. The rest is still read.
    pub has_errors: bool,
    /// The names that other files can import, when the language says so. A Python file passes
    /// on every name.
    pub exports: Option<std::collections::BTreeSet<String>>,
    /// C#: each type the file declares, with its namespace and its number of type parameters
    pub spaces: Vec<(String, String, usize)>,
    /// C#: `global using` directives, which count in every file of the project
    pub shared: Vec<Stmt>,
    /// Go: the import path of the file's package, and the name that the package gives itself
    pub package: Option<(String, String)>,
    /// The whole module is test code, as a Rust module under `#[cfg(test)]`
    #[serde(default)]
    pub test: bool,
    /// Rust: the modules that this one takes from other files only for the tests, as `tests` for
    /// `#[cfg(test)] mod tests;`
    #[serde(default)]
    pub test_modules: Vec<String>,
    /// Rust: the lines of the functions that a mark makes tests, as `#[test]`
    #[serde(default)]
    pub test_functions: Vec<Line>,
    /// C++: each namespace block, with its first and last lines
    pub regions: Vec<(Line, Line, String)>,
    /// The shallow tier: the calls, imports and local names of the file, which the linker
    /// follows only inside the file
    pub uses: Vec<Use>,
    /// The shallow tier: where the language tells functions apart by how many arguments they take,
    /// as Erlang's `f/1` and `f/2`, each function by the line of its name, and how many of its
    /// arguments a call may leave out, as Elixir's `y \\ 2`
    pub arity: Vec<(Line, u8)>,
    /// The shallow tier: the lines of definitions that add to a type defined elsewhere, as a Swift
    /// `extension Data`: its members are the type's, but its name does not make the type
    pub extensions: Vec<Line>,
    /// The shallow tier: definitions made inside a block that a call is given, as a helper in a
    /// test: the line of each, and the first and last line of the block, the only place it is seen
    pub scoped: Vec<(Line, Line, Line)>,
    /// Database tables and views that the file defines, as `CREATE TABLE` or Alembic's
    /// `op.create_table`
    pub table_defs: Vec<TableDef>,
    /// Database tables that SQL in the file names
    pub tables: Vec<TableUse>,
    /// Columns that the file defines: in `CREATE TABLE`, or added to a table, as `ADD COLUMN`
    pub column_defs: Vec<ColumnDef>,
    /// Columns that SQL in the file names
    pub columns: Vec<ColumnUse>,
    /// The tool that wrote the file, as its first lines say, when CodeMozo reads that tool's code its own way
    #[serde(skip)]
    pub made_by: Option<&'static str>,
    /// The contract that a tool wrote the file from, as its first lines say: `// source: harbor/ship.proto`
    pub made_from: Option<String>,
}

/// A database table or view that a file defines
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableDef {
    /// As written, with its schema if it has one, as `harbor.berths`
    pub name: String,
    pub line: Line,
    pub end: Line,
}

/// A database table that SQL names
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableUse {
    /// As written, with its schema if it has one
    pub name: String,
    pub line: Line,
    pub how: TableHow,
}

/// A column of a database table that a file defines
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnDef {
    /// The table, as written
    pub table: String,
    pub name: String,
    pub line: Line,
}

/// A column that SQL names. Which table it is in depends on the tables around it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnUse {
    pub name: String,
    /// The tables it can be in, as written: those of the innermost query first, then those of the
    /// queries around it. One table when the SQL names it, as `berths.name` or through an alias.
    pub tables: Vec<Vec<String>>,
    /// For each of these, whether that query also reads what a subquery or `WITH` gives, whose
    /// columns are not known: the column can be one of those, so it is not looked for further out.
    pub unknown: Vec<bool>,
    /// `JOIN ... USING (id)` names the column of each table.
    pub every: bool,
    pub line: Line,
    pub how: TableHow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableHow {
    Read,
    /// `INSERT`, `UPDATE` or `DELETE`
    Write,
    /// `ALTER TABLE`, `DROP TABLE` or an index
    Change,
    /// A foreign key, or a part of a table: the table only names the other one
    Refers,
    /// `CALL` or `EXEC`: the name is of a procedure or a function, not of a table
    Calls,
}

/// The shallow tier: a name that a file uses or binds
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Use {
    pub name: String,
    pub line: Line,
    pub how: How,
    /// How many arguments a call gives, where the language tells functions apart by it
    pub args: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum How {
    /// `name(...)`
    Call,
    /// `self.name(...)` or `this.name(...)`
    OnSelf,
    /// `thing.name(...)`, with the name of the thing when it is a plain name
    Member(Option<String>),
    /// The text of an import, as `a.b` or `"./x"`
    Import,
    /// An import whose top-level names the file then uses bare, as `source x.sh` or Julia's
    /// `include("x.jl")`: the name is its text
    Include,
    /// A module whose names the file uses bare, as `open M` or `import M`: the name is the module's
    Open,
    /// A name that the file gives an import or a module, as `rope` in
    /// `local rope = require("lib.rope")`: the name is the name, and this what it names
    Alias(String),
    /// A name that an import brings in bare, as `map` in Elm's `import List exposing (map)`: the
    /// name is the name, and this the module it comes from
    Expose(String),
    /// A parameter or a local variable, which hides a definition of the same name
    Local,
}
