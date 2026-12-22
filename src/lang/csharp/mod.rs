//! Reads C# with tree-sitter, into the same facts as Python.
//!
//! The linker knows Python, so this reader writes C# in its terms:
//! - `using A.B;` is `from A.B import *`, where `A.B` is a namespace: every type that any file
//!   declares in it. A file also sees its own namespace and the ones around it, first.
//! - a method gets `this` as its first parameter, as Python's `self`; a static method is marked
//!   `classmethod`, and a property with code `property`;
//! - an extension method keeps its first parameter as `self`, and is marked `extension`, so that
//!   `items.Where(...)` can find it;
//! - `new Ship()` is a call of the class, and its constructor is named `constructor`;
//! - `base.F()` is `super().F()`, and `x is Ship s` gives `s` the type `Ship`.
//!
//! A Razor view (`.cshtml`) or component (`.razor`) is C# inside HTML. It is read as the class that
//! the Razor compiler makes of it: `@model` gives the field `Model`, each `@inject` a field, `@code`
//! and `@functions` the members, and the code of the page is one method, `render`.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use tree_sitter::{Node, Parser};
use super::{Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "C#",
    claims: |name| ends(name, &[".cs", ".cshtml", ".razor"]),
    // What the C# compiler writes
    skip: |path, _| path.split('/').rev().skip(1).any(|d| d == "bin" || d == "obj"),
    read: |source, cx| one(if is_view(cx.path) { read_view(source, cx.path) } else { read(source) }),
    // A file's `using` directives count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    spaces_around: true,
    members_bare: true,
    partial_classes: true,
    extensions: true,
    declares: true,
    settings: &["Environment.GetEnvironmentVariable", "System.Environment.GetEnvironmentVariable"],
    setting_sections: &[
        "IConfiguration", "IConfigurationRoot", "IConfigurationSection", "IConfigurationManager", "ConfigurationManager",
        "Configuration",
    ],
    ..Spec::DEFAULT
};


pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_c_sharp::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader {
        source,
        bases: RefCell::default(),
        spaces: RefCell::default(),
        uses: RefCell::default(),
        shared: RefCell::default(),
        generics: RefCell::default(),
        components: false,
    };
    let mut types = Vec::new();
    reader.unit(root, "", &mut types);
    let spaces = reader.spaces.take();
    let mut body = Vec::new();
    // The namespaces of the file come first, the innermost first: their types hide those of a `using`.
    let mut own: Vec<(String, Line)> = Vec::new();
    for (_, space, line, _) in &spaces {
        let mut space = space.as_str();
        while !space.is_empty() {
            if !own.iter().any(|(s, _)| s == space) {
                own.push((space.to_string(), *line));
            }
            space = space.rsplit_once('.').map_or("", |(up, _)| up);
        }
    }
    own.sort_by_key(|(s, _)| std::cmp::Reverse(s.matches('.').count()));
    for (space, line) in own {
        body.push(Stmt::From { dotted: space, up: 0, names: Vec::new(), all: true, line });
    }
    body.extend(reader.uses.take());
    // A variable of top-level statements is declared once: it needs no mark.
    for stmt in &mut types {
        if let Stmt::Assign { hint: hint @ Some(_), .. } = stmt
            && matches!(hint, Some(Expr { kind: ExprKind::Name(n), .. }) if n == crate::lang::golang::DECLARES)
        {
            *hint = None;
        }
    }
    body.extend(types);
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces: spaces.into_iter().map(|(name, space, _, arity)| (name, space, arity)).collect(),
        shared: reader.shared.take(),
        package: None,
        ..Module::default()
    })
}

/// The method that the code of a Razor view or component is in
pub const VIEW_CODE: &str = "render";

/// Whether the file is a Razor view or component
pub fn is_view(path: &str) -> bool {
    path.ends_with(".cshtml") || path.ends_with(".razor")
}

pub fn read_view(source: &str, path: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_razor::LANGUAGE.into())?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    // The grammar loses a whole `@code` block after HTML it cannot read, so the blocks are read
    // apart, with the C# grammar.
    let (markup, blocks) = code_blocks(source);
    let tree = parser.parse(&markup, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let reader = Reader {
        source: &markup,
        bases: RefCell::default(),
        spaces: RefCell::default(),
        uses: RefCell::default(),
        shared: RefCell::default(),
        generics: RefCell::default(),
        components: path.ends_with(".razor"),
    };
    let file = path.rsplit('/').next().unwrap_or(path);
    let (stem, kind) = file.rsplit_once('.').unwrap_or((file, ""));
    let component = kind == "razor";
    let mut view = View::default();
    let mut code = Vec::new();
    reader.view_part(root, &mut view, &mut code);
    let mut has_errors = root.has_error();
    for text in &blocks {
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_c_sharp::LANGUAGE.into())?;
        let tree = parser.parse(text, None).context("tree-sitter gave no tree")?;
        has_errors |= tree.root_node().has_error();
        let inner = Reader {
            source: text,
            bases: RefCell::default(),
            spaces: RefCell::default(),
            uses: RefCell::default(),
            shared: RefCell::default(),
            generics: RefCell::new(reader.generics.borrow().clone()),
            components: false,
        };
        for node in children(tree.root_node()) {
            view.members.extend(inner.type_declaration(node).into_iter().flat_map(|c| c.body));
        }
    }
    let lines = source.lines().count().max(1) as Line;
    let mut body = Vec::new();
    if let Some(model) = view.model {
        body.push(Stmt::Assign { targets: vec![name_expr("Model", model.line)], hint: Some(model), value: None });
    }
    body.extend(view.fields);
    body.extend(view.members);
    body.push(Stmt::Function(Function {
        name: VIEW_CODE.into(),
        line: 1,
        end: lines,
        params: vec![this_param(1)],
        returns: None,
        decorators: Vec::new(),
        body: code,
        doc: None,
    }));
    // A component is a partial class, which a `.razor.cs` file beside it may go on.
    let name = if component { stem.to_string() } else { format!("{}_{kind}", stem.replace('.', "_")) };
    let mut decorators = view.decorators;
    if component {
        decorators.push(name_expr("partial", 1));
    }
    let class = Class { name: name.clone(), line: 1, end: lines, bases: view.bases, decorators, body, doc: None };
    let mut module_body = reader.uses.take();
    module_body.push(Stmt::Class(class));
    Ok(Module {
        doc: None,
        body: module_body,
        lines,
        has_errors,
        exports: Some([name.clone()].into()),
        spaces: vec![(name, view.space, view.arity)],
        shared: Vec::new(),
        package: None,
        ..Module::default()
    })
}

/// The `@code { }` and `@functions { }` blocks of a view, which are C#. It gives the view with
/// spaces in their place, and each block as the text of a class, on the same lines.
fn code_blocks(source: &str) -> (String, Vec<String>) {
    let bytes = source.as_bytes();
    let mut markup = bytes.to_vec();
    let mut blocks = Vec::new();
    let blank = |b: &u8| if *b == b'\n' { b'\n' } else { b' ' };
    let mut start = 0;
    while start < bytes.len() {
        let at = start + bytes[start..].iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
        let rest = &source[at..];
        let word = ["@code", "@functions"].into_iter().find(|w| rest.starts_with(w) && !rest[w.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'));
        if let Some(word) = word {
            let open = at + word.len() + rest[word.len()..].bytes().take_while(u8::is_ascii_whitespace).count();
            if bytes.get(open) == Some(&b'{')
                && let Some(close) = closing_brace(bytes, open)
            {
                let mut text = b"class V".to_vec();
                text.extend(bytes.iter().enumerate().map(|(i, b)| if (open..=close).contains(&i) { *b } else { blank(b) }));
                blocks.push(String::from_utf8(text).unwrap_or_default());
                for b in &mut markup[at..=close] {
                    *b = blank(b);
                }
            }
        }
        start += bytes[start..].iter().position(|b| *b == b'\n').map_or(bytes.len() - start, |n| n + 1);
    }
    (String::from_utf8(markup).unwrap_or_else(|_| source.to_string()), blocks)
}

/// Where the `{` at `open` is closed, past strings, characters and comments
fn closing_brace(s: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    let find = |from: usize, end: &[u8]| s.get(from..)?.windows(end.len()).position(|w| w == end).map(|n| from + n + end.len());
    while i < s.len() {
        match s[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'/' if s.get(i + 1) == Some(&b'/') => i = find(i, b"\n")? - 1,
            b'/' if s.get(i + 1) == Some(&b'*') => i = find(i + 2, b"*/")? - 1,
            b'@' if s.get(i + 1) == Some(&b'*') => i = find(i + 2, b"*@")? - 1,
            b'"' if s[i..].starts_with(b"\"\"\"") => i = find(i + 3, b"\"\"\"")? - 1,
            // `@"a ""b"" c"`
            b'"' if i > 0 && (s[i - 1] == b'@' || i > 1 && s[i - 1] == b'$' && s[i - 2] == b'@') => {
                i += 1;
                while i < s.len() && !(s[i] == b'"' && s.get(i + 1) != Some(&b'"')) {
                    i += if s[i] == b'"' { 2 } else { 1 };
                }
            }
            b'"' => {
                i += 1;
                while i < s.len() && s[i] != b'"' && s[i] != b'\n' {
                    i += if s[i] == b'\\' { 2 } else { 1 };
                }
            }
            // `'{'` and `'\''`
            b'\'' if s.get(i + 2) == Some(&b'\'') => i += 2,
            b'\'' if s.get(i + 1) == Some(&b'\\') => i = s[i + 3..].iter().position(|b| *b == b'\'').map_or(i, |n| i + 3 + n),
            _ => {}
        }
        i += 1;
    }
    None
}

/// What the directives of a view say
#[derive(Default)]
struct View {
    model: Option<Expr>,
    bases: Vec<Arg>,
    decorators: Vec<Expr>,
    /// `@inject` services
    fields: Vec<Stmt>,
    /// `@code` and `@functions` members
    members: Vec<Stmt>,
    /// `@namespace`
    space: String,
    /// `@typeparam`
    arity: usize,
}

struct Reader<'s> {
    source: &'s str,
    /// The values that `?.` works on, the innermost last
    bases: RefCell<Vec<Expr>>,
    /// Each type of the file with its namespace, and the line of the namespace
    spaces: RefCell<Vec<(String, String, Line, usize)>>,
    /// `using` directives, as imports
    uses: RefCell<Vec<Stmt>>,
    /// `global using` directives
    shared: RefCell<Vec<Stmt>>,
    /// The type parameters of the classes and methods being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// Blazor: an element whose name starts with a capital is a component, and its attributes set
    /// the component's parameters.
    components: bool,
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "comment" | "preproc_region" | "preproc_endregion")).collect()
}

