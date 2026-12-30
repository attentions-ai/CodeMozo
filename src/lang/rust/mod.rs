//! Reads Rust with tree-sitter, into the same facts as Python.
//!
//! - A file is a module. `mod x;` imports the file of the module, which the linker finds the way
//!   Cargo does, and `use a::b::{c, d::*}` is `from a.b import c` and `from a.b.d import *`.
//!   Every file starts with three names of its own: `crate`, `super` and `self::`, the module of
//!   each, so that `crate::a::f()` is the attribute `f` of the attribute `a` of `crate`.
//! - The items of a module written inside a file, as `mod tests { ... }`, belong to the file,
//!   and the name of the module means the file.
//! - A struct, an enum, a union and a trait are classes. The methods of an `impl` block go into
//!   the class of their type when the file declares it, and into a part of that class otherwise,
//!   as Go does. `impl Trait for Type` makes the trait a parent of the type, as does the target of
//!   `Deref`. A method gets `self` as its first parameter, as Python's; a function of an `impl`
//!   block without `self` is a static method.
//! - A variant of an enum is a field of the enum, and one with named fields a class whose parent
//!   is the enum.
//! - `Option`, `Result`, `Box`, references and the like are the value they hold: `x?`, `Some(x)`
//!   and `Box::new(x)` are `x`. A vector, a slice or an iterator is a list of its items, a map a
//!   dict. A type parameter is the first trait that bounds it, and `Self` the type of the block.
//! - `if`, `match` and blocks are statements. Where code needs their value, they are a function
//!   that runs in place, as in Kotlin. A pattern sets its names from the value it takes apart.
//! - The arguments of a macro are read again as code, as the compiler does once it expands them.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use tree_sitter::{Node, Parser};
use super::{Modules, Spec};

pub static SPEC: Spec = Spec {
    name: "Rust",
    claims: |name| name.ends_with(".rs"),
    // What Cargo builds
    skip: |path, _| path.split('/').rev().skip(1).any(|d| d == "target"),
    read: |source, _| read_all(source),
    finds_sql: false,
    builtin: |name| BUILTINS.contains(&name),
    modules: Modules::Crate,
    fields_apart: true,
    classes_in_parts: true,
    declares: true,
    methods: Some(method),
    settings: &["std.env.var", "env.var", "std.env.var_os", "env.var_os", "env!", "option_env!"],
    ..Spec::DEFAULT
};


/// The names that Rust itself gives: its prelude, its types and the names this reader writes for
/// its own: `Vec` for a list, `HashMap` for a map and `tuple`.
pub const BUILTINS: &[&str] = &[
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32",
    "f64", "String", "Vec", "Box", "Option", "Some", "None", "Result", "Ok", "Err", "Clone", "Copy", "Default", "Drop", "fun!", "bound!",
    "Eq", "PartialEq", "Ord", "PartialOrd", "Fn", "FnMut", "FnOnce", "Iterator", "IntoIterator", "Extend",
    "DoubleEndedIterator", "ExactSizeIterator", "From", "Into", "TryFrom", "TryInto", "AsRef", "AsMut", "Send", "Sync",
    "Sized", "Unpin", "ToString", "ToOwned", "Debug", "Hash", "drop", "std", "core", "alloc", "HashMap", "tuple",
    crate::lang::golang::DECLARES,
];

/// What holds one value of the type it names, which the reader writes as that value
const HOLDERS: &[&str] = &[
    "Box", "Rc", "Arc", "Cow", "RefCell", "Cell", "Mutex", "RwLock", "Pin", "Weak", "ManuallyDrop", "NonNull", "Option",
    "Result", "Lazy", "LazyLock", "LazyCell", "OnceCell", "OnceLock", "Ref", "RefMut", "MutexGuard", "RwLockReadGuard",
    "RwLockWriteGuard", "AssertUnwindSafe", "Reverse", "Wrapping", "Saturating", "Poll", "MaybeUninit", "UnsafeCell",
];

/// The types of the standard library that `T::new(x)` makes to hold `x`
const BOXES: &[&str] = &["Box", "Rc", "Arc", "RefCell", "Cell", "Mutex", "RwLock", "Pin", "Cow"];

/// The types that hold many values of one type, and the traits of what gives them one by one
const LISTS: &[&str] = &[
    "Vec", "VecDeque", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList", "IndexSet", "SmallVec", "Iterator",
    "IntoIterator", "DoubleEndedIterator", "ExactSizeIterator", "FusedIterator", "Peekable", "IntoIter", "Iter",
    "IterMut", "Box<[", "ArrayVec",
];

const MAPS: &[&str] = &["HashMap", "BTreeMap", "IndexMap", "FxHashMap"];

/// Traits that a bound often names beside the one that says what the type is
const MARKERS: &[&str] = &[
    "Clone", "Copy", "Send", "Sync", "Sized", "Unpin", "Debug", "Display", "Default", "PartialEq", "Eq", "Hash", "Ord",
    "PartialOrd", "UnwindSafe", "RefUnwindSafe", "Any", "Serialize", "Deserialize",
];

/// Macros whose arguments are no code
const NOT_CODE: &[&str] = &[
    "macro_rules", "include_str", "include_bytes", "include", "concat", "stringify", "line", "file",
    "column", "module_path", "cfg", "compile_error", "concat_idents", "global_asm", "asm",
];

pub fn read(source: &str) -> Result<Module> {
    Ok(read_all(source)?.swap_remove(0).1)
}

/// The module of a file, then each module written inside it, as `mod x { ... }`, with its path
/// inside the file, as `x` or `x::y`
pub fn read_all(source: &str) -> Result<Vec<(String, Module)>> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_rust::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let state = State { parser: RefCell::new(parser), ..State::default() };
    let reader = Reader { source, state: &state };
    let mut body = start();
    body.extend(reader.items(root));
    let lines = source.lines().count() as Line;
    let module = |body, has_errors| Module { body, doc: None, lines, has_errors, ..Module::default() };
    let inline = state.inline.take().into_iter().map(|(path, body, test)| (path, Module { test, ..module(body, false) }));
    let mut all: Vec<(String, Module)> = std::iter::once((String::new(), module(body, root.has_error()))).chain(inline).collect();
    // What is only for the tests: the modules of other files, in the module that names them, and
    // the functions, by their lines, which are lines of the whole file.
    let test_functions = state.test_functions.take();
    let test_modules = state.test_modules.take();
    for (within, module) in &mut all {
        module.test_functions = test_functions.clone();
        module.test_modules = test_modules.iter().filter(|(at, _)| at == within).map(|(_, name)| name.clone()).collect();
    }
    Ok(all)
}

/// What each module has without saying: the crate, the module above and itself
fn start() -> Vec<Stmt> {
    vec![
        Stmt::Import { dotted: "crate".into(), known_as: Some("crate".into()), line: 0 },
        Stmt::Import { dotted: "super".into(), known_as: Some("super".into()), line: 0 },
        Stmt::Import { dotted: "self".into(), known_as: Some(SELF.into()), line: 0 },
    ]
}

/// How a file names a module written inside it, as in `inline!x` for `mod x { ... }`
pub const INLINE: &str = "inline!";

/// How the linker writes a closure: a call of `()` on what it gives back
pub const CALLED: &str = "()";

/// The name of the methods of an `impl` block for a type with no name, as `[u8]`
pub const NAMELESS: &str = "[]";

/// The name that `use x::Trait as _` gives the trait, which the code cannot write
pub const UNNAMED: &str = "_!";

/// Whether the standard library gives a value of its own types a method of this name, which a
/// trait of the code in scope does not change
pub fn is_std_method(name: &str) -> bool {
    passes_through(name)
        || is_adapter(name)
        || matches!(
            name,
            "new" | "default" | "from" | "into" | "try_from" | "try_into" | "len" | "is_empty" | "get" | "get_mut" | "push" | "pop"
                | "insert" | "remove" | "contains" | "contains_key" | "extend" | "clear" | "iter" | "iter_mut" | "next" | "fmt"
                | "eq" | "ne" | "cmp" | "partial_cmp" | "hash" | "to_string" | "as_str" | "as_slice" | "starts_with" | "ends_with"
                | "split" | "join" | "is_some" | "is_none" | "is_ok" | "is_err" | "drop" | "with_capacity" | "capacity"
                | "reserve" | "truncate" | "resize" | "sort" | "sort_unstable" | "dedup" | "first" | "last" | "to_vec" | "keys"
                | "values" | "entry" | "lines" | "chars" | "bytes" | "parse" | "trim_start" | "trim_end" | "to_lowercase"
                | "to_uppercase" | "find" | "rfind" | "replace" | "repeat" | "flush" | "write_all" | "read_to_end" | "read_to_string"
        )
}

/// Whether an import is the declaration of a module, `mod x;` or `mod x { ... }`
pub fn declares_module(dotted: &str) -> bool {
    dotted.starts_with("self.") || dotted.starts_with(PATH) || dotted.starts_with(INLINE)
}

/// The name of the module of the file itself, as in `self::x`
pub const SELF: &str = "self::";

#[derive(Default)]
struct State {
    parser: RefCell<Parser>,
    /// The type parameters around, each with the trait that bounds it
    generics: RefCell<Vec<(String, Option<Expr>)>>,
    /// What `Self` means here
    self_type: RefCell<Vec<Expr>>,
    /// The modules written inside the file that are around, from the outermost
    within: RefCell<Vec<String>>,
    /// The modules written inside the file, each with its path, its items, and whether it is
    /// test code
    inline: RefCell<Vec<(String, Vec<Stmt>, bool)>>,
    /// How many modules under `#[cfg(test)]` are around
    in_tests: Cell<usize>,
    /// The modules of other files that are named under `#[cfg(test)]`, as `mod tests;`, each with
    /// the module written inside the file that names it
    test_modules: RefCell<Vec<(String, String)>>,
    /// The lines of the functions that a mark makes tests, as `#[test]`
    test_functions: RefCell<Vec<Line>>,
    /// How many patterns are being taken apart, for the names of their values
    patterns: Cell<usize>,
    /// The type parameters of each struct and enum, by name, in order, lifetimes left out
    params_of: RefCell<std::collections::HashMap<String, Vec<String>>>,
    /// Reading the fields of a type, whose type parameters with no bound are named, as `free!T`,
    /// for an `impl` block to give their bound
    naming_free: Cell<bool>,
    /// The names of variables in the function being read
    locals: RefCell<Vec<String>>,
    /// The variants of the enum being read: in its fields, `Class` is the type, not the variant
    variants: RefCell<Vec<String>>,
    /// The traits that bound the type parameters just read, as uses where they are written
    bound_uses: RefCell<Vec<Stmt>>,
}

/// A type parameter of a struct that its `impl` blocks may bound, as `free!T`
const FREE: &str = "free!";

/// What a function gives that its caller gives it: `given!0` is the first argument, and a call of
/// `given!0` what calling that argument gives, as for `fn time<T>(f: impl FnOnce() -> T) -> T`
pub const GIVEN: &str = "given!";

struct Reader<'s> {
    source: &'s str,
    state: &'s State,
}

/// What the last expression of a block does: it is dropped, or it is the value of the function
#[derive(Clone, Copy, PartialEq)]
enum Tail {
    Drop,
    Return,
}

/// An `impl` block: the type, the trait, the parents it gives and the methods
struct Impl {
    name: String,
    line: Line,
    end: Line,
    bases: Vec<Arg>,
    body: Vec<Stmt>,
    /// The bound that the block gives each type parameter of the type, as `Automaton` for `A`
    /// in `impl<A: Automaton> FindIter<A>`
    bounds: Vec<Option<Expr>>,
    /// The path of a type of another module, as `crate.Hull` in `impl Knot for crate::Hull`
    path: Option<String>,
}

