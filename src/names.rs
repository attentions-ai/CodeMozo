//! Says what a name means: which file an import points to, and where a name is really defined.

use crate::facts::*;
use crate::lang::Modules;
use crate::world::{FileId, Lang, RepoId, World, clean, join, script_at};
use std::cell::RefCell;
use std::collections::BTreeSet;
use crate::fast::{HashMap, HashSet};
use std::rc::Rc;

pub type SymId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Module,
    Class,
    Function,
    Method,
    Variable,
    /// A database table or view
    Table,
    /// A column of a table, as SQL or a migration defines it. A field of a model class is a
    /// variable.
    Column,
    /// A setting that a config file gives, as `LOG_LEVEL` in a `.env` file
    Setting,
    /// A program that a config file runs, as a service of Docker Compose
    Service,
    /// A web call that a contract describes, as OpenAPI's `GET /ships/{id}`
    Operation,
    /// A line of a config file that starts a program, as a Dockerfile's `CMD`
    Command,
    /// A package that a manifest names, or one that a file asks for, with its version
    Package,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Module => "module",
            Kind::Class => "class",
            Kind::Function => "function",
            Kind::Method => "method",
            Kind::Variable => "variable",
            Kind::Table => "table",
            Kind::Column => "column",
            Kind::Setting => "setting",
            Kind::Service => "service",
            Kind::Operation => "operation",
            Kind::Command => "command",
            Kind::Package => "package",
        }
    }
}

/// Something in the code that can be used.
pub struct Symbol<'a> {
    pub file: FileId,
    /// Name inside the file, such as `Ship.sail`. Empty for a whole module.
    pub qual: String,
    pub kind: Kind,
    pub line: Line,
    pub end: Line,
    pub parent: Option<SymId>,
    /// More than one when the code defines it again, as with `@overload` or in an `else`.
    pub defs: Vec<Def<'a>>,
}

impl Symbol<'_> {
    pub fn name(&self) -> &str {
        self.qual.rsplit('.').next().unwrap_or("")
    }
}

#[derive(Clone, Copy)]
pub enum Def<'a> {
    Module,
    Function(&'a Function),
    Class(&'a Class),
    Value { hint: Option<&'a Expr>, value: Option<&'a Expr> },
    /// A database table, as a `.sql` file or a migration defines it
    Table,
}

/// One place that a proof goes through.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Step {
    pub file: FileId,
    pub line: Line,
    pub what: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Symbol(SymId),
    File(FileId),
    /// A folder without `__init__.py`
    Dir(RepoId, String),
    /// Something outside the code that was read, such as `fastapi.Depends`
    Outside(String),
    /// A C# namespace that some file of the code declares
    Space(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub target: Target,
    pub likely: bool,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    Found(Vec<Found>),
    /// It should be in the code that was read, but it is not.
    Missing(&'static str),
}

#[derive(Debug, Clone, Copy)]
enum Binding<'a> {
    Symbol(SymId),
    From { up: usize, dotted: &'a str, name: &'a str, line: Line },
    Import { dotted: &'a str, line: Line },
    /// A name whose value is not followed, as in `with open(x) as name`
    Loose,
}

/// What a name means in a part of the file
struct Bound<'a> {
    binding: Binding<'a>,
    /// Code at the top of the file sees it below this line.
    after: Line,
    /// The last line before another meaning takes its place. `LAST` when none does.
    until: Line,
    /// Counts up in the order of the code
    order: usize,
}

const LAST: Line = Line::MAX;

#[derive(Default)]
struct Scope<'a> {
    names: HashMap<&'a str, Vec<Bound<'a>>>,
    stars: Vec<(usize, &'a str, Line)>,
}

struct Tree {
    files: HashMap<String, FileId>,
    dirs: HashSet<String>,
    /// First part of a dotted name, to the folders it can start from
    starts: HashMap<String, BTreeSet<String>>,
}

pub struct Names<'a> {
    pub world: &'a World,
    pub symbols: Vec<Symbol<'a>>,
    pub modules: Vec<SymId>,
    /// Finds the symbol of a definition by its address.
    by_def: HashMap<usize, SymId>,
    /// For modules and classes
    scopes: HashMap<SymId, Scope<'a>>,
    /// Counts the meanings that names got so far
    bound: usize,
    trees: Vec<Tree>,
    /// The TypeScript and JavaScript files of each repository
    scripts: Vec<BTreeSet<&'a str>>,
    stdlib: HashSet<&'static str>,
    node_modules: HashSet<&'static str>,
    places: RefCell<HashMap<(RepoId, String, String), Rc<Where>>>,
    /// C#: the files that declare each name of each namespace
    spaces: HashMap<String, HashMap<String, Vec<FileId>>>,
    /// C#: every namespace, and every namespace that holds one
    space_names: HashSet<String>,
    /// C#: extension methods by name
    pub extensions: HashMap<String, Vec<SymId>>,
    /// The fields of each class: what its body sets, and what its methods set on the object. They
    /// are kept apart from the methods, which are found first.
    pub fields: HashMap<SymId, HashMap<&'a str, SymId>>,
    /// C#: the other parts of a partial class
    parts: HashMap<SymId, Vec<SymId>>,
    /// C#: the project that holds each file, as its place in `build_projects`
    projects: HashMap<FileId, usize>,
    /// C#: the projects that each project refers to, also through others
    reaches: HashMap<(RepoId, usize), HashSet<usize>>,
    /// Rust: the file of each `mod x;`, by the file that declares it and the name
    rust_children: HashMap<(FileId, String), FileId>,
    /// Rust: the file that declares each module with `mod x;`
    rust_parent: HashMap<FileId, FileId>,
    /// Rust: the root file of each library crate, by the name that code uses for it
    crates: HashMap<String, Vec<FileId>>,
    /// Ruby: the part of each class that stands for it, in the first file by path that opens it
    ruby_homes: HashMap<SymId, SymId>,
    /// Ruby: the classes, modules and constants at the top, by name
    ruby_top: HashMap<String, Vec<SymId>>,
    /// Ruby: the part of each class that code of a repository sees, or code of any, by its name
    ruby_seen: HashMap<(String, Option<RepoId>), SymId>,
    /// C: the files of each name, as `zlib.h`, for `#include`
    c_files: HashMap<String, Vec<FileId>>,
    /// C: the functions that each name defines, with their code
    c_defined: HashMap<String, Vec<SymId>>,
    /// C: the function that defines what each declaration declares
    c_homes: HashMap<SymId, SymId>,
    /// C: the repositories whose headers each file includes, itself or through other headers
    c_reach: RefCell<HashMap<FileId, Rc<HashSet<RepoId>>>>,
    /// C: the files that each file includes, itself and through other headers
    c_seen: RefCell<HashMap<FileId, Rc<HashSet<FileId>>>>,
    /// C: the file that each `#include` of a folder means, found once
    c_found: RefCell<HashMap<(RepoId, String, String), Where>>,
    /// Lua: the files of each module name, as `ship` for `ship.lua` and `ship/init.lua`
    lua_files: HashMap<String, Vec<FileId>>,
    /// Lua: the file that each `require` of a folder means, found once
    lua_found: RefCell<HashMap<(RepoId, String, String), Where>>,
    /// Rust: how deep the search for a path goes, which a module that passes on its own names
    /// with `use` could make endless
    rust_depth: std::cell::Cell<usize>,
    /// Rust: the paths being worked out, so that a path that goes round stops at once
    rust_busy: RefCell<HashSet<(FileId, String)>>,
}

/// C++: the namespace that a name of a file is declared in
fn cpp_space<'w>(world: &'w World, s: &Symbol) -> Option<&'w str> {
    let file = &world.files[s.file];
    if file.lang != Lang::Cpp {
        return None;
    }
    file.module.spaces.iter().find(|(n, ..)| n == s.name()).map(|(_, space, _)| space.as_str())
}

/// C: how a function is marked: `declaration`, `macro`, or none for one with code, which a file
/// may also declare
fn c_mark<'s>(s: &Symbol<'s>) -> Option<&'static str> {
    let marks: Vec<Option<&'static str>> = s
        .defs
        .iter()
        .filter_map(|d| match d {
            Def::Function(f) => Some(
                [crate::lang::c::DECLARATION, crate::lang::c::MACRO]
                    .into_iter()
                    .find(|m| f.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if n == m))),
            ),
            _ => None,
        })
        .collect();
    match marks.contains(&None) {
        true => None,
        false => marks.into_iter().flatten().next(),
    }
}

/// C: a function that only its own file sees
fn c_is_static(s: &Symbol) -> bool {
    s.defs.iter().any(|d| matches!(d, Def::Function(f) if f.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if n == crate::lang::c::STATIC))))
}

/// Whether a file of the language gives the code that imports it one value, its name `default`:
/// JavaScript's `module.exports`, and what a Lua file returns
pub fn gives_one_value(lang: Lang) -> bool {
    matches!(lang.spec().modules, Modules::Script | Modules::Lua)
}

pub fn address<T>(item: &T) -> usize {
    std::ptr::from_ref(item) as usize
}

impl<'a> Names<'a> {
    pub fn new(world: &'a World) -> Self {
        let mut names = Names {
            world,
            symbols: Vec::new(),
            modules: Vec::new(),
            by_def: HashMap::default(),
            scopes: HashMap::default(),
            bound: 0,
            trees: Vec::new(),
            stdlib: include_str!("lang/python/stdlib.txt").lines().collect(),
            node_modules: include_str!("lang/typescript/node_modules.txt").lines().collect(),
            scripts: vec![BTreeSet::new(); world.repos.len()],
            places: RefCell::default(),
            spaces: HashMap::default(),
            space_names: HashSet::default(),
            extensions: HashMap::default(),
            fields: HashMap::default(),
            parts: HashMap::default(),
            projects: HashMap::default(),
            reaches: HashMap::default(),
            rust_children: HashMap::default(),
            rust_parent: HashMap::default(),
            crates: HashMap::default(),
            ruby_homes: HashMap::default(),
            ruby_top: HashMap::default(),
            ruby_seen: HashMap::default(),
            c_files: HashMap::default(),
            c_defined: HashMap::default(),
            c_homes: HashMap::default(),
            c_reach: RefCell::default(),
            c_seen: RefCell::default(),
            c_found: RefCell::default(),
            lua_files: HashMap::default(),
            lua_found: RefCell::default(),
            rust_depth: std::cell::Cell::new(0),
            rust_busy: RefCell::new(HashSet::default()),
        };
        for file in world.files.iter().filter(|f| f.lang == Lang::TypeScript) {
            names.scripts[file.repo].insert(&file.path);
        }
        for repo in 0..world.repos.len() {
            let mut tree = Tree { files: HashMap::default(), dirs: HashSet::default(), starts: HashMap::default() };
            for (id, file) in world.files.iter().enumerate().filter(|(_, f)| f.repo == repo && f.within.is_empty()) {
                tree.files.insert(file.path.clone(), id);
                if file.lang != Lang::Python {
                    continue;
                }
                let mut parts: Vec<&str> = file.path.split('/').collect();
                let last = parts.pop().unwrap_or("").trim_end_matches(".py");
                for i in 0..parts.len() {
                    tree.dirs.insert(parts[..=i].join("/"));
                }
                if last != "__init__" {
                    parts.push(last);
                }
                for i in 0..parts.len() {
                    tree.starts.entry(parts[i].to_string()).or_default().insert(parts[..i].join("/"));
                }
            }
            names.trees.push(tree);
        }
        for (id, file) in world.files.iter().enumerate() {
            let symbol = names.symbols.len();
            names.symbols.push(Symbol {
                file: id,
                // Rust: what a module written inside a file holds is named after it, as `rigging.Line`.
                qual: file.within.replace("::", "."),
                kind: Kind::Module,
                line: 1,
                end: file.module.lines.max(1),
                parent: None,
                defs: vec![Def::Module],
            });
            names.modules.push(symbol);
            names.scopes.insert(symbol, Scope::default());
            names.define(&file.module.body, id, symbol);
            names.tables(id, symbol);
        }
        names.c_file_names();
        names.lua_file_names();
        names.namespaces();
        names.rust_modules();
        names.ruby_classes();
        names.c_functions();
        names
    }