/// Whether a keyword such as `static` or `this` is written in the node itself, or as a modifier
fn has_word(node: Node, word: &str, source: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| {
        (!c.is_named() && c.kind() == word) || (c.kind() == "modifier" && &source[c.byte_range()] == word)
    })
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line) -> Param {
    Param { name: "this".into(), line, hint: None, default: None, spread: false }
}

fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "struct_declaration"
            | "record_declaration"
            | "record_struct_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "delegate_declaration"
    )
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

    /// A dotted name without spaces or `global::`
    fn dotted(&self, node: Node) -> String {
        let text: String = self.text(node).chars().filter(|c| !c.is_whitespace()).collect();
        text.trim_start_matches("global::").to_string()
    }

    // ---------- files and namespaces ----------

    /// The top of a file or the inside of a namespace
    fn unit(&self, node: Node, space: &str, out: &mut Vec<Stmt>) {
        for child in children(node) {
            match child.kind() {
                "using_directive" => self.using(child),
                "namespace_declaration" => {
                    let name = child.child_by_field_name("name").map(|n| self.dotted(n)).unwrap_or_default();
                    let inner = if space.is_empty() { name } else { format!("{space}.{name}") };
                    if let Some(body) = child.child_by_field_name("body") {
                        self.unit(body, &inner, out);
                    }
                }
                "file_scoped_namespace_declaration" => {
                    let name = child.child_by_field_name("name").map(|n| self.dotted(n)).unwrap_or_default();
                    self.unit(child, &name, out);
                }
                "global_statement" => {
                    for s in children(child) {
                        self.statement(s, out);
                    }
                }
                kind if is_type(kind) => {
                    if let Some(class) = self.type_declaration(child) {
                        let arity = self.type_params(child).len();
                        self.spaces.borrow_mut().push((class.name.clone(), space.to_string(), self.line(child), arity));
                        out.push(Stmt::Class(class));
                    }
                }
                _ => {}
            }
        }
    }

    /// `using A.B;`, `using static A.B.C;`, `using C = A.B.C;`. A `global using` counts for every
    /// file of the project, which the reader of the project adds.
    fn using(&self, node: Node) {
        let line = self.line(node);
        let alias = node.child_by_field_name("name").map(|n| self.text(n));
        let Some(target) = children(node).into_iter().rfind(|n| n.kind() != "identifier" || alias.is_none() || Some(self.text(*n)) != alias)
        else {
            return;
        };
        // `using C = A.B.C<int>;` names a type, without its type arguments
        let target = match target.kind() {
            "qualified_name" | "alias_qualified_name" => target,
            _ => target,
        };
        let dotted = self.dotted(target);
        let dotted = dotted.split('<').next().unwrap_or(&dotted).to_string();
        let stmt = match alias {
            Some(alias) => {
                let (space, name) = dotted.rsplit_once('.').unwrap_or(("", &dotted));
                let imported = Imported { name: name.to_string(), known_as: alias, line };
                Stmt::From { dotted: space.to_string(), up: 0, names: vec![imported], all: false, line }
            }
            // `using static A.B.C;` gives the static members of the class C.
            None if has_word(node, "static", self.source) => {
                let (space, name) = dotted.rsplit_once('.').unwrap_or(("", &dotted));
                Stmt::From { dotted: format!("{space}\u{0}{name}"), up: 0, names: Vec::new(), all: true, line }
            }
            None => Stmt::From { dotted, up: 0, names: Vec::new(), all: true, line },
        };
        match has_word(node, "global", self.source) {
            true => self.shared.borrow_mut().push(stmt),
            false => self.uses.borrow_mut().push(stmt),
        }
    }

    // ---------- Razor ----------

    /// A part of the top of a view: a directive, a block of code, or HTML with code in it
    fn view_part(&self, node: Node, view: &mut View, code: &mut Vec<Stmt>) {
        for child in children(node) {
            let name = || child.child_by_field_name("name").or_else(|| children(child).into_iter().next_back());
            match child.kind() {
                "razor_using_directive" => self.using(child),
                "razor_model_directive" => view.model = name().map(|n| self.hint(n)),
                "razor_inherits_directive" | "razor_implements_directive" => {
                    if let Some(n) = name() {
                        view.bases.push(Arg { name: None, spread: false, value: self.hint(n) });
                    }
                }
                "razor_layout_directive" => view.decorators.extend(name().map(|n| self.hint(n))),
                "razor_attribute_directive" => view.decorators.extend(self.attributes(child)),
                "razor_inject_directive" => {
                    for d in children(child).into_iter().filter(|n| n.kind() == "variable_declaration") {
                        self.variables(d, &mut view.fields);
                    }
                }
                "razor_namespace_directive" => view.space = name().map(|n| self.dotted(n)).unwrap_or_default(),
                "razor_typeparam_directive" => {
                    if let Some(n) = name() {
                        self.generics.borrow_mut().push(self.text(n));
                        view.arity += 1;
                    }
                }
                "razor_page_directive" | "razor_rendermode_directive" | "razor_preservewhitespace_directive" => {}
                "razor_block" => {
                    let start = &self.source[child.start_byte()..];
                    let members = start.starts_with("@code") || start.starts_with("@functions");
                    for part in children(child) {
                        match part.kind() {
                            "field_declaration" | "local_declaration_statement" if members => {
                                for d in children(part).into_iter().filter(|n| n.kind() == "variable_declaration") {
                                    self.variables(d, &mut view.members);
                                }
                            }
                            "local_function_statement" if members => {
                                let name = part.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                                view.members.push(Stmt::Function(self.method(part, name, false)));
                            }
                            kind if members && (is_type(kind) || kind.ends_with("_declaration")) => self.member(part, &mut view.members),
                            "method_declaration" => {
                                let name = part.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                                code.push(Stmt::Function(self.method(part, name, false)));
                            }
                            _ => self.statement(part, code),
                        }
                    }
                }
                // Directives may sit inside what the grammar could not read.
                "ERROR" => self.view_part(child, view, code),
                _ => self.statement(child, code),
            }
        }
    }

    /// A component's start tag, read from the text: the grammar keeps no names of elements or of
    /// their attributes. The values are read with the rest of the element.
    fn component_tag(&self, node: Node) -> Option<Expr> {
        let text = &self.source[node.start_byte()..node.end_byte()];
        let rest = text.strip_prefix('<')?;
        let tag: String = rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.')).collect();
        if !tag.starts_with(|c: char| c.is_ascii_uppercase()) {
            return None;
        }
        let line = self.line(node);
        let mut fields = Vec::new();
        let mut at = 1 + tag.len();
        let bytes = text.as_bytes();
        while at < bytes.len() {
            match bytes[at] {
                b'>' => break,
                b'/' if bytes.get(at + 1) == Some(&b'>') => break,
                b'"' | b'\'' => {
                    let quote = bytes[at];
                    at += 1 + text[at + 1..].find(quote as char).unwrap_or(text.len() - at - 1);
                    at += 1;
                }
                c if c.is_ascii_alphabetic() => {
                    let name: String = text[at..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    let here = line + text[..at].matches('\n').count() as Line;
                    at += name.len();
                    if text[at..].trim_start().starts_with('=') {
                        fields.push(Arg { name: Some(name), spread: false, value: Expr { line: here, kind: ExprKind::Plain } });
                    }
                }
                _ => at += 1,
            }
        }
        let class = name_expr(&tag, line);
        Some(match fields.is_empty() {
            true => class,
            false => Expr { line, kind: ExprKind::Init(Box::new(class), fields) },
        })
    }

    /// The statements inside a Razor `@if`, `@foreach` and the like, without the parts given
    fn razor_content(&self, node: Node, skip: &[Node]) -> Vec<Stmt> {
        let mut out = Vec::new();
        let inside = |c: &Node| !skip.contains(c) && !matches!(c.kind(), "razor_condition" | "razor_else_if" | "razor_else");
        for c in children(node).into_iter().filter(inside) {
            self.statement(c, &mut out);
        }
        out
    }

    fn razor_condition(&self, node: Node) -> Expr {
        children(node)
            .into_iter()
            .find(|n| n.kind() == "razor_condition")
            .and_then(|c| children(c).first().map(|e| self.expr(*e)))
            .unwrap_or(self.plain(node))
    }

    /// `@if (...) { } else if (...) { } else { }`
    fn razor_if(&self, node: Node, elses: &[Node]) -> Stmt {
        let other = match elses.split_first() {
            Some((next, rest)) if next.kind() == "razor_else_if" => vec![self.razor_if(*next, rest)],
            Some((last, _)) => self.razor_content(*last, &[]),
            None => Vec::new(),
        };
        Stmt::If { test: self.razor_condition(node), body: self.razor_content(node, &[]), other }
    }

    // ---------- types ----------

    fn attributes(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for list in children(node).into_iter().filter(|n| n.kind() == "attribute_list") {
            for a in children(list).into_iter().filter(|n| n.kind() == "attribute") {
                let Some(name) = a.child_by_field_name("name") else { continue };
                let mut args = Vec::new();
                for list in children(a).into_iter().filter(|n| n.kind() == "attribute_argument_list") {
                    for arg in children(list) {
                        let parts = children(arg);
                        let named = parts.iter().find(|p| p.kind() == "identifier" && parts.len() > 1).map(|p| self.text(*p));
                        if let Some(value) = parts.last() {
                            args.push(Arg { name: named, spread: false, value: self.expr(*value) });
                        }
                    }
                }
                let callee = self.hint(name);
                out.push(Expr { line: self.line(a), kind: ExprKind::Call(Box::new(callee), args) });
            }
        }
        out
    }

    /// The names in `<T, U>` of a class or a method
    fn type_params(&self, node: Node) -> Vec<String> {
        children(node)
            .into_iter()
            .filter(|n| n.kind() == "type_parameter_list")
            .flat_map(children)
            .filter(|p| p.kind() == "type_parameter")
            .filter_map(|p| p.child_by_field_name("name").or_else(|| children(p).into_iter().find(|n| n.kind() == "identifier")))
            .map(|n| self.text(n))
            .collect()
    }

    fn type_declaration(&self, node: Node) -> Option<Class> {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let class = self.type_declaration_inside(node);
        self.generics.borrow_mut().truncate(depth);
        class
    }

    fn type_declaration_inside(&self, node: Node) -> Option<Class> {
        let name_node = node.child_by_field_name("name")?;
        let name = self.text(name_node);
        let at = self.line(name_node);
        let mut decorators = self.attributes(node);
        if has_word(node, "partial", self.source) {
            decorators.push(name_expr("partial", at));
        }
        let mut bases = Vec::new();
        let mut body = Vec::new();
        let mut base_args = None;
        for base in children(node).into_iter().filter(|n| n.kind() == "base_list") {
            for t in children(base) {
                match t.kind() {
                    "primary_constructor_base_type" => {
                        if let Some(ty) = t.child_by_field_name("type").or_else(|| children(t).first().copied()) {
                            bases.push(Arg { name: None, spread: false, value: self.hint(ty) });
                        }
                        base_args = children(t).into_iter().find(|n| n.kind() == "argument_list");
                    }
                    "argument_list" => base_args = Some(t),
                    _ => bases.push(Arg { name: None, spread: false, value: self.hint(t) }),
                }
            }
        }
        if node.kind() == "delegate_declaration" {
            return Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None });
        }
        // A primary constructor, as in `record Point(int X, int Y)`: its parameters are members.
        let primary = children(node).into_iter().find(|n| n.kind() == "parameter_list");
        if let Some(list) = primary {
            let mut params = vec![this_param(at)];
            let mut first = Vec::new();
            for p in children(list).into_iter().filter(|n| n.kind() == "parameter") {
                if let Some(param) = self.param(p, &mut first) {
                    body.push(Stmt::Assign {
                        targets: vec![name_expr(&param.name, param.line)],
                        hint: param.hint.clone(),
                        value: None,
                    });
                    params.push(param);
                }
            }
            if let Some(args) = base_args {
                first.push(Stmt::Expr(self.super_call(args, at)));
            }
            body.push(Stmt::Function(Function {
                name: "constructor".into(),
                line: at,
                end: at,
                params,
                returns: None,
                decorators: Vec::new(),
                body: first,
                doc: None,
            }));
        }
        let is_enum = node.kind() == "enum_declaration";
        if let Some(members) = node.child_by_field_name("body") {
            for m in children(members) {
                if is_enum {
                    if m.kind() == "enum_member_declaration"
                        && let Some(n) = m.child_by_field_name("name")
                    {
                        let value = m.child_by_field_name("value").map(|v| self.expr(v));
                        body.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: None, value });
                    }
                    continue;
                }
                self.member(m, &mut body);
            }
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    fn super_call(&self, args: Node, line: Line) -> Expr {
        let base = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
        let callee = Expr { line, kind: ExprKind::Attr(Box::new(base), "constructor".into()) };
        Expr { line: self.line(args), kind: ExprKind::Call(Box::new(callee), self.args(args)) }
    }

    fn member(&self, m: Node, body: &mut Vec<Stmt>) {
        let is_static = has_word(m, "static", self.source) || has_word(m, "const", self.source);
        match m.kind() {
            kind if is_type(kind) => {
                if let Some(class) = self.type_declaration(m) {
                    body.push(Stmt::Class(class));
                }
            }
            "field_declaration" | "event_field_declaration" => {
                for d in children(m).into_iter().filter(|n| n.kind() == "variable_declaration") {
                    for e in self.attributes(m) {
                        body.push(Stmt::Expr(e));
                    }
                    self.variables(d, body);
                }
            }
            "method_declaration" | "operator_declaration" | "conversion_operator_declaration" => {
                let name = match m.kind() {
                    "method_declaration" => m.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default(),
                    _ => format!("operator {}", m.child_by_field_name("operator").map(|n| self.text(n)).unwrap_or_default()),
                };
                let is_static = is_static || m.kind() != "method_declaration";
                body.push(Stmt::Function(self.method(m, name, is_static)));
            }
            "constructor_declaration" | "destructor_declaration" => {
                let name = if m.kind() == "constructor_declaration" { "constructor" } else { "finalize" };
                let mut f = self.method(m, name.into(), is_static);
                if let Some(init) = children(m).into_iter().find(|n| n.kind() == "constructor_initializer") {
                    let line = self.line(init);
                    let args = children(init).into_iter().find(|n| n.kind() == "argument_list");
                    let call = match (has_word(init, "base", self.source), args) {
                        (true, Some(args)) => self.super_call(args, line),
                        (false, Some(args)) => {
                            let callee = Expr {
                                line,
                                kind: ExprKind::Attr(Box::new(name_expr("this", line)), "constructor".into()),
                            };
                            Expr { line, kind: ExprKind::Call(Box::new(callee), self.args(args)) }
                        }
                        _ => return,
                    };
                    let after = f.body.iter().take_while(|s| matches!(s, Stmt::Expr(_))).count();
                    f.body.insert(after, Stmt::Expr(call));
                }
                body.push(Stmt::Function(f));
            }
            "property_declaration" | "indexer_declaration" | "event_declaration" => {
                let name = match m.kind() {
                    "indexer_declaration" => "this[]".to_string(),
                    _ => m.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default(),
                };
                let hint = m.child_by_field_name("type").map(|t| self.hint(t));
                let accessors = m.child_by_field_name("accessors");
                let value = m.child_by_field_name("value");
                let arrow = value.filter(|v| v.kind() == "arrow_expression_clause");
                let has_code = arrow.is_some()
                    || accessors.is_some_and(|a| {
                        children(a).into_iter().any(|x| x.child_by_field_name("body").is_some())
                    });
                if !has_code {
                    for e in self.attributes(m) {
                        body.push(Stmt::Expr(e));
                    }
                    let name_node = m.child_by_field_name("name");
                    let line = name_node.map(|n| self.line(n)).unwrap_or(self.line(m));
                    body.push(Stmt::Assign {
                        targets: vec![name_expr(&name, line)],
                        hint,
                        value: value.map(|v| self.expr(v)),
                    });
                    return;
                }
                let at = m.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(m));
                let mut params = vec![this_param(at)];
                let mut first = Vec::new();
                if let Some(list) = m.child_by_field_name("parameters") {
                    for p in children(list).into_iter().filter(|n| n.kind() == "parameter") {
                        params.extend(self.param(p, &mut first));
                    }
                }
                params.push(Param { name: "value".into(), line: at, hint: hint.clone(), default: None, spread: false });
                let mut decorators = self.attributes(m);
                decorators.push(name_expr("property", at));
                if is_static {
                    decorators.push(name_expr("classmethod", at));
                }
                let mut code = first;
                match (arrow, accessors) {
                    (Some(a), _) => code.extend(self.body(a)),
                    (None, Some(list)) => {
                        for accessor in children(list) {
                            for e in self.attributes(accessor) {
                                code.push(Stmt::Expr(e));
                            }
                            if let Some(b) = accessor.child_by_field_name("body") {
                                code.extend(self.body(b));
                            }
                        }
                    }
                    _ => {}
                }
                body.push(Stmt::Function(Function {
                    name,
                    line: at,
                    end: self.end(m),
                    params,
                    returns: hint,
                    decorators,
                    body: code,
                    doc: None,
                }));
            }
            _ => {}
        }
    }

    /// A method, a constructor or a local function. `this` is left out of a local function, which
    /// sees the one around it.
    fn method(&self, node: Node, name: String, is_static: bool) -> Function {
        let names = self.type_params(node);
        let depth = self.generics.borrow().len();
        self.generics.borrow_mut().extend(names);
        let f = self.method_inside(node, name, is_static);
        self.generics.borrow_mut().truncate(depth);
        f
    }

    fn method_inside(&self, node: Node, name: String, is_static: bool) -> Function {
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut decorators = self.attributes(node);
        let mut params = Vec::new();
        let mut first = Vec::new();
        let list = node.child_by_field_name("parameters");
        let given: Vec<Node> = list.map(children).unwrap_or_default().into_iter().filter(|n| n.kind() == "parameter").collect();
        let extension = given.first().is_some_and(|p| has_word(*p, "this", self.source));
        let local = node.kind() == "local_function_statement";
        if extension {
            decorators.push(name_expr("extension", at));
        } else if !local {
            params.push(this_param(at));
            if is_static {
                decorators.push(name_expr("classmethod", at));
            }
        }
        for p in given {
            params.extend(self.param(p, &mut first));
        }
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.body(b));
        }
        Function {
            name,
            line: at,
            end: self.end(node),
            params,
            returns: node.child_by_field_name("returns").or_else(|| node.child_by_field_name("type")).map(|t| self.hint(t)),
            decorators,
            body,
            doc: None,
        }
    }

    /// A block, or `=> value`
    fn body(&self, node: Node) -> Vec<Stmt> {
        match node.kind() {
            "arrow_expression_clause" => match children(node).first() {
                Some(e) => vec![Stmt::Return(Some(self.expr(*e)), self.line(*e))],
                None => Vec::new(),
            },
            _ => self.block(node),
        }
    }

    /// One parameter. Its attributes are uses, at the start of the body.
    fn param(&self, node: Node, first: &mut Vec<Stmt>) -> Option<Param> {
        let name = node.child_by_field_name("name")?;
        for e in self.attributes(node) {
            first.push(Stmt::Expr(e));
        }
        let default = children(node)
            .into_iter()
            .filter(|n| !matches!(n.kind(), "attribute_list" | "modifier" | "identifier") || n.kind() == "identifier" && *n != name)
            .rfind(|n| Some(*n) != node.child_by_field_name("type"))
            .map(|d| match d.kind() {
                "default_expression" => children(d).first().map(|v| self.expr(*v)).unwrap_or(self.plain(d)),
                _ => self.expr(d),
            });
        Some(Param {
            name: self.text(name),
            line: self.line(name),
            hint: node.child_by_field_name("type").map(|t| self.hint(t)),
            default,
            spread: has_word(node, "params", self.source),
        })
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        if node.kind() == "block" {
            for child in children(node) {
                self.statement(child, &mut out);
            }
        } else {
            self.statement(node, &mut out);
        }
        out
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b)).unwrap_or_default()
    }

    /// `T x = value` or `var x = value`. `var` is marked as Go marks `:=`: the name is declared here.
    fn variables(&self, declaration: Node, out: &mut Vec<Stmt>) {
        let hint = declaration.child_by_field_name("type").map(|t| match t.kind() {
            "implicit_type" => name_expr(crate::lang::golang::DECLARES, self.line(t)),
            _ => self.hint(t),
        });
        for d in children(declaration).into_iter().filter(|n| n.kind() == "variable_declarator") {
            let Some(name) = d.child_by_field_name("name") else { continue };
            let value = children(d).into_iter().rfind(|n| *n != name && n.kind() != "bracketed_argument_list");
            let value = value.and_then(|v| match v.kind() {
                "equals_value_clause" => children(v).first().copied(),
                _ => Some(v),
            });
            let typed = value.zip(declaration.child_by_field_name("type")).and_then(|(v, t)| self.typed_new(v, t));
            let value = typed.or_else(|| value.map(|v| self.expr(v)));
            let target = name_expr(&self.text(name), self.line(name));
            out.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value });
        }
    }

    /// `new X(args) { A = b }`
    fn creation(&self, line: Line, class: Expr, args: Option<Node>, init: Option<Node>) -> ExprKind {
        use ExprKind::*;
        let class = match class.kind {
            // `new List<Ship>()` makes a list.
            Index(base, _) if matches!(&base.kind, Name(n) if is_collection(n)) => *base,
            _ => class,
        };
        let args = args.map(|a| self.args(a)).unwrap_or_default();
        let call = Expr { line, kind: Call(Box::new(class.clone()), args) };
        match init {
            Some(init) => {
                let parts = self.fields_set(init);
                Cast(Box::new(Expr { line, kind: Init(Box::new(call), parts) }), Box::new(class))
            }
            None => call.kind,
        }
    }

    /// `Hoist hoist = new();` makes an object of the type written on the left.
    fn typed_new(&self, value: Node, ty: Node) -> Option<Expr> {
        if value.kind() != "implicit_object_creation_expression" || ty.kind() == "implicit_type" {
            return None;
        }
        let part = |kind: &str| children(value).into_iter().find(|c| c.kind() == kind);
        let line = self.line(value);
        Some(Expr { line, kind: self.creation(line, self.hint(ty), part("argument_list"), part("initializer_expression")) })
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        match node.kind() {
            "block" => out.extend(self.block(node)),
            "local_declaration_statement" | "using_statement" | "fixed_statement" => {
                for d in children(node).into_iter().filter(|n| n.kind() == "variable_declaration") {
                    self.variables(d, out);
                }
                for e in children(node).into_iter().filter(|n| n.kind().ends_with("expression")) {
                    out.push(Stmt::Expr(self.expr(e)));
                }
                if let Some(body) = node.child_by_field_name("body") {
                    out.extend(self.block(body));
                }
            }
            "expression_statement" => {
                for e in children(node) {
                    self.expression_statement(e, out);
                }
            }
            "return_statement" => out.push(Stmt::Return(children(node).first().map(|e| self.expr(*e)), line)),
            "throw_statement" => out.push(Stmt::Raise(children(node).into_iter().map(|e| self.expr(e)).collect())),
            "yield_statement" => {
                let value = children(node).first().map(|e| Box::new(self.expr(*e)));
                out.push(Stmt::Expr(Expr { line, kind: ExprKind::Yield(value) }));
            }
            "if_statement" => out.push(Stmt::If {
                test: node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node)),
                body: self.field_block(node, "consequence"),
                other: self.field_block(node, "alternative"),
            }),
            "while_statement" | "do_statement" => out.push(Stmt::While {
                test: node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node)),
                body: self.field_block(node, "body"),
                other: Vec::new(),
            }),
            "for_statement" => {
                for init in children(node).into_iter().filter(|n| Some(*n) == node.child_by_field_name("initializer")) {
                    match init.kind() {
                        "variable_declaration" => self.variables(init, out),
                        _ => self.expression_statement(init, out),
                    }
                }
                let mut cursor = node.walk();
                let inits: Vec<Node> = node.children_by_field_name("initializer", &mut cursor).collect();
                for init in inits.iter().skip(1) {
                    self.expression_statement(*init, out);
                }
                let mut body = self.field_block(node, "body");
                let mut cursor = node.walk();
                let updates: Vec<Node> = node.children_by_field_name("update", &mut cursor).collect();
                for u in updates {
                    self.expression_statement(u, &mut body);
                }
                out.push(Stmt::While {
                    test: node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node)),
                    body,
                    other: Vec::new(),
                });
            }
            "foreach_statement" => {
                let left = node.child_by_field_name("left");
                let hint = node.child_by_field_name("type").filter(|t| t.kind() != "implicit_type").map(|t| self.hint(t));
                let target = match left {
                    Some(l) => self.target(l),
                    None => self.plain(node),
                };
                let mut body = Vec::new();
                if let (Some(hint), ExprKind::Name(_)) = (hint, &target.kind) {
                    body.push(Stmt::Assign { targets: vec![target.clone()], hint: Some(hint), value: None });
                }
                body.extend(self.field_block(node, "body"));
                out.push(Stmt::For {
                    target,
                    over: node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node)),
                    body,
                    other: Vec::new(),
                });
            }
            "try_statement" => {
                let mut catches = Vec::new();
                let mut last = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "catch_clause" => {
                            let declaration = children(c).into_iter().find(|n| n.kind() == "catch_declaration");
                            let error = declaration.and_then(|d| d.child_by_field_name("type")).map(|t| self.hint(t));
                            let known_as = declaration.and_then(|d| d.child_by_field_name("name")).map(|n| self.text(n));
                            let mut body = Vec::new();
                            for f in children(c).into_iter().filter(|n| n.kind() == "catch_filter_clause") {
                                for e in children(f) {
                                    body.push(Stmt::Expr(self.expr(e)));
                                }
                            }
                            body.extend(self.field_block(c, "body"));
                            catches.push(Catch { error, known_as, body });
                        }
                        "finally_clause" => {
                            for b in children(c) {
                                last.extend(self.block(b));
                            }
                        }
                        _ => {}
                    }
                }
                out.push(Stmt::Try { body: self.field_block(node, "body"), catches, other: Vec::new(), last });
            }
            "switch_statement" => {
                let value = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let mut cases = Vec::new();
                for section in node.child_by_field_name("body").map(children).unwrap_or_default() {
                    let mut body = Vec::new();
                    let mut patterns = Vec::new();
                    for part in children(section) {
                        match part.kind() {
                            "case_switch_label" | "default_switch_label" | "case_pattern_switch_label" => {
                                for p in children(part) {
                                    patterns.push(self.pattern(p, &value, &mut body));
                                }
                            }
                            kind if kind.ends_with("pattern") || kind == "when_clause" => {
                                patterns.push(self.pattern(part, &value, &mut body));
                            }
                            _ => self.statement(part, &mut body),
                        }
                    }
                    cases.push((patterns, body));
                }
                out.push(Stmt::Match { subject: value, cases });
            }
            "lock_statement" | "checked_statement" | "unsafe_statement" => {
                for c in children(node) {
                    match c.kind() {
                        "block" => out.extend(self.block(c)),
                        _ => out.push(Stmt::Expr(self.expr(c))),
                    }
                }
            }
            "labeled_statement" => {
                for c in children(node).into_iter().filter(|n| n.kind() != "identifier") {
                    self.statement(c, out);
                }
            }
            "local_function_statement" => {
                let name = node.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                out.push(Stmt::Function(self.method(node, name, false)));
            }
            "razor_implicit_expression" | "razor_explicit_expression" => {
                for e in children(node) {
                    out.push(Stmt::Expr(self.expr(e)));
                }
            }
            "razor_await_expression" => {
                for e in children(node) {
                    out.push(Stmt::Expr(Expr { line: self.line(e), kind: ExprKind::Await(Box::new(self.expr(e))) }));
                }
            }
            "razor_if" => {
                let elses: Vec<Node> = children(node).into_iter().filter(|n| matches!(n.kind(), "razor_else_if" | "razor_else")).collect();
                out.push(self.razor_if(node, &elses));
            }
            "razor_foreach" => {
                let fields: Vec<Node> = ["type", "left", "right"].iter().filter_map(|f| node.child_by_field_name(f)).collect();
                let hint = node.child_by_field_name("type").filter(|t| t.kind() != "implicit_type").map(|t| self.hint(t));
                let target = node.child_by_field_name("left").map(|l| self.target(l)).unwrap_or(self.plain(node));
                let mut body = Vec::new();
                if let (Some(hint), ExprKind::Name(_)) = (hint, &target.kind) {
                    body.push(Stmt::Assign { targets: vec![target.clone()], hint: Some(hint), value: None });
                }
                body.extend(self.razor_content(node, &fields));
                let over = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
                out.push(Stmt::For { target, over, body, other: Vec::new() });
            }
            "razor_for" => {
                let mut cursor = node.walk();
                let fields: Vec<Node> = ["initializer", "condition", "update"]
                    .iter()
                    .flat_map(|f| node.children_by_field_name(f, &mut cursor).collect::<Vec<_>>())
                    .collect();
                if let Some(init) = node.child_by_field_name("initializer") {
                    match init.kind() {
                        "variable_declaration" => self.variables(init, out),
                        _ => self.expression_statement(init, out),
                    }
                }
                let mut body = self.razor_content(node, &fields);
                if let Some(u) = node.child_by_field_name("update") {
                    self.expression_statement(u, &mut body);
                }
                let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                out.push(Stmt::While { test, body, other: Vec::new() });
            }
            "razor_while" | "razor_do_while" => {
                out.push(Stmt::While { test: self.razor_condition(node), body: self.razor_content(node, &[]), other: Vec::new() });
            }
            "razor_catch" => {
                let declarations: Vec<Node> = children(node).into_iter().filter(|n| n.kind() == "catch_declaration").collect();
                for d in &declarations {
                    if let (Some(t), Some(n)) = (d.child_by_field_name("type"), d.child_by_field_name("name")) {
                        out.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), self.line(n))], hint: Some(self.hint(t)), value: None });
                    }
                }
                out.extend(self.razor_content(node, &declarations));
            }
            "razor_case_condition" | "razor_comment" | "html_comment" | "razor_escape" | "explicit_line_transition" | "razor_attribute_name" => {}
            // `@onclick="Save"`: the value of an attribute that starts with `@` is C#.
            "razor_attribute_value" => {
                for c in children(node) {
                    match c.kind() {
                        "identifier" | "generic_name" => out.push(Stmt::Expr(self.expr(c))),
                        _ => self.statement(c, out),
                    }
                }
            }
            // `<ShipCard Ship="@ship" />` makes the component `ShipCard` and sets its parameter `Ship`.
            "element" if self.components => {
                if let Some(made) = self.component_tag(node) {
                    out.push(Stmt::Expr(made));
                }
                for c in children(node) {
                    self.statement(c, out);
                }
            }
            "break_statement" | "continue_statement" | "goto_statement" => out.push(Stmt::Jump),
            "empty_statement" => {}
            kind if is_type(kind) => {
                if let Some(class) = self.type_declaration(node) {
                    out.push(Stmt::Class(class));
                }
            }
            _ if node.kind().ends_with("expression") => self.expression_statement(node, out),
            _ => {
                for c in children(node) {
                    self.statement(c, out);
                }
            }
        }
    }

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        if node.kind() == "assignment_expression" {
            let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
                return;
            };
            let operator = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_else(|| "=".into());
            if operator == "=" {
                // `var (a, b) = pair` declares `a` and `b`.
                let hint = (left.kind() == "declaration_expression").then(|| name_expr(crate::lang::golang::DECLARES, self.line(left)));
                out.push(Stmt::Assign { targets: vec![self.target(left)], hint, value: Some(self.expr(right)) });
            } else {
                out.push(Stmt::Change(self.expr(left), self.expr(right)));
            }
            return;
        }
        out.push(Stmt::Expr(self.expr(node)));
    }

    /// The left side of `=`, or what a `foreach` sets
    fn target(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "declaration_expression" => {
                let names: Vec<Expr> = children(node)
                    .into_iter()
                    .filter(|n| n.kind() != "implicit_type" && Some(*n) != node.child_by_field_name("type"))
                    .map(|n| self.target(n))
                    .collect();
                match <[Expr; 1]>::try_from(names) {
                    Ok([one]) => one,
                    Err(many) => Expr { line, kind: ExprKind::Tuple(many) },
                }
            }
            "parenthesized_variable_designation" | "tuple_expression" => {
                let parts = children(node)
                    .into_iter()
                    .map(|n| if n.kind() == "argument" { children(n).last().copied().unwrap_or(n) } else { n })
                    .map(|n| self.target(n))
                    .collect();
                Expr { line, kind: ExprKind::Tuple(parts) }
            }
            "identifier" => name_expr(&self.text(node), line),
            _ => self.expr(node),
        }
    }

    /// A pattern of `is` or `switch`. A pattern that declares a name sets it at the start of `body`.
    fn pattern(&self, node: Node, subject: &Expr, body: &mut Vec<Stmt>) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "declaration_pattern" | "recursive_pattern" | "type_pattern" => {
                let ty = node.child_by_field_name("type").or_else(|| children(node).into_iter().find(|n| n.kind().ends_with("name") || n.kind() == "identifier"));
                let hint = ty.map(|t| self.hint(t));
                if let (Some(name), Some(hint)) = (node.child_by_field_name("name").filter(|n| n.kind() == "identifier"), &hint) {
                    let value = Expr { line, kind: ExprKind::Cast(Box::new(subject.clone()), Box::new(hint.clone())) };
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: None, value: Some(value) });
                }
                let mut parts: Vec<Expr> = hint.into_iter().collect();
                for c in children(node).into_iter().filter(|n| n.kind() == "property_pattern_clause" || n.kind() == "positional_pattern_clause") {
                    for sub in children(c) {
                        for p in children(sub).into_iter().filter(|p| p.kind() != "identifier" && p.kind() != "expression_colon") {
                            parts.push(self.pattern(p, &Expr { line, kind: ExprKind::Plain }, body));
                        }
                    }
                }
                Expr { line, kind: ExprKind::Other(parts) }
            }
            "when_clause" => children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "constant_pattern" => children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "identifier" | "qualified_name" | "generic_name" => self.hint(node),
            kind if kind.ends_with("pattern") => {
                let parts = children(node).into_iter().map(|c| self.pattern(c, subject, body)).collect();
                Expr { line, kind: ExprKind::Other(parts) }
            }
            _ => self.expr(node),
        }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        children(list)
            .into_iter()
            .filter(|n| n.kind() == "argument")
            .filter_map(|a| {
                let name = a.child_by_field_name("name").map(|n| self.text(n));
                let value = children(a).into_iter().rfind(|n| Some(*n) != a.child_by_field_name("name"))?;
                let value = match value.kind() {
                    // `out var x` and `out Ship x` declare `x`.
                    "declaration_expression" => {
                        let target = self.target(value);
                        let line = target.line;
                        let ty = value.child_by_field_name("type").filter(|t| t.kind() != "implicit_type");
                        let held = match ty {
                            Some(t) => Expr { line, kind: ExprKind::Cast(Box::new(self.plain(value)), Box::new(self.hint(t))) },
                            None => self.plain(value),
                        };
                        match target.kind {
                            ExprKind::Name(n) => Expr { line, kind: ExprKind::Named(n, Box::new(held)) },
                            _ => target,
                        }
                    }
                    _ => self.expr(value),
                };
                Some(Arg { name, spread: false, value })
            })
            .collect()
    }

    fn callee(&self, node: Node) -> Expr {
        match node.kind() {
            // `Make<Scope>()`: the type arguments are not followed.
            "generic_name" => {
                let id = children(node).into_iter().find(|n| n.kind() == "identifier").unwrap_or(node);
                name_expr(&self.text(id), self.line(id))
            }
            _ => self.expr(node),
        }
    }

    /// `Result<T>` names the class `Result` with one type parameter, which is another class than
    /// `Result`. The linker looks it up as ``Result`1``.
    fn generic_name(&self, node: Node) -> Expr {
        let id = children(node).into_iter().find(|n| n.kind() == "identifier").unwrap_or(node);
        let list = children(node).into_iter().find(|n| n.kind() == "type_argument_list");
        let arity = list.map_or(0, |l| children(l).len().max(self.text(l).matches(',').count() + 1));
        name_expr(&format!("{}`{arity}", self.text(id)), self.line(id))
    }

    fn member_name(&self, node: Node) -> String {
        match node.kind() {
            "generic_name" => children(node).into_iter().find(|n| n.kind() == "identifier").map(|n| self.text(n)).unwrap_or_default(),
            _ => self.text(node),
        }
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => Name(self.text(node)),
            "this_expression" | "this" => Name("this".into()),
            "base_expression" | "base" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "predefined_type" => Name(self.text(node)),
            // `Result<T>.Success(x)`: the class with one type parameter
            "generic_name" => return self.generic_name(node),
            "qualified_name" | "alias_qualified_name" => return self.hint(node),
            "member_access_expression" => {
                let base = node.child_by_field_name("expression").map(|e| self.expr(e)).unwrap_or(self.plain(node));
                let Some(name) = node.child_by_field_name("name") else { return base };
                return Expr { line: self.line(name), kind: Attr(Box::new(base), self.member_name(name)) };
            }
            "member_binding_expression" => {
                let base = self.bases.borrow().last().cloned().unwrap_or(self.plain(node));
                let Some(name) = node.child_by_field_name("name") else { return base };
                return Expr { line: self.line(name), kind: Attr(Box::new(base), self.member_name(name)) };
            }
            "element_binding_expression" => {
                let base = self.bases.borrow().last().cloned().unwrap_or(self.plain(node));
                let keys = children(node).into_iter().flat_map(|l| self.args(l)).map(|a| a.value).collect();
                Index(Box::new(base), keys)
            }
            "conditional_access_expression" => {
                let base = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
                self.bases.borrow_mut().push(base);
                let rest = children(node).into_iter().rfind(|n| Some(*n) != node.child_by_field_name("condition"));
                let out = rest.map(|r| self.expr(r));
                let base = self.bases.borrow_mut().pop().unwrap_or(self.plain(node));
                return out.unwrap_or(base);
            }
            "invocation_expression" => {
                let function = node.child_by_field_name("function");
                // `nameof(Ship)` is a use of `Ship`, not a call.
                if function.is_some_and(|f| self.text(f) == "nameof") {
                    let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                    return Expr { line, kind: Other(args.into_iter().map(|a| a.value).collect()) };
                }
                let callee = function.map(|f| self.callee(f)).unwrap_or(self.plain(node));
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                let call = Expr { line: callee.line, kind: Call(Box::new(callee), args) };
                // `GetRequiredService<IMediator>()` gives an `IMediator`.
                let generic = function.and_then(|f| match f.kind() {
                    "generic_name" => Some(f),
                    "member_access_expression" => f.child_by_field_name("name").filter(|n| n.kind() == "generic_name"),
                    _ => None,
                });
                if let Some(g) = generic
                    && let Some(id) = children(g).into_iter().find(|n| n.kind() == "identifier")
                    && gives_type_argument(&self.text(id))
                    && let Some(arg) = children(g).into_iter().filter(|n| n.kind() == "type_argument_list").flat_map(children).next()
                {
                    return Expr { line, kind: Cast(Box::new(call), Box::new(self.hint(arg))) };
                }
                // Entity Framework's `modelBuilder.Entity<Ship>()`: the entity is kept beside the
                // call, so that the table that `ToTable` names is known to be the one of `Ship`.
                if let Some(g) = generic
                    && children(g).into_iter().find(|n| n.kind() == "identifier").is_some_and(|id| self.text(id) == "Entity")
                    && let [arg] = children(g).into_iter().filter(|n| n.kind() == "type_argument_list").flat_map(children).filter(|n| n.is_named()).collect::<Vec<_>>()[..]
                {
                    return Expr { line, kind: Other(vec![call, self.hint(arg)]) };
                }
                return call;
            }
            "object_creation_expression" => {
                let class = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                self.creation(line, class, node.child_by_field_name("arguments"), node.child_by_field_name("initializer"))
            }
            "implicit_object_creation_expression" | "anonymous_object_creation_expression" | "initializer_expression" => {
                let mut parts = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "argument_list" => parts.extend(self.args(c).into_iter().map(|a| a.value)),
                        "initializer_expression" => parts.extend(self.initializer(c)),
                        _ => parts.extend(self.initializer_part(c)),
                    }
                }
                Other(parts)
            }
            "array_creation_expression" | "implicit_array_creation_expression" | "collection_expression" | "stackalloc_expression" => {
                let mut items = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "initializer_expression" => items.extend(self.initializer(c)),
                        "array_type" | "rank_specifier" => {}
                        _ => items.push(self.expr(c)),
                    }
                }
                List(items)
            }
            "assignment_expression" => {
                let parts = children(node).into_iter().map(|c| self.expr(c)).collect();
                Other(parts)
            }
            "binary_expression" => {
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                let left = node.child_by_field_name("left").map(|l| self.expr(l)).unwrap_or(self.plain(node));
                let right = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
                let op = match op.as_str() {
                    "??" | "||" => "or".to_string(),
                    "&&" => "and".to_string(),
                    _ => op,
                };
                Binary(op, Box::new(left), Box::new(right))
            }
            "is_expression" => {
                let mut parts = children(node).into_iter();
                let value = parts.next().map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let ty = parts.next().map(|t| self.hint(t)).unwrap_or(self.plain(node));
                let args = vec![Arg { name: None, spread: false, value }, Arg { name: None, spread: false, value: ty }];
                Call(Box::new(name_expr("isinstance", line)), args)
            }
            "is_pattern_expression" => {
                let value = node.child_by_field_name("expression").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let mut set = Vec::new();
                let pattern = node.child_by_field_name("pattern").map(|p| self.pattern(p, &value, &mut set));
                let mut parts = vec![value];
                parts.extend(pattern);
                // `x is Ship s`: `s` is set where the test is.
                for stmt in set {
                    if let Stmt::Assign { targets, value: Some(v), .. } = stmt
                        && let [Expr { kind: Name(name), .. }] = &targets[..]
                    {
                        parts.push(Expr { line, kind: Named(name.clone(), Box::new(v)) });
                    }
                }
                Other(parts)
            }
            "as_expression" | "cast_expression" => {
                let value = node.child_by_field_name("value").or_else(|| node.child_by_field_name("left"));
                let ty = node.child_by_field_name("type").or_else(|| node.child_by_field_name("right"));
                let value = value.map(|v| self.expr(v)).unwrap_or(self.plain(node));
                match ty {
                    Some(t) => Cast(Box::new(value), Box::new(self.hint(t))),
                    None => return value,
                }
            }
            "await_expression" => match children(node).first() {
                Some(e) => Await(Box::new(self.expr(*e))),
                None => Plain,
            },
            "conditional_expression" => Choice {
                yes: Box::new(node.child_by_field_name("consequence").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                test: Box::new(node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                no: Box::new(node.child_by_field_name("alternative").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
            },
            "parenthesized_expression" | "checked_expression" | "ref_expression" | "makeref_expression" => {
                return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node));
            }
            "prefix_unary_expression" | "postfix_unary_expression" => {
                return children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node));
            }
            "element_access_expression" => {
                let base = node.child_by_field_name("expression").map(|e| self.expr(e)).unwrap_or(self.plain(node));
                let keys = node.child_by_field_name("subscript").map(|s| self.args(s)).unwrap_or_default();
                Index(Box::new(base), keys.into_iter().map(|a| a.value).collect())
            }
            "lambda_expression" | "anonymous_method_expression" => Func(Box::new(self.lambda(node))),
            "interpolated_string_expression" => self.interpolated(node),
            "string_literal" | "verbatim_string_literal" | "raw_string_literal" => {
                let content: String = children(node)
                    .into_iter()
                    .filter(|c| c.kind().contains("content") || c.kind() == "escape_sequence")
                    .map(|c| self.text(c))
                    .collect();
                Text(content)
            }
            "integer_literal" => match self.text(node).parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "null_literal" => Nothing,
            "typeof_expression" | "sizeof_expression" | "default_expression" => {
                Other(children(node).into_iter().map(|t| self.hint(t)).collect())
            }
            "query_expression" => self.query(node),
            "tuple_expression" => Tuple(children(node).into_iter().map(|a| children(a).last().map(|v| self.expr(*v)).unwrap_or(self.plain(a))).collect()),
            "throw_expression" => Other(children(node).into_iter().map(|e| self.expr(e)).collect()),
            "declaration_expression" => return self.target(node),
            _ => Other(children(node).into_iter().filter(|c| !c.kind().ends_with("type") && c.kind() != "modifier").map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    /// `{ Name = value, ... }` or `{ a, b }`: the values
    /// `{ Name = x, Crew = { a } }` after `new Ship`: `Name = x` sets the field `Name`.
    fn fields_set(&self, node: Node) -> Vec<Arg> {
        let mut out = Vec::new();
        for c in children(node) {
            let left = c.child_by_field_name("left").filter(|l| c.kind() == "assignment_expression" && l.kind() == "identifier");
            match left {
                Some(left) => {
                    let value = c.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(c));
                    out.push(Arg { name: Some(self.text(left)), spread: false, value });
                }
                None => out.extend(self.initializer_part(c).into_iter().map(|value| Arg { name: None, spread: false, value })),
            }
        }
        out
    }

    fn initializer(&self, node: Node) -> Vec<Expr> {
        children(node).into_iter().flat_map(|c| self.initializer_part(c)).collect()
    }

    fn initializer_part(&self, node: Node) -> Vec<Expr> {
        match node.kind() {
            "assignment_expression" => node.child_by_field_name("right").map(|r| self.expr(r)).into_iter().collect(),
            "initializer_expression" => self.initializer(node),
            "anonymous_object_member_declarator" => children(node).last().map(|v| self.expr(*v)).into_iter().collect(),
            _ => vec![self.expr(node)],
        }
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        let mut first = Vec::new();
        let mut cursor = node.walk();
        for p in node.children_by_field_name("parameters", &mut cursor) {
            match p.kind() {
                "implicit_parameter" | "identifier" => {
                    params.push(Param { name: self.text(p), line: self.line(p), hint: None, default: None, spread: false });
                }
                "parameter_list" => {
                    for q in children(p).into_iter().filter(|n| n.kind() == "parameter") {
                        params.extend(self.param(q, &mut first));
                    }
                }
                _ => {}
            }
        }
        if let Some(list) = children(node).into_iter().find(|n| n.kind() == "parameter_list")
            && params.is_empty()
        {
            for q in children(list).into_iter().filter(|n| n.kind() == "parameter") {
                params.extend(self.param(q, &mut first));
            }
        }
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body").or_else(|| children(node).into_iter().rfind(|n| n.kind() == "block")) {
            match b.kind() {
                "block" => body.extend(self.block(b)),
                _ => body.push(Stmt::Return(Some(self.expr(b)), self.line(b))),
            }
        }
        Function { name: String::new(), line: at, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None }
    }

    fn interpolated(&self, node: Node) -> ExprKind {
        let mut parts = Vec::new();
        for c in children(node) {
            match c.kind() {
                "string_content" | "escape_sequence" | "verbatim_string_content" | "raw_string_content" => {
                    parts.push(Part::Text(self.text(c)))
                }
                "interpolation" => {
                    if let Some(value) = children(c).into_iter().find(|n| !matches!(n.kind(), "interpolation_brace" | "interpolation_alignment_clause" | "interpolation_format_clause")) {
                        parts.push(Part::Value(self.expr(value)));
                    }
                }
                _ => {}
            }
        }
        match &mut parts[..] {
            [] => ExprKind::Text(String::new()),
            [Part::Text(t)] => ExprKind::Text(std::mem::take(t)),
            _ => ExprKind::Format(parts),
        }
    }

    /// `from x in items where ... select ...`, as a comprehension
    fn query(&self, node: Node) -> ExprKind {
        let mut parts = Vec::new();
        let mut items = Vec::new();
        for c in children(node) {
            match c.kind() {
                "from_clause" | "join_clause" => {
                    let name = c.child_by_field_name("name").map(|n| name_expr(&self.text(n), self.line(n)));
                    let over = children(c).into_iter().filter(|n| Some(*n) != c.child_by_field_name("name") && Some(*n) != c.child_by_field_name("type")).collect::<Vec<_>>();
                    if let (Some(name), Some(first)) = (name, over.first()) {
                        parts.push(CompPart::For(name, self.expr(*first)));
                    }
                    for rest in over.iter().skip(1) {
                        parts.push(CompPart::If(self.expr(*rest)));
                    }
                }
                "let_clause" => {
                    if let Some(value) = children(c).last() {
                        parts.push(CompPart::If(self.expr(*value)));
                    }
                }
                "select_clause" | "group_clause" => items.extend(children(c).into_iter().map(|e| self.expr(e))),
                _ => {
                    for e in children(c) {
                        parts.push(CompPart::If(self.expr(e)));
                    }
                }
            }
        }
        ExprKind::Comprehension { shape: Shape::List, items, parts }
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" if self.generics.borrow().contains(&self.text(node)) => Plain,
            "identifier" | "predefined_type" => Name(self.text(node)),
            "qualified_name" | "alias_qualified_name" => {
                let text = self.dotted(node);
                let text = text.split('<').next().unwrap_or(&text).to_string();
                let mut parts = text.split(['.', ':']).filter(|p| !p.is_empty());
                let first = name_expr(parts.next().unwrap_or(""), line);
                let base = parts.fold(first, |base, name| Expr { line, kind: Attr(Box::new(base), name.to_string()) });
                // `A.B.Ship<T>`
                match node.child_by_field_name("name").filter(|n| n.kind() == "generic_name") {
                    Some(g) => {
                        let keys = children(g).into_iter().filter(|n| n.kind() == "type_argument_list").flat_map(children);
                        Index(Box::new(base), keys.map(|k| self.hint(k)).collect())
                    }
                    None => return base,
                }
            }
            "generic_name" => {
                let base = self.generic_name(node);
                let keys = children(node).into_iter().filter(|n| n.kind() == "type_argument_list").flat_map(children);
                Index(Box::new(base), keys.map(|k| self.hint(k)).collect())
            }
            "nullable_type" | "ref_type" | "scoped_type" => {
                return node.child_by_field_name("type").or_else(|| children(node).first().copied()).map(|t| self.hint(t)).unwrap_or(self.plain(node));
            }
            "array_type" => {
                let inner = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("Array", line)), vec![inner])
            }
            "tuple_type" => Tuple(children(node).into_iter().filter_map(|e| e.child_by_field_name("type").or_else(|| children(e).first().copied())).map(|t| self.hint(t)).collect()),
            _ => Plain,
        };
        Expr { line, kind }
    }
}

