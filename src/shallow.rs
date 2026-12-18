//! The shallow tier: languages that CodeZen reads only for what each file defines, what it
//! imports, and the calls that stay inside the file. A call that leaves the file is reported as
//! unknown, never guessed by name.
//!
//! Each language is a tree-sitter grammar and one query, which marks:
//!
//! - `@def.function` and `@def.class`: a definition, with its name as `@name`. A definition of a
//!   member of something else, as `function M.foo()` in Lua, names that thing as `@owner`.
//! - `@call`: a call, with the name it calls as `@name`, and what it is called on as `@receiver`.
//! - `@import`: the text that an import names.
//! - `@local`: a parameter or a local name, which hides a definition of the same name.

use crate::facts::{Class, Function, How, Line, Module, Stmt, Use};
use crate::map::{Link, LinkKind, Unresolved};
use crate::names::{Kind, Names, Step, SymId};
use crate::world::{FileId, Lang};
use anyhow::{Result, anyhow};
use std::collections::{HashMap, HashSet};
use tree_sitter::{Language, Node, Parser, Query, QueryCursor, StreamingIterator};

pub struct Spec {
    pub name: &'static str,
    /// File name endings, as `.swift`, or whole names, as `Makefile`
    pub files: &'static [&'static str],
    pub language: fn() -> Language,
    pub query: &'static str,
    /// What a file that an import names may end with, as `.lua` for `require("a.b")`
    pub ends: &'static [&'static str],
    /// The import names a module with dots, as `a.b` for `a/b.hs`, and not a path
    pub dotted: bool,
    /// Code in a class or module names its other members without `self`, as in Swift and Scala
    pub members_bare: bool,
    /// A class may get members from a parent class, which another file may define: a plain name
    /// in a class may mean one of those before a function of the file
    pub inherits: bool,
    /// A name means the same in any case, as in PowerShell
    pub any_case: bool,
    /// How a comment starts, with the spaces around it, for the marks of the test world
    pub mark: &'static str,
    /// A definition is seen only below it, and a later one of the same name hides it, as in OCaml
    pub ordered: bool,
    /// A module is a file, named by the file's name: `Rope` or `rope` is `rope.ml`
    pub module_files: bool,
    /// All files of a program see what each defines at its top, without an import, as in Swift
    pub module_wide: bool,
    /// A file holds a module or table, as Elixir's `defmodule` or the table a Lua file returns:
    /// what the file gives is a member of it
    pub module_in_file: bool,
    /// The kinds of block that a definition made inside is seen only in, as a script block that
    /// PowerShell's `It "x" { }` is given; `a>b` is a `b` right inside an `a`
    pub scopes: &'static [&'static str],
    /// The calls whose block shares its definitions with the code around it, as Pester's
    /// `BeforeAll { }`
    pub shared: &'static [&'static str],
    /// Functions are told apart by how many arguments they take, as Erlang's `f/1` and `f/2`: a
    /// definition is named so, and a call finds the one that takes as many as it gives
    pub arity: bool,
    /// A method is named by all the parts of its selector, as Objective-C's `spin:with:`
    pub selectors: bool,
    /// The code runs on the JVM and sees the classes of Java and Kotlin, as `SpockRuntime.f()` or
    /// `org.spockframework.runtime.SpockRuntime.f()`
    pub jvm: bool,
}

unsafe extern "C" {
    fn tree_sitter_groovy() -> *const ();
}

/// The grammar in `grammars/groovy`, which `build.rs` builds
const GROOVY: tree_sitter_language::LanguageFn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_groovy) };

macro_rules! grammar {
    ($krate:ident) => {
        || Language::new($krate::LANGUAGE)
    };
    ($krate:ident, $lang:ident) => {
        || Language::new($krate::$lang)
    };
}

