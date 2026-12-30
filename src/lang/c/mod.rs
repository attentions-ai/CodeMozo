//! Reads C and C++ with tree-sitter, into the same facts as Python.
//!
//! - `#include "ship.h"` is `from ship.h import *`: a file sees what the headers it includes
//!   declare, and what those include in turn. The linker finds the header the way a compiler
//!   does: beside the file, then anywhere in the repository, then in another repository.
//! - A function is a function. One that is only declared, as `int sail(int knots);` in a header,
//!   is marked `declaration`; the linker makes it stand for the function that defines it. A
//!   `static` function is marked `static`: only its own file sees it.
//! - `#define MAX(a, b) ...` is a function marked `macro`, and `#define LIMIT 10` a variable. The
//!   code a macro writes is not read.
//! - A `struct` or `union` is a class whose fields are its members, and `typedef struct ship ship_t`
//!   gives the class another name, as `ship_t = ship`. A pointer is the thing it points to, so
//!   `ship->name` and `ship.name` are the same field, and an array is a list of its items.
//! - The constants of an `enum` are names of the file, as C has them.
//! - Code in every branch of `#if` and `#ifdef` is read.
//!
//! C++ is read the way C# is, with what C has besides:
//! - `namespace a::b { ... }` puts what it declares in the namespace `a.b`, which any file may
//!   open again; `using namespace a::b;` is `from a.b import *`, and a file sees its own
//!   namespaces. `a::b::f()` is `a.b.f()`.
//! - A class or struct is a class: its data members are fields, and a member function gets `this`
//!   as its first parameter, as Python's `self`; a static one is marked `classmethod`. A
//!   constructor is named `constructor`, and `Ship(...)`, `new Ship(...)`, `Ship s(...)` and
//!   `std::make_unique<Ship>(...)` call the class.
//! - A member function written outside its class, as `void Ship::sail() { ... }`, goes into a part
//!   of the class marked `methods`, as Go's methods do, and the one declared in the class stands
//!   for it.
//! - A smart pointer or `std::optional` is what it holds, and `std::vector<Ship>` a list of ships.
//!
//! - Where a macro of the code read stands for words that tree-sitter must see, as `ZEXPORT` for
//!   nothing in `int ZEXPORT deflate(...)` or `local` for `static`, a file that does not read
//!   cleanly is read again with those words written out, on the same lines.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, Parser};
use super::{Modules, Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "C",
    claims: |name| ends(name, &[".c", ".h"]),
    read: |source, cx| one(read(source, cx.macros)),
    builtin: |name| BUILTINS.contains(&name) || name.starts_with("__builtin_"),
    modules: Modules::Include,
    includes: true,
    declares: true,
    settings: &["getenv", "secure_getenv"],
    ..Spec::DEFAULT
};

/// C++, which this reader reads too. A header `.h` is C++ in a repository with more C++ than C.
pub static CPP: Spec = Spec {
    name: "C++",
    claims: is_cpp,
    read: |source, cx| one(read_cpp(source, cx.macros)),
    builtin: |name| BUILTINS.contains(&name) || CPP_BUILTINS.contains(&name) || name.starts_with("__builtin_"),
    modules: Modules::Include,
    includes: true,
    spaces: true,
    spaces_around: true,
    members_bare: true,
    space_variables: true,
    classes_in_parts: true,
    declares: true,
    settings: &["getenv", "std.getenv", "secure_getenv"],
    ..Spec::DEFAULT
};


/// What a function only declared is marked with
pub const DECLARATION: &str = "declaration";
/// What a function only its file sees is marked with
pub const STATIC: &str = "static";
/// What a function-like macro is marked with
pub const MACRO: &str = "macro";
/// The type of an array: `[]` of its items
pub const ARRAY: &str = "[]";
/// C++: `using namespace a::b;` is `from a.b import *` with this many levels up, which no
/// `#include` has
pub const SPACE: usize = 1;
/// C++: a namespace that the file declares, which code in that namespace sees
pub const OWN: usize = 2;
/// C++: the path of the class that a part of methods written outside it is for, when it is more
/// than the class's name: `for!a.Ship`
pub const FOR: &str = "for!";

/// The functions and types of the C standard library and of POSIX, which no code read defines
pub const BUILTINS: &[&str] = &[
    // types
    "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned", "bool", "_Bool", "size_t", "ssize_t",
    "ptrdiff_t", "intptr_t", "uintptr_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t",
    "uint64_t", "intmax_t", "uintmax_t", "off_t", "time_t", "clock_t", "FILE", "va_list", "wchar_t", "pid_t", "mode_t",
    "NULL", "true", "false", "errno", "stdin", "stdout", "stderr", "EOF", "SEEK_SET", "SEEK_CUR", "SEEK_END",
    "EXIT_SUCCESS", "EXIT_FAILURE", "INT_MAX", "INT_MIN", "UINT_MAX", "LONG_MAX", "LONG_MIN", "SIZE_MAX", "CHAR_BIT",
    "__FILE__", "__LINE__", "__func__", "__VA_ARGS__", ARRAY,
    // stdio
    "printf", "fprintf", "sprintf", "snprintf", "vprintf", "vfprintf", "vsprintf", "vsnprintf", "scanf", "fscanf",
    "sscanf", "fopen", "fclose", "fread", "fwrite", "fflush", "fgets", "fputs", "fgetc", "fputc", "getc", "putc",
    "getchar", "putchar", "puts", "perror", "fseek", "ftell", "rewind", "feof", "ferror", "clearerr", "remove", "rename",
    "tmpfile", "setvbuf", "setbuf", "fileno", "fdopen", "ungetc", "freopen", "fseeko", "ftello",
    // stdlib
    "malloc", "calloc", "realloc", "free", "exit", "abort", "atexit", "atoi", "atol", "atof", "strtol", "strtoul",
    "strtoll", "strtoull", "strtod", "strtof", "qsort", "bsearch", "abs", "labs", "rand", "srand", "getenv", "system",
    "div", "ldiv",
    // string
    "memcpy", "memmove", "memset", "memcmp", "memchr", "strlen", "strcpy", "strncpy", "strcat", "strncat", "strcmp",
    "strncmp", "strchr", "strrchr", "strstr", "strdup", "strndup", "strerror", "strtok", "strspn", "strcspn",
    "strpbrk", "strcasecmp", "strncasecmp", "strnlen",
    // ctype, math, assert, time, signal, setjmp, stdarg
    "isalpha", "isdigit", "isalnum", "isspace", "isupper", "islower", "isprint", "isxdigit", "ispunct", "iscntrl",
    "toupper", "tolower", "sqrt", "pow", "floor", "ceil", "fabs", "log", "exp", "sin", "cos", "tan", "fmod", "round",
    "assert", "time", "clock", "difftime", "localtime", "gmtime", "mktime", "strftime", "signal", "raise", "setjmp",
    "longjmp", "va_start", "va_end", "va_arg", "va_copy", "offsetof", "sizeof",
    // POSIX
    "open", "close", "read", "write", "lseek", "unlink", "stat", "fstat", "lstat", "access", "isatty", "getpid",
    "sleep", "usleep", "fork", "pipe", "dup", "dup2", "chmod", "utime", "utimes", "mkdir", "rmdir", "opendir",
    "readdir", "closedir", "pthread_create", "pthread_join", "pthread_mutex_lock", "pthread_mutex_unlock",
];

/// The tree of a file, and the text it was read from when that is not the file. A file that does
/// not read cleanly is read again with the macros written out, and then with only the first
/// branch of each `#if`, which may split a statement; the reading with the fewest errors is kept.
fn reading(parser: &mut Parser, source: &str, macros: &Macros, cpp: bool) -> Result<(tree_sitter::Tree, Option<String>)> {
    let mut tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let mut kept = None;
    // C++: a namespace opened by a macro, or `struct LEVELDB_EXPORT Options`, reads without
    // errors, and wrong.
    let forced = cpp && uses_words(source, macros);
    if tree.root_node().has_error() || forced {
        let own = macros.with(source);
        let macros = own.as_ref().unwrap_or(macros);
        let mut least = errors(tree.root_node());
        let mended = mend(source, macros);
        let branch = default_branches(&mended, &|name| default_defined(name, macros, cpp));
        for text in [mended, branch] {
            if let Some(again) = parser.parse(&text, None) {
                let n = errors(again.root_node());
                if n < least || forced && n <= least && kept.is_none() {
                    least = n;
                    tree = again;
                    kept = Some(text);
                }
            }
        }
    }
    Ok((tree, kept))
}

/// Whether code names a macro that stands for words
fn uses_words(source: &str, macros: &Macros) -> bool {
    let bytes = source.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_alphabetic() || bytes[at] == b'_' {
            let end = name_end(bytes, at);
            if macros.words.contains_key(&source[at..end]) {
                return true;
            }
            at = end;
        } else {
            at += 1;
        }
    }
    false
}

/// The words of C that a macro may stand for, where tree-sitter must see them
const WORDS: &[&str] = &[
    "static", "extern", "inline", "const", "volatile", "register", "restrict", "signed", "unsigned", "int", "long",
    "short", "char", "void", "float", "double", "_Noreturn",
    // C++
    "constexpr", "consteval", "constinit", "explicit", "virtual", "mutable", "thread_local", "noexcept",
];

/// The macros of the code read that tree-sitter must see through
#[derive(Debug, Default)]
pub struct Macros {
    /// Names that stand for nothing or for words of C: `ZEXPORT` for nothing, `local` for `static`
    words: HashMap<String, String>,
    /// C++: names that open or close a namespace, as `FMT_BEGIN_NAMESPACE` for
    /// `namespace fmt { inline namespace v11 {`. A file that uses one is read through them.
    spaces: Vec<String>,
    /// Names that stand for an operator and what it works on: `KB` for `*(1 << 10)`
    operators: HashMap<String, String>,
    /// Function-like macros that end in `;`, which code calls without one, as `PNG_UNUSED(x)`
    statements: HashSet<String>,
    /// Function-like macros that write declarations from their arguments, words of C and other
    /// such macros only, as `PNG_FUNCTION(type, name, args, attributes)`: their parameters and
    /// what they stand for
    shapes: HashMap<String, (Vec<String>, String)>,
    /// Function-like macros that write the head of a loop or a choice, as `#define until(c)
    /// while (!(c))`, with the word they start with
    heads: HashMap<String, &'static str>,
    /// Function-like macros that stand for nothing, as `FMT_PRAGMA_GCC(x)` for `_Pragma("GCC x")`
    nothing: HashSet<String>,
    /// The `#define`s of the headers, by name
    all: HashMap<String, Vec<Define>>,
}

impl Macros {
    /// The same text for the same macros, whatever order they were found in. A file's facts are
    /// kept until this changes.
    pub fn fingerprint(&self) -> String {
        let all: std::collections::BTreeMap<&String, &Vec<Define>> = self.all.iter().collect();
        format!("{all:?}")
    }

    /// The macros that a file sees: those of the headers, and its own, which no other file sees
    fn with(&self, source: &str) -> Option<Macros> {
        let own = defines(source);
        if own.is_empty() {
            return None;
        }
        let mut all = self.all.clone();
        let mut mine: HashMap<String, Vec<Define>> = HashMap::new();
        for d in own {
            mine.entry(d.name.clone()).or_default().push(d);
        }
        all.extend(mine);
        Some(build(all))
    }
}

/// One `#define`: its name, its parameters when it takes some, and what it stands for
#[derive(Clone, Debug)]
struct Define {
    name: String,
    params: Option<Vec<String>>,
    body: String,
}

