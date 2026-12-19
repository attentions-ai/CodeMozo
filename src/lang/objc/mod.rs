//! Reads Objective-C with tree-sitter, into the same facts as C, with classes as C++ has them.
//!
//! - `#import "Ship.h"` is `#include "Ship.h"`: a file sees what the headers it imports declare,
//!   and what those import in turn. A header `.h` is Objective-C in a repository that has more
//!   `.m` and `.mm` files than C and C++ files. `@import ShipKit;` imports the framework's own
//!   header, `ShipKit/ShipKit.h`.
//! - `@interface Ship : NSObject <Docking>` is a class whose parents are its class and its
//!   protocols, and a `@protocol` is a class too. Properties and instance variables are fields. A
//!   method is named by its whole selector, as `dock:at:`, and gets `self` as its first parameter;
//!   one of the class itself, `+ (Ship *)make`, is marked `classmethod`. A method that a class only
//!   declares is marked `declaration`: it stands for the one written with its code.
//! - `@implementation Ship`, a class extension `@interface Ship ()` and a category
//!   `@interface Ship (Towing)` are parts of the class `Ship`, marked `methods`, as the methods of
//!   C++ written outside their class.
//! - `[ship dock:1 at:pier]` calls `dock:at:` on `ship`. `[Ship alloc]` and `[Ship new]` make a
//!   ship, and `instancetype` is the class of the method. `ship.name` reads the property `name`. A
//!   name alone, as `name`, or `self->name`, is an instance variable, and never a method of that
//!   name. `Ship<Docking> *` is a ship with the methods of `Docking` too. A block is a function.
//! - The words of Apple's headers that tree-sitter cannot read, as `NS_ASSUME_NONNULL_BEGIN` and
//!   `API_AVAILABLE(ios(13))`, are read as spaces, and `typedef NS_ENUM(NSInteger, Speed)` as
//!   `enum Speed`, on the same lines.
//! - The C in the code is read as C is: functions, `static` ones, structs, enums, typedefs and
//!   macros.

use crate::facts::*;
use crate::lang::c::{ARRAY, DECLARATION, MACRO, STATIC};
use crate::types::{Ty, Val, one as one_ty};
use anyhow::{Context, Result};
use tree_sitter::{Node, Parser};
use super::{Modules, Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "Objective-C",
    claims: |name| ends(name, &[".m", ".mm"]),
    read: |source, _| one(read(source)),
    mark: "  // ",
    builtin: |name| BUILTINS.contains(&name) || crate::lang::c::BUILTINS.contains(&name) || name.starts_with("__builtin_") || apple(name),
    modules: Modules::Include,
    includes: true,
    declares: true,
    members_bare: true,
    fields_apart: true,
    classes_in_parts: true,
    methods: Some(method),
    passes_items: Some(passes_items),
    settings: &["getenv", "secure_getenv"],
    setting_maps: &["NSProcessInfo.processInfo.environment", "NSProcessInfo.processInfo().environment()"],
    ..Spec::DEFAULT
};

/// The names of the language and of its runtime, which no code read defines. `Self` is the class
/// of the method that `instancetype` is written in.
/// The words of C that a macro may stand for, as `#define local static`, which name nothing
const WORDS_OF_C: &[&str] = &[
    "static", "const", "extern", "inline", "volatile", "register", "auto", "restrict", "struct", "union", "enum",
    "typedef", "__inline", "__inline__", "__restrict", "__const", "__volatile__", "__unused", "__weak", "__strong",
];

const BUILTINS: &[&str] = &["id", "Class", "SEL", "IMP", "BOOL", "YES", "NO", "nil", "Nil", "instancetype", "Self", "_cmd", "Dict", "typeof", "__typeof__", "__typeof"];

/// A name of Apple's frameworks, as `NSString`, `UIView` or `dispatch_async`
fn apple(name: &str) -> bool {
    let framework = |p: &str| name.strip_prefix(p).and_then(|r| r.chars().next()).is_some_and(|c| c.is_ascii_uppercase());
    ["NS", "CF", "CG", "UI", "CA", "AV", "XCT"].iter().any(|p| framework(p)) || ["dispatch_", "objc_", "kCF", "kCG"].iter().any(|p| name.starts_with(p))
}

/// The classes of Foundation that hold a list of things, as `NSArray<Ship *>`
const LISTS: &[&str] = &["NSArray", "NSMutableArray", "NSSet", "NSMutableSet", "NSOrderedSet", "NSMutableOrderedSet", "NSHashTable", "NSPointerArray"];
/// The classes of Foundation that map keys to values, as `NSDictionary<NSString *, Ship *>`
const MAPS: &[&str] = &["NSDictionary", "NSMutableDictionary", "NSMapTable", "NSCache"];

/// What a method of a Foundation list or map gives back
pub fn method(container: &Ty, name: &str) -> Option<Val> {
    Some(match (container, name) {
        (Ty::Each(v), "firstObject" | "lastObject" | "anyObject" | "objectAtIndex:" | "objectAtIndexedSubscript:" | "member:") => v.clone(),
        (
            Ty::Each(_),
            "copy" | "mutableCopy" | "allObjects" | "filteredArrayUsingPredicate:" | "sortedArrayUsingComparator:" | "sortedArrayUsingDescriptors:"
            | "sortedArrayUsingSelector:" | "arrayByAddingObject:" | "arrayByAddingObjectsFromArray:" | "subarrayWithRange:" | "reverseObjectEnumerator"
            | "objectEnumerator" | "allObjectsFromEnumerator",
        ) => one_ty(container.clone()),
        (Ty::Dict(_, v), "objectForKey:" | "objectForKeyedSubscript:" | "valueForKey:") => v.clone(),
        (Ty::Dict(_, v), "allValues") => one_ty(Ty::Each(v.clone())),
        (Ty::Dict(k, _), "allKeys") => one_ty(Ty::Each(k.clone())),
        (Ty::Dict(..), "copy" | "mutableCopy") => one_ty(container.clone()),
        _ => return None,
    })
}

/// What a method of a Foundation list or map gives the block passed to it
pub fn passes_items(container: &Ty, name: &str) -> Option<Vec<Val>> {
    match (container, name) {
        (Ty::Each(v), "enumerateObjectsUsingBlock:" | "enumerateObjectsWithOptions:usingBlock:" | "indexOfObjectPassingTest:" | "indexesOfObjectsPassingTest:") => {
            Some(vec![v.clone()])
        }
        (Ty::Each(v), "sortedArrayUsingComparator:" | "sortUsingComparator:") => Some(vec![v.clone(), v.clone()]),
        (Ty::Dict(k, v), "enumerateKeysAndObjectsUsingBlock:" | "enumerateKeysAndObjectsWithOptions:usingBlock:" | "keysOfEntriesPassingTest:") => {
            Some(vec![k.clone(), v.clone()])
        }
        _ => None,
    }
}

/// The properties of Foundation's lists and maps that code reads with a dot, as
/// `ships.firstObject`, which are methods
const LIST_GETTERS: &[&str] = &["firstObject", "lastObject", "anyObject", "allObjects", "allValues", "allKeys", "reverseObjectEnumerator", "objectEnumerator"];