pub static SPECS: &[Spec] = &[
    Spec {
        name: "swift",
        files: &[".swift"],
        language: grammar!(tree_sitter_swift),
        query: include_str!("shallow/swift.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        mark: "  // ",
        inherits: true,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: true,
        module_in_file: false,
        scopes: &["lambda_literal"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "scala",
        files: &[".scala", ".sc"],
        language: grammar!(tree_sitter_scala),
        query: include_str!("shallow/scala.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        mark: "  // ",
        inherits: true,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &["block", "indented_block", "lambda_expression"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: true,
    },
    Spec {
        name: "lua",
        files: &[".lua"],
        language: grammar!(tree_sitter_lua),
        query: include_str!("shallow/lua.scm"),
        ends: &[".lua", "/init.lua"],
        dotted: true,
        members_bare: false,
        mark: "  -- ",
        inherits: false,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: true,
        scopes: &["function_definition"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "elixir",
        files: &[".ex", ".exs"],
        language: grammar!(tree_sitter_elixir),
        query: include_str!("shallow/elixir.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        mark: "  # ",
        inherits: false,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: true,
        scopes: &[],
        shared: &[],
        arity: true,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "haskell",
        files: &[".hs"],
        language: grammar!(tree_sitter_haskell),
        query: include_str!("shallow/haskell.scm"),
        ends: &[".hs"],
        dotted: true,
        members_bare: false,
        mark: "  -- ",
        inherits: false,
        any_case: false,
        ordered: false,
        module_files: true,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "ocaml",
        files: &[".ml"],
        language: grammar!(tree_sitter_ocaml, LANGUAGE_OCAML),
        query: include_str!("shallow/ocaml.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        mark: "  (* ",
        inherits: false,
        any_case: false,
        ordered: true,
        module_files: true,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "bash",
        files: &[".sh", ".bash"],
        language: grammar!(tree_sitter_bash),
        query: include_str!("shallow/bash.scm"),
        ends: &[],
        dotted: false,
        members_bare: false,
        mark: "  # ",
        inherits: false,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "r",
        files: &[".r", ".R"],
        language: grammar!(tree_sitter_r),
        query: include_str!("shallow/r.scm"),
        ends: &[],
        dotted: false,
        members_bare: false,
        mark: "  # ",
        inherits: false,
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &["argument"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "powershell",
        files: &[".ps1", ".psm1"],
        language: grammar!(tree_sitter_powershell),
        query: include_str!("shallow/powershell.scm"),
        ends: &[],
        dotted: false,
        members_bare: false,
        mark: "  # ",
        inherits: false,
        any_case: true,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &["script_block"],
        shared: &["BeforeAll", "BeforeEach", "BeforeDiscovery", "New-Module", "begin", "process", "end"],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "dart",
        files: &[".dart"],
        language: grammar!(tree_sitter_dart),
        query: include_str!("shallow/dart.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: true,
        mark: "  // ",
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "zig",
        files: &[".zig"],
        language: grammar!(tree_sitter_zig),
        query: include_str!("shallow/zig.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: false,
        mark: "  // ",
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "erlang",
        files: &[".erl", ".hrl"],
        language: grammar!(tree_sitter_erlang),
        query: include_str!("shallow/erlang.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: false,
        mark: "  % ",
        any_case: false,
        ordered: false,
        module_files: true,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: true,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "elm",
        files: &[".elm"],
        language: grammar!(tree_sitter_elm),
        query: include_str!("shallow/elm.scm"),
        ends: &[".elm"],
        dotted: true,
        members_bare: false,
        inherits: false,
        mark: "  -- ",
        any_case: false,
        ordered: false,
        module_files: true,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "groovy",
        files: &[".groovy", ".gradle"],
        language: || Language::new(GROOVY),
        query: include_str!("shallow/groovy.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: true,
        mark: "  // ",
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &["argument_list>closure", "declaration>closure", "assignment>closure"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: true,
    },
    Spec {
        name: "julia",
        files: &[".jl"],
        language: grammar!(tree_sitter_julia),
        query: include_str!("shallow/julia.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: false,
        mark: "  # ",
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: true,
        scopes: &["macro_argument_list>compound_statement", "let_statement", "do_clause"],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
    Spec {
        name: "objc",
        files: &[".m", ".mm"],
        language: grammar!(tree_sitter_objc),
        query: include_str!("shallow/objc.scm"),
        ends: &[],
        dotted: false,
        members_bare: false,
        inherits: true,
        mark: "  // ",
        any_case: false,
        ordered: false,
        module_files: false,
        module_wide: false,
        module_in_file: false,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: true,
        jvm: false,
    },
    Spec {
        name: "fsharp",
        files: &[".fs", ".fsx"],
        language: grammar!(tree_sitter_fsharp, LANGUAGE_FSHARP),
        query: include_str!("shallow/fsharp.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: true,
        mark: "  // ",
        any_case: false,
        ordered: true,
        module_files: false,
        module_wide: false,
        module_in_file: true,
        scopes: &[],
        shared: &[],
        arity: false,
        selectors: false,
        jvm: false,
    },
];

/// The language of the shallow tier that a file is in
pub fn spec_of(path: &str) -> Option<u8> {
    let name = path.rsplit('/').next().unwrap_or(path);
    SPECS.iter().position(|s| s.files.iter().any(|f| if f.starts_with('.') { name.ends_with(f) } else { name == *f })).map(|i| i as u8)
}

/// What code calls its own object by
const SELF: &[&str] = &["self", "this", "Self", "$this", "__MODULE__"];

/// A definition that the query found
struct Def {
    class: bool,
    name: String,
    owner: Option<String>,
    start: usize,
    end: usize,
    line: Line,
    last: Line,
    /// The block that it is made in and seen only in: its bytes and lines
    within: Option<(usize, usize, Line, Line)>,
}

pub fn read(source: &str, spec: &Spec) -> Result<Module> {
    let language = (spec.language)();
    let mut parser = Parser::new();
    parser.set_language(&language)?;
    let tree = parser.parse(source, None).ok_or_else(|| anyhow!("{} could not be read", spec.name))?;
    let query = Query::new(&language, spec.query).map_err(|e| anyhow!("the {} query: {e}", spec.name))?;
    let names = query.capture_names();
    let text = |n: Node| source[n.byte_range()].to_string();
    let line = |n: Node| n.start_position().row as Line + 1;
    let mut defs: Vec<Def> = Vec::new();
    // The name of the call that a block is given to
    let given_to = |block: Node| {
        let call = std::iter::successors(block.parent(), |p| p.parent()).find(|p| p.kind().ends_with("command") || p.kind().ends_with("call"))?;
        call.named_child(0).map(text)
    };
    // An Objective-C method by its whole selector: `- (void)spin:(int)a with:(int)b` and
    // `[w spin:1 with:2]` are `spin:with:`, `[w stop]` is `stop`.
    let selector = |node: Node| -> Option<String> {
        let mut c = node.walk();
        let (parts, takes): (Vec<String>, bool) = match node.kind() {
            "method_definition" => {
                let kids: Vec<Node> = node.named_children(&mut c).collect();
                (kids.iter().filter(|k| k.kind() == "identifier").map(|k| text(*k)).collect(), kids.iter().any(|k| k.kind() == "method_parameter"))
            }
            "message_expression" => {
                let parts: Vec<String> = node.children_by_field_name("method", &mut c).map(text).collect();
                let takes = node.named_child_count() > parts.len() + 1;
                (parts, takes)
            }
            _ => return None,
        };
        Some(if takes { parts.iter().map(|p| format!("{p}:")).collect() } else { parts.concat() })
    };
    let mut arity: Vec<(Line, u8)> = Vec::new();
    let mut extensions: Vec<Line> = Vec::new();
    // How many things a list holds, as the parameters of `f(A, B)`
    let count = |n: Node| {
        let mut c = n.walk();
        n.named_children(&mut c).filter(|k| !k.kind().contains("comment")).count().min(u8::MAX as usize) as u8
    };
    // Each use, with where its name is
    let mut uses: Vec<(Use, usize)> = Vec::new();
    // Where the name of each definition is: what names it is no call, as `def f(x)` in Elixir,
    // and no local name, as `const S = struct` in Zig
    let mut heads = std::collections::HashSet::new();
    // Code that does not run, whose names are no uses, as an Elixir `@spec`
    let mut skips: Vec<std::ops::Range<usize>> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), source.as_bytes());
    while let Some(m) = matches.next() {
        let get = |want: &str| m.captures().iter().find(|c| names[c.index as usize] == want).map(|c| c.node);
        let named = get("name");
        if let Some(skip) = get("skip") {
            skips.push(skip.byte_range());
        } else if let Some(node) = get("def.function").or(get("def.class")) {
            let Some(name) = named else { continue };
            heads.insert(name.start_byte());
            // A function that is told apart by how many arguments it takes is named so, as `f/2`.
            let mut written = clean(&text(name));
            if spec.selectors && let Some(whole) = selector(node) {
                written = whole;
            }
            if get("extends").is_some() {
                extensions.push(line(name));
            }
            if let Some(params) = get("params") {
                // Elixir's `y \\ 2` may be left out.
                let mut c = params.walk();
                let optional = params
                    .named_children(&mut c)
                    .filter(|p| p.kind() == "binary_operator" && p.child_by_field_name("operator").is_some_and(|o| text(o) == "\\\\"))
                    .count() as u8;
                arity.push((line(name), optional));
                written = format!("{written}/{}", count(params));
            } else if spec.arity && get("def.function").is_some() {
                arity.push((line(name), 0));
                written = format!("{written}/0");
            }
            defs.push(Def {
                class: get("def.class").is_some(),
                name: written,
                owner: get("owner").map(|o| clean(&text(o))),
                start: node.start_byte(),
                end: node.end_byte(),
                line: line(name),
                last: node.end_position().row as Line + 1,
                within: std::iter::successors(node.parent(), |p| p.parent())
                    .find(|p| {
                        spec.scopes.iter().any(|s| match s.split_once('>') {
                            Some((outer, kind)) => p.kind() == kind && p.parent().is_some_and(|q| q.kind() == outer),
                            None => p.kind() == *s,
                        }) && !given_to(*p).is_some_and(|c| spec.shared.iter().any(|s| s.eq_ignore_ascii_case(&c)))
                    })
                    .map(|b| (b.start_byte(), b.end_byte(), line(b), b.end_position().row as Line + 1)),
            });
        } else if get("call").is_some() {
            let Some(name) = named else { continue };
            let how = match get("receiver").map(text) {
                None => How::Call,
                Some(r) if SELF.contains(&r.as_str()) => How::OnSelf,
                // A plain name, as `M` or `Harbor.Util`
                Some(r) if r.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) => {
                    How::Member(Some(r.trim_end_matches('.').to_string()))
                }
                Some(_) => How::Member(None),
            };
            let mut args = get("args").map(count);
            if spec.arity {
                let node = get("call").unwrap_or(name);
                // Elixir's `x |> f(y)` gives `f` two arguments, and a `do` block is one more.
                let piped = node.parent().is_some_and(|p| {
                    p.child_by_field_name("operator").is_some_and(|o| text(o) == "|>") && p.child_by_field_name("right") == Some(node)
                });
                let mut c = node.walk();
                let block = node.kind() == "call" && node.named_children(&mut c).any(|k| k.kind() == "do_block");
                if piped || block {
                    args = Some(args.unwrap_or(0) + piped as u8 + block as u8);
                }
            }
            let written = get("call").filter(|_| spec.selectors).and_then(selector).unwrap_or_else(|| clean(&text(name)));
            uses.push((Use { name: written, line: line(name), how, args }, name.start_byte()));
        } else if get("import").is_some() || get("open").is_some() || get("of").is_some() {
            // An import, and the name the file gives it, or whether its names come in bare
            if let Some(spec) = get("import") {
                let how = if get("bare").is_some() { How::Include } else { How::Import };
                uses.push((Use { name: clean(&text(spec)), line: line(spec), how, args: None }, spec.start_byte()));
            }
            if let Some(of) = get("of").or(get("import")) {
                let of = clean(&text(of));
                let alias = match (get("alias"), get("last")) {
                    (Some(alias), _) => Some((clean(&text(alias)), alias.start_byte())),
                    // Elixir's `alias A.B` names it `B`.
                    (None, Some(last)) => Some((of.rsplit('.').next().unwrap_or_default().to_string(), last.end_byte())),
                    _ => None,
                };
                if let Some((name, at)) = alias {
                    uses.push((Use { name, line: line(get("of").or(get("import")).unwrap_or(m.captures()[0].node)), how: How::Alias(of.clone()), args: None }, at));
                }
                // A name that the import brings in bare, unless it is `qualified` or `hiding` it
                if let Some(name) = get("exposed").filter(|_| get("not").is_none()) {
                    uses.push((Use { name: clean(&text(name)), line: line(name), how: How::Expose(of), args: None }, name.start_byte()));
                }
            }
            if let Some(open) = get("open").filter(|_| get("not").is_none()) {
                uses.push((Use { name: clean(&text(open)), line: line(open), how: How::Open, args: None }, open.start_byte()));
            }
        } else if let Some(local) = get("local") {
            uses.push((Use { name: clean(&text(local)), line: line(local), how: How::Local, args: None }, local.start_byte()));
        }
    }
    // A name that one pattern reads as a plain call and another as a call on something, as
    // `coil` in Erlang's `rope:coil()`, is the call on something.
    let on: std::collections::HashSet<usize> = uses.iter().filter(|(u, _)| matches!(u.how, How::OnSelf | How::Member(_))).map(|(_, at)| *at).collect();
    // A name that a definition is given is no use, but OCaml's `module R = Rope` is both.
    let mut uses: Vec<(Use, usize)> = uses
        .into_iter()
        .filter(|(u, at)| matches!(u.how, How::Alias(_) | How::Expose(_) | How::Open) || !heads.contains(at) && !(u.how == How::Call && on.contains(at)))
        .collect();
    uses.retain(|(_, at)| !skips.iter().any(|s| s.contains(at)));
    // Two patterns that match one import are one.
    uses.sort_by_key(|(_, at)| *at);
    uses.dedup_by(|(b, x), (a, y)| x == y && a == b);
    let mut uses: Vec<Use> = uses.into_iter().map(|(u, _)| u).collect();
    // A node that two patterns match is one definition.
    defs.sort_by_key(|d| (d.start, std::cmp::Reverse(d.end)));
    defs.dedup_by(|b, a| a.start == b.start && a.end == b.end && a.name == b.name);
    defs.retain(|d| !d.name.is_empty());
    // A block that holds the definition seen in it, when no other definition stands between: a
    // method of a class is seen through the class.
    let scoped = defs
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            let (from, to, first, last) = d.within?;
            let between = defs.iter().enumerate().any(|(j, o)| j != i && o.start <= d.start && d.end <= o.end && from <= o.start && o.end <= to);
            (!between).then_some((d.line, first, last))
        })
        .collect();
    let body = nest(&defs);
    uses.retain(|u| !u.name.is_empty());
    Ok(Module { body, lines: source.lines().count() as Line, has_errors: tree.root_node().has_error(), uses, arity, extensions, scoped, ..Module::default() })
}

/// Quotes and spaces around a name or an import. A quote only at the end is part of the name, as
/// Haskell's `foldl'`.
fn clean(text: &str) -> String {
    let text = text.trim();
    let pairs = [('"', '"'), ('\'', '\''), ('`', '`'), ('<', '>')];
    match pairs.iter().find(|(open, close)| text.len() > 1 && text.starts_with(*open) && text.ends_with(*close)) {
        Some(_) => text[1..text.len() - 1].trim().to_string(),
        None => text.to_string(),
    }
}

/// The definitions as statements, each inside the one around it. A member of something that the
/// file names, as `M` in `function M.foo()`, goes into a class of that name.
fn nest(defs: &[Def]) -> Vec<Stmt> {
    // For each definition, the ones directly inside it
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); defs.len()];
    let mut top = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (i, d) in defs.iter().enumerate() {
        while open.last().is_some_and(|&o| defs[o].end <= d.start) {
            open.pop();
        }
        match open.last() {
            Some(&o) => inside[o].push(i),
            None => top.push(i),
        }
        open.push(i);
    }
    statements(&top, defs, &inside)
}

fn statements(ids: &[usize], defs: &[Def], inside: &[Vec<usize>]) -> Vec<Stmt> {
    let mut out = Vec::new();
    // The classes that members of a named thing go into, by that name
    let mut owners: HashMap<&str, usize> = HashMap::new();
    for &i in ids {
        let d = &defs[i];
        let body = statements(&inside[i], defs, inside);
        let stmt = match d.class {
            true => Stmt::Class(Class {
                name: d.name.clone(),
                line: d.line,
                end: d.last,
                bases: Vec::new(),
                decorators: Vec::new(),
                body,
                doc: None,
            }),
            false => Stmt::Function(Function {
                name: d.name.clone(),
                line: d.line,
                end: d.last,
                params: Vec::new(),
                returns: None,
                decorators: Vec::new(),
                body,
                doc: None,
            }),
        };
        match &d.owner {
            Some(owner) => {
                let at = *owners.entry(owner).or_insert_with(|| {
                    // It holds no code of its own: code between its members is the file's.
                    out.push(Stmt::Class(Class {
                        name: owner.clone(),
                        line: d.line,
                        end: d.line,
                        bases: Vec::new(),
                        decorators: Vec::new(),
                        body: Vec::new(),
                        doc: None,
                    }));
                    out.len() - 1
                });
                if let Stmt::Class(c) = &mut out[at] {
                    c.body.push(stmt);
                }
            }
            None => out.push(stmt),
        }
    }
    out
}

/// Why a call is unknown: it leaves the file, to nothing that the file names or opens.
pub const LEAVES: &str = "the call leaves the file, and nothing that the file names or opens has it";
/// Why a call is unknown: more than one of the modules that the file names or opens has it.
pub const FIT: &str = "of the modules that the file names or opens have it";

/// Whether an unresolved use of the shallow tier is worth keeping
pub fn kept(why: &str) -> bool {
    why == LEAVES || why.ends_with(FIT)
}

/// Links the calls and imports of every file of the shallow tier. A call is linked to what the
/// code there sees: a definition around it or at the top of its file, unless a local name or a
/// parameter of that name hides it; a member of a module that the file names, as `M.f()` where
/// `M` is an import or the one module of that name; or a definition of the one module that the
/// file opens or includes and that has it. Links to other files are likely.
pub fn link(n: &Names) -> (Vec<Link>, Vec<Unresolved>) {
    let world = n.world;
    let spec_of = |f: FileId| match world.files[f].lang {
        Lang::Shallow(i) => Some((i, &SPECS[i as usize])),
        _ => None,
    };
    let shallow: Vec<FileId> = (0..world.files.len()).filter(|f| spec_of(*f).is_some()).collect();
    let (mut links, mut unclear) = (Vec::new(), Vec::new());
    if shallow.is_empty() {
        return (links, unclear);
    }
    let mut in_file: HashMap<FileId, Vec<SymId>> = HashMap::new();
    for (id, s) in n.symbols.iter().enumerate() {
        if spec_of(s.file).is_some() && n.modules[s.file] != id {
            in_file.entry(s.file).or_default().push(id);
        }
    }
    let syms_of = |f: FileId| in_file.get(&f).map_or(&[][..], Vec::as_slice);
    // What the code defines anywhere: a call of another name is to a library.
    let defined: HashSet<String> = n
        .symbols
        .iter()
        .filter(|s| matches!(s.kind, Kind::Function | Kind::Method | Kind::Class))
        .map(|s| s.name().split('/').next().unwrap_or_default())
        .flat_map(|name| [name.to_string(), name.to_lowercase()])
        .collect();
    // The files by name, for imports
    let mut by_name: HashMap<&str, Vec<FileId>> = HashMap::new();
    for (id, f) in world.files.iter().enumerate() {
        by_name.entry(f.path.rsplit('/').next().unwrap_or(&f.path)).or_default().push(id);
    }
    let key_in = |f: FileId, name: &str| match spec_of(f) {
        Some((_, spec)) if spec.any_case => name.to_lowercase(),
        _ => name.to_string(),
    };
    // The name as the file wrote it, as `Harbor.Winch` for an Elixir module
    let own_name = |id: SymId| match n.symbols[id].defs.first() {
        Some(crate::names::Def::Function(f)) => f.name.as_str(),
        Some(crate::names::Def::Class(c)) => c.name.as_str(),
        _ => n.symbols[id].name(),
    };
    // Every definition of each name in each scope, in the order of the file; the classes and
    // modules of each language by name; and what each file defines at its top, by name
    // The block that a definition is seen only in, as a helper in a test
    let within = |id: SymId| -> Option<(Line, Line)> {
        let s = &n.symbols[id];
        world.files[s.file].module.scoped.iter().find(|(at, ..)| *at == s.line).map(|&(_, first, last)| (first, last))
    };
    let mut members: HashMap<(SymId, String), Vec<SymId>> = HashMap::new();
    let mut classes: HashMap<(u8, String), Vec<SymId>> = HashMap::new();
    let mut tops: HashMap<(u8, String), Vec<SymId>> = HashMap::new();
    for &file in &shallow {
        let Some((lang, _)) = spec_of(file) else { continue };
        let extensions = &world.files[file].module.extensions;
        for &id in syms_of(file) {
            let s = &n.symbols[id];
            let name = key_in(file, own_name(id));
            // An extension gives members to a type by its name, but is not the type that a plain
            // name means.
            if s.kind == Kind::Class && extensions.contains(&s.line) {
                classes.entry((lang, name)).or_default().push(id);
                continue;
            }
            members.entry((s.parent.unwrap_or(n.modules[file]), name.clone())).or_default().push(id);
            if within(id).is_some() {
                continue;
            }
            if s.kind == Kind::Class {
                classes.entry((lang, name.clone())).or_default().push(id);
            }
            if s.parent.is_none_or(|p| p == n.modules[file]) && matches!(s.kind, Kind::Function | Kind::Class) {
                tops.entry((lang, name)).or_default().push(id);
            }
        }
    }
    for list in members.values_mut() {
        list.sort_by_key(|&id| n.symbols[id].line);
    }
    // The classes of the JVM languages by name, and the members of those of Java and Kotlin, for
    // the shallow languages that run on the JVM
    let jvm = |f: FileId| matches!(world.files[f].lang, Lang::Java | Lang::Kotlin) || spec_of(f).is_some_and(|(_, s)| s.jvm);
    let mut jvm_classes: HashMap<&str, Vec<SymId>> = HashMap::new();
    let mut jvm_members: HashMap<(SymId, &str), Vec<SymId>> = HashMap::new();
    if shallow.iter().any(|&f| spec_of(f).is_some_and(|(_, s)| s.jvm)) {
        for (id, s) in n.symbols.iter().enumerate() {
            if !jvm(s.file) {
                continue;
            }
            if s.kind == Kind::Class {
                jvm_classes.entry(s.name()).or_default().push(id);
            }
            if let Some(parent) = s.parent.filter(|_| spec_of(s.file).is_none()) {
                jvm_members.entry((parent, s.name())).or_default().push(id);
            }
        }
        for list in jvm_members.values_mut() {
            list.sort_by_key(|&id| n.symbols[id].line);
        }
    }
    // Which of the definitions of a name in a scope a use at a line means: in a language that
    // tells functions apart by their arguments, the one named with as many as the use gives, as
    // `f/2`; of those seen where the use is, the ones in the innermost block; in an ordered
    // language, the last one above the use. `line` is None for a use from outside the scope,
    // which sees the last one, and none made in a block.
    let pick = |scope: SymId, name: &str, line: Option<Line>, args: Option<u8>| -> Option<SymId> {
        let file = n.symbols[scope].file;
        let (_, spec) = spec_of(file)?;
        let arity = &world.files[file].module.arity;
        let list = match args {
            // `f/2`, or a function that takes more, of which a call may leave out some, as
            // Elixir's `y \\ 2`
            Some(k) if !arity.is_empty() => {
                let optional = |id: SymId| arity.iter().find(|(at, _)| *at == n.symbols[id].line).map_or(0, |(_, o)| *o);
                let exact = members.get(&(scope, key_in(file, &format!("{name}/{k}")))).cloned();
                exact.or_else(|| {
                    (k.saturating_add(1)..=k.saturating_add(8)).find_map(|m| {
                        let found: Vec<SymId> = members.get(&(scope, key_in(file, &format!("{name}/{m}"))))?.iter().copied().filter(|&id| optional(id) >= m - k).collect();
                        (!found.is_empty()).then_some(found)
                    })
                })?
            }
            _ => members.get(&(scope, key_in(file, name)))?.clone(),
        };
        let seen = |id: &&SymId| match (within(**id), line) {
            (None, _) => true,
            (Some((first, last)), Some(line)) => first <= line && line <= last,
            (Some(_), None) => false,
        };
        let inner = list.iter().filter(seen).filter_map(|&id| within(id)).map(|(first, last)| last - first).min();
        let list: Vec<SymId> = list.iter().filter(seen).copied().filter(|&id| inner.is_none() || within(id).map(|(f, l)| l - f) == inner).collect();
        match (spec.ordered, line) {
            (true, Some(line)) => list.iter().rev().find(|id| n.symbols[**id].line <= line).copied(),
            (true, None) => list.last().copied(),
            (false, _) => list.first().copied(),
        }
    };
    // A member of a module: of a file, a member of the one class or table at its top that has
    // it, as Lua's `M.f` in a file that returns `M`
    let member_of = |scope: SymId, name: &str, args: Option<u8>| -> Option<SymId> {
        if let Some(to) = pick(scope, name, None, args) {
            return Some(to);
        }
        if let Some(list) = jvm_members.get(&(scope, name)) {
            return list.first().copied();
        }
        let file = n.symbols[scope].file;
        if n.modules[file] != scope || !spec_of(file).is_some_and(|(_, s)| s.module_in_file) {
            return None;
        }
        let found: Vec<SymId> = syms_of(file)
            .iter()
            .filter(|&&c| n.symbols[c].parent.is_none_or(|p| p == scope) && n.symbols[c].kind == Kind::Class)
            .filter_map(|&c| pick(c, name, None, args))
            .collect();
        (found.len() == 1).then(|| found[0])
    };
    // The modules that a name or an import of a file may mean: its own first, then those of its
    // repository, then any. A class may have several parts, as a Swift extension.
    let modules = |file: FileId, text: &str| -> Vec<SymId> {
        let Some((lang, spec)) = spec_of(file) else { return Vec::new() };
        // Julia's `using .M` is the module `M`; `./x` is a path.
        let text = if text.starts_with("./") || text.starts_with("../") { text } else { text.trim_start_matches('.') };
        let closest = |found: Vec<SymId>| -> Vec<SymId> {
            let here: Vec<SymId> = found.iter().copied().filter(|&s| n.symbols[s].file == file).collect();
            let repo: Vec<SymId> = found.iter().copied().filter(|&s| world.files[n.symbols[s].file].repo == world.files[file].repo).collect();
            if !here.is_empty() { here } else if !repo.is_empty() { repo } else { found }
        };
        if let Some(list) = classes.get(&(lang, key_in(file, text))) {
            return closest(list.clone());
        }
        // A class of the JVM by its name, by the class it is in, as `Outer.Inner`, or by its
        // package, as `org.x.SpockRuntime`, which its path has
        if spec.jvm {
            let last = text.rsplit('.').next().unwrap_or(text);
            let path = format!("/{}.", text.replace('.', "/"));
            let found: Vec<SymId> = jvm_classes
                .get(last)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&c| !text.contains('.') || n.symbols[c].qual == text || format!("/{}", world.files[n.symbols[c].file].path).contains(&path))
                .collect();
            if !found.is_empty() {
                return closest(found);
            }
        }
        // A file, by its path, or in a language where a module is a file, by its name
        if let Ok(Some(f)) = import(n, file, text, spec, &by_name) {
            return vec![n.modules[f]];
        }
        if spec.module_files && !text.contains(['.', '/']) {
            let found: Vec<SymId> = shallow
                .iter()
                .filter(|&&f| spec_of(f).is_some_and(|(l, _)| l == lang))
                .filter(|&&f| {
                    let stem = world.files[f].path.rsplit('/').next().unwrap_or_default();
                    stem.split('.').next().is_some_and(|s| s.eq_ignore_ascii_case(text))
                })
                .map(|&f| n.modules[f])
                .collect();
            return closest(found);
        }
        Vec::new()
    };
    // What each file names and opens: its names for imports and modules, and the modules whose
    // names it uses bare
    let mut aliases: HashMap<FileId, HashMap<String, Vec<SymId>>> = HashMap::new();
    let mut exposed: HashMap<FileId, HashMap<String, Vec<SymId>>> = HashMap::new();
    let mut opens: HashMap<FileId, Vec<SymId>> = HashMap::new();
    let mut included_by: HashMap<FileId, Vec<FileId>> = HashMap::new();
    for &file in &shallow {
        for u in &world.files[file].module.uses {
            match &u.how {
                How::Alias(of) => {
                    aliases.entry(file).or_default().insert(key_in(file, &u.name), modules(file, of));
                }
                How::Expose(of) => {
                    exposed.entry(file).or_default().entry(key_in(file, &u.name)).or_default().extend(modules(file, of));
                }
                How::Open | How::Include => {
                    let found = modules(file, &u.name);
                    if u.how == How::Include {
                        for &m in &found {
                            included_by.entry(n.symbols[m].file).or_default().push(file);
                        }
                    }
                    opens.entry(file).or_default().extend(found);
                }
                _ => {}
            }
        }
    }
    // A file that another includes, as Julia's `include("x.jl")`, sees what that one sees: the
    // file itself and what it opens and includes.
    for (child, parents) in &included_by {
        let mut seen: Vec<SymId> = Vec::new();
        for p in parents {
            seen.push(n.modules[*p]);
            seen.extend(opens.get(p).into_iter().flatten().copied());
        }
        seen.retain(|&m| m != n.modules[*child]);
        opens.entry(*child).or_default().extend(seen);
    }
    for list in opens.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    for &file in &shallow {
        let Some((lang, spec)) = spec_of(file) else { continue };
        let module = n.modules[file];
        let syms = syms_of(file);
        let key = |name: &str| key_in(file, name);
        // The innermost definition around a line
        let around = |line: Line| {
            syms.iter()
                .copied()
                .filter(|&id| n.symbols[id].line <= line && line <= n.symbols[id].end)
                .min_by_key(|&id| (n.symbols[id].end - n.symbols[id].line, std::cmp::Reverse(n.symbols[id].line)))
                .unwrap_or(module)
        };
        let uses = &world.files[file].module.uses;
        let locals: HashSet<(SymId, String)> = uses.iter().filter(|u| u.how == How::Local).map(|u| (around(u.line), key(&u.name))).collect();
        let named = aliases.get(&file);
        let opened = opens.get(&file).map_or(&[][..], Vec::as_slice);
        // What a plain name means where the code is: the definition, and whether something that
        // another file gives may come first, as a member of a parent class
        let find = |from: SymId, name: &str, line: Line, args: Option<u8>| -> Seen {
            let mut scope = from;
            let mut crossed = false;
            loop {
                let class = n.symbols[scope].kind == Kind::Class && scope != module;
                if (!class || spec.members_bare)
                    && let Some(to) = pick(scope, name, Some(line), args)
                {
                    return Seen::Defined(to, crossed);
                }
                if locals.contains(&(scope, key(name))) {
                    return Seen::Local;
                }
                crossed |= class && spec.inherits;
                if scope == module {
                    return Seen::Not;
                }
                scope = n.symbols[scope].parent.unwrap_or(module);
            }
        };
        // The one definition of a name among some modules
        let one_of = |scopes: &[SymId], name: &str, args: Option<u8>| -> Seen {
            let mut found: Vec<SymId> = scopes.iter().filter_map(|&m| member_of(m, name, args)).collect();
            found.sort_unstable();
            found.dedup();
            match found[..] {
                [] => Seen::Not,
                [one] => Seen::Defined(one, true),
                _ => Seen::Several(found.len()),
            }
        };
        for u in uses {
            let from = around(u.line);
            let proof = vec![Step { file, line: u.line, what: "used here" }];
            let mut call = |to: SymId, likely: bool| links.push(Link { from, to, kind: LinkKind::Call, line: u.line, likely, proof: proof.clone() });
            let found: Seen = match &u.how {
                How::Local | How::Alias(_) | How::Expose(_) | How::Open => continue,
                How::Import | How::Include => {
                    match import(n, file, &u.name, spec, &by_name) {
                        Ok(Some(to)) => links.push(Link { from, to: n.modules[to], kind: LinkKind::Import, line: u.line, likely: true, proof }),
                        Ok(None) => {}
                        Err(why) => unclear.push(Unresolved { from, line: u.line, name: u.name.clone(), why, maybe: Vec::new() }),
                    }
                    continue;
                }
                How::Call => match find(from, &u.name, u.line, u.args) {
                    // A name that an import brings in by name
                    Seen::Not if let Some(from) = exposed.get(&file).and_then(|e| e.get(&key(&u.name))) => one_of(from, &u.name, u.args),
                    // A name of a module that the file opens or includes, or in a language where all
                    // files of a program see each other, the one definition at the top of a file
                    Seen::Not => match one_of(opened, &u.name, u.args) {
                        Seen::Not if spec.module_wide => {
                            let same = |s: &SymId| world.files[n.symbols[*s].file].repo == world.files[file].repo;
                            let found: Vec<SymId> = tops.get(&(lang, key(&u.name))).into_iter().flatten().copied().filter(same).collect();
                            match found[..] {
                                [] => Seen::Not,
                                [one] => Seen::Defined(one, true),
                                _ => Seen::Several(found.len()),
                            }
                        }
                        seen => seen,
                    },
                    seen => seen,
                },
                How::OnSelf => std::iter::successors(Some(from), |s| n.symbols[*s].parent)
                    .find(|s| n.symbols[*s].kind == Kind::Class)
                    .and_then(|class| pick(class, &u.name, None, u.args))
                    .map_or(Seen::Not, |to| Seen::Defined(to, false)),
                // `M.f()`: `M` is a name that the file gives an import or a module, a class or
                // module of this file, or the one module of that name
                How::Member(Some(owner)) => match named.and_then(|a| a.get(&key(owner))) {
                    Some(scopes) => one_of(scopes, &u.name, u.args),
                    None => match find(from, owner, u.line, None) {
                        Seen::Defined(o, likely) if n.symbols[o].kind == Kind::Class => match pick(o, &u.name, None, u.args) {
                            Some(to) => Seen::Defined(to, likely),
                            None => one_of(&modules(file, owner), &u.name, u.args),
                        },
                        // A call on a value of a local name: what it is, the shallow tier does not know.
                        Seen::Local => Seen::Not,
                        _ => one_of(&modules(file, owner), &u.name, u.args),
                    },
                },
                How::Member(None) => Seen::Not,
            };
            let known = || defined.contains(u.name.as_str()) || spec.any_case && defined.contains(&u.name.to_lowercase());
            match found {
                Seen::Defined(to, likely) => call(to, likely),
                Seen::Not if known() => unclear.push(Unresolved { from, line: u.line, name: u.name.clone(), why: LEAVES.to_string(), maybe: Vec::new() }),
                Seen::Several(k) => unclear.push(Unresolved { from, line: u.line, name: u.name.clone(), why: format!("{k} {FIT}"), maybe: Vec::new() }),
                _ => {}
            }
        }
    }
    (links, unclear)
}

/// What a plain name means where the code is
#[derive(PartialEq)]
enum Seen {
    /// A definition of the file, and whether something that another file gives may come first,
    /// as a member of a parent class
    Defined(SymId, bool),
    /// A parameter or a local name
    Local,
    Not,
    /// More than one module that the file names or opens has it
    Several(usize),
}

/// The file that an import names: the one file whose path ends with it, in the repository of
/// the code first. Where it is looked for depends on how the program is run, so it is likely.
fn import(n: &Names, file: FileId, text: &str, spec: &Spec, by_name: &HashMap<&str, Vec<FileId>>) -> Result<Option<FileId>, String> {
    let world = n.world;
    let from = &world.files[file];
    // Dart: `package:name/x.dart` is `lib/x.dart` of that package.
    let text = match text.strip_prefix("package:") {
        Some(rest) => rest.split_once('/').map_or(rest.to_string(), |(_, path)| format!("lib/{path}")),
        None => text.to_string(),
    };
    let mut path = text.trim_start_matches("./").to_string();
    if spec.dotted && !path.contains('/') {
        path = path.replace('.', "/");
    }
    // `../x` is beside the folder of the file.
    if path.starts_with("../") {
        let mut dir: Vec<&str> = from.dir().split('/').filter(|p| !p.is_empty()).collect();
        let mut rest = path.as_str();
        while let Some(r) = rest.strip_prefix("../") {
            dir.pop();
            rest = r;
        }
        path = dir.into_iter().chain([rest]).collect::<Vec<_>>().join("/");
    }
    let wanted: Vec<String> = match spec.ends.is_empty() {
        true => vec![path.clone()],
        false => spec.ends.iter().map(|e| format!("{path}{e}")).chain([path.clone()]).collect(),
    };
    let mut found: Vec<FileId> = Vec::new();
    for want in &wanted {
        let name = want.rsplit('/').next().unwrap_or(want);
        for &f in by_name.get(name).into_iter().flatten() {
            let p = &world.files[f].path;
            if f != file && (p == want || p.ends_with(&format!("/{want}"))) && !found.contains(&f) {
                found.push(f);
            }
        }
    }
    let mine: Vec<FileId> = found.iter().copied().filter(|f| world.files[*f].repo == from.repo).collect();
    let pick = if mine.is_empty() { found } else { mine };
    match pick[..] {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        _ => Err(format!("import: {} files fit", pick.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every query fits its grammar.
    #[test]
    fn every_query_fits_its_grammar() {
        for spec in SPECS {
            Query::new(&(spec.language)(), spec.query).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
        }
    }

    fn outline(stmts: &[Stmt], into: &mut Vec<String>, prefix: &str) {
        for s in stmts {
            match s {
                Stmt::Function(f) => {
                    into.push(format!("{prefix}{}@{}", f.name, f.line));
                    outline(&f.body, into, &format!("{prefix}{}.", f.name));
                }
                Stmt::Class(c) => {
                    into.push(format!("{prefix}{}:{}", c.name, c.line));
                    outline(&c.body, into, &format!("{prefix}{}.", c.name));
                }
                _ => {}
            }
        }
    }

    /// The definitions, as `name@line` for a function and `name:line` for a class, and the
    /// uses, as `how name@line`
    pub fn sketch(lang: &str, source: &str) -> (Vec<String>, Vec<String>) {
        let spec = SPECS.iter().find(|s| s.name == lang).unwrap();
        let module = read(source, spec).unwrap();
        let mut defs = Vec::new();
        outline(&module.body, &mut defs, "");
        defs.extend(module.scoped.iter().map(|(at, first, last)| format!("seen only in {first}-{last}: the one at {at}")));
        let uses = module
            .uses
            .iter()
            .map(|u| {
                let how = match &u.how {
                    How::Call => "call".to_string(),
                    How::OnSelf => "self".to_string(),
                    How::Member(Some(r)) => format!("on {r}"),
                    How::Member(None) => "on ?".to_string(),
                    How::Import => "import".to_string(),
                    How::Include => "include".to_string(),
                    How::Open => "open".to_string(),
                    How::Alias(of) => format!("alias {of} as"),
                    How::Expose(of) => format!("from {of}"),
                    How::Local => "local".to_string(),
                };
                let args = u.args.map(|k| format!("/{k}")).unwrap_or_default();
                format!("{how} {}{args}@{}", u.name, u.line)
            })
            .collect();
        (defs, uses)
    }

    /// Prints the syntax tree of a file: `SHALLOW_LANG=lua SHALLOW_FILE=x.lua`
    #[test]
    #[ignore]
    fn print_tree() {
        let lang = std::env::var("SHALLOW_LANG").unwrap();
        let path = std::env::var("SHALLOW_FILE").unwrap();
        let spec = SPECS.iter().find(|s| s.name == lang).unwrap();
        let source = std::fs::read_to_string(path).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&(spec.language)()).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, source: &str) {
            let field = "";
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            println!("{}{}{}{} @{}", "  ".repeat(depth), field, n.kind(), leaf, n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if let Some(f) = n.field_name_for_child(i as u32) {
                    print!("{}{f}: ", "  ".repeat(depth + 1));
                    show_inline(c, depth + 1, source);
                } else if c.is_named() {
                    show(c, depth + 1, source);
                }
            }
        }
        fn show_inline(n: Node, depth: usize, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            println!("{}{} @{}", n.kind(), leaf, n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if let Some(f) = n.field_name_for_child(i as u32) {
                    print!("{}{f}: ", "  ".repeat(depth + 1));
                    show_inline(c, depth + 1, source);
                } else if c.is_named() {
                    show(c, depth + 1, source);
                }
            }
        }
        show(tree.root_node(), 0, &source);
        println!("errors: {}", tree.root_node().has_error());
    }

    /// Prints what the query finds in a file: `SHALLOW_LANG=lua SHALLOW_FILE=x.lua`
    #[test]
    #[ignore]
    fn print_sketch() {
        let lang = std::env::var("SHALLOW_LANG").unwrap();
        let source = std::fs::read_to_string(std::env::var("SHALLOW_FILE").unwrap()).unwrap();
        let (defs, uses) = sketch(&lang, &source);
        println!("DEFS {defs:#?}\nUSES {uses:#?}");
    }
}