/// `env!("PORT")`, read as a call of `env!`, which reads the setting when the code is built
fn setting_macro(name: &str, args: Vec<Expr>, line: Line) -> Expr {
    let function = Box::new(Expr { line, kind: ExprKind::Name(format!("{name}!")) });
    let args = args.into_iter().map(|value| Arg { name: None, value, spread: false }).collect();
    Expr { line, kind: ExprKind::Call(function, args) }
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !is_comment(n.kind())).collect()
}

fn is_comment(kind: &str) -> bool {
    matches!(kind, "line_comment" | "block_comment" | "comment")
}

fn field<'t>(node: Node<'t>, name: &str) -> Option<Node<'t>> {
    node.child_by_field_name(name)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn arg(value: Expr) -> Arg {
    Arg { name: None, spread: false, value }
}

fn declares(line: Line) -> Option<Expr> {
    Some(name_expr(crate::lang::golang::DECLARES, line))
}

/// `a::b::C` as text: the last name
fn last_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Attr(_, n) => Some(n),
        _ => None,
    }
}

fn is_item(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_signature_item"
            | "struct_item"
            | "union_item"
            | "enum_item"
            | "trait_item"
            | "impl_item"
            | "mod_item"
            | "use_declaration"
            | "const_item"
            | "static_item"
            | "type_item"
            | "macro_definition"
            | "extern_crate_declaration"
            | "foreign_mod_item"
            | "attribute_item"
            | "inner_attribute_item"
            | "associated_type"
    )
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        let text = &self.source[node.byte_range()];
        // `r#match` is the name `match`.
        match node.kind() {
            "identifier" | "field_identifier" | "type_identifier" => text.strip_prefix("r#").unwrap_or(text).to_string(),
            _ => text.to_string(),
        }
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

    /// The `///` lines above an item
    fn doc(&self, node: Node) -> Option<String> {
        let mut lines = Vec::new();
        let mut at = node.prev_sibling();
        while let Some(n) = at {
            match n.kind() {
                "line_comment" => {
                    let text = self.text(n);
                    let Some(doc) = text.strip_prefix("///") else { break };
                    lines.push(doc.trim().to_string());
                }
                "attribute_item" => {}
                _ => break,
            }
            at = n.prev_sibling();
        }
        lines.reverse();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    // ---------- items ----------

    /// The items of a file or of a module inside it, with the methods of each `impl` block put
    /// into the class of its type, or into a part of it
    fn items(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        let mut impls = Vec::new();
        self.collect(node, &mut out, &mut impls);
        self.place_impls(&mut out, impls);
        // A type parameter that no block bounds says nothing.
        bound_free(&mut out, "", &Expr { line: 0, kind: ExprKind::Plain });
        out
    }

    fn collect(&self, node: Node, out: &mut Vec<Stmt>, impls: &mut Vec<Impl>) {
        let mut path: Option<String> = None;
        let mut off = false;
        let mut test = false;
        let mut test_function = false;
        for child in children(node) {
            match child.kind() {
                "attribute_item" => {
                    // `#[path = "x.rs"] mod y;`
                    if let Some(a) = children(child).into_iter().next()
                        && let Some(name) = children(a).into_iter().next()
                    {
                        match self.text(name).as_str() {
                            "path" => path = field(a, "value").map(|v| self.text(v).trim_matches('"').to_string()),
                            "cfg" => {
                                off |= field(a, "arguments").is_some_and(|t| !cfg_on(&self.text(t)));
                                test |= field(a, "arguments").is_some_and(|t| cfg_test(&self.text(t)));
                            }
                            mark => test_function |= is_test_mark(mark),
                        }
                    }
                    continue;
                }
                // `#[cfg(windows)] use windows as imp;` beside `#[cfg(unix)] use unix as imp;`:
                // the names are those of the platform that the code is read for. A module that is
                // off is still read, so that its code is in the map.
                kind if off && kind != "mod_item" => {}
                "mod_item" => self.module(child, path.take(), test, out),
                "impl_item" => impls.push(self.impl_block(child)),
                "macro_invocation" => out.extend(self.macro_stmts(child, Tail::Drop)),
                "expression_statement" => {
                    if let Some(inner) = children(child).into_iter().next() {
                        out.extend(self.statement(inner, Tail::Drop));
                    }
                }
                _ => {
                    if test_function && child.kind() == "function_item" {
                        self.state.test_functions.borrow_mut().push(self.line(child));
                    }
                    self.item(child, out)
                }
            }
            path = None;
            off = false;
            test = false;
            test_function = false;
        }
    }

    /// An item of any list of items that is no `impl` block and no module
    fn item(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "function_item" | "function_signature_item" => out.push(Stmt::Function(self.function(node, false))),
            "struct_item" | "union_item" => out.push(Stmt::Class(self.structure(node))),
            "enum_item" => out.push(Stmt::Class(self.enumeration(node))),
            "trait_item" => out.push(Stmt::Class(self.trait_item(node))),
            "use_declaration" => {
                if let Some(a) = field(node, "argument") {
                    self.use_tree(a, &[], out);
                }
            }
            "extern_crate_declaration" => {
                if let Some(name) = field(node, "name") {
                    let dotted = self.text(name);
                    let known_as = field(node, "alias").map(|a| self.text(a)).unwrap_or(dotted.clone());
                    if known_as != "_" {
                        out.push(Stmt::Import { dotted, known_as: Some(known_as), line });
                    }
                }
            }
            "const_item" | "static_item" => {
                let Some(name) = field(node, "name") else { return };
                let hint = field(node, "type").map(|t| self.hint(t));
                let value = field(node, "value").map(|v| self.expr(v));
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint, value });
            }
            "type_item" => {
                let (Some(name), Some(ty)) = (field(node, "name"), field(node, "type")) else { return };
                let pushed = self.push_generics(node);
                self.take_bound_uses();
                let value = self.hint(ty);
                self.pop_generics(pushed);
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: None, value: Some(value) });
            }
            "foreign_mod_item" => {
                if let Some(body) = field(node, "body") {
                    for f in children(body).into_iter().filter(|n| n.kind() == "function_signature_item") {
                        out.push(Stmt::Function(self.function(f, false)));
                    }
                }
            }
            "let_declaration" => out.extend(self.let_declaration(node)),
            _ => {}
        }
    }

    /// `mod x;` imports the file of the module. The items of `mod x { ... }` belong to this file,
    /// and `x` means this file.
    fn module(&self, node: Node, path: Option<String>, test: bool, out: &mut Vec<Stmt>) {
        let Some(name) = field(node, "name").map(|n| self.text(n)) else { return };
        let line = self.line(node);
        match field(node, "body") {
            None => {
                let dotted = match path {
                    Some(path) => format!("{PATH}{path}"),
                    None => format!("self.{name}"),
                };
                if test {
                    self.state.test_modules.borrow_mut().push((self.state.within.borrow().join("::"), name.clone()));
                }
                out.push(Stmt::Import { dotted, known_as: Some(name), line });
            }
            Some(body) => {
                self.state.within.borrow_mut().push(name.clone());
                // A module inside a module of tests is test code too.
                self.state.in_tests.set(self.state.in_tests.get() + usize::from(test));
                let mut items = start();
                items.extend(self.items(body));
                let path = self.state.within.borrow().join("::");
                self.state.within.borrow_mut().pop();
                let in_tests = self.state.in_tests.get() > 0;
                self.state.in_tests.set(self.state.in_tests.get() - usize::from(test));
                self.state.inline.borrow_mut().push((path, items, in_tests));
                out.push(Stmt::Import { dotted: format!("{INLINE}{name}"), known_as: Some(name), line: 0 });
            }
        }
    }

    /// The methods of each `impl` block go into the class of the type, when this list declares
    /// it, or into a part of that class.
    fn place_impls(&self, out: &mut Vec<Stmt>, impls: Vec<Impl>) {
        let mut parts: Vec<Class> = Vec::new();
        // `impl OwnedDFA` with `type OwnedDFA = DFA<Vec<u32>>` is a block for `DFA`.
        let aliases: Vec<(String, String)> = out
            .iter()
            .filter_map(|s| match s {
                Stmt::Assign { targets, hint: None, value: Some(v) } => match (&targets[..], last_name(v)) {
                    ([Expr { kind: ExprKind::Name(alias), .. }], Some(to)) if alias != to => Some((alias.clone(), to.to_string())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for mut imp in impls {
            if let Some((_, to)) = aliases.iter().find(|(a, _)| *a == imp.name)
                && out.iter().any(|s| matches!(s, Stmt::Class(c) if c.name == *to))
            {
                imp.name = to.clone();
            }
            let class = out.iter_mut().find_map(|s| match s {
                Stmt::Class(c) if c.name == imp.name && !imp.name.is_empty() && imp.path.is_none() => Some(c),
                _ => None,
            });
            if let Some(class) = class {
                let params = self.state.params_of.borrow().get(&class.name).cloned().unwrap_or_default();
                for (param, bound) in params.iter().zip(&imp.bounds) {
                    if let Some(bound) = bound {
                        bound_free(&mut class.body, param, bound);
                    }
                }
                class.bases.extend(imp.bases);
                class.body.extend(imp.body);
                continue;
            }
            let at = imp.path.as_ref().map(|p| name_expr(&format!("{FOR}{p}"), imp.line));
            let same = |p: &Class| p.name == imp.name && p.decorators.iter().find(|d| is_for(d)) == at.as_ref();
            match parts.iter_mut().find(|p| same(p)) {
                Some(part) => {
                    part.end = part.end.max(imp.end);
                    part.bases.extend(imp.bases);
                    part.body.extend(imp.body);
                }
                None => parts.push(Class {
                    name: imp.name,
                    line: imp.line,
                    end: imp.end,
                    bases: imp.bases,
                    decorators: [name_expr("partial", imp.line), name_expr("methods", imp.line)].into_iter().chain(at).collect(),
                    body: imp.body,
                    doc: None,
                }),
            }
        }
        out.extend(parts.into_iter().map(Stmt::Class));
    }

    fn impl_block(&self, node: Node) -> Impl {
        let line = self.line(node);
        let pushed = self.push_generics(node);
        let uses = self.take_bound_uses();
        let ty = field(node, "type");
        // The type that the block is for: `Ship` in `impl<T> Trait for &Ship<T>`
        let mut own = ty;
        while let Some(t) = own.filter(|t| matches!(t.kind(), "reference_type" | "pointer_type" | "generic_type")) {
            own = field(t, "type");
        }
        let blanket = own.is_some_and(|t| self.generic(&self.text(t)).is_some());
        // A block for every type, as `impl<T: Read> Ext for T`, has no name. One for a type that
        // has no name, as `[u8]` or `*const T`, is named `[]`, and one for `u32` is named so.
        let wrapped = ty.is_some_and(|t| matches!(t.kind(), "reference_type" | "pointer_type"));
        let name = match own {
            Some(t) if !blanket && matches!(t.kind(), "type_identifier" | "scoped_type_identifier") => {
                let path = self.path(t);
                last_name(&path).unwrap_or("").to_string()
            }
            Some(t) if t.kind() == "primitive_type" => self.text(t),
            Some(_) if blanket && !wrapped => String::new(),
            _ => NAMELESS.to_string(),
        };
        let path = own
            .filter(|t| t.kind() == "scoped_type_identifier" && !blanket)
            .and_then(|t| dotted_of(&self.path(t)))
            .filter(|p| p.contains('.') && !p.starts_with("Self.") && !p.starts_with("self."));
        let self_type = match own {
            Some(t) if !blanket => self.path(t),
            Some(t) => self.hint(t),
            None => self.plain(node),
        };
        let mut generic_own = ty;
        while let Some(t) = generic_own.filter(|t| matches!(t.kind(), "reference_type" | "pointer_type")) {
            generic_own = field(t, "type");
        }
        let bounds = generic_own
            .filter(|t| t.kind() == "generic_type")
            .and_then(|t| field(t, "type_arguments"))
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.kind() != "lifetime")
            .map(|a| match a.kind() {
                "type_identifier" => self.generic(&self.text(a)).flatten(),
                _ => None,
            })
            .collect();
        self.state.self_type.borrow_mut().push(self_type);
        let mut bases = Vec::new();
        if let Some(t) = field(node, "trait") {
            bases.push(arg(self.path(t)));
        }
        let mut body = uses;
        if let Some(list) = field(node, "body") {
            for item in children(list) {
                match item.kind() {
                    "function_item" | "function_signature_item" => body.push(Stmt::Function(self.function(item, true))),
                    "const_item" => self.item(item, &mut body),
                    // `impl Deref for Ship { type Target = Hull; }`: a ship has what a hull has.
                    "type_item" => {
                        if field(item, "name").is_some_and(|n| self.text(n) == "Target")
                            && let Some(t) = field(item, "type")
                        {
                            bases.push(arg(self.hint(t)));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.state.self_type.borrow_mut().pop();
        self.pop_generics(pushed);
        Impl { name, line, end: self.end(node), bases, body, bounds, path }
    }

    fn structure(&self, node: Node) -> Class {
        let line = self.line(node);
        let name = field(node, "name").map(|n| self.text(n)).unwrap_or_default();
        let pushed = self.push_generics(node);
        let mut body = self.take_bound_uses();
        self.note_params(&name, node);
        self.state.self_type.borrow_mut().push(name_expr(&name, line));
        self.state.naming_free.set(true);
        body.extend(field(node, "body").map(|b| self.fields(b)).unwrap_or_default());
        self.state.naming_free.set(false);
        self.state.self_type.borrow_mut().pop();
        self.pop_generics(pushed);
        Class { name, line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body, doc: self.doc(node) }
    }

    /// The fields of a struct or of a variant: by name, or `0`, `1` and on for a tuple
    fn fields(&self, body: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match body.kind() {
            "field_declaration_list" => {
                for f in children(body).into_iter().filter(|n| n.kind() == "field_declaration") {
                    let Some(name) = field(f, "name") else { continue };
                    let hint = field(f, "type").map(|t| self.hint(t));
                    out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint, value: None });
                }
            }
            "ordered_field_declaration_list" => {
                let mut cursor = body.walk();
                let types: Vec<Node> = body.children_by_field_name("type", &mut cursor).collect();
                for (i, t) in types.into_iter().enumerate() {
                    out.push(Stmt::Assign { targets: vec![name_expr(&i.to_string(), self.line(t))], hint: Some(self.hint(t)), value: None });
                }
            }
            _ => {}
        }
        out
    }

    fn enumeration(&self, node: Node) -> Class {
        let line = self.line(node);
        let name = field(node, "name").map(|n| self.text(n)).unwrap_or_default();
        let pushed = self.push_generics(node);
        self.note_params(&name, node);
        self.state.self_type.borrow_mut().push(name_expr(&name, line));
        let uses = self.take_bound_uses();
        self.state.naming_free.set(true);
        let variants = field(node, "body").map(children).unwrap_or_default().into_iter().filter_map(|v| field(v, "name")).map(|n| self.text(n));
        let outer = self.state.variants.replace(variants.collect());
        let mut body = uses;
        for v in field(node, "body").map(children).unwrap_or_default().into_iter().filter(|n| n.kind() == "enum_variant") {
            let Some(vname) = field(v, "name") else { continue };
            let at = self.line(vname);
            match field(v, "body").filter(|b| matches!(b.kind(), "field_declaration_list" | "ordered_field_declaration_list")) {
                // A variant with fields is a class, which is an enum. Those of `Raw(DirEntryRaw)`
                // are named `0`, `1` and so on.
                Some(b) => body.push(Stmt::Class(Class {
                    name: self.text(vname),
                    line: at,
                    end: self.end(v),
                    bases: vec![arg(name_expr(&name, at))],
                    decorators: Vec::new(),
                    body: self.fields(b),
                    doc: None,
                })),
                None => body.push(Stmt::Assign { targets: vec![name_expr(&self.text(vname), at)], hint: Some(name_expr(&name, at)), value: None }),
            }
        }
        self.state.variants.replace(outer);
        self.state.naming_free.set(false);
        self.state.self_type.borrow_mut().pop();
        self.pop_generics(pushed);
        Class { name, line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body, doc: self.doc(node) }
    }

    /// The names of the type parameters of a struct or an enum, for its `impl` blocks
    fn note_params(&self, name: &str, node: Node) {
        let params = field(node, "type_parameters").map(children).unwrap_or_default();
        let names = params
            .into_iter()
            .filter(|p| !matches!(p.kind(), "lifetime" | "lifetime_parameter" | "const_parameter"))
            .filter_map(|p| field(p, "name").or_else(|| field(p, "left")).or(Some(p)).filter(|n| n.kind() == "type_identifier"))
            .map(|n| self.text(n))
            .collect();
        self.state.params_of.borrow_mut().insert(name.to_string(), names);
    }

    fn trait_item(&self, node: Node) -> Class {
        let line = self.line(node);
        let name = field(node, "name").map(|n| self.text(n)).unwrap_or_default();
        let pushed = self.push_generics(node);
        let uses = self.take_bound_uses();
        self.state.self_type.borrow_mut().push(name_expr(&name, line));
        let mut bases = Vec::new();
        if let Some(bounds) = field(node, "bounds") {
            for b in children(bounds) {
                if matches!(b.kind(), "type_identifier" | "scoped_type_identifier" | "generic_type") && !MARKERS.contains(&self.text(b).as_str()) {
                    bases.push(arg(self.path(b)));
                }
            }
        }
        let mut body = uses;
        for item in field(node, "body").map(children).unwrap_or_default() {
            match item.kind() {
                "function_item" | "function_signature_item" => body.push(Stmt::Function(self.function(item, true))),
                "const_item" => self.item(item, &mut body),
                _ => {}
            }
        }
        self.state.self_type.borrow_mut().pop();
        self.pop_generics(pushed);
        Class { name, line, end: self.end(node), bases, decorators: vec![name_expr("trait", line)], body, doc: self.doc(node) }
    }

    // ---------- use ----------

    /// `use a::b::{c, d as e, f::*, self}`, with the path before it in `before`
    fn use_tree(&self, node: Node, before: &[String], out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "scoped_use_list" => {
                let mut path = before.to_vec();
                if let Some(p) = field(node, "path") {
                    path.extend(self.segments(p));
                }
                if let Some(list) = field(node, "list") {
                    self.use_tree(list, &path, out);
                }
            }
            "use_list" => {
                for item in children(node) {
                    self.use_tree(item, before, out);
                }
            }
            "use_wildcard" => {
                let mut path = before.to_vec();
                if let Some(p) = children(node).into_iter().next() {
                    path.extend(self.segments(p));
                }
                out.push(Stmt::From { dotted: self.dotted(&path), up: 0, names: Vec::new(), all: true, line });
            }
            "use_as_clause" => {
                let Some(p) = field(node, "path") else { return };
                let alias = field(node, "alias").map(|a| self.text(a)).unwrap_or_default();
                let mut path = before.to_vec();
                path.extend(self.segments(p));
                self.use_one(path, Some(alias), line, out);
            }
            _ => {
                let mut path = before.to_vec();
                path.extend(self.segments(node));
                self.use_one(path, None, line, out);
            }
        }
    }

    fn use_one(&self, mut path: Vec<String>, alias: Option<String>, line: Line, out: &mut Vec<Stmt>) {
        // `use a::b::{self}` is `use a::b`.
        if path.len() > 1 && path.last().is_some_and(|l| l == "self") {
            path.pop();
        }
        let Some(name) = path.pop() else { return };
        let mut known_as = alias.unwrap_or(name.clone());
        // `use bstr::ByteSlice as _` brings the methods of the trait, and no name.
        if known_as == "_" {
            known_as = format!("{UNNAMED}{name}");
        }
        if path.is_empty() {
            if !matches!(name.as_str(), "self" | "crate" | "super") {
                out.push(Stmt::Import { dotted: name, known_as: Some(known_as), line });
            }
            return;
        }
        let dotted = self.dotted(&path);
        let names = vec![Imported { name, known_as, line }];
        out.push(Stmt::From { dotted, up: 0, names, all: false, line });
    }

    /// A path as the names of modules write it, as `super.a.b` for `super::a::b`
    fn dotted(&self, path: &[String]) -> String {
        path.join(".")
    }

    /// The names of a path, as `crate`, `a`, `b` for `crate::a::b`
    fn segments(&self, node: Node) -> Vec<String> {
        match node.kind() {
            "scoped_identifier" | "scoped_type_identifier" => {
                let mut out = field(node, "path").map(|p| self.segments(p)).unwrap_or_default();
                if let Some(n) = field(node, "name") {
                    out.push(self.text(n));
                }
                out
            }
            "generic_type" => field(node, "type").map(|t| self.segments(t)).unwrap_or_default(),
            _ => vec![self.text(node)],
        }
    }

    // ---------- generics ----------

    /// Puts in the type parameters of an item, with what bounds each. Gives how many.
    fn push_generics(&self, node: Node) -> usize {
        let mut found: Vec<(String, Option<Expr>)> = Vec::new();
        if let Some(params) = field(node, "type_parameters") {
            for p in children(params) {
                match p.kind() {
                    "type_parameter" => {
                        let Some(name) = field(p, "name") else { continue };
                        found.push((self.text(name), None));
                    }
                    "constrained_type_parameter" | "optional_type_parameter" => {
                        let Some(name) = field(p, "left").or_else(|| field(p, "name")) else { continue };
                        found.push((self.text(name), None));
                    }
                    _ => {}
                }
            }
            // The bounds come after all the names: `T: Iterator<Item = U>` may name another.
            let count = found.len();
            self.state.generics.borrow_mut().extend(found.drain(..));
            for p in children(params) {
                let name = field(p, "name").or_else(|| field(p, "left")).map(|n| self.text(n));
                if let (Some(name), Some(bounds)) = (name, field(p, "bounds")) {
                    let bound = self.bound(bounds);
                    self.set_bound(&name, bound);
                    self.note_bound_uses(bounds);
                }
            }
            return count + self.where_clause(node);
        }
        self.where_clause(node)
    }

    fn where_clause(&self, node: Node) -> usize {
        let mut cursor = node.walk();
        let clause = node.children(&mut cursor).find(|n| n.kind() == "where_clause");
        for pred in clause.map(children).unwrap_or_default() {
            let (Some(left), Some(bounds)) = (field(pred, "left"), field(pred, "bounds")) else { continue };
            let name = self.text(left);
            if self.generic(&name).is_some() {
                let bound = self.bound(bounds);
                self.set_bound(&name, bound);
                self.note_bound_uses(bounds);
            }
        }
        0
    }

    fn set_bound(&self, name: &str, bound: Option<Expr>) {
        let Some(bound) = bound else { return };
        let mut generics = self.state.generics.borrow_mut();
        if let Some(slot) = generics.iter_mut().rev().find(|(n, _)| n == name)
            && slot.1.is_none()
        {
            slot.1 = Some(bound);
        }
    }

    fn pop_generics(&self, count: usize) {
        let mut generics = self.state.generics.borrow_mut();
        let keep = generics.len().saturating_sub(count);
        generics.truncate(keep);
    }

    /// A type parameter around, with its bound when it has one
    fn generic(&self, name: &str) -> Option<Option<Expr>> {
        self.state.generics.borrow().iter().rev().find(|(n, _)| n == name).map(|(_, b)| b.clone())
    }

    /// The trait that says what a type is, of those that bound it
    fn note_bound_uses(&self, bounds: Node) {
        let uses = children(bounds).into_iter().filter(|b| !matches!(b.kind(), "lifetime" | "removed_trait_bound" | "higher_ranked_trait_bound"));
        let uses: Vec<Stmt> = uses.map(|b| Stmt::Expr(self.hint(b))).collect();
        self.state.bound_uses.borrow_mut().extend(uses);
    }

    /// The uses of the traits that bound the type parameters read last
    fn take_bound_uses(&self) -> Vec<Stmt> {
        std::mem::take(&mut *self.state.bound_uses.borrow_mut())
    }

    fn bound(&self, bounds: Node) -> Option<Expr> {
        for b in children(bounds) {
            if b.kind() == "function_type" {
                return Some(self.hint(b));
            }
            let base = match b.kind() {
                "generic_type" => field(b, "type"),
                "type_identifier" | "scoped_type_identifier" => Some(b),
                _ => None,
            };
            let Some(base) = base else { continue };
            let name = self.segments(base).pop().unwrap_or_default();
            if MARKERS.contains(&name.as_str()) || matches!(name.as_str(), "Fn" | "FnMut" | "FnOnce") {
                continue;
            }
            return Some(self.hint(b));
        }
        None
    }

    // ---------- types ----------

    /// What a type says a value is
    fn hint(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "type_identifier" | "identifier" => {
                let name = self.text(node);
                if name == "Self" {
                    return self.self_type(line);
                }
                match self.generic(&name) {
                    Some(Some(bound)) => bounded(&bound, line),
                    Some(None) if self.state.naming_free.get() => name_expr(&format!("{FREE}{name}"), line),
                    Some(None) => self.plain(node),
                    None if self.state.variants.borrow().contains(&name) => {
                        Expr { line, kind: ExprKind::Attr(Box::new(name_expr(SELF, line)), name) }
                    }
                    None => name_expr(&name, line),
                }
            }
            "primitive_type" => name_expr(&self.text(node), line),
            "reference_type" | "pointer_type" => field(node, "type").map(|t| self.hint(t)).unwrap_or(self.plain(node)),
            "generic_type" => {
                let Some(base) = field(node, "type") else { return self.plain(node) };
                let name = self.segments(base).pop().unwrap_or_default();
                let mut types = Vec::new();
                let mut item = None;
                for a in field(node, "type_arguments").map(children).unwrap_or_default() {
                    match a.kind() {
                        "lifetime" => {}
                        "type_binding" => {
                            if field(a, "name").is_some_and(|n| self.text(n) == "Item") {
                                item = field(a, "type").map(|t| self.hint(t));
                            }
                        }
                        _ => types.push(self.hint(a)),
                    }
                }
                if HOLDERS.contains(&name.as_str()) {
                    return types.into_iter().next().unwrap_or(self.plain(node));
                }
                if LISTS.contains(&name.as_str()) {
                    let item = item.or_else(|| types.into_iter().next()).unwrap_or(self.plain(node));
                    return Expr { line, kind: ExprKind::Index(Box::new(name_expr("Vec", line)), vec![item]) };
                }
                if MAPS.contains(&name.as_str()) {
                    return Expr { line, kind: ExprKind::Index(Box::new(name_expr("HashMap", line)), types) };
                }
                Expr { line, kind: ExprKind::Index(Box::new(self.path(base)), types) }
            }
            "array_type" => {
                let item = field(node, "element").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Expr { line, kind: ExprKind::Index(Box::new(name_expr("Vec", line)), vec![item]) }
            }
            "tuple_type" => {
                let items = children(node).into_iter().map(|t| self.hint(t)).collect();
                Expr { line, kind: ExprKind::Index(Box::new(name_expr("tuple", line)), items) }
            }
            // `Fn(A, B) -> C` is written as Kotlin's `(A, B) -> C`, with no receiver.
            "function_type" => {
                let mut keys = vec![Expr { line, kind: ExprKind::Nothing }];
                keys.extend(field(node, "parameters").map(children).unwrap_or_default().into_iter().map(|t| self.hint(t)));
                keys.push(field(node, "return_type").map(|t| self.hint(t)).unwrap_or(Expr { line, kind: ExprKind::Nothing }));
                Expr { line, kind: ExprKind::Index(Box::new(name_expr(crate::lang::kotlin::FUNCTION_TYPE, line)), keys) }
            }
            "abstract_type" | "dynamic_type" => field(node, "trait").map(|t| self.hint(t)).unwrap_or(self.plain(node)),
            "bounded_type" => children(node)
                .into_iter()
                .find(|t| t.kind() != "lifetime" && !MARKERS.contains(&self.text(*t).as_str()))
                .map(|t| self.hint(t))
                .unwrap_or(self.plain(node)),
            "scoped_type_identifier" => {
                // `Self::Item` and `T::Error` name no type that was read.
                let prefix = field(node, "path").map(|p| self.text(p)).unwrap_or_default();
                if prefix == "Self" || self.generic(&prefix).is_some() {
                    return self.plain(node);
                }
                self.path(node)
            }
            "bracketed_type" | "qualified_type" => self.path(node),
            _ => self.plain(node),
        }
    }

    fn self_type(&self, line: Line) -> Expr {
        match self.state.self_type.borrow().last() {
            Some(e) => Expr { line, ..e.clone() },
            None => name_expr("Self", line),
        }
    }

    /// A path, as `crate::a::f` or `Ship::new`: the attributes of the names before it
    fn path(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "identifier" | "type_identifier" => {
                let name = self.text(node);
                if name == "Self" {
                    return self.self_type(line);
                }
                match self.generic(&name) {
                    Some(Some(bound)) => bounded(&bound, line),
                    Some(None) => self.plain(node),
                    None => name_expr(&name, line),
                }
            }
            "self" => name_expr(SELF, line),
            "crate" => name_expr("crate", line),
            "super" => name_expr("super", line),
            "scoped_identifier" | "scoped_type_identifier" => {
                let name = field(node, "name").map(|n| self.text(n)).unwrap_or_default();
                let at = field(node, "name").map(|n| self.line(n)).unwrap_or(line);
                match field(node, "path") {
                    // `ast::Item` names the module `ast`, also where a variable `ast` is.
                    Some(p) if p.kind() == "identifier" && self.state.locals.borrow().contains(&self.text(p)) => {
                        let module = Expr { line: at, kind: ExprKind::Attr(Box::new(name_expr(SELF, at)), self.text(p)) };
                        Expr { line: at, kind: ExprKind::Attr(Box::new(module), name) }
                    }
                    Some(p) => {
                        let base = self.path(p);
                        if matches!(base.kind, ExprKind::Plain) {
                            return base;
                        }
                        Expr { line: at, kind: ExprKind::Attr(Box::new(base), name) }
                    }
                    None => name_expr(&name, at),
                }
            }
            "generic_type" => field(node, "type").map(|t| self.path(t)).unwrap_or(self.plain(node)),
            "generic_function" => field(node, "function").map(|t| self.path(t)).unwrap_or(self.plain(node)),
            "bracketed_type" => match children(node).into_iter().next() {
                Some(q) if q.kind() == "qualified_type" => self.path(q),
                Some(t) => self.hint(t),
                None => self.plain(node),
            },
            "qualified_type" => field(node, "alias").or_else(|| field(node, "type")).map(|t| self.path(t)).unwrap_or(self.plain(node)),
            _ => self.hint(node),
        }
    }

    // ---------- functions ----------

    fn function(&self, node: Node, in_class: bool) -> Function {
        let line = self.line(node);
        let name = field(node, "name").map(|n| self.text(n)).unwrap_or_default();
        let pushed = self.push_generics(node);
        let outer = self.state.locals.borrow().len();
        let mut params = Vec::new();
        let mut start = self.take_bound_uses();
        let mut has_self = false;
        for p in field(node, "parameters").map(children).unwrap_or_default() {
            match p.kind() {
                "self_parameter" => {
                    has_self = true;
                    params.push(Param { name: "self".into(), line: self.line(p), hint: None, default: None, spread: false });
                }
                "parameter" => params.push(self.param(p, &mut start)),
                _ => {}
            }
        }
        // What a type parameter of the result is, when an argument says: `T` of `x: T`, or of
        // `f: impl FnOnce() -> T`
        let given = self.given_params(node);
        let marked = given.len();
        self.state.generics.borrow_mut().extend(given);
        let returns = field(node, "return_type").map(|t| self.hint(t));
        self.pop_generics(marked);
        start.extend(field(node, "body").map(|b| self.block(b, Tail::Return)).unwrap_or_default());
        self.state.locals.borrow_mut().truncate(outer);
        self.pop_generics(pushed);
        let decorators = match in_class && !has_self {
            true => vec![name_expr("staticmethod", line)],
            false => Vec::new(),
        };
        Function { name, line, end: self.end(node), params, returns, decorators, body: start, doc: self.doc(node) }
    }

    /// The type parameters of a function with no bound that an argument gives: each with what
    /// the caller gives for it, as `given!0`, or a call of it
    fn given_params(&self, node: Node) -> Vec<(String, Option<Expr>)> {
        let mut out = Vec::new();
        let params = field(node, "parameters").map(children).unwrap_or_default();
        let mut at = 0;
        for p in params {
            if p.kind() != "parameter" {
                continue;
            }
            let i = at;
            at += 1;
            let Some(ty) = field(p, "type") else { continue };
            let line = self.line(p);
            let given = name_expr(&format!("{GIVEN}{i}"), line);
            let free = |n: &str| matches!(self.generic(n), Some(None));
            match ty.kind() {
                "type_identifier" if free(&self.text(ty)) => out.push((self.text(ty), Some(given))),
                // `f: F` with `F: FnOnce() -> T`, or `f: impl FnOnce() -> T`
                _ => {
                    let returned = match ty.kind() {
                        "abstract_type" => find(ty, "function_type").and_then(|f| field(f, "return_type")),
                        "type_identifier" => self.fn_bound(node, &self.text(ty)),
                        _ => None,
                    };
                    let Some(r) = returned.and_then(|r| self.unwrapped(r)) else { continue };
                    if r.kind() == "type_identifier" && free(&self.text(r)) {
                        let call = Expr { line, kind: ExprKind::Call(Box::new(given), Vec::new()) };
                        out.push((self.text(r), Some(call)));
                    }
                }
            }
        }
        out
    }

    /// The type that the `Fn` bound of a type parameter gives back, as `T` of `F: FnMut() -> T`
    fn fn_bound<'t>(&self, node: Node<'t>, name: &str) -> Option<Node<'t>> {
        let mut places = field(node, "type_parameters").map(children).unwrap_or_default();
        let mut cursor = node.walk();
        if let Some(clause) = node.children(&mut cursor).find(|n| n.kind() == "where_clause") {
            places.extend(children(clause));
        }
        places.into_iter().find_map(|p| {
            let left = field(p, "name").or_else(|| field(p, "left"))?;
            if self.text(left) != name {
                return None;
            }
            children(field(p, "bounds")?).into_iter().find(|b| b.kind() == "function_type").and_then(|f| field(f, "return_type"))
        })
    }

    /// The type that a holder holds, as `T` of `Result<T, E>`, or the type itself
    fn unwrapped<'t>(&self, mut node: Node<'t>) -> Option<Node<'t>> {
        for _ in 0..4 {
            if node.kind() != "generic_type" {
                break;
            }
            let base = field(node, "type").map(|t| self.text(t)).unwrap_or_default();
            if !HOLDERS.contains(&base.rsplit("::").next().unwrap_or(&base)) {
                break;
            }
            node = field(node, "type_arguments").and_then(|a| children(a).into_iter().next())?;
        }
        Some(node)
    }

    /// A parameter. One that takes its value apart names it in `start`.
    fn param(&self, p: Node, start: &mut Vec<Stmt>) -> Param {
        let line = self.line(p);
        let hint = field(p, "type").map(|t| self.hint(t));
        let pattern = field(p, "pattern").unwrap_or(p);
        let name = match pattern.kind() {
            "identifier" => self.text(pattern),
            "mut_pattern" | "ref_pattern" => children(pattern).into_iter().find(|n| n.kind() == "identifier").map(|n| self.text(n)).unwrap_or("_".into()),
            "self" => "self".into(),
            _ => {
                let at = format!("arg!{}", self.state.patterns.get());
                self.state.patterns.set(self.state.patterns.get() + 1);
                start.extend(self.bind(pattern, name_expr(&at, line)));
                at
            }
        };
        self.state.locals.borrow_mut().push(name.clone());
        Param { name, line, hint, default: None, spread: false }
    }

    fn closure(&self, node: Node) -> Function {
        let line = self.line(node);
        let mut params = Vec::new();
        let mut start = Vec::new();
        for p in field(node, "parameters").map(children).unwrap_or_default() {
            match p.kind() {
                "parameter" => params.push(self.param(p, &mut start)),
                "identifier" => {
                    self.state.locals.borrow_mut().push(self.text(p));
                    params.push(Param { name: self.text(p), line: self.line(p), hint: None, default: None, spread: false });
                }
                _ => {
                    let at = format!("arg!{}", self.state.patterns.get());
                    self.state.patterns.set(self.state.patterns.get() + 1);
                    start.extend(self.bind(p, name_expr(&at, self.line(p))));
                    params.push(Param { name: at, line: self.line(p), hint: None, default: None, spread: false });
                }
            }
        }
        let returns = field(node, "return_type").map(|t| self.hint(t));
        if let Some(body) = field(node, "body") {
            start.extend(self.statement(body, Tail::Return));
        }
        Function { name: String::new(), line, end: self.end(node), params, returns, decorators: Vec::new(), body: start, doc: None }
    }

    // ---------- statements ----------

    /// The statements of a block, whose last expression does what `tail` says
    fn block(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        if node.kind() != "block" {
            return self.statement(node, tail);
        }
        let kids = children(node);
        let mut out = Vec::new();
        let mut impls = Vec::new();
        for (i, kid) in kids.iter().enumerate() {
            let last = i + 1 == kids.len();
            match kid.kind() {
                "let_declaration" => out.extend(self.let_declaration(*kid)),
                "expression_statement" => {
                    let Some(inner) = children(*kid).into_iter().next() else { continue };
                    // A block-like expression at the end, with no `;`, is the value of the block.
                    let ends = kid.child(kid.child_count().saturating_sub(1)).is_some_and(|c| c.kind() == ";");
                    let tail = if last && !ends { tail } else { Tail::Drop };
                    out.extend(self.statement(inner, tail));
                }
                "impl_item" => impls.push(self.impl_block(*kid)),
                "mod_item" => self.module(*kid, None, false, &mut out),
                "macro_invocation" if !last => out.extend(self.macro_stmts(*kid, Tail::Drop)),
                "empty_statement" | "attribute_item" | "inner_attribute_item" | "macro_definition" => {}
                k if is_item(k) => self.item(*kid, &mut out),
                _ => out.extend(self.statement(*kid, if last { tail } else { Tail::Drop })),
            }
        }
        if !impls.is_empty() {
            self.place_impls(&mut out, impls);
        }
        bound_free(&mut out, "", &Expr { line: 0, kind: ExprKind::Plain });
        out
    }

    fn let_declaration(&self, node: Node) -> Vec<Stmt> {
        let line = self.line(node);
        let mut out = Vec::new();
        // `let Some(x) = y else { return };`
        if let Some(alt) = field(node, "alternative") {
            let body = children(alt).into_iter().next().map(|b| self.block(b, Tail::Drop)).unwrap_or_default();
            out.push(Stmt::If { test: self.plain(alt), body, other: Vec::new() });
        }
        let hint = field(node, "type").map(|t| self.hint(t));
        let value = field(node, "value").map(|v| self.expr(v));
        let Some(pattern) = field(node, "pattern") else { return out };
        for n in [pattern].into_iter().chain(children(pattern)).filter(|n| n.kind() == "identifier") {
            self.state.locals.borrow_mut().push(self.text(n));
        }
        let simple = |p: Node| matches!(p.kind(), "identifier") && self.is_binding(&self.text(p));
        match pattern.kind() {
            "identifier" if simple(pattern) => {
                let target = name_expr(&self.text(pattern), self.line(pattern));
                out.push(Stmt::Assign { targets: vec![target], hint: hint.or_else(|| declares(line)), value });
            }
            "mut_pattern" | "ref_pattern" if children(pattern).into_iter().next().is_some_and(simple) => {
                let n = children(pattern)[0];
                let target = name_expr(&self.text(n), self.line(n));
                out.push(Stmt::Assign { targets: vec![target], hint: hint.or_else(|| declares(line)), value });
            }
            "tuple_pattern" if children(pattern).into_iter().all(simple) && hint.is_none() => {
                let items = children(pattern).into_iter().map(|n| name_expr(&self.text(n), self.line(n))).collect();
                out.push(Stmt::Assign { targets: vec![Expr { line, kind: ExprKind::Tuple(items) }], hint: declares(line), value });
            }
            _ => {
                let at = self.temp();
                out.push(Stmt::Assign { targets: vec![name_expr(&at, line)], hint: hint.or_else(|| declares(line)), value });
                out.extend(self.bind(pattern, name_expr(&at, line)));
            }
        }
        out
    }

    /// The name of a value that a pattern takes apart
    fn temp(&self) -> String {
        let n = self.state.patterns.get();
        self.state.patterns.set(n + 1);
        format!("pat!{n}")
    }

    /// A name in a pattern names a new value, unless it is a constant or a variant, which start
    /// with a capital letter.
    fn is_binding(&self, name: &str) -> bool {
        name.starts_with(|c: char| c.is_lowercase() || c == '_') && name != "_"
    }

    /// What taking `value` apart with a pattern sets, and the paths the pattern uses
    fn bind(&self, pattern: Node, value: Expr) -> Vec<Stmt> {
        let line = self.line(pattern);
        let set = |name: Node, value: Expr| {
            self.state.locals.borrow_mut().push(self.text(name));
            Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: declares(self.line(name)), value: Some(value) }
        };
        let attr = |value: &Expr, name: &str, at: Line| Expr { line: at, kind: ExprKind::Attr(Box::new(value.clone()), name.to_string()) };
        match pattern.kind() {
            "identifier" => {
                let name = self.text(pattern);
                match self.is_binding(&name) {
                    true => vec![set(pattern, value)],
                    false if name == "None" || name == "_" => Vec::new(),
                    false => vec![Stmt::Expr(self.path(pattern))],
                }
            }
            "mut_pattern" | "ref_pattern" | "reference_pattern" | "match_pattern" => {
                children(pattern).into_iter().next().map(|p| self.bind(p, value)).unwrap_or_default()
            }
            "captured_pattern" => {
                let parts = children(pattern);
                let mut out = Vec::new();
                if let Some(first) = parts.first() {
                    out.extend(self.bind(*first, value.clone()));
                }
                for p in parts.iter().skip(1) {
                    out.extend(self.bind(*p, value.clone()));
                }
                out
            }
            "tuple_pattern" => children(pattern)
                .into_iter()
                .enumerate()
                .flat_map(|(i, p)| self.bind(p, Expr { line, kind: ExprKind::Index(Box::new(value.clone()), vec![Expr { line, kind: ExprKind::Int(i) }]) }))
                .collect(),
            "slice_pattern" => children(pattern)
                .into_iter()
                .flat_map(|p| self.bind(p, Expr { line, kind: ExprKind::Index(Box::new(value.clone()), vec![Expr { line, kind: ExprKind::Int(0) }]) }))
                .collect(),
            "or_pattern" => {
                let mut out = Vec::new();
                for (i, p) in children(pattern).into_iter().enumerate() {
                    let got = self.bind(p, value.clone());
                    // Each choice sets the same names: the first one sets them, and the others use paths.
                    out.extend(got.into_iter().filter(|s| i == 0 || matches!(s, Stmt::Expr(_))));
                }
                out
            }
            "tuple_struct_pattern" => {
                let Some(ty) = field(pattern, "type") else { return Vec::new() };
                let path = self.path(ty);
                let name = last_name(&path).unwrap_or("").to_string();
                let parts: Vec<Node> = children(pattern).into_iter().filter(|p| p.id() != ty.id()).collect();
                match name.as_str() {
                    "Some" | "Ok" => parts.first().map(|p| self.bind(*p, value)).unwrap_or_default(),
                    "Err" | "None" => Vec::new(),
                    _ => {
                        let typed = Expr { line, kind: ExprKind::Cast(Box::new(value), Box::new(path.clone())) };
                        let mut out = vec![Stmt::Expr(path)];
                        for (i, p) in parts.into_iter().enumerate() {
                            out.extend(self.bind(p, attr(&typed, &i.to_string(), self.line(p))));
                        }
                        out
                    }
                }
            }
            "struct_pattern" => {
                let Some(ty) = field(pattern, "type") else { return Vec::new() };
                let path = self.path(ty);
                let typed = Expr { line, kind: ExprKind::Cast(Box::new(value), Box::new(path.clone())) };
                let mut out = vec![Stmt::Expr(path)];
                for f in children(pattern).into_iter().filter(|n| n.kind() == "field_pattern") {
                    let Some(name) = field(f, "name") else { continue };
                    let got = attr(&typed, &self.text(name), self.line(name));
                    match field(f, "pattern") {
                        Some(p) => out.extend(self.bind(p, got)),
                        None if self.is_binding(&self.text(name)) => out.push(set(name, got)),
                        None => out.push(Stmt::Expr(got)),
                    }
                }
                out
            }
            "scoped_identifier" => vec![Stmt::Expr(self.path(pattern))],
            _ => Vec::new(),
        }
    }

    /// A statement, or the statements of an expression that holds statements
    fn statement(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        match node.kind() {
            "if_expression" => self.if_statement(node, tail),
            "match_expression" => self.match_statement(node, tail),
            "while_expression" => {
                let mut body = Vec::new();
                if let Some(c) = field(node, "condition") {
                    let (test, set) = self.condition(c);
                    body.push(Stmt::Expr(test));
                    body.extend(set);
                }
                body.extend(field(node, "body").map(|b| self.block(b, Tail::Drop)).unwrap_or_default());
                vec![Stmt::While { test: self.plain(node), body, other: Vec::new() }]
            }
            "loop_expression" => {
                let body = field(node, "body").map(|b| self.block(b, Tail::Drop)).unwrap_or_default();
                vec![Stmt::While { test: self.plain(node), body, other: Vec::new() }]
            }
            "for_expression" => {
                let over = field(node, "value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let mut body = Vec::new();
                let target = match field(node, "pattern") {
                    Some(p) if p.kind() == "identifier" => name_expr(&self.text(p), self.line(p)),
                    Some(p) if p.kind() == "tuple_pattern" && children(p).into_iter().all(|n| n.kind() == "identifier") => Expr {
                        line: self.line(p),
                        kind: ExprKind::Tuple(children(p).into_iter().map(|n| name_expr(&self.text(n), self.line(n))).collect()),
                    },
                    Some(p) => {
                        let at = self.temp();
                        body.extend(self.bind(p, name_expr(&at, self.line(p))));
                        name_expr(&at, self.line(p))
                    }
                    None => self.plain(node),
                };
                body.extend(field(node, "body").map(|b| self.block(b, Tail::Drop)).unwrap_or_default());
                vec![Stmt::For { target, over, body, other: Vec::new() }]
            }
            "block" => self.block(node, tail),
            "unsafe_block" | "async_block" | "const_block" | "gen_block" | "try_block" | "labeled_block" => {
                match children(node).into_iter().find(|n| n.kind() == "block") {
                    Some(b) => self.block(b, tail),
                    None => Vec::new(),
                }
            }
            "parenthesized_expression" => match children(node).into_iter().next() {
                Some(inner) => self.statement(inner, tail),
                None => Vec::new(),
            },
            "return_expression" => vec![Stmt::Return(children(node).into_iter().next().map(|v| self.expr(v)), line)],
            "break_expression" => {
                let mut out: Vec<Stmt> = children(node).into_iter().filter(|n| n.kind() != "label").map(|v| Stmt::Expr(self.expr(v))).collect();
                out.push(Stmt::Jump);
                out
            }
            "continue_expression" => vec![Stmt::Jump],
            "assignment_expression" => {
                let (Some(left), Some(right)) = (field(node, "left"), field(node, "right")) else { return Vec::new() };
                vec![Stmt::Assign { targets: vec![self.target(left)], hint: None, value: Some(self.expr(right)) }]
            }
            "compound_assignment_expr" => {
                let (Some(left), Some(right)) = (field(node, "left"), field(node, "right")) else { return Vec::new() };
                vec![Stmt::Change(self.target(left), self.expr(right))]
            }
            "macro_invocation" => self.macro_stmts(node, tail),
            "let_declaration" => self.let_declaration(node),
            "expression_statement" => children(node).into_iter().next().map(|e| self.statement(e, tail)).unwrap_or_default(),
            _ => {
                let e = self.expr(node);
                match tail {
                    Tail::Return => vec![Stmt::Return(Some(e), line)],
                    Tail::Drop => vec![Stmt::Expr(e)],
                }
            }
        }
    }

    /// What an assignment sets: `*x = y` sets `x`.
    fn target(&self, node: Node) -> Expr {
        match node.kind() {
            "unary_expression" | "parenthesized_expression" | "reference_expression" => {
                children(node).into_iter().next().map(|n| self.target(n)).unwrap_or(self.plain(node))
            }
            _ => self.expr(node),
        }
    }

    /// The test of `if` or `while`, and what its `let` patterns set
    fn condition(&self, node: Node) -> (Expr, Vec<Stmt>) {
        match node.kind() {
            "let_condition" => {
                let value = field(node, "value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let at = self.temp();
                let line = value.line;
                let mut set = vec![Stmt::Assign { targets: vec![name_expr(&at, line)], hint: declares(line), value: Some(value) }];
                if let Some(p) = field(node, "pattern") {
                    set.extend(self.bind(p, name_expr(&at, line)));
                }
                (self.plain(node), set)
            }
            "let_chain" => {
                let mut tests = Vec::new();
                let mut set = Vec::new();
                for part in children(node) {
                    let (test, more) = self.condition(part);
                    tests.push(test);
                    set.extend(more);
                }
                (self.other(node, tests), set)
            }
            _ => (self.expr(node), Vec::new()),
        }
    }

    fn if_statement(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let mut out = Vec::new();
        let (test, set) = match field(node, "condition") {
            Some(c) => self.condition(c),
            None => (self.plain(node), Vec::new()),
        };
        // What a `let` takes apart is worked out before the test.
        let mut body = Vec::new();
        for s in set {
            match &s {
                Stmt::Assign { targets, .. } if targets.iter().any(|t| matches!(&t.kind, ExprKind::Name(n) if n.starts_with("pat!"))) => {
                    out.push(s)
                }
                _ => body.push(s),
            }
        }
        body.extend(field(node, "consequence").map(|b| self.block(b, tail)).unwrap_or_default());
        let other = match field(node, "alternative").and_then(|e| children(e).into_iter().next()) {
            Some(inner) => self.statement(inner, tail),
            None => Vec::new(),
        };
        out.push(Stmt::If { test, body, other });
        out
    }

    fn match_statement(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        let subject = field(node, "value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
        let at = self.temp();
        let mut cases = Vec::new();
        for arm in field(node, "body").map(children).unwrap_or_default().into_iter().filter(|n| n.kind() == "match_arm") {
            let mut body = Vec::new();
            if let Some(p) = field(arm, "pattern") {
                if let Some(pattern) = children(p).into_iter().find(|n| field(p, "condition").is_none_or(|c| c.id() != n.id())) {
                    body.extend(self.bind(pattern, name_expr(&at, line)));
                }
                if let Some(guard) = field(p, "condition") {
                    let (test, set) = self.condition(guard);
                    body.extend(set);
                    body.push(Stmt::Expr(test));
                }
            }
            if let Some(value) = field(arm, "value") {
                body.extend(self.statement(value, tail));
            }
            cases.push((Vec::new(), body));
        }
        vec![
            Stmt::Assign { targets: vec![name_expr(&at, line)], hint: declares(line), value: Some(subject) },
            Stmt::Match { subject: name_expr(&at, line), cases },
        ]
    }

    /// Statements that give a value: a function that runs in place, as `if` and `match` do in Kotlin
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

    // ---------- expressions ----------

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => match self.text(node).as_str() {
                "None" => Nothing,
                name => Name(name.to_string()),
            },
            "self" => Name("self".into()),
            "scoped_identifier" | "generic_function" | "scoped_type_identifier" | "type_identifier" => return self.path(node),
            "field_expression" => {
                let value = field(node, "value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let Some(name) = field(node, "field") else { return value };
                return Expr { line: self.line(name), kind: Attr(Box::new(value), self.text(name)) };
            }
            "call_expression" => return self.call(node),
            "macro_invocation" => return self.macro_expr(node),
            "struct_expression" => {
                let class = field(node, "name").map(|n| self.path(n)).unwrap_or(self.plain(node));
                let mut fields = Vec::new();
                let mut rest = Vec::new();
                for f in field(node, "body").map(children).unwrap_or_default() {
                    match f.kind() {
                        "field_initializer" => {
                            let (Some(name), Some(value)) = (field(f, "field"), field(f, "value")) else { continue };
                            let mut value = self.expr(value);
                            value.line = self.line(name);
                            fields.push(Arg { name: Some(self.text(name)), spread: false, value });
                        }
                        "shorthand_field_initializer" => {
                            let Some(n) = children(f).into_iter().next() else { continue };
                            fields.push(Arg { name: Some(self.text(n)), spread: false, value: name_expr(&self.text(n), self.line(n)) });
                        }
                        "base_field_initializer" => rest.extend(children(f).into_iter().map(|e| arg(self.expr(e)))),
                        _ => {}
                    }
                }
                let made = Expr { line, kind: Call(Box::new(class), rest) };
                return match fields.is_empty() {
                    true => made,
                    false => Expr { line, kind: Init(Box::new(made), fields) },
                };
            }
            "index_expression" => {
                let parts = children(node);
                let base = parts.first().map(|b| self.expr(*b)).unwrap_or(self.plain(node));
                let key = parts.get(1).map(|k| self.expr(*k)).unwrap_or(self.plain(node));
                let key = match parts.get(1).map(|k| k.kind()) {
                    Some("range_expression") => Expr { line, kind: Slice(vec![key]) },
                    _ => key,
                };
                Index(Box::new(base), vec![key])
            }
            "tuple_expression" => Tuple(children(node).into_iter().filter(|n| n.kind() != "attribute_item").map(|e| self.expr(e)).collect()),
            "array_expression" => {
                let length = field(node, "length");
                List(children(node).into_iter().filter(|n| length.is_none_or(|l| l.id() != n.id())).map(|e| self.expr(e)).collect())
            }
            "unit_expression" => Nothing,
            "parenthesized_expression" | "reference_expression" | "try_expression" | "await_expression" => {
                let inner = field(node, "value").or_else(|| children(node).into_iter().next());
                return inner.map(|n| self.expr(n)).unwrap_or(self.plain(node));
            }
            "unary_expression" => {
                let inner = children(node).into_iter().next().map(|n| self.expr(n)).unwrap_or(self.plain(node));
                // `*x` is `x`; `!x` and `-x` are a bool and a number.
                if self.text(node).starts_with('*') {
                    return inner;
                }
                Other(vec![inner])
            }
            "type_cast_expression" => {
                let value = field(node, "value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let ty = field(node, "type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Cast(Box::new(value), Box::new(ty))
            }
            "binary_expression" => {
                let left = field(node, "left").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let right = field(node, "right").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let op = field(node, "operator").map(|o| self.text(o)).unwrap_or_default();
                Binary(op, Box::new(left), Box::new(right))
            }
            "range_expression" => Other(children(node).into_iter().map(|e| self.expr(e)).collect()),
            "closure_expression" => Func(Box::new(self.closure(node))),
            "if_expression" | "match_expression" | "block" | "unsafe_block" | "async_block" | "const_block" | "loop_expression"
            | "while_expression" | "for_expression" | "gen_block" | "try_block" | "labeled_block" => {
                return self.run_in_place(node, self.statement(node, Tail::Return));
            }
            "assignment_expression" | "compound_assignment_expr" | "return_expression" | "break_expression" | "continue_expression"
            | "let_declaration" => {
                return self.run_in_place(node, self.statement(node, Tail::Drop));
            }
            "string_literal" | "raw_string_literal" => {
                let text: String = children(node).into_iter().filter(|n| n.kind() == "string_content").map(|n| self.text(n)).collect();
                Text(text)
            }
            "integer_literal" => match self.text(node).replace('_', "").parse::<usize>() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "char_literal" | "boolean_literal" | "float_literal" | "metavariable" => Plain,
            "let_condition" | "let_chain" => {
                let (test, _) = self.condition(node);
                return test;
            }
            "yield_expression" => Yield(children(node).into_iter().next().map(|e| Box::new(self.expr(e)))),
            _ => Other(children(node).into_iter().filter(|n| !n.kind().ends_with("type") && n.kind() != "type_arguments").map(|e| self.expr(e)).collect()),
        };
        Expr { line, kind }
    }

    fn args(&self, node: Node) -> Vec<Arg> {
        children(node).into_iter().filter(|n| n.kind() != "attribute_item").map(|e| arg(self.expr(e))).collect()
    }

    fn call(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let args = field(node, "arguments").map(|a| self.args(a)).unwrap_or_default();
        let Some(f) = field(node, "function") else { return self.other(node, args.into_iter().map(|a| a.value).collect()) };
        let callee = match f.kind() {
            "identifier" | "scoped_identifier" | "generic_function" => self.path(f),
            _ => self.expr(f),
        };
        // `Some(x)` and `Box::new(x)` are `x`.
        let wrapper = match &callee.kind {
            Name(n) => matches!(n.as_str(), "Some" | "Ok"),
            Attr(base, n) => matches!(n.as_str(), "new" | "from" | "pin") && last_name(base).is_some_and(|b| BOXES.contains(&b)),
            _ => false,
        };
        if wrapper && args.len() == 1 {
            return args.into_iter().next().map(|a| a.value).unwrap_or(self.plain(node));
        }
        // `Shape::Circle(r)` makes a value of the enum.
        if let Attr(base, n) = &callee.kind
            && n.starts_with(char::is_uppercase)
            && matches!(f.kind(), "scoped_identifier")
        {
            let base = (**base).clone();
            let made = Expr { line: callee.line, kind: Call(Box::new(callee), args) };
            return Expr { line, kind: Cast(Box::new(made), Box::new(base)) };
        }
        Expr { line: callee.line, kind: Call(Box::new(callee), args) }
    }

    // ---------- macros ----------

    /// The value of a macro: a list for `vec!`, text for `format!`, the argument of `dbg!`
    fn macro_expr(&self, node: Node) -> Expr {
        let line = self.line(node);
        let name = self.macro_name(node);
        match self.macro_code(node) {
            Ok(mut args) => match name.as_str() {
                "vec" => Expr { line, kind: ExprKind::List(args) },
                "dbg" if args.len() == 1 => args.remove(0),
                "env" | "option_env" => setting_macro(&name, args, line),
                "format" => Expr { line, kind: ExprKind::Other(args) },
                _ => Expr { line, kind: ExprKind::Other(args) },
            },
            Err(code) if code.is_empty() => Expr { line, kind: ExprKind::Plain },
            Err(code) => self.run_in_place(node, code),
        }
    }

    fn macro_stmts(&self, node: Node, tail: Tail) -> Vec<Stmt> {
        let line = self.line(node);
        match self.macro_code(node) {
            Ok(args) if tail == Tail::Return => vec![Stmt::Return(Some(self.macro_value(node, args)), line)],
            Ok(args) => args.into_iter().map(Stmt::Expr).collect(),
            Err(code) => code,
        }
    }

    fn macro_value(&self, node: Node, mut args: Vec<Expr>) -> Expr {
        let line = self.line(node);
        match self.macro_name(node).as_str() {
            "vec" => Expr { line, kind: ExprKind::List(args) },
            "dbg" if args.len() == 1 => args.remove(0),
            name @ ("env" | "option_env") => setting_macro(name, args, line),
            _ => Expr { line, kind: ExprKind::Other(args) },
        }
    }

    fn macro_name(&self, node: Node) -> String {
        field(node, "macro").map(|m| self.segments(m).pop().unwrap_or_default()).unwrap_or_default()
    }

    /// The arguments of a macro, read again as the arguments of a call, or as statements when
    /// they are none
    fn macro_code(&self, node: Node) -> std::result::Result<Vec<Expr>, Vec<Stmt>> {
        let name = self.macro_name(node);
        let Some(tree) = children(node).into_iter().find(|n| n.kind() == "token_tree") else { return Err(Vec::new()) };
        if NOT_CODE.contains(&name.as_str()) || tree.end_byte() < tree.start_byte() + 2 {
            return Err(Vec::new());
        }
        // The last bracket is missing in a broken file.
        let inner = &self.source[tree.start_byte() + 1..tree.end_byte()];
        let inner = inner.strip_suffix([')', ']', '}']).unwrap_or(inner);
        if inner.trim().is_empty() {
            return Ok(Vec::new());
        }
        // The text starts on the line where it is, so that every line stays what it was.
        let lines = "\n".repeat(tree.start_position().row);
        let as_call = format!("{lines}fn m_(){{m_({inner}\n);}}");
        let parsed = self.state.parser.borrow_mut().parse(&as_call, None);
        if let Some(t) = parsed {
            let call = find(t.root_node(), "call_expression");
            if let Some(args) = call.and_then(|c| field(c, "arguments"))
                && !args.has_error()
            {
                let again = Reader { source: &as_call, state: self.state };
                return Ok(again.args(args).into_iter().map(|a| a.value).collect());
            }
        }
        let as_block = format!("{lines}fn m_(){{{inner}\n}}");
        let parsed = self.state.parser.borrow_mut().parse(&as_block, None);
        let Some(t) = parsed else { return Err(Vec::new()) };
        let Some(body) = find(t.root_node(), "block") else { return Err(Vec::new()) };
        let again = Reader { source: &as_block, state: self.state };
        Err(again.block(body, Tail::Drop))
    }
}

/// Methods that give the value they are called on, or what it holds, which the reader writes as
/// that value: those of `Option`, `Result`, `RefCell`, `Mutex`, `Rc`, `Clone` and the like
pub fn passes_through(name: &str) -> bool {
    matches!(
        name,
        "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" | "unwrap_unchecked" | "as_ref" | "as_mut"
            | "as_deref" | "as_deref_mut" | "borrow" | "borrow_mut" | "lock" | "read" | "write" | "try_lock" | "try_borrow"
            | "try_borrow_mut" | "clone" | "to_owned" | "deref" | "deref_mut" | "get_or_init" | "get_or_insert_with"
            | "get_or_insert" | "upgrade" | "into_inner" | "ok" | "ok_or" | "ok_or_else" | "map_err" | "or_else" | "or"
            | "cloned" | "copied" | "take" | "by_ref" | "context" | "with_context" | "as_pin_mut" | "as_pin_ref" | "insert"
            | "get_mut" | "inspect" | "inspect_err" | "filter" | "xor" | "replace"
    )
}

/// The methods of `Option` and `Result` that give what a closure gives back, which the reader
/// writes as the value they hold
pub fn maps(name: &str) -> bool {
    matches!(name, "map" | "and_then" | "map_or_else" | "map_or" | "then" | "then_some" | "or_else" | "unwrap_or_else" | "filter_map" | "flat_map")
}

/// The methods of an iterator, which a type with a method `next` has
pub fn is_adapter(name: &str) -> bool {
    matches!(
        name,
        "iter" | "into_iter" | "by_ref" | "collect" | "map" | "filter" | "filter_map" | "flat_map" | "for_each" | "any" | "all"
            | "find" | "position" | "enumerate" | "zip" | "chain" | "rev" | "skip" | "take" | "skip_while" | "take_while"
            | "peekable" | "fuse" | "inspect" | "last" | "nth" | "count" | "fold" | "max" | "min" | "max_by_key" | "min_by_key"
            | "max_by" | "min_by" | "step_by" | "cloned" | "copied" | "partition" | "find_map" | "flatten" | "map_while" | "sum"
            | "product" | "try_fold" | "try_for_each" | "reduce" | "scan" | "cycle" | "unzip"
    )
}

/// What a method of a list, a map or an iterator gives
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, each, one};
    let int = || one(Ty::Outside("builtins.usize".into()));
    Some(match (container, name) {
        // A closure: calling it gives what it gives back.
        (_, CALLED) => one(container.clone()),
        (
            Ty::Each(_),
            "iter" | "iter_mut" | "into_iter" | "drain" | "rev" | "skip" | "take" | "skip_while" | "take_while" | "filter" | "peekable"
            | "cloned" | "copied" | "collect" | "chain" | "step_by" | "fuse" | "inspect" | "by_ref" | "to_vec" | "as_slice"
            | "as_mut_slice" | "into_boxed_slice" | "cycle" | "into_values" | "unwrap" | "expect" | "unwrap_or_default" | "clone"
            | "to_owned" | "as_ref" | "as_mut" | "borrow" | "borrow_mut" | "split_off",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "next" | "next_back" | "last" | "first" | "get" | "get_mut" | "pop" | "pop_front" | "pop_back" | "find" | "max" | "min"
            | "max_by_key" | "min_by_key" | "max_by" | "min_by" | "nth" | "nth_back" | "front" | "back" | "first_mut" | "last_mut"
            | "front_mut" | "back_mut" | "remove" | "swap_remove" | "peek" | "peek_mut" | "reduce" | "get_unchecked",
        ) => v.clone(),
        (Ty::Each(v), "enumerate") => each(one(Ty::Tuple(vec![int(), v.clone()]))),
        (Ty::Each(_), "chunks" | "chunks_exact" | "windows" | "rchunks" | "split" | "chunks_mut" | "split_mut") => each(one(container.clone())),
        (Ty::Each(v), "zip") => each(one(Ty::Tuple(vec![v.clone(), Vec::new()]))),
        (Ty::Dict(_, v), "get" | "get_mut" | "remove" | "or_insert" | "or_insert_with" | "or_default" | "or_insert_with_key" | "index") => v.clone(),
        (Ty::Dict(..), "entry" | "clone" | "unwrap" | "as_ref" | "borrow" | "borrow_mut") => one(container.clone()),
        (Ty::Dict(_, v), "values" | "values_mut" | "into_values") => each(v.clone()),
        (Ty::Dict(k, _), "keys" | "into_keys") => each(k.clone()),
        (Ty::Dict(k, v), "iter" | "iter_mut" | "into_iter" | "drain") => each(one(Ty::Tuple(vec![k.clone(), v.clone()]))),
        (Ty::Dict(k, v), "remove_entry" | "first_key_value" | "last_key_value" | "pop_first" | "pop_last") => one(Ty::Tuple(vec![k.clone(), v.clone()])),
        (Ty::Each(_) | Ty::Dict(..), _) => return None,
        (_, n) if passes_through(n) => one(container.clone()),
        _ => return None,
    })
}