/// The `#define`s of a file, each on one line, without comments
fn defines(source: &str) -> Vec<Define> {
    let mut out = Vec::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let start = line.trim_start();
        let Some(rest) = start.strip_prefix('#') else { continue };
        // CMake writes `#cmakedefine01 HAVE_SNAPPY` as `#define HAVE_SNAPPY 0` or `1`.
        let cmake = rest.trim_start().starts_with("cmakedefine01");
        let Some(rest) = rest.trim_start().strip_prefix("define").or_else(|| rest.trim_start().strip_prefix("cmakedefine01")) else { continue };
        if !rest.starts_with([' ', '\t']) {
            continue;
        }
        let mut text = rest.to_string();
        while text.ends_with('\\') {
            text.pop();
            match lines.next() {
                Some(more) => text.push_str(more),
                None => break,
            }
        }
        let text = without_comments(&text);
        let text = text.trim_start();
        let end = text.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(text.len());
        if end == 0 {
            continue;
        }
        let (name, rest) = text.split_at(end);
        // `#define const` for compilers before C89 is no macro tree-sitter should see through.
        if WORDS.contains(&name) || matches!(name, "struct" | "union" | "enum" | "typedef") {
            continue;
        }
        let (params, body) = match rest.strip_prefix('(') {
            Some(inside) => {
                let close = inside.find(')').unwrap_or(inside.len());
                let params = inside[..close].split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
                (Some(params), inside.get(close + 1..).unwrap_or(""))
            }
            None => (None, rest),
        };
        let body = if cmake { "1" } else { body.trim() };
        out.push(Define { name: name.to_string(), params, body: body.to_string() });
    }
    out
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let block = rest.find("/*");
        let line = rest.find("//");
        match (block, line) {
            (Some(b), l) if l.is_none_or(|l| b < l) => {
                out.push_str(&rest[..b]);
                out.push(' ');
                rest = rest[b + 2..].find("*/").map_or("", |e| &rest[b + 2 + e + 2..]);
            }
            (_, Some(l)) => {
                out.push_str(&rest[..l]);
                return out;
            }
            _ => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

/// The tokens of a macro's body: names, numbers and marks
fn tokens(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    let bytes = body.as_bytes();
    while at < bytes.len() {
        let c = bytes[at];
        if c.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        let start = at;
        if c.is_ascii_alphanumeric() || c == b'_' {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
        } else {
            at += body[at..].chars().next().map_or(1, char::len_utf8);
        }
        out.push(&body[start..at]);
    }
    out
}

fn is_name(token: &str) -> bool {
    token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// A name written all in capitals, as macros are
fn is_capitals(token: &str) -> bool {
    is_name(token) && token.chars().any(|c| c.is_ascii_uppercase()) && !token.chars().any(|c| c.is_ascii_lowercase())
}

/// The words of Windows that say how a function is called or exported, which its headers define
const PLATFORM: &[&str] = &["WINAPI", "WINAPIV", "APIENTRY", "CALLBACK", "PASCAL", "CDECL", "STDCALL", "FAR", "NEAR", "EXPORT", "IMPORT"];

/// A word that the compiler or the platform gives and that tree-sitter need not see, as `__cdecl`
/// or `WINAPI`. `__INT_MAX__` is a value.
fn is_platform(token: &str) -> bool {
    token.starts_with("__") && !token.chars().any(|c| c.is_ascii_uppercase())
        || PLATFORM.contains(&token)
        // A name that C keeps for the compiler and its library, as `_NOEXCEPT`
        || token.len() > 2 && token.starts_with('_') && token[1..].starts_with(|c: char| c.is_ascii_uppercase()) && !WORDS.contains(&token)
}

/// Finds the macros of the headers of all the code read that tree-sitter must see through. A
/// name stands for words only when every `#define` of it does; a word of the platform, as
/// `WINAPI`, stands for nothing. The macros of a `.c` file are its own.
pub fn macros<'a>(sources: impl IntoIterator<Item = (&'a str, &'a str)>) -> Macros {
    let mut all: HashMap<String, Vec<Define>> = HashMap::new();
    for d in sources.into_iter().filter(|(path, _)| is_header(path)).flat_map(|(_, source)| defines(source)) {
        all.entry(d.name.clone()).or_default().push(d);
    }
    build(all)
}

/// A header of C or C++, whose macros the files that include it see. A template that the build
/// writes a header from, as `config.h.in`, says what that header will define.
pub fn is_header(path: &str) -> bool {
    let template = [".h.in", ".h.prebuilt", ".h.cmake", ".h.cmakein", ".hpp.in"].iter().any(|t| path.ends_with(t));
    template || path.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext, "h" | "hpp" | "hh" | "hxx" | "h++" | "inl" | "ipp" | "tpp"))
}

/// The files of C++, apart from headers, which C has too
pub fn is_cpp(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext, "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" | "ipp" | "tpp" | "inl"))
}

/// The names that C++ and its standard library give
pub const CPP_BUILTINS: &[&str] = &["std", "nullptr", "this", "string", "string_view", "cout", "cerr", "endl", "move", "forward", "swap", "size_t", "noexcept", "decltype"];

fn build(all: HashMap<String, Vec<Define>>) -> Macros {
    let mut macros = Macros::default();
    let mut nothing = HashSet::new();
    let mut seen = HashMap::new();
    for name in all.keys() {
        if stands_for_nothing(name, &all, &mut seen) {
            nothing.insert(name.clone());
        }
    }
    let mut known: HashMap<String, Option<String>> = HashMap::new();
    let mut names: Vec<&String> = all.keys().collect();
    names.sort();
    for name in names {
        words_of(name, &all, &nothing, &mut known);
        let defs = &all[name];
        if defs.iter().any(|d| d.params.is_some() && d.body.ends_with(';')) {
            macros.statements.insert(name.clone());
        }
        let heads: Vec<Option<&'static str>> = defs
            .iter()
            .map(|d| {
                let t = tokens(&d.body);
                d.params.as_ref()?;
                ["for", "while", "if", "switch"].into_iter().find(|k| t.first() == Some(k) && t.get(1) == Some(&"("))
            })
            .collect();
        if let Some(Some(head)) = heads.first()
            && heads.iter().all(|h| h == &Some(*head))
        {
            macros.heads.insert(name.clone(), head);
        }
        let objects: Vec<&Define> = defs.iter().filter(|d| d.params.is_none()).collect();
        if !objects.is_empty() && objects.len() == defs.len() && objects.iter().all(|d| d.body.starts_with(['*', '/', '%'])) {
            macros.operators.insert(name.clone(), most_common(objects.iter().map(|d| d.body.clone())));
        }
    }
    macros.words = known.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
    macros.nothing = nothing;
    macros.spaces = macros.words.iter().filter(|(_, w)| w.split_whitespace().any(|t| matches!(t, "namespace" | "{" | "}"))).map(|(k, _)| k.clone()).collect();
    macros.spaces.sort();
    let mut shapes: HashMap<String, Option<(Vec<String>, String)>> = HashMap::new();
    let mut names: Vec<&String> = all.keys().collect();
    names.sort();
    for name in names {
        shape_of(name, &all, &macros.words, &mut shapes);
    }
    macros.shapes = shapes.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
    macros.all = all;
    macros
}

/// A function-like macro that writes only its arguments, words of C and other such macros, when
/// every definition of it does: the definition that writes most, as one that declares a
/// function writes more than one that leaves it out.
fn shape_of(
    name: &str,
    all: &HashMap<String, Vec<Define>>,
    words: &HashMap<String, String>,
    known: &mut HashMap<String, Option<(Vec<String>, String)>>,
) -> bool {
    if let Some(k) = known.get(name) {
        return k.is_some();
    }
    known.insert(name.to_string(), None);
    let Some(defs) = all.get(name) else { return false };
    let mut best: Option<(Vec<String>, String)> = None;
    for d in defs {
        let Some(params) = &d.params else { return false };
        // `((void)(s1))` is a value, which code may also define as a function.
        if is_one_group(&d.body) {
            return false;
        }
        let tokens = tokens(&d.body);
        let mut i = 0;
        while i < tokens.len() {
            let t = tokens[i];
            i += 1;
            let fits = params.iter().any(|p| p == t)
                || WORDS.contains(&t)
                || is_platform(t) && !all.contains_key(t)
                || words.contains_key(t)
                || matches!(t, "(" | ")" | "," | "*" | "[" | "]" | ";")
                || is_name(t) && tokens.get(i) == Some(&"(") && t != name && shape_of(t, all, words, known)
                // A macro of a header that is not read, as `PNG_LINKAGE_API` of `pnglibconf.h`
                || is_capitals(t) && !all.contains_key(t);
            if !fits {
                return false;
            }
        }
        if best.as_ref().is_none_or(|(_, b)| tokens.len() > self::tokens(b).len()) {
            best = Some((params.clone(), d.body.clone()));
        }
    }
    // `#define log_dump()` stands for nothing where `log_dump` is a function in the other branch.
    if best.as_ref().is_some_and(|(_, body)| body.is_empty()) {
        return false;
    }
    known.insert(name.to_string(), best);
    true
}