/// LINQ and list methods that give a list of the same things
pub fn keeps_items(name: &str) -> bool {
    matches!(
        name,
        "Where" | "OrderBy" | "OrderByDescending" | "ThenBy" | "ThenByDescending" | "Take" | "Skip" | "TakeLast"
            | "SkipLast" | "TakeWhile" | "SkipWhile" | "Distinct" | "DistinctBy" | "Reverse" | "ToList" | "ToArray"
            | "AsEnumerable" | "AsQueryable" | "ToHashSet" | "Concat" | "Union" | "UnionBy" | "Intersect"
            | "IntersectBy" | "Except" | "ExceptBy" | "Append" | "Prepend" | "AsNoTracking" | "AsTracking" | "Include"
            | "ThenInclude" | "ToListAsync" | "ToArrayAsync" | "AsReadOnly" | "OfType" | "Cast" | "AsSplitQuery"
            | "IgnoreQueryFilters" | "FindAll" | "GetRange"
    )
}

/// LINQ and list methods that give one of the things, or that call a function with each one
pub fn gives_item(name: &str) -> bool {
    matches!(
        name,
        "First" | "FirstOrDefault" | "Single" | "SingleOrDefault" | "Last" | "LastOrDefault" | "ElementAt"
            | "ElementAtOrDefault" | "Find" | "FindLast" | "Min" | "Max" | "MinBy" | "MaxBy" | "FirstAsync"
            | "FirstOrDefaultAsync" | "SingleAsync" | "SingleOrDefaultAsync" | "LastOrDefaultAsync" | "FindAsync"
    )
}

