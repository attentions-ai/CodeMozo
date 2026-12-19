//! Reads Groovy with tree-sitter, into the same facts as Java.
//!
//! The linker finds Groovy code as it finds Java code, by package, and the two see each other.
//! - `import a.b.Crate`, `import a.b.*`, `import a.b.Crate as Box` and `import static a.b.Tally.count`
//!   are read as in Java. A file also sees its own package, first;
//! - a method gets `this` as its first parameter, and a static one is marked `classmethod`;
//! - a constructor is named `constructor`. `new Crate(x)` calls the class, and
//!   `new Manifest(port: 'north')` makes the object and sets the fields it names;
//! - an interface, a trait and an enum are classes, and a case of an enum is a field;
//! - a closure is a function written in place. One that names no parameter gets `it`, when it
//!   uses it. A method and a closure give back their last value;
//! - `x instanceof Crate` in a condition says that `x` is a crate from there on;
//! - `a?.b()` is read as `a.b()`, and `a*.b()` as a call of `b` on a thing of `a`;
//! - the methods and the statements at the top of a script are the file's own: no other file sees
//!   them. A `.gradle` file is a script.
//!
//! The grammar does not know a part of Groovy, as `implements`, `enum`, `trait`, `throws` and a
//! constructor written with `public`. Before it parses, the reader writes these in a form that the
//! grammar knows and keeps aside what they say. No line end is added or taken away, so every line
//! stays where it was.

use crate::facts::*;
use crate::lang::golang::DECLARES;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, Parser};
use super::{Spec, ends, one};

unsafe extern "C" {
    fn tree_sitter_groovy() -> *const ();
}

/// The grammar in `grammars/groovy`, which `build.rs` builds
const GROOVY: tree_sitter_language::LanguageFn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_groovy) };

pub static SPEC: Spec = Spec {
    name: "Groovy",
    claims: |name| ends(name, &[".groovy", ".gradle"]),
    read: |source, _| one(read(source)),
    builtin: |name| BUILTINS.contains(&name),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    members_bare: true,
    fields_apart: true,
    // `def loader = loader()` calls the method: a local closure named as a method of its class is rare.
    methods_apart: true,
    declares: true,
    java_types: true,
    jvm: true,
    methods: Some(|container, name| method(container, name).or_else(|| crate::lang::java::method(container, name))),
    passes_items: Some(passes_items),
    settings: &[
        "System.getenv",
        "java.lang.System.getenv",
        // All the settings, as a map
        "System.getenv().get",
        "System.getenv().getOrDefault",
        "System.getenv().containsKey",
        "java.lang.System.getenv().get",
        "java.lang.System.getenv().getOrDefault",
        "java.lang.System.getenv().containsKey",
    ],
    setting_maps: &["System.getenv()", "java.lang.System.getenv()"],
    setting_annotations: &["Value"],
    settings_classes: &["ConfigurationProperties"],
    ..Spec::DEFAULT
};

pub fn read(source: &str) -> Result<Module> {
    let (plain, aside) = rewrite(source);
    let source = plain.as_str();
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter::Language::new(GROOVY))?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader { source, aside, generics: RefCell::default(), anonymous: RefCell::default() };
    let mut top = Top::default();
    for child in kids(root) {
        reader.top(child, &mut top);
    }
    let mut out = Vec::new();
    // The names of the file's own package come first: they hide those of an `import *`.
    out.push(Stmt::From { dotted: top.package.clone(), up: 0, names: Vec::new(), all: true, line: top.package_line.max(1) });
    out.extend(top.imports);
    out.extend(top.body);
    let spaces: Vec<(String, String, usize)> = top.classes.into_iter().map(|name| (name, top.package.clone(), 0)).collect();
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body: out,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        ..Module::default()
    })
}

/// What the top of a file holds
#[derive(Default)]
struct Top {
    package: String,
    package_line: Line,
    imports: Vec<Stmt>,
    body: Vec<Stmt>,
    /// The classes, which the package holds. A script's methods are the file's own.
    classes: Vec<String>,
}

// ---------- the source in a form that the grammar knows ----------

/// What the rewriting took out of the source and keeps aside, by line
#[derive(Default)]
struct Aside {
    /// The parents of a class, by the line of its name: each as written, and whether a class
    /// names it after `extends`
    parents: HashMap<Line, Vec<(String, bool)>>,
    /// The lines of the names of enums
    enums: HashSet<Line>,
    /// The lines of the `{` of `static { ... }` in a class
    statics: HashSet<Line>,
    /// The lines of the names of constructors
    constructors: HashSet<Line>,
    /// The types after `throws`, with their line
    throws: Vec<(Line, String)>,
    /// The type of the variable of `for (Crate c : crates)`, by the line of `for`
    loops: HashMap<Line, String>,
    /// The type arguments of `new ArrayList<Crate>()`: the line, the last name of the type and the
    /// arguments
    news: Vec<(Line, String, String)>,
    /// The types written as one word that the grammar knows, as `Map$Entry` for `Map.Entry`: by
    /// the line and the word, the type as written
    types: HashMap<(Line, String), String>,
}

/// What a byte of the source is part of
#[derive(Clone, Copy, PartialEq)]
enum Byte {
    Code,
    Comment,
    Text,
}

/// What each byte of the source is: code, a comment, or the text of a string
fn bytes_of(b: &[u8]) -> Vec<Byte> {
    let mut out = vec![Byte::Code; b.len()];
    let mut i = 0;
    // The last byte of code that is no space, to tell a slashy string from a division
    let mut last = b'\n';
    let line_len = |rest: &[u8]| rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
    while i < b.len() {
        let rest = &b[i..];
        let (end, kind) = if rest.starts_with(b"//") || (i == 0 && rest.starts_with(b"#!")) {
            (i + line_len(rest), Byte::Comment)
        } else if rest.starts_with(b"/*") {
            (i + 2 + rest[2..].windows(2).position(|w| w == b"*/").map_or(rest.len() - 2, |p| p + 2), Byte::Comment)
        } else if rest.starts_with(b"'''") || rest.starts_with(b"\"\"\"") {
            (i + 3 + closing(&rest[3..], &rest[..3], true).map_or(rest.len() - 3, |p| p + 3), Byte::Text)
        } else if rest[0] == b'\'' || rest[0] == b'"' {
            (i + 1 + closing(&rest[1..], &rest[..1], false).map_or(line_len(&rest[1..]), |p| p + 1), Byte::Text)
        } else if rest[0] == b'/' && b"(,=~!&|?:[{;\n".contains(&last) && rest.get(1).is_some_and(|c| !matches!(c, b'/' | b'*' | b' ' | b'=' | b'\n')) {
            match slashy_closing(&rest[1..]) {
                Some(p) => (i + 2 + p, Byte::Text),
                None => {
                    last = b'/';
                    i += 1;
                    continue;
                }
            }
        } else {
            if rest[0] == b'\n' {
                last = b'\n';
            } else if !rest[0].is_ascii_whitespace() {
                last = rest[0];
            }
            i += 1;
            continue;
        };
        out[i..end].fill(kind);
        last = b'"';
        i = end;
    }
    out
}

/// Where a slashy string closes in `rest`, on the same line. Only `\/` is an escape in it: a `\`
/// before another byte is the byte itself.
fn slashy_closing(rest: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            b'\\' if rest.get(i + 1) == Some(&b'/') => i += 2,
            b'\n' => return None,
            b'/' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Where the quote `q` closes in `rest`, past escapes: on the same line, unless `lines`
fn closing(rest: &[u8], q: &[u8], lines: bool) -> Option<usize> {
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'\\' {
            i += 2;
            continue;
        }
        if !lines && rest[i] == b'\n' {
            return None;
        }
        if rest[i..].starts_with(q) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

/// Words that start a statement or a declaration, and never name a method that a closure is
/// given to
const KEYWORDS: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "default", "try", "catch", "finally", "return", "throw", "new",
    "class", "interface", "trait", "enum", "extends", "implements", "def", "var", "static", "final", "public",
    "protected", "private", "abstract", "synchronized", "assert", "break", "continue", "in", "instanceof", "as",
    "import", "package", "throws", "this", "super", "true", "false", "null",
];

/// The modifiers that the grammar does not know. None of them names code.
const UNKNOWN_MODIFIERS: &[&str] = &["abstract", "transient", "volatile", "native", "strictfp", "sealed"];

/// The modifiers of a member
const MODIFIERS: &[&str] = &[
    "public", "protected", "private", "static", "final", "synchronized", "abstract", "transient", "volatile", "native",
    "strictfp", "sealed", "default",
];

/// The source, read byte by byte
struct Scan<'s> {
    text: &'s str,
    b: &'s [u8],
    kind: Vec<Byte>,
    /// Where each line starts
    starts: Vec<usize>,
}

impl<'s> Scan<'s> {
    fn line_of(&self, at: usize) -> Line {
        self.starts.partition_point(|&s| s <= at) as Line
    }

    fn code(&self, at: usize) -> bool {
        self.kind.get(at) == Some(&Byte::Code)
    }

    fn starts_word(&self, at: usize) -> bool {
        self.code(at) && (self.b[at].is_ascii_alphabetic() || self.b[at] == b'_') && (at == 0 || !is_word(self.b[at - 1]))
    }

    fn word_end(&self, at: usize) -> usize {
        at + self.b[at..].iter().take_while(|c| is_word(**c)).count()
    }

    /// The first byte from `at` that is no space and no comment, on any line
    fn skip(&self, mut at: usize) -> usize {
        while at < self.b.len() && (self.b[at].is_ascii_whitespace() || self.kind[at] == Byte::Comment) {
            at += 1;
        }
        at
    }

    /// The first byte from `at` that is no space or tab
    fn skip_spaces(&self, mut at: usize) -> usize {
        while at < self.b.len() && matches!(self.b[at], b' ' | b'\t') {
            at += 1;
        }
        at
    }

    /// The last byte before `at` that is code and no space, on any line
    fn before(&self, at: usize) -> Option<usize> {
        (0..at).rev().find(|&i| self.code(i) && !self.b[i].is_ascii_whitespace())
    }

    /// Where the code of the line before `at` ends, when it ends with a value: a name, a number,
    /// a string or a `)` or `]`, and not with an operator or a word as `return`
    fn ends_value(&self, at: usize) -> Option<usize> {
        let last = (0..at).rev().find(|&i| self.kind[i] != Byte::Comment && !self.b[i].is_ascii_whitespace())?;
        if self.line_of(last) == self.line_of(at) {
            return None;
        }
        let ends = match self.kind[last] {
            Byte::Text => true,
            _ if is_word(self.b[last]) => {
                let start = (0..=last).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(last);
                !KEYWORDS.contains(&&self.text[start..=last]) || matches!(&self.text[start..=last], "this" | "super" | "true" | "false" | "null")
            }
            // `if (full)` goes on, on the next line.
            _ if self.b[last] == b')' => !self.opening(last).and_then(|open| self.before(open)).is_some_and(|p| {
                let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
                matches!(&self.text[start..=p], "if" | "while" | "for")
            }),
            _ => self.b[last] == b']',
        };
        ends.then_some(last + 1)
    }

    /// Where the bracket at `open` closes, in code
    fn matching(&self, open: usize) -> Option<usize> {
        let (o, c) = match self.b[open] {
            b'(' => (b'(', b')'),
            b'{' => (b'{', b'}'),
            b'[' => (b'[', b']'),
            b'<' => (b'<', b'>'),
            _ => return None,
        };
        let mut depth = 0usize;
        for i in open..self.b.len() {
            if !self.code(i) {
                continue;
            }
            if self.b[i] == o {
                depth += 1;
            } else if self.b[i] == c {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            } else if o == b'<' && matches!(self.b[i], b'{' | b'}' | b';' | b'(' | b')' | b'=') {
                return None;
            }
        }
        None
    }

    /// The bytes from `from` to `to` written as spaces, line ends kept
    fn blank(&self, from: usize, to: usize) -> (usize, usize, String) {
        let text: String = self.b[from..to].iter().map(|&c| if c == b'\n' || c == b'\r' { c as char } else { ' ' }).collect();
        (from, to, text)
    }

    /// A word of the code, followed by spaces and a name, as a modifier is
    fn before_name(&self, end: usize) -> bool {
        let next = self.skip(end);
        next > end && next < self.b.len() && (self.b[next].is_ascii_alphabetic() || matches!(self.b[next], b'_' | b'<' | b'@'))
    }