/// Reads one file of Objective-C
pub fn read(source: &str) -> Result<Module> {
    let text = first_branches(&mend(source));
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_objc::LANGUAGE.into())?;
    let tree = parser.parse(&text, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source: &text };
    let mut body = Vec::new();
    reader.top(root, &mut body);
    Ok(Module { body, lines: source.lines().count() as Line, has_errors: root.has_error(), ..Module::default() })
}

// ---------- the words that tree-sitter must not see ----------

/// The text with the words of Apple's headers that tree-sitter cannot read made into spaces, and
/// `typedef NS_ENUM(NSInteger, Speed)` made into `enum Speed`, and `#ifdef X` into `#if    X`.
/// Every line stays where it was.
pub fn mend(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out: Vec<u8> = bytes.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut out[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let mut i = 0;
    let mut line_start = true;
    while i < bytes.len() {
        let c = bytes[i];
        // A line of the preprocessor, with the lines it goes on to. `#ifdef X` is written
        // `#if    X`, which tree-sitter reads around methods too; every branch is read anyway.
        if line_start && c == b'#' {
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            for word in ["ifdef", "ifndef"] {
                let end = j + word.len();
                if source[j..].starts_with(word) && bytes.get(end).is_some_and(|b| !(b.is_ascii_alphanumeric() || *b == b'_')) {
                    blank(&mut out, j + 2, end);
                }
            }
            while i < bytes.len() && !(bytes[i] == b'\n' && (i == 0 || bytes[i - 1] != b'\\')) {
                i += 1;
            }
            continue;
        }
        if c == b'\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }
        line_start = false;
        // Comments, text and characters stay as they are.
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != c && bytes[i] != b'\n' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if !(c.is_ascii_alphabetic() || c == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let word = &source[start..i];
        // The arguments after the word, as `(ios(13), macos(10.15))`
        let after = |from: usize| -> Option<(usize, usize)> {
            let mut j = from;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if bytes.get(j) != Some(&b'(') {
                return None;
            }
            let open = j;
            let mut depth = 0;
            while j < bytes.len() {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((open, j + 1));
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        };
        if ENUMS.contains(&word)
            && let Some((open, close)) = after(i)
        {
            // `typedef NS_ENUM(NSInteger, Speed) {` is `enum Speed {`, and one with no name `enum {`.
            let args = &source[open + 1..close - 1];
            let name = args.rsplit(',').next().filter(|_| args.contains(',')).map(str::trim).unwrap_or("");
            let typedef = source[..start].trim_end().ends_with("typedef");
            let from = if typedef { source[..start].trim_end().len() - "typedef".len() } else { start };
            let written = format!("enum {name}");
            if written.len() <= close - from && !source[from..close].contains('\n') {
                blank(&mut out, from, close);
                out[from..from + written.len()].copy_from_slice(written.as_bytes());
            }
            i = close;
            continue;
        }
        if hidden(word) {
            let end = if takes_arguments(word) { after(i).map_or(i, |(_, close)| close) } else { i };
            blank(&mut out, start, end);
            i = end;
            continue;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| source.to_string())
}

/// The text with each `#if` that tree-sitter cannot read made into its first branch alone, as a
/// method's first line written once for iOS and once for macOS before one body, or an `if (...) {`
/// that opens inside one `#if` and closes inside another. tree-sitter reads a branch only when it is
/// whole: its brackets close, and it ends where a statement or a definition ends. Every line stays
/// where it was.
pub fn first_branches(source: &str) -> String {
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
    let count = starts.len();
    let line = |n: usize| &source[starts[n]..starts.get(n + 1).copied().unwrap_or(source.len())];
    // The word of a line of the preprocessor, as `if` or `endif`, and what follows it
    let directive = |text: &str| -> Option<(String, String)> {
        let rest = text.trim_start().strip_prefix('#')?.trim_start();
        let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        Some((rest[..end].to_string(), rest[end..].trim().to_string()))
    };
    struct Group {
        /// The lines of its `#if`, `#else` and `#endif`
        lines: Vec<usize>,
        /// The lines of each branch, from and to
        branches: Vec<(usize, usize)>,
        /// `#if 0`, whose first branch is no code
        zero: bool,
    }
    let mut preprocessor = vec![false; count];
    let mut open: Vec<Group> = Vec::new();
    // The groups in the order they close: the inner ones first
    let mut closed: Vec<Group> = Vec::new();
    let mut n = 0;
    while n < count {
        let Some((word, rest)) = directive(line(n)) else {
            n += 1;
            continue;
        };
        let first = n;
        while n + 1 < count && line(n).trim_end().ends_with('\\') {
            n += 1;
        }
        preprocessor[first..=n].iter_mut().for_each(|p| *p = true);
        let these = first..=n;
        match word.as_str() {
            "if" | "ifdef" | "ifndef" => open.push(Group { lines: these.collect(), branches: vec![(n + 1, n + 1)], zero: word == "if" && rest == "0" }),
            "elif" | "elifdef" | "elifndef" | "else" => {
                if let Some(g) = open.last_mut() {
                    g.branches.last_mut().expect("a group has a branch").1 = first;
                    g.lines.extend(these);
                    g.branches.push((n + 1, n + 1));
                }
            }
            "endif" => {
                if let Some(mut g) = open.pop() {
                    g.branches.last_mut().expect("a group has a branch").1 = first;
                    g.lines.extend(these);
                    closed.push(g);
                }
            }
            _ => {}
        }
        n += 1;
    }
    let mut blank = vec![false; count];
    for g in &closed {
        let whole = g.branches.iter().all(|&(from, to)| {
            let code: String = (from..to).filter(|k| !preprocessor[*k] && !blank[*k]).map(line).collect();
            whole_code(&code)
        });
        if whole {
            continue;
        }
        let keep = usize::from(g.zero);
        for &k in &g.lines {
            blank[k] = true;
        }
        for (i, &(from, to)) in g.branches.iter().enumerate() {
            if i != keep {
                blank[from..to].iter_mut().for_each(|b| *b = true);
            }
        }
    }
    if !blank.contains(&true) {
        return source.to_string();
    }
    (0..count).map(|k| if blank[k] { line(k).chars().map(|c| if c == '\n' { c } else { ' ' }).collect() } else { line(k).to_string() }).collect()
}

/// The parameters of a block that says what it gives back, as `^void(Boat *b)`, which are in its type
fn typed_parameters(block: Node) -> Option<Node> {
    let mut at = children(block).into_iter().find(|c| c.kind() == "type_name")?;
    while at.kind() != "abstract_function_declarator" {
        at = children(at).into_iter().find(|c| c.kind().ends_with("declarator"))?;
    }
    at.child_by_field_name("parameters")
}

/// Whether code is whole by itself: its brackets close in order, and it is empty or ends as a
/// statement or a definition does, with `;`, `}` or `@end`
fn whole_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    let mut depth = [0i32; 3];
    let mut last = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'"' | b'\'' => {
                i += 1;
                while i < bytes.len() && bytes[i] != c && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'{' | b'(' | b'[' => depth[usize::from(c != b'{') + usize::from(c == b'[')] += 1,
            b'}' | b')' | b']' => {
                let d = &mut depth[usize::from(c != b'}') + usize::from(c == b']')];
                *d -= 1;
                if *d < 0 {
                    return false;
                }
            }
            _ => {}
        }
        if !c.is_ascii_whitespace() {
            last = Some(i);
        }
        i += 1;
    }
    depth == [0; 3] && last.is_none_or(|l| matches!(bytes[l], b';' | b'}') || code[..=l].ends_with("@end"))
}

/// The macros that make an enum of a type and a name, as `NS_ENUM(NSInteger, Speed)`
const ENUMS: &[&str] = &["NS_ENUM", "NS_OPTIONS", "NS_CLOSED_ENUM", "NS_ERROR_ENUM", "CF_ENUM", "CF_OPTIONS", "CF_CLOSED_ENUM", "NS_TYPED_ENUM_TYPE"];

/// A word that only says something to the compiler, as `NS_DESIGNATED_INITIALIZER`,
/// `__attribute__((unused))` or a project's own `KIT_EXTERN`
fn hidden(word: &str) -> bool {
    if matches!(word, "__attribute__" | "__attribute" | "__deprecated" | "__unused" | "__kindof" | "__nullable" | "__nonnull" | "__null_unspecified" | "_Nullable_result") {
        return true;
    }
    let capitals = word.len() > 3 && word.contains('_') && word.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    capitals && WORDS.iter().any(|w| word.contains(w))
}

/// What the words of [`hidden`] hold
const WORDS: &[&str] = &[
    "AVAILABLE", "DEPRECATED", "UNAVAILABLE", "SWIFT", "NONNULL", "NULLABLE", "EXPORT", "EXTERN", "DESIGNATED", "REQUIRES", "PROHIBITED",
    "RETURNS_", "ATTRIBUTE", "NOESCAPE", "NOTHROW", "FORMAT_FUNCTION", "FORMAT_ARGUMENT", "INLINE", "WARN_UNUSED", "NORETURN", "NO_RETURN", "SENDABLE",
    "HEADER_AUDIT", "UI_ACTOR", "MAIN_ACTOR", "TYPED_ENUM", "TYPED_EXTENSIBLE_ENUM", "STRING_ENUM", "ROOT_CLASS", "SUBCLASSING_RESTRICTED", "BRIDGED",
    "OBJC_BOXABLE", "DIRECT", "IGNORE", "ASSUME_", "NS_REFINED", "CF_IMPLICIT_BRIDGING", "API_", "__IOS_", "__OSX_", "__TVOS_", "__WATCHOS_",
];

/// Whether a hidden word is written with arguments, as `API_AVAILABLE(ios(13))`
fn takes_arguments(word: &str) -> bool {
    !matches!(word, "__deprecated" | "__unused" | "__kindof" | "__nullable" | "__nonnull" | "__null_unspecified" | "_Nullable_result")
}

// ---------- the reader ----------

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

fn plain(line: Line) -> Expr {
    Expr { line, kind: ExprKind::Plain }
}

/// What a declarator declares: its name, the line of the name, its type, and the parameters when
/// it declares a function
struct Declared {
    name: String,
    line: Line,
    hint: Option<Expr>,
    params: Option<Vec<Param>>,
}

/// What a class written with `@interface`, `@implementation` or `@protocol` is
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// `@interface Ship : NSObject` or `@protocol Docking`, which declare the class
    Declares,
    /// `@interface Ship ()` or `@interface Ship (Towing)`, which declare more of it
    Adds,
    /// `@implementation Ship`, which writes its code
    Writes,
}

struct Reader<'s> {
    source: &'s str,
}

