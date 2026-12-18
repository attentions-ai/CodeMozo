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
}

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
    },
    Spec {
        name: "groovy",
        files: &[".groovy", ".gradle"],
        language: grammar!(tree_sitter_groovy),
        query: include_str!("shallow/groovy.scm"),
        ends: &[],
        dotted: false,
        members_bare: true,
        inherits: true,
        mark: "  // ",
        any_case: false,
        ordered: false,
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
    let mut arity: Vec<(Line, u8)> = Vec::new();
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
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, tree.root_node(), source.as_bytes());
    while let Some(m) = matches.next() {
        let get = |want: &str| m.captures().iter().find(|c| names[c.index as usize] == want).map(|c| c.node);
        let named = get("name");
        if let Some(node) = get("def.function").or(get("def.class")) {
            let Some(name) = named else { continue };
            heads.insert(name.start_byte());
            // A function that is told apart by how many arguments it takes is named so, as `f/2`.
            let mut written = clean(&text(name));
            if let Some(params) = get("params") {
                arity.push((line(name), count(params)));
                written = format!("{written}/{}", count(params));
            }
            defs.push(Def {
                class: get("def.class").is_some(),
                name: written,
                owner: get("owner").map(|o| clean(&text(o))),
                start: node.start_byte(),
                end: node.end_byte(),
                line: line(name),
                last: node.end_position().row as Line + 1,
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
            let args = get("args").map(count);
            uses.push((Use { name: clean(&text(name)), line: line(name), how, args }, name.start_byte()));
        } else if let Some(spec) = get("import") {
            uses.push((Use { name: clean(&text(spec)), line: line(spec), how: How::Import, args: None }, spec.start_byte()));
        } else if let Some(local) = get("local") {
            uses.push((Use { name: clean(&text(local)), line: line(local), how: How::Local, args: None }, local.start_byte()));
        }
    }
    // A name that one pattern reads as a plain call and another as a call on something, as
    // `coil` in Erlang's `rope:coil()`, is the call on something.
    let on: std::collections::HashSet<usize> = uses.iter().filter(|(u, _)| matches!(u.how, How::OnSelf | How::Member(_))).map(|(_, at)| *at).collect();
    let mut uses: Vec<Use> = uses
        .into_iter()
        .filter(|(u, at)| !heads.contains(at) && !(u.how == How::Call && on.contains(at)))
        .map(|(u, _)| u)
        .collect();
    // A node that two patterns match is one definition.
    defs.sort_by_key(|d| (d.start, std::cmp::Reverse(d.end)));
    defs.dedup_by(|b, a| a.start == b.start && a.end == b.end && a.name == b.name);
    defs.retain(|d| !d.name.is_empty());
    let body = nest(&defs);
    uses.retain(|u| !u.name.is_empty());
    Ok(Module { body, lines: source.lines().count() as Line, has_errors: tree.root_node().has_error(), uses, arity, ..Module::default() })
}

/// Quotes and spaces around a name or an import
fn clean(text: &str) -> String {
    text.trim().trim_matches(|c| matches!(c, '"' | '\'' | '`' | '<' | '>')).trim().to_string()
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

/// Why a call is unknown: it leaves the file, and the shallow tier does not follow it.
pub const LEAVES: &str = "the call leaves the file, and this language is read only for what stays inside one file";

/// Links the calls and imports of every file of the shallow tier. A call is linked only to a
/// definition of the same file that the code there sees: one around it, or at the top of the
/// file. A local name or a parameter of that name hides it.
pub fn link(n: &Names) -> (Vec<Link>, Vec<Unresolved>) {
    let world = n.world;
    let shallow: Vec<FileId> = (0..world.files.len()).filter(|f| matches!(world.files[*f].lang, Lang::Shallow(_))).collect();
    let (mut links, mut unclear) = (Vec::new(), Vec::new());
    if shallow.is_empty() {
        return (links, unclear);
    }
    let mut in_file: HashMap<FileId, Vec<SymId>> = HashMap::new();
    for (id, s) in n.symbols.iter().enumerate() {
        if matches!(world.files[s.file].lang, Lang::Shallow(_)) && n.modules[s.file] != id {
            in_file.entry(s.file).or_default().push(id);
        }
    }
    // What the code defines anywhere: a call of another name is to a library.
    let defined: HashSet<String> =
        n.symbols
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
    for file in shallow {
        let Lang::Shallow(i) = world.files[file].lang else { continue };
        let spec = &SPECS[i as usize];
        let module = n.modules[file];
        let syms = in_file.get(&file).map_or(&[][..], Vec::as_slice);
        let key = |name: &str| if spec.any_case { name.to_lowercase() } else { name.to_string() };
        // The name as the file wrote it, as `Harbor.Winch` for an Elixir module
        let own_name = |id: SymId| match n.symbols[id].defs.first() {
            Some(crate::names::Def::Function(f)) => f.name.as_str(),
            Some(crate::names::Def::Class(c)) => c.name.as_str(),
            _ => n.symbols[id].name(),
        };
        // Every definition of each name in each scope, in the order of the file
        let mut members: HashMap<(SymId, String), Vec<SymId>> = HashMap::new();
        for &id in syms {
            members.entry((n.symbols[id].parent.unwrap_or(module), key(own_name(id)))).or_default().push(id);
        }
        for list in members.values_mut() {
            list.sort_by_key(|&id| n.symbols[id].line);
        }
        let arity: HashMap<Line, u8> = world.files[file].module.arity.iter().copied().collect();
        // Which of the definitions of a name in a scope a use at a line means: one that takes as
        // many arguments as it gives, and in an ordered language the last one above it. `line` is
        // None for a use from outside the scope, which sees the last one.
        let pick = |scope: SymId, name: &str, line: Option<Line>, args: Option<u8>| -> Option<SymId> {
            let fits = |id: &SymId| args.is_none() || arity.get(&n.symbols[*id].line).is_none_or(|&a| Some(a) == args);
            let list = match args {
                Some(k) if !arity.is_empty() => members.get(&(scope, key(&format!("{name}/{k}")))),
                _ => members.get(&(scope, key(name))),
            }?;
            match (spec.ordered, line) {
                (true, Some(line)) => list.iter().rev().filter(|id| n.symbols[**id].line <= line).find(|id| fits(id)).copied(),
                (true, None) => list.iter().rev().find(|id| fits(id)).copied(),
                (false, _) => list.iter().find(|id| fits(id)).copied(),
            }
        };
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
        for u in uses {
            let from = around(u.line);
            let proof = vec![Step { file, line: u.line, what: "used here" }];
            let mut call = |to: SymId, likely: bool| links.push(Link { from, to, kind: LinkKind::Call, line: u.line, likely, proof: proof.clone() });
            let found: Seen = match &u.how {
                How::Local => continue,
                How::Import => {
                    match import(n, file, &u.name, spec, &by_name) {
                        Ok(Some(to)) => links.push(Link { from, to: n.modules[to], kind: LinkKind::Import, line: u.line, likely: true, proof }),
                        Ok(None) => {}
                        Err(why) => unclear.push(Unresolved { from, line: u.line, name: u.name.clone(), why, maybe: Vec::new() }),
                    }
                    continue;
                }
                How::Call => find(from, &u.name, u.line, u.args),
                How::OnSelf => std::iter::successors(Some(from), |s| n.symbols[*s].parent)
                    .find(|s| n.symbols[*s].kind == Kind::Class)
                    .and_then(|class| pick(class, &u.name, None, u.args))
                    .map_or(Seen::Not, |to| Seen::Defined(to, false)),
                // `M.f()`, where `M` is a class or module of this file
                How::Member(Some(owner)) => match find(from, owner, u.line, None) {
                    Seen::Defined(o, likely) if n.symbols[o].kind == Kind::Class => {
                        pick(o, &u.name, None, u.args).map_or(Seen::Not, |to| Seen::Defined(to, likely))
                    }
                    _ => Seen::Not,
                },
                How::Member(None) => Seen::Not,
            };
            if let Seen::Defined(to, likely) = found {
                call(to, likely);
            } else if found == Seen::Not && (defined.contains(&u.name) || spec.any_case && defined.contains(&u.name.to_lowercase())) {
                unclear.push(Unresolved { from, line: u.line, name: u.name.clone(), why: LEAVES.to_string(), maybe: Vec::new() });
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
                    How::Local => "local".to_string(),
                };
                format!("{how} {}@{}", u.name, u.line)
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