    /// `class Crate extends Box implements Weighed, Lashing {`: the class is named, its parents are
    /// kept aside and taken out, and `trait` and `enum` are written `class`. Gives the name, whether
    /// it is an enum, and where its body opens.
    fn header(&self, at: usize, end: usize, word: &str, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> Option<(String, bool, usize)> {
        let name_at = self.skip(end);
        if name_at == end || !self.starts_word(name_at) {
            return None;
        }
        let name_end = self.word_end(name_at);
        let name = &self.text[name_at..name_end];
        if KEYWORDS.contains(&name) {
            return None;
        }
        let mut from = self.skip(name_end);
        if self.b.get(from) == Some(&b'<') {
            from = self.matching(from)? + 1;
        }
        // The body opens after the parents.
        let mut brace = from;
        let mut angle = 0i32;
        loop {
            let c = *self.b.get(brace)?;
            if self.code(brace) {
                match c {
                    b'<' => angle += 1,
                    b'>' => angle -= 1,
                    b'{' if angle == 0 => break,
                    b';' | b'=' | b'(' | b')' | b'}' | b'{' => return None,
                    _ => {}
                }
            }
            brace += 1;
        }
        let line = self.line_of(name_at);
        let clause = &self.text[from..brace];
        let mut parents = Vec::new();
        let mut kept = false;
        let mut part = String::new();
        let mut depth = 0i32;
        let mut words = Vec::new();
        // Split the clause into words and lists at the commas outside `<...>`.
        for c in clause.chars().chain(std::iter::once(' ')) {
            match c {
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => {}
            }
            if depth == 0 && (c.is_whitespace() || c == ',') {
                if !part.is_empty() {
                    words.push(std::mem::take(&mut part));
                }
                if c == ',' {
                    words.push(",".into());
                }
                continue;
            }
            part.push(c);
        }
        let mut extends = false;
        let mut item = String::new();
        let flush = |item: &mut String, kept: bool, extends: bool, parents: &mut Vec<(String, bool)>| {
            if kept && !item.is_empty() {
                parents.push((std::mem::take(item), extends && word == "class"));
            }
            item.clear();
        };
        for w in words {
            match w.as_str() {
                "extends" | "implements" | "permits" => {
                    flush(&mut item, kept, extends, &mut parents);
                    kept = w != "permits";
                    extends = w == "extends";
                }
                "," => flush(&mut item, kept, extends, &mut parents),
                // `Map.Entry<K, V>` was split at its spaces: the parts of a type go together.
                _ if !item.is_empty() && !item.ends_with('.') && !w.starts_with('.') && !w.starts_with('<') => {
                    flush(&mut item, kept, extends, &mut parents);
                    item = w;
                }
                _ => item.push_str(&w),
            }
        }
        flush(&mut item, kept, extends, &mut parents);
        if !parents.is_empty() {
            aside.parents.insert(line, parents);
        }
        edits.push(self.blank(from, brace));
        match word {
            "trait" | "enum" => edits.push((at, end, "class".into())),
            _ => {}
        }
        if word == "enum" {
            aside.enums.insert(line);
        }
        Some((name.to_string(), word == "enum", brace))
    }

    /// The first code of a line in the body of a class: a member. A constructor is written as a
    /// method, `def crate(...)`, since the grammar knows no method named in upper case, and its line
    /// is kept aside. `default` and the type parameters of a method are taken out, and a field with
    /// no type, as `private full = false`, gets `def`.
    fn member(&self, at: usize, class: &str, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) {
        let mut i = at;
        let mut modifiers = false;
        let mut abstract_ = false;
        loop {
            if self.b.get(i) == Some(&b'@') && self.starts_word(i + 1) {
                let from = i;
                let end = self.word_end(i + 1);
                if &self.text[i + 1..end] == "interface" {
                    return;
                }
                i = self.skip_spaces(end);
                if self.b.get(i) == Some(&b'(') {
                    let Some(close) = self.matching(i) else { return };
                    i = self.skip_spaces(close + 1);
                }
                // `static @PackageScope String tag()`: the grammar reads annotations only first.
                if modifiers && !self.text[from..i].contains('\n') {
                    edits.push(self.blank(from, i));
                    edits.push((at, at, format!("{} ", self.text[from..i].trim_end())));
                }
                modifiers = true;
                continue;
            }
            if !self.starts_word(i) {
                break;
            }
            let end = self.word_end(i);
            let word = &self.text[i..end];
            if !MODIFIERS.contains(&word) || !self.before_name(end) {
                break;
            }
            // `static final public`: the grammar knows `public` only first. It names no code.
            if word == "default" || modifiers && matches!(word, "public" | "protected" | "private") {
                edits.push(self.blank(i, end));
            }
            modifiers = true;
            abstract_ |= word == "abstract";
            i = self.skip(end);
        }
        if modifiers && self.starts_word(i) && !self.b[i].is_ascii_uppercase() {
            let end = self.word_end(i);
            let after = self.skip_spaces(end);
            let field = match self.b.get(after) {
                None => true,
                Some(b'=') => self.b.get(after + 1) != Some(&b'='),
                Some(c) => matches!(c, b';' | b'\n' | b'\r' | b'}') || self.kind[after] == Byte::Comment,
            };
            // `private weigh(Crate c) { ... }`, and `abstract weigh(Crate c)` with no body
            let method = self.b.get(after) == Some(&b'(')
                && self.matching(after).is_some_and(|close| {
                    let next = self.skip(close + 1);
                    self.b.get(next) == Some(&b'{') || self.text[next..].starts_with("throws") || abstract_
                });
            if (field || method) && !KEYWORDS.contains(&&self.text[i..end]) && !is_plain_type(&self.text[i..end]) {
                edits.push((i, i, "def ".into()));
                return;
            }
        }
        // `public <T> T find(Class<T> type)`: the grammar reads no type parameters of a method.
        if self.b.get(i) == Some(&b'<') {
            let Some(close) = self.matching(i) else { return };
            edits.push(self.blank(i, close + 1));
            i = self.skip(close + 1);
        }
        if !self.starts_word(i) {
            return;
        }
        let end = self.word_end(i);
        if &self.text[i..end] != class {
            return;
        }
        let open = self.skip_spaces(end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let next = self.skip(close + 1);
        let throws = self.text[next..].starts_with("throws");
        if self.b.get(next) == Some(&b'{') || throws {
            edits.push((i, i + 1, format!("def {}", (self.b[i] as char).to_ascii_lowercase())));
            aside.constructors.insert(self.line_of(i));
        }
    }

    /// The cases of an enum, from the byte after its `{`: written as a list, `[HIGH, LOW]`. Gives
    /// where they end.
    fn constants(&self, from: usize, edits: &mut Vec<(usize, usize, String)>) -> usize {
        let first = self.skip(from);
        let mut at = first;
        let mut last_end = None;
        let mut comma = None;
        while self.starts_word(at) {
            let mut end = self.word_end(at);
            let mut next = self.skip_spaces(end);
            if self.b.get(next) == Some(&b'(') {
                let Some(close) = self.matching(next) else { break };
                end = close + 1;
                next = self.skip_spaces(end);
            }
            if self.b.get(next) == Some(&b'{') {
                let Some(close) = self.matching(next) else { break };
                end = close + 1;
                next = self.skip_spaces(end);
            }
            // A case ends at a comma, a semicolon, the end of the enum or of the line.
            let ends = next >= self.b.len() || matches!(self.b[next], b',' | b';' | b'}' | b'\n' | b'\r') || self.kind[next] == Byte::Comment;
            if !ends {
                break;
            }
            last_end = Some(end);
            comma = None;
            let after = self.skip(end);
            if self.b.get(after) != Some(&b',') {
                break;
            }
            comma = Some(after);
            at = self.skip(after + 1);
        }
        let Some(end) = last_end else { return from };
        edits.push((first, first, "[".into()));
        let after = self.skip(end);
        match comma {
            Some(c) => {
                edits.push((c, c + 1, "]".into()));
                c + 1
            }
            None if self.b.get(after) == Some(&b';') => {
                edits.push((after, after + 1, "]".into()));
                after + 1
            }
            None => {
                edits.push((end, end, "]".into()));
                end
            }
        }
    }

    /// `crates.each { ... }` is written `crates.each({ ... })`, so that the call can go on, as in
    /// `crates.findAll { ... }.each { ... }`, and can be a value, as in `def x = crates.find { ... }`.
    fn closure_call(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let open = self.skip_spaces(end);
        if self.b.get(open) != Some(&b'{') || !self.code(open) {
            return;
        }
        let gives = match self.before(at) {
            Some(p) => match self.b[p] {
                b'.' | b'(' | b',' => true,
                b'=' => p == 0 || !matches!(self.b[p - 1], b'=' | b'!' | b'<' | b'>' | b'~'),
                _ if is_word(self.b[p]) => {
                    let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
                    &self.text[start..=p] == "return"
                }
                _ => false,
            },
            None => false,
        };
        if !gives {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        edits.push((open, open + 1, "({".into()));
        edits.push((close + 1, close + 1, ")".into()));
    }

    /// `println kilos/2` is written `println(kilos/2)`: in the arguments of a call without
    /// brackets, the grammar reads a `/` as the start of a pattern, which takes the code after it.
    /// `plugins.apply RopePlugin` is written `plugins.apply(RopePlugin)`: the grammar reads the
    /// class and the first name of the next line as a declaration.
    /// `at` and `end` are the first name of the call, at the start of a statement.
    fn command(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let starts = self.before(at).is_none_or(|p| {
            matches!(self.b[p], b'{' | b';') || self.line_of(p) < self.line_of(at) || self.b[p] == b'>' && p > 0 && self.b[p - 1] == b'-'
        });
        if !starts || &self.text[at..end] == "yield" {
            return;
        }
        let mut name_end = end;
        while self.b.get(name_end) == Some(&b'.') && self.starts_word(name_end + 1) {
            name_end = self.word_end(name_end + 1);
        }
        let arg = self.skip_spaces(name_end);
        if arg == name_end || arg >= self.b.len() {
            return;
        }
        let c = self.b[arg];
        let text = self.kind[arg] == Byte::Text && matches!(c, b'\'' | b'"');
        if !text && !(self.code(arg) && (c.is_ascii_alphanumeric() || c == b'_')) {
            return;
        }
        // `x in list`, `x as T` and `int n = ...` are no calls.
        if self.starts_word(arg) {
            let word_end = self.word_end(arg);
            let next = self.skip_spaces(word_end);
            if KEYWORDS.contains(&&self.text[arg..word_end]) || self.b.get(next) == Some(&b'=') && self.b.get(next + 1) != Some(&b'=') {
                return;
            }
        }
        let mut depth = 0i32;
        let mut divides = false;
        let mut i = arg;
        while i < self.b.len() {
            if self.code(i) {
                match self.b[i] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' if depth == 0 => break,
                    b')' | b']' | b'}' => depth -= 1,
                    b';' | b'\n' if depth == 0 => break,
                    b'/' if depth == 0 => divides = true,
                    _ => {}
                }
            } else if self.b[i] == b'\n' && depth == 0 {
                break;
            }
            i += 1;
        }
        let Some(last) = (arg..i).rev().find(|&j| self.kind[j] != Byte::Comment && !self.b[j].is_ascii_whitespace()) else { return };
        // The arguments go on, on the next line.
        let goes_on = self.code(last) && !is_word(self.b[last]) && !matches!(self.b[last], b')' | b']' | b'}');
        let class = self.b[arg].is_ascii_uppercase() && self.starts_word(arg) && self.word_end(arg) == last + 1;
        if !(divides || class) || depth != 0 || goes_on {
            return;
        }
        edits.push((name_end, name_end + 1, "(".into()));
        edits.push((last + 1, last + 1, ")".into()));
    }

    /// `for (Crate c : crates)` and `for (Crate c in crates)` are written `for (c in crates)`, and
    /// the type is kept aside.
    fn for_loop(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) {
        let open = self.skip(end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let mut depth = 0i32;
        let mut sep = None;
        let mut i = open + 1;
        while i < close {
            if self.code(i) {
                match self.b[i] {
                    b'(' | b'[' | b'{' | b'<' => depth += 1,
                    b')' | b']' | b'}' | b'>' => depth -= 1,
                    // A classic `for (int i = 0; ...)`
                    b';' => return,
                    b':' if depth == 0 && sep.is_none() && self.b.get(i + 1) != Some(&b':') && self.b[i - 1] != b'?' => sep = Some((i, true)),
                    _ if depth == 0 && sep.is_none() && self.starts_word(i) && &self.text[i..self.word_end(i)] == "in" => sep = Some((i, false)),
                    _ => {}
                }
            }
            i += 1;
        }
        let Some((sep, colon)) = sep else { return };
        let left = self.text[open + 1..sep].trim_end();
        let left_end = open + 1 + left.len();
        let name_start = (open + 1..left_end).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(left_end);
        let ty = self.text[open + 1..name_start].trim();
        let ty = ty.strip_prefix("final").map_or(ty, str::trim);
        if !self.text[open + 1..name_start].trim().is_empty() {
            edits.push(self.blank(open + 1, name_start));
            if !ty.is_empty() && ty != "def" {
                aside.loops.insert(self.line_of(at), ty.to_string());
            }
        }
        if colon {
            edits.push((sep, sep + 1, " in ".into()));
        }
    }

    /// `new ArrayList<Crate>()` is written `new ArrayList()`, and the types are kept aside.
    fn new_types(&self, end: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> usize {
        let start = self.skip(end);
        if start == end || !self.starts_word(start) {
            return end;
        }
        let mut name_end = start;
        while name_end < self.b.len() && (is_word(self.b[name_end]) || self.b[name_end] == b'.') {
            name_end += 1;
        }
        let open = self.skip_spaces(name_end);
        if self.b.get(open) != Some(&b'<') {
            return end;
        }
        let Some(close) = self.matching(open) else { return end };
        let name = self.text[start..name_end].rsplit('.').next().unwrap_or_default();
        aside.news.push((self.line_of(start), name.to_string(), self.text[open + 1..close].trim().to_string()));
        // Taken out, with the spaces before the `(` that follows
        let after = self.skip_spaces(close + 1);
        if self.line_of(open) == self.line_of(close) && self.b.get(after) == Some(&b'(') {
            edits.push((name_end, after, String::new()));
        } else {
            edits.push(self.blank(open, close + 1));
        }
        close + 1
    }

    /// Where the bracket that closes at `close` opens, in code
    fn opening(&self, close: usize) -> Option<usize> {
        let (o, c) = match self.b[close] {
            b')' => (b'(', b')'),
            b'}' => (b'{', b'}'),
            b']' => (b'[', b']'),
            _ => return None,
        };
        let mut depth = 0usize;
        for i in (0..=close).rev() {
            if !self.code(i) {
                continue;
            }
            if self.b[i] == c {
                depth += 1;
            } else if self.b[i] == o {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        None
    }

    /// Where a type written from `at` ends, as `Map.Entry<String, Crate>[]`, and where its names end
    fn type_end(&self, at: usize) -> Option<(usize, usize)> {
        if !self.starts_word(at) {
            return None;
        }
        let mut end = self.word_end(at);
        while self.b.get(end) == Some(&b'.') && self.starts_word(end + 1) {
            end = self.word_end(end + 1);
        }
        let names = end;
        if self.b.get(end) == Some(&b'<') {
            end = self.matching(end)? + 1;
        }
        while self.text[end..].starts_with("[]") {
            end += 2;
        }
        Some((names, end))
    }

    /// The type from `at` to `end`, as `Map<String, ?>` or `byte[]`, written as one word that the
    /// grammar knows, as `Map$12`, and kept aside
    fn one_word(&self, at: usize, names: usize, end: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) {
        let last = self.text[at..names].rsplit('.').next().unwrap_or("T");
        let last: String = last.chars().take_while(|c| is_word(*c as u8)).collect();
        let line = self.line_of(at);
        let column = at - self.starts[line as usize - 1];
        let first = if last.starts_with(|c: char| c.is_ascii_uppercase()) { last.to_string() } else { format!("T{last}") };
        let word = format!("{first}${column}");
        edits.push((at, end, word.clone()));
        aside.types.insert((line, word), self.text[at..end].to_string());
    }

    /// Whether the generics of a type hold what the grammar does not know there: `?`, a dotted type,
    /// or `byte`
    fn odd_generics(&self, names: usize, end: usize) -> bool {
        let inner = &self.text[names..end];
        inner.contains('?') || inner.contains('.') || inner.split(|c: char| !is_word(c as u8)).any(|w| w == "byte")
    }

    /// `Map.Entry<String, Crate> first` and `URL url`: a type before a name that the grammar does
    /// not know, as it knows a type only as one word, and a word in capitals only as a name. Each
    /// dotted type is written as one word, `Map$Entry`, without its package, and a type in capitals
    /// gets a small letter, `URL$t`. The type as written is kept aside. Gives where the type ends.
    fn typed(&self, at: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> Option<usize> {
        let (names, end) = self.type_end(at)?;
        // `Crate.Kind... more`
        let dots = self.text[end..].starts_with("...").then_some(end);
        let type_end = end;
        let end = end + if dots.is_some() { 3 } else { 0 };
        let last = self.text[at..names].rsplit('.').next()?;
        if !last.starts_with(|c: char| c.is_ascii_uppercase()) && last != "byte" {
            return None;
        }
        // A name follows, and then what may follow the name of a declaration, or of the parameter
        // of a closure. A name in capitals names a constant, given its value.
        let name = self.skip_spaces(end);
        if name == end || !self.starts_word(name) {
            return None;
        }
        let name_end = self.word_end(name);
        if KEYWORDS.contains(&&self.text[name..name_end]) {
            return None;
        }
        let after = self.skip_spaces(name_end);
        let constant = self.b[name].is_ascii_uppercase();
        let follows = match self.b.get(after) {
            None => !constant,
            Some(b'=') => self.b.get(after + 1) != Some(&b'='),
            Some(b'-') => !constant && self.b.get(after + 1) == Some(&b'>'),
            Some(c) => !constant && (matches!(c, b',' | b')' | b';' | b'(' | b':' | b'\n' | b'\r' | b'}') || self.kind[after] == Byte::Comment),
        };
        if !follows {
            return None;
        }
        if let Some(d) = dots {
            edits.push((d, d + 3, "[] ".into()));
        }
        if last == "byte" || self.odd_generics(names, type_end) {
            self.one_word(at, names, type_end, edits, aside);
            return Some(end);
        }
        let line = self.line_of(at);
        let mut changed = false;
        let mut j = at;
        while j < type_end {
            if !self.starts_word(j) {
                j += 1;
                continue;
            }
            let mut e = self.word_end(j);
            while self.b.get(e) == Some(&b'.') && self.starts_word(e + 1) {
                e = self.word_end(e + 1);
            }
            let text = &self.text[j..e];
            let parts: Vec<&str> = text.split('.').collect();
            let Some(keep) = parts.iter().position(|p| p.starts_with(|c: char| c.is_ascii_uppercase())) else {
                j = e;
                continue;
            };
            let mut word = parts[keep..].join("$");
            let capitals = j == at && !word.bytes().any(|c| c.is_ascii_lowercase());
            if parts.len() > 1 || capitals {
                if capitals {
                    word.push_str("$t");
                }
                let start = j + parts[..keep].iter().map(|p| p.len() + 1).sum::<usize>();
                if start > j {
                    edits.push(self.blank(j, start));
                }
                edits.push((start, e, word.clone()));
                aside.types.insert((line, word), text.to_string());
                changed = true;
            }
            j = e;
        }
        if !changed && let Some(d) = dots {
            edits.retain(|e| e.0 != d);
        }
        changed.then_some(end)
    }

    /// `@ToString(includeNames = true)` is written `@ToString(includeNames: true)`, and
    /// `@groovy.transform.ToString` as `@ToString`.
    fn annotation(&self, at: usize, edits: &mut Vec<(usize, usize, String)>) {
        let Some((names, _)) = self.type_end(at + 1) else { return };
        // The grammar knows no annotation of a parameter, `lash(@DelegatesTo(Crate) Closure c)`:
        // it is taken out.
        if self.before(at).is_some_and(|p| matches!(self.b[p], b'(' | b',')) {
            let open = self.skip_spaces(names);
            let end = match self.b.get(open) {
                Some(b'(') => self.matching(open).map_or(names, |c| c + 1),
                _ => names,
            };
            edits.push(self.blank(at, end));
            return;
        }
        if let Some(dot) = self.text[at + 1..names].rfind('.') {
            edits.push((at + 1, at + 2 + dot, String::new()));
        }
        let open = self.skip_spaces(names);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let mut depth = 0i32;
        for i in open + 1..close {
            if !self.code(i) {
                continue;
            }
            match self.b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                b'=' if depth == 0 && self.b[i + 1] != b'=' && !matches!(self.b[i - 1], b'=' | b'!' | b'<' | b'>') => {
                    edits.push((i, i + 1, ":".into()));
                }
                _ => {}
            }
        }
    }

    /// `assert full, 'message'` and `assert full: 'message'` are written `assert full; 'message'`.
    fn assertion(&self, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let mut depth = 0i32;
        let mut asks = 0;
        for i in end..self.b.len() {
            if !self.code(i) {
                continue;
            }
            match self.b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => return,
                b')' | b']' | b'}' => depth -= 1,
                b'\n' | b';' if depth == 0 => return,
                // `a ? b : c` and `a ?: b`
                b'?' if depth == 0 && !matches!(self.b.get(i + 1), Some(b'.' | b':')) => asks += 1,
                b':' if depth == 0 && self.b[i - 1] != b'?' && self.b.get(i + 1) != Some(&b':') && self.b[i - 1] != b':' => {
                    if asks > 0 {
                        asks -= 1;
                    } else {
                        edits.push((i, i + 1, ";".into()));
                        return;
                    }
                }
                b',' if depth == 0 => {
                    edits.push((i, i + 1, ";".into()));
                    return;
                }
                _ => {}
            }
        }
    }

    /// Where an expression that starts at `at` ends: at a `,`, `;` or bracket that closes one opened
    /// before it, or at the end of the line
    fn expression_end(&self, at: usize) -> usize {
        let mut depth = 0i32;
        let mut i = at;
        while i < self.b.len() {
            // `new LinkedHashMap<String, Crate>()`: the `,` of the type is no end.
            if self.code(i) && self.b[i] == b'<' && i > at && is_word(self.b[i - 1]) && {
                let start = (at..i).rev().take_while(|&j| is_word(self.b[j])).last().unwrap_or(i);
                self.b[start].is_ascii_uppercase()
            } && let Some(close) = self.matching(i)
                && self.text[i..=close].bytes().all(|c| is_word(c) || matches!(c, b'<' | b'>' | b',' | b'.' | b'?' | b' ' | b'[' | b']'))
            {
                i = close + 1;
                continue;
            }
            if self.code(i) {
                match self.b[i] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' if depth == 0 => break,
                    b')' | b']' | b'}' => depth -= 1,
                    b',' | b';' | b'\n' if depth == 0 => break,
                    _ => {}
                }
            } else if self.b[i] == b'\n' && depth == 0 {
                break;
            }
            i += 1;
        }
        // After the last code or string, before the spaces and comments
        (at..i).rev().find(|&j| self.kind[j] != Byte::Comment && !self.b[j].is_ascii_whitespace()).map_or(i, |p| p + 1)
    }

    /// `(Crate c) -> c.heavy()` and `c -> { c.lash() }` are written as closures,
    /// `{ Crate c  -> c.heavy() }`. `arrow` is where the `->` is.
    fn lambda(&self, arrow: usize, edits: &mut Vec<(usize, usize, String)>, late: &mut Vec<(usize, usize, String)>) {
        let Some(last) = self.before(arrow) else { return };
        if self.b[last] == b')' {
            let Some(open) = self.opening(last) else { return };
            edits.push((open, open + 1, "{ ".into()));
            edits.push((last, last + 1, " ".into()));
        } else if is_word(self.b[last]) {
            let start = (0..=last).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(last);
            // A closure names its parameters after its `{`: a lambda is given to a call or a list.
            let mut depth = 0i32;
            let mut inside = None;
            for i in (0..start).rev() {
                if !self.code(i) {
                    continue;
                }
                match self.b[i] {
                    b')' | b']' | b'}' => depth += 1,
                    b'(' | b'[' | b'{' if depth == 0 => {
                        inside = Some(self.b[i]);
                        break;
                    }
                    b'(' | b'[' | b'{' => depth -= 1,
                    _ => {}
                }
            }
            if !matches!(inside, Some(b'(' | b'[')) || !matches!(self.before(start).map(|p| self.b[p]), Some(b'(' | b',' | b'[')) {
                return;
            }
            edits.push((start, start, "{ ".into()));
        } else {
            return;
        }
        let body = self.skip(arrow + 2);
        if self.b.get(body) == Some(&b'{') {
            edits.push((body, body + 1, " ".into()));
        } else {
            // After what other edits put at the same place, as the `)` of `findAll ({ ... })`
            let end = self.expression_end(body);
            late.push((end, end, " }".into()));
        }
    }

    /// `(List) crates` is written `(crates as List)`, which the grammar knows: `open` is where the
    /// `(` is. Gives where the cast ends.
    fn cast(&self, open: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> Option<usize> {
        // `lash(Crate)` and `@DelegatesTo(Crate)` give values to a call.
        if let Some(p) = self.before(open) {
            if matches!(self.b[p], b')' | b']' | b'}') {
                return None;
            }
            if is_word(self.b[p]) {
                let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
                if !matches!(&self.text[start..=p], "return" | "assert" | "throw" | "else" | "in" | "case" | "yield") {
                    return None;
                }
            }
        }
        self.cast_at(open, edits, aside)
    }

    /// The cast at `open`, wherever it is
    fn cast_at(&self, open: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> Option<usize> {
        let at = self.skip_spaces(open + 1);
        let builtin = self.starts_word(at) && is_plain_type(&self.text[at..self.word_end(at)]);
        let (names, end) = self.type_end(at)?;
        let last = self.text[at..names].rsplit('.').next()?;
        if !builtin && !last.starts_with(|c: char| c.is_ascii_uppercase()) {
            return None;
        }
        let close = self.skip_spaces(end);
        if self.b.get(close) != Some(&b')') {
            return None;
        }
        // What is cast: a name, a string, a number, `new`, `this` or a bracket, with what follows it
        let from = self.skip_spaces(close + 1);
        if from >= self.b.len() {
            return None;
        }
        let starts = match self.kind[from] {
            Byte::Text => true,
            Byte::Comment => false,
            Byte::Code if matches!(self.b[from], b'(' | b'[') => true,
            Byte::Code => {
                is_word(self.b[from]) && {
                    let w = &self.text[from..self.word_end(from)];
                    !KEYWORDS.contains(&w) || matches!(w, "new" | "this" | "super" | "true" | "false" | "null")
                }
            }
        };
        if !starts {
            return None;
        }
        let mut to = from;
        loop {
            let Some(&c) = self.b.get(to) else { break };
            match self.kind[to] {
                Byte::Text => {
                    to += 1;
                    continue;
                }
                Byte::Comment => break,
                Byte::Code => {}
            }
            if is_word(c) {
                to = self.word_end(to);
                // `new Crate(...)`: the type follows.
                if &self.text[to - 3.min(to)..to] == "new" && self.skip_spaces(to) > to {
                    to = self.skip_spaces(to);
                }
                continue;
            }
            match c {
                b'(' | b'[' => to = self.matching(to)? + 1,
                b'.' => to += 1,
                b'?' | b'*' if self.b.get(to + 1) == Some(&b'.') => to += 2,
                _ => break,
            }
        }
        // `(Runnable) new Hold() { ... }` casts the class that it makes.
        if self.text[from..].starts_with("new ") && self.b.get(self.skip_spaces(to)) == Some(&b'{') {
            to = self.matching(self.skip_spaces(to))? + 1;
        }
        // `(Hold) (Object) x` is written `((x as Object) as Hold)`: the cast inside comes first.
        if self.b[from] == b'(' {
            self.cast_at(from, edits, aside);
        }
        let mut ty = self.text[at..end].to_string();
        if end > names {
            // `(Map<String, ?>) x` is written `(x as Map$9)`.
            let mut word = Vec::new();
            self.one_word(at, names, end, &mut word, aside);
            ty = word.pop()?.2;
        }
        edits.push((open, from, "(".into()));
        edits.push((to, to, format!(" as {ty})")));
        Some(close + 1)
    }

    /// `new File(dir, 'hold.txt').text = 'full'` is written `(new File(dir, 'hold.txt')).text = ...`:
    /// the grammar gives no value to a field of `new` otherwise. `at` is where `new` is.
    fn new_assigned(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let Some((_, type_end)) = self.type_end(self.skip(end)) else { return };
        let open = self.skip_spaces(type_end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let mut to = close + 1;
        if self.b.get(to) != Some(&b'.') {
            return;
        }
        loop {
            match self.b.get(to) {
                Some(b'.') if self.starts_word(to + 1) => to = self.word_end(to + 1),
                Some(b'(' | b'[') => match self.matching(to) {
                    Some(c) => to = c + 1,
                    None => return,
                },
                _ => break,
            }
        }
        let eq = self.skip_spaces(to);
        if self.b.get(eq) == Some(&b'=') && self.b.get(eq + 1) != Some(&b'=') {
            if let Some(end) = self.ends_value(at) {
                edits.push((end, end, ";".into()));
            }
            edits.push((at, at, "(".into()));
            edits.push((close + 1, close + 1, ")".into()));
        }
    }

    /// `catch (IOException | CrateException e)`: the types are written as one word, kept aside.
    fn multi_catch(&self, end: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) {
        let open = self.skip_spaces(end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        if !self.text[open..close].contains('|') {
            return;
        }
        let Some(last) = self.before(close) else { return };
        let name = (open..=last).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(last);
        let Some(types_end) = self.before(name).map(|p| p + 1) else { return };
        let mut at = self.skip(open + 1);
        if self.text[at..].starts_with("final ") {
            at = self.skip(at + 5);
        }
        if types_end <= at {
            return;
        }
        let first_end = self.type_end(at).map_or(types_end, |(names, _)| names);
        self.one_word(at, first_end, types_end, edits, aside);
    }

    /// `def List<Crate> crates` is written without `def`, and `def (name, weight) = ...` without
    /// what it declares, which the grammar does not know.
    fn declares(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let next = self.skip_spaces(end);
        if self.b.get(next) == Some(&b'(') && self.before(at).is_none_or(|p| !matches!(self.b[p], b'(' | b',')) {
            let Some(close) = self.matching(next) else { return };
            let eq = self.skip_spaces(close + 1);
            if self.b.get(eq) == Some(&b'=') && self.b.get(eq + 1) != Some(&b'=') {
                if let Some(end) = self.ends_value(at) {
                    edits.push((end, end, ";".into()));
                }
                edits.push(self.blank(at, eq + 1));
            }
            return;
        }
        // `def <T> T lock(...)`: the type parameters are taken out with `def`.
        if &self.text[at..end] == "def" && self.b.get(next) == Some(&b'<') && let Some(close) = self.matching(next) {
            edits.push(self.blank(at, close + 1));
            return;
        }
        let builtin = self.starts_word(next) && is_plain_type(&self.text[next..self.word_end(next)]) && &self.text[next..self.word_end(next)] != "def";
        if &self.text[at..end] == "def" && (builtin || self.b.get(next).is_some_and(|c| c.is_ascii_uppercase())) {
            let Some((_, type_end)) = self.type_end(next) else { return };
            let name = self.skip_spaces(type_end);
            if name > type_end && self.starts_word(name) && !self.b[name].is_ascii_uppercase() {
                edits.push(self.blank(at, end));
            }
        }
    }

    /// Whether the `(` at `open` follows `try`
    fn after_try(&self, open: usize) -> bool {
        self.before(open).is_some_and(|p| p >= 2 && &self.text[p - 2..=p] == "try" && (p < 3 || !is_word(self.b[p - 3])))
    }

    /// `try (def in = open()) { ... }` is written `try { def in = open(); ... }`.
    fn resources(&self, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let open = self.skip(end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let brace = self.skip(close + 1);
        if self.b.get(brace) != Some(&b'{') {
            return;
        }
        edits.push((open, open + 1, "{".into()));
        edits.push((close, close + 1, ";".into()));
        edits.push((brace, brace + 1, " ".into()));
    }

    /// `(line = reader.readLine())`: the grammar knows no assignment inside brackets. It is written
    /// as `(line == reader.readLine())`, which uses the same names.
    fn assigned_in_parens(&self, open: usize, edits: &mut Vec<(usize, usize, String)>) {
        // Brackets that group, or those of `while (...)` and `if (...)`; not those of a call
        let grouping = match self.before(open) {
            None => true,
            Some(p) if is_word(self.b[p]) => {
                let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
                matches!(&self.text[start..=p], "while" | "if" | "return")
            }
            Some(p) => !matches!(self.b[p], b')' | b']'),
        };
        if !grouping {
            return;
        }
        let at = self.skip_spaces(open + 1);
        if !self.starts_word(at) {
            return;
        }
        let eq = self.skip_spaces(self.word_end(at));
        if self.b.get(eq) == Some(&b'=') && self.b.get(eq + 1) != Some(&b'=') {
            edits.push((eq, eq + 1, "==".into()));
        }
    }

    /// `hold.crate?.name = 'tea'` sets the name when there is a crate. The grammar knows no `?.`
    /// before `=`, and it is written `.`: the names are the same. `eq` is where the `=` is.
    fn safe_target(&self, eq: usize, edits: &mut Vec<(usize, usize, String)>) {
        let mut depth = 0i32;
        let mut i = eq;
        while i > 0 && self.b[i - 1] != b'\n' {
            i -= 1;
            if !self.code(i) {
                continue;
            }
            match self.b[i] {
                b')' | b']' => depth += 1,
                b'(' | b'[' if depth > 0 => depth -= 1,
                b'(' | b'[' | b'{' | b'}' | b';' | b',' | b'=' => return,
                b'?' if depth == 0 && self.b.get(i + 1) == Some(&b'.') => edits.push((i, i + 1, String::new())),
                _ => {}
            }
        }
    }

    /// `switch (x) { case A -> load(x) }` is written with `case A : load(x)`, which the grammar
    /// knows. A switch that gives a value, as `def kind = switch (x) { ... }`, is written as one
    /// that does not, `def kind ; switch (x) { ... }`: the cases keep their code. The arrows go
    /// in `arrows`.
    fn arrow_switch(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>, arrows: &mut HashSet<usize>) {
        let open = self.skip_spaces(end);
        if self.b.get(open) != Some(&b'(') {
            return;
        }
        let Some(close) = self.matching(open) else { return };
        let brace = self.skip(close + 1);
        if self.b.get(brace) != Some(&b'{') {
            return;
        }
        let Some(last) = self.matching(brace) else { return };
        let mut depth = 0i32;
        let mut found = false;
        let mut i = brace + 1;
        while i < last {
            if !self.code(i) {
                i += 1;
                continue;
            }
            match self.b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                _ if depth == 0 && self.starts_word(i) => {
                    let word_end = self.word_end(i);
                    if matches!(&self.text[i..word_end], "case" | "default")
                        && let Some(arrow) = self.case_arrow(word_end, last, edits)
                    {
                        arrows.insert(arrow);
                        found = true;
                    }
                    i = word_end;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        if !found {
            return;
        }
        match self.before(at) {
            Some(p) if self.assigns(p) => edits.push((p, p + 1, ";".into())),
            Some(p) if is_word(self.b[p]) => {
                let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
                if &self.text[start..=p] == "return" {
                    edits.push(self.blank(start, p + 1));
                }
            }
            _ => {}
        }
    }

    /// The arrow of the case whose label starts at `from`, written ` :`. `case 'a', 'b' ->` is
    /// written `case 'a': case 'b' :`.
    fn case_arrow(&self, from: usize, last: usize, edits: &mut Vec<(usize, usize, String)>) -> Option<usize> {
        let mut depth = 0i32;
        let mut commas = Vec::new();
        for i in from..last {
            if !self.code(i) {
                continue;
            }
            match self.b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => commas.push(i),
                b'-' if depth == 0 && self.b.get(i + 1) == Some(&b'>') => {
                    edits.push((i, i + 2, " :".into()));
                    for c in commas {
                        edits.push((c, c + 1, ": case".into()));
                    }
                    return Some(i);
                }
                b':' if depth == 0 && self.b.get(i + 1) != Some(&b':') && !matches!(self.b[i - 1], b':' | b'?') => return None,
                b'\n' if depth == 0 => return None,
                _ => {}
            }
            if depth < 0 {
                return None;
            }
        }
        None
    }

    /// `def all = { load() }()` runs the closure at once. The grammar does not read the call, and
    /// its brackets are taken out: the closure keeps its code. Gives whether the closure at `open`
    /// is one.
    fn called_at_once(&self, open: usize, edits: &mut Vec<(usize, usize, String)>) -> bool {
        if self.before(open).is_none_or(|p| !self.assigns(p)) {
            return false;
        }
        let Some(close) = self.matching(open) else { return false };
        let call = self.skip_spaces(close + 1);
        if self.b.get(call) != Some(&b'(') || self.b.get(self.skip_spaces(call + 1)) != Some(&b')') {
            return false;
        }
        edits.push(self.blank(call, self.skip_spaces(call + 1) + 1));
        true
    }

    /// Whether the `=` at `at` assigns, and is no part of `==`, `!=`, `<=`, `+=` or `=~`
    fn assigns(&self, at: usize) -> bool {
        self.code(at)
            && self.b[at] == b'='
            && at > 0
            && !matches!(self.b[at - 1], b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'~' | b'?' | b':')
            && !matches!(self.b.get(at + 1), Some(b'=' | b'~'))
    }

    /// Whether the `=` at `eq` gives its value to more code, as in `return hold.crate = load()`,
    /// `a = b.c = d`, `put(k, v = new Crate())` and `full ? n = 1 : 2`. The grammar knows no such
    /// assignment, and it is written `?:`, which keeps the names on both sides and the type.
    fn assigned_value(&self, eq: usize) -> bool {
        if !self.assigns(eq) {
            return false;
        }
        let mut depth = 0i32;
        let mut comma = false;
        let mut i = eq;
        while i > 0 && self.b[i - 1] != b'\n' {
            i -= 1;
            if !self.code(i) {
                continue;
            }
            match self.b[i] {
                b')' | b']' | b'}' => depth += 1,
                b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
                b'(' => return self.called(i),
                b'[' | b'{' | b';' => return false,
                // `def a = 1, b = 2` declares two names, and `f(a = 1, b = 2)` gives two values.
                b',' if depth == 0 => comma = true,
                b'=' if depth == 0 && !comma && self.assigns(i) => return true,
                // `full ? n = 1 : 2`, and not `Map<String, ?> m = [:]`
                b'?' if depth == 0 && !comma && self.b[i - 1] == b' ' && self.b.get(i + 1) == Some(&b' ') => {
                    return self.before(i).is_some_and(|p| !matches!(self.b[p], b'<' | b','));
                }
                _ => {}
            }
        }
        let start = self.skip_spaces(i);
        !comma && self.text[start..].starts_with("return") && !self.b.get(start + 6).is_some_and(|c| is_word(*c))
    }

    /// Whether the brackets that open at `open` are those of a call, of `if` or `while`, or
    /// group, and not those of a declaration, an annotation, `for` or `catch`
    fn called(&self, open: usize) -> bool {
        let Some(p) = self.before(open) else { return true };
        if !is_word(self.b[p]) {
            return self.b[p] != b'>';
        }
        let start = (0..=p).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(p);
        let word = &self.text[start..=p];
        if matches!(word, "if" | "while" | "return") {
            return true;
        }
        if KEYWORDS.contains(&word) || start > 0 && self.b[start - 1] == b'@' {
            return false;
        }
        // A type or `def` before the name, or a body after the brackets
        let typed = self.before(start).is_some_and(|q| {
            if matches!(self.b[q], b'>' | b']') {
                return true;
            }
            let from = (0..=q).rev().take_while(|&i| is_word(self.b[i])).last().unwrap_or(q);
            is_word(self.b[q]) && !matches!(&self.text[from..=q], "new" | "return" | "else" | "assert" | "throw" | "in" | "case" | "yield")
        });
        let body = self.matching(open).is_some_and(|close| {
            let after = self.skip(close + 1);
            self.b.get(after) == Some(&b'{') || self.text[after..].starts_with("throws")
        });
        !typed && !body
    }

    /// `new String[] { 'tea', 'salt' }` is written as a list, `[ 'tea', 'salt' ]`.
    fn new_array(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>) {
        let Some((names, type_end)) = self.type_end(self.skip(end)) else { return };
        if type_end == names || !self.text[names..type_end].chars().all(|c| c == '[' || c == ']') {
            return;
        }
        let brace = self.skip_spaces(type_end);
        if self.b.get(brace) != Some(&b'{') {
            return;
        }
        let Some(close) = self.matching(brace) else { return };
        edits.push(self.blank(at, brace));
        edits.push((brace, brace + 1, "[".into()));
        edits.push((close, close + 1, "]".into()));
    }

    /// Whether the `catch` at `at` follows the block of another `catch`
    fn after_catch(&self, at: usize) -> bool {
        let Some(brace) = self.before(at).filter(|&p| self.b[p] == b'}') else { return false };
        let Some(open) = self.opening(brace) else { return false };
        let Some(paren) = self.before(open).filter(|&p| self.b[p] == b')') else { return false };
        let Some(start) = self.opening(paren) else { return false };
        let Some(word) = self.before(start).filter(|&p| self.b[p] == b'h') else { return false };
        word >= 4 && &self.text[word - 4..=word] == "catch"
    }

    /// `throws IOException, CrateException` is taken out, and the types are kept aside.
    fn throws(&self, at: usize, end: usize, edits: &mut Vec<(usize, usize, String)>, aside: &mut Aside) -> usize {
        let mut stop = end;
        let mut last = b' ';
        while stop < self.b.len() {
            let c = self.b[stop];
            if self.code(stop) && matches!(c, b'{' | b';' | b'}' | b'=') {
                break;
            }
            if c == b'\n' && last != b',' {
                break;
            }
            if !c.is_ascii_whitespace() {
                last = c;
            }
            stop += 1;
        }
        let line = self.line_of(at);
        for t in split_top(&self.text[end..stop], ',') {
            let t = t.trim();
            if !t.is_empty() {
                aside.throws.push((line, t.to_string()));
            }
        }
        edits.push(self.blank(at, stop));
        stop
    }
}

/// The parts of a list of types, split at `sep` outside `<...>`
fn split_top(text: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut from = 0;
    for (i, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ if c == sep && depth == 0 => {
                out.push(&text[from..i]);
                from = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

/// The source in a form that the grammar knows, and what was taken out of it
fn rewrite(source: &str) -> (String, Aside) {
    let b = source.as_bytes();
    let mut starts = vec![0];
    starts.extend(b.iter().enumerate().filter(|(_, c)| **c == b'\n').map(|(i, _)| i + 1));
    let scan = Scan { text: source, b, kind: bytes_of(b), starts };
    let mut aside = Aside::default();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut late: Vec<(usize, usize, String)> = Vec::new();
    // The arrows of the cases of a switch, which are no lambdas
    let mut arrows: HashSet<usize> = HashSet::new();
    let mut depth = 0usize;
    // The classes being read: the name and the depth of the body
    let mut classes: Vec<(String, usize)> = Vec::new();
    // A class whose header was read, until its body opens, and whether it is an enum
    let mut header: Option<(String, bool)> = None;
    // Where the scan goes on, past what an edit took care of
    let mut next;
    // How many `(` and `[` are open
    let mut nest = 0i32;
    // A doc comment is written as a plain one, and `/**/` as `/* */`: the grammar loses the code
    // around a doc comment that ends on its first line.
    for i in 0..b.len() {
        let starts = scan.kind[i] == Byte::Comment && (i == 0 || scan.kind[i - 1] != Byte::Comment || b[..i].ends_with(b"*/"));
        if starts && b[i..].starts_with(b"/**/") {
            edits.push((i + 2, i + 2, " ".into()));
        } else if starts && b[i..].starts_with(b"/**") {
            edits.push((i + 2, i + 3, " ".into()));
        }
    }
    // `"\033[0m"`: the grammar knows no escape by number. The text of a string names no code.
    // In a slashy string, `~/\d+/`, a `\` that is no escape is written as a space: the grammar
    // reads `\\/` as the end of the string, and Groovy as a `\` and a `/`.
    let mut i = 0;
    while i < b.len() {
        if scan.kind[i] == Byte::Text && b[i] == b'/' && (i == 0 || scan.kind[i - 1] != Byte::Text) {
            let mut j = i + 1;
            while j < b.len() && scan.kind[j] == Byte::Text && !(b[j] == b'/' && (j + 1 == b.len() || scan.kind[j + 1] != Byte::Text)) {
                if b[j] == b'\\' && b.get(j + 1) == Some(&b'/') {
                    j += 2;
                    continue;
                }
                if b[j] == b'\\' {
                    edits.push((j, j + 1, " ".into()));
                }
                // `~/^[a-z]+$/`: a `$` that starts no value
                if b[j] == b'$' && !b.get(j + 1).is_some_and(|c| *c == b'{' || c.is_ascii_alphabetic() || *c == b'_') {
                    edits.push((j, j + 1, " ".into()));
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    // `"${crates.collect { it.name }}"`: in a string the scan sees no code, and the grammar reads
    // no closure given to a call without brackets. It is written `crates.collect ({ it.name })`.
    let mut i = 0;
    while i + 1 < b.len() {
        if scan.kind[i] == Byte::Text && b[i] == b'$' && b[i + 1] == b'{' && (i == 0 || b[i - 1] != b'\\') {
            let close = |open: usize| {
                let mut depth = 0usize;
                for j in open..b.len() {
                    match b[j] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(j);
                            }
                        }
                        b'\n' if scan.kind[j] != Byte::Text => return None,
                        _ => {}
                    }
                }
                None
            };
            let Some(end) = close(i + 1) else {
                i += 2;
                continue;
            };
            // `${-> crates}` is read when the string is: the grammar knows `${ crates}`.
            let first = i + 2 + b[i + 2..end].iter().take_while(|c| c.is_ascii_whitespace()).count();
            if b[first..end].starts_with(b"->") {
                edits.push((first, first + 2, "  ".into()));
            }
            for j in i + 2..end {
                let before = b[i + 2..j].iter().rposition(|c| !c.is_ascii_whitespace()).map(|p| b[i + 2 + p]);
                if b[j] == b'{' && before.is_some_and(|c| is_word(c) && c != b'$') && let Some(c) = close(j) {
                    edits.push((j, j + 1, "({".into()));
                    edits.push((c + 1, c + 1, ")".into()));
                }
                // `${crates.collect(c -> c.name)}` is written `${crates.collect({ c -> c.name })}`.
                if b[j] == b'(' {
                    let name = j + 1 + b[j + 1..end].iter().take_while(|c| c.is_ascii_whitespace()).count();
                    let name_end = name + b[name..end].iter().take_while(|c| is_word(**c)).count();
                    let arrow = name_end + b[name_end..end].iter().take_while(|c| c.is_ascii_whitespace()).count();
                    if name_end > name && b[name..end].first().is_some_and(|c| !c.is_ascii_digit()) && b[arrow..end].starts_with(b"->") {
                        let mut depth = 0usize;
                        let mut quote = None;
                        for k in j..end {
                            match (quote, b[k]) {
                                (Some(q), c) if c == q => quote = None,
                                (Some(_), _) => {}
                                (None, b'\'' | b'"') => quote = Some(b[k]),
                                (None, b'(') => depth += 1,
                                (None, b')') => {
                                    depth -= 1;
                                    if depth == 0 {
                                        edits.push((j + 1, j + 1, "{ ".into()));
                                        edits.push((k, k, " }".into()));
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            i = end + 1;
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i + 1 < b.len() {
        if scan.kind[i] == Byte::Text && b[i] == b'\\' {
            if matches!(b[i + 1], b'0'..=b'7') && scan.kind[i + 1] == Byte::Text {
                edits.push((i + 1, i + 2, "t".into()));
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    let mut line_start = true;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line_start = true;
        }
        if !scan.code(i) || c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let first = std::mem::take(&mut line_start);
        // The first code of a line in the body of a class starts a member.
        if first && let Some((name, _)) = classes.last().filter(|(_, d)| *d == depth) {
            scan.member(i, name, &mut edits, &mut aside);
        }
        // `['tea', 'salt'].each { ... }` on a line of its own starts a statement, which the grammar
        // would read as a part of the line before it.
        if first && nest == 0 && matches!(c, b'[' | b'(') && let Some(end) = scan.ends_value(i) {
            edits.push((end, end, ";".into()));
        }
        if c == b'(' {
            scan.assigned_in_parens(i, &mut edits);
        }
        match c {
            // `crates.@weight` reads the field: the grammar knows `crates.weight`.
            b'.' if b.get(i + 1) == Some(&b'@') => {
                edits.push((i + 1, i + 2, String::new()));
                i += 2;
                continue;
            }
            b'@' if scan.starts_word(i + 1) => scan.annotation(i, &mut edits),
            // `Crate::weight` is written `Crate.&weight`, which the grammar knows.
            b':' if b.get(i + 1) == Some(&b':') && i > 0 && (is_word(b[i - 1]) || b[i - 1] == b')') && scan.starts_word(i + 2) => {
                edits.push((i, i + 2, ".&".into()));
                i += 2;
                continue;
            }
            b'-' if b.get(i + 1) == Some(&b'>') && !arrows.contains(&i) => scan.lambda(i, &mut edits, &mut late),
            b'=' if scan.assigned_value(i) => edits.push((i, i + 1, "?:".into())),
            b'=' if scan.assigns(i) => scan.safe_target(i, &mut edits),
            b'{' if scan.called_at_once(i, &mut edits) => depth += 1,
            // A line that goes on after `\`
            b'\\' if matches!(b.get(i + 1), Some(b'\n' | b'\r')) => edits.push((i, i + 1, " ".into())),
            b'(' if let Some(_) = scan.cast(i, &mut edits, &mut aside) => nest += 1,
            // `Collections.<String, Crate>emptyMap()`
            b'<' if i > 0 && b[i - 1] == b'.' && let Some(close) = scan.matching(i) => {
                edits.push(scan.blank(i, close + 1));
                i = close + 1;
                continue;
            }
            b'{' => {
                depth += 1;
                if let Some((name, is_enum)) = header.take() {
                    classes.push((name, depth));
                    // The cases need no other edit: the scan goes on after them.
                    if is_enum {
                        i = scan.constants(i + 1, &mut edits).max(i + 1);
                        continue;
                    }
                }
            }
            b'}' => {
                if classes.last().is_some_and(|(_, d)| *d == depth) {
                    classes.pop();
                }
                depth = depth.saturating_sub(1);
            }
            b'(' | b'[' => nest += 1,
            b')' | b']' => nest -= 1,
            // `Crate... more` takes any number of crates: the grammar knows `Crate[] more`.
            b'.' if b[i..].starts_with(b"...") && scan.before(i).is_some_and(|p| is_word(b[p]) || matches!(b[p], b'>' | b']')) => {
                edits.push((i, i + 3, "[] ".into()));
                i += 3;
                continue;
            }
            _ => {}
        }
        if !scan.starts_word(i) {
            i += 1;
            continue;
        }
        let end = scan.word_end(i);
        let word = &source[i..end];
        let after_dot = scan.before(i).is_some_and(|p| b[p] == b'.');
        next = end;
        match word {
            _ if after_dot => scan.closure_call(i, end, &mut edits),
            _ if UNKNOWN_MODIFIERS.contains(&word) && scan.before_name(end) => edits.push(scan.blank(i, end)),
            "class" | "interface" | "trait" | "enum" => {
                if let Some((name, is_enum, brace)) = scan.header(i, end, word, &mut edits, &mut aside) {
                    header = Some((name, is_enum));
                    next = brace;
                }
            }
            "for" => scan.for_loop(i, end, &mut edits, &mut aside),
            "switch" => scan.arrow_switch(i, end, &mut edits, &mut arrows),
            // `_ | name` in the table of a test of Spock, and `{ _ -> 1 }`: the grammar reads no `_`.
            "_" => edits.push((i, end, "__".into())),
            "new" => {
                scan.new_array(i, end, &mut edits);
                next = scan.new_types(end, &mut edits, &mut aside);
                // At the start of a statement
                if first || scan.before(i).is_none_or(|p| matches!(b[p], b'{' | b';' | b'>')) {
                    scan.new_assigned(i, end, &mut edits);
                }
            }
            "assert" => scan.assertion(end, &mut edits),
            // The grammar reads one `catch`: each one after it is written `try {} catch (...) {`.
            "catch" => {
                if scan.after_catch(i) {
                    edits.push((i, i, "try {} ".into()));
                }
                scan.multi_catch(end, &mut edits, &mut aside);
            }
            // `return` alone on its line gives nothing: the next line is no value of it.
            "return" if {
                let after = scan.skip_spaces(end);
                after >= b.len() || matches!(b[after], b'\n' | b'\r') || scan.kind[after] == Byte::Comment
            } => edits.push((end, end, ";".into())),
            // `synchronized (hold) { ... }` runs its block.
            "synchronized" if b.get(scan.skip_spaces(end)) == Some(&b'(') => edits.push((i, end, format!("if{}", " ".repeat(end - i - 2)))),
            // `def f(final String name)`, and not `try (final hold = ...)`
            "final" if scan.before(i).is_some_and(|p| matches!(b[p], b'(' | b',') && !scan.after_try(p)) => edits.push(scan.blank(i, end)),
            "try" => scan.resources(end, &mut edits),
            "def" | "final" => scan.declares(i, end, &mut edits),
            // `x as List<Crate>`, `x as byte[]` and `x instanceof List<Crate>`
            "as" | "instanceof" | "in" => {
                let at = scan.skip_spaces(end);
                if let Some((names, type_end)) = scan.type_end(at).filter(|(n, e)| e > n || &source[at..*n] == "byte") {
                    scan.one_word(at, names, type_end, &mut edits, &mut aside);
                    next = type_end;
                }
                // `x instanceof Crate c` names the crate `c`: the grammar reads no name there.
                if word == "instanceof" && let Some((_, type_end)) = scan.type_end(at) {
                    let name = scan.skip_spaces(type_end);
                    if name > type_end && scan.starts_word(name) && !KEYWORDS.contains(&&source[name..scan.word_end(name)]) {
                        let after = scan.skip_spaces(scan.word_end(name));
                        if matches!(b.get(after), Some(b')' | b'&' | b'|' | b';' | b'?')) {
                            edits.push(scan.blank(name, scan.word_end(name)));
                        }
                    }
                }
            }
            "throws" => next = scan.throws(i, end, &mut edits, &mut aside),
            // `var x = 1` is `def x = 1`.
            "var" if scan.starts_word(scan.skip(end)) => {
                let name_end = scan.word_end(scan.skip(end));
                let eq = scan.skip_spaces(name_end);
                if b.get(eq) == Some(&b'=') && b.get(eq + 1) != Some(&b'=') {
                    edits.push((i, end, "def".into()));
                }
            }
            // `static { ... }` runs once for the class.
            "static" if b.get(scan.skip(end)) == Some(&b'{') => {
                aside.statics.insert(scan.line_of(scan.skip(end)));
                edits.push(scan.blank(i, end));
            }
            // `when:` alone on its line, a label of Spock that names no code
            _ if first && nest == 0 && b.get(end) == Some(&b':') && b.get(end + 1) != Some(&b':') && {
                let after = scan.skip_spaces(end + 1);
                after >= b.len() || matches!(b[after], b'\n' | b'\r') || scan.kind[after] != Byte::Code
            } && !KEYWORDS.contains(&word) =>
            {
                if let Some(end) = scan.ends_value(i) {
                    edits.push((end, end, ";".into()));
                }
                edits.push(scan.blank(i, end + 1));
                next = end + 1;
            }
            _ if !KEYWORDS.contains(&word) || word == "byte" => {
                if let Some(end) = scan.typed(i, &mut edits, &mut aside) {
                    next = end;
                } else {
                    scan.closure_call(i, end, &mut edits);
                    scan.command(i, end, &mut edits);
                }
            }
            _ => {}
        }
        i = next;
    }
    // Each edit in the order of the source, an edit that overlaps one before it left out. What is
    // put in at a place comes before what replaces the code there.
    edits.append(&mut late);
    edits.sort_by_key(|e| (e.0, e.1 != e.0));
    let mut out = String::with_capacity(source.len() + 64);
    let mut at = 0;
    for (from, to, text) in edits {
        if from < at {
            continue;
        }
        out.push_str(&source[at..from]);
        out.push_str(&text);
        at = to;
    }
    out.push_str(&source[at..]);
    (out, aside)
}

// ---------- reading the syntax ----------

struct Reader<'s> {
    source: &'s str,
    aside: Aside,
    /// The type parameters of the classes being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// The classes of `new Runnable() { ... }`, written before the statement that makes them
    anonymous: RefCell<Vec<Stmt>>,
}

/// The parts of a node: its named children, and `this`, but no comment
fn kids<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).filter(|n| (n.is_named() && !matches!(n.kind(), "comment" | "groovy_doc")) || n.kind() == "this").collect()
}

fn kid<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    kids(node).into_iter().find(|n| n.kind() == kind)
}

/// Whether one of the node's words, as `->` or `static`, is `word`
fn has_word(node: Node, word: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|n| n.kind() == word)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn param(name: &str, line: Line, hint: Option<Expr>) -> Param {
    Param { name: name.to_string(), line, hint, default: None, spread: false }
}

/// `super(...)` or `this(...)` at the start of a constructor
fn calls_constructor(stmt: &Stmt) -> bool {
    let Stmt::Expr(Expr { kind: ExprKind::Call(callee, _), .. }) = stmt else { return false };
    matches!(&callee.kind, ExprKind::Attr(_, name) if name == "constructor")
}

/// The words of a declaration that say nothing of what it means
fn is_plain_type(name: &str) -> bool {
    matches!(name, "def" | "var" | "void" | "int" | "long" | "short" | "byte" | "char" | "boolean" | "float" | "double")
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

    fn plain(&self, node: Node) -> Expr {
        Expr { line: self.line(node), kind: ExprKind::Plain }
    }

    /// The name of a method or a key: the text of a name, or of a string as `"pays out a turn"`
    fn name_of(&self, node: Node) -> String {
        match node.kind() {
            "quoted_identifier" | "string" => kids(node).into_iter().filter(|n| n.kind() == "string_content").map(|n| self.text(n)).collect(),
            _ => self.text(node),
        }
    }

    /// The text of a dotted name, without spaces
    fn dotted_text(&self, node: Node) -> String {
        self.source[node.byte_range()].chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// A statement at the top of a file
    fn top(&self, node: Node, top: &mut Top) {
        match node.kind() {
            "groovy_package" => {
                if let Some(n) = kid(node, "qualified_name") {
                    top.package = self.dotted_text(n);
                    top.package_line = self.line(node);
                }
            }
            "groovy_import" => top.imports.extend(self.import(node)),
            "shebang" | "label" => {}
            "class_definition" => {
                if let Some(c) = self.class(node) {
                    top.classes.push(c.name.clone());
                    top.body.extend(self.anonymous.take());
                    top.body.push(Stmt::Class(c));
                }
            }
            // What the grammar could not read: the statements in it are still read.
            "ERROR" => {
                for k in kids(node) {
                    if k.kind() != "identifier" {
                        self.top(k, top);
                    }
                }
            }
            // A variable of a script is seen by the code after it, as one of a file.
            "declaration" => {
                let mut here = Vec::new();
                self.declaration(node, true, &mut here);
                top.body.extend(self.anonymous.take());
                top.body.extend(here);
            }
            _ => self.statement(node, &mut top.body),
        }
    }

    // ---------- imports ----------

    /// `import a.b.Crate`, `import a.b.*`, `import a.b.Crate as Box`, `import static a.b.Tally.count`
    fn import(&self, node: Node) -> Option<Stmt> {
        let line = self.line(node);
        let path = node.child_by_field_name("import")?;
        let all = kid(node, "wildcard_import").is_some();
        let alias = node.child_by_field_name("import_alias").map(|a| self.text(a));
        let dotted = self.dotted_text(path);
        let parts: Vec<&str> = dotted.split('.').collect();
        // A package is written in lower case and a class in upper case: `a.b` and `Outer.Inner`.
        let class_at = parts.iter().position(|p| p.starts_with(char::is_uppercase));
        let (space, rest) = match class_at {
            Some(at) => (parts[..at].join("."), parts[at..].to_vec()),
            None if all => (parts.join("."), Vec::new()),
            None => (parts[..parts.len().saturating_sub(1)].join("."), parts[parts.len().saturating_sub(1)..].to_vec()),
        };
        if all {
            let dotted = match rest.is_empty() {
                true => space,
                false => format!("{space}\u{0}{}", rest.join(".")),
            };
            return Some(Stmt::From { dotted, up: 0, names: Vec::new(), all: true, line });
        }
        let (name, around) = rest.split_last()?;
        let dotted = match around.is_empty() {
            true => space,
            false => format!("{space}\u{0}{}", around.join(".")),
        };
        let known_as = alias.unwrap_or_else(|| name.to_string());
        Some(Stmt::From { dotted, up: 0, names: vec![Imported { name: name.to_string(), known_as, line }], all: false, line })
    }

    // ---------- classes ----------

    /// Annotations are uses of their types: `@Override` is a use of `Override`.
    fn annotations(&self, node: Node) -> Vec<Expr> {
        kids(node).into_iter().filter(|n| n.kind() == "annotation").map(|a| self.annotation(a)).collect()
    }

    fn annotation(&self, a: Node) -> Expr {
        let line = self.line(a);
        let mut parts = Vec::new();
        for c in kids(a) {
            match c.kind() {
                "identifier" => parts.push(name_expr(&self.text(c), self.line(c))),
                "argument_list" => parts.extend(self.args(c).into_iter().map(named_part)),
                _ => {}
            }
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    fn has_modifier(&self, node: Node, word: &str) -> bool {
        kids(node).into_iter().any(|n| n.kind() == "modifier" && self.text(n) == word)
    }

    fn class(&self, node: Node) -> Option<Class> {
        let names: Vec<String> = node
            .child_by_field_name("generics")
            .map(kids)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.child_by_field_name("name"))
            .map(|n| self.text(n))
            .collect();
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let class = self.class_inside(node);
        self.generics.borrow_mut().truncate(depth);
        class
    }

    fn class_inside(&self, node: Node) -> Option<Class> {
        let name_node = node.child_by_field_name("name")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let interface = has_word(node, "interface") || has_word(node, "@interface");
        let decorators = self.annotations(node);
        let mut bases = Vec::new();
        let mut extends = false;
        if let Some(parent) = node.child_by_field_name("superclass") {
            bases.push(Arg { name: None, spread: false, value: self.hint(parent) });
            extends = !interface;
        }
        for (parent, from_extends) in self.aside.parents.get(&at).into_iter().flatten() {
            bases.push(Arg { name: None, spread: false, value: self.type_text(parent, at) });
            extends |= *from_extends;
        }
        let is_enum = self.aside.enums.contains(&at);
        let mut body = Vec::new();
        if let Some(members) = node.child_by_field_name("body") {
            self.members(members, &name, is_enum, &mut body);
        }
        // Groovy, as Java, calls the constructor of the parent class when a constructor calls no
        // other, and gives a class with no constructor one that does that.
        if extends {
            let calls_parent = |line: Line| {
                let parent = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                let callee = Expr { line, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) };
                Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), Vec::new()) })
            };
            let mut found = false;
            for stmt in &mut body {
                let Stmt::Function(f) = stmt else { continue };
                if f.name != "constructor" {
                    continue;
                }
                found = true;
                if !f.body.iter().find(|s| !matches!(s, Stmt::Class(_))).is_some_and(calls_constructor) {
                    f.body.insert(0, calls_parent(f.line));
                }
            }
            if !found {
                body.push(Stmt::Function(Function {
                    name: "constructor".into(),
                    line: at,
                    end: at,
                    params: vec![param("this", at, None)],
                    returns: None,
                    decorators: Vec::new(),
                    body: vec![calls_parent(at)],
                    doc: None,
                }));
            }
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    /// The members of the body of a class
    fn members(&self, members: Node, class: &str, is_enum: bool, body: &mut Vec<Stmt>) {
        let mut constants = is_enum;
        for m in kids(members) {
            match m.kind() {
                "declaration" => {
                    let mut out = Vec::new();
                    self.declaration(m, true, &mut out);
                    body.extend(self.anonymous.take());
                    body.extend(out);
                }
                "function_definition" | "function_declaration" => {
                    let f = self.function(m, Some(class));
                    body.extend(self.anonymous.take());
                    body.push(Stmt::Function(f));
                }
                "class_definition" => {
                    if let Some(c) = self.class(m) {
                        body.extend(self.anonymous.take());
                        body.push(Stmt::Class(c));
                    }
                }
                // `{ ... }` runs for each object, and `static { ... }` once for the class.
                "closure" => {
                    let line = self.line(m);
                    let once = self.aside.statics.contains(&line);
                    let code = self.block(m);
                    body.extend(self.anonymous.take());
                    body.push(Stmt::Function(Function {
                        name: "initializer".into(),
                        line,
                        end: self.end(m),
                        params: if once { Vec::new() } else { vec![param("this", line, None)] },
                        returns: None,
                        decorators: if once { vec![name_expr("classmethod", line)] } else { Vec::new() },
                        body: code,
                        doc: None,
                    }));
                }
                // The cases of an enum, which the rewriting wrote as a list
                "list" if constants => {
                    constants = false;
                    self.constants(m, class, body);
                }
                "ERROR" => self.members(m, class, false, body),
                _ => {}
            }
        }
    }

    /// `HIGH, LOW` or `BOWLINE(1), HITCH(2)`: each case is a field that holds an object of the enum
    fn constants(&self, list: Node, enum_name: &str, body: &mut Vec<Stmt>) {
        let items = kids(list);
        for (i, item) in items.iter().copied().enumerate() {
            let (name_node, args_node) = match item.kind() {
                "identifier" => (item, None),
                "function_call" | "juxt_function_call" => match item.child_by_field_name("function") {
                    Some(f) if f.kind() == "identifier" => (f, item.child_by_field_name("args")),
                    _ => continue,
                },
                _ => continue,
            };
            let case = self.text(name_node);
            let line = self.line(name_node);
            let mut args = Vec::new();
            let mut given = args_node.map(|a| self.args(a)).unwrap_or_default();
            // `SLACK { ... }`, which the grammar reads as a name and a closure after it in the list
            if let Some(own) = items.get(i + 1).filter(|n| n.kind() == "closure" && item.kind() == "identifier") {
                given.push(Arg { name: None, spread: false, value: self.expr(*own) });
            }
            for a in given {
                match a.value.kind {
                    // A case with a body is an object of a class of its own.
                    ExprKind::Func(f) => {
                        let class = Class {
                            name: format!("{enum_name}${case}"),
                            line,
                            end: f.end,
                            bases: vec![Arg { name: None, spread: false, value: name_expr(enum_name, line) }],
                            decorators: Vec::new(),
                            body: f.body.into_iter().map(|s| match s {
                                Stmt::Function(mut m) => {
                                    m.params.insert(0, param("this", m.line, None));
                                    Stmt::Function(m)
                                }
                                other => other,
                            }).collect(),
                            doc: None,
                        };
                        body.push(Stmt::Class(class));
                    }
                    _ => args.push(a),
                }
            }
            let made = Expr { line, kind: ExprKind::Call(Box::new(name_expr(enum_name, line)), args) };
            body.push(Stmt::Assign { targets: vec![name_expr(&case, line)], hint: None, value: Some(made) });
        }
    }

    // ---------- functions ----------

    /// A method of `class`, or a function of a script or of another function
    fn function(&self, node: Node, class: Option<&str>) -> Function {
        let name_node = node.child_by_field_name("function");
        let name = name_node.map(|n| self.name_of(n)).unwrap_or_default();
        let at = name_node.map_or(self.line(node), |n| self.line(n));
        let made = class.is_some() && self.aside.constructors.contains(&at);
        let mut decorators = self.annotations(node);
        let mut params = Vec::new();
        if class.is_some() {
            params.push(param("this", at, None));
            if self.has_modifier(node, "static") {
                decorators.push(name_expr("classmethod", at));
            }
        }
        if let Some(list) = node.child_by_field_name("parameters") {
            let list: Vec<Node> = kids(list).into_iter().filter(|p| p.kind() == "parameter").collect();
            params.extend(list.iter().filter_map(|p| self.param(*p)));
            // `String... names` and `String[] names` as the last parameter take any number of values.
            let last = list.last().and_then(|p| p.child_by_field_name("type"));
            if last.is_some_and(|t| t.kind() == "array_type" || self.aside.types.get(&(self.line(t), self.text(t))).is_some_and(|w| w.ends_with("[]"))) {
                if let Some(p) = params.last_mut().filter(|p| p.name != "this") {
                    p.spread = true;
                }
            }
        }
        let ty = node.child_by_field_name("type");
        let void = ty.is_some_and(|t| self.text(t) == "void");
        let returns = ty.filter(|_| !made).and_then(|t| self.type_hint(t));
        let body_node = node.child_by_field_name("body");
        let mut body = Vec::new();
        // `throws X` is a use of `X`.
        let header_end = body_node.map_or(self.end(node), |b| self.line(b));
        for (line, t) in self.aside.throws.iter().filter(|(line, _)| (at..=header_end).contains(line)) {
            body.push(Stmt::Expr(Expr { line: *line, kind: ExprKind::Other(vec![self.type_text(t, *line)]) }));
        }
        if let Some(b) = body_node {
            body.extend(self.block(b));
            // A method gives back its last value.
            if !made && !void && let Some(Stmt::Expr(e)) = body.last().cloned() {
                body.pop();
                body.push(Stmt::Return(Some(e.clone()), e.line));
            }
        }
        let name = if made { "constructor".to_string() } else { name };
        Function { name, line: at, end: self.end(node), params, returns, decorators, body, doc: None }
    }

    fn param(&self, p: Node) -> Option<Param> {
        let name = p.child_by_field_name("name")?;
        let hint = p.child_by_field_name("type").and_then(|t| self.type_hint(t));
        let default = p.child_by_field_name("value").map(|v| self.expr(v));
        Some(Param { name: self.text(name), line: self.line(name), hint, default, spread: false })
    }

    /// The type of a declaration, unless it is `def` or a type of numbers or truth
    fn type_hint(&self, node: Node) -> Option<Expr> {
        match is_plain_type(&self.text(node)) {
            true => None,
            false => Some(self.hint(node)),
        }
    }

    /// A closure: a function written in place, which gives back its last value
    fn closure(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        match kid(node, "parameter_list") {
            Some(list) => params.extend(kids(list).into_iter().filter(|p| p.kind() == "parameter").filter_map(|p| self.param(p))),
            None if !has_word(node, "->") && uses_it(node, self.source) => params.push(param("it", at, None)),
            None => {}
        }
        let mut body = self.block(node);
        if let Some(Stmt::Expr(e)) = body.last().cloned() {
            body.pop();
            body.push(Stmt::Return(Some(e.clone()), e.line));
        }
        Function { name: String::new(), line: at, end: self.end(node), params, returns: None, decorators: vec![name_expr("lambda", at)], body, doc: None }
    }

    // ---------- statements ----------

    /// The statements of a block, which the grammar reads as a closure, or a statement alone
    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "closure" => {
                for k in kids(node).into_iter().filter(|k| k.kind() != "parameter_list") {
                    self.statement(k, &mut out);
                }
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let mut here = Vec::new();
        self.statement_inside(node, &mut here);
        // An anonymous class made in the statement is defined just before it.
        out.extend(self.anonymous.take());
        out.extend(here);
    }

    fn statement_inside(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "declaration" => self.declaration(node, false, out),
            "assignment" => self.assignment(node, out),
            "function_definition" | "function_declaration" => out.push(Stmt::Function(self.function(node, None))),
            "class_definition" => {
                if let Some(c) = self.class(node) {
                    out.push(Stmt::Class(c));
                }
            }
            "if_statement" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                let other = node.child_by_field_name("else_body").map(|b| self.block(b)).unwrap_or_default();
                out.push(Stmt::If { test, body, other });
            }
            "for_in_loop" => {
                let target = node.child_by_field_name("variable").map(|v| name_expr(&self.text(v), self.line(v))).unwrap_or(self.plain(node));
                let over = node.child_by_field_name("collection").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let mut body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                if let Some(ty) = self.aside.loops.get(&line) {
                    body.insert(0, Stmt::Assign { targets: vec![target.clone()], hint: Some(self.type_text(ty, line)), value: None });
                }
                out.push(Stmt::For { target, over, body, other: Vec::new() });
            }
            "for_loop" => {
                let mut test = Expr { line, kind: ExprKind::Plain };
                let mut step = Vec::new();
                if let Some(head) = kid(node, "for_parameters") {
                    let mut cursor = head.walk();
                    for (i, c) in head.children(&mut cursor).enumerate() {
                        if !c.is_named() {
                            continue;
                        }
                        match head.field_name_for_child(i as u32) {
                            Some("initializer") => self.statement(c, out),
                            Some("condition") => test = self.expr(c),
                            Some("increment") => self.statement(c, &mut step),
                            _ => {}
                        }
                    }
                }
                let mut body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                body.extend(step);
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "while_loop" | "do_while_loop" => {
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "switch_statement" => {
                if let Some(v) = node.child_by_field_name("value") {
                    out.push(Stmt::Expr(self.expr(v)));
                }
                for case in node.child_by_field_name("body").map(kids).unwrap_or_default().into_iter().filter(|c| c.kind() == "case") {
                    let value = case.child_by_field_name("value");
                    let test = value.map(|v| self.expr(v)).unwrap_or(self.plain(case));
                    let mut body = Vec::new();
                    for s in kids(case).into_iter().filter(|s| Some(s.id()) != value.map(|v| v.id())) {
                        self.statement(s, &mut body);
                    }
                    out.push(Stmt::If { test, body, other: Vec::new() });
                }
            }
            "try_statement" => out.push(self.try_statement(node)),
            "return" => out.push(Stmt::Return(kids(node).first().map(|e| self.expr(*e)), line)),
            // `throw new CrateException('empty')`, which the grammar reads as a call of `throw`
            "juxt_function_call" if node.child_by_field_name("function").is_some_and(|f| self.text(f) == "throw") => {
                let args = node.child_by_field_name("args").map(|a| self.args(a)).unwrap_or_default();
                out.push(Stmt::Raise(args.into_iter().map(|a| a.value).collect()));
            }
            "assertion" => out.extend(kids(node).into_iter().map(|e| Stmt::Expr(self.expr(e)))),
            "break" | "continue" => out.push(Stmt::Jump),
            "label" | "groovy_import" | "groovy_package" | "shebang" => {}
            // What the grammar could not read: the statements in it are still read, but not a
            // name alone, which may be a word the grammar does not know.
            "ERROR" => {
                for k in kids(node).into_iter().filter(|k| k.kind() != "identifier") {
                    self.statement_inside(k, out);
                }
            }
            _ => out.push(Stmt::Expr(self.expr(node))),
        }
    }

    /// `String name = 'x'`, `def crate = new Crate()`: a variable of a function, or else of a class
    /// or a script
    fn declaration(&self, node: Node, field: bool, out: &mut Vec<Stmt>) {
        for e in self.annotations(node) {
            out.push(Stmt::Expr(e));
        }
        let Some(name) = node.child_by_field_name("name") else { return };
        let line = self.line(name);
        let hint = node.child_by_field_name("type").and_then(|t| self.type_hint(t));
        let hint = if field { hint } else { Some(hint.unwrap_or_else(|| name_expr(DECLARES, line))) };
        let value = node.child_by_field_name("value").map(|v| self.expr(v));
        out.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint, value });
    }

    /// `a = b`, `a.b = c`, `a[i] = c`, `a += b`, `a++`
    fn assignment(&self, node: Node, out: &mut Vec<Stmt>) {
        let parts = kids(node);
        if let [one] = &parts[..] {
            let target = kids(*one).first().map(|t| self.expr(*t)).unwrap_or(self.plain(node));
            out.push(Stmt::Change(target, self.plain(node)));
            return;
        }
        let (Some(left), Some(right)) = (parts.first(), parts.last()) else { return };
        let target = self.expr(*left);
        let value = self.expr(*right);
        let mut cursor = node.walk();
        let operator = node.children(&mut cursor).find(|c| !c.is_named() && c.kind() != "this").map(|c| c.kind().to_string()).unwrap_or_else(|| "=".into());
        match operator.as_str() {
            "=" => out.push(Stmt::Assign { targets: vec![target], hint: None, value: Some(value) }),
            _ => out.push(Stmt::Change(target, value)),
        }
    }

    fn try_statement(&self, node: Node) -> Stmt {
        let body = node.child_by_field_name("body").map(|b| self.block(b)).unwrap_or_default();
        let mut catches = Vec::new();
        if let Some(caught) = node.child_by_field_name("catch_exception") {
            let (error, known_as) = match caught.kind() {
                "declaration" => (
                    caught.child_by_field_name("type").map(|t| self.hint(t)),
                    caught.child_by_field_name("name").map(|n| self.text(n)),
                ),
                // `catch (IOException | CrateException e)`: the grammar reads the types as a value
                // and the name apart.
                _ => {
                    let mut types = Vec::new();
                    let mut todo = vec![caught];
                    while let Some(t) = todo.pop() {
                        match t.kind() {
                            "binary_op" => todo.extend(kids(t).into_iter().rev()),
                            _ => types.push(self.hint(t)),
                        }
                    }
                    let name = kids(node).into_iter().filter(|k| k.kind() == "ERROR").flat_map(kids).find(|k| k.kind() == "identifier").map(|n| self.text(n));
                    let error = match types.len() {
                        1 => types.pop(),
                        _ => Some(Expr { line: self.line(caught), kind: ExprKind::Other(types) }),
                    };
                    (error, name)
                }
            };
            let code = node.child_by_field_name("catch_body").map(|b| self.block(b)).unwrap_or_default();
            catches.push(Catch { error, known_as, body: code });
        }
        let last = node.child_by_field_name("finally_body").map(|b| self.block(b)).unwrap_or_default();
        Stmt::Try { body, catches, other: Vec::new(), last }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for a in kids(list) {
            match a.kind() {
                "map_item" => {
                    let key = a.child_by_field_name("key");
                    let value = a.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(a));
                    match key.filter(|k| matches!(k.kind(), "identifier" | "string")) {
                        Some(k) => out.push(Arg { name: Some(self.name_of(k)), spread: false, value }),
                        None => out.push(Arg { name: None, spread: false, value: self.expr(a) }),
                    }
                }
                // `f(*items)` passes each thing of the list.
                "access_op" if kids(a).len() == 1 => out.push(Arg { name: None, spread: true, value: self.expr(kids(a)[0]) }),
                _ => out.push(Arg { name: None, spread: false, value: self.expr(a) }),
            }
        }
        out
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => match self.text(node).as_str() {
                "super" => Call(Box::new(name_expr("super", line)), Vec::new()),
                name => Name(name.to_string()),
            },
            "this" => Name("this".into()),
            "number_literal" => match self.text(node).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "boolean_literal" => Plain,
            "null" => Nothing,
            "string" | "quoted_identifier" => self.string(node),
            "list" => List(kids(node).into_iter().map(|e| self.expr(e)).collect()),
            "map" => Dict(
                kids(node)
                    .into_iter()
                    .filter(|i| i.kind() == "map_item")
                    .map(|i| {
                        let key = i.child_by_field_name("key").map(|k| match k.kind() {
                            // `[name: x]`: the key is the text `name`.
                            "identifier" => Expr { line: self.line(k), kind: Text(self.text(k)) },
                            _ => self.expr(k),
                        });
                        let value = i.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(i));
                        (key, value)
                    })
                    .collect(),
            ),
            "map_item" => {
                let value = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                Other(vec![value])
            }
            "parenthesized_expression" => return kids(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "dotted_identifier" => return self.dotted(node),
            "function_call" | "juxt_function_call" => return self.call(node),
            "index" => {
                let parts = kids(node);
                let base = parts.first().map(|b| self.expr(*b)).unwrap_or(self.plain(node));
                Index(Box::new(base), parts.iter().skip(1).map(|k| self.expr(*k)).collect())
            }
            "unary_op" => {
                let operand = kids(node).into_iter().next();
                return match (has_word(node, "new"), operand) {
                    (true, Some(o)) => self.made(o),
                    (false, Some(o)) => self.expr(o),
                    (_, None) => self.plain(node),
                };
            }
            "increment_op" => return kids(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "binary_op" => return self.binary(node),
            "ternary_op" => {
                let field = |name| node.child_by_field_name(name).map(|n| self.expr(n)).unwrap_or(self.plain(node));
                Choice { yes: Box::new(field("then")), test: Box::new(field("condition")), no: Box::new(field("else")) }
            }
            "access_op" => return self.access(node, None),
            "closure" => Func(Box::new(self.closure(node))),
            "assignment" => {
                let mut out = Vec::new();
                self.assignment(node, &mut out);
                let mut parts = Vec::new();
                for s in out {
                    match s {
                        Stmt::Assign { targets, value, .. } => {
                            parts.extend(targets);
                            parts.extend(value);
                        }
                        Stmt::Change(a, b) => parts.extend([a, b]),
                        _ => {}
                    }
                }
                Other(parts)
            }
            "builtintype" | "array_type" | "type_with_generics" => return self.hint(node),
            "pipeline" => Other(kids(node).into_iter().map(|e| self.expr(e)).collect()),
            // What the grammar could not read: only what is whole in it
            "ERROR" => Other(kids(node).into_iter().filter(|k| !matches!(k.kind(), "identifier" | "ERROR")).map(|e| self.expr(e)).collect()),
            _ => Other(kids(node).into_iter().map(|e| self.expr(e)).collect()),
        };
        Expr { line, kind }
    }

    /// `a.b.c`: names, or values with names after them
    fn dotted(&self, node: Node) -> Expr {
        let parts: Vec<Node> = kids(node).into_iter().filter(|k| k.kind() != "ERROR").collect();
        let Some((first, rest)) = parts.split_first() else { return self.plain(node) };
        let base = self.expr(*first);
        rest.iter().fold(base, |base, part| self.member(base, *part))
    }

    /// `base.part`, where the part is a name, a quoted name, or a value in parentheses
    fn member(&self, base: Expr, part: Node) -> Expr {
        let line = self.line(part);
        match part.kind() {
            "identifier" | "quoted_identifier" => Expr { line, kind: ExprKind::Attr(Box::new(base), self.name_of(part)) },
            _ => Expr { line, kind: ExprKind::Other(vec![base, self.expr(part)]) },
        }
    }

    /// `f(x)`, `a.b(x)`, `f x`, `this(x)` and `super(x)` in a constructor
    fn call(&self, node: Node) -> Expr {
        let line = self.line(node);
        let Some(f) = node.child_by_field_name("function") else {
            let args = node.child_by_field_name("args").map(|a| self.args(a)).unwrap_or_default();
            return Expr { line, kind: ExprKind::Other(args.into_iter().map(|a| a.value).collect()) };
        };
        let at = self.line(f);
        let callee = match (f.kind(), self.text(f).as_str()) {
            ("this", _) => Expr { line: at, kind: ExprKind::Attr(Box::new(name_expr("this", at)), "constructor".into()) },
            ("identifier", "super") => {
                let parent = Expr { line: at, kind: ExprKind::Call(Box::new(name_expr("super", at)), Vec::new()) };
                Expr { line: at, kind: ExprKind::Attr(Box::new(parent), "constructor".into()) }
            }
            _ => self.expr(f),
        };
        self.called(node, callee)
    }

    /// The call of `callee` with the arguments of `node`. As a statement, the grammar reads
    /// `f(x) ?: y` as `f((x) ?: y)`: the call takes what is in the parentheses, and the operator
    /// takes what the call gives back.
    fn called(&self, node: Node, callee: Expr) -> Expr {
        let at = callee.line;
        let list = node.child_by_field_name("args");
        if node.kind() == "juxt_function_call"
            && let Some(list) = list
            && let [only] = &kids(list)[..]
            && let Some(e) = self.regroup(*only, &|args| Expr { line: at, kind: ExprKind::Call(Box::new(callee.clone()), args) })
        {
            return e;
        }
        let args = list.map(|a| self.args(a)).unwrap_or_default();
        Expr { line: at, kind: ExprKind::Call(Box::new(callee), named_first(args, at)) }
    }

    /// `x`, its leftmost part in parentheses read as the arguments of `call`. None when that part
    /// is in no parentheses.
    fn regroup(&self, x: Node, call: &dyn Fn(Vec<Arg>) -> Expr) -> Option<Expr> {
        let line = self.line(x);
        if x.kind() == "parenthesized_expression" {
            return Some(call(self.args(x)));
        }
        let parts = kids(x);
        let first = *parts.first()?;
        let kind = match x.kind() {
            "binary_op" => return Some(self.binary_with(x, self.regroup(first, call)?)),
            "ternary_op" => {
                let test = self.regroup(x.child_by_field_name("condition")?, call)?;
                let field = |name| x.child_by_field_name(name).map(|n| self.expr(n)).unwrap_or(self.plain(x));
                ExprKind::Choice { yes: Box::new(field("then")), test: Box::new(test), no: Box::new(field("else")) }
            }
            "index" => ExprKind::Index(Box::new(self.regroup(first, call)?), parts.iter().skip(1).map(|k| self.expr(*k)).collect()),
            _ => return None,
        };
        Some(Expr { line, kind })
    }

    /// `left op right`
    fn binary(&self, node: Node) -> Expr {
        let left = kids(node).first().map(|l| self.expr(*l)).unwrap_or(self.plain(node));
        self.binary_with(node, left)
    }

    /// `left op right`, the left side read already
    fn binary_with(&self, node: Node, left: Expr) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let parts = kids(node);
        let Some(r) = parts.last() else { return left };
        let mut cursor = node.walk();
        let op = node.children(&mut cursor).find(|c| !c.is_named() && c.kind() != "this").map(|c| c.kind().to_string()).unwrap_or_default();
        let kind = match op.as_str() {
            "instanceof" => {
                let hint = self.hint(*r);
                let mut out = vec![left.clone()];
                // `x instanceof Crate`: from here `x` is a crate.
                if let Name(name) = &left.kind {
                    let cast = Expr { line, kind: Cast(Box::new(left.clone()), Box::new(hint.clone())) };
                    out.push(Expr { line, kind: Named(name.clone(), Box::new(cast)) });
                }
                out.push(Expr { line, kind: Other(vec![hint]) });
                Other(out)
            }
            "!instanceof" => Other(vec![left, Expr { line, kind: Other(vec![self.hint(*r)]) }]),
            "as" => Cast(Box::new(left), Box::new(self.hint(*r))),
            "?:" => Choice { yes: Box::new(left), test: Box::new(Expr { line, kind: Plain }), no: Box::new(self.expr(*r)) },
            "&&" => Binary("and".into(), Box::new(left), Box::new(self.expr(*r))),
            "||" => Binary("or".into(), Box::new(left), Box::new(self.expr(*r))),
            _ => Binary(op, Box::new(left), Box::new(self.expr(*r))),
        };
        Expr { line, kind }
    }

    /// `a?.b`, `a*.b`, `a.&b`, `a.@b`, and `*a` in a list of arguments. With `base`, the left side
    /// is read on top of it.
    fn access(&self, node: Node, base: Option<Expr>) -> Expr {
        let line = self.line(node);
        let parts = kids(node);
        let mut cursor = node.walk();
        let op = node.children(&mut cursor).find(|c| !c.is_named() && c.kind() != "this").map(|c| c.kind().to_string()).unwrap_or_default();
        let [left, right] = &parts[..] else {
            return parts.first().map(|p| self.on(base, *p)).unwrap_or(self.plain(node));
        };
        let left = self.on(base, *left);
        let left = match op.as_str() {
            // `crates*.lash()` calls `lash` on each crate: on a thing of the list.
            "*." => Expr { line, kind: ExprKind::Index(Box::new(left), vec![Expr { line, kind: ExprKind::Int(0) }]) },
            _ => left,
        };
        self.on(Some(left), *right)
    }

    /// The node read on top of `base`: `base.name`, `base.name(x)`, `base.a.b`
    fn on(&self, base: Option<Expr>, node: Node) -> Expr {
        let Some(base) = base else { return self.expr(node) };
        let line = self.line(node);
        match node.kind() {
            "identifier" | "quoted_identifier" => self.member(base, node),
            "function_call" | "juxt_function_call" => {
                let callee = match node.child_by_field_name("function") {
                    Some(f) => self.on(Some(base), f),
                    None => base,
                };
                self.called(node, callee)
            }
            "dotted_identifier" => {
                let parts: Vec<Node> = kids(node).into_iter().filter(|k| k.kind() != "ERROR").collect();
                let Some((first, rest)) = parts.split_first() else { return base };
                let start = self.on(Some(base), *first);
                rest.iter().fold(start, |b, part| self.member(b, *part))
            }
            "index" => {
                let parts = kids(node);
                let start = parts.first().map(|p| self.on(Some(base.clone()), *p)).unwrap_or(base);
                Expr { line, kind: ExprKind::Index(Box::new(start), parts.iter().skip(1).map(|k| self.expr(*k)).collect()) }
            }
            "access_op" => self.access(node, Some(base)),
            _ => Expr { line, kind: ExprKind::Other(vec![base, self.expr(node)]) },
        }
    }

    /// What `new` makes. The grammar reads `new Crate(x).lash()` as `new (Crate(x).lash())`: the
    /// object is the one of the first call.
    fn made(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "function_call" | "juxt_function_call" => {
                let Some(f) = node.child_by_field_name("function") else { return self.expr(node) };
                let args = node.child_by_field_name("args");
                match is_type_name(f) {
                    true => self.make(f, args, node),
                    false => {
                        let callee = self.made(f);
                        let args = args.map(|a| self.args(a)).unwrap_or_default();
                        Expr { line: callee.line, kind: ExprKind::Call(Box::new(callee), args) }
                    }
                }
            }
            "dotted_identifier" => {
                let parts: Vec<Node> = kids(node).into_iter().filter(|k| k.kind() != "ERROR").collect();
                match parts.split_first() {
                    Some((first, rest)) if !is_type_name(node) => {
                        let start = self.made(*first);
                        rest.iter().fold(start, |b, part| self.member(b, *part))
                    }
                    _ => self.hint(node),
                }
            }
            // `new int[3]` and `new Crate[n]`: an array
            "index" => {
                let parts = kids(node);
                let ty = parts.first().map(|t| self.hint(*t)).unwrap_or(self.plain(node));
                let sizes = parts.iter().skip(1).map(|k| self.expr(*k)).collect();
                let array = Expr { line, kind: ExprKind::Index(Box::new(name_expr("Array", line)), vec![ty]) };
                Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(sizes) }), Box::new(array)) }
            }
            _ => self.expr(node),
        }
    }

    /// `new Crate(x)` calls the class. `new Manifest(port: 'north')` makes the object and sets its
    /// fields, and `new Runnable() { void run() { } }` makes an object of a class of its own.
    fn make(&self, ty_node: Node, args_node: Option<Node>, node: Node) -> Expr {
        let line = self.line(ty_node);
        let mut ty = self.hint(ty_node);
        let last = self.text(ty_node).rsplit('.').next().unwrap_or_default().to_string();
        if let Some((_, _, types)) = self.aside.news.iter().find(|(l, name, _)| *l == line && *name == last) {
            let keys: Vec<Expr> = split_top(types, ',').into_iter().filter(|t| !t.trim().is_empty()).map(|t| self.type_text(t, line)).collect();
            if !keys.is_empty() {
                ty = Expr { line, kind: ExprKind::Index(Box::new(ty), keys) };
            }
        }
        // The body of an anonymous class, which the grammar reads as a closure given to the call
        let body = args_node.and_then(|a| kid(a, "closure")).filter(|c| {
            kids(*c).iter().any(|m| matches!(m.kind(), "function_definition" | "function_declaration" | "declaration"))
        });
        let args = args_node
            .map(|a| kids(a).into_iter().filter(|k| Some(k.id()) != body.map(|b| b.id())).collect::<Vec<Node>>())
            .unwrap_or_default();
        let args: Vec<Arg> = match args_node {
            Some(list) => self.args(list).into_iter().take(args.len()).collect(),
            None => Vec::new(),
        };
        if let Some(body) = body {
            let name = format!("{last}${line}");
            let mut members = Vec::new();
            self.members(body, &name, false, &mut members);
            let class = Class {
                name: name.clone(),
                line,
                end: self.end(node),
                bases: vec![Arg { name: None, spread: false, value: ty }],
                decorators: Vec::new(),
                body: members,
                doc: None,
            };
            self.anonymous.borrow_mut().push(Stmt::Class(class));
            let parts = args.into_iter().map(|a| a.value).chain([name_expr(&name, line)]).collect();
            return Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(parts) }), Box::new(name_expr(&name, line))) };
        }
        let (named, given): (Vec<Arg>, Vec<Arg>) = args.into_iter().partition(|a| a.name.is_some());
        if !named.is_empty() && given.is_empty() {
            let made = Expr { line, kind: ExprKind::Call(Box::new(ty), Vec::new()) };
            return Expr { line, kind: ExprKind::Init(Box::new(made), named) };
        }
        let all = given.into_iter().chain(named).collect();
        Expr { line, kind: ExprKind::Call(Box::new(ty), all) }
    }

    /// `"text"`, or `"${crate.name} at $port"` with values put in
    fn string(&self, node: Node) -> ExprKind {
        let mut parts = Vec::new();
        let mut any = false;
        for c in kids(node) {
            match c.kind() {
                "string_content" => parts.push(Part::Text(self.text(c))),
                "escape_sequence" => parts.push(Part::Text(unescape(&self.text(c)))),
                "interpolation" => {
                    any = true;
                    let Some(inner) = kids(c).into_iter().next() else { continue };
                    let value = match inner.kind() {
                        // `$crate.name` is one word of the grammar.
                        "identifier" => {
                            let line = self.line(inner);
                            let text = self.text(inner);
                            let mut names = text.split('.');
                            let first = name_expr(names.next().unwrap_or_default(), line);
                            names.fold(first, |base, n| Expr { line, kind: ExprKind::Attr(Box::new(base), n.to_string()) })
                        }
                        _ => self.expr(inner),
                    };
                    parts.push(Part::Value(value));
                }
                _ => {}
            }
        }
        match any {
            true => ExprKind::Format(parts),
            false => ExprKind::Text(parts.into_iter().map(|p| if let Part::Text(t) = p { t } else { String::new() }).collect()),
        }
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" if let Some(written) = self.aside.types.get(&(line, self.text(node))) => return self.type_text(written, line),
            "identifier" if self.generics.borrow().contains(&self.text(node)) => Plain,
            "identifier" => Name(self.text(node)),
            "dotted_identifier" => {
                let parts = kids(node);
                let Some((first, rest)) = parts.split_first() else { return self.plain(node) };
                let base = self.hint(*first);
                return rest.iter().fold(base, |b, p| Expr { line: self.line(*p), kind: Attr(Box::new(b), self.text(*p)) });
            }
            "type_with_generics" => {
                let parts = kids(node);
                let base = parts.first().map(|b| self.hint(*b)).unwrap_or(self.plain(node));
                let keys: Vec<Expr> = parts.iter().filter(|n| n.kind() == "generics").flat_map(|g| kids(*g)).map(|k| self.hint(k)).collect();
                if keys.is_empty() || matches!(base.kind, Plain) {
                    return base;
                }
                Index(Box::new(base), keys)
            }
            "array_type" => {
                let inner = kids(node).first().map(|t| self.hint(*t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("Array", line)), vec![inner])
            }
            _ => Plain,
        };
        Expr { line, kind }
    }

    /// A type that the rewriting kept aside as text, as `Comparable<Crate>`
    fn type_text(&self, text: &str, line: Line) -> Expr {
        use ExprKind::*;
        let text = text.trim();
        // The types of `catch (IOException | CrateException e)`
        let types = split_top(text, '|');
        if types.len() > 1 {
            return Expr { line, kind: Other(types.into_iter().map(|t| self.type_text(t, line)).collect()) };
        }
        let text = text.strip_prefix("? extends ").or_else(|| text.strip_prefix("? super ")).unwrap_or(text).trim();
        if let Some(inner) = text.strip_suffix("[]") {
            return Expr { line, kind: Index(Box::new(name_expr("Array", line)), vec![self.type_text(inner, line)]) };
        }
        if let Some(open) = text.find('<') {
            let base = self.type_text(&text[..open], line);
            let inner = text[open + 1..].trim_end().strip_suffix('>').unwrap_or(&text[open + 1..]);
            let keys: Vec<Expr> = split_top(inner, ',').into_iter().filter(|t| !t.trim().is_empty() && t.trim() != "?").map(|t| self.type_text(t, line)).collect();
            if keys.is_empty() || matches!(base.kind, Plain) {
                return base;
            }
            return Expr { line, kind: Index(Box::new(base), keys) };
        }
        let mut names = text.split('.').map(str::trim).filter(|n| !n.is_empty());
        let Some(first) = names.next() else { return Expr { line, kind: Plain } };
        if is_plain_type(first) || self.generics.borrow().iter().any(|g| g == first) || !first.chars().all(|c| is_word(c as u8)) {
            return Expr { line, kind: Plain };
        }
        names.fold(name_expr(first, line), |base, n| Expr { line, kind: Attr(Box::new(base), n.to_string()) })
    }
}

/// `load(name: 'tea', kilos: 3)` gives the method one map, first: `load([name: 'tea', kilos: 3])`.
fn named_first(args: Vec<Arg>, line: Line) -> Vec<Arg> {
    if args.iter().all(|a| a.name.is_none()) {
        return args;
    }
    let (named, mut rest): (Vec<Arg>, Vec<Arg>) = args.into_iter().partition(|a| a.name.is_some());
    let pairs = named.into_iter().map(|a| (Some(Expr { line: a.value.line, kind: ExprKind::Text(a.name.unwrap_or_default()) }), a.value)).collect();
    rest.insert(0, Arg { name: None, spread: false, value: Expr { line, kind: ExprKind::Dict(pairs) } });
    rest
}

/// Whether a node names a type, as `Crate` or `harbor.wharf.Crate`, and is no value
fn is_type_name(node: Node) -> bool {
    match node.kind() {
        "identifier" | "type_with_generics" => true,
        "dotted_identifier" => kids(node).iter().all(|k| k.kind() == "identifier"),
        _ => false,
    }
}

/// Whether a closure uses `it`, not counting the closures inside it that have their own
fn uses_it(node: Node, source: &str) -> bool {
    let mut todo: Vec<Node> = kids(node);
    while let Some(n) = todo.pop() {
        match n.kind() {
            "identifier" => {
                let text = &source[n.byte_range()];
                if text == "it" || text.starts_with("it.") {
                    return true;
                }
            }
            "closure" if kid(n, "parameter_list").is_none() && !has_word(n, "->") => {}
            _ => todo.extend(kids(n)),
        }
    }
    false
}

/// The text that an escape of a string stands for
fn unescape(text: &str) -> String {
    match text {
        "\\n" => "\n".into(),
        "\\t" => "\t".into(),
        "\\r" => "\r".into(),
        _ => text.strip_prefix('\\').unwrap_or(text).to_string(),
    }
}

/// Functions and classes of Groovy and of Java that any file sees without an import
pub const BUILTINS: &[&str] = &[
    "println", "print", "printf", "sprintf", "sleep", "use", "with", "tap", "identity", "evaluate", "getClass", "toString",
    "hashCode", "equals", "getProperty", "setProperty", "invokeMethod", "getMetaClass", "Closure", "GString", "Script",
    "Binding", "Range", "IntRange", "Tuple", "Tuple2", "Object", "String", "Integer", "Long", "Short", "Byte", "Double",
    "Float", "Boolean", "Character", "Number", "BigDecimal", "BigInteger", "Math", "System", "Thread", "Runnable",
    "Exception", "RuntimeException", "IllegalArgumentException", "IllegalStateException", "UnsupportedOperationException",
    "NullPointerException", "IndexOutOfBoundsException", "Throwable", "Error", "StringBuilder", "Class", "Iterable",
    "Comparable", "Override", "Deprecated", "List", "Map", "Set", "Collection", "ArrayList", "LinkedList", "HashMap",
    "LinkedHashMap", "TreeMap", "HashSet", "LinkedHashSet", "TreeSet", "Collections", "Arrays", "Date", "Optional",
    "File", "URL", "URI", "IOException",
];

/// What a method of a Groovy list or map gives back, when it is the list or one of its things
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, each, one};
    Some(match (container, name) {
        (_, "tap") => one(container.clone()),
        (
            Ty::Each(_),
            "findAll" | "grep" | "sort" | "toSorted" | "unique" | "toUnique" | "reverse" | "take" | "drop" | "takeWhile"
            | "dropWhile" | "takeRight" | "dropRight" | "plus" | "minus" | "toList" | "asList" | "toSet" | "asImmutable"
            | "asUnmodifiable" | "tail" | "init" | "each" | "eachWithIndex" | "reverseEach" | "intersect" | "leftShift"
            | "findResults" | "shuffled" | "asSynchronized",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "find" | "first" | "last" | "head" | "getAt" | "max" | "min" | "pop" | "removeAt" | "removeLast" | "get"
            | "getOrDefault" | "random",
        ) => v.clone(),
        (Ty::Each(_), "collate" | "split" | "subsequences" | "permutations") => each(one(container.clone())),
        (Ty::Dict(_, v), "get" | "getAt" | "remove" | "put" | "getOrDefault" | "withDefault") => v.clone(),
        (Ty::Dict(_, v), "values") => each(v.clone()),
        (Ty::Dict(k, _), "keySet") => each(k.clone()),
        (Ty::Dict(..), "findAll" | "sort" | "plus" | "minus" | "subMap" | "each" | "eachWithIndex" | "asImmutable") => one(container.clone()),
        _ => return None,
    })
}

/// The methods of a Groovy list or map whose closure gets its things: each value the closure takes
pub fn passes_items(container: &crate::types::Ty, name: &str) -> Option<Vec<crate::types::Val>> {
    use crate::types::{Ty, one};
    match (container, name) {
        // `crate.with { it.lash() }` and `crate.tap { ... }` give the closure the object.
        (_, "with" | "tap") => Some(vec![one(container.clone())]),
        (
            Ty::Each(v),
            "each" | "collect" | "find" | "findAll" | "any" | "every" | "count" | "sum" | "max" | "min" | "sort" | "toSorted"
            | "unique" | "toUnique" | "groupBy" | "countBy" | "collectEntries" | "collectMany" | "findResult" | "findResults"
            | "findIndexOf" | "findLastIndexOf" | "findIndexValues" | "split" | "takeWhile" | "dropWhile" | "reverseEach"
            | "removeAll" | "retainAll" | "removeIf" | "forEach" | "grep" | "flatten" | "indexed" | "toSet" | "sortBy",
        ) => Some(vec![v.clone()]),
        (Ty::Each(v), "eachWithIndex" | "collectWithIndex" | "findAllWithIndex") => Some(vec![v.clone(), Vec::new()]),
        (Ty::Each(v), "inject") => Some(vec![Vec::new(), v.clone()]),
        (
            Ty::Dict(k, v),
            "each" | "collect" | "find" | "findAll" | "any" | "every" | "collectEntries" | "groupBy" | "count" | "sum"
            | "collectMany" | "findResult" | "forEach" | "removeAll" | "retainAll",
        ) => Some(vec![k.clone(), v.clone()]),
        _ => None,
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
    fn the_rewriting_keeps_every_line() {
        let code = "abstract class Hold<T> extends Store<T>\n        implements Weighed, Comparable<Hold> {\n    public Hold(String n, Crate... more) throws IOException,\n            CrateException {\n        crates\n            .findAll { it.heavy() }\n            .each { c -> c.lash() }\n        for (Map.Entry<String, Crate> e : byName) { }\n        def list = new ArrayList<Crate>()\n        println 'class X implements Y {'\n    }\n}\n";
        let (plain, aside) = rewrite(code);
        assert_eq!(plain.lines().count(), code.lines().count());
        assert!(plain.starts_with("         class Hold<T>"), "{plain}");
        assert!(plain.contains("public def hold(String n, Crate[]  more)"), "{plain}");
        assert!(plain.contains(".findAll ({ it.heavy() })") && plain.contains(".each ({ c -> c.lash() })"), "{plain}");
        assert!(plain.contains("CrateException {") || plain.contains("               {"), "{plain}");
        assert!(plain.contains("for (") && plain.contains(" e  in  byName)") && !plain.contains("Map.Entry"), "{plain}");
        assert!(plain.contains("new ArrayList()") && plain.contains("'class X implements Y {'"), "{plain}");
        let parents: Vec<&str> = aside.parents[&1].iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(parents, ["Store<T>", "Weighed", "Comparable<Hold>"]);
        assert!(aside.parents[&1][0].1 && !aside.parents[&1][1].1);
        assert_eq!(aside.throws, [(3, "IOException".to_string()), (3, "CrateException".to_string())]);
        assert_eq!(aside.loops[&8], "Map.Entry<String, Crate>");
        assert_eq!(aside.news, [(9, "ArrayList".to_string(), "Crate".to_string())]);
    }

    #[test]
    fn a_doc_comment_on_one_line_keeps_its_class() {
        let m = read("class Hold {\n    /** The crates, or {@code null} */\n    List<Crate> crates\n    /**/\n    int room() { 1 }\n}\n").unwrap();
        assert!(!m.has_errors);
        function(&class(&m.body, "Hold").body, "room");
    }

    #[test]
    fn reads_the_shapes_the_grammar_lacks() {
        let shapes = [
            "@ToString(includeNames = true, excludes = 'crates')\nclass Hold { }\n",
            "class Hold {\n    private full = false\n    protected owner\n}\n",
            "def f(final String name) { 1 }\n",
            "def f() {\n    assert crates, 'no crates'\n    assert full: \"full $name\"\n}\n",
            "def f(Hold copy) { copy.@crates = [] }\n",
            "def f(List<Crate> crates) {\n    crates.removeIf((Crate c) -> c.heavy())\n    crates.forEach(c -> c.lash())\n    crates.each((c) -> {\n        c.lash()\n    })\n}\n",
            "def f(File dir) { new File(dir, 'hold.txt').text = 'full' }\n",
            "def f() {\n    return \\\n        1\n}\n",
            "def f(Object x) { g((List) x) }\n",
            "def f(Object x) {\n    def n = (Crate)x.first()\n    def m = (Map<String, ?>) x\n    def all = x as List<Crate>\n    def raw = x as byte[]\n}\n",
            "def f() {\n    try { load() }\n    catch (CrateException e) { 1 }\n    catch (Exception e) { 2 }\n    finally { 3 }\n}\n",
            "def 'loads a crate'() {\n    setup:\n\n    when:\n    def x = 1\n    then:\n    x == 1\n}\n",
            "def f() { println \"\\033[0;31mred\" }\n",
            "class Hold {\n    @harbor.kit.Lashed\n    byte[] bytes(Class<?> type, List<? extends Crate> crates) { null }\n    private weigh(Crate c) { 1 }\n    static count() { 0 }\n}\n",
            "def f() { Collections.<String, Crate>emptyMap() }\n",
            "def f(File dir) {\n    def x = dir\n    new File(dir, 'hold.txt').text = 'full'\n}\n",
            "def f(Hold hold) { hold.load(new Loader<Crate>   () { void run() { 1 } }) }\n",
            "def f(Hold hold) {\n    if (!hold)\n        return\n    hold.lash()\n}\n",
            "def f(Hold hold) {\n    hold.run(() ->\n        hold.crates.findAll { it.heavy() }\n    )\n}\n",
            "Crate lash(String name, @DelegatesTo(Crate) Closure closure) { null }\n",
            "def f(Hold hold) {\n    synchronized (hold) {\n        hold.lash()\n    }\n}\n",
            "def f(Crate.Kind first, Crate.Kind... more) { 1 }\n",
            "def f() {\n    def List<Crate> crates = []\n    def (name, weight) = ['tea', 4]\n}\n",
            "def f(Reader r) {\n    String line\n    while ((line = r.readLine()) != null) { println line }\n}\n",
            "def f() { new String[] { 'tea', 'salt' } }\n",
            "def f() {\n    try { load() }\n    catch (IOException | CrateException e) { e.printStackTrace() }\n}\n",
            "class Hold {\n    static Pattern PORT = ~/^([a-z]*):\\\\/\\\\/.+/\n    def f() { ~/\\d+\\.tea/ }\n}\n",
            "def f(List<Crate> crates) { println \"names=${crates.collect { it.name }} heavy=${crates.findAll { c -> c.heavy() }.size()}\" }\n",
            "def f(Hold hold) { println \"hold ${hold.name ? \" (${hold.name})\" : ''} ${-> hold.crates}\" }\n",
            "class Hold {\n    static final Pattern NAME = ~/^[a-z0-9]{1,8}$/\n    static final Pattern KEY = ~/\\$\\{([a-z]+)\\}/\n    def f() { 1 }\n}\n",
            "def 'reads the manifest'() {\n    def m = manifest()\n    expect:\n    [port: 'north'].port == m.port\n}\n",
            "def f(String name) {\n    try (final hold = new Hold(name)) {\n        hold.lash()\n    }\n}\n",
            "def f(Reader r) {\n    String line\n    while( line = r.readLine() ) { println line }\n    while( r.ready() && (line = r.readLine()) != null ) { println line }\n}\n",
            "class Hold {\n    def void wait(long millis = 0) { }\n    def <T> T lock(Closure<T> closure) { closure() }\n}\n",
            "def f(List<Crate> crates) { crates.stream().map(Crate::weight).map(String::valueOf) }\n",
            "def f(Object x) {\n    if (x instanceof List<Crate>) { 1 }\n    if (x in List<Crate>) { 2 }\n}\n",
            "class Hold {\n    static Hold of(Object ... crates) { null }\n    static final Map<String, Class<? extends Crate>> KINDS = [:]\n    def f() { crates.each { URL url -> 1 }; crates.sort { Map.Entry<String, Integer> e -> e.value } }\n}\n",
            "def f(Hold hold) {\n    def c = hold.crates[0] = new Crate()\n    hold.name = hold.port = 'north'\n    hold.put('tea', c = new Crate(), d = [], e = [])\n    def n = hold.full ? hold.name = 'x' : 'y'\n    return hold.last = c\n}\n",
            "def f(int kilos = 2, String name = 'tea') {\n    for (int i = 0; i < kilos; i++) { load(i) }\n    Map<String, ?> m = [:]\n}\n",
            "abstract class Hold {\n    abstract load( String name );\n    abstract protected lash( Rope rope )\n    static @PackageScope String tag(name) { 1 }\n    @PackageScope port\n}\n",
            "def f(Object x) {\n    if( x )\n        ((Map) x).clear()\n    else if( x instanceof List )\n        ((List) x).clear()\n}\n",
            "class Hold {\n    @Lazy\n    private List<Crate> all = { load() }()\n    static final Hold EMPTY = { new Hold() } ()\n    def f() {\n        expect:\n        hold.lash(name)\n        where:\n        _ | name\n        _ | 'tea'\n    }\n}\n",
            "def f(List<Crate> crates) {\n    assert crates.any { it.heavy() },\n        'no heavy crate'\n}\n",
            "def f(Map<String, Map<String, Crate>> all, Hold h) {\n    all.computeIfAbsent(h.name, k -> new LinkedHashMap<String,Crate>()).put(h.name, null)\n}\n",
            "def f(List<Crate> crates) { println \"names: ${crates.collect(c -> c.name).join(', ')} and ${crates.findAll( c -> c.heavy() ).size()}\" }\n",
            "def f(Hold hold) {\n    hold.crate?.name = 'tea'\n    hold?.crate.name = 'salt'\n    def n = hold?.crate?.name\n}\n",
            "def f(Object x) {\n    if (x instanceof Crate c)\n        c.lash()\n    if (x instanceof List<Crate> all && all) { 1 }\n}\n",
            "def f(Object x) {\n    switch (x) {\n        case Crate.Kind -> load(x)\n        case 'a', 'b' -> { lash(x) }\n        default -> null\n    }\n}\n",
            "def f(Object x) {\n    def kind = switch (x) {\n        case Crate -> 'crate'\n        case List.class -> x.collect { it -> it.name }\n        default -> 'none'\n    }\n    return switch (x) { case Hold -> 1; default -> 2 }\n}\n",
            "def f(Object x) {\n    def h = (Hold)(Object)x.first()\n    def m = (Map) [name: 'tea']\n    def r = (Runnable)new Hold() {\n        void run() { 1 }\n    }\n}\n",
            "def f(Project project) {\n    project.plugins.apply harbor.kit.RopePlugin\n    project.plugins.apply KnotPlugin\n\n    project.plugins.apply BendPlugin\n}\n",
            "def f(int kilos) {\n    println kilos/2\n    crates.each { log.info it.kilos/2; lashed++ }\n    crates.findAll { it.name =~ ~/te.*/ }\n}\n",
        ];
        for code in shapes {
            let m = read(code).unwrap();
            assert!(!m.has_errors, "{code}{}", rewrite(code).0);
        }
    }

    #[test]
    fn a_class_keeps_its_members() {
        let code = "class Hold {\n    static final public String PORT = 'north'\n    def f(List<String> names) { names.findIndexOf(n->n!='/') }\n    def g() { 1 }\n}\n";
        let m = read(code).unwrap();
        assert!(!m.has_errors, "{}", rewrite(code).0);
        let hold = class(&m.body, "Hold");
        function(&hold.body, "g");
        let names: Vec<String> = hold.body.iter().filter_map(|s| match s {
            Stmt::Assign { targets, .. } => Some(format!("{:?}", targets[0].kind)),
            _ => None,
        }).collect();
        assert_eq!(names, ["Name(\"PORT\")"]);
    }

    #[test]
    fn types_the_grammar_lacks_keep_their_names() {
        let code = "class Hold {\n    Map.Entry<String, Crate> first(URL url, harbor.kit.Rope rope) { null }\n    List<Map.Entry<String, Crate>> all() { [] }\n}\n";
        let m = read(code).unwrap();
        assert!(!m.has_errors, "{}", rewrite(code).0);
        let hold = class(&m.body, "Hold");
        let first = function(&hold.body, "first");
        let text = format!("{:?} {:?}", first.returns, first.params);
        assert!(text.contains("Attr(Expr { line: 2, kind: Name(\"Map\") }, \"Entry\")"), "{text}");
        assert!(text.contains("Name(\"URL\")") && !text.contains('$'), "{text}");
        assert!(text.contains("Attr(Expr { line: 2, kind: Attr(Expr { line: 2, kind: Name(\"harbor\") }, \"kit\") }, \"Rope\")"), "{text}");
        let all = format!("{:?}", function(&hold.body, "all").returns);
        assert!(all.contains("\"Entry\"") && !all.contains('$'), "{all}");
    }

    #[test]
    fn enums_and_traits_are_classes() {
        let code = "enum Tide implements Weighed {\n    HIGH, LOW(2),\n    SLACK { int weight() { 0 } }\n\n    Tide(int w = 1) { }\n    int weight() { 1 }\n}\ntrait Lashing { void lash() { } }\n";
        let m = read(code).unwrap();
        let tide = class(&m.body, "Tide");
        assert_eq!(tide.bases.len(), 1);
        let cases: Vec<&str> = tide
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Assign { targets, .. } => match &targets[0].kind {
                    ExprKind::Name(n) => Some(n.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(cases, ["HIGH", "LOW", "SLACK"]);
        class(&tide.body, "Tide$SLACK");
        assert_eq!(function(&tide.body, "constructor").params.len(), 2);
        function(&class(&m.body, "Lashing").body, "lash");
    }

    #[test]
    fn reads_packages_classes_and_constructors() {
        let code = "package harbor.wharf\n\nimport harbor.kit.Rope as Line\nimport static harbor.kit.Tally.count\nimport harbor.kit.*\n\nclass Crate extends Box implements Weighed {\n    static final int LIMIT = 4\n    String name\n    Crate(String name) { this.name = name }\n    static Crate of(String n) { new Crate(n) }\n    def \"weighs a crate\"() { expect: true }\n}\ndef helper() { 1 }\n";
        let m = read(code).unwrap();
        assert_eq!(m.spaces, [("Crate".to_string(), "harbor.wharf".to_string(), 0)]);
        assert!(m.body.iter().any(|s| matches!(s, Stmt::From { dotted, names, .. } if dotted == "harbor.kit\u{0}Tally" && names[0].name == "count")));
        assert!(m.body.iter().any(|s| matches!(s, Stmt::From { names, .. } if names.first().is_some_and(|i| i.known_as == "Line"))));
        let crate_class = class(&m.body, "Crate");
        assert_eq!(crate_class.bases.len(), 2);
        let made = function(&crate_class.body, "constructor");
        assert_eq!(made.params.len(), 2);
        // The parent's constructor runs first.
        assert!(calls_constructor(&made.body[0]));
        let of = function(&crate_class.body, "of");
        assert!(of.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "classmethod")));
        assert!(matches!(of.body.last(), Some(Stmt::Return(Some(_), _))));
        function(&crate_class.body, "weighs a crate");
        // A script's method is the file's own.
        function(&m.body, "helper");
        assert!(m.exports.as_ref().is_some_and(|e| !e.contains("helper")));
    }

    #[test]
    fn closures_get_it_only_when_they_use_it() {
        let m = read("def f(List<Crate> xs) {\n    xs.each { it.lash() }\n    xs.collect { c -> c.name }\n    xs.with { lash() }\n}\n").unwrap();
        let f = function(&m.body, "f");
        let closures: Vec<&Function> = f
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. }) | Stmt::Return(Some(Expr { kind: ExprKind::Call(_, args), .. }), _) => {
                    args.last().and_then(|a| match &a.value.kind {
                        ExprKind::Func(f) => Some(&**f),
                        _ => None,
                    })
                }
                _ => None,
            })
            .collect();
        assert_eq!(closures.len(), 3);
        assert_eq!(closures[0].params[0].name, "it");
        assert_eq!(closures[1].params[0].name, "c");
        assert!(closures[2].params.is_empty());
    }