    /// Ruby: a class or a module that many files open is one, of which each file holds a part. A
    /// repository sees the parts in its own files and in the gems of others. Of those, the part in
    /// the first file by path stands for the class, unless that file only passes through it, as
    /// `class A::B` does with `A`.
    fn ruby_classes(&mut self) {
        let world = self.world;
        let gem = |s: SymId| crate::lang::ruby::is_gem(&world.files[self.symbols[s].file].path);
        let repo = |s: SymId| world.files[self.symbols[s].file].repo;
        let is_path = |s: SymId| {
            self.symbols[s].defs.iter().all(|d| matches!(d, Def::Class(c) if crate::lang::ruby::has_decorator(c, crate::lang::ruby::PATH)))
        };
        let place = |s: SymId| {
            let file = &world.files[self.symbols[s].file];
            (is_path(s), format!("{}/{}", world.repos[file.repo].name, file.path), self.symbols[s].line)
        };
        let mut groups: HashMap<&str, Vec<SymId>> = HashMap::default();
        for (id, s) in self.symbols.iter().enumerate() {
            if s.kind == Kind::Class && world.files[s.file].lang == Lang::Ruby {
                groups.entry(s.qual.as_str()).or_default().push(id);
            }
        }
        let mut parts = Vec::new();
        let mut homes = Vec::new();
        let mut seen = Vec::new();
        for (qual, mut all) in groups {
            all.sort_by_key(|s| place(*s));
            let repos: BTreeSet<RepoId> = all.iter().map(|s| repo(*s)).collect();
            for r in repos {
                let view: Vec<SymId> = all.iter().copied().filter(|s| repo(*s) == r || gem(*s)).collect();
                let own: Vec<SymId> = all.iter().copied().filter(|s| repo(*s) == r).collect();
                seen.push(((qual.to_string(), Some(r)), own[0]));
                for &part in &own {
                    if view.len() > 1 {
                        parts.push((part, view.iter().copied().filter(|p| *p != part).collect::<Vec<_>>()));
                    }
                    if part != view[0] {
                        homes.push((part, view[0]));
                    }
                }
            }
            if let Some(first) = all.iter().copied().find(|s| gem(*s)) {
                seen.push(((qual.to_string(), None), first));
            }
        }
        self.parts.extend(parts);
        self.ruby_homes.extend(homes);
        self.ruby_seen.extend(seen);
        let mut top: HashMap<String, Vec<SymId>> = HashMap::default();
        for (id, s) in self.symbols.iter().enumerate() {
            let top_level = s.parent.is_none_or(|p| self.symbols[p].kind == Kind::Module);
            let constant = s.kind == Kind::Variable && s.qual.starts_with(|c: char| c.is_ascii_uppercase());
            // A method written outside any class is one of every object.
            if top_level && (constant || matches!(s.kind, Kind::Class | Kind::Function)) && world.files[s.file].lang == Lang::Ruby {
                top.entry(s.qual.clone()).or_default().push(id);
            }
        }
        self.ruby_top = top;
    }

    /// Ruby: the part of a class that code in this file sees, or none when the class is only in
    /// other repositories' own code. A constant is seen in the same repository and in gems.
    pub fn ruby_seen(&self, s: SymId, file: FileId) -> Option<SymId> {
        let symbol = &self.symbols[s];
        let repo = self.world.files[file].repo;
        if symbol.kind != Kind::Class || self.world.files[symbol.file].lang != Lang::Ruby {
            let there = &self.world.files[symbol.file];
            return (there.repo == repo || crate::lang::ruby::is_gem(&there.path)).then_some(s);
        }
        let key = |r| (symbol.qual.clone(), r);
        self.ruby_seen.get(&key(Some(repo))).or_else(|| self.ruby_seen.get(&key(None))).copied()
    }

    /// Ruby: the part that stands for a class in the map
    pub fn ruby_home(&self, s: SymId) -> SymId {
        self.ruby_homes.get(&s).copied().unwrap_or(s)
    }