/// What the closure given to a method gets: each value it takes
pub fn passes_items(container: &crate::types::Ty, name: &str) -> Option<Vec<crate::types::Val>> {
    use crate::types::{Ty, one};
    match (container, name) {
        (
            Ty::Each(v),
            "map" | "filter" | "for_each" | "any" | "all" | "find" | "position" | "rposition" | "filter_map" | "flat_map" | "take_while"
            | "skip_while" | "inspect" | "map_while" | "max_by_key" | "min_by_key" | "partition" | "retain" | "retain_mut"
            | "sort_by_key" | "sort_unstable_by_key" | "sort_by_cached_key" | "dedup_by_key" | "find_map" | "try_for_each"
            | "is_sorted_by_key" | "binary_search_by" | "chunk_by" | "group_by" | "split" | "count_by" | "extract_if",
        ) => Some(vec![v.clone()]),
        (Ty::Each(v), "sort_by" | "sort_unstable_by" | "max_by" | "min_by" | "dedup_by" | "is_sorted_by" | "reduce") => Some(vec![v.clone(), v.clone()]),
        (Ty::Each(v), "fold" | "try_fold" | "scan") => Some(vec![Vec::new(), v.clone()]),
        (Ty::Dict(k, v), "retain" | "for_each") => Some(vec![k.clone(), v.clone()]),
        (Ty::Each(_) | Ty::Dict(..), _) => None,
        // `Option` and `Result`, which the reader writes as the value they hold
        (
            _,
            "map" | "and_then" | "filter" | "is_some_and" | "is_ok_and" | "is_none_or" | "map_or" | "map_or_else" | "inspect"
            | "take_if" | "then" | "with",
        ) => Some(vec![one(container.clone())]),
        _ => None,
    }
}

