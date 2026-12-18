//! Every language CodeZen reads. Each one lives in its own folder and describes itself in a
//! [`Spec`]: which files are its own, how to read one, and how its code finds what it uses.
//!
//! To add a language, make its folder with a `mod.rs` that holds its `SPEC`, then add it to the
//! `mod` lines and to `languages!` below. `CONTRIBUTING.md` walks through it.

use crate::facts::Module;
use anyhow::Result;
use std::path::Path;

/// A tree-sitter grammar from its crate, as `grammar!(tree_sitter_lua)`, or one language of a
/// crate that holds several, as `grammar!(tree_sitter_ocaml, LANGUAGE_OCAML)`
macro_rules! grammar {
    ($krate:ident) => {
        || tree_sitter::Language::new($krate::LANGUAGE)
    };
    ($krate:ident, $lang:ident) => {
        || tree_sitter::Language::new($krate::$lang)
    };
}

pub mod shallow;

pub mod bash;
pub mod c;
pub mod csharp;
pub mod dart;
pub mod elixir;
pub mod elm;
pub mod erlang;
pub mod fsharp;
pub mod golang;
pub mod groovy;
pub mod haskell;
pub mod java;
pub mod julia;
pub mod kotlin;
pub mod lua;
pub mod objc;
pub mod ocaml;
pub mod php;
pub mod powerbuilder;
pub mod powershell;
pub mod python;
pub mod r;
pub mod ruby;
pub mod rust;
pub mod scala;
pub mod sql;
pub mod swift;
pub mod typescript;
pub mod zig;

macro_rules! languages {
    ($($lang:ident => $spec:path),* $(,)?) => {
        /// A language that CodeZen reads
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Lang {
            $($lang),*
        }

        impl Lang {
            /// Every language, in the order in which they claim a file
            pub const ALL: &[Lang] = &[$(Lang::$lang),*];

            /// What the language is and does
            pub fn spec(self) -> &'static Spec {
                match self {
                    $(Lang::$lang => &$spec),*
                }
            }
        }
    };
}

// The first language that claims a file reads it.
languages! {
    Python => python::SPEC,
    TypeScript => typescript::SPEC,
    CSharp => csharp::SPEC,
    Java => java::SPEC,
    Php => php::SPEC,
    Apex => java::APEX,
    Go => golang::SPEC,
    Kotlin => kotlin::SPEC,
    Rust => rust::SPEC,
    Ruby => ruby::SPEC,
    C => c::SPEC,
    Sql => sql::SPEC,
    Cpp => c::CPP,
    PowerBuilder => powerbuilder::SPEC,
    Swift => swift::SPEC,
    Scala => scala::SPEC,
    Lua => lua::SPEC,
    Elixir => elixir::SPEC,
    Haskell => haskell::SPEC,
    OCaml => ocaml::SPEC,
    Bash => bash::SPEC,
    R => r::SPEC,
    PowerShell => powershell::SPEC,
    Dart => dart::SPEC,
    Zig => zig::SPEC,
    Erlang => erlang::SPEC,
    Elm => elm::SPEC,
    Groovy => groovy::SPEC,
    Julia => julia::SPEC,
    ObjC => objc::SPEC,
    FSharp => fsharp::SPEC,
}

/// What a language is and how CodeZen treats its code. Each language's folder holds one, and
/// leaves out with `..Spec::DEFAULT` what does not apply to it.
pub struct Spec {
    /// The language's name, as people write it
    pub name: &'static str,
    /// Whether a file of this name, as `ship.py`, is in the language. A file with no `.` in its
    /// name is in none.
    pub claims: fn(name: &str) -> bool,
    /// A file of the language to leave out, as one that a tool wrote, by its path in the
    /// repository and on the disk
    pub skip: fn(path: &str, file: &Path) -> bool,
    /// Reads one file into the facts that the linker links: one module, or more when a file
    /// holds modules inside it, as Rust's `mod a { }`, each with its path in the file
    pub read: fn(source: &str, cx: &Context) -> Result<Vec<(String, Module)>>,
    /// How a comment starts, with the spaces around it, for the marks of the test worlds
    pub mark: &'static str,
    /// SQL in the strings of the code is read, as `"SELECT name FROM ships"`
    pub finds_sql: bool,
    /// A name that the language itself gives, as `len` in Python
    pub builtin: fn(name: &str) -> bool,
    /// What an import of everything, as `from a import *`, does not pass on: `outside` when the
    /// name is looked up from another file than the one with the import
    pub hides: fn(name: &str, outside: bool) -> bool,
    /// For a language read at the shallow depth: its grammar, its query and how it links
    pub shallow: Option<&'static shallow::Spec>,
}

impl Spec {
    /// What a language does when its folder says nothing else
    pub const DEFAULT: Spec = Spec {
        name: "",
        claims: |_| false,
        skip: |_, _| false,
        read: |_, _| Ok(Vec::new()),
        mark: "  // ",
        finds_sql: true,
        builtin: |_| false,
        hides: |_, _| false,
        shallow: None,
    };

    /// A language read at the shallow depth, which follows no import of everything
    pub const SHALLOW: Spec = Spec { skip: |_, file| large(file), finds_sql: false, hides: |_, _| true, ..Spec::DEFAULT };
}

impl Lang {
    /// The language of a file, by its name
    pub fn of(path: &str) -> Option<Lang> {
        let name = path.rsplit('/').next().unwrap_or(path);
        if !name.contains('.') {
            return None;
        }
        Lang::ALL.iter().copied().find(|l| (l.spec().claims)(name))
    }

    /// Whether code is found by namespace, as in C#, Java, PHP, Apex and Go, and not by file
    pub fn has_spaces(self) -> bool {
        matches!(self, Lang::CSharp | Lang::Java | Lang::Php | Lang::Apex | Lang::Go | Lang::PowerBuilder | Lang::Kotlin | Lang::Cpp)
    }

    /// Java, Apex and Kotlin, whose types and lists are Java's
    pub fn is_jvm(self) -> bool {
        matches!(self, Lang::Java | Lang::Apex | Lang::Kotlin)
    }

    /// Java and Apex, which share a reader and most rules
    pub fn is_java_like(self) -> bool {
        matches!(self, Lang::Java | Lang::Apex)
    }
}

/// What a reader gets besides the text of the file
pub struct Context<'a> {
    /// The file's path in its repository
    pub path: &'a str,
    /// The repository's name
    pub repo: &'a str,
    /// Go: the folder and module path of each `go.mod` of the repository
    pub go_mods: &'a [(String, String)],
    /// C and C++: the macros of all the code
    pub macros: &'a c::Macros,
    /// Apex: how the code of all repositories writes each name
    pub apex: &'a java::Spellings,
}

/// The one module that a file is
pub fn one(module: Result<Module>) -> Result<Vec<(String, Module)>> {
    module.map(|m| vec![(String::new(), m)])
}

/// A larger script is made by a tool, such as a bundle, or is data, as an SQL dump.
pub const LARGEST_SCRIPT: u64 = 1 << 20;

/// Whether a file is larger than any script that people write
pub fn large(file: &Path) -> bool {
    file.metadata().is_ok_and(|m| m.len() > LARGEST_SCRIPT)
}

/// Whether a file's name ends with one of `exts`, as `.rb`
pub fn ends(name: &str, exts: &[&str]) -> bool {
    exts.iter().any(|e| name.ends_with(e))
}