    /// Ruby: each part of a class that another part stands for, with that one
    pub fn ruby_homes(&self) -> impl Iterator<Item = (SymId, SymId)> + '_ {
        self.ruby_homes.iter().map(|(a, b)| (*a, *b))
    }

    /// Ruby: the classes, modules and constants of this name at the top
    pub fn ruby_top(&self, name: &str) -> &[SymId] {
        self.ruby_top.get(name).map_or(&[], Vec::as_slice)
    }

    /// C: the files by name, before any `#include` is followed
    fn c_file_names(&mut self) {
        let c_like = |f: &crate::world::File| f.lang.spec().includes;
        for (id, file) in self.world.files.iter().enumerate().filter(|(_, f)| c_like(f)) {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_string();
            self.c_files.entry(name).or_default().push(id);
        }
    }

    /// Lua: the files by the name of the module they are: `ship` for `ship.lua` and for
    /// `ship/init.lua`, which is also `init`
    fn lua_file_names(&mut self) {
        let lua = |f: &crate::world::File| f.lang.spec().modules == Modules::Lua && f.within.is_empty();
        for (id, file) in self.world.files.iter().enumerate().filter(|(_, f)| lua(f)) {
            let mut parts = file.path.trim_end_matches(".lua").rsplit('/');
            let last = parts.next().unwrap_or_default().to_string();
            if last == "init"
                && let Some(folder) = parts.next()
            {
                self.lua_files.entry(folder.to_string()).or_default().push(id);
            }
            self.lua_files.entry(last).or_default().push(id);
        }
    }

    /// C: the functions with code by name, and the function that defines what
    /// each declaration declares: the only one of the repository, or the only one in the folder of
    /// the declaration or in the file of the same name, as `deflate.c` for `deflate.h`.
    fn c_functions(&mut self) {
        let c_like = |f: &crate::world::File| f.lang.spec().includes;
        let mut declared = Vec::new();
        let mut homes = Vec::new();
        for (id, s) in self.symbols.iter().enumerate() {
            // C++ and Objective-C: a member function declared in its class stands for the one
            // written outside it, in a part of the class.
            let spec = self.world.files[s.file].lang.spec();
            if s.kind == Kind::Method && spec.includes && spec.classes_in_parts && c_mark(s) == Some(crate::lang::c::DECLARATION) {
                let parts = s.parent.map(|c| self.parts_of(c)).unwrap_or_default();
                let defined: Vec<SymId> = parts.iter().filter_map(|p| self.member(*p, s.name())).filter(|m| c_mark(&self.symbols[*m]).is_none()).collect();
                if let [one] = defined[..] {
                    homes.push((id, one));
                }
            }
            if s.kind != Kind::Function || !c_like(&self.world.files[s.file]) || !self.symbols[s.parent.unwrap_or(id)].kind.eq(&Kind::Module) {
                continue;
            }
            match c_mark(s) {
                Some(crate::lang::c::DECLARATION) => declared.push(id),
                Some(crate::lang::c::MACRO) => {}
                _ => self.c_defined.entry(s.qual.clone()).or_default().push(id),
            }
        }
        let stem = |path: &str| path.rsplit('/').next().unwrap_or(path).rsplit_once('.').map_or(String::new(), |(s, _)| s.to_string());
        for d in declared {
            let decl = &self.symbols[d];
            let there = &self.world.files[decl.file];
            let space = cpp_space(self.world, decl);
            let defined = |repo: &dyn Fn(RepoId) -> bool| -> Vec<SymId> {
                self.c_defined
                    .get(&decl.qual)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|s| repo(self.world.files[self.symbols[*s].file].repo))
                    // C++: `void sail();` in namespace `a` is no function of namespace `b`.
                    .filter(|s| cpp_space(self.world, &self.symbols[*s]) == space)
                    .filter(|s| !c_is_static(&self.symbols[*s]) || self.symbols[*s].file == decl.file)
                    .collect()
            };
            // `extern int splice(rope *r);` in a file of the app declares a function of a library
            // whose headers the file includes.
            let mut all = defined(&|r| r == there.repo);
            if all.is_empty() {
                let reach = self.c_repos(decl.file);
                all = defined(&|r| reach.contains(&r));
            }
            let home = match &all[..] {
                [one] => Some(*one),
                _ => {
                    let near: Vec<SymId> = all.iter().copied().filter(|s| self.world.files[self.symbols[*s].file].dir() == there.dir()).collect();
                    let named: Vec<SymId> = all.iter().copied().filter(|s| stem(&self.world.files[self.symbols[*s].file].path) == stem(&there.path)).collect();
                    match (&near[..], &named[..]) {
                        (_, [one]) | ([one], _) => Some(*one),
                        _ => None,
                    }
                }
            };
            if let Some(home) = home {
                homes.push((d, home));
            }
        }
        self.c_homes.extend(homes);
    }

    /// C++: the class at a path of namespaces and classes, as `a.Ship` of `void a::Ship::sail()`
    fn cpp_path(&self, file: FileId, path: &str) -> Vec<Found> {
        let mut names = path.split('.');
        let mut found = self.lookup(file, names.next().unwrap_or(""));
        for name in names {
            found = found
                .into_iter()
                .flat_map(|f| match f.target {
                    Target::Space(space) => {
                        let mut inner = self.space_member(file, &space, name);
                        let deeper = format!("{space}.{name}");
                        if inner.is_empty() && self.space_names.contains(&deeper) {
                            inner.push(Found { target: Target::Space(deeper), likely: false, steps: Vec::new() });
                        }
                        inner
                    }
                    Target::Symbol(c) => self.member(c, name).map(|m| Found { target: Target::Symbol(m), likely: f.likely, steps: Vec::new() }).into_iter().collect(),
                    _ => Vec::new(),
                })
                .collect();
        }
        found
    }

    /// C: each declaration, with the function that defines it
    /// C: the function that a declaration stands for, when it is written elsewhere
    pub fn c_home(&self, id: SymId) -> Option<SymId> {
        self.c_homes.get(&id).copied()
    }

    pub fn c_homes(&self) -> impl Iterator<Item = (SymId, SymId)> + '_ {
        self.c_homes.iter().map(|(a, b)| (*a, *b))
    }

    /// C: the header that `#include "ship.h"` names: beside the file, then the nearest of that
    /// name in the repository, then in another one. One that no code read has is the system's.
    pub fn c_include(&self, file: FileId, spec: &str) -> Where {
        let from = &self.world.files[file];
        let key = (from.repo, from.dir().to_string(), spec.to_string());
        if let Some(known) = self.c_found.borrow().get(&key) {
            return known.clone();
        }
        let found = self.c_include_new(file, spec);
        self.c_found.borrow_mut().insert(key, found.clone());
        found
    }

    fn c_include_new(&self, file: FileId, spec: &str) -> Where {
        let from = &self.world.files[file];
        let found = |target| Where::Found(vec![Found { target, likely: false, steps: Vec::new() }]);
        if let Some(f) = self.file_at(from.repo, &clean(&join(from.dir(), spec))) {
            return found(Target::File(f));
        }
        let name = spec.rsplit('/').next().unwrap_or(spec);
        let tail = format!("/{}", spec.trim_start_matches("./"));
        let fits = |f: &FileId| {
            let p = &self.world.files[*f].path;
            *p == spec || p.ends_with(&tail)
        };
        let all: Vec<FileId> = self.c_files.get(name).into_iter().flatten().copied().filter(fits).collect();
        let mine: Vec<FileId> = all.iter().copied().filter(|f| self.world.files[*f].repo == from.repo).collect();
        let pick = match mine.is_empty() {
            true => all.into_iter().filter(|f| !self.world.files[*f].is_test).collect(),
            false => mine,
        };
        let shared = |f: &FileId| {
            let to = &self.world.files[*f];
            let same = from.dir().split('/').zip(to.dir().split('/')).take_while(|(a, b)| a == b).count();
            (to.repo == from.repo, same, std::cmp::Reverse(to.path.len()))
        };
        match pick.iter().max_by_key(|f| shared(f)) {
            Some(f) => found(Target::File(*f)),
            None => found(Target::Outside(spec.to_string())),
        }
    }

    /// Lua: the file that `require("a.b")` names: `a/b.lua` or `a/b/init.lua`, at the top of a
    /// repository or in a folder `lua`, `src` or `lib`, as Lua finds it on its search path. One of the
    /// same repository comes first, the nearest to the file; then one of another repository that is
    /// not a test. Any other module is outside the code, as Lua's own `string`.
    pub fn lua_module(&self, file: FileId, spec: &str) -> Where {
        let from = &self.world.files[file];
        // The file itself, for a name that it gives to another of its own, as its `default`
        if spec.is_empty() {
            return Where::Found(vec![Found { target: Target::File(file), likely: false, steps: Vec::new() }]);
        }
        let key = (from.repo, from.dir().to_string(), spec.to_string());
        if let Some(known) = self.lua_found.borrow().get(&key) {
            return known.clone();
        }
        let found = self.lua_module_new(file, spec);
        self.lua_found.borrow_mut().insert(key, found.clone());
        found
    }

    fn lua_module_new(&self, file: FileId, spec: &str) -> Where {
        let from = &self.world.files[file];
        let path = spec.replace('.', "/");
        let name = path.rsplit('/').next().unwrap_or(&path);
        let ends = [format!("{path}.lua"), format!("{path}/init.lua")];
        // Lua looks for a module from a root: the top of the repository, or a folder `lua` (as
        // Neovim's), `src` or `lib`. So `require("notify")` never finds `lua/noice/source/notify.lua`.
        let fits = |f: &FileId| {
            let p = &self.world.files[*f].path;
            ends.iter().any(|end| {
                p == end
                    || p.strip_suffix(end.as_str()).and_then(|root| root.strip_suffix('/')).is_some_and(|root| {
                        matches!(root.rsplit('/').next(), Some("lua" | "src" | "lib"))
                    })
            })
        };
        // A file never requires itself, as `plugin/dock.lua` that requires `dock`.
        let all: Vec<FileId> =
            self.lua_files.get(name).into_iter().flatten().copied().filter(|f| *f != file && fits(f)).collect();
        let mine: Vec<FileId> = all.iter().copied().filter(|f| self.world.files[*f].repo == from.repo).collect();
        let pick: Vec<FileId> = match mine.is_empty() {
            true => all.into_iter().filter(|f| !self.world.files[*f].is_test).collect(),
            false => mine,
        };
        let near = |f: &FileId| {
            let to = &self.world.files[*f];
            let same = from.dir().split('/').zip(to.dir().split('/')).take_while(|(a, b)| a == b).count();
            (same, std::cmp::Reverse(to.path.len()), std::cmp::Reverse(*f))
        };
        let target = match pick.iter().max_by_key(|f| near(f)) {
            Some(f) => Target::File(*f),
            None => Target::Outside(spec.to_string()),
        };
        Where::Found(vec![Found { target, likely: false, steps: Vec::new() }])
    }

    /// C: the repositories whose headers the file includes, itself or through other headers
    fn c_repos(&self, file: FileId) -> Rc<HashSet<RepoId>> {
        if let Some(known) = self.c_reach.borrow().get(&file) {
            return known.clone();
        }
        let repos: HashSet<RepoId> = self.c_closure(file).iter().map(|f| self.world.files[*f].repo).collect();
        let repos = Rc::new(repos);
        self.c_reach.borrow_mut().insert(file, repos.clone());
        repos
    }

    /// C++: what a file's code sees through: the namespaces around the line, innermost first,
    /// then its `#include`s and `using namespace` directives. Code of another file that
    /// includes this one is in none of this file's namespaces. Without a line, every namespace
    /// of the file counts.
    fn cpp_stars(&self, file: FileId, stars: &[(usize, &'a str, Line)], line: Option<Line>, outside: bool) -> Vec<(usize, &'a str, Line)> {
        let own = |s: &&(usize, &str, Line)| s.0 == crate::lang::c::OWN;
        if outside {
            return stars.iter().filter(|s| !own(s)).copied().collect();
        }
        let Some(line) = line else { return stars.to_vec() };
        let regions = &self.world.files[file].module.regions;
        let inner = regions.iter().filter(|(a, b, _)| *a <= line && line <= *b).max_by_key(|(.., s)| s.len()).map(|(.., s)| s.as_str());
        let mut chain = Vec::new();
        let mut space = inner.unwrap_or("");
        while !space.is_empty() {
            chain.push(space);
            space = space.rsplit_once('.').map_or("", |(up, _)| up);
        }
        let mut out: Vec<(usize, &'a str, Line)> = chain.iter().filter_map(|c| stars.iter().find(|s| own(s) && s.1 == *c)).copied().collect();
        out.extend(stars.iter().filter(|s| !own(s)).copied());
        out
    }

    /// C: the files that a file includes, itself and through the headers it includes
    fn c_closure(&self, file: FileId) -> Rc<HashSet<FileId>> {
        if let Some(known) = self.c_seen.borrow().get(&file) {
            return known.clone();
        }
        let mut seen = HashSet::default();
        let mut todo = vec![file];
        while let Some(f) = todo.pop() {
            if !seen.insert(f) {
                continue;
            }
            for stmt in &self.world.files[f].module.body {
                if let Stmt::From { dotted, all: true, up: 0, .. } = stmt
                    && let Where::Found(found) = self.c_include(f, dotted)
                {
                    todo.extend(found.into_iter().filter_map(|x| if let Target::File(g) = x.target { Some(g) } else { None }));
                }
            }
        }
        let seen = Rc::new(seen);
        self.c_seen.borrow_mut().insert(file, seen.clone());
        seen
    }

    /// C: the function of this name that the program has, when no header the file includes
    /// declares it. Each program has one: the one of the repository, or of a repository whose
    /// headers the file includes. When there are more, the nearest folder's are likely.
    pub fn c_global(&self, file: FileId, name: &str) -> Vec<Found> {
        let Some(all) = self.c_defined.get(name) else { return Vec::new() };
        let from = &self.world.files[file];
        let seen = |s: &SymId| !c_is_static(&self.symbols[*s]) || self.symbols[*s].file == file;
        let repo = |s: &SymId| self.world.files[self.symbols[*s].file].repo;
        let mut pick: Vec<SymId> = all.iter().copied().filter(seen).filter(|s| repo(s) == from.repo).collect();
        if pick.is_empty() {
            let reach = self.c_repos(file);
            pick = all.iter().copied().filter(seen).filter(|s| reach.contains(&repo(s))).collect();
        }
        if pick.len() > 1 {
            let shared = |s: &SymId| {
                let to = &self.world.files[self.symbols[*s].file];
                from.dir().split('/').zip(to.dir().split('/')).take_while(|(a, b)| a == b).count()
            };
            let best = pick.iter().map(shared).max().unwrap_or(0);
            pick.retain(|s| shared(s) == best);
        }
        let likely = pick.len() > 1;
        pick.into_iter().map(|s| Found { target: Target::Symbol(s), likely, steps: Vec::new() }).collect()
    }

    /// Rust: the file of each module that a file declares with `mod x;`, the crates, and the
    /// parts of each type, which are its `impl` blocks in files that do not declare it
    fn rust_modules(&mut self) {
        let world = self.world;
        let inline: HashMap<(RepoId, &str, &str), FileId> = world
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.lang == Lang::Rust && !f.within.is_empty())
            .map(|(id, f)| ((f.repo, f.path.as_str(), f.within.as_str()), id))
            .collect();
        for (id, file) in world.files.iter().enumerate().filter(|(_, f)| f.lang == Lang::Rust) {
            for stmt in &file.module.body {
                let Stmt::Import { dotted, known_as: Some(name), line } = stmt else { continue };
                if *line == 0 && !dotted.starts_with(crate::lang::rust::INLINE) {
                    continue;
                }
                let child = match (dotted.strip_prefix("self."), dotted.strip_prefix(crate::lang::rust::PATH)) {
                    (Some(_), _) => self.child_by_custom(id, name),
                    (None, Some(path)) => self.file_at(file.repo, &clean(&join(file.dir(), path))),
                    _ if dotted.starts_with(crate::lang::rust::INLINE) => {
                        let within = match file.within.is_empty() {
                            true => name.clone(),
                            false => format!("{}::{name}", file.within),
                        };
                        inline.get(&(file.repo, file.path.as_str(), within.as_str())).copied()
                    }
                    _ => None,
                };
                if let Some(child) = child {
                    self.rust_children.insert((id, name.clone()), child);
                    self.rust_parent.entry(child).or_insert(id);
                }
            }
        }
        for (repo, r) in world.repos.iter().enumerate() {
            for (name, root) in &r.rust_crates {
                if let Some(f) = self.file_at(repo, root) {
                    self.crates.entry(name.clone()).or_default().push(f);
                }
            }
        }
        let is_part = |c: &Class| c.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if n == "methods"));
        let mut groups: HashMap<SymId, Vec<SymId>> = HashMap::default();
        for (id, s) in self.symbols.iter().enumerate() {
            let lang = world.files[s.file].lang;
            if s.kind != Kind::Class || !lang.spec().classes_in_parts || !s.defs.iter().any(|d| matches!(d, Def::Class(c) if is_part(c))) {
                continue;
            }
            // `impl Knot for crate::Hull` is for the type at that path.
            let at = s.defs.iter().find_map(|d| match d {
                Def::Class(c) => c.decorators.iter().find_map(|e| match &e.kind {
                    ExprKind::Name(n) => n.strip_prefix(crate::lang::rust::FOR),
                    _ => None,
                }),
                _ => None,
            });
            let found = match at {
                Some(path) if lang == Lang::Cpp => self.cpp_path(s.file, path),
                Some(path) => match self.rust_module(s.file, path) {
                    Where::Found(found) => found,
                    Where::Missing(_) => Vec::new(),
                },
                None => self.lookup(s.file, s.name()),
            };
            for f in found {
                if let Target::Symbol(class) = f.target
                    && class != id
                    && self.symbols[class].kind == Kind::Class
                {
                    groups.entry(class).or_default().push(id);
                }
            }
        }
        for (class, parts) in groups {
            let all: Vec<SymId> = std::iter::once(class).chain(parts).collect();
            for &part in &all {
                let entry = self.parts.entry(part).or_default();
                for &p in all.iter().filter(|p| **p != part) {
                    if !entry.contains(&p) {
                        entry.push(p);
                    }
                }
            }
        }
    }

    /// Rust: the file of module `name` that a file declares, the way Cargo finds it: beside a
    /// root file or `mod.rs`, and in the folder named after any other file
    fn child_by_custom(&self, parent: FileId, name: &str) -> Option<FileId> {
        let f = &self.world.files[parent];
        let file_name = f.path.rsplit('/').next().unwrap_or(&f.path);
        let stem = file_name.trim_end_matches(".rs");
        let dir = f.dir();
        let mut places = Vec::new();
        // `mod a { mod b; }` in `x.rs` is in `x/a/b.rs`.
        if !f.within.is_empty() {
            let own = if matches!(stem, "lib" | "main" | "mod") { dir.to_string() } else { join(dir, stem) };
            let own = join(&own, &f.within.replace("::", "/"));
            places.push(join(&own, &format!("{name}.rs")));
            places.push(join(&own, &format!("{name}/mod.rs")));
            return places.into_iter().find_map(|p| self.file_at(f.repo, &p));
        }
        if !matches!(stem, "lib" | "main" | "mod") {
            let own = join(dir, stem);
            places.push(join(&own, &format!("{name}.rs")));
            places.push(join(&own, &format!("{name}/mod.rs")));
        }
        places.push(join(dir, &format!("{name}.rs")));
        places.push(join(dir, &format!("{name}/mod.rs")));
        places.into_iter().find_map(|p| self.file_at(f.repo, &p))
    }

    /// Rust: the root file of the crate of a file, which no file declares as a module
    fn rust_root(&self, file: FileId) -> FileId {
        let mut at = file;
        for _ in 0..64 {
            match self.rust_parent.get(&at) {
                Some(p) if *p != at => at = *p,
                _ => break,
            }
        }
        at
    }

    /// Rust: the module or type that the path `crate.a.b`, `super.x`, `self.x` or `name.x` means
    fn rust_module(&self, file: FileId, dotted: &str) -> Where {
        let one = |target| vec![Found { target, likely: false, steps: Vec::new() }];
        let f = &self.world.files[file];
        // `mod hull;` declares the module, also where `pub use hull::hull` names a function so.
        let declared = dotted.strip_prefix("self.").filter(|n| !n.contains('.') && self.rust_children.contains_key(&(file, n.to_string())));
        if let Some(name) = dotted.strip_prefix(crate::lang::rust::INLINE).or(declared) {
            return match self.rust_children.get(&(file, name.to_string())) {
                Some(c) => Where::Found(one(Target::File(*c))),
                None => Where::Missing("no module of that name in the file"),
            };
        }
        if let Some(path) = dotted.strip_prefix(crate::lang::rust::PATH) {
            return match self.file_at(f.repo, &clean(&join(f.dir(), path))) {
                Some(c) => Where::Found(one(Target::File(c))),
                None => Where::Missing("no file at the path of the module"),
            };
        }
        let depth = self.rust_depth.get();
        let key = (file, dotted.to_string());
        if depth > 24 || self.rust_busy.borrow().contains(&key) {
            return Where::Missing("the path goes round");
        }
        self.rust_busy.borrow_mut().insert(key.clone());
        self.rust_depth.set(depth + 1);
        let found = self.rust_path(file, dotted);
        self.rust_depth.set(depth);
        self.rust_busy.borrow_mut().remove(&key);
        found
    }

    fn rust_path(&self, file: FileId, dotted: &str) -> Where {
        let one = |target| vec![Found { target, likely: false, steps: Vec::new() }];
        let mut parts = dotted.split('.');
        let first = parts.next().unwrap_or("");
        let mut at: Vec<Found> = match first {
            "crate" => one(Target::File(self.rust_root(file))),
            "self" => one(Target::File(file)),
            "super" => match self.rust_parent.get(&file) {
                Some(p) => one(Target::File(*p)),
                None => return Where::Missing("no module above this one"),
            },
            name => {
                let own = self.rust_own(file, name);
                if !own.is_empty() {
                    own
                } else if let Some(roots) = self.rust_crate(file, name) {
                    roots
                } else {
                    return Where::Found(one(Target::Outside(dotted.to_string())));
                }
            }
        };
        for part in parts {
            at = at.into_iter().flat_map(|f| self.rust_step(f, part)).collect();
            if at.is_empty() {
                return Where::Missing("no such module");
            }
        }
        Where::Found(at)
    }

    /// Rust: what a crate's name means, its own repository first
    fn rust_crate(&self, file: FileId, name: &str) -> Option<Vec<Found>> {
        let roots = self.crates.get(name)?;
        let repo = self.world.files[file].repo;
        let same: Vec<FileId> = roots.iter().copied().filter(|r| self.world.files[*r].repo == repo).collect();
        let (roots, likely) = match same.is_empty() {
            true => (roots.clone(), roots.len() > 1),
            false => (same, false),
        };
        Some(roots.into_iter().map(|r| Found { target: Target::File(r), likely, steps: Vec::new() }).collect())
    }

    /// Rust: a module, a type or a function that the file declares itself
    fn rust_own(&self, file: FileId, name: &str) -> Vec<Found> {
        let scope = &self.scopes[&self.modules[file]];
        let mut out = Vec::new();
        for bound in scope.names.get(name).into_iter().flatten() {
            match bound.binding {
                // A path starts with a module, a type or a crate, never a function.
                Binding::Symbol(s) if matches!(self.symbols[s].kind, Kind::Function | Kind::Method) => {}
                Binding::Symbol(s) => out.push(Found { target: Target::Symbol(s), likely: false, steps: Vec::new() }),
                Binding::Import { dotted, .. }
                    if dotted == "self" || dotted.starts_with("self.") || dotted.starts_with(crate::lang::rust::PATH) || dotted.starts_with(crate::lang::rust::INLINE) =>
                {
                    if let Where::Found(found) = self.rust_module(file, dotted) {
                        out.extend(found);
                    }
                }
                _ => {}
            }
        }
        if out.is_empty()
            && let Some(child) = self.child_by_custom(file, name)
        {
            out.push(Found { target: Target::File(child), likely: false, steps: Vec::new() });
        }
        out
    }

    /// Rust: one more name of a path
    fn rust_step(&self, from: Found, name: &str) -> Vec<Found> {
        let Found { target, likely, steps } = from;
        let wrap = |found: Vec<Found>| {
            found
                .into_iter()
                .map(|f| Found { likely: f.likely || likely, steps: steps.iter().cloned().chain(f.steps).collect(), ..f })
                .collect::<Vec<_>>()
        };
        match target {
            Target::File(f) => {
                if name == "super" {
                    return self.rust_parent.get(&f).map(|p| wrap(vec![Found { target: Target::File(*p), likely: false, steps: Vec::new() }])).unwrap_or_default();
                }
                // A module and a function can have one name, as `memchr::memchr`: the path means
                // both, and how it is used tells which.
                let mut found: Vec<Found> = self.lookup_exported(f, name);
                if let Some(child) = self.rust_children.get(&(f, name.to_string()))
                    && !found.iter().any(|x| x.target == Target::File(*child))
                {
                    found.insert(0, Found { target: Target::File(*child), likely: false, steps: Vec::new() });
                }
                if !found.is_empty() {
                    return wrap(found);
                }
                wrap(self.child_by_custom(f, name).map(|c| Found { target: Target::File(c), likely: false, steps: Vec::new() }).into_iter().collect())
            }
            Target::Symbol(class) if self.symbols[class].kind == Kind::Class => {
                wrap(self.member(class, name).map(|m| Found { target: Target::Symbol(m), likely: false, steps: Vec::new() }).into_iter().collect())
            }
            Target::Outside(o) => vec![Found { target: Target::Outside(format!("{o}.{name}")), likely, steps }],
            _ => Vec::new(),
        }
    }

    /// C#: which files declare each namespace, the `global using` directives of each project, and
    /// the parts of partial classes
    fn namespaces(&mut self) {
        let world = self.world;
        let sharp = |f: &&crate::world::File| f.lang == Lang::CSharp;
        for (id, file) in world.files.iter().enumerate().filter(|(_, f)| f.lang.spec().spaces) {
            // The deepest folder with a `.csproj` above the file
            let projects = &world.repos[file.repo].build_projects;
            let inside = |p: &(usize, &crate::world::Project)| p.1.dir.is_empty() || file.path.starts_with(&format!("{}/", p.1.dir));
            if let Some((at, _)) = projects.iter().enumerate().filter(inside).max_by_key(|(_, p)| p.dir.len()) {
                self.projects.insert(id, at);
            }
            for (declared, space, _) in &file.module.spaces {
                let files = self.spaces.entry(space.clone()).or_default().entry(declared.clone()).or_default();
                if files.last() != Some(&id) {
                    files.push(id);
                }
                let mut name = space.as_str();
                while !name.is_empty() {
                    self.space_names.insert(name.to_string());
                    name = name.rsplit_once('.').map_or("", |(up, _)| up);
                }
            }
        }
        for (repo, r) in world.repos.iter().enumerate() {
            for start in 0..r.build_projects.len() {
                let mut seen = HashSet::default();
                let mut todo = vec![start];
                while let Some(p) = todo.pop() {
                    // A PowerBuilder library sees the libraries of its targets, and no further.
                    if p != start && crate::world::pb_library(&format!("{}/", r.build_projects[p].dir)).is_some() {
                        continue;
                    }
                    for dir in &r.build_projects[p].refers_to {
                        if let Some(next) = r.build_projects.iter().position(|q| &q.dir == dir)
                            && seen.insert(next)
                        {
                            todo.push(next);
                        }
                    }
                }
                self.reaches.insert((repo, start), seen);
            }
        }
        // A `global using` counts in every file of its project.
        for repo in 0..world.repos.len() {
            let files: Vec<FileId> = (0..world.files.len()).filter(|f| world.files[*f].repo == repo && sharp(&&world.files[*f])).collect();
            for &giver in files.iter().filter(|f| !world.files[**f].module.shared.is_empty()) {
                let project = self.projects.get(&giver).copied();
                let same: Vec<FileId> = files.iter().copied().filter(|f| self.projects.get(f).copied() == project).collect();
                for file in same {
                    self.define(&world.files[giver].module.shared, file, self.modules[file]);
                }
            }
        }
        // The parts of a partial class: the same name in the same namespace and project
        let mut groups: HashMap<(RepoId, Option<usize>, &str, String), Vec<SymId>> = HashMap::default();
        let partial = |d: &Def| matches!(d, Def::Class(c) if c.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if n == "partial")));
        for (id, s) in self.symbols.iter().enumerate().filter(|(_, s)| s.kind == Kind::Class) {
            let file = &world.files[s.file];
            if !file.lang.spec().partial_classes || !s.defs.iter().any(partial) {
                continue;
            }
            // Go: the parts of a type are the files of its package that declare its methods.
            if let Some((space, _)) = &file.module.package {
                groups.entry((file.repo, None, space.as_str(), s.qual.clone())).or_default().push(id);
                continue;
            }
            let top = s.qual.split('.').next().unwrap_or("");
            let space = file.module.spaces.iter().find(|(n, ..)| n == top).map_or("", |(_, sp, _)| sp.as_str());
            groups.entry((file.repo, self.projects.get(&s.file).copied(), space, s.qual.clone())).or_default().push(id);
        }
        for parts in groups.into_values().filter(|p| p.len() > 1) {
            for &part in &parts {
                self.parts.insert(part, parts.iter().copied().filter(|p| *p != part).collect());
            }
        }
    }

    /// C#: the types named `name` in the namespace. The repository of the file comes first; another
    /// one counts when it offers a package that this repository asks for, and is likely otherwise.
    fn space_member(&self, file: FileId, space: &str, name: &str) -> Vec<Found> {
        // ``Result`1`` is `Result<T>`. A type with that many type parameters comes first.
        let (name, arity) = match name.split_once('`') {
            Some((base, n)) => (base, n.parse().unwrap_or(0)),
            None => (name, 0),
        };
        self.space_member_of(file, space, name, Some(arity))
    }

    /// C#: how near another file is to the code of this one. 0: the same project, 1: a project
    /// it refers to, 2: another project of the repository, 3: another repository.
    pub fn nearness(&self, file: FileId, other: FileId) -> u8 {
        let (a, b) = (&self.world.files[file], &self.world.files[other]);
        if a.repo != b.repo {
            return 3;
        }
        match (self.projects.get(&file), self.projects.get(&other)) {
            (Some(x), Some(y)) if x == y => 0,
            (Some(x), Some(y)) if self.reaches.get(&(a.repo, *x)).is_some_and(|r| r.contains(y)) => 1,
            (None, None) => 0,
            _ => 2,
        }
    }

    fn space_member_of(&self, file: FileId, space: &str, name: &str, arity: Option<usize>) -> Vec<Found> {
        let repo = self.world.files[file].repo;
        let mut near: [Vec<SymId>; 3] = Default::default();
        let mut others = Vec::new();
        // C++: a file sees what the headers it includes declare. What only others declare, as an
        // overload in a header it does not include, it sees only when nothing else is there.
        let visible = (self.world.files[file].lang == Lang::Cpp).then(|| self.c_closure(file));
        let mut unseen = Vec::new();
        for &f in self.spaces.get(space).and_then(|names| names.get(name)).into_iter().flatten() {
            let module = &self.world.files[f].module;
            if !module.spaces.iter().any(|(n, s, a)| n == name && s == space && arity.is_none_or(|want| *a == want)) {
                continue;
            }
            // The class of that name and arity in the file
            let declared = module.spaces.iter().filter(|(n, s, _)| n == name && s == space);
            let wanted = declared.clone().position(|(.., a)| arity.is_none_or(|want| *a == want)).unwrap_or(0);
            let bound = self.scopes[&self.modules[f]].names.get(name).into_iter().flatten();
            // PHP: a namespace also holds functions, and a Go package or PowerBuilder its variables too.
            let go = self.world.files[f].lang.spec().space_variables;
            let classes: Vec<SymId> = bound
                .filter_map(|b| match b.binding {
                    Binding::Symbol(s) if matches!(self.symbols[s].kind, Kind::Class | Kind::Function) => Some(s),
                    Binding::Symbol(s) if go && self.symbols[s].kind == Kind::Variable => Some(s),
                    _ => None,
                })
                .collect();
            let _ = declared;
            let Some(class) = classes.get(wanted).or(classes.last()).copied() else {
                continue;
            };
            // One part of a partial class stands for all of them.
            let list = match self.nearness(file, f) {
                _ if visible.as_ref().is_some_and(|v| !v.contains(&f)) => &mut unseen,
                3 => &mut others,
                n => &mut near[n as usize],
            };
            // C++: a function declared in a header is the one that a file of code defines.
            let class = self.c_homes.get(&class).copied().unwrap_or(class);
            let known = |c: &SymId| *c == class || self.parts.get(c).is_some_and(|p| p.contains(&class));
            if !list.iter().any(known) {
                list.push(class);
            }
        }
        // PowerBuilder: of the objects of one name, a target takes the one in its first library.
        if self.world.files[file].lang == Lang::PowerBuilder {
            let first = self.first_in_library_list(file, near[0].iter().chain(&near[1]).copied());
            if !first.is_empty() {
                near = [first, Vec::new(), Vec::new()];
            }
        }
        let found = |target, likely| Found { target: Target::Symbol(target), likely, steps: Vec::new() };
        if near.iter().all(Vec::is_empty) && others.is_empty() && !unseen.is_empty() {
            return unseen.into_iter().map(|c| found(c, true)).collect();
        }
        // A project that the file's project does not refer to may still be the one, when its
        // project file says nothing.
        for (n, list) in near.into_iter().enumerate() {
            if !list.is_empty() {
                let likely = list.len() > 1 || n == 2 && self.projects.contains_key(&file);
                return list.into_iter().map(|c| found(c, likely)).collect();
            }
        }
        // PowerBuilder: `message` is the application's own, or else PowerBuilder's.
        if self.world.files[file].lang == Lang::PowerBuilder && self.is_builtin(file, name) {
            return Vec::new();
        }
        let asks = &self.world.repos[repo].build_needs;
        // C++: the file includes the headers of that repository.
        let reach = (self.world.files[file].lang == Lang::Cpp).then(|| self.c_repos(file));
        let mut out: Vec<Found> = others
            .into_iter()
            .map(|c| {
                let there = self.world.files[self.symbols[c].file].repo;
                let offers = &self.world.repos[there].build_offers;
                let included = reach.as_ref().is_some_and(|r| r.contains(&there));
                found(c, !included && !offers.iter().any(|o| asks.contains(o)))
            })
            .collect();
        if out.len() > 1 {
            out.iter_mut().for_each(|f| f.likely = true);
        }
        out
    }

    /// PowerBuilder looks for an object in the libraries of the target in their order, and takes
    /// the first it finds, wherever the code that asks for it is. A library in two targets may
    /// see two objects, one in each.
    fn first_in_library_list(&self, file: FileId, found: impl Iterator<Item = SymId>) -> Vec<SymId> {
        let library = |f: FileId| crate::world::pb_library(&self.world.files[f].path).map(|(_, key)| key);
        let Some(own) = library(file) else { return Vec::new() };
        let found: Vec<(SymId, Option<String>)> = found.map(|s| (s, library(self.symbols[s].file))).collect();
        let mut out: Vec<SymId> = Vec::new();
        for target in self.world.repos[self.world.files[file].repo].pb_targets.iter().filter(|t| t.contains(&own)) {
            let at = |(_, key): &&(SymId, Option<String>)| key.as_ref().and_then(|k| target.iter().position(|t| t == k));
            let Some(first) = found.iter().filter_map(|f| at(&f)).min() else { continue };
            for (s, _) in found.iter().filter(|f| at(f) == Some(first)) {
                if !out.contains(s) {
                    out.push(*s);
                }
            }
        }
        out
    }

    /// C#: the namespace `name` as this file sees it, inside its own namespaces first
    fn space_named(&self, file: FileId, name: &str) -> Option<Target> {
        let module = &self.world.files[file].module;
        // A Java name is never inside the package of the file, Apex has no packages, PHP's reader
        // writes names in full, and Go names a package only by importing it.
        let spec = self.world.files[file].lang.spec();
        if !spec.names_spaces {
            return None;
        }
        let mut around: Vec<&str> = match spec.spaces_around {
            true => module.spaces.iter().map(|(_, s, _)| s.as_str()).collect(),
            false => Vec::new(),
        };
        around.push("");
        for space in around {
            let mut space = space;
            loop {
                let full = if space.is_empty() { name.to_string() } else { format!("{space}.{name}") };
                if self.space_names.contains(&full) {
                    return Some(Target::Space(full));
                }
                if space.is_empty() {
                    break;
                }
                space = space.rsplit_once('.').map_or("", |(up, _)| up);
            }
        }
        None
    }

    /// C#: `space.name`, a type or a namespace inside a namespace
    pub fn space_attr(&self, file: FileId, space: &str, name: &str) -> Vec<Found> {
        // C++: level 0 is an `#include`.
        let up = if self.world.files[file].lang == Lang::Cpp { crate::lang::c::SPACE } else { 0 };
        match self.from_import_in(file, up, space, name, &mut Vec::new()) {
            Where::Found(found) => found,
            Where::Missing(_) => Vec::new(),
        }
    }

    /// C#: whether code in the file sees the types of the namespace of a class, without naming it
    pub fn sees(&self, file: FileId, class: SymId) -> bool {
        let symbol = &self.symbols[class];
        let top = symbol.qual.split('.').next().unwrap_or("");
        let module = &self.world.files[symbol.file].module;
        let Some((_, space, _)) = module.spaces.iter().find(|(n, ..)| n == top) else { return true };
        space.is_empty() || self.scopes[&self.modules[file]].stars.iter().any(|(_, d, _)| d == space)
    }

    /// Rust: whether a file has a trait in scope, so that its methods can be called: it imports
    /// the trait, by name, as `_`, or with `*`, or declares it.
    pub fn rust_sees(&self, file: FileId, tr: SymId) -> bool {
        let name = self.symbols[tr].name();
        let hidden = format!("{}{name}", crate::lang::rust::UNNAMED);
        [name, hidden.as_str()].iter().any(|n| self.lookup(file, n).iter().any(|f| f.target == Target::Symbol(tr)))
    }

    /// C#: the other parts of a partial class
    pub fn parts_of(&self, class: SymId) -> &[SymId] {
        self.parts.get(&class).map_or(&[], Vec::as_slice)
    }

    // ---------- definitions ----------

    fn define(&mut self, body: &'a [Stmt], file: FileId, inside: SymId) {
        // What an `if` or a `try` sets does not replace what was there before: it may not run.
        let start = self.bound;
        for stmt in body {
            match stmt {
                Stmt::Function(f) => {
                    let kind = if self.symbols[inside].kind == Kind::Class { Kind::Method } else { Kind::Function };
                    self.replace(inside, &f.name, start, f.line, Some(kind));
                    let id = self.add(file, inside, &f.name, kind, f.line, f.end, f.line, Def::Function(f));
                    self.by_def.insert(address(f), id);
                    let extension = |d: &Expr| matches!(&d.kind, ExprKind::Name(n) if n == "extension");
                    // Rust: the methods of a trait, which a type that has the trait has too
                    let of_trait = self.world.files[file].lang == Lang::Rust
                        && self.symbols[inside].defs.iter().any(|d| matches!(d, Def::Class(c) if c.decorators.iter().any(|e| matches!(&e.kind, ExprKind::Name(n) if n == "trait"))));
                    if self.world.files[file].lang.spec().extensions && f.decorators.iter().any(extension) || of_trait {
                        let known = self.extensions.entry(f.name.clone()).or_default();
                        if !known.contains(&id) {
                            known.push(id);
                        }
                    }
                    // Python, JavaScript and PHP may set a field that the class does not declare.
                    let loose = self.world.files[file].lang.spec().loose_fields;
                    if kind == Kind::Method
                        && loose
                        && let Some(this) = object_param(f)
                    {
                        self.fields_set_on(&f.body, this, file, inside);
                    }
                    self.define(&f.body, file, id);
                }
                Stmt::Class(c) => {
                    let after = c.bases.iter().map(|b| b.value.last_line()).max().unwrap_or(0).max(c.line);
                    // Go: the methods of a type that another file declares. They name nothing here.
                    let id = match c.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "methods")) {
                        true => self.add_hidden(file, inside, &c.name, Kind::Class, c.line, c.end, Def::Class(c)),
                        false => {
                            self.replace(inside, &c.name, start, after, Some(Kind::Class));
                            self.add(file, inside, &c.name, Kind::Class, c.line, c.end, after, Def::Class(c))
                        }
                    };
                    self.by_def.insert(address(c), id);
                    self.scopes.entry(id).or_default();
                    self.define(&c.body, file, id);
                }
                Stmt::Import { dotted, known_as, line } => {
                    let first = dotted.split('.').next().unwrap_or(dotted);
                    let (name, dotted) = match known_as {
                        Some(name) => (name.as_str(), dotted.as_str()),
                        None => (first, first),
                    };
                    // Rust: a module and a function or type of one name are both there.
                    if !(self.world.files[file].lang == Lang::Rust && crate::lang::rust::declares_module(dotted)) {
                        self.replace(inside, name, start, *line, None);
                    }
                    self.bind(inside, name, Binding::Import { dotted, line: *line }, *line);
                }
                Stmt::From { dotted, up, names, all, line } => {
                    for n in names {
                        let binding = Binding::From { up: *up, dotted, name: &n.name, line: n.line };
                        self.replace(inside, &n.known_as, start, n.line, None);
                        self.bind(inside, &n.known_as, binding, n.line);
                    }
                    if *all && let Some(scope) = self.scopes.get_mut(&inside) {
                        scope.stars.push((*up, dotted, *line));
                    }
                }
                Stmt::Assign { targets, hint, value } if self.symbols[inside].kind == Kind::Class => {
                    // PowerBuilder: a control inside a control is a class, not a field.
                    if is_control(value.as_ref()) {
                        continue;
                    }
                    for target in targets {
                        if let ExprKind::Name(name) = &target.kind {
                            let def = Def::Value { hint: hint.as_ref(), value: value.as_ref() };
                            self.add_field(file, inside, name, target.line, def);
                        }
                    }
                }
                Stmt::Assign { targets, hint, value } => {
                    if self.symbols[inside].kind != Kind::Module {
                        continue;
                    }
                    let last = value.as_ref().map_or(0, Expr::last_line);
                    for target in targets {
                        let single = matches!(target.kind, ExprKind::Name(_));
                        let def = match single {
                            true => Def::Value { hint: hint.as_ref(), value: value.as_ref() },
                            false => Def::Value { hint: None, value: None },
                        };
                        for (name, line) in target_names(target) {
                            let after = last.max(line);
                            // `f = wrap(f)` still runs the old `f`, but `f = f()` only keeps its result.
                            if value.as_ref().is_some_and(|v| !v.passes_on(name)) {
                                self.replace(inside, name, start, after, Some(Kind::Variable));
                            }
                            self.add(file, inside, name, Kind::Variable, line, line, after, def);
                        }
                    }
                }
                Stmt::If { body, other, .. } => {
                    self.define(body, file, inside);
                    self.define(other, file, inside);
                }
                Stmt::While { test, body, other } => {
                    self.repeat(body, file, inside, test.line);
                    self.define(other, file, inside);
                }
                Stmt::For { target, body, other, .. } => {
                    self.loose(inside, target);
                    self.repeat(body, file, inside, target.line);
                    self.define(other, file, inside);
                }
                Stmt::With { items, body } => {
                    for (value, target) in items {
                        let Some(target) = target else { continue };
                        for (name, line) in target_names(target).into_iter().filter(|(n, _)| !value.passes_on(n)) {
                            self.replace(inside, name, start, line, None);
                        }
                        self.loose(inside, target);
                    }
                    self.define(body, file, inside);
                }
                Stmt::Try { body, catches, other, last } => {
                    self.define(body, file, inside);
                    for catch in catches {
                        self.define(&catch.body, file, inside);
                    }
                    self.define(other, file, inside);
                    self.define(last, file, inside);
                }
                Stmt::Match { cases, .. } => {
                    for (_, body) in cases {
                        self.define(body, file, inside);
                    }
                }
                _ => {}
            }
            if self.symbols[inside].kind != Kind::Class {
                for f in statement_exprs(stmt).into_iter().flat_map(inline_functions) {
                    self.define_inline(&f.body, file, inside);
                }
            }
        }
    }

    /// Functions and classes defined inside a function written in an expression, as in a test's
    /// `describe(() => { class Ship {} })`. Only the code around them sees their names, so they
    /// are not added to any scope.
    fn define_inline(&mut self, body: &'a [Stmt], file: FileId, inside: SymId) {
        for stmt in body {
            match stmt {
                Stmt::Function(f) => {
                    let id = self.add_hidden(file, inside, &f.name, Kind::Function, f.line, f.end, Def::Function(f));
                    self.by_def.insert(address(f), id);
                    self.define(&f.body, file, id);
                }
                Stmt::Class(c) => {
                    let id = self.add_hidden(file, inside, &c.name, Kind::Class, c.line, c.end, Def::Class(c));
                    self.by_def.insert(address(c), id);
                    self.scopes.entry(id).or_default();
                    self.define(&c.body, file, id);
                }
                Stmt::If { body, other, .. } | Stmt::While { body, other, .. } | Stmt::For { body, other, .. } => {
                    self.define_inline(body, file, inside);
                    self.define_inline(other, file, inside);
                }
                Stmt::With { body, .. } => self.define_inline(body, file, inside),
                Stmt::Try { body, catches, other, last } => {
                    for block in [body, other, last].into_iter().chain(catches.iter().map(|c| &c.body)) {
                        self.define_inline(block, file, inside);
                    }
                }
                Stmt::Match { cases, .. } => cases.iter().for_each(|(_, body)| self.define_inline(body, file, inside)),
                _ => {}
            }
            for f in statement_exprs(stmt).into_iter().flat_map(inline_functions) {
                self.define_inline(&f.body, file, inside);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// A field of a class. The first place that sets it is where it is.
    fn add_field(&mut self, file: FileId, class: SymId, name: &'a str, line: Line, def: Def<'a>) {
        // A field that another file gives has no place here.
        if line == 0 || self.fields.get(&class).is_some_and(|f| f.contains_key(name)) {
            return;
        }
        let id = self.add_hidden(file, class, name, Kind::Variable, line, line, def);
        self.fields.entry(class).or_default().insert(name, id);
    }

    /// The fields that a method sets on its object, as `self.name = value`
    fn fields_set_on(&mut self, body: &'a [Stmt], this: &str, file: FileId, class: SymId) {
        for stmt in body {
            match stmt {
                Stmt::Assign { targets, hint, value } => {
                    for target in targets {
                        let single = matches!(target.kind, ExprKind::Attr(..));
                        for t in std::iter::once(target).chain(match &target.kind {
                            ExprKind::Tuple(all) | ExprKind::List(all) => all.iter().collect(),
                            _ => Vec::new(),
                        }) {
                            if let ExprKind::Attr(base, name) = &t.kind
                                && matches!(&base.kind, ExprKind::Name(n) if n == this)
                            {
                                let def = match single {
                                    true => Def::Value { hint: hint.as_ref(), value: value.as_ref() },
                                    false => Def::Value { hint: None, value: None },
                                };
                                self.add_field(file, class, name, t.line, def);
                            }
                        }
                    }
                }
                Stmt::If { body, other, .. } | Stmt::While { body, other, .. } | Stmt::For { body, other, .. } => {
                    self.fields_set_on(body, this, file, class);
                    self.fields_set_on(other, this, file, class);
                }
                Stmt::With { body, .. } => self.fields_set_on(body, this, file, class),
                Stmt::Try { body, catches, other, last } => {
                    self.fields_set_on(body, this, file, class);
                    for c in catches {
                        self.fields_set_on(&c.body, this, file, class);
                    }
                    self.fields_set_on(other, this, file, class);
                    self.fields_set_on(last, this, file, class);
                }
                Stmt::Match { cases, .. } => {
                    for (_, body) in cases {
                        self.fields_set_on(body, this, file, class);
                    }
                }
                _ => {}
            }
        }
    }

    fn add_hidden(&mut self, file: FileId, inside: SymId, name: &str, kind: Kind, line: Line, end: Line, def: Def<'a>) -> SymId {
        let parent = &self.symbols[inside];
        let qual = if parent.qual.is_empty() { name.to_string() } else { format!("{}.{name}", parent.qual) };
        self.symbols.push(Symbol { file, qual, kind, line, end, parent: Some(inside), defs: vec![def] });
        self.symbols.len() - 1
    }

    /// The body of a loop. What it sets at its end is there at its start the next time.
    fn repeat(&mut self, body: &'a [Stmt], file: FileId, inside: SymId, line: Line) {
        let start = self.bound;
        self.define(body, file, inside);
        if let Some(scope) = self.scopes.get_mut(&inside) {
            let new = scope.names.values_mut().flatten().filter(|b| b.order >= start);
            new.for_each(|b| b.after = b.after.min(line));
        }
    }

    fn loose(&mut self, inside: SymId, target: &'a Expr) {
        for (name, line) in target_names(target) {
            self.bind(inside, name, Binding::Loose, line);
        }
    }

    /// From `line` on, the name no longer means what it got since `start`. Another definition of
    /// the same kind, as with `@overload`, belongs to the same symbol.
    fn replace(&mut self, inside: SymId, name: &str, start: usize, line: Line, kind: Option<Kind>) {
        // Rust: the order of items does not matter, and two items of one name are for different
        // platforms or features, as `use unix as imp` beside `use windows as imp`. A module and a
        // function of one name are both there too.
        let rust = self.world.files[self.symbols[inside].file].lang == Lang::Rust;
        let symbols = &self.symbols;
        let Some(old) = self.scopes.get_mut(&inside).and_then(|s| s.names.get_mut(name)) else { return };
        for b in old.iter_mut().filter(|b| b.order >= start && b.until == LAST) {
            let keep = match &b.binding {
                Binding::Import { dotted, .. } => rust && crate::lang::rust::declares_module(dotted),
                _ => false,
            };
            if !keep && !matches!(b.binding, Binding::Symbol(s) if Some(symbols[s].kind) == kind) {
                b.until = line;
            }
        }
    }

    /// `after` is the last line of the code that still sees what the name meant before.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        file: FileId,
        inside: SymId,
        name: &'a str,
        kind: Kind,
        line: Line,
        end: Line,
        after: Line,
        def: Def<'a>,
    ) -> SymId {
        if let Some(scope) = self.scopes.get(&inside)
            && let Some(old) = scope.names.get(name)
        {
            let same = old.iter().rev().find_map(|b| match b.binding {
                Binding::Symbol(s) if self.symbols[s].kind == kind => Some((s, b.until == LAST)),
                _ => None,
            });
            // A definition that is seen only in a block, as a helper in a test, is one of its own.
            let scoped = &self.world.files[file].module.scoped;
            let apart = |at: Line| scoped.iter().any(|(l, ..)| *l == at);
            let same = same.filter(|(id, _)| !apart(line) && !apart(self.symbols[*id].line));
            if let Some((id, still)) = same {
                self.symbols[id].defs.push(def);
                self.symbols[id].end = self.symbols[id].end.max(end);
                if !still {
                    self.bind(inside, name, Binding::Symbol(id), after);
                }
                return id;
            }
        }
        let parent = &self.symbols[inside];
        let qual = if parent.qual.is_empty() { name.to_string() } else { format!("{}.{name}", parent.qual) };
        let id = self.symbols.len();
        self.symbols.push(Symbol { file, qual, kind, line, end, parent: Some(inside), defs: vec![def] });
        self.bind(inside, name, Binding::Symbol(id), after);
        id
    }

    /// The database tables that a file defines. The code does not see them by name, so they are
    /// not bound. A table that the file creates again is the first one.
    fn tables(&mut self, file: FileId, module: SymId) {
        for table in &self.world.files[file].module.table_defs {
            let again = (module..self.symbols.len())
                .any(|s| self.symbols[s].kind == Kind::Table && self.symbols[s].file == file && self.symbols[s].qual.eq_ignore_ascii_case(&table.name));
            if again {
                continue;
            }
            let qual = table.name.clone();
            self.symbols.push(Symbol { file, qual, kind: Kind::Table, line: table.line, end: table.end, parent: Some(module), defs: vec![Def::Table] });
        }
        // A column is in its table, when the file defines it, or else at the top of the file, as
        // `ADD COLUMN` in a migration. A column that the file defines again is the first one.
        for column in &self.world.files[file].module.column_defs {
            let table = (module..self.symbols.len())
                .find(|&s| self.symbols[s].kind == Kind::Table && self.symbols[s].file == file && self.symbols[s].qual.eq_ignore_ascii_case(&column.table));
            let qual = format!("{}.{}", table.map_or(column.table.as_str(), |t| self.symbols[t].qual.as_str()), column.name);
            let again = (module..self.symbols.len()).any(|s| self.symbols[s].kind == Kind::Column && self.symbols[s].file == file && self.symbols[s].qual.eq_ignore_ascii_case(&qual));
            if again {
                continue;
            }
            let parent = Some(table.unwrap_or(module));
            self.symbols.push(Symbol { file, qual, kind: Kind::Column, line: column.line, end: column.line, parent, defs: vec![Def::Table] });
        }
    }

    fn bind(&mut self, inside: SymId, name: &'a str, binding: Binding<'a>, after: Line) {
        if let Some(scope) = self.scopes.get_mut(&inside) {
            scope.names.entry(name).or_default().push(Bound { binding, after, until: LAST, order: self.bound });
            self.bound += 1;
        }
    }

    pub fn symbol_of<T>(&self, def: &T) -> Option<SymId> {
        self.by_def.get(&address(def)).copied()
    }

    /// A method or a class inside a class, or inside another part of a C# partial class
    pub fn member(&self, class: SymId, name: &str) -> Option<SymId> {
        let own = |class: SymId| {
            self.scopes.get(&class)?.names.get(name)?.iter().rev().find_map(|b| match b.binding {
                Binding::Symbol(s) => Some(s),
                _ => None,
            })
        };
        own(class).or_else(|| self.parts_of(class).iter().find_map(|p| own(*p)))
    }

    pub fn file_at(&self, repo: RepoId, path: &str) -> Option<FileId> {
        self.trees[repo].files.get(path).copied()
    }

    /// The functions at the top level of a file
    pub fn functions_in(&self, file: FileId) -> impl Iterator<Item = SymId> + '_ {
        self.scopes[&self.modules[file]].names.values().flatten().filter_map(|b| match b.binding {
            Binding::Symbol(s) if self.symbols[s].kind == Kind::Function => Some(s),
            _ => None,
        })
    }

    /// What a dotted name written as text means, as in `patch("app.ships.sail")`
    pub fn dotted(&self, file: FileId, dotted: &str) -> Vec<Found> {
        if self.world.files[file].lang != Lang::Python {
            return Vec::new();
        }
        let parts: Vec<&str> = dotted.split('.').collect();
        for split in (1..parts.len()).rev() {
            let Where::Found(places) = self.module(file, 0, &parts[..split].join(".")) else { continue };
            let Some(Found { target: Target::File(module), likely, .. }) = places.first() else { continue };
            let mut found = self.lookup(*module, parts[split]);
            found.iter_mut().for_each(|f| f.likely |= likely);
            for name in &parts[split + 1..] {
                found = found
                    .into_iter()
                    .filter_map(|f| match f.target {
                        // An attribute that is no method still depends on its class.
                        Target::Symbol(s) if self.symbols[s].kind == Kind::Class => {
                            let target = Target::Symbol(self.member(s, name).unwrap_or(s));
                            Some(Found { target, ..f })
                        }
                        Target::Symbol(_) => Some(f),
                        _ => None,
                    })
                    .collect();
            }
            return found;
        }
        Vec::new()
    }

    /// A name that the language itself gives, such as `len` in Python or `Promise` in TypeScript
    pub fn is_builtin(&self, file: FileId, name: &str) -> bool {
        (self.world.files[file].lang.spec().builtin)(name)
    }

    // ---------- names ----------

    /// What a name at the top level of a file means, followed to where it is defined. This is what
    /// functions and other files see, when the whole file has run.
    pub fn lookup(&self, file: FileId, name: &str) -> Vec<Found> {
        self.lookup_in(file, name, None, false, &mut Vec::new())
    }

    /// Java and Kotlin: the class a type names, where a function of that name hides it, as the
    /// function `Ship` that `import a.internal.Ship` brings or that the file declares.
    pub fn lookup_class(&self, file: FileId, name: &str) -> Vec<Found> {
        let is_class = |f: &Found| matches!(f.target, Target::Symbol(s) if self.symbols[s].kind == Kind::Class);
        let scope = &self.scopes[&self.modules[file]];
        let mut out: Vec<Found> = Vec::new();
        for bound in scope.names.get(name).into_iter().flatten() {
            let found = match bound.binding {
                Binding::Symbol(s) => vec![Found { target: Target::Symbol(s), likely: false, steps: Vec::new() }],
                Binding::From { up, dotted, name, line } => {
                    with_step(self.from_import(file, up, dotted, name), Step { file, line, what: "imported here" })
                }
                _ => Vec::new(),
            };
            out.extend(found.into_iter().filter(is_class));
        }
        if out.is_empty() {
            for &(up, dotted, line) in &scope.stars {
                let found = with_step(self.from_import(file, up, dotted, name), Step { file, line, what: "passed on by import *" });
                out.extend(found.into_iter().filter(is_class));
                if !out.is_empty() {
                    break;
                }
            }
        }
        out
    }

    /// What another file gets when it imports the name. A TypeScript file gives only what it
    /// exports.
    pub fn lookup_exported(&self, file: FileId, name: &str) -> Vec<Found> {
        self.lookup_in(file, name, None, true, &mut Vec::new())
    }

    /// What the name means to code on this line, at the top level of the file
    pub fn lookup_at(&self, file: FileId, name: &str, line: Line) -> Vec<Found> {
        self.lookup_in(file, name, Some(line), false, &mut Vec::new())
    }

    /// `outside` is set when another file imports the name.
    fn lookup_in(
        &self,
        file: FileId,
        name: &str,
        at: Option<Line>,
        outside: bool,
        seen: &mut Vec<(FileId, String)>,
    ) -> Vec<Found> {
        let key = (file, name.to_string());
        if seen.contains(&key) {
            return Vec::new();
        }
        seen.push(key);
        // C++: every name of a file counts on every line, and the line says which namespaces the
        // code is in.
        let cpp = self.world.files[file].lang == Lang::Cpp;
        let cpp_line = if cpp { at } else { None };
        let at = if cpp { None } else { at };
        // PHP: `\A.B.Ship`, a name written in full from the root
        if let Some(full) = name.strip_prefix('\\')
            && self.world.files[file].lang == Lang::Php
        {
            let (space, last) = full.rsplit_once('.').unwrap_or(("", full));
            let found = self.space_member(file, space, last);
            if !found.is_empty() {
                return found;
            }
            let target = match self.space_names.contains(full) {
                true => Target::Space(full.to_string()),
                false => Target::Outside(full.to_string()),
            };
            return vec![Found { target, likely: false, steps: Vec::new() }];
        }
        let scope = &self.scopes[&self.modules[file]];
        let mut out: Vec<Found> = Vec::new();
        let module = &self.world.files[file].module;
        let hidden = outside && module.exports.as_ref().is_some_and(|e| !e.contains(name));
        let all = if hidden { &[][..] } else { scope.names.get(name).map_or(&[][..], Vec::as_slice) };
        let mut now: Vec<&Bound> = all.iter().filter(|b| at.is_some_and(|line| b.after < line && line <= b.until)).collect();
        if now.is_empty() {
            now = all.iter().filter(|b| b.until == LAST).collect();
        }
        for bound in now.into_iter().rev() {
            let found = match bound.binding {
                Binding::Symbol(s) => vec![Found { target: Target::Symbol(s), likely: false, steps: Vec::new() }],
                Binding::From { up, dotted, name, line } => {
                    let step = Step { file, line, what: "imported here" };
                    with_step(self.from_import_in(file, up, dotted, name, seen), step)
                }
                Binding::Import { dotted, line } => {
                    let step = Step { file, line, what: "imported here" };
                    with_step(self.module(file, 0, dotted), step)
                }
                Binding::Loose => Vec::new(),
            };
            for one in found {
                if !out.iter().any(|o| o.target == one.target) {
                    out.push(one);
                }
            }
        }
        let lang = self.world.files[file].lang;
        let quiet = (lang.spec().hides)(name, outside);
        // An import of everything that passes its names on does so where the others do not.
        let passes = |(up, ..): &&(usize, &str, Line)| !quiet || *up == PASSES_ON;
        if out.is_empty() && (hidden || !scope.names.contains_key(name)) && scope.stars.iter().any(|s| passes(&s)) {
            let stars = match cpp {
                true => self.cpp_stars(file, &scope.stars, cpp_line, outside),
                false => scope.stars.clone(),
            };
            for &(up, dotted, line) in stars.iter().filter(passes) {
                let step = Step { file, line, what: "passed on by import *" };
                let found = with_step(self.from_import_in(file, up, dotted, name, seen), step);
                out.extend(found.into_iter().filter(|f| !matches!(f.target, Target::Outside(_))));
                if !out.is_empty() {
                    break;
                }
            }
        }
        // Rust: the name of a crate
        if out.is_empty() && lang == Lang::Rust && !outside && !scope.names.contains_key(name)
            && let Some(roots) = self.rust_crate(file, name)
        {
            out = roots;
        }
        if out.is_empty() && lang.spec().spaces && !outside {
            out = self.space_member(file, "", name);
            if out.is_empty()
                && let Some(space) = self.space_named(file, name)
            {
                out.push(Found { target: space, likely: false, steps: Vec::new() });
            }
            // `[Route]` means the class `RouteAttribute`.
            if out.is_empty() && lang == Lang::CSharp && !name.ends_with("Attribute") && !name.contains('`') && name.starts_with(char::is_uppercase) {
                out = self.lookup_in(file, &format!("{name}Attribute"), at, outside, seen)
                    .into_iter()
                    .filter(|f| matches!(f.target, Target::Symbol(s) if self.symbols[s].kind == Kind::Class))
                    .collect();
            }
        }
        // C: a header that this lookup has read once, through one `#include`, gives nothing more
        // through another.
        if !lang.spec().includes {
            seen.pop();
        }
        // `try: from a import f` and `except: from b import f`: it can be either.
        let known = out.iter().filter(|f| !matches!(f.target, Target::Outside(_))).count();
        if known > 1 {
            out.iter_mut().for_each(|f| f.likely = true);
        }
        out
    }

    /// What `from dotted import name` gives.
    pub fn from_import(&self, file: FileId, up: usize, dotted: &str, name: &str) -> Where {
        self.from_import_in(file, up, dotted, name, &mut Vec::new())
    }

    fn from_import_in(&self, file: FileId, up: usize, dotted: &str, name: &str, seen: &mut Vec<(FileId, String)>) -> Where {
        let places = match self.module(file, up, dotted) {
            Where::Found(places) => places,
            missing => return missing,
        };
        let mut out = Vec::new();
        for place in places {
            let inner = match &place.target {
                Target::File(f) => {
                    // A part of a Dart library sees all that the library sees.
                    let outside = *f != file && up != SHARES_SCOPE;
                    let mut found = self.lookup_in(*f, name, None, outside, seen);
                    // A type that only the `.d.ts` file beside JavaScript code describes
                    if found.is_empty()
                        && let Some(twin) = self.described_in(*f)
                    {
                        found = self.lookup_in(twin, name, None, true, seen);
                    }
                    if found.is_empty() {
                        found = self.submodule(&place.target, name);
                    }
                    // A file that a tool writes from a contract, of which the repository keeps only a
                    // part: the name is one of the client all the same.
                    if found.is_empty()
                        && name != "default"
                        && let Some(Where::Found(made)) = self.made(self.world.files[*f].repo, &self.world.files[*f].path)
                    {
                        found = made
                            .into_iter()
                            .filter_map(|m| match m.target {
                                Target::Outside(client) if client.starts_with(crate::clients::MADE) => {
                                    Some(Found { target: Target::Outside(format!("{client}.{name}")), ..m })
                                }
                                _ => None,
                            })
                            .collect();
                    }
                    found
                }
                Target::Dir(..) => self.submodule(&place.target, name),
                Target::Space(space) => {
                    let mut found = self.space_member(file, space, name);
                    let inner = format!("{space}.{name}");
                    if found.is_empty() && self.space_names.contains(&inner) {
                        found.push(Found { target: Target::Space(inner.clone()), likely: false, steps: Vec::new() });
                    }
                    // A namespace that outside packages also fill, as `Microsoft.Extensions.DependencyInjection`
                    if found.is_empty() {
                        let plain = inner.split('`').next().unwrap_or(&inner).to_string();
                        found.push(Found { target: Target::Outside(plain), likely: false, steps: Vec::new() });
                    }
                    found
                }
                // `using static A.Guard;`: the static members of a class
                Target::Symbol(class) if self.symbols[*class].kind == Kind::Class => {
                    self.member(*class, name).map(|m| Found { target: Target::Symbol(m), likely: false, steps: Vec::new() }).into_iter().collect()
                }
                Target::Outside(module) => {
                    let target = Target::Outside(format!("{module}.{name}"));
                    vec![Found { target, likely: false, steps: Vec::new() }]
                }
                Target::Symbol(_) => Vec::new(),
            };
            // `import ship from "./ship"` of a file with no default export gives the whole file, as
            // `module.exports` does. So does a Lua file that returns no name of its own.
            let inner = match (&place.target, inner.is_empty() && name == "default") {
                (Target::File(f), true) if gives_one_value(self.world.files[*f].lang) => {
                    vec![Found { target: place.target.clone(), likely: false, steps: Vec::new() }]
                }
                _ => inner,
            };
            for mut found in inner {
                found.likely |= place.likely;
                found.steps.splice(0..0, place.steps.iter().cloned());
                out.push(found);
            }
        }
        if !out.is_empty() {
            return Where::Found(out);
        }
        // Only a folder has this name. The code most likely means an outside package.
        if up == 0 && matches!(self.module(file, 0, dotted), Where::Found(p) if p.iter().all(|f| matches!(f.target, Target::Dir(..)))) {
            let target = Target::Outside(format!("{dotted}.{name}"));
            return Where::Found(vec![Found { target, likely: true, steps: Vec::new() }]);
        }
        Where::Missing("the module has no such name")
    }

    /// The file or folder `name` inside a package
    pub fn submodule(&self, package: &Target, name: &str) -> Vec<Found> {
        if let Target::File(f) = package
            && self.world.files[*f].lang == Lang::Rust
        {
            let child = self.rust_children.get(&(*f, name.to_string())).copied().or_else(|| self.child_by_custom(*f, name));
            return child.map(|c| Found { target: Target::File(c), likely: false, steps: Vec::new() }).into_iter().collect();
        }
        let (repo, dir) = match package {
            Target::File(f) if self.world.files[*f].is_package() => {
                (self.world.files[*f].repo, self.world.files[*f].dir().to_string())
            }
            Target::Dir(repo, dir) => (*repo, dir.clone()),
            _ => return Vec::new(),
        };
        let target = self.at(repo, &join(&dir, name));
        target.into_iter().map(|target| Found { target, likely: false, steps: Vec::new() }).collect()
    }

    /// The module at a path without `.py`
    fn at(&self, repo: RepoId, path: &str) -> Option<Target> {
        let tree = &self.trees[repo];
        let file = tree.files.get(&join(path, "__init__.py")).or_else(|| tree.files.get(&format!("{path}.py")));
        match file {
            Some(f) => Some(Target::File(*f)),
            None if tree.dirs.contains(path) || path.is_empty() => Some(Target::Dir(repo, path.to_string())),
            None => None,
        }
    }

    // ---------- modules ----------

    /// The module that `dotted` means in this file. `up` is the number of leading dots.
    pub fn module(&self, file: FileId, up: usize, dotted: &str) -> Where {
        let from = &self.world.files[file];
        let spec = from.lang.spec();
        match spec.modules {
            Modules::Script => return self.script_module(file, dotted),
            Modules::Dart => return self.dart_module(file, dotted),
            Modules::Lua => return self.lua_module(file, dotted),
            Modules::Crate => return self.rust_module(file, dotted),
            // C++ names its namespaces as imports too.
            Modules::Include if !spec.spaces || up != crate::lang::c::SPACE && up != crate::lang::c::OWN => return self.c_include(file, dotted),
            _ if spec.spaces => return self.space_module(file, dotted),
            _ => {}
        }
        if up > 0 {
            let mut dir: Vec<&str> = from.dir().split('/').filter(|d| !d.is_empty()).collect();
            if up - 1 > dir.len() {
                return Where::Missing("the dots go above the repository");
            }
            dir.truncate(dir.len() + 1 - up);
            dir.extend(dotted.split('.').filter(|d| !d.is_empty()));
            return match self.at(from.repo, &dir.join("/")) {
                Some(target) => Where::Found(vec![Found { target, likely: false, steps: Vec::new() }]),
                None => Where::Missing("no such module in this repository"),
            };
        }
        // `import redis` in a file named `redis.py` never means that file.
        let own = format!("{}.py", join(from.dir(), dotted)) == from.path;
        if own {
            return self.find_module(from.repo, from.dir(), dotted, true);
        }
        let key = (from.repo, from.dir().to_string(), dotted.to_string());
        if let Some(known) = self.places.borrow().get(&key) {
            return (**known).clone();
        }
        let place = self.find_module(from.repo, from.dir(), dotted, false);
        self.places.borrow_mut().insert(key, Rc::new(place.clone()));
        place
    }

    /// `not_here` leaves out the folder of the file itself.
    fn find_module(&self, repo: RepoId, dir: &str, dotted: &str, not_here: bool) -> Where {
        let outside = || {
            let target = Target::Outside(dotted.to_string());
            Where::Found(vec![Found { target, likely: false, steps: Vec::new() }])
        };
        let found = |target, likely| Where::Found(vec![Found { target, likely, steps: Vec::new() }]);
        let top = dotted.split('.').next().unwrap_or(dotted);
        if self.stdlib.contains(top) {
            return outside();
        }
        let path = dotted.replace('.', "/");
        let tree = &self.trees[repo];
        let starts: Vec<&String> =
            tree.starts.get(top).into_iter().flatten().filter(|s| !(not_here && s.as_str() == dir)).collect();
        let is_package = |dir: &str| tree.files.contains_key(&join(dir, "__init__.py"));
        let above = |start: &str| start.is_empty() || dir == start || dir.starts_with(&format!("{start}/"));
        let hits: Vec<(&str, Target)> =
            starts.iter().filter_map(|s| Some((s.as_str(), self.at(repo, &join(s, &path))?))).collect();

        // The nearest folder above this file
        let nearest = |files_only: bool, in_package: bool| {
            hits.iter()
                .filter(|(s, t)| above(s) && (!files_only || matches!(t, Target::File(_))) && is_package(s) == in_package)
                .max_by_key(|(s, _)| s.len())
        };
        if let Some((_, target)) = nearest(true, false).or_else(|| nearest(false, false)) {
            if matches!(target, Target::Dir(..)) && self.is_needed(repo, top) {
                return outside();
            }
            return found(target.clone(), false);
        }
        // A folder that is itself a package is only a starting point for a script inside it. So a
        // package that the repository asks for comes first.
        let shared = self.shared(repo, top, &path);
        let asked_for = matches!(&shared, Some(Where::Found(found)) if found.iter().all(|f| !f.likely));
        if !asked_for
            && !self.is_needed(repo, top)
            && let Some((_, target)) = nearest(true, true)
        {
            return found(target.clone(), true);
        }
        let elsewhere: Vec<&(&str, Target)> =
            hits.iter().filter(|(s, t)| matches!(t, Target::File(_)) && !is_package(s)).collect();
        if shared.is_none() && !self.is_needed(repo, top) {
            match elsewhere[..] {
                [(_, target)] => return found(target.clone(), false),
                [] => {}
                _ => return Where::Missing("several modules have this name"),
            }
        }
        if let Some(shared) = shared {
            return shared;
        }
        if starts.iter().any(|s| above(s) && !is_package(s)) && !self.is_needed(repo, top) {
            return Where::Missing("no such module in this repository");
        }
        outside()
    }

    /// The name is written in `requirements.txt` as an outside package.
    fn is_needed(&self, repo: RepoId, top: &str) -> bool {
        self.world.repos[repo].needs.contains(&top.to_lowercase().replace('_', "-"))
    }

    /// A module of a package that another repository offers
    fn shared(&self, repo: RepoId, top: &str, path: &str) -> Option<Where> {
        let offers: Vec<_> = self
            .world
            .repos
            .iter()
            .enumerate()
            .filter(|(id, _)| *id != repo)
            .flat_map(|(id, r)| r.offers.iter().filter(|o| o.package == top).map(move |o| (id, o)))
            .collect();
        let needs = &self.world.repos[repo].needs;
        let listed: Vec<_> =
            offers.iter().filter(|(_, o)| o.listed_as.as_ref().is_some_and(|n| needs.contains(n))).collect();
        let (owner, offer, likely) = match (&listed[..], &offers[..]) {
            ([], []) => return None,
            ([(id, offer)], _) => (*id, *offer, false),
            ([], [(id, offer)]) => (*id, *offer, true),
            _ => return Some(Where::Missing("several repositories offer this package")),
        };
        Some(match self.at(owner, &join(&offer.dir, path)) {
            Some(target) => Where::Found(vec![Found { target, likely, steps: Vec::new() }]),
            None => Where::Missing("the shared package has no such module"),
        })
    }
}

