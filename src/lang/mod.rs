//! Every language CodeMozo reads. Each one lives in its own folder and describes itself in a
//! [`Spec`]: which files are its own, how to read one, and how its code finds what it uses.
//!
//! To add a language, make its folder with a `mod.rs` that holds its `SPEC`, then add it to the
//! `mod` lines and to `languages!` below. `CONTRIBUTING.md` walks through it.

use crate::facts::Module;
use crate::types::{Ty, Val};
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
        /// A language that CodeMozo reads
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
    // From here on, in alphabetical order
    Bash => bash::SPEC,
    Dart => dart::SPEC,
    Elixir => elixir::SPEC,
    Elm => elm::SPEC,
    Erlang => erlang::SPEC,
    FSharp => fsharp::SPEC,
    Groovy => groovy::SPEC,
    Haskell => haskell::SPEC,
    Julia => julia::SPEC,
    Lua => lua::SPEC,
    ObjC => objc::SPEC,
    OCaml => ocaml::SPEC,
    PowerShell => powershell::SPEC,
    R => r::SPEC,
    Scala => scala::SPEC,
    Swift => swift::SPEC,
    Zig => zig::SPEC,
}

/// What a language is and how CodeMozo treats its code. Each language's folder holds one, and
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
    /// name is looked up from another file than the one with the import. One marked
    /// [`crate::facts::PASSES_ON`] passes on all the same.
    pub hides: fn(name: &str, outside: bool) -> bool,
    /// For a language read at the shallow depth: its grammar, its query and how it links
    pub shallow: Option<&'static shallow::Spec>,

    // How the code of a language of full depth finds what it uses. The shallow depth uses none
    // of these.
    /// How an import names the code it brings in
    pub modules: Modules,
    /// Code finds other code by namespace or package, not by file, and writes the types of its
    /// names, as C#, Java, Go and C++
    pub spaces: bool,
    /// A plain name may be a namespace, as `System` in `System.Console`. Go and PowerBuilder name
    /// a package only by importing it.
    pub names_spaces: bool,
    /// A name is looked for in the namespaces around the file first, as in C# and C++
    pub spaces_around: bool,
    /// A namespace or package holds variables as well as classes and functions, as in Go
    pub space_variables: bool,
    /// Files include headers, as C's `#include`: a header's names count once in a lookup, and a
    /// function that no included header declares is still the program's own
    pub includes: bool,
    /// Code in a class names the class's members without `this`, as in C# and Java
    pub members_bare: bool,
    /// Fields are kept apart from methods: `this.size = n` beside `size()`, and `ship.size` is
    /// the field
    pub fields_apart: bool,
    /// Methods are kept apart from variables: `reader(s)` calls a method even where a variable
    /// `reader` is declared
    pub methods_apart: bool,
    /// A method may set a field that its class does not declare, as `self.speed = 1` in Python
    pub loose_fields: bool,
    /// A class may be written in parts, as Rust's `impl` blocks and the methods of C++ defined
    /// outside their class
    pub classes_in_parts: bool,
    /// A class may be split over files, as C#'s `partial class` and a Go type over the files of
    /// its package
    pub partial_classes: bool,
    /// Methods can be added to a class from outside it, as C#'s extension methods and Kotlin's
    /// extension functions
    pub extensions: bool,
    /// A function's local names are the ones it declares, not all that it sets
    pub declares: bool,
    /// A call by a plain name finds the function that takes as many arguments as it gives
    pub counted_calls: bool,
    /// The types and lists are Java's, as `List<Ship>`
    pub java_types: bool,
    /// The code runs on the JVM, so the shallow languages of the JVM see its classes
    pub jvm: bool,
    /// What a method of a standard type gives back, as Java's `list.get(0)`, before what the
    /// methods that most languages share give
    pub methods: Option<fn(container: &Ty, name: &str) -> Option<Val>>,
    /// Outside functions that read a setting named by their first argument, by the dotted name the
    /// code calls them by, as Go's `os.Getenv("PORT")`
    pub settings: &'static [&'static str],
    /// Outside objects whose items are settings, as Ruby's `ENV["PORT"]`
    pub setting_maps: &'static [&'static str],
    /// Outside objects whose fields are settings, as `process.env.PORT` in JavaScript
    pub setting_objects: &'static [&'static str],
    /// Outside types whose objects read settings by name, in sections, as .NET's `IConfiguration`:
    /// `config["Ships:Port"]`, `config.GetSection("Ships")["Port"]`. A name that ends in one of
    /// them counts too, as `builder.Configuration`.
    pub setting_sections: &'static [&'static str],
    /// Outside annotations whose text names settings as `${ships.port}`, as Spring's `@Value`
    pub setting_annotations: &'static [&'static str],
    /// Outside annotations of a class whose fields are settings, under the prefix that it gives, as
    /// Spring's `@ConfigurationProperties(prefix = "ships")`
    pub settings_classes: &'static [&'static str],
    /// What a method of a standard list or map gives the function passed to it, as the ship that
    /// Dart's `ships.where((s) => ...)` gives `s`. A language with this gives types to the
    /// parameters of the functions that its calls pass, as C# and Java do.
    pub passes_items: Option<fn(container: &Ty, name: &str) -> Option<Vec<Val>>>,
    /// A compiler checks that each method a call names is one of the class or of its parents, as
    /// in Dart. So a method that they lack is never one of a class that they are mixed into. The
    /// languages with `spaces` are checked this way too.
    pub typed: bool,
}