impl<'s> Reader<'s> {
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
            self.declaration_at_top(child, out);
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
            // `@import DavitKit;` imports the framework's own header, `DavitKit/DavitKit.h`, and
            // `@import Kit.Part;` the header `Kit/Part.h`.
            "module_import" => {
                let parts: Vec<String> = children(node).into_iter().filter(|c| c.kind() == "identifier").map(|c| self.text(c)).collect();
                if let (Some(kit), Some(part)) = (parts.first(), parts.last()) {
                    out.push(Stmt::From { dotted: format!("{kit}/{part}.h"), up: 0, names: Vec::new(), all: true, line });
                }
            }
            "preproc_def" => {
                if let Some(name) = node.child_by_field_name("name") {
                    // `#define NSXMLElement DDXMLElement` gives a class a second name.
                    let value = node.child_by_field_name("value").and_then(|v| {
                        let text = self.text(v);
                        let word = text.split("//").next().unwrap_or("").split("/*").next().unwrap_or("").trim();
                        let one = !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || c == '_') && !word.starts_with(|c: char| c.is_ascii_digit());
                        (one && !WORDS_OF_C.contains(&word) && !(SPEC.builtin)(word)).then(|| name_expr(word, self.line(v)))
                    });
                    out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint: None, value });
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
                    decorators: vec![name_expr(MACRO, line)],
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
            "struct_specifier" | "union_specifier" | "enum_specifier" => {
                let _ = self.type_of(node, out);
            }
            "class_interface" | "category_interface" => self.class(node, self.interface_shape(node), out),
            "class_implementation" | "category_implementation" => self.class(node, Shape::Writes, out),
            "protocol_declaration" => self.class(node, Shape::Declares, out),
            "linkage_specification" => {
                if let Some(body) = node.child_by_field_name("body") {
                    match body.kind() {
                        "declaration_list" => self.top(body, out),
                        _ => self.declaration_at_top(body, out),
                    }
                }
            }
            // What tree-sitter could read inside code that it could not
            "ERROR" => self.top(node, out),
            "expression_statement" => {
                // A macro called at the top of a file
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

    /// A function with its code, after the classes its head writes
    fn function_definition(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        let Some(declarator) = node.child_by_field_name("declarator") else { return out };
        let hint = node.child_by_field_name("type").map(|t| self.type_of(t, &mut out));
        let declared = self.declarator(declarator, hint);
        let mut decorators = Vec::new();
        if self.storage(node).iter().any(|s| s == "static") {
            decorators.push(name_expr(STATIC, self.line(node)));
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
        let hint = node.child_by_field_name("type").map(|t| self.type_of(t, &mut types)).filter(|h| h.kind != ExprKind::Plain);
        out.extend(types);
        let storage = self.storage(node);
        let mut cursor = node.walk();
        let declarators: Vec<Node> = node.children_by_field_name("declarator", &mut cursor).collect();
        for d in declarators {
            let (target, value) = match d.kind() {
                "init_declarator" => (d.child_by_field_name("declarator").unwrap_or(d), d.child_by_field_name("value")),
                _ => (d, None),
            };
            let declared = self.declarator(target, hint.clone());
            if declared.name.is_empty() {
                continue;
            }
            if let Some(params) = declared.params {
                // A function that is only declared, also inside a function
                let mut decorators = vec![name_expr(DECLARATION, declared.line)];
                if storage.iter().any(|s| s == "static") {
                    decorators.push(name_expr(STATIC, declared.line));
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
            let value = value.map(|v| self.expr(v));
            // In a function, a declaration says that the name is the function's own, also when its
            // type says nothing, as `id`.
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
                self.c_class(ty, &declared.name, out);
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
            // A block or a function's type names no class.
            if declared.name.is_empty() || declared.params.is_some() || d.kind() == "block_pointer_declarator" {
                continue;
            }
            // `typedef struct ship ship;` names nothing new.
            if matches!(&declared.hint, Some(Expr { kind: ExprKind::Name(n), .. }) if *n == declared.name) {
                continue;
            }
            out.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint: None, value: declared.hint });
        }
    }

    /// The type a node names, with the classes it writes in `out`. A pointer is the thing it
    /// points to, `id<Docking>` a `Docking`, and `NSArray<Ship *>` a list of ships.
    fn type_of(&self, node: Node, out: &mut Vec<Stmt>) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "struct_specifier" | "union_specifier" | "enum_specifier" => {
                let name = node.child_by_field_name("name").map(|n| self.text(n));
                if node.child_by_field_name("body").is_some() {
                    let name = name.unwrap_or_else(|| format!("{}@{line}", node.kind().trim_end_matches("_specifier")));
                    self.c_class(node, &name, out);
                    return name_expr(&name, line);
                }
                name.map_or(plain(line), |n| name_expr(&n, line))
            }
            "type_identifier" | "primitive_type" | "identifier" => self.named_type(&self.text(node), line),
            "sized_type_specifier" => name_expr("int", line),
            "typedefed_specifier" => match children(node).into_iter().find(|c| c.kind() == "protocol_reference_list") {
                Some(list) => self.protocols(list).into_iter().next().unwrap_or_else(|| plain(line)),
                None => {
                    let text = self.text(node);
                    let word = text.split(|c: char| !(c.is_alphanumeric() || c == '_')).find(|w| !w.is_empty()).unwrap_or("");
                    self.named_type(word, line)
                }
            },
            "generic_specifier" => {
                let parts = children(node);
                let Some(base) = parts.first() else { return plain(line) };
                let base_name = self.text(*base);
                let args: Vec<Expr> = parts[1..].iter().map(|a| self.type_of(*a, &mut Vec::new())).collect();
                if LISTS.contains(&base_name.as_str()) {
                    let item = args.into_iter().next().unwrap_or_else(|| plain(line));
                    return Expr { line, kind: ExprKind::Index(Box::new(name_expr(ARRAY, line)), vec![item]) };
                }
                if MAPS.contains(&base_name.as_str()) {
                    return Expr { line, kind: ExprKind::Index(Box::new(name_expr("Dict", line)), args) };
                }
                // `Ship<Docking> *` is a ship that has the methods of `Docking` too, and `id<Docking>` a
                // `Docking`. In `Box<Ship *> *` the ship is what the box holds: a protocol has no `*`.
                let protocols = parts[1..].iter().zip(args).filter(|(a, _)| !children(**a).iter().any(|c| c.kind().contains("pointer"))).map(|(_, t)| t);
                let mut protocols = protocols.filter(|t| t.kind != ExprKind::Plain);
                match self.type_of(*base, out) {
                    Expr { kind: ExprKind::Plain, .. } => protocols.next().unwrap_or_else(|| plain(line)),
                    ty => protocols.fold(ty, |both, p| Expr { line, kind: ExprKind::Binary("|".into(), Box::new(both), Box::new(p)) }),
                }
            }
            "type_name" | "type_descriptor" | "method_type" => {
                let parts = children(node);
                match parts.iter().find(|c| !matches!(c.kind(), "type_qualifier" | "abstract_pointer_declarator" | "nullability_qualifier" | "ownership_qualifier")) {
                    // A block's type names no class.
                    Some(_) if parts.iter().any(|c| c.kind().contains("block") || c.kind() == "abstract_function_declarator") => plain(line),
                    Some(t) => self.type_of(*t, out),
                    None => plain(line),
                }
            }
            "protocol_reference_list" => self.protocols(node).into_iter().next().unwrap_or_else(|| plain(line)),
            "macro_type_specifier" => node.child_by_field_name("type").map_or(plain(line), |t| self.type_of(t, out)),
            // `typeof(Davit) *` is a davit, and `typeof(self)` the class of the method. The type of a
            // variable, as in `typeof(weakSelf)`, is its value's.
            "typeof_specifier" => match &children(node)[..] {
                [inner] if self.text(*inner) == "self" => self.named_type("instancetype", line),
                [inner] if inner.kind() == "identifier" => self.named_type(&self.text(*inner), line),
                _ => plain(line),
            },
            _ => plain(line),
        }
    }

    /// A type by its name: `id` says nothing, and `instancetype` is the class
    fn named_type(&self, name: &str, line: Line) -> Expr {
        match name {
            "" | "id" | "void" => plain(line),
            "instancetype" => name_expr("Self", line),
            _ => name_expr(name, line),
        }
    }

    /// The protocols of `<Docking, NSCopying>`
    fn protocols(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for c in children(node) {
            match c.kind() {
                "identifier" | "type_identifier" => out.push(name_expr(&self.text(c), self.line(c))),
                _ => out.extend(self.protocols(c)),
            }
        }
        out
    }

    /// A C struct, union or enum with its body
    fn c_class(&self, node: Node, name: &str, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let Some(body) = node.child_by_field_name("body") else { return };
        let mut fields = Vec::new();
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
        self.fields_of(&children(body), &mut fields, &mut inner);
        out.extend(inner);
        out.push(Stmt::Class(Class { name: name.to_string(), line, end: self.end(node), bases: Vec::new(), decorators: Vec::new(), body: fields, doc: None }));
    }

    /// The fields of a struct, or the instance variables and properties of a class. A struct
    /// written inside one is a class of the file, as C has it.
    fn fields_of(&self, nodes: &[Node], fields: &mut Vec<Stmt>, inner: &mut Vec<Stmt>) {
        for &f in nodes {
            match f.kind() {
                // An instance variable inside `#if` is a declaration to tree-sitter.
                "field_declaration" | "struct_declaration" | "declaration" => {
                    let parts = children(f);
                    let Some(ty) = f.child_by_field_name("type").or_else(|| parts.iter().copied().find(|c| !c.kind().ends_with("declarator") && !matches!(c.kind(), "type_qualifier" | "storage_class_specifier" | "attribute_specifier")))
                    else {
                        continue;
                    };
                    let hint = self.type_of(ty, inner);
                    let declarators: Vec<Node> = match f.kind() {
                        "declaration" => f.children_by_field_name("declarator", &mut f.walk()).collect(),
                        _ => parts.iter().copied().filter(|c| c.kind().ends_with("declarator") && c.id() != ty.id()).collect(),
                    };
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
                        let d = if d.kind() == "struct_declarator" { children(d).into_iter().next().unwrap_or(d) } else { d };
                        let declared = self.declarator(d, Some(hint.clone()).filter(|h| h.kind != ExprKind::Plain));
                        if !declared.name.is_empty() {
                            let hint = if declared.params.is_some() { None } else { declared.hint };
                            fields.push(Stmt::Assign { targets: vec![name_expr(&declared.name, declared.line)], hint, value: None });
                        }
                    }
                }
                "instance_variables" | "instance_variable" | "property_declaration" | "visibility_specification" => {
                    self.fields_of(&children(f), fields, inner);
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
            "identifier" | "field_identifier" | "type_identifier" => Declared { name: self.text(node), line, hint, params: None },
            "pointer_declarator" | "parenthesized_declarator" | "attributed_declarator" | "init_declarator" | "struct_declarator" | "block_pointer_declarator" => {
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
                // `int (*handler)(int)` and `void (^done)(BOOL)` are variables that hold a function,
                // and `int (sail)(int)` a function.
                if let Some(inner) = inner
                    && inner.kind() == "parenthesized_declarator"
                    && children(inner).iter().any(|c| matches!(c.kind(), "pointer_declarator" | "block_pointer_declarator"))
                {
                    let declared = self.declarator(inner, None);
                    return Declared { params: None, ..declared };
                }
                if inner.is_some_and(|i| i.kind() == "block_pointer_declarator") {
                    let declared = self.declarator(inner.unwrap_or(node), None);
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
                            if p.child_by_field_name("type").is_some_and(|t| self.text(t) == "void") {
                                continue;
                            }
                            Declared { name: String::new(), line: self.line(p), hint, params: None }
                        }
                    };
                    let hint = if declared.params.is_some() { None } else { declared.hint };
                    out.push(Param { name: declared.name, line: declared.line, hint, default: None, spread: false });
                }
                "variadic_parameter" | "variadic_parameter_declaration" => {
                    out.push(Param { name: "...".into(), line: self.line(p), hint: None, default: None, spread: true })
                }
                _ => {}
            }
        }
        out
    }

    // ---------- classes ----------

    /// Whether an `@interface` declares its class, or adds to one: `@interface Ship ()` and
    /// `@interface Ship (Towing)`
    fn interface_shape(&self, node: Node) -> Shape {
        let mut cursor = node.walk();
        let adds = node.child_by_field_name("category").is_some() || node.children(&mut cursor).any(|c| c.kind() == "(");
        if adds { Shape::Adds } else { Shape::Declares }
    }

    /// A class: its name, its parents, its fields and its methods. A part of a class is marked
    /// `methods`.
    fn class(&self, node: Node, shape: Shape, out: &mut Vec<Stmt>) {
        let parts = children(node);
        let Some(name) = parts.iter().find(|c| c.kind() == "identifier") else { return };
        let class = self.text(*name);
        let line = self.line(*name);
        let superclass = node.child_by_field_name("superclass");
        let mut bases = Vec::new();
        if let Some(s) = superclass {
            bases.push(Arg { name: None, spread: false, value: name_expr(&self.text(s), self.line(s)) });
        }
        // The protocols come after the class's parent, or its name: what comes before them are the
        // parameters of a generic class, as `@interface Box<ObjectType>`.
        let after = superclass.unwrap_or(*name).end_byte();
        for list in parts.iter().filter(|c| matches!(c.kind(), "parameterized_arguments" | "protocol_reference_list") && c.start_byte() >= after) {
            for p in self.protocols(*list) {
                bases.push(Arg { name: None, spread: false, value: p });
            }
        }
        let mut body = Vec::new();
        let mut inner = Vec::new();
        self.members(&parts, &class, shape, &mut body, &mut inner, out);
        out.extend(inner);
        let decorators = match shape {
            Shape::Declares => Vec::new(),
            Shape::Adds | Shape::Writes => vec![name_expr("methods", line)],
        };
        out.push(Stmt::Class(Class { name: class, line, end: self.end(node), bases, decorators, body, doc: None }));
    }

    /// The fields and methods of a class, with the C it writes among them in `out`
    fn members(&self, nodes: &[Node], class: &str, shape: Shape, body: &mut Vec<Stmt>, inner: &mut Vec<Stmt>, out: &mut Vec<Stmt>) {
        for &m in nodes {
            match m.kind() {
                "instance_variables" | "property_declaration" => self.fields_of(&[m], body, inner),
                "method_declaration" => body.push(Stmt::Function(self.method(m, shape))),
                "method_definition" => body.push(Stmt::Function(self.method(m, Shape::Writes))),
                "implementation_definition" | "qualified_protocol_interface_declaration" | "class_interface_body" | "implementation_body" => {
                    self.members(&children(m), class, shape, body, inner, out)
                }
                "preproc_ifdef" | "preproc_if" | "preproc_else" | "preproc_elif" | "preproc_elifdef" => {
                    self.members(&branch(m), class, shape, body, inner, out)
                }
                "function_definition" | "declaration" | "type_definition" | "preproc_def" | "preproc_function_def" | "preproc_include" => {
                    self.declaration_at_top(m, out)
                }
                _ => {}
            }
        }
    }

    /// A method, named by its whole selector: `- (void)dock:(int)n at:(Pier *)p` is `dock:at:`
    fn method(&self, node: Node, shape: Shape) -> Function {
        let line = self.line(node);
        let mut cursor = node.walk();
        let all: Vec<Node> = node.children(&mut cursor).collect();
        let of_class = all.first().is_some_and(|c| self.text(*c) == "+");
        let mut returns = None;
        let mut says_id = false;
        let mut selector = String::new();
        let mut first: Option<String> = None;
        let mut at = None;
        let mut keyword: Option<String> = None;
        let mut params = vec![Param { name: "self".into(), line, hint: None, default: None, spread: false }];
        let mut body = Vec::new();
        for c in &all {
            match c.kind() {
                "method_type" if first.is_none() && returns.is_none() => {
                    says_id = self.text(*c).trim_matches(|ch: char| ch == '(' || ch == ')' || ch.is_whitespace()) == "id";
                    returns = Some(self.type_of(*c, &mut Vec::new())).filter(|r| r.kind != ExprKind::Plain);
                }
                // A part of the selector, or a word after its last part, as a macro, which is none
                "identifier" => {
                    if first.is_none() {
                        first = Some(self.text(*c));
                        at = Some(self.line(*c));
                    }
                    keyword = Some(self.text(*c));
                }
                "method_parameter" => {
                    selector.push_str(keyword.take().as_deref().unwrap_or(""));
                    selector.push(':');
                    let hint = children(*c).into_iter().find(|t| t.kind() == "method_type").map(|t| self.type_of(t, &mut Vec::new())).filter(|h| h.kind != ExprKind::Plain);
                    if let Some(n) = children(*c).into_iter().rfind(|t| t.kind() == "identifier") {
                        params.push(Param { name: self.text(n), line: self.line(n), hint, default: None, spread: false });
                    }
                }
                "variadic_parameter" | "..." => params.push(Param { name: "...".into(), line: self.line(*c), hint: None, default: None, spread: true }),
                "compound_statement" => body = self.block(*c),
                _ => {}
            }
        }
        if selector.is_empty() {
            selector = first.unwrap_or_default();
        }
        // An init, or an alloc or new of the class, that gives back `id` gives back an object of its
        // class, as the compiler says. `initWithName:` is an init, and `initialize` is not.
        let family = |word: &str| selector.trim_start_matches('_').strip_prefix(word).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_lowercase()));
        if says_id && if of_class { family("alloc") || family("new") } else { family("init") } {
            returns = Some(self.named_type("instancetype", line));
        }
        let mut decorators = Vec::new();
        if of_class {
            decorators.push(name_expr("classmethod", line));
        }
        if shape != Shape::Writes && node.kind() == "method_declaration" {
            decorators.push(name_expr(DECLARATION, line));
        }
        Function { name: selector, line: at.unwrap_or(line), end: self.end(node), params, returns, decorators, body, doc: None }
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
            "struct_specifier" | "union_specifier" | "enum_specifier" => {
                let _ = self.type_of(node, out);
            }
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
                let test = node.child_by_field_name("condition").map_or(plain(line), |c| self.expr(c));
                let body = self.body_of(node.child_by_field_name("consequence"));
                let other = node
                    .child_by_field_name("alternative")
                    .map(|a| match a.kind() {
                        "else_clause" => self.body_of(children(a).into_iter().next()),
                        _ => self.body_of(Some(a)),
                    })
                    .unwrap_or_default();
                out.push(Stmt::If { test, body, other });
            }
            "while_statement" | "do_statement" => {
                let test = node.child_by_field_name("condition").map_or(plain(line), |c| self.expr(c));
                let body = self.body_of(node.child_by_field_name("body"));
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "for_statement" | "for_in_statement" => self.for_statement(node, out),
            "switch_statement" => {
                let subject = node.child_by_field_name("condition").map_or(plain(line), |c| self.expr(c));
                out.push(Stmt::Expr(subject));
                // Each case is a branch of its own: its `break` ends it, and not the code after the switch.
                let mut cases = Vec::new();
                for child in node.child_by_field_name("body").map(children).unwrap_or_default() {
                    let mut case = Vec::new();
                    self.statement(child, &mut case);
                    match (child.kind(), cases.last_mut()) {
                        ("case_statement", _) | (_, None) => cases.push(case),
                        (_, Some(last)) => last.extend(case),
                    }
                }
                let mut other = Vec::new();
                for case in cases.into_iter().rev() {
                    other = vec![Stmt::If { test: plain(line), body: case, other }];
                }
                out.extend(other);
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
            // `@try { } @catch (NSException *e) { } @finally { }`
            "try_statement" | "objc_try_statement" | "try_block_statement" => {
                let mut body = Vec::new();
                let mut catches = Vec::new();
                let mut last = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "compound_statement" => body.extend(self.block(c)),
                        "catch_clause" | "objc_catch_clause" => {
                            let param = children(c).into_iter().find(|p| p.kind() == "parameter_declaration" || p.kind() == "parameter_list");
                            let param = param.map(|p| if p.kind() == "parameter_list" { self.params(p) } else { self.params(c) }).and_then(|p| p.into_iter().next());
                            let (error, known_as) = match param {
                                Some(p) => (p.hint, (!p.name.is_empty()).then_some(p.name)),
                                None => (None, None),
                            };
                            let inner = children(c).into_iter().find(|b| b.kind() == "compound_statement");
                            catches.push(Catch { error, known_as, body: self.body_of(inner) });
                        }
                        "finally_clause" | "objc_finally_clause" => last = self.body_of(children(c).into_iter().find(|b| b.kind() == "compound_statement")),
                        _ => {}
                    }
                }
                out.push(Stmt::Try { body, catches, other: Vec::new(), last });
            }
            "throw_statement" | "objc_throw_statement" => out.push(Stmt::Raise(children(node).into_iter().map(|c| self.expr(c)).collect())),
            // `@synchronized (self) { }` and `@autoreleasepool { }` run their code.
            "synchronized_statement" | "autoreleasepool_statement" | "objc_synchronized_statement" | "objc_autoreleasepool_statement" => {
                for c in children(node) {
                    match c.kind() {
                        "compound_statement" => out.extend(self.block(c)),
                        _ => out.push(Stmt::Expr(self.expr(c))),
                    }
                }
            }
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

    /// `for (int i = 0; i < n; i++)`, and `for (Ship *s in fleet)`, which says what `s` is
    fn for_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let mut cursor = node.walk();
        let words: Vec<Node> = node.children(&mut cursor).collect();
        if let Some(i) = words.iter().position(|w| w.kind() == "in") {
            let named: Vec<Node> = words[..i].iter().copied().filter(|w| w.is_named()).collect();
            let hint = named.iter().find(|w| !w.kind().ends_with("declarator") && w.kind() != "identifier" && w.kind() != "type_qualifier").map(|t| self.type_of(*t, &mut Vec::new()));
            let target = named.iter().rfind(|w| w.kind().ends_with("declarator") || w.kind() == "identifier").map(|d| self.declarator(*d, hint.clone().filter(|h| h.kind != ExprKind::Plain)));
            let over = words[i + 1..].iter().find(|w| w.is_named()).map_or(plain(line), |o| self.expr(*o));
            let mut body = Vec::new();
            let target = match target {
                Some(d) if !d.name.is_empty() => {
                    if let Some(hint) = d.hint {
                        body.push(Stmt::Assign { targets: vec![name_expr(&d.name, d.line)], hint: Some(hint), value: None });
                    }
                    name_expr(&d.name, d.line)
                }
                _ => plain(line),
            };
            body.extend(self.body_of(node.child_by_field_name("body").or_else(|| words.iter().rev().find(|w| w.kind() == "compound_statement" || w.kind().ends_with("statement")).copied())));
            out.push(Stmt::For { target, over, body, other: Vec::new() });
            return;
        }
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

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        match node.kind() {
            "assignment_expression" => {
                let target = node.child_by_field_name("left").map(|l| self.expr(l));
                let value = node.child_by_field_name("right").map(|r| self.expr(r));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                match (target, value) {
                    // `self = [super init]` keeps the object that `self` is.
                    (Some(Expr { kind: ExprKind::Name(n), .. }), Some(v)) if n == "self" => out.push(Stmt::Expr(v)),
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
            "self" => Name("self".into()),
            "number_literal" => self.text(node).parse().map_or(Plain, Int),
            // `"PORT"` and `@"PORT"`: their words, which say which setting is read. A string with an
            // escape, or one joined from pieces, keeps no words.
            "string_literal" => match &children(node)[..] {
                [one] if one.kind() == "string_content" => Text(self.text(*one).to_string()),
                [] => Text(String::new()),
                _ => Text(String::new()),
            },
            "concatenated_string" | "raw_string_literal" => Text(String::new()),
            "char_literal" | "true" | "false" | "null" | "nil" | "YES" | "NO" | "selector_expression" | "encode_expression" | "protocol_expression" => Plain,
            "parenthesized_expression" | "at_expression" | "boxed_expression" => {
                return children(node).into_iter().next().map_or(plain(line), |c| self.expr(c));
            }
            "array_literal" => List(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "dictionary_literal" => Dict(
                children(node)
                    .into_iter()
                    .filter(|p| p.kind() == "dictionary_pair")
                    .map(|p| {
                        let mut kv = children(p).into_iter().map(|c| self.expr(c));
                        let key = kv.next().unwrap_or_else(|| plain(line));
                        (Some(key), kv.next().unwrap_or_else(|| plain(line)))
                    })
                    .collect(),
            ),
            "message_expression" => return self.message(node),
            "block_literal" => {
                // `^(Boat *b) {...}`, or `^void(Boat *b) {...}`, whose parameters are in its type
                let list = children(node).into_iter().find(|c| c.kind() == "parameter_list").or_else(|| typed_parameters(node));
                let params = list.map(|p| self.params(p)).unwrap_or_default();
                let body = children(node).into_iter().find(|c| c.kind() == "compound_statement").map(|b| self.block(b)).unwrap_or_default();
                let f = Function { name: "lambda".into(), line, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None };
                Func(Box::new(f))
            }
            "call_expression" => {
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                let function = node.child_by_field_name("function").map_or(plain(line), |f| self.expr(f));
                // The line of a call is the line of its name.
                return Expr { line: function.line, kind: Call(Box::new(function), args) };
            }
            "field_expression" => {
                let base = node.child_by_field_name("argument").map_or(plain(line), |a| self.expr(a));
                let field = node.child_by_field_name("field");
                let at = field.map_or(line, |f| self.line(f));
                let name = field.map(|f| self.text(f)).unwrap_or_default();
                // `ships.firstObject` calls the method of the list.
                if LIST_GETTERS.contains(&name.as_str()) {
                    let function = Expr { line: at, kind: Attr(Box::new(base), name) };
                    return Expr { line: at, kind: Call(Box::new(function), Vec::new()) };
                }
                return Expr { line: at, kind: Attr(Box::new(base), name) };
            }
            "subscript_expression" => {
                let base = node.child_by_field_name("argument").map_or(plain(line), |a| self.expr(a));
                let index = node.child_by_field_name("index").map_or(plain(line), |i| self.expr(i));
                Index(Box::new(base), vec![index])
            }
            // `*p` is what `p` points to, and `&x` the place of `x`: both are `x` here.
            "pointer_expression" => return node.child_by_field_name("argument").map_or(plain(line), |a| self.expr(a)),
            "cast_expression" => {
                let hint = node.child_by_field_name("type").map_or(plain(line), |t| self.type_of(t, &mut Vec::new()));
                let value = node.child_by_field_name("value").map_or(plain(line), |v| self.expr(v));
                // `(id)x` says nothing about `x`.
                if hint.kind == Plain {
                    return value;
                }
                Cast(Box::new(value), Box::new(hint))
            }
            "assignment_expression" => {
                let left = node.child_by_field_name("left").map_or(plain(line), |l| self.expr(l));
                let right = node.child_by_field_name("right").map_or(plain(line), |r| self.expr(r));
                Other(vec![left, right])
            }
            "binary_expression" => {
                let left = node.child_by_field_name("left").map_or(plain(line), |l| self.expr(l));
                let right = node.child_by_field_name("right").map_or(plain(line), |r| self.expr(r));
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                Binary(op, Box::new(left), Box::new(right))
            }
            "conditional_expression" => {
                let test = node.child_by_field_name("condition").map_or(plain(line), |c| self.expr(c));
                let yes = node.child_by_field_name("consequence").map_or_else(|| test.clone(), |c| self.expr(c));
                let no = node.child_by_field_name("alternative").map_or(plain(line), |c| self.expr(c));
                Choice { yes: Box::new(yes), test: Box::new(test), no: Box::new(no) }
            }
            "sizeof_expression" | "alignof_expression" | "offsetof_expression" => Other(node.child_by_field_name("value").map(|v| self.expr(v)).into_iter().collect()),
            "compound_literal_expression" => {
                let hint = node.child_by_field_name("type").map_or(plain(line), |t| self.type_of(t, &mut Vec::new()));
                let value = node.child_by_field_name("value").map_or(plain(line), |v| self.expr(v));
                Cast(Box::new(value), Box::new(hint))
            }
            "initializer_list" => List(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "initializer_pair" => return node.child_by_field_name("value").map_or(plain(line), |v| self.expr(v)),
            "unary_expression" | "update_expression" | "comma_expression" | "generic_expression" | "gnu_asm_expression" | "extension_expression" | "statement_expression" => {
                Other(children(node).into_iter().filter(|c| c.kind() != "type_descriptor").map(|c| self.expr(c)).collect())
            }
            _ => Plain,
        };
        Expr { line, kind }
    }

    /// `[ship dock:1 at:pier]` calls `dock:at:` on `ship`, and `[super dock]` the parent's
    /// `dock`. `[Ship alloc]` and `[Ship new]` make a ship.
    fn message(&self, node: Node) -> Expr {
        let line = self.line(node);
        let receiver = node.child_by_field_name("receiver");
        let mut cursor = node.walk();
        let mut parts = Vec::new();
        let mut first = None;
        let mut args = Vec::new();
        for (i, c) in node.children(&mut cursor).enumerate() {
            match node.field_name_for_child(i as u32) {
                Some("receiver") => {}
                Some("method") => {
                    first.get_or_insert(self.line(c));
                    parts.push(self.text(c));
                }
                None if c.is_named() && c.kind() != "comment" => args.push(Arg { name: None, spread: false, value: self.expr(c) }),
                _ => {}
            }
        }
        // `[ship count]` has no arguments, and `[ship dock:1 at:pier]` one after each part.
        let selector: String = if args.is_empty() { parts.concat() } else { parts.iter().map(|p| format!("{p}:")).collect() };
        let at = first.unwrap_or(line);
        let base = match receiver {
            Some(r) if self.text(r) == "super" => Expr { line: at, kind: ExprKind::Call(Box::new(name_expr("super", at)), Vec::new()) },
            Some(r) => self.expr(r),
            None => plain(line),
        };
        if matches!(selector.as_str(), "alloc" | "new" | "allocWithZone:") {
            return Expr { line: at, kind: ExprKind::Call(Box::new(Expr { line: at, ..base }), Vec::new()) };
        }
        let function = Expr { line: at, kind: ExprKind::Attr(Box::new(base), selector) };
        Expr { line: at, kind: ExprKind::Call(Box::new(function), args) }
    }

    fn args(&self, node: Node) -> Vec<Arg> {
        children(node).into_iter().map(|a| Arg { name: None, spread: false, value: self.expr(a) }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class<'a>(body: &'a [Stmt], name: &str) -> &'a Class {
        body.iter()
            .find_map(|s| match s {
                Stmt::Class(c) if c.name == name => Some(c),
                _ => None,
            })
            .unwrap()
    }

    fn methods(c: &Class) -> Vec<&str> {
        c.body
            .iter()
            .filter_map(|s| match s {
                Stmt::Function(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn reads_interfaces_with_their_parents_fields_and_selectors() {
        let m = read(
            "#import \"Hull.h\"\nNS_ASSUME_NONNULL_BEGIN\n@interface Davit : NSObject <Lowering, NSCopying>\n@property (nonatomic, strong) Hull *hull;\n- (instancetype)initWithHull:(Hull *)hull feet:(NSInteger)feet NS_DESIGNATED_INITIALIZER;\n+ (Davit *)standard;\n@end\nNS_ASSUME_NONNULL_END\n",
        )
        .unwrap();
        assert!(!m.has_errors);
        assert!(matches!(&m.body[0], Stmt::From { dotted, all: true, .. } if dotted == "Hull.h"));
        let c = class(&m.body, "Davit");
        assert_eq!(c.line, 3);
        let bases: Vec<_> = c.bases.iter().map(|b| format!("{:?}", b.value.kind)).collect();
        assert_eq!(bases.len(), 3);
        assert!(c.decorators.is_empty());
        assert_eq!(methods(c), ["initWithHull:feet:", "standard"]);
        let Stmt::Function(init) = &c.body[1] else { panic!() };
        assert_eq!(init.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["self", "hull", "feet"]);
        assert!(matches!(&init.returns, Some(Expr { kind: ExprKind::Name(n), .. }) if n == "Self"));
        assert!(init.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == DECLARATION)));
        let Stmt::Function(standard) = &c.body[2] else { panic!() };
        assert!(standard.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "classmethod")));
        assert!(matches!(&c.body[0], Stmt::Assign { targets, hint: Some(Expr { kind: ExprKind::Name(h), .. }), .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "hull") && h == "Hull"));
    }

    #[test]
    fn reads_implementations_and_categories_as_parts() {
        let m = read("@implementation Davit {\n  int _turns;\n}\n- (void)lower:(int)feet by:(int)step {\n  [self.hull settle:feet];\n  _turns += step;\n}\n@end\n@implementation Davit (Towing)\n- (void)tow { [super tow]; }\n@end\n").unwrap();
        assert!(!m.has_errors);
        let parts: Vec<&Class> = m.body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect();
        assert_eq!(parts.len(), 2);
        for p in &parts {
            assert!(p.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "methods")));
        }
        assert_eq!(methods(parts[0]), ["lower:by:"]);
        assert!(matches!(&parts[0].body[0], Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "_turns")));
        let Stmt::Function(lower) = &parts[0].body[1] else { panic!() };
        assert!(!lower.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == DECLARATION)));
        // `[self.hull settle:feet]` calls `settle:` on the field `hull` of `self`.
        let Stmt::Expr(Expr { kind: ExprKind::Call(f, args), line }) = &lower.body[0] else { panic!("{:?}", lower.body[0]) };
        assert_eq!(*line, 5);
        assert_eq!(args.len(), 1);
        assert!(matches!(&f.kind, ExprKind::Attr(base, name) if name == "settle:" && matches!(&base.kind, ExprKind::Attr(_, h) if h == "hull")));
        let Stmt::Function(tow) = &parts[1].body[0] else { panic!() };
        let Stmt::Expr(Expr { kind: ExprKind::Call(f, _), .. }) = &tow.body[0] else { panic!() };
        assert!(matches!(&f.kind, ExprKind::Attr(base, name) if name == "tow" && matches!(&base.kind, ExprKind::Call(s, _) if matches!(&s.kind, ExprKind::Name(n) if n == "super"))));
    }

    #[test]
    fn alloc_and_new_make_an_object() {
        let m = read("void f(void) {\n  Davit *d = [[Davit alloc] initWithFeet:3];\n  Davit *e = [Davit new];\n}\n").unwrap();
        let Stmt::Function(f) = &m.body[0] else { panic!() };
        let Stmt::Assign { value: Some(Expr { kind: ExprKind::Call(init, _), .. }), .. } = &f.body[0] else { panic!() };
        assert!(matches!(&init.kind, ExprKind::Attr(made, name) if name == "initWithFeet:" && matches!(&made.kind, ExprKind::Call(c, a) if a.is_empty() && matches!(&c.kind, ExprKind::Name(n) if n == "Davit"))));
        let Stmt::Assign { value: Some(Expr { kind: ExprKind::Call(c, _), .. }), .. } = &f.body[1] else { panic!() };
        assert!(matches!(&c.kind, ExprKind::Name(n) if n == "Davit"));
    }

    #[test]
    fn a_module_import_is_the_frameworks_own_header() {
        let m = read("@import DavitKit;\n@import Kit.Rigging;\n").unwrap();
        let specs: Vec<&str> = m.body.iter().filter_map(|s| match s { Stmt::From { dotted, .. } => Some(dotted.as_str()), _ => None }).collect();
        assert_eq!(specs, ["DavitKit/DavitKit.h", "Kit/Rigging.h"]);
    }

    #[test]
    fn apple_words_are_read_as_spaces_on_the_same_lines() {
        let text = "typedef NS_ENUM(NSInteger, DVTState) {\n  DVTStateUp,\n};\nFOUNDATION_EXPORT NSString *const DVTName API_AVAILABLE(ios(13));\n#define KIT_EXTERN extern\n";
        let mended = mend(text);
        assert_eq!(mended.lines().count(), text.lines().count());
        assert_eq!(mend("#ifdef DVT_KIT\n#ifndef DVT_SHIP_H\n#  ifdef X\n#ifdefined\n"), "#if    DVT_KIT\n#if     DVT_SHIP_H\n#  if    X\n#ifdefined\n");
        assert!(mended.starts_with("enum DVTState"));
        assert!(!mended.contains("FOUNDATION_EXPORT") && !mended.contains("API_AVAILABLE") && mended.contains("#define KIT_EXTERN extern"));
        let m = read(text).unwrap();
        assert!(!m.has_errors, "{mended}");
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Class(c) if c.name == "DVTState")));
        assert!(m.body.iter().any(|s| matches!(s, Stmt::Assign { targets, .. } if matches!(&targets[0].kind, ExprKind::Name(n) if n == "DVTStateUp"))));
    }

    #[test]
    fn a_list_of_foundation_holds_its_items() {
        let m = read("@interface Deck : NSObject\n@property NSArray<Boat *> *boats;\n@property id<Lowering> spare;\n@end\n").unwrap();
        let c = class(&m.body, "Deck");
        let Stmt::Assign { hint: Some(Expr { kind: ExprKind::Index(list, items), .. }), .. } = &c.body[0] else { panic!("{:?}", c.body[0]) };
        assert!(matches!(&list.kind, ExprKind::Name(n) if n == ARRAY));
        assert!(matches!(&items[0].kind, ExprKind::Name(n) if n == "Boat"));
        assert!(matches!(&c.body[1], Stmt::Assign { hint: Some(Expr { kind: ExprKind::Name(n), .. }), .. } if n == "Lowering"));
    }

    #[test]
    fn an_if_that_is_not_whole_is_its_first_branch() {
        // Two first lines of one method: the first stays, and the lines of #if are spaces.
        let split = "#if A\n- (void)a:(int)x\n#else\n- (void)a:(long)x\n#endif\n{\n}\n";
        assert_eq!(first_branches(split), "     \n- (void)a:(int)x\n     \n                 \n      \n{\n}\n");
        // Brackets that open in one #if and close in another, and a #if that goes on to the next line
        let braces = "#if A && \\\n    B\n  if (x) {\n#endif\n  go();\n#if A\n  }\n#endif\n";
        assert_eq!(first_branches(braces), "          \n     \n  if (x) {\n      \n  go();\n     \n  }\n      \n");
        // The members of an enum, and code in #if 0, which is no code
        assert_eq!(first_branches("  B = 2,\n#if A\n  C = 3, // a\n#endif\n"), "  B = 2,\n     \n  C = 3, // a\n      \n");
        assert_eq!(first_branches("#if 0\n  if (x) {\n#endif\n"), "     \n          \n      \n");
        // Branches that are whole stay as they are, also around a definition.
        let whole = "#if A\n- (void)a {\n}\n#else\n- (void)b { }\n#endif\n#if B\n@interface S : T\n@end\n#endif\n#ifndef S\n#define S T\n#endif\n";
        assert_eq!(first_branches(whole), whole);
    }

    #[ignore]
    #[test]
    fn print_tree() {
        let source = first_branches(&mend(&std::fs::read_to_string(std::env::var("OBJC_FILE").unwrap()).unwrap()));
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_objc::LANGUAGE.into()).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            let error = if n.is_error() || n.is_missing() { " !!" } else { "" };
            println!("{}{field}{}{leaf} @{}{error}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                if c.is_named() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }

    #[ignore]
    #[test]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("OBJC_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source).unwrap().body);
    }
}