// ---------- TypeScript and JavaScript modules ----------

impl Names<'_> {
    /// The file that `import ... from "spec"` means in a TypeScript or JavaScript file
    fn script_module(&self, file: FileId, spec: &str) -> Where {
        let from = &self.world.files[file];
        let found = |target, likely| Where::Found(vec![Found { target, likely, steps: Vec::new() }]);
        let outside = || found(Target::Outside(spec.to_string()), false);
        if spec.is_empty() {
            return found(Target::File(file), false);
        }
        let key = (from.repo, from.dir().to_string(), format!("\0{spec}"));
        if let Some(known) = self.places.borrow().get(&key) {
            return (**known).clone();
        }
        let place = self.find_script(file, spec).unwrap_or_else(outside);
        self.places.borrow_mut().insert(key, Rc::new(place.clone()));
        place
    }

    fn find_script(&self, file: FileId, spec: &str) -> Option<Where> {
        let from = &self.world.files[file];
        let repo = from.repo;
        let scripts = &self.scripts[repo];
        let file_at = |path: &str| -> Option<Target> {
            let hit = script_at(path, scripts).or_else(|| {
                // `./ship.js` in TypeScript means `./ship.ts`.
                let (base, ending) = path.rsplit_once('.')?;
                matches!(ending, "js" | "jsx" | "mjs" | "cjs").then(|| script_at(base, scripts))?
            })?;
            self.file_at(repo, &hit).map(Target::File)
        };
        let found = |target| Some(Where::Found(vec![Found { target, likely: false, steps: Vec::new() }]));
        let bare = spec.strip_prefix("node:").unwrap_or(spec);
        if spec.starts_with("node:") || self.node_modules.contains(bare.split('/').next().unwrap_or(bare)) {
            return None;
        }
        if spec.starts_with('.') || spec.starts_with('/') {
            let path = clean(&join(from.dir(), spec));
            if let Some(target) = file_at(&path) {
                return found(target);
            }
            if let Some(made) = self.made(repo, &path) {
                return Some(made);
            }
            // A style sheet, a picture or data
            let is_asset = spec.rsplit('/').next().is_some_and(|n| n.contains('.') && Lang::of(n).is_none());
            return Some(match is_asset {
                true => {
                    Where::Found(vec![Found { target: Target::Outside(spec.into()), likely: false, steps: Vec::new() }])
                }
                false => Where::Missing("no such file in this repository"),
            });
        }
        // `paths` in the nearest `tsconfig.json` above the file
        let aliases = &self.world.repos[repo].aliases;
        let above = |dir: &str| dir.is_empty() || from.path.starts_with(&format!("{dir}/"));
        if let Some(nearest) = aliases.iter().find(|a| above(&a.dir)).map(|a| a.dir.as_str()) {
            let mut matching: Vec<(&crate::world::Alias, &str)> = aliases
                .iter()
                .filter(|a| a.dir == nearest)
                .filter_map(|a| Some((a, matches_pattern(&a.pattern, spec)?)))
                .collect();
            matching.sort_by_key(|(a, _)| std::cmp::Reverse(a.pattern.find('*').unwrap_or(a.pattern.len())));
            for (alias, rest) in &matching {
                for target in &alias.targets {
                    if let Some(hit) = file_at(&target.replacen('*', rest, 1)) {
                        return found(hit);
                    }
                }
            }
            for (alias, rest) in &matching {
                if let Some(made) = alias.targets.iter().find_map(|t| self.made(repo, &t.replacen('*', rest, 1))) {
                    return Some(made);
                }
            }
        }
        self.package(file, spec)
    }

    /// A file that a tool writes from a contract when the code is built, as orval's client. The names
    /// that it gives are known by the client they come from.
    fn made(&self, repo: RepoId, path: &str) -> Option<Where> {
        let path = match path.rsplit_once('.') {
            Some((base, "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts")) => base,
            _ => path,
        };
        let clients = &self.world.repos[repo].clients;
        // The client that writes the most of the path, when several write into the same folder
        let (at, client) = clients.iter().enumerate().filter_map(|(at, c)| Some((c.writes_at(path)?, at, c))).max_by_key(|(len, ..)| *len).map(|(_, at, c)| (at, c))?;
        let target = match client.writes {
            crate::clients::Writes::Other => Target::Outside(path.to_string()),
            _ => Target::Outside(format!("{}{repo}:{at}", crate::clients::MADE)),
        };
        Some(Where::Found(vec![Found { target, likely: false, steps: Vec::new() }]))
    }

    /// A module of an npm package that one of the repositories holds
    fn package(&self, file: FileId, spec: &str) -> Option<Where> {
        let from = &self.world.files[file];
        let parts: Vec<&str> = spec.splitn(if spec.starts_with('@') { 3 } else { 2 }, '/').collect();
        let (name, sub) = match &parts[..] {
            [scope, name, sub] if spec.starts_with('@') => (format!("{scope}/{name}"), *sub),
            [scope, name] if spec.starts_with('@') => (format!("{scope}/{name}"), ""),
            [name, sub] => (name.to_string(), *sub),
            _ => (spec.to_string(), ""),
        };
        let offers: Vec<(RepoId, &crate::world::Package)> = self
            .world
            .repos
            .iter()
            .enumerate()
            .flat_map(|(id, r)| r.packages.iter().filter(|p| p.name == name).map(move |p| (id, p)))
            .collect();
        // A package of the same repository, as in a workspace, comes first.
        let own: Vec<_> = offers.iter().filter(|(r, _)| *r == from.repo).collect();
        let (repo, package, likely) = match (&own[..], &offers[..]) {
            ([(r, p)], _) => (*r, *p, false),
            ([], []) => return None,
            ([], [(r, p)]) => (*r, *p, !self.asks_for(file, &name)),
            ([], _) => {
                let asked: Vec<_> = offers.iter().filter(|_| self.asks_for(file, &name)).collect();
                match &asked[..] {
                    [(r, p)] => (*r, *p, false),
                    _ => return Some(Where::Missing("several repositories offer this package")),
                }
            }
            _ => return Some(Where::Missing("several packages have this name")),
        };
        let scripts = &self.scripts[repo];
        let path = if sub.is_empty() {
            package.entry.clone()
        } else {
            let sub = sub.trim_end_matches(".js");
            let mut tried = vec![join(&package.dir, sub), join(&package.dir, &format!("src/{sub}"))];
            for built in ["dist/", "lib/", "build/", "out/"] {
                if let Some(rest) = sub.strip_prefix(built) {
                    tried.push(join(&package.dir, &format!("src/{rest}")));
                    tried.push(join(&package.dir, rest));
                }
            }
            tried.iter().find_map(|p| script_at(p, scripts))
        };
        let target = path.and_then(|p| self.file_at(repo, &p)).map(Target::File);
        Some(match target {
            Some(target) => Where::Found(vec![Found { target, likely, steps: Vec::new() }]),
            None => Where::Missing("the package has no such module in the code"),
        })
    }

    /// C#: the namespace of a `using`, or the class of a `using static`
    fn space_module(&self, file: FileId, dotted: &str) -> Where {
        let found = |target| Where::Found(vec![Found { target, likely: false, steps: Vec::new() }]);
        if let Some((space, class)) = dotted.split_once('\u{0}') {
            // Elixir: `\0Wharf.Ship`, a module named in full
            if class.contains('.') {
                let whole = self.space_member(file, space, class);
                if !whole.is_empty() {
                    return Where::Found(whole);
                }
            }
            // Java: `a.b\0Outer.Inner`, a class inside a class
            let mut path = class.split('.');
            let mut classes = self.space_member(file, space, path.next().unwrap_or(""));
            for inner in path {
                classes = classes
                    .into_iter()
                    .filter_map(|f| match f.target {
                        Target::Symbol(c) => self.member(c, inner).map(|m| Found { target: Target::Symbol(m), ..f }),
                        _ => None,
                    })
                    .collect();
            }
            return match classes.is_empty() {
                true => found(Target::Outside(format!("{space}.{class}"))),
                false => Where::Found(classes),
            };
        }
        match self.space_names.contains(dotted) {
            true => found(Target::Space(dotted.to_string())),
            false => found(Target::Outside(dotted.to_string())),
        }
    }

    /// The `.d.ts` file that describes the types of a JavaScript file
    fn described_in(&self, file: FileId) -> Option<FileId> {
        let f = &self.world.files[file];
        let (base, ending) = f.path.rsplit_once('.')?;
        let twin = match ending {
            "js" => format!("{base}.d.ts"),
            "mjs" => format!("{base}.d.mts"),
            "cjs" => format!("{base}.d.cts"),
            _ => return None,
        };
        self.file_at(f.repo, &twin)
    }

    /// The nearest `package.json` above the file asks for the package.
    fn asks_for(&self, file: FileId, name: &str) -> bool {
        let from = &self.world.files[file];
        let above = |dir: &str| dir.is_empty() || from.path.starts_with(&format!("{dir}/"));
        let nearest =
            self.world.repos[from.repo].npm_needs.iter().filter(|(d, _)| above(d)).max_by_key(|(d, _)| d.len());
        nearest.is_some_and(|(_, needs)| needs.contains(name))
    }
}

