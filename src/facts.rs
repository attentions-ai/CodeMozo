//! What a reader finds in one source file. Nothing here says what a name means:
//! that is the linker's job.

pub type Line = u32;

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// The line of the part that matters: for `a.b(...)` it is the line of `b`.
    pub line: Line,
    pub kind: ExprKind,
}

#[derive(Debug, Clone, PartialEq)]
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
    /// Anything else. Its parts are still uses.
    Other(Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Value(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    List,
    Dict,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompPart {
    For(Expr, Expr),
    If(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    /// `*value` or `**value`
    pub spread: bool,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub line: Line,
    pub hint: Option<Expr>,
    pub default: Option<Expr>,
    /// `*args` or `**kwargs`
    pub spread: bool,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    pub name: String,
    pub line: Line,
    pub end: Line,
    pub bases: Vec<Arg>,
    pub decorators: Vec<Expr>,
    pub body: Vec<Stmt>,
    pub doc: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub name: String,
    /// The name it gets in this file
    pub known_as: String,
    pub line: Line,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// `import a.b` or `import a.b as c`
    Import { dotted: String, known_as: Option<String>, line: Line },
    /// `from a.b import c`. `up` is the number of leading dots. `all` is `import *`.
    From { dotted: String, up: usize, names: Vec<Imported>, all: bool, line: Line },
    Assign { targets: Vec<Expr>, hint: Option<Expr>, value: Option<Expr> },
    /// `x += value`
    Change(Expr, Expr),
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

#[derive(Debug, Clone, PartialEq)]
pub struct Catch {
    pub error: Option<Expr>,
    pub known_as: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, Default)]
pub struct Module {
    pub body: Vec<Stmt>,
    pub doc: Option<String>,
    pub lines: Line,
    /// The file has syntax the reader does not understand. The rest is still read.
    pub has_errors: bool,
}