/// Whether the text is one group in brackets, as `((void)(s1))`
fn is_one_group(text: &str) -> bool {
    let text = text.trim();
    if !text.starts_with('(') || !text.ends_with(')') {
        return false;
    }
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return i == text.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// What a name stands for when every definition of it is words of C, or none when one is not
/// Whether a function-like macro stands for nothing that tree-sitter needs: `_Pragma(...)`,
/// `__attribute__((...))`, or nothing at all, in every definition
fn stands_for_nothing(name: &str, all: &HashMap<String, Vec<Define>>, seen: &mut HashMap<String, bool>) -> bool {
    if let Some(known) = seen.get(name) {
        return *known;
    }
    seen.insert(name.to_string(), false);
    let Some(defs) = all.get(name) else { return false };
    let answer = defs.iter().all(|d| {
        if d.params.is_none() {
            return false;
        }
        let tokens = tokens(&d.body);
        if tokens.is_empty() {
            return true;
        }
        let mut i = 0;
        while i < tokens.len() {
            let t = tokens[i];
            i += 1;
            let blank = (is_platform(t) && !all.contains_key(t)) || t == "_Pragma" || stands_for_nothing(t, all, seen);
            if !blank {
                return false;
            }
            if tokens.get(i) == Some(&"(") {
                i = group_end(&tokens, i);
            }
        }
        true
    });
    seen.insert(name.to_string(), answer);
    answer
}

/// The token after the bracket group that starts at `i`
fn group_end(tokens: &[&str], mut i: usize) -> usize {
    let mut depth = 0;
    while i < tokens.len() {
        match tokens[i] {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ => {}
        }
        i += 1;
        if depth == 0 {
            break;
        }
    }
    i
}

fn words_of(name: &str, all: &HashMap<String, Vec<Define>>, nothing: &HashSet<String>, known: &mut HashMap<String, Option<String>>) -> Option<String> {
    if let Some(k) = known.get(name) {
        return k.clone();
    }
    // A name that stands for itself, through others, stands for no words.
    known.insert(name.to_string(), None);
    let Some(defs) = all.get(name) else {
        return is_platform(name).then(String::new);
    };
    let mut each = Vec::new();
    for d in defs {
        if d.params.is_some() {
            return None;
        }
        let tokens = tokens(&d.body);
        let mut out: Vec<String> = Vec::new();
        // C++: `[[nodiscard]]` says nothing that tree-sitter needs.
        if tokens.starts_with(&["[", "["]) && tokens.ends_with(&["]", "]"]) {
            each.push(String::new());
            continue;
        }
        // C++: `namespace fmt { inline namespace v11 {` and `} }`
        let space = tokens.contains(&"namespace") || (!tokens.is_empty() && tokens.iter().all(|t| *t == "}"));
        let mut i = 0;
        while i < tokens.len() {
            let t = tokens[i];
            i += 1;
            if WORDS.contains(&t) || space && matches!(t, "namespace" | "{" | "}" | ":") {
                out.push(t.to_string());
            } else if space && is_name(t) {
                // `namespace SPDLOG_NAMESPACE {`, where that name stands for `spdlog`
                let named = all.get(t).and_then(|defs| match &defs[..] {
                    [d] if d.params.is_none() => match self::tokens(&d.body)[..] {
                        [one] if is_name(one) => Some(one.to_string()),
                        _ => None,
                    },
                    _ => None,
                });
                out.push(named.unwrap_or_else(|| t.to_string()));
            } else if is_platform(t) && !all.contains_key(t) {
                // `__attribute__((used))`, `__declspec(dllexport)`, `__cdecl`: what tree-sitter
                // need not see
                if tokens.get(i) == Some(&"(") {
                    let mut depth = 0;
                    while i < tokens.len() {
                        match tokens[i] {
                            "(" => depth += 1,
                            ")" => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            } else if nothing.contains(t) {
                // `FMT_VISIBILITY("default")`
                if tokens.get(i) == Some(&"(") {
                    i = group_end(&tokens, i);
                }
            } else if all.contains_key(t) && t != name {
                let inner = words_of(t, all, nothing, known)?;
                if !inner.is_empty() {
                    out.push(inner);
                }
            } else {
                return None;
            }
        }
        each.push(out.join(" "));
    }
    let words = most_common(each.into_iter());
    known.insert(name.to_string(), Some(words.clone()));
    Some(words)
}

fn most_common(items: impl Iterator<Item = String>) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for item in items {
        match counts.iter_mut().find(|(i, _)| *i == item) {
            Some((_, n)) => *n += 1,
            None => counts.push((item, 1)),
        }
    }
    counts.iter().max_by_key(|(_, n)| *n).map(|(i, _)| i.clone()).unwrap_or_default()
}

fn errors(node: Node) -> usize {
    let mut cursor = node.walk();
    let inner: usize = node.children(&mut cursor).map(errors).sum();
    inner + usize::from(node.is_error() || node.is_missing())
}

/// The file with the macros that tree-sitter must see through written out, on the same lines;
/// `extern "C" {` and its `}` left out where only C++ sees them; `;` after a macro that writes
/// a statement and is called without one; and `png_byte *` as an argument written `png_byte`.
fn mend(source: &str, macros: &Macros) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len() + 256);
    // Whether each `#if` that holds the line asks for C++
    let mut ifs: Vec<bool> = Vec::new();
    let mut depth = 0usize;
    let mut line_start = true;
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if line_start && (c == b' ' || c == b'\t') {
            out.push(c as char);
            at += 1;
            continue;
        }
        let line_end = source[at..].find('\n').map_or(source.len(), |e| at + e + 1);
        if line_start && c == b'#' {
            let word = source[at + 1..line_end].trim_start();
            if word.starts_with("if") {
                ifs.push(word.contains("__cplusplus"));
            } else if word.starts_with("endif") {
                ifs.pop();
            } else if word.starts_with("el") && let Some(last) = ifs.last_mut() {
                *last = word.contains("__cplusplus");
            }
            // A directive goes on over the lines that end in `\`.
            let mut end = line_end;
            while source[..end].trim_end_matches(['\n', '\r']).ends_with('\\') && end < source.len() {
                end = source[end..].find('\n').map_or(source.len(), |e| end + e + 1);
            }
            out.push_str(&source[at..end]);
            at = end;
            continue;
        }
        if line_start && ifs.last() == Some(&true) {
            let code = source[at..line_end].trim_end();
            if code == "}" || code.starts_with("extern \"C\"") && code.ends_with('{') {
                out.extend(source[at..line_end].chars().map(|c| if c.is_whitespace() { c } else { ' ' }));
                at = line_end;
                continue;
            }
        }
        line_start = c == b'\n';
        if source[at..].starts_with("/*") {
            let end = source[at + 2..].find("*/").map_or(source.len(), |e| at + 2 + e + 2);
            out.push_str(&source[at..end]);
            line_start = false;
            at = end;
        } else if source[at..].starts_with("//") {
            // The last line may have no end.
            let end = line_end - usize::from(source[..line_end].ends_with('\n'));
            out.push_str(&source[at..end]);
            at = end;
        } else if c == b'"' || c == b'\'' {
            let end = literal_end(bytes, at);
            out.push_str(&source[at..end]);
            at = end;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = name_end(bytes, at);
            let word = &source[at..end];
            if depth == 0
                && macros.shapes.contains_key(word)
                && let Some(close) = call_end(source, end)
            {
                // A macro that writes a declaration, as `PNG_FUNCTION(type, name, args, attrs)`,
                // written out, with the lines it took kept
                out.push_str(&expand(&source[at..close], macros, 0).replace('\n', " "));
                out.extend(std::iter::repeat_n('\n', source[at..close].matches('\n').count()));
                at = close;
                continue;
            }
            if depth > 0
                && let Some(head) = macros.heads.get(word)
                && let Some(close) = call_end(source, end)
            {
                // `until(done)` is `while (until(done))`, and `for_each(x, list)` is
                // `for (for_each(x, list);;)`: a loop that calls the macro.
                let call = &source[at..close];
                match *head {
                    "for" => out.push_str(&format!("for ({call};;)")),
                    _ => out.push_str(&format!("{head} ({call})")),
                }
                at = close;
                continue;
            }
            // `FMT_PRAGMA_GCC(push_options)` on a line of its own
            if macros.nothing.contains(word)
                && source[..at].rsplit('\n').next().is_some_and(|l| l.trim().is_empty())
                && let Some(close) = call_end(source, end)
            {
                out.extend(source[at..close].chars().map(|c| if c == '\n' { c } else { ' ' }));
                at = close;
                continue;
            }
            match macros.words.get(word).or_else(|| macros.operators.get(word)) {
                Some(stands) => out.push_str(stands),
                // `WINAPI`, where the headers of Windows are not read
                None if PLATFORM.contains(&word) && !macros.all.contains_key(word) => {}
                None => out.push_str(word),
            }
            at = end;
        } else {
            match c {
                b'{' => depth += 1,
                b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            let ch = source[at..].chars().next().unwrap_or(' ');
            out.push(ch);
            at += ch.len_utf8();
        }
    }
    let out = end_statements(&out, macros);
    unstar_arguments(&out)
}

fn name_end(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
        at += 1;
    }
    at
}

fn literal_end(bytes: &[u8], at: usize) -> usize {
    let quote = bytes[at];
    let mut end = at + 1;
    while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
        end += if bytes[end] == b'\\' { 2 } else { 1 };
    }
    (end + 1).min(bytes.len())
}

/// Where the call that starts with `(` after `from` ends, past its `)`
fn call_end(source: &str, from: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut at = from;
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    if bytes.get(at) != Some(&b'(') {
        return None;
    }
    let mut depth = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => {
                at = literal_end(bytes, at);
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The arguments of a call `NAME(a, (b, c), d)`: `a`, `(b, c)` and `d`
fn arguments(call: &str) -> Vec<String> {
    let open = call.find('(').unwrap_or(0);
    let inner = &call[open + 1..call.len().saturating_sub(1)];
    let mut out = Vec::new();
    let mut depth = 0;
    let mut current = String::new();
    for c in inner.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut current).trim().to_string());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() || !out.is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

/// A call of a macro that writes a declaration, written out, with the macros in it
fn expand(call: &str, macros: &Macros, depth: usize) -> String {
    let name = &call[..name_end(call.as_bytes(), 0)];
    let Some((params, body)) = macros.shapes.get(name) else { return call.to_string() };
    if depth > 16 {
        return String::new();
    }
    let args = arguments(call);
    let mut written = String::new();
    for t in tokens(body) {
        match params.iter().position(|p| p == t) {
            Some(i) => written.push_str(args.get(i).map_or("", String::as_str)),
            None if is_capitals(t) && !macros.all.contains_key(t) && !macros.shapes.contains_key(t) => {}
            None => written.push_str(t),
        }
        written.push(' ');
    }
    // The macros that what it writes uses
    let bytes = written.as_bytes();
    let mut out = String::with_capacity(written.len());
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if c.is_ascii_alphabetic() || c == b'_' {
            let end = name_end(bytes, at);
            let word = &written[at..end];
            if macros.shapes.contains_key(word)
                && let Some(close) = call_end(&written, end)
            {
                out.push_str(&expand(&written[at..close], macros, depth + 1));
                at = close;
                continue;
            }
            out.push_str(macros.words.get(word).map_or(word, String::as_str));
            at = end;
        } else if c == b'"' || c == b'\'' {
            let end = literal_end(bytes, at);
            out.push_str(&written[at..end]);
            at = end;
        } else {
            let ch = written[at..].chars().next().unwrap_or(' ');
            out.push(ch);
            at += ch.len_utf8();
        }
    }
    out
}

/// The file with only the first branch of each `#if`, or the `#else` of `#if 0`, and the lines
/// of `#if`, `#else` and `#endif` left out, on the same lines
/// Whether a build with no settings of its own defines a macro, on Linux with GCC: the compiler's
/// own as it says, a macro of the code read when some header defines it, and a setting that only
/// a build gives not. `None` when that cannot be told.
fn default_defined(name: &str, macros: &Macros, cpp: bool) -> Option<bool> {
    match name {
        "__cplusplus" => Some(cpp),
        "__GNUC__" | "__linux__" | "__linux" | "__unix__" | "__unix" | "__x86_64__" | "__STDC__" | "__STDC_VERSION__" | "__STDC_HOSTED__" => Some(true),
        "_WIN32" | "_WIN64" | "WIN32" | "_MSC_VER" | "__APPLE__" | "__MACH__" | "__MINGW32__" | "__MINGW64__" | "__CYGWIN__" | "__ANDROID__" | "__EMSCRIPTEN__" => {
            Some(false)
        }
        _ if name.starts_with("__") => None,
        _ => Some(macros.all.contains_key(name)),
    }
}

/// What `#ifdef X`, `#if defined(X)` and the like ask, when it can be told
fn branch_test(test: &str, defined: &dyn Fn(&str) -> Option<bool>) -> Option<bool> {
    let test = test.split("//").next().unwrap_or("").split("/*").next().unwrap_or("").trim();
    let (word, rest) = test.split_once(|c: char| c.is_whitespace() || c == '(' || c == '!').map_or((test, ""), |(w, _)| (w, &test[w.len()..]));
    let rest = rest.trim();
    let name = |s: &str| {
        let s = s.trim().trim_start_matches('(').trim_end_matches(')').trim();
        (!s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| s.to_string())
    };
    match word {
        "ifdef" | "elifdef" => defined(&name(rest)?),
        "ifndef" | "elifndef" => defined(&name(rest)?).map(|d| !d),
        "if" | "elif" => match rest {
            "0" => Some(false),
            "1" => Some(true),
            _ => {
                let (not, rest) = match rest.strip_prefix('!') {
                    Some(r) => (true, r.trim()),
                    None => (false, rest),
                };
                let inner = rest.strip_prefix("defined")?;
                defined(&name(inner)?).map(|d| d != not)
            }
        },
        _ => None,
    }
}

/// The code a build with no settings of its own compiles: of each `#if`, the branch whose test
/// that build passes, or the first when the test cannot be told. The lines of the others are
/// blank, so the rest keep their lines.
fn default_branches(source: &str, defined: &dyn Fn(&str) -> Option<bool>) -> String {
    // `#ifndef SHIP_H` and `#define SHIP_H` first in a header guard it, and are always passed.
    let mut directives = source.lines().map(str::trim_start).filter(|l| l.starts_with('#')).map(|l| l[1..].trim_start());
    let guard = match (directives.next(), directives.next()) {
        (Some(a), Some(b)) => a.strip_prefix("ifndef").map(str::trim).filter(|g| b.strip_prefix("define").map(str::trim) == Some(*g)).map(str::to_string),
        _ => None,
    };
    let defined = |name: &str| if guard.as_deref() == Some(name) { Some(false) } else { defined(name) };
    // Which `#if`, by its line, has another branch. One that has none is always read: what it
    // holds may be what a build compiles, as a header that the build writes may say.
    let mut others = HashSet::new();
    let mut open: Vec<usize> = Vec::new();
    for (i, line) in source.lines().enumerate() {
        let Some(w) = line.trim_start().strip_prefix('#').map(str::trim_start) else { continue };
        if w.starts_with("if") {
            open.push(i);
        } else if w.starts_with("el") {
            if let Some(&at) = open.last() {
                others.insert(at);
            }
        } else if w.starts_with("endif") {
            open.pop();
        }
    }
    let blank = |line: &str| line.chars().map(|c| if c.is_whitespace() { c } else { ' ' }).collect::<String>();
    let mut out = String::with_capacity(source.len());
    // For each `#if` that holds the line: whether its branch now is read, and whether one was
    let mut ifs: Vec<(bool, bool)> = Vec::new();
    let mut continued = false;
    let mut condition = false;
    for (here, line) in source.split_inclusive('\n').enumerate() {
        let reading = ifs.iter().all(|(on, _)| *on);
        if continued {
            continued = line.trim_end().ends_with('\\');
            out.push_str(&if condition || !reading { blank(line) } else { line.to_string() });
            continue;
        }
        let start = line.trim_start();
        let word = start.strip_prefix('#').map(str::trim_start);
        continued = line.trim_end().ends_with('\\');
        condition = true;
        match word {
            Some(w) if w.starts_with("if") => {
                let on = branch_test(w, &defined).unwrap_or(true) || !others.contains(&here) && !w.strip_prefix("if").is_some_and(|r| r.trim() == "0");
                ifs.push((on, on));
            }
            Some(w) if w.starts_with("el") => {
                if let Some((on, taken)) = ifs.last_mut() {
                    // `#else` is passed when no branch before it was, and so is an `#elif` whose
                    // test cannot be told.
                    let pass = w.starts_with("else") || branch_test(w, &defined).unwrap_or(true);
                    *on = !*taken && pass;
                    *taken |= *on;
                }
            }
            Some(w) if w.starts_with("endif") => {
                ifs.pop();
            }
            _ => {
                condition = false;
                out.push_str(&if reading { line.to_string() } else { blank(line) });
                continue;
            }
        }
        out.push_str(&blank(line));
    }
    out
}