// ---------- Dart libraries ----------

impl Names<'_> {
    /// The file that `import "uri"` means in a Dart file
    fn dart_module(&self, file: FileId, uri: &str) -> Where {
        let from = &self.world.files[file];
        let key = (from.repo, from.dir().to_string(), format!("\u{1}{uri}"));
        if let Some(known) = self.places.borrow().get(&key) {
            return (**known).clone();
        }
        let place = self.find_dart(file, uri);
        self.places.borrow_mut().insert(key, Rc::new(place.clone()));
        place
    }

    fn find_dart(&self, file: FileId, uri: &str) -> Where {
        let from = &self.world.files[file];
        let found = |target, likely| Where::Found(vec![Found { target, likely, steps: Vec::new() }]);
        let outside = || found(Target::Outside(uri.to_string()), false);
        let Some(rest) = uri.strip_prefix("package:") else {
            // `dart:async`, or an address on the web
            if uri.split('/').next().is_some_and(|scheme| scheme.contains(':')) {
                return outside();
            }
            return match self.file_at(from.repo, &clean(&join(from.dir(), uri))) {
                Some(f) => found(Target::File(f), false),
                None => Where::Missing("no such file in this repository"),
            };
        };
        let (name, path) = rest.split_once('/').unwrap_or((rest, ""));
        let offers: Vec<(RepoId, &crate::world::DartPackage)> = self
            .world
            .repos
            .iter()
            .enumerate()
            .flat_map(|(id, r)| r.dart_packages.iter().filter(|p| p.name == name).map(move |p| (id, p)))
            .collect();
        // A package of the same repository, as in a workspace, comes first.
        let own: Vec<_> = offers.iter().filter(|(r, _)| *r == from.repo).collect();
        let (repo, package, likely) = match (&own[..], &offers[..]) {
            ([(r, p)], _) => (*r, *p, false),
            ([], []) => return outside(),
            ([], [(r, p)]) => (*r, *p, !self.dart_asks_for(file, name)),
            ([], _) => return Where::Missing("several repositories offer this package"),
            _ => return Where::Missing("several packages have this name"),
        };
        match self.file_at(repo, &join(&package.dir, &format!("lib/{path}"))) {
            Some(f) => found(Target::File(f), likely),
            None => Where::Missing("the package has no such file"),
        }
    }

    /// The nearest `pubspec.yaml` above the file asks for the package.
    fn dart_asks_for(&self, file: FileId, name: &str) -> bool {
        let from = &self.world.files[file];
        let above = |dir: &str| dir.is_empty() || from.path.starts_with(&format!("{dir}/"));
        let packages = &self.world.repos[from.repo].dart_packages;
        let nearest = packages.iter().filter(|p| above(&p.dir)).max_by_key(|p| p.dir.len());
        nearest.is_some_and(|p| p.needs.contains(name))
    }
}