/// Whether a mark on a function makes it a test: `#[test]`, the same of a runtime, as
/// `#[tokio::test]`, and `#[rstest]`
pub fn is_test_mark(mark: &str) -> bool {
    matches!(mark.rsplit("::").next().unwrap_or(mark).trim(), "test" | "rstest")
}

/// The places where the file of a module can be, the first one that is there: `name` is the
/// module, `path` the file that names it with `mod name;`, and `within` the modules written
/// inside that file that are around it. Cargo looks beside a root file or `mod.rs`, and in the
/// folder named after any other file.
pub fn module_places(path: &str, within: &str, name: &str) -> Vec<String> {
    let join = |dir: &str, name: &str| if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
    let (dir, file_name) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file_name.trim_end_matches(".rs");
    let mut places = Vec::new();
    // `mod a { mod b; }` in `x.rs` is in `x/a/b.rs`.
    if !within.is_empty() {
        let own = if matches!(stem, "lib" | "main" | "mod") { dir.to_string() } else { join(dir, stem) };
        let own = join(&own, &within.replace("::", "/"));
        places.push(join(&own, &format!("{name}.rs")));
        places.push(join(&own, &format!("{name}/mod.rs")));
        return places;
    }
    if !matches!(stem, "lib" | "main" | "mod") {
        let own = join(dir, stem);
        places.push(join(&own, &format!("{name}.rs")));
        places.push(join(&own, &format!("{name}/mod.rs")));
    }
    places.push(join(dir, &format!("{name}.rs")));
    places.push(join(dir, &format!("{name}/mod.rs")));
    places
}