/// `PNG_UNUSED(x)` alone on its line, for a macro that writes its own `;`, gets one.
fn end_statements(source: &str, macros: &Macros) -> String {
    if macros.statements.is_empty() {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len() + 64);
    let mut rest = source;
    while !rest.is_empty() {
        let line_end = rest.find('\n').map_or(rest.len(), |e| e + 1);
        let line = &rest[..line_end];
        let start = line.trim_start();
        let name_end = start.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(start.len());
        let name = &start[..name_end];
        if !macros.statements.contains(name) || !start[name_end..].trim_start().starts_with('(') {
            out.push_str(line);
            rest = &rest[line_end..];
            continue;
        }
        // The call may go on over more lines.
        let open = line.len() - start.len() + name_end + start[name_end..].find('(').unwrap_or(0);
        let mut depth = 0;
        let mut close = None;
        for (i, c) in rest[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            out.push_str(line);
            rest = &rest[line_end..];
            continue;
        };
        out.push_str(&rest[..close]);
        let after = rest[close..].trim_start_matches([' ', '\t']);
        if !after.starts_with([';', ')', ',', '{']) {
            out.push(';');
        }
        rest = &rest[close..];
    }
    out
}

/// `png_voidcast(png_byte *, p)` in code: a type is no argument tree-sitter reads, but `0` is.
/// A declaration may name types alone, as `int sail(ship *, int);`.
fn unstar_arguments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut depth = 0usize;
    // Whether each `(` that holds the place opens the arguments of a call in code
    let mut calls: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                i = literal_end(bytes, i);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = source[i + 2..].find("*/").map_or(bytes.len(), |e| i + 2 + e + 2);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i = source[i..].find('\n').map_or(bytes.len(), |e| i + e);
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'(' => {
                let before = source[..i].trim_end();
                let name = &before[before.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |p| p + 1)..];
                let call = depth > 0 && is_name(name) && !KEYWORDS.contains(&name);
                calls.push(call);
            }
            b')' => {
                calls.pop();
            }
            _ => {}
        }
        if !(bytes[i] == b'(' || bytes[i] == b',') || calls.last() != Some(&true) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        let first = j;
        // Names, as `const char` or `png_byte`, then stars
        let mut names = 0;
        loop {
            let end = name_end(bytes, j);
            if end == j || bytes[j].is_ascii_digit() {
                break;
            }
            names += 1;
            j = end;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
        }
        let mut stars = 0;
        while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'*') {
            stars += usize::from(bytes[j] == b'*');
            j += 1;
        }
        // `(png_byte *)` alone is a cast, which tree-sitter reads.
        let after = bytes.get(j).copied();
        if names > 0 && stars > 0 && (after == Some(b',') || after == Some(b')') && bytes[i] == b',') {
            out[first] = b'0';
            for b in &mut out[first + 1..j] {
                *b = b' ';
            }
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

/// The words of C before `(` that are no call
const KEYWORDS: &[&str] = &["if", "while", "for", "switch", "return", "sizeof", "_Alignof", "alignof", "do", "else", "case", "typeof", "__typeof__", "_Generic"];

pub fn read(source: &str, macros: &Macros) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_c::LANGUAGE.into())?;
    let (tree, kept) = reading(&mut parser, source, macros, false)?;
    let source = kept.as_deref().unwrap_or(source);
    let root = tree.root_node();
    let reader = Reader::new(source, false);
    let mut body = Vec::new();
    reader.top(root, &mut body);
    Ok(Module { body, lines: source.lines().count() as Line, has_errors: root.has_error(), ..Module::default() })
}

/// Reads a file of C++.
pub fn read_cpp(source: &str, macros: &Macros) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_cpp::LANGUAGE.into())?;
    let (tree, kept) = reading(&mut parser, source, macros, true)?;
    let source = kept.as_deref().unwrap_or(source);
    let root = tree.root_node();
    let reader = Reader::new(source, true);
    let mut code = Vec::new();
    reader.top(root, &mut code);
    // The file sees its own namespaces, the innermost first.
    let mut own: Vec<(String, Line)> = Vec::new();
    for (space, line) in reader.namespaces.take() {
        let mut space = space.as_str();
        while !space.is_empty() {
            if !own.iter().any(|(s, _)| s == space) {
                own.push((space.to_string(), line));
            }
            space = space.rsplit_once('.').map_or("", |(up, _)| up);
        }
    }
    own.sort_by_key(|(s, _)| std::cmp::Reverse(s.matches('.').count()));
    let mut body: Vec<Stmt> = own.into_iter().map(|(dotted, line)| Stmt::From { dotted, up: OWN, names: Vec::new(), all: true, line }).collect();
    body.extend(code);
    body.extend(reader.parts.take().into_iter().map(|(_, part)| Stmt::Class(part)));
    Ok(Module {
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        spaces: reader.spaces.take(),
        regions: reader.regions.take(),
        ..Module::default()
    })
}

fn children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|c| c.kind() != "comment").collect()
}

/// The code in a branch of `#if`, without its test
fn branch(node: Node) -> Vec<Node> {
    let test = node.child_by_field_name("condition").or_else(|| node.child_by_field_name("name")).map(|c| c.id());
    children(node).into_iter().filter(|c| Some(c.id()) != test).collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn decorator(name: &str, line: Line) -> Expr {
    name_expr(name, line)
}

fn plain(line: Line) -> Expr {
    Expr { line, kind: ExprKind::Plain }
}

struct Reader<'s> {
    source: &'s str,
    /// The grammar is C++'s
    cpp: bool,
    /// C++: the namespace being read, as `a.b`
    space: RefCell<String>,
    /// C++: the namespaces that the file declares, with their lines
    namespaces: RefCell<Vec<(String, Line)>>,
    /// C++: each name declared in a namespace, with the namespace
    spaces: RefCell<Vec<(String, String, usize)>>,
    /// C++: the parts of classes that hold methods written outside them, by the class's path
    parts: RefCell<Vec<(String, Class)>>,
    /// C++: each namespace block, with its first and last lines
    regions: RefCell<Vec<(Line, Line, String)>>,
}

/// What a declarator declares: its name, the line of the name, its type, and the parameters when
/// it declares a function
struct Declared {
    name: String,
    line: Line,
    hint: Option<Expr>,
    params: Option<Vec<Param>>,
}

impl<'s> Reader<'s> {
    fn new(source: &'s str, cpp: bool) -> Self {
        Reader {
            source,
            cpp,
            space: RefCell::default(),
            namespaces: RefCell::default(),
            spaces: RefCell::default(),
            parts: RefCell::default(),
            regions: RefCell::default(),
        }
    }