/// How an import names the code it brings in
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modules {
    /// By the path of a file or folder, from the file or from the repository's top, with dots,
    /// as Python's `from .harbor import ship`
    Files,
    /// As TypeScript and JavaScript: a path from the file, or a package
    Script,
    /// As Rust: `crate::`, `super::` and the crates that the package asks for
    Crate,
    /// As C's `#include`: a header, next to the file or on the include path
    Include,
    /// As Dart: a path from the file, `package:name/x.dart` in the `lib` folder of the package
    /// that a `pubspec.yaml` names, or `dart:x` of the language itself
    Dart,
    /// As Lua: `require("a.b")` names the file `a/b.lua` or `a/b/init.lua` at the top of the
    /// repository or in a folder `lua` (as Neovim's), `src` or `lib`. What the file returns is its
    /// name `default`, and the code that requires the file gets it, as JavaScript's `module.exports`.
    Lua,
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
        modules: Modules::Files,
        spaces: false,
        names_spaces: true,
        spaces_around: false,
        space_variables: false,
        includes: false,
        members_bare: false,
        fields_apart: false,
        methods_apart: false,
        loose_fields: false,
        classes_in_parts: false,
        partial_classes: false,
        extensions: false,
        declares: false,
        counted_calls: false,
        java_types: false,
        jvm: false,
        methods: None,
        settings: &[],
        setting_maps: &[],
        setting_objects: &[],
        setting_sections: &[],
        setting_annotations: &[],
        settings_classes: &[],
        passes_items: None,
        typed: false,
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
}

/// What a reader gets besides the text of the file
pub struct Context<'a> {
    /// The file's path in its repository
    pub path: &'a str,
    /// The repository's name
    pub repo: &'a str,
    /// Go: the folder and module path of each `go.mod` of the repository
    pub go_mods: &'a [(String, String)],
    /// Swift: the folder and module name of each SwiftPM target of the repository whose `path:` names
    /// its folder
    pub swift_targets: &'a [(String, String)],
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Each language has a name of its own and is listed once.
    #[test]
    fn every_language_has_its_own_name() {
        let mut names = HashSet::new();
        for lang in Lang::ALL {
            let name = lang.spec().name;
            assert!(!name.is_empty(), "{lang:?} has no name in its Spec");
            assert!(names.insert(name), "two languages are named {name}");
        }
    }

    /// A language read at the shallow depth has a query, and a language of full depth a reader.
    #[test]
    fn every_language_can_read_its_files() {
        for lang in Lang::ALL {
            let spec = lang.spec();
            let reads = spec.shallow.is_some() || !std::ptr::fn_addr_eq(spec.read, Spec::DEFAULT.read) || *lang == Lang::PowerBuilder;
            assert!(reads, "{} has no reader: set `read` in its Spec", spec.name);
        }
    }

    /// Two languages never claim the same kind of file: the first in `languages!` would take it
    /// from the other without a word.
    #[test]
    fn no_two_languages_claim_one_ending() {
        let endings = [
            "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "cs", "cshtml", "razor", "java", "php", "cls", "trigger", "go",
            "kt", "rs", "rb", "rake", "c", "h", "sql", "cpp", "cc", "hpp", "srw", "sru", "srd", "swift", "scala", "sc", "lua",
            "ex", "exs", "hs", "ml", "mli", "sh", "bash", "r", "R", "ps1", "psm1", "dart", "zig", "erl", "hrl", "elm",
            "groovy", "gradle", "jl", "m", "mm", "fs", "fsx", "vue", "svelte", "vb", "cob", "cbl", "f90", "pas", "pl",
            "pm", "clj", "sol", "cr", "gleam", "nix", "v", "nim", "jsonnet", "proto", "graphql", "tf", "yaml", "yml",
            "json", "toml", "xml", "md",
        ];
        for ending in endings {
            let file = format!("ship.{ending}");
            let claims: Vec<&str> = Lang::ALL.iter().filter(|l| (l.spec().claims)(&file)).map(|l| l.spec().name).collect();
            assert!(claims.len() <= 1, "{file} is claimed by {}", claims.join(" and "));
        }
    }
}