/// What `*` stands for when `spec` matches a `paths` pattern such as `@app/*`
fn matches_pattern<'s>(pattern: &str, spec: &'s str) -> Option<&'s str> {
    match pattern.split_once('*') {
        None => (pattern == spec).then_some(""),
        Some((start, end)) => {
            let rest = spec.strip_prefix(start)?.strip_suffix(end)?;
            Some(rest)
        }
    }
}

/// The expressions of a statement itself, not of the statements inside it
fn statement_exprs(stmt: &Stmt) -> Vec<&Expr> {
    match stmt {
        Stmt::Expr(e) | Stmt::Return(Some(e), _) | Stmt::Change(_, e) => vec![e],
        Stmt::Assign { value: Some(v), .. } => vec![v],
        Stmt::Raise(all) | Stmt::Delete(all) => all.iter().collect(),
        Stmt::If { test, .. } | Stmt::While { test, .. } => vec![test],
        Stmt::For { over, .. } => vec![over],
        Stmt::With { items, .. } => items.iter().map(|(v, _)| v).collect(),
        Stmt::Match { subject, .. } => vec![subject],
        Stmt::Function(f) => f.decorators.iter().chain(f.params.iter().filter_map(|p| p.default.as_ref())).collect(),
        Stmt::Class(c) => c.decorators.iter().chain(c.bases.iter().map(|b| &b.value)).collect(),
        _ => Vec::new(),
    }
}