/// Whether `#[cfg(...)]` puts code only into the build of the tests: `(test)`, or `(all(test, ...))`.
/// `(any(test, ...))` and `(not(test))` are code of the program too.
pub fn cfg_test(predicate: &str) -> bool {
    let text: String = predicate.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(&text);
    let parts = |list: &str| -> Vec<String> {
        let (mut depth, mut part, mut out) = (0usize, String::new(), Vec::new());
        for c in list.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    out.push(std::mem::take(&mut part));
                    continue;
                }
                _ => {}
            }
            part.push(c);
        }
        out.push(part);
        out
    };
    inner == "test" || inner.strip_prefix("all(").and_then(|t| t.strip_suffix(')')).is_some_and(|list| parts(list).iter().any(|p| p == "test"))
}

/// Whether code under `#[cfg(...)]` is there on Linux, with every feature. Only what is surely
/// off is off: `windows`, another `target_os` or `target_family`, and `not` of what is surely on.
pub fn cfg_on(predicate: &str) -> bool {
    fn parse(s: &str) -> (Option<bool>, &str) {
        let s = s.trim_start();
        let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len());
        let (word, rest) = s.split_at(end);
        let rest = rest.trim_start();
        if let Some(inner) = rest.strip_prefix('(') {
            let mut values = Vec::new();
            let mut rest = inner;
            loop {
                rest = rest.trim_start();
                if let Some(after) = rest.strip_prefix(')') {
                    rest = after;
                    break;
                }
                if rest.is_empty() {
                    break;
                }
                let (v, after) = parse(rest);
                values.push(v);
                // Something it does not understand is passed over, a character at a time.
                let after = match after.len() == rest.len() {
                    true => after.get(after.chars().next().map_or(0, char::len_utf8)..).unwrap_or(""),
                    false => after,
                };
                rest = after.trim_start().strip_prefix(',').unwrap_or(after);
            }
            let value = match word {
                "all" => match values.contains(&Some(false)) {
                    true => Some(false),
                    false => values.iter().all(|v| *v == Some(true)).then_some(true),
                },
                "any" => match values.contains(&Some(true)) {
                    true => Some(true),
                    false => values.iter().all(|v| *v == Some(false)).then_some(false),
                },
                "not" => values.first().copied().flatten().map(|v| !v),
                _ => None,
            };
            return (value, rest);
        }
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (text, rest) = match after.strip_prefix('"').and_then(|a| a.find('"').map(|i| (&a[..i], &a[i + 1..]))) {
                Some(found) => found,
                None => ("", after),
            };
            let value = match word {
                "target_os" => Some(text == "linux"),
                "target_family" => Some(text == "unix"),
                "target_endian" => Some(text == "little"),
                "target_pointer_width" => Some(text == "64"),
                "target_arch" => Some(text == "x86_64"),
                _ => None,
            };
            return (value, rest);
        }
        let value = match word {
            "unix" | "test" => Some(true),
            "windows" | "miri" => Some(false),
            _ => None,
        };
        (value, rest)
    }
    let inner = predicate.trim().trim_start_matches('(').trim_end_matches(')');
    parse(inner).0 != Some(false)
}