    #[test]
    fn new_makes_the_object_of_the_first_call() {
        let m = read("def f() {\n    new Crate('x').lash()\n    new Manifest(port: 'north')\n    def r = new Runnable() { void run() { go() } }\n}\n").unwrap();
        let f = function(&m.body, "f");
        let text = format!("{:?}", f.body);
        assert!(text.contains("Attr(Expr { line: 2, kind: Call(Expr { line: 2, kind: Name(\"Crate\") }"), "{text}");
        assert!(text.contains("Init("), "{text}");
        class(&f.body, "Runnable$4");
    }

    /// `GROOVY_FILE=x.groovy cargo test print_tree -- --ignored --nocapture` shows the syntax tree
    /// of the file as the rewriting writes it.
    #[test]
    #[ignore]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("GROOVY_FILE").unwrap()).unwrap();
        let (source, _) = rewrite(&source);
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter::Language::new(GROOVY)).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                let field = n.field_name_for_child(i as u32);
                if c.is_named() || field.is_some() {
                    show(c, depth + 1, field, source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }

    /// `GROOVY_FILE=x.groovy cargo test print_rewrite -- --ignored --nocapture` shows the source as
    /// the rewriting writes it.
    #[test]
    #[ignore]
    fn print_rewrite() {
        let source = std::fs::read_to_string(std::env::var("GROOVY_FILE").unwrap()).unwrap();
        println!("{}", rewrite(&source).0);
    }

    /// `GROOVY_DIR=folder cargo test print_errors -- --ignored --nocapture` shows, for each Groovy file
    /// of the folder that the grammar does not read whole, the first line it cannot read.
    #[test]
    #[ignore]
    fn print_errors() {
        let mut todo = vec![std::path::PathBuf::from(std::env::var("GROOVY_DIR").unwrap())];
        let (mut files, mut bad) = (0, 0);
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter::Language::new(GROOVY)).unwrap();
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                    continue;
                }
                let Some(source) = path.extension().filter(|x| *x == "groovy").and_then(|_| std::fs::read_to_string(&path).ok()) else { continue };
                files += 1;
                let (plain, _) = rewrite(&source);
                let tree = parser.parse(&plain, None).unwrap();
                if !tree.root_node().has_error() {
                    continue;
                }
                bad += 1;
                // The first error that holds no other
                let mut node = tree.root_node();
                'down: loop {
                    let mut cursor = node.walk();
                    for child in node.children(&mut cursor) {
                        if child.has_error() || child.is_missing() {
                            node = child;
                            continue 'down;
                        }
                    }
                    break;
                }
                let row = node.start_position().row;
                println!("{}:{}: {}", path.display(), row + 1, plain.lines().nth(row).unwrap_or("").trim());
            }
        }
        println!("{bad} of {files} files have errors");
    }

    /// `GROOVY_FILE=x.groovy cargo test print_facts -- --ignored --nocapture` shows the facts.
    #[test]
    #[ignore]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("GROOVY_FILE").unwrap()).unwrap();
        println!("{:#?}", read(&source).unwrap().body);
    }
}