/// LINQ and list methods whose function argument gets each thing of the list
pub fn passes_items(name: &str) -> bool {
    keeps_items(name)
        || gives_item(name)
        || matches!(
            name,
            "Select" | "SelectMany" | "Any" | "All" | "Count" | "Sum" | "Average" | "GroupBy" | "ToDictionary"
                | "ToLookup" | "ForEach" | "Aggregate" | "AnyAsync" | "AllAsync" | "CountAsync" | "SumAsync"
                | "Exists" | "TrueForAll" | "RemoveAll" | "LongCount" | "Zip" | "Join" | "GroupJoin"
        )
}

/// Generic methods of .NET that give an object of their type argument, as
/// `provider.GetRequiredService<IMediator>()`
fn gives_type_argument(name: &str) -> bool {
    matches!(
        name,
        "GetRequiredService" | "GetService" | "GetRequiredKeyedService" | "GetKeyedService" | "Resolve"
            | "CreateInstance" | "Deserialize" | "DeserializeAsync" | "DeserializeObject" | "Get" | "GetValue"
            | "ReadFromJsonAsync" | "GetFromJsonAsync" | "For" | "Fake" | "GetInstance" | "Create" | "Instance"
            | "ReadAsAsync" | "GetRequiredSection"
    )
}

/// Classes from .NET that hold many values
pub fn is_collection(name: &str) -> bool {
    matches!(
        name,
        "List" | "IList" | "IEnumerable" | "ICollection" | "IReadOnlyList" | "IReadOnlyCollection" | "HashSet" | "ISet"
            | "IReadOnlySet" | "IQueryable" | "IAsyncEnumerable" | "IOrderedEnumerable" | "IOrderedQueryable"
            | "ImmutableArray" | "ImmutableList" | "ImmutableHashSet" | "Queue" | "Stack" | "LinkedList" | "SortedSet"
            | "ConcurrentBag" | "ConcurrentQueue" | "BlockingCollection" | "Collection" | "ReadOnlyCollection"
            | "ObservableCollection" | "Array" | "Span" | "ReadOnlySpan" | "Memory" | "ReadOnlyMemory"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ok(source: &str) -> Module {
        let module = read(source).unwrap();
        assert!(!module.has_errors, "{source}");
        module
    }

    fn classes(body: &[Stmt]) -> Vec<&Class> {
        body.iter().filter_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).collect()
    }

    fn functions(body: &[Stmt]) -> Vec<&Function> {
        body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f) } else { None }).collect()
    }

    #[test]
    fn namespaces_and_usings() {
        let m = read_ok(
            "using A.B;\nusing static A.Guard;\nusing Ship = A.Boats.Ship;\nnamespace Port.Docks;\npublic class Berth {}\n",
        );
        let froms: Vec<(String, bool)> = m
            .body
            .iter()
            .filter_map(|s| if let Stmt::From { dotted, all, .. } = s { Some((dotted.clone(), *all)) } else { None })
            .collect();
        assert_eq!(
            froms,
            [
                ("Port.Docks".to_string(), true),
                ("Port".into(), true),
                ("A.B".into(), true),
                ("A\u{0}Guard".into(), true),
                ("A.Boats".into(), false),
            ]
        );
        assert_eq!(m.spaces, [("Berth".to_string(), "Port.Docks".to_string(), 0)]);
        assert_eq!(m.exports, Some(["Berth".to_string()].into()));
    }

    #[test]
    fn classes_methods_and_properties() {
        let m = read_ok(
            "namespace N {\n  [Serializable]\n  public class Ship : Boat, ISail {\n    private readonly IRepo _repo;\n    public int Size { get; set; } = 3;\n    public string Name => _repo.Name;\n    public Ship(IRepo repo) : base(repo) { _repo = repo; }\n    public static Ship Make() => new Ship(null);\n    public async Task<Ship> SailAsync() { return await _repo.GetAsync(); }\n  }\n  public static class Ext { public static void Go(this Ship s, int n) {} }\n  public record Point(int X, int Y);\n  public enum Color { Red, Green = 2 }\n}\n",
        );
        let all = classes(&m.body);
        let ship = all[0];
        assert_eq!(ship.name, "Ship");
        assert_eq!(ship.bases.len(), 2);
        assert_eq!(ship.decorators.len(), 1);
        let methods = functions(&ship.body);
        let names: Vec<&str> = methods.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Name", "constructor", "Make", "SailAsync"]);
        assert!(methods[0].decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "property")));
        assert!(methods[2].decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "classmethod")));
        assert_eq!(methods[1].params[0].name, "this");
        assert!(matches!(&methods[1].body[0], Stmt::Expr(Expr { kind: ExprKind::Call(..), .. })));
        let go = functions(&all[1].body)[0];
        assert_eq!(go.params[0].name, "s");
        assert!(go.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "extension")));
        let point = functions(&all[2].body);
        assert_eq!(point[0].name, "constructor");
        assert_eq!(point[0].params.len(), 3);
        assert_eq!(all[3].body.len(), 2);
    }

    #[test]
    fn statements_and_expressions() {
        let m = read_ok(
            "class A {\n  void F(object x) {\n    var items = repo.List().Where(i => i.Ok).ToList();\n    foreach (Ship s in items) { s.Go(); }\n    if (x is Boat b && b.Big) { b.Sail(); }\n    var o = new Order { Id = 1 };\n    o?.Lines.Add($\"/a/{o.Id}\");\n    var q = from i in items where i.Ok select i.Id;\n    using var scope = Make<Scope>();\n    try { G(); } catch (IOException e) { throw new Fail(e); } finally { H(); }\n  }\n}\n",
        );
        let f = functions(&classes(&m.body)[0].body)[0];
        assert!(matches!(f.body[1], Stmt::For { .. }));
        assert!(matches!(f.body[2], Stmt::If { .. }));
        let Stmt::Assign { value: Some(Expr { kind: ExprKind::Cast(..), .. }), .. } = &f.body[3] else { panic!("{:?}", f.body[3]) };
        let Stmt::Expr(Expr { kind: ExprKind::Call(callee, args), .. }) = &f.body[4] else { panic!("{:?}", f.body[4]) };
        assert!(matches!(&callee.kind, ExprKind::Attr(_, n) if n == "Add"));
        assert!(matches!(&args[0].value.kind, ExprKind::Format(_)));
        assert!(matches!(f.body[7], Stmt::Try { .. }));
    }
}

#[cfg(test)]
mod print {
    /// Prints the facts of a file: `CS_FILE=x.cs`
    #[test]
    #[ignore]
    fn print_facts() {
        let source = std::fs::read_to_string(std::env::var("CS_FILE").unwrap()).unwrap();
        println!("{:#?}", super::read(&source).unwrap().body);
    }
}