    fn text(&self, node: Node) -> String {
        self.source[node.byte_range()].to_string()
    }

    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1
    }

    fn end(&self, node: Node) -> Line {
        node.end_position().row as Line + 1
    }

    /// The declarations of a file, or of a branch of `#if` in it
    fn top(&self, node: Node, out: &mut Vec<Stmt>) {
        for child in children(node) {
            self.one_at_top(child, out);
        }
    }

    /// A declaration of a file, with the names it declares in the namespace being read
    fn one_at_top(&self, child: Node, out: &mut Vec<Stmt>) {
        {
            let before = out.len();
            self.declaration_at_top(child, out);
            let space = self.space.borrow().clone();
            // What a namespace inside declares, it records itself.
            if !space.is_empty() && !matches!(child.kind(), "namespace_definition" | "ERROR") {
                let mut spaces = self.spaces.borrow_mut();
                for stmt in &out[before..] {
                    let name = match stmt {
                        // `template <> struct formatter<ship>` declares no name.
                        Stmt::Class(c) if c.name.contains('<') => None,
                        Stmt::Class(c) => Some(c.name.clone()),
                        Stmt::Function(f) if !is_macro(f) => Some(f.name.clone()),
                        Stmt::Assign { targets, .. } => match &targets[0].kind {
                            ExprKind::Name(n) => Some(n.clone()),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(name) = name
                        && !spaces.iter().any(|(n, s, _)| *n == name && *s == space)
                    {
                        spaces.push((name, space.clone(), 0));
                    }
                }
            }
        }
    }

    fn declaration_at_top(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "preproc_include" => {
                let Some(path) = node.child_by_field_name("path") else { return };
                let spec = self.text(path);
                let spec = spec.trim_matches(|c| c == '"' || c == '<' || c == '>').to_string();
                out.push(Stmt::From { dotted: spec, up: 0, names: Vec::new(), all: true, line });
            }
            "preproc_def" => {
                if let Some(name) = node.child_by_field_name("name") {
                    out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: None, value: None });
                }
            }
            "preproc_function_def" => {
                let Some(name) = node.child_by_field_name("name") else { return };
                let params = node
                    .child_by_field_name("parameters")
                    .map(|p| {
                        children(p)
                            .into_iter()
                            .map(|a| Param { name: self.text(a), line: self.line(a), hint: None, default: None, spread: a.kind() != "identifier" })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(Stmt::Function(Function {
                    name: self.text(name),
                    line: self.line(name),
                    end: self.end(node),
                    params,
                    returns: None,
                    decorators: vec![decorator(MACRO, line)],
                    body: Vec::new(),
                    doc: None,
                }));
            }
            "preproc_ifdef" | "preproc_if" | "preproc_else" | "preproc_elif" | "preproc_elifdef" => {
                for child in branch(node) {
                    self.declaration_at_top(child, out);
                }
            }
            "function_definition" => out.extend(self.function_definition(node)),
            "declaration" => self.declaration(node, out, true),
            "type_definition" => self.type_definition(node, out),
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier" => self.type_specifier(node, out),
            "namespace_definition" => {
                let Some(body) = node.child_by_field_name("body") else { return };
                // What an anonymous namespace declares only its file sees, and what an inline one
                // declares is the namespace around's, as `fmt::v11::format` is `fmt::format`.
                let inline = self.text(node).trim_start().starts_with("inline");
                let name = node.child_by_field_name("name").filter(|_| !inline).map(|n| self.path(n).join(".")).unwrap_or_default();
                let outer = self.space.borrow().clone();
                let inner = match (outer.is_empty(), name.is_empty()) {
                    (_, true) => outer.clone(),
                    (true, false) => name,
                    (false, false) => format!("{outer}.{name}"),
                };
                if !inner.is_empty() {
                    self.namespaces.borrow_mut().push((inner.clone(), line));
                    self.regions.borrow_mut().push((line, self.end(node), inner.clone()));
                }
                self.space.replace(inner);
                self.top(body, out);
                self.space.replace(outer);
            }
            "using_declaration" => {
                let Some(target) = children(node).into_iter().last() else { return };
                let mut path = self.path(target);
                let whole = self.text(node);
                if whole.split_whitespace().nth(1) == Some("namespace") {
                    out.push(Stmt::From { dotted: path.join("."), up: SPACE, names: Vec::new(), all: true, line });
                } else if let Some(name) = path.pop()
                    && !path.is_empty()
                {
                    let names = vec![Imported { name: name.clone(), known_as: name, line }];
                    out.push(Stmt::From { dotted: path.join("."), up: SPACE, names, all: false, line });
                }
            }
            "alias_declaration" => {
                let (Some(name), Some(ty)) = (node.child_by_field_name("name"), node.child_by_field_name("type")) else { return };
                let value = self.type_of(ty, out);
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: None, value: Some(value) });
            }
            "namespace_alias_definition" => {
                let Some(name) = node.child_by_field_name("name") else { return };
                let Some(target) = children(node).into_iter().rfind(|c| c.id() != name.id()) else { return };
                let value = self.path_expr(&self.path(target), self.line(target));
                out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: None, value: Some(value) });
            }
            "template_declaration" => {
                for child in children(node).into_iter().filter(|c| c.kind() != "template_parameter_list") {
                    self.declaration_at_top(child, out);
                }
            }
            // C++: tree-sitter may give up on a whole namespace and keep what it could read in it.
            "ERROR" if self.cpp => self.recover(node, out),
            "linkage_specification" => {
                if let Some(body) = node.child_by_field_name("body") {
                    match body.kind() {
                        "declaration_list" => self.top(body, out),
                        _ => self.declaration_at_top(body, out),
                    }
                }
            }
            "expression_statement" => {
                // A macro called at the top of a file, as `PNG_EXPORT(...)`
                for child in children(node) {
                    let e = self.expr(child);
                    out.push(Stmt::Expr(e));
                }
            }
            _ => {}
        }
    }

    fn storage(&self, node: Node) -> Vec<String> {
        children(node).into_iter().filter(|c| c.kind() == "storage_class_specifier").map(|c| self.text(c)).collect()
    }

    /// A function with its code, after the classes its head writes. In C++, one whose name is
    /// `Ship::sail` goes into a part of the class `Ship`.
    fn function_definition(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        let Some(declarator) = node.child_by_field_name("declarator") else { return out };
        let hint = node.child_by_field_name("type").map(|t| self.type_of(t, &mut out));
        if self.cpp
            && let Some(named) = function_name(declarator)
            && named.kind() == "qualified_identifier"
        {
            let mut path = self.path(named);
            let name = path.pop().unwrap_or_default();
            if let Some(class) = path.last().cloned() {
                let method = self.method_definition(node, &class, hint, Some(name));
                let at = path.join(".");
                let mut parts = self.parts.borrow_mut();
                match parts.iter_mut().find(|(p, _)| *p == at) {
                    Some((_, part)) => {
                        part.end = part.end.max(method.end);
                        part.body.push(Stmt::Function(method));
                    }
                    None => {
                        let mut decorators = vec![decorator("partial", method.line), decorator("methods", method.line)];
                        if path.len() > 1 {
                            decorators.push(decorator(&format!("{FOR}{at}"), method.line));
                        }
                        let part = Class { name: class, line: method.line, end: method.end, bases: Vec::new(), decorators, body: vec![Stmt::Function(method)], doc: None };
                        parts.push((at, part));
                    }
                }
                return out;
            }
        }
        let declared = self.declarator(declarator, hint);
        let mut decorators = Vec::new();
        if self.storage(node).iter().any(|s| s == "static") {
            decorators.push(decorator(STATIC, self.line(node)));
        }
        let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
        out.push(Stmt::Function(Function {
            name: declared.name,
            line: declared.line,
            end: self.end(node),
            params: declared.params.unwrap_or_default(),
            returns: declared.hint,
            decorators,
            body,
            doc: None,
        }));
        out
    }

    /// `int x = 1, *y;`, `int sail(int knots);` and `struct ship { ... } fleet[10];`
    fn declaration(&self, node: Node, out: &mut Vec<Stmt>, at_top: bool) {
        let mut types = Vec::new();
        // `auto` says nothing: the value does.
        let hint = node.child_by_field_name("type").map(|t| self.type_of(t, &mut types)).filter(|h| h.kind != ExprKind::Plain);
        out.extend(types);
        let storage = self.storage(node);
        let mut cursor = node.walk();
        let declarators: Vec<Node> = node.children_by_field_name("declarator", &mut cursor).collect();
        for d in declarators {
            let (target, value) = match d.kind() {
                "init_declarator" => (d.child_by_field_name("declarator").unwrap_or(d), d.child_by_field_name("value")),
                // C++: `if (auto s = find())`
                _ => (d, node.child_by_field_name("value")),
            };
            let declared = self.declarator(target, hint.clone());
            if declared.name.is_empty() {
                continue;
            }
            if let Some(params) = declared.params {
                // A function that is only declared, also inside a function
                let mut decorators = vec![decorator(DECLARATION, declared.line)];
                if storage.iter().any(|s| s == "static") {
                    decorators.push(decorator(STATIC, declared.line));
                }
                out.push(Stmt::Function(Function {
                    name: declared.name,
                    line: declared.line,
                    end: self.end(d),
                    params,
                    returns: declared.hint,
                    decorators,
                    body: Vec::new(),
                    doc: None,
                }));
                continue;
            }
            // C++: `Ship s(1, 2);` and `Ship s{1, 2};` make a ship.
            let value = match value {
                Some(v) if self.cpp && matches!(v.kind(), "argument_list" | "initializer_list") => match &declared.hint {
                    Some(h @ Expr { kind: ExprKind::Name(_) | ExprKind::Attr(..), .. }) => {
                        Some(Expr { line: self.line(v), kind: ExprKind::Call(Box::new(Expr { line: self.line(v), ..h.clone() }), self.args(v)) })
                    }
                    _ => Some(Expr { line: self.line(v), kind: ExprKind::List(children(v).into_iter().map(|c| self.expr(c)).collect()) }),
                },
                v => v.map(|v| self.expr(v)),
            };
            // In a function, a declaration says that the name is the function's own, also when its
            // type says nothing, as `int` or `auto`.
            let hint = match declared.hint {
                None if !at_top => Some(name_expr(crate::lang::golang::DECLARES, declared.line)),
                hint => hint,
            };
            out.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint, value });
        }
    }

    /// `typedef struct ship { ... } ship_t, *ship_p;`
    fn type_definition(&self, node: Node, out: &mut Vec<Stmt>) {
        let mut types = Vec::new();
        let Some(ty) = node.child_by_field_name("type") else { return };
        let mut cursor = node.walk();
        let declarators: Vec<Node> = node.children_by_field_name("declarator", &mut cursor).collect();
        // `typedef struct { ... } ship_t;` names the class itself.
        let anonymous = matches!(ty.kind(), "struct_specifier" | "union_specifier" | "enum_specifier")
            && ty.child_by_field_name("name").is_none()
            && ty.child_by_field_name("body").is_some();
        if anonymous && let Some(first) = declarators.first() {
            let declared = self.declarator(*first, None);
            if !declared.name.is_empty() {
                self.class(ty, &declared.name, out);
                for d in &declarators[1..] {
                    let other = self.declarator(*d, Some(name_expr(&declared.name, declared.line)));
                    out.push(Stmt::Assign { targets: vec![name_expr(&other.name, other.line)], hint: None, value: other.hint });
                }
                return;
            }
        }
        let hint = self.type_of(ty, &mut types);
        out.extend(types);
        for d in declarators {
            let declared = self.declarator(d, Some(hint.clone()));
            if declared.name.is_empty() || declared.params.is_some() {
                continue;
            }
            // `typedef struct ship ship;` names nothing new.
            if matches!(&declared.hint, Some(Expr { kind: ExprKind::Name(n), .. }) if *n == declared.name) {
                continue;
            }
            out.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint: None, value: declared.hint });
        }
    }

    /// A `struct`, `union` or `enum` written with its body
    fn type_specifier(&self, node: Node, out: &mut Vec<Stmt>) {
        let _ = self.type_of(node, out);
    }

    /// The type a node names, with the classes it writes in `out`
    fn type_of(&self, node: Node, out: &mut Vec<Stmt>) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier" => {
                let name = node.child_by_field_name("name").map(|n| match n.kind() {
                    // `template <> struct formatter<ship>` is no class of its own name.
                    "template_type" => self.text(n).split_whitespace().collect(),
                    _ => self.path(n).pop().unwrap_or_default(),
                });
                if node.child_by_field_name("body").is_some() {
                    let name = name.clone().unwrap_or_else(|| format!("{}@{line}", node.kind().trim_end_matches("_specifier")));
                    match self.cpp && node.kind() != "enum_specifier" {
                        true => self.cpp_class(node, &name, out),
                        false => self.class(node, &name, out),
                    }
                    return name_expr(&name, line);
                }
                // `struct ship *` in C, and `class Ship *` in C++, which may name its namespace
                match node.child_by_field_name("name") {
                    Some(n) if self.cpp => self.path_expr(&self.path(n), line),
                    _ => name.map_or(plain(line), |n| name_expr(&n, line)),
                }
            }
            "qualified_identifier" | "namespace_identifier" => match self.held(node) {
                Some(held) => held,
                None => self.path_expr(&self.path(node), line),
            },
            "template_type" => self.held(node).unwrap_or_else(|| {
                let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                name_expr(&name, line)
            }),
            "type_identifier" | "primitive_type" => name_expr(&self.text(node), line),
            "sized_type_specifier" => name_expr("int", line),
            "macro_type_specifier" => node.child_by_field_name("type").map_or(plain(line), |t| self.type_of(t, out)),
            "type_descriptor" => node.child_by_field_name("type").map_or(plain(line), |t| self.type_of(t, out)),
            _ => plain(line),
        }
    }

    /// A struct, union or enum with its body
    fn class(&self, node: Node, name: &str, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let Some(body) = node.child_by_field_name("body") else { return };
        let mut fields = Vec::new();
        if node.kind() == "enum_specifier" && self.cpp && (self.text(node).starts_with("enum class") || self.text(node).starts_with("enum struct")) {
            // C++: the constants of `enum class Color` are `Color::Red`.
            for e in children(body).into_iter().filter(|e| e.kind() == "enumerator") {
                if let Some(n) = e.child_by_field_name("name") {
                    let value = e.child_by_field_name("value").map(|v| self.expr(v));
                    fields.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: Some(name_expr(name, line)), value });
                }
            }
            out.push(Stmt::Class(Class { name: name.to_string(), line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body: fields, doc: None }));
            return;
        }
        if node.kind() == "enum_specifier" {
            // The constants of an enum are names of the file.
            for e in children(body).into_iter().filter(|e| e.kind() == "enumerator") {
                if let Some(n) = e.child_by_field_name("name") {
                    let value = e.child_by_field_name("value").map(|v| self.expr(v));
                    out.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: Some(name_expr("int", line)), value });
                }
            }
            out.push(Stmt::Class(Class { name: name.to_string(), line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body: fields, doc: None }));
            return;
        }
        let mut inner = Vec::new();
        self.fields(body, &mut fields, &mut inner);
        out.extend(inner);
        out.push(Stmt::Class(Class { name: name.to_string(), line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body: fields, doc: None }));
    }

    /// The fields of a struct. A struct written inside it is a class of the file, as C has it.
    fn fields(&self, body: Node, fields: &mut Vec<Stmt>, inner: &mut Vec<Stmt>) {
        self.fields_of(&children(body), fields, inner);
    }

    fn fields_of(&self, nodes: &[Node], fields: &mut Vec<Stmt>, inner: &mut Vec<Stmt>) {
        for &f in nodes {
            match f.kind() {
                "field_declaration" => {
                    let Some(ty) = f.child_by_field_name("type") else { continue };
                    let hint = self.type_of(ty, inner);
                    let mut cursor = f.walk();
                    let declarators: Vec<Node> = f.children_by_field_name("declarator", &mut cursor).collect();
                    if declarators.is_empty() {
                        // An anonymous struct or union inside: its fields are this one's.
                        if let Some(Stmt::Class(c)) = inner.last().cloned()
                            && matches!(&hint.kind, ExprKind::Name(n) if *n == c.name)
                            && c.name.contains('@')
                        {
                            inner.pop();
                            fields.extend(c.body);
                        }
                        continue;
                    }
                    for d in declarators {
                        let declared = self.declarator(d, Some(hint.clone()));
                        if !declared.name.is_empty() {
                            let hint = if declared.params.is_some() { None } else { declared.hint };
                            fields.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint, value: None });
                        }
                    }
                }
                "preproc_ifdef" | "preproc_if" | "preproc_else" | "preproc_elif" | "preproc_elifdef" => {
                    self.fields_of(&branch(f), fields, inner);
                }
                _ => {}
            }
        }
    }

    /// What a declarator declares. A pointer is the thing it points to, and an array a list.
    fn declarator(&self, node: Node, hint: Option<Expr>) -> Declared {
        let line = self.line(node);
        match node.kind() {
            "identifier" | "field_identifier" | "type_identifier" | "destructor_name" | "operator_name" => {
                Declared { name: self.text(node), line, hint, params: None }
            }
            // `int Ship::count = 0;` and `template<> void sail<int>()`
            "qualified_identifier" | "template_function" => Declared { name: self.path(node).pop().unwrap_or_default(), line, hint, params: None },
            // `Ship &s` and `Ship &&s` are a ship.
            "reference_declarator" => match children(node).into_iter().rfind(|c| c.kind().ends_with("declarator") || c.kind().ends_with("identifier") || c.kind() == "qualified_identifier") {
                Some(inner) => self.declarator(inner, hint),
                None => Declared { name: String::new(), line, hint, params: None },
            },
            "pointer_declarator" | "parenthesized_declarator" | "attributed_declarator" | "init_declarator" => {
                match node.child_by_field_name("declarator").or_else(|| children(node).into_iter().rfind(|c| c.kind().ends_with("declarator") || c.kind().ends_with("identifier"))) {
                    Some(inner) => self.declarator(inner, hint),
                    None => Declared { name: String::new(), line, hint, params: None },
                }
            }
            "array_declarator" => {
                let list = hint.map(|h| Expr { line, kind: ExprKind::Index(Box::new(name_expr(ARRAY, line)), vec![h]) });
                match node.child_by_field_name("declarator") {
                    Some(inner) => self.declarator(inner, list),
                    None => Declared { name: String::new(), line, hint: list, params: None },
                }
            }
            "function_declarator" => {
                let params = node.child_by_field_name("parameters").map(|p| self.params(p)).unwrap_or_default();
                let inner = node.child_by_field_name("declarator");
                // `int (*handler)(int)` is a variable that holds a function, and `int (sail)(int)`
                // a function.
                if let Some(inner) = inner
                    && inner.kind() == "parenthesized_declarator"
                    && children(inner).iter().any(|c| c.kind() == "pointer_declarator")
                {
                    let declared = self.declarator(inner, None);
                    return Declared { params: None, ..declared };
                }
                match inner {
                    Some(inner) => {
                        let declared = self.declarator(inner, hint);
                        Declared { params: Some(params), ..declared }
                    }
                    None => Declared { name: String::new(), line, hint, params: Some(params) },
                }
            }
            _ => Declared { name: String::new(), line, hint, params: None },
        }
    }

    fn params(&self, node: Node) -> Vec<Param> {
        let mut out = Vec::new();
        for p in children(node) {
            match p.kind() {
                "parameter_declaration" | "optional_parameter_declaration" => {
                    let hint = p.child_by_field_name("type").map(|t| self.type_of(t, &mut Vec::new())).filter(|h| h.kind != ExprKind::Plain);
                    let declared = match p.child_by_field_name("declarator") {
                        Some(d) => self.declarator(d, hint),
                        None => {
                            // `void` alone takes nothing.
                            if matches!(&hint, Some(Expr { kind: ExprKind::Name(n), .. }) if n == "void") {
                                continue;
                            }
                            Declared { name: String::new(), line: self.line(p), hint, params: None }
                        }
                    };
                    let default = p.child_by_field_name("default_value").map(|v| self.expr(v));
                    out.push(Param { name: declared.name, line: declared.line, hint: declared.hint, default, spread: false });
                }
                "variadic_parameter" | "variadic_parameter_declaration" => {
                    out.push(Param { name: "...".into(), line: self.line(p), hint: None, default: None, spread: true })
                }
                _ => {}
            }
        }
        out
    }

    // ---------- code ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for child in children(node) {
            self.statement(child, &mut out);
        }
        out
    }

    fn body_of(&self, node: Option<Node>) -> Vec<Stmt> {
        let mut out = Vec::new();
        if let Some(n) = node {
            match n.kind() {
                "compound_statement" => out = self.block(n),
                _ => self.statement(n, &mut out),
            }
        }
        out
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "compound_statement" => out.extend(self.block(node)),
            "declaration" => self.declaration(node, out, false),
            "type_definition" => self.type_definition(node, out),
            "struct_specifier" | "union_specifier" | "enum_specifier" => self.type_specifier(node, out),
            "expression_statement" => {
                for child in children(node) {
                    self.expression_statement(child, out);
                }
            }
            "return_statement" => {
                let value = children(node).into_iter().next().map(|v| self.expr(v));
                out.push(Stmt::Return(value, line));
            }
            "if_statement" => {
                let test = self.condition(node.child_by_field_name("condition"), out, line);
                let body = self.body_of(node.child_by_field_name("consequence"));
                let other = node
                    .child_by_field_name("alternative")
                    .map(|a| {
                        let inner = children(a).into_iter().next();
                        self.body_of(inner)
                    })
                    .unwrap_or_default();
                out.push(Stmt::If { test, body, other });
            }
            "while_statement" | "do_statement" => {
                let test = self.condition(node.child_by_field_name("condition"), out, line);
                let body = self.body_of(node.child_by_field_name("body"));
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "for_statement" => {
                let mut body = Vec::new();
                if let Some(init) = node.child_by_field_name("initializer") {
                    match init.kind() {
                        "declaration" => self.declaration(init, out, false),
                        _ => self.expression_statement(init, out),
                    }
                }
                let test = node.child_by_field_name("condition").map_or(plain(line), |c| self.expr(c));
                body.extend(self.body_of(node.child_by_field_name("body")));
                if let Some(update) = node.child_by_field_name("update") {
                    self.expression_statement(update, &mut body);
                }
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "switch_statement" => {
                let subject = self.condition(node.child_by_field_name("condition"), out, line);
                out.push(Stmt::Expr(subject));
                out.extend(self.body_of(node.child_by_field_name("body")));
            }
            "case_statement" => {
                for child in children(node) {
                    if node.child_by_field_name("value").is_some_and(|v| v.id() == child.id()) {
                        out.push(Stmt::Expr(self.expr(child)));
                    } else {
                        self.statement(child, out);
                    }
                }
            }
            "labeled_statement" => {
                for child in children(node).into_iter().filter(|c| c.kind() != "statement_identifier") {
                    self.statement(child, out);
                }
            }
            "goto_statement" | "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            "for_range_loop" => {
                let hint = node.child_by_field_name("type").map(|t| self.type_of(t, &mut Vec::new())).filter(|h| h.kind != ExprKind::Plain);
                let declared = node.child_by_field_name("declarator").map(|d| self.declarator(d, hint));
                let over = node.child_by_field_name("right").map_or(plain(line), |r| self.expr(r));
                let mut body = Vec::new();
                let target = match declared {
                    Some(d) if !d.name.is_empty() => {
                        // `for (Ship &s : fleet)` says what `s` is.
                        if let Some(hint) = d.hint {
                            body.push(Stmt::Assign { targets: vec![name_expr(&d.name, d.line)], hint: Some(hint), value: None });
                        }
                        name_expr(&d.name, d.line)
                    }
                    _ => plain(line),
                };
                body.extend(self.body_of(node.child_by_field_name("body")));
                out.push(Stmt::For { target, over, body, other: Vec::new() });
            }
            "try_statement" => {
                let body = self.body_of(node.child_by_field_name("body"));
                let mut catches = Vec::new();
                for c in children(node).into_iter().filter(|c| c.kind() == "catch_clause") {
                    let param = c.child_by_field_name("parameters").map(|p| self.params(p)).and_then(|p| p.into_iter().next());
                    let (error, known_as) = match param {
                        Some(p) => (p.hint, (!p.name.is_empty() && p.name != "...").then_some(p.name)),
                        None => (None, None),
                    };
                    catches.push(Catch { error, known_as, body: self.body_of(c.child_by_field_name("body")) });
                }
                out.push(Stmt::Try { body, catches, other: Vec::new(), last: Vec::new() });
            }
            "throw_statement" => out.push(Stmt::Raise(children(node).into_iter().map(|c| self.expr(c)).collect())),
            "co_return_statement" => out.push(Stmt::Return(children(node).into_iter().next().map(|v| self.expr(v)), line)),
            "class_specifier" => self.type_specifier(node, out),
            "alias_declaration" | "using_declaration" | "namespace_alias_definition" | "template_declaration" => self.declaration_at_top(node, out),
            "preproc_ifdef" | "preproc_if" | "preproc_else" | "preproc_elif" | "preproc_elifdef" => {
                for child in branch(node) {
                    self.statement(child, out);
                }
            }
            "preproc_def" | "preproc_function_def" | "preproc_include" => self.declaration_at_top(node, out),
            "function_definition" => out.extend(self.function_definition(node)),
            _ => {
                if node.kind().ends_with("expression") || node.kind() == "identifier" {
                    self.expression_statement(node, out);
                }
            }
        }
    }

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        match node.kind() {
            "assignment_expression" => {
                let target = node.child_by_field_name("left").map(|l| self.expr(l));
                let value = node.child_by_field_name("right").map(|r| self.expr(r));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                match (target, value) {
                    (Some(t), Some(v)) if op == "=" => out.push(Stmt::Assign { targets: vec![t], hint: None, value: Some(v) }),
                    (Some(t), Some(v)) => out.push(Stmt::Change(t, v)),
                    (t, v) => out.extend(t.into_iter().chain(v).map(Stmt::Expr)),
                }
            }
            "comma_expression" => {
                for child in children(node) {
                    self.expression_statement(child, out);
                }
            }
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => Name(self.text(node)),
            "this" => Name("this".into()),
            "qualified_identifier" => return self.path_expr(&self.path(node), line),
            "template_function" => return node.child_by_field_name("name").map_or(Expr { line, kind: Plain }, |n| self.expr(n)),
            "condition_clause" => return node.child_by_field_name("value").map_or(Expr { line, kind: Plain }, |v| self.expr(v)),
            "new_expression" => {
                let class = node.child_by_field_name("type").map_or(Expr { line, kind: Plain }, |t| self.type_of(t, &mut Vec::new()));
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                return Expr { line: class.line, kind: Call(Box::new(class), args) };
            }
            "delete_expression" | "co_await_expression" | "parameter_pack_expansion" | "fold_expression" => {
                Other(children(node).into_iter().map(|c| self.expr(c)).collect())
            }
            "lambda_expression" => {
                let params = node
                    .child_by_field_name("declarator")
                    .and_then(|d| d.child_by_field_name("parameters"))
                    .map(|p| self.params(p))
                    .unwrap_or_default();
                let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                let f = Function { name: "lambda".into(), line, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None };
                Func(Box::new(f))
            }
            "number_literal" => self.text(node).parse().map_or(Plain, Int),
            // `"PORT"`: its words, which say which setting `getenv("PORT")` reads. A string with an
            // escape, or one joined from pieces, keeps no words.
            "string_literal" => match &children(node)[..] {
                [one] if one.kind() == "string_content" => Text(self.text(*one).to_string()),
                _ => Text(String::new()),
            },
            "concatenated_string" | "raw_string_literal" => Text(String::new()),
            "char_literal" => Plain,
            "true" | "false" | "null" => Plain,
            "parenthesized_expression" => return children(node).into_iter().next().map_or(Expr { line, kind: Plain }, |c| self.expr(c)),
            "call_expression" => {
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                // C++: `std::make_unique<Ship>(...)` makes a ship, and `static_cast<Ship *>(x)` is a ship.
                if let Some(f) = node.child_by_field_name("function")
                    && let Some((name, ty)) = self.templated(f)
                {
                    match name.as_str() {
                        "make_unique" | "make_shared" | "allocate_shared" => {
                            return Expr { line: ty.line, kind: Call(Box::new(ty), args) };
                        }
                        "static_cast" | "dynamic_cast" | "reinterpret_cast" | "const_cast" | "static_pointer_cast" | "dynamic_pointer_cast" => {
                            let value = args.into_iter().next().map_or(Expr { line, kind: Plain }, |a| a.value);
                            return Expr { line, kind: Cast(Box::new(value), Box::new(ty)) };
                        }
                        _ => {}
                    }
                }
                let function = node.child_by_field_name("function").map_or(Expr { line, kind: Plain }, |f| self.expr(f));
                // The line of a call is the line of its name.
                return Expr { line: function.line, kind: Call(Box::new(function), args) };
            }
            "field_expression" => {
                let base = node.child_by_field_name("argument").map_or(Expr { line, kind: Plain }, |a| self.expr(a));
                let field = node.child_by_field_name("field");
                let at = field.map_or(line, |f| self.line(f));
                let name = field.map(|f| self.path(f).pop().unwrap_or_default()).unwrap_or_default();
                return Expr { line: at, kind: Attr(Box::new(base), name) };
            }
            "subscript_expression" => {
                let base = node.child_by_field_name("argument").map_or(Expr { line, kind: Plain }, |a| self.expr(a));
                let index = match node.child_by_field_name("index").or_else(|| node.child_by_field_name("indices")) {
                    Some(i) if i.kind() == "subscript_argument_list" => children(i).into_iter().next().map_or(Expr { line, kind: Plain }, |c| self.expr(c)),
                    Some(i) => self.expr(i),
                    None => Expr { line, kind: Plain },
                };
                Index(Box::new(base), vec![index])
            }
            "pointer_expression" => {
                // `*p` is what `p` points to, and `&x` the place of `x`: both are `x` here.
                return node.child_by_field_name("argument").map_or(Expr { line, kind: Plain }, |a| self.expr(a));
            }
            "cast_expression" => {
                let hint = node.child_by_field_name("type").map_or(Expr { line, kind: Plain }, |t| self.type_of(t, &mut Vec::new()));
                let value = node.child_by_field_name("value").map_or(Expr { line, kind: Plain }, |v| self.expr(v));
                Cast(Box::new(value), Box::new(hint))
            }
            "assignment_expression" => {
                let left = node.child_by_field_name("left").map_or(Expr { line, kind: Plain }, |l| self.expr(l));
                let right = node.child_by_field_name("right").map_or(Expr { line, kind: Plain }, |r| self.expr(r));
                Other(vec![left, right])
            }
            "binary_expression" => {
                let left = node.child_by_field_name("left").map_or(Expr { line, kind: Plain }, |l| self.expr(l));
                let right = node.child_by_field_name("right").map_or(Expr { line, kind: Plain }, |r| self.expr(r));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                Binary(op, Box::new(left), Box::new(right))
            }
            "conditional_expression" => {
                let test = node.child_by_field_name("condition").map_or(Expr { line, kind: Plain }, |c| self.expr(c));
                let yes = node.child_by_field_name("consequence").map_or(Expr { line, kind: Plain }, |c| self.expr(c));
                let no = node.child_by_field_name("alternative").map_or(Expr { line, kind: Plain }, |c| self.expr(c));
                Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) }
            }
            "sizeof_expression" | "alignof_expression" | "offsetof_expression" => {
                Other(node.child_by_field_name("value").map(|v| self.expr(v)).into_iter().collect())
            }
            "compound_literal_expression" => {
                let hint = node.child_by_field_name("type").map_or(Expr { line, kind: Plain }, |t| self.type_of(t, &mut Vec::new()));
                // C++: `Ship{1, 2}` makes a ship.
                if self.cpp {
                    let args = node.child_by_field_name("value").map(|v| self.args(v)).unwrap_or_default();
                    return Expr { line: hint.line, kind: Call(Box::new(hint), args) };
                }
                let value = node.child_by_field_name("value").map_or(Expr { line, kind: Plain }, |v| self.expr(v));
                Cast(Box::new(value), Box::new(hint))
            }
            "initializer_list" => List(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "initializer_pair" => {
                return node.child_by_field_name("value").map_or(Expr { line, kind: Plain }, |v| self.expr(v));
            }
            "unary_expression" | "update_expression" | "comma_expression" | "generic_expression" | "gnu_asm_expression" | "extension_expression" => {
                Other(children(node).into_iter().filter(|c| c.kind() != "type_descriptor").map(|c| self.expr(c)).collect())
            }
            _ => Plain,
        };
        Expr { line, kind }
    }

    fn args(&self, node: Node) -> Vec<Arg> {
        children(node).into_iter().map(|a| Arg { name: None, spread: false, value: self.expr(a) }).collect()
    }

    // ---------- C++ ----------

    /// The declarations that tree-sitter read inside code it could not, with the namespaces that
    /// its `namespace a {` and `}` open and close
    fn recover(&self, node: Node, out: &mut Vec<Stmt>) {
        let start = self.space.borrow().clone();
        let mut cursor = node.walk();
        let kids: Vec<Node> = node.children(&mut cursor).collect();
        // For each `{`: the namespace around it and the line it opens on, when it opens one
        let mut braces: Vec<Option<(String, Line)>> = Vec::new();
        let mut head: Option<(bool, String)> = None;
        for (i, k) in kids.iter().enumerate() {
            match k.kind() {
                "namespace" => {
                    let inline = i > 0 && self.text(kids[i - 1]) == "inline";
                    head = Some((inline, String::new()));
                }
                "namespace_identifier" | "nested_namespace_specifier" | "identifier" if head.is_some() => {
                    if let Some((_, name)) = head.as_mut() {
                        *name = self.path(*k).join(".");
                    }
                }
                "{" => match head.take() {
                    Some((inline, name)) => {
                        let outer = self.space.borrow().clone();
                        let inner = match (outer.is_empty(), name.is_empty() || inline) {
                            (_, true) => outer.clone(),
                            (true, false) => name,
                            (false, false) => format!("{outer}.{name}"),
                        };
                        if !inner.is_empty() {
                            self.namespaces.borrow_mut().push((inner.clone(), self.line(*k)));
                        }
                        self.space.replace(inner);
                        braces.push(Some((outer, self.line(*k))));
                    }
                    None => braces.push(None),
                },
                "}" => {
                    if let Some(Some((outer, from))) = braces.pop() {
                        let inner = self.space.replace(outer);
                        if !inner.is_empty() {
                            self.regions.borrow_mut().push((from, self.line(*k), inner));
                        }
                    }
                }
                "declaration_list" if head.is_some() => {
                    let (inline, name) = head.take().unwrap_or_default();
                    let outer = self.space.borrow().clone();
                    let inner = match (outer.is_empty(), name.is_empty() || inline) {
                        (_, true) => outer.clone(),
                        (true, false) => name,
                        (false, false) => format!("{outer}.{name}"),
                    };
                    if !inner.is_empty() {
                        self.regions.borrow_mut().push((self.line(*k), self.end(*k), inner.clone()));
                    }
                    self.space.replace(inner);
                    self.top(*k, out);
                    self.space.replace(outer);
                }
                _ if k.is_named() => {
                    head = None;
                    self.one_at_top(*k, out);
                }
                _ => {}
            }
        }
        // What is still open goes on to the end of the code tree-sitter could not read.
        while let Some(open) = braces.pop() {
            if let Some((outer, from)) = open {
                let inner = self.space.replace(outer);
                if !inner.is_empty() {
                    self.regions.borrow_mut().push((from, self.end(node), inner));
                }
            }
        }
        self.space.replace(start);
    }

    /// The test of `if`, `while` or `switch`. C++ may declare what it tests, as
    /// `if (auto s = find()) { ... }`.
    fn condition(&self, node: Option<Node>, out: &mut Vec<Stmt>, line: Line) -> Expr {
        let Some(c) = node else { return plain(line) };
        if c.kind() != "condition_clause" {
            return self.expr(c);
        }
        if let Some(init) = c.child_by_field_name("initializer") {
            for child in children(init) {
                self.statement(child, out);
            }
            if init.kind() != "init_statement" {
                self.statement(init, out);
            }
        }
        match c.child_by_field_name("value") {
            Some(v) if v.kind() == "declaration" => {
                let before = out.len();
                self.declaration(v, out, false);
                match out[before..].iter().rev().find_map(|s| match s {
                    Stmt::Assign { targets, .. } => Some(targets[0].clone()),
                    _ => None,
                }) {
                    Some(name) => name,
                    None => plain(line),
                }
            }
            Some(v) => self.expr(v),
            None => plain(line),
        }
    }

    /// The names of a name that may be written with its namespaces and classes: `a::Ship::sail`
    fn path(&self, node: Node) -> Vec<String> {
        match node.kind() {
            "qualified_identifier" => {
                let mut out = node.child_by_field_name("scope").map(|s| self.path(s)).unwrap_or_default();
                out.extend(node.child_by_field_name("name").map(|n| self.path(n)).unwrap_or_default());
                out
            }
            "template_type" | "template_function" | "template_method" => node.child_by_field_name("name").map(|n| self.path(n)).unwrap_or_default(),
            "nested_namespace_specifier" => self.text(node).split("::").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            "dependent_name" | "dependent_type" => children(node).into_iter().last().map(|c| self.path(c)).unwrap_or_default(),
            _ => vec![self.text(node).trim().to_string()],
        }
    }

    /// `a.b.c` of `a::b::c`
    fn path_expr(&self, path: &[String], line: Line) -> Expr {
        let mut names = path.iter().filter(|n| !n.is_empty());
        let Some(first) = names.next() else { return plain(line) };
        let mut e = name_expr(first, line);
        for n in names {
            e = Expr { line, kind: ExprKind::Attr(Box::new(e), n.clone()) };
        }
        e
    }

    /// The name of a template that is called with a type, and that type: `make_unique` and
    /// `Ship` of `std::make_unique<Ship>`
    fn templated(&self, node: Node) -> Option<(String, Expr)> {
        let inner = match node.kind() {
            "qualified_identifier" => node.child_by_field_name("name")?,
            _ => node,
        };
        if inner.kind() != "template_function" {
            return None;
        }
        let name = inner.child_by_field_name("name").map(|n| self.text(n))?;
        let first = children(inner.child_by_field_name("arguments")?).into_iter().next()?;
        Some((name, self.type_of(first, &mut Vec::new())))
    }

    /// What a type that holds another stands for: `std::unique_ptr<Ship>` and
    /// `std::optional<Ship>` are a ship, `std::vector<Ship>` is a list of ships and
    /// `std::map<K, V>` a dictionary
    fn held(&self, node: Node) -> Option<Expr> {
        let line = self.line(node);
        let ty = match node.kind() {
            "qualified_identifier" => node.child_by_field_name("name").filter(|n| n.kind() == "template_type")?,
            "template_type" => node,
            _ => return None,
        };
        let name = ty.child_by_field_name("name").map(|n| self.text(n))?;
        let args: Vec<Expr> = ty.child_by_field_name("arguments").map(children).unwrap_or_default().into_iter().map(|a| self.type_of(a, &mut Vec::new())).collect();
        let first = args.first().cloned();
        match name.as_str() {
            "unique_ptr" | "shared_ptr" | "weak_ptr" | "optional" | "atomic" | "reference_wrapper" | "scoped_ptr" | "intrusive_ptr" => first,
            "vector" | "list" | "deque" | "set" | "multiset" | "unordered_set" | "unordered_multiset" | "array" | "span" | "initializer_list"
            | "forward_list" | "queue" | "stack" | "priority_queue" => Some(Expr { line, kind: ExprKind::Index(Box::new(name_expr(ARRAY, line)), first.into_iter().collect()) }),
            "map" | "unordered_map" | "multimap" | "unordered_multimap" => Some(Expr { line, kind: ExprKind::Index(Box::new(name_expr("dict", line)), args) }),
            _ => None,
        }
    }

    /// A class or struct of C++, with its members
    fn cpp_class(&self, node: Node, name: &str, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let Some(body) = node.child_by_field_name("body") else { return };
        let bases: Vec<Arg> = children(node)
            .into_iter()
            .filter(|c| c.kind() == "base_class_clause")
            .flat_map(children)
            .filter(|c| matches!(c.kind(), "type_identifier" | "qualified_identifier" | "template_type"))
            .map(|t| {
                // `class Ship : public Hull<Ship>` inherits `Hull`.
                let value = match t.kind() {
                    "template_type" => t.child_by_field_name("name").map_or(plain(line), |n| name_expr(&self.text(n), self.line(n))),
                    _ => self.type_of(t, &mut Vec::new()),
                };
                Arg { name: None, spread: false, value }
            })
            .collect();
        let mut members = Vec::new();
        self.members(&children(body), name, &mut members);
        out.push(Stmt::Class(Class { name: name.to_string(), line, end: self.end(node), bases, decorators: Vec::new(), body: members, doc: None }));
    }

    fn members(&self, nodes: &[Node], class: &str, out: &mut Vec<Stmt>) {
        for &m in nodes {
            match m.kind() {
                "field_declaration" | "declaration" => self.member_declaration(m, class, out),
                "function_definition" => {
                    let hint = m.child_by_field_name("type").map(|t| self.type_of(t, out));
                    let f = self.method_definition(m, class, hint, None);
                    out.push(Stmt::Function(f));
                }
                "template_declaration" => {
                    let inner: Vec<Node> = children(m).into_iter().filter(|c| c.kind() != "template_parameter_list").collect();
                    self.members(&inner, class, out);
                }
                "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => self.type_specifier(m, out),
                "alias_declaration" | "type_definition" => self.declaration_at_top(m, out),
                "preproc_ifdef" | "preproc_if" | "preproc_else" | "preproc_elif" | "preproc_elifdef" => self.members(&branch(m), class, out),
                _ => {}
            }
        }
    }

    /// A data member, or a member function declared in the class, as `void sail(int knots);`
    fn member_declaration(&self, m: Node, class: &str, out: &mut Vec<Stmt>) {
        let hint = m.child_by_field_name("type").map(|t| self.type_of(t, out)).filter(|h| h.kind != ExprKind::Plain);
        let is_static = self.storage(m).iter().any(|s| s == "static");
        let mut cursor = m.walk();
        let declarators: Vec<Node> = m.children_by_field_name("declarator", &mut cursor).collect();
        for d in declarators {
            let declared = self.declarator(d, hint.clone());
            if declared.name.is_empty() {
                continue;
            }
            match declared.params {
                Some(params) => {
                    let name = member_name(&declared.name, class);
                    let mut f = self.method(name, declared.line, self.end(d), params, declared.hint, is_static, Vec::new());
                    f.decorators.push(decorator(DECLARATION, declared.line));
                    out.push(Stmt::Function(f));
                }
                None => {
                    let value = m.child_by_field_name("default_value").map(|v| self.expr(v));
                    out.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint: declared.hint, value });
                }
            }
        }
    }

    /// A member function with its code: in its class, or written outside it, when `name` is its
    /// name. A constructor sets the fields that its list of initializers names.
    fn method_definition(&self, node: Node, class: &str, hint: Option<Expr>, name: Option<String>) -> Function {
        let line = self.line(node);
        let declared = node.child_by_field_name("declarator").map(|d| self.declarator(d, hint.filter(|h| h.kind != ExprKind::Plain)));
        let declared = declared.unwrap_or(Declared { name: String::new(), line, hint: None, params: None });
        let name = member_name(&name.unwrap_or(declared.name), class);
        let is_static = self.storage(node).iter().any(|s| s == "static");
        let mut body = Vec::new();
        for list in children(node).into_iter().filter(|c| c.kind() == "field_initializer_list") {
            for init in children(list) {
                let mut parts = children(init).into_iter();
                let (Some(field), args) = (parts.next(), parts.next()) else { continue };
                let at = self.line(field);
                let value = args.map(|a| self.args(a)).unwrap_or_default().into_iter().next().map(|a| a.value);
                let target = Expr { line: at, kind: ExprKind::Attr(Box::new(name_expr("this", at)), self.path(field).pop().unwrap_or_default()) };
                body.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value.unwrap_or(plain(at))) });
            }
        }
        body.extend(node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default());
        self.method(name, declared.line, self.end(node), declared.params.unwrap_or_default(), declared.hint, is_static, body)
    }

    #[allow(clippy::too_many_arguments)]
    fn method(&self, name: String, line: Line, end: Line, params: Vec<Param>, returns: Option<Expr>, is_static: bool, body: Vec<Stmt>) -> Function {
        let mut all = vec![Param { name: "this".into(), line, hint: None, default: None, spread: false }];
        all.extend(params);
        let decorators = if is_static { vec![decorator("classmethod", line)] } else { Vec::new() };
        Function { name, line, end, params: all, returns, decorators, body, doc: None }
    }
}