/// The functions written inside an expression, not inside those functions
fn inline_functions(e: &Expr) -> Vec<&Function> {
    match &e.kind {
        ExprKind::Func(f) => vec![f],
        _ => e.parts().into_iter().flat_map(inline_functions).collect(),
    }
}

fn with_step(place: Where, step: Step) -> Vec<Found> {
    let Where::Found(mut found) = place else { return Vec::new() };
    for f in &mut found {
        f.steps.insert(0, step.clone());
    }
    found
}

/// Every plain name that an assignment sets
pub fn target_names(target: &Expr) -> Vec<(&str, Line)> {
    match &target.kind {
        ExprKind::Name(n) => vec![(n, target.line)],
        ExprKind::Tuple(items) | ExprKind::List(items) | ExprKind::Other(items) => {
            items.iter().flat_map(target_names).collect()
        }
        // `const { a, b: c } = x` in TypeScript
        ExprKind::Dict(pairs) => pairs.iter().flat_map(|(_, v)| target_names(v)).collect(),
        _ => Vec::new(),
    }
}

/// The parameter that a method gets its object in: `self` in Python, `this` in the others. None for
/// a static method.
fn object_param(f: &Function) -> Option<&str> {
    let named = |d: &Expr, n: &str| matches!(&d.kind, ExprKind::Name(x) if x == n);
    if f.decorators.iter().any(|d| named(d, "staticmethod") || named(d, "classmethod") || named(d, "extension")) {
        return None;
    }
    f.params.first().filter(|p| !p.spread).map(|p| p.name.as_str())
}

/// PowerBuilder: `tabpage_1 tabpage_1` inside a control names the control's class.
pub fn is_control(value: Option<&Expr>) -> bool {
    matches!(value, Some(Expr { kind: ExprKind::Cast(inner, _), .. }) if matches!(&inner.kind, ExprKind::Other(parts) if parts.is_empty()))
}