/// Gives a type parameter that the fields of a type name, as `free!T`, a bound. An empty name
/// gives every such parameter the bound.
fn bound_free(body: &mut [Stmt], param: &str, bound: &Expr) {
    fn walk(e: &mut Expr, param: &str, bound: &Expr) {
        if let ExprKind::Name(n) = &e.kind
            && let Some(p) = n.strip_prefix(FREE)
            && (param.is_empty() || p == param)
        {
            *e = bounded(bound, e.line);
            return;
        }
        match &mut e.kind {
            ExprKind::Index(base, items) => {
                walk(base, param, bound);
                items.iter_mut().for_each(|i| walk(i, param, bound));
            }
            ExprKind::Tuple(items) | ExprKind::List(items) => items.iter_mut().for_each(|i| walk(i, param, bound)),
            _ => {}
        }
    }
    for s in body {
        match s {
            Stmt::Assign { hint: Some(h), .. } => walk(h, param, bound),
            Stmt::Class(c) => bound_free(&mut c.body, param, bound),
            _ => {}
        }
    }
}

/// The first node of a kind, looking down the first children
fn find<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    if node.kind() == kind {
        return Some(node);
    }
    let mut cursor = node.walk();
    let kids: Vec<Node> = node.named_children(&mut cursor).collect();
    kids.into_iter().find_map(|k| find(k, kind))
}