/// The name of a member function: the class's own name is its constructor, and `~Ship` its
/// destructor.
fn member_name(name: &str, class: &str) -> String {
    match name {
        n if n == class => "constructor".into(),
        n if n.starts_with('~') => "finalize".into(),
        n => n.to_string(),
    }
}

/// The node that names the function a declarator declares, under its pointers and references
fn function_name(node: Node) -> Option<Node> {
    let mut at = node;
    loop {
        match at.kind() {
            "function_declarator" => return at.child_by_field_name("declarator"),
            "pointer_declarator" | "reference_declarator" | "attributed_declarator" | "parenthesized_declarator" => {
                at = at.child_by_field_name("declarator").or_else(|| children(at).into_iter().rfind(|c| c.kind().ends_with("declarator")))?;
            }
            _ => return None,
        }
    }
}

fn is_macro(f: &Function) -> bool {
    f.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == MACRO))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_c(source: &str) -> Result<Module> {
        read(source, &Macros::default())
    }

    fn functions(body: &[Stmt]) -> Vec<&Function> {
        body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    #[test]
    fn reads_functions_declarations_macros_and_includes() {
        let m = read_c("#include \"hull.h\"\n#include <stdio.h>\n#define MAX(a, b) ((a) > (b) ? (a) : (b))\n#define LIMIT 10\nint sail(int knots);\nstatic int helper(void) { return 1; }\nint sail(int knots) {\n  return MAX(knots, helper());\n}\n").unwrap();
        assert!(!m.has_errors);
        let names: Vec<(&str, usize)> = functions(&m.body).iter().map(|f| (f.name.as_str(), f.decorators.len())).collect();
        assert_eq!(names, [("MAX", 1), ("sail", 1), ("helper", 1), ("sail", 0)]);
        let includes: Vec<&str> = m.body.iter().filter_map(|s| if let Stmt::From { dotted, .. } = s { Some(dotted.as_str()) } else { None }).collect();
        assert_eq!(includes, ["hull.h", "stdio.h"]);
    }

    #[test]
    fn a_typedef_of_a_struct_names_the_class() {
        let m = read_c("typedef struct ship { int size; struct hull *hull; } ship_t, *ship_p;\ntypedef struct { int x; } point;\n").unwrap();
        let classes: Vec<&str> = m.body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c.name.as_str()) } else { None }).collect();
        assert_eq!(classes, ["ship", "point"]);
        let aliases: Vec<String> = m
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Assign { targets, .. } => match &targets[0].kind {
                    ExprKind::Name(n) => Some(n.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(aliases, ["ship_t", "ship_p"]);
    }

    #[test]
    fn reads_namespaces_classes_and_methods_written_outside_them() {
        let source = "#include \"hull.h\"\n\
namespace fleet::core {\n\
class Ship : public Hull {\n\
public:\n\
    Ship(int n) : crew_(n) {}\n\
    void sail(int knots);\n\
    static Ship *make();\n\
private:\n\
    int crew_ = 0;\n\
    std::vector<Hull> hulls_;\n\
};\n\
void Ship::sail(int knots) { for (auto &h : hulls_) h.seal(); }\n\
}\n\
using namespace fleet::core;\n\
int main() { auto s = std::make_unique<Ship>(3); s->sail(1); }\n";
        let m = read_cpp(source, &Macros::default()).unwrap();
        assert_eq!(m.spaces, [("Ship".to_string(), "fleet.core".to_string(), 0)]);
        assert_eq!(m.regions, [(2, 13, "fleet.core".to_string())]);
        // The file sees its own namespaces, and `using namespace` opens one.
        let froms: Vec<(&str, usize)> = m.body.iter().filter_map(|s| match s { Stmt::From { dotted, up, .. } => Some((dotted.as_str(), *up)), _ => None }).collect();
        assert_eq!(froms, [("fleet.core", OWN), ("fleet", OWN), ("hull.h", 0), ("fleet.core", SPACE)]);
        let classes: Vec<&Class> = m.body.iter().filter_map(|s| match s { Stmt::Class(c) => Some(c), _ => None }).collect();
        let ship = classes[0];
        assert_eq!(ship.name, "Ship");
        assert!(matches!(&ship.bases[0].value.kind, ExprKind::Name(n) if n == "Hull"));
        let members: Vec<String> = ship.body.iter().map(|s| match s {
            Stmt::Function(f) => format!("{}({})", f.name, f.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(",")),
            Stmt::Assign { targets, .. } => format!("{:?}", targets[0].kind),
            _ => String::new(),
        }).collect();
        assert_eq!(members, ["constructor(this,n)", "sail(this,knots)", "make(this)", "Name(\"crew_\")", "Name(\"hulls_\")"]);
        // `void Ship::sail()` goes into a part of the class that holds methods.
        let part = classes[1];
        let marks: Vec<String> = part.decorators.iter().map(|d| format!("{:?}", d.kind)).collect();
        assert_eq!((part.name.as_str(), marks.len()), ("Ship", 2));
        assert!(matches!(&part.body[0], Stmt::Function(f) if f.name == "sail" && f.params[0].name == "this"));
        // `std::make_unique<Ship>(3)` makes a ship.
        let main = m.body.iter().find_map(|s| match s { Stmt::Function(f) if f.name == "main" => Some(f), _ => None }).unwrap();
        assert!(matches!(&main.body[0], Stmt::Assign { value: Some(Expr { kind: ExprKind::Call(f, _), .. }), .. } if matches!(&f.kind, ExprKind::Name(n) if n == "Ship")));
    }

    #[test]
    fn a_macro_that_opens_a_namespace_is_read_through() {
        let macros = macros([("fmt/base.h", "#define FMT_BEGIN_NAMESPACE namespace fmt { inline namespace v12 {\n#define FMT_END_NAMESPACE } }\n#define FMT_NODISCARD [[nodiscard]]\n")]);
        let source = "FMT_BEGIN_NAMESPACE\nnamespace detail { class buffer {}; }\nFMT_NODISCARD int format(int x);\nFMT_END_NAMESPACE\n";
        let m = read_cpp(source, &macros).unwrap();
        let mut spaces = m.spaces.clone();
        spaces.sort();
        assert_eq!(spaces, [("buffer".to_string(), "fmt.detail".to_string(), 0), ("format".to_string(), "fmt".to_string(), 0)]);
    }

    #[test]
    fn a_build_with_no_settings_takes_the_else_of_an_option_it_does_not_set() {
        let defined = |name: &str| Some(name == "HAVE_SHIP");
        let source = "#ifndef SHIP_H\n#define SHIP_H\n#ifdef USE_STD\nint a;\n#else\nint b;\n#endif\n#ifdef GENERATED_OPTION\nint c;\n#endif\n#endif\n";
        let kept = default_branches(source, &defined);
        let names: Vec<&str> = kept.lines().map(str::trim).filter(|l| l.starts_with("int")).collect();
        // The guard is passed, `#else` is taken, and a lone `#ifdef` is read.
        assert_eq!(names, ["int b;", "int c;"]);
    }
}