/// The start of the path of a module that `#[path = "..."]` gives, as `mod!` + the path
pub const PATH: &str = "path!";

/// The path of the type that a block of methods is for, when it is in another module:
/// `for!crate.Hull`
pub const FOR: &str = "for!";

fn is_for(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if n.starts_with(FOR))
}

/// `crate.a.Ship` for the path `crate::a::Ship`
fn dotted_of(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) if n == SELF => Some("self".into()),
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Attr(base, name) => Some(format!("{}.{name}", dotted_of(base)?)),
        _ => None,
    }
}

/// A type parameter that a trait bounds, as `K` in `impl<K: Knot>`, is written `bound![Knot]`: it
/// has the type of the trait, and is no use of it there.
pub const BOUND: &str = "bound!";

fn bounded(bound: &Expr, line: Line) -> Expr {
    let given = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n.starts_with(GIVEN));
    match &bound.kind {
        // What the caller gives stays as it is, for the call to work out.
        ExprKind::Call(f, _) if given(f) => Expr { line, ..bound.clone() },
        _ if given(bound) => Expr { line, ..bound.clone() },
        _ => Expr { line, kind: ExprKind::Index(Box::new(name_expr(BOUND, line)), vec![bound.clone()]) },
    }
}

/// The type a hint names, with no `bound!` around it
pub fn unbound(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Index(base, keys) if matches!(&base.kind, ExprKind::Name(n) if n == BOUND) && keys.len() == 1 => &keys[0],
        _ => e,
    }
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

    #[test]
    fn reads_items_and_methods() {
        let mut all = read_all(
            "use crate::hull::{Hull, deck::*, self as h};\nmod sails;\nmod tests { use super::*; fn t() {} }\n\
             pub struct Ship<T: Sail> { hull: Hull, sail: T }\n\
             impl<T: Sail> Ship<T> { pub fn new(h: Hull) -> Self { Self { hull: h, sail: todo!() } }\n fn go(&self) { self.sail.raise(); } }\n\
             impl Drop for Ship<u8> { fn drop(&mut self) {} }\n\
             impl Other { fn x() {} }\n",
        )
        .expect("read");
        // A module written inside the file is read as a module of its own.
        let (within, tests) = all.pop().expect("module inside");
        assert_eq!(within, "tests");
        function(&tests.body, "t");
        assert!(tests.body.iter().any(|s| matches!(s, Stmt::From { dotted, all: true, .. } if dotted == "super")));
        let m = all.pop().expect("file").1;
        let froms: Vec<String> = m.body.iter().filter_map(|s| if let Stmt::From { dotted, .. } = s { Some(dotted.clone()) } else { None }).collect();
        assert_eq!(froms, ["crate.hull", "crate.hull.deck", "crate"]);
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Import { dotted, known_as: Some(k), .. } if dotted == "self.sails" && k == "sails")));
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Import { dotted, known_as: Some(k), .. } if dotted == "inline!tests" && k == "tests")));
        let ship = class(&m.body, "Ship");
        assert_eq!(ship.bases.len(), 1);
        let new = function(&ship.body, "new");
        assert!(new.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "staticmethod")));
        assert!(matches!(&new.returns, Some(Expr { kind: ExprKind::Name(n), .. }) if n == "Ship"));
        let go = function(&ship.body, "go");
        assert_eq!(go.params[0].name, "self");
        // The field of a type parameter has the type of its bound, and is no use of it.
        let sail = |s: &Stmt| match s {
            Stmt::Assign { targets, hint: Some(h), .. } if matches!(&targets[0].kind, ExprKind::Name(t) if t == "sail") => Some(h.clone()),
            _ => None,
        };
        let hint = ship.body.iter().find_map(sail).expect("field sail");
        assert!(!std::ptr::eq(unbound(&hint), &hint));
        assert!(matches!(&unbound(&hint).kind, ExprKind::Name(n) if n == "Sail"));
        let other = class(&m.body, "Other");
        assert!(other.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "methods")));
    }

    #[test]
    fn knows_what_is_off_on_linux() {
        assert!(is_test_mark("test") && is_test_mark("tokio::test") && is_test_mark("rstest") && !is_test_mark("derive") && !is_test_mark("testing"));
        assert_eq!(module_places("src/knot.rs", "", "tests"), ["src/knot/tests.rs", "src/knot/tests/mod.rs", "src/tests.rs", "src/tests/mod.rs"]);
        assert_eq!(module_places("src/lib.rs", "", "tests"), ["src/tests.rs", "src/tests/mod.rs"]);
        assert_eq!(module_places("src/knot.rs", "a::b", "tests"), ["src/knot/a/b/tests.rs", "src/knot/a/b/tests/mod.rs"]);
        assert_eq!(module_places("mod.rs", "a", "tests"), ["a/tests.rs", "a/tests/mod.rs"]);
        let read = read_all("#[cfg(test)]\nmod tests;\nmod open;\n#[test]\nfn a() {}\nfn b() {}\nmod inner {\n    #[cfg(test)]\n    mod checks;\n    #[tokio::test]\n    async fn c() {}\n}\n").unwrap();
        assert_eq!((read[0].1.test_modules.clone(), read[1].0.as_str(), read[1].1.test_modules.clone()), (vec!["tests".to_string()], "inner", vec!["checks".to_string()]));
        assert_eq!(read[0].1.test_functions, [5, 11]);
        assert!(cfg_test("(test)") && cfg_test("( test )") && cfg_test("(all(test, feature = \"std\"))"));
        assert!(!cfg_test("(not(test))") && !cfg_test("(any(test, feature = \"bench\"))") && !cfg_test("(all(unix, not(test)))") && !cfg_test("(feature = \"test\")"));
        assert!(!cfg_on("(windows)"));
        assert!(cfg_on("(unix)"));
        assert!(cfg_on("(not(windows))"));
        assert!(!cfg_on("(all(unix, not(target_os = \"linux\")))"));
        assert!(cfg_on("(feature = \"std\")"));
        assert!(!cfg_on("(any(windows, target_os = \"macos\"))"));
        assert!(cfg_on("(any(unix, windows))"));
        assert!(cfg_on("(all(\"odd\", ?))"));
    }

    #[test]
    fn reads_macro_arguments_as_code() {
        let m = read("fn f() {\n    assert_eq!(\n        ship.go(1),\n        2\n    );\n}\n").expect("read");
        let f = function(&m.body, "f");
        let Stmt::Expr(Expr { kind: ExprKind::Call(callee, _), line }) = &f.body[0] else { panic!("{:?}", f.body) };
        assert_eq!(*line, 3);
        assert!(matches!(&callee.kind, ExprKind::Attr(_, n) if n == "go"));
    }

    #[test]
    fn takes_patterns_apart() {
        let m = read("fn f(s: Shape) -> u8 {\n    match s {\n        Shape::Circle { r } => r.size(),\n        _ => 0,\n    }\n}\n").expect("read");
        let f = function(&m.body, "f");
        let Stmt::Match { cases, .. } = &f.body[1] else { panic!("{:?}", f.body) };
        assert!(matches!(&cases[0].1[1], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "r")));
        assert!(matches!(&cases[0].1[2], Stmt::Return(Some(_), _)));
    }
}
