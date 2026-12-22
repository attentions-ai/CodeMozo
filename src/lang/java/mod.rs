//! Reads Java with tree-sitter, into the same facts as Python.
//!
//! The linker finds Java code the way it finds C#: by namespace, here a package.
//! - `import a.b.*;` is `from a.b import *`, and `import a.b.Ship;` is `from a.b import Ship`. A
//!   file also sees its own package, first. `import a.b.Outer.Inner;` and `import static a.b.C.m;`
//!   import from the class, written `a.b\0Outer`.
//! - a method gets `this` as its first parameter, as Python's `self`; a static method is marked
//!   `classmethod`;
//! - `new Ship()` is a call of the class, and its constructor is named `constructor`; `super(x)`
//!   is `super().constructor(x)`;
//! - an anonymous class is a class of its own, written before the statement that makes it;
//! - a record has a constructor and a method for each of its parts.
//!
//! It reads Salesforce Apex too, which is Java with no packages: every class of an org can be
//! used by its name. A trigger is a function, a property with code is a `property`, and a query
//! uses only the values bound into it. Apex ignores case, so each name is written the way the code
//! declares it.

use crate::facts::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, Parser};
use super::{Spec, ends, one};

pub static SPEC: Spec = Spec {
    name: "Java",
    claims: |name| name.ends_with(".java"),
    read: |source, _| one(read(source)),
    // A file's imports count in that file only.
    hides: |_, outside| outside,
    spaces: true,
    members_bare: true,
    fields_apart: true,
    methods_apart: true,
    declares: true,
    java_types: true,
    jvm: true,
    methods: Some(method),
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
    setting_annotations: &["Value"],
    settings_classes: &["ConfigurationProperties"],
    ..Spec::DEFAULT
};

/// Salesforce Apex, which this reader reads too
pub static APEX: Spec = Spec {
    name: "Apex",
    claims: |name| ends(name, &[".cls", ".trigger"]),
    // A `.cls` file of LaTeX
    skip: |_, file| !is_apex(file),
    read: |source, cx| one(read_apex(source, cx.apex)),
    hides: |_, outside| outside,
    spaces: true,
    members_bare: true,
    methods_apart: true,
    declares: true,
    java_types: true,
    methods: Some(method),
    ..Spec::DEFAULT
};

/// Apex, and not a `.cls` file of LaTeX, which starts with `\` or `%`
pub fn is_apex(path: &std::path::Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("trigger") => true,
        Some("cls") => {
            let Ok(bytes) = std::fs::read(path) else { return false };
            let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
            let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
            !lines.next().is_some_and(|l| l.starts_with('\\') || l.starts_with('%'))
        }
        _ => false,
    }
}


pub fn read(source: &str) -> Result<Module> {
    read_as(source, None)
}

/// Apex, with the spellings that [`apex_spellings`] found in all the code read
pub fn read_apex(source: &str, spellings: &Spellings) -> Result<Module> {
    read_as(source, Some(spellings))
}

/// How Apex code declares its names. A name written the way some declaration writes it stays as
/// it is; another is written as the declaration it most likely means, by where it stands.
#[derive(Default)]
pub struct Spellings {
    classes: HashMap<String, String>,
    methods: HashMap<String, String>,
    fields: HashMap<String, String>,
    exact: HashSet<String>,
}

impl Spellings {
    /// The same text for the same spellings, whatever order they were found in. A file's facts
    /// are kept until this changes.
    pub fn fingerprint(&self) -> String {
        use std::collections::{BTreeMap, BTreeSet};
        fn sorted(names: &HashMap<String, String>) -> BTreeMap<&String, &String> {
            names.iter().collect()
        }
        let exact: BTreeSet<&String> = self.exact.iter().collect();
        format!("{:?} {:?} {:?} {exact:?}", sorted(&self.classes), sorted(&self.methods), sorted(&self.fields))
    }
}

/// The classes of Apex itself, written as Salesforce writes them: no name in the code changes them.
const APEX_TYPES: &[&str] = &[
    "List", "Map", "Set", "String", "Integer", "Long", "Decimal", "Double", "Boolean", "Date", "Datetime", "Time", "Id",
    "Blob", "Object", "SObject", "System", "Database", "Schema", "Test", "Assert", "Math", "JSON", "Type", "Exception",
    "Limits", "UserInfo", "Trigger", "ApexPages", "Messaging", "Http", "HttpRequest", "HttpResponse", "Iterable", "Iterator",
    "Comparable", "Queueable", "Schedulable", "Callable", "Url", "Label",
];

/// How the classes, methods and fields of all the code are declared, the first one of each name
pub fn apex_spellings(sources: &[String]) -> Spellings {
    let mut out = Spellings::default();
    for t in APEX_TYPES {
        out.classes.insert(t.to_lowercase(), t.to_string());
        out.exact.insert(t.to_string());
    }
    let mut parser = Parser::new();
    if parser.set_language(&tree_sitter_sfapex::apex::LANGUAGE.into()).is_err() {
        return out;
    }
    for source in sources {
        let Some(tree) = parser.parse(source, None) else { continue };
        let mut todo = vec![tree.root_node()];
        while let Some(node) = todo.pop() {
            let map = match node.kind() {
                "class_declaration" | "interface_declaration" | "enum_declaration" | "trigger_declaration" => Some(&mut out.classes),
                "method_declaration" => Some(&mut out.methods),
                "enum_constant" => Some(&mut out.fields),
                "variable_declarator" if node.parent().is_some_and(|p| p.kind() == "field_declaration") => Some(&mut out.fields),
                _ => None,
            };
            if let Some(map) = map
                && let Some(name) = node.child_by_field_name("name")
            {
                let text = &source[name.byte_range()];
                map.entry(text.to_lowercase()).or_insert_with(|| text.to_string());
                out.exact.insert(text.to_string());
            }
            let mut cursor = node.walk();
            todo.extend(node.named_children(&mut cursor));
        }
    }
    out
}

/// The names that a file's functions declare, as they are written
fn local_spellings(root: Node, source: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut todo = vec![root];
    while let Some(node) = todo.pop() {
        let declares = match node.kind() {
            "formal_parameter" | "enhanced_for_statement" | "catch_formal_parameter" => true,
            "variable_declarator" => node.parent().is_some_and(|p| p.kind() == "local_variable_declaration"),
            _ => false,
        };
        if declares && let Some(name) = node.child_by_field_name("name") {
            let text = &source[name.byte_range()];
            out.entry(text.to_lowercase()).or_insert_with(|| text.to_string());
        }
        let mut cursor = node.walk();
        todo.extend(node.named_children(&mut cursor));
    }
    out
}

fn read_as(source: &str, spellings: Option<&Spellings>) -> Result<Module> {
    let mut parser = Parser::new();
    match spellings {
        Some(_) => parser.set_language(&tree_sitter_sfapex::apex::LANGUAGE.into())?,
        None => parser.set_language(&tree_sitter_java::LANGUAGE.into())?,
    }
    let tree = parser.parse(source, None).context("tree-sitter gave no tree")?;
    let root = tree.root_node();
    let apex = spellings.map(|global| Apex { global, local: local_spellings(root, source) });
    let reader = Reader { source, generics: RefCell::default(), anonymous: RefCell::default(), apex };
    let mut package = String::new();
    let mut package_line = 1;
    let mut imports = Vec::new();
    let mut types = Vec::new();
    let mut spaces = Vec::new();
    for child in children(root) {
        match child.kind() {
            "package_declaration" => {
                if let Some(name) = children(child).into_iter().find(|n| matches!(n.kind(), "scoped_identifier" | "identifier")) {
                    package = reader.dotted(name);
                    package_line = reader.line(child);
                }
            }
            "import_declaration" => imports.extend(reader.import(child)),
            "trigger_declaration" => types.extend(reader.trigger(child).map(Stmt::Function)),
            kind if is_type(kind) => {
                if let Some(class) = reader.type_declaration(child) {
                    spaces.push((class.name.clone(), package.clone(), 0));
                    types.extend(reader.anonymous.take());
                    types.push(Stmt::Class(class));
                }
            }
            _ => {}
        }
    }
    let mut body = Vec::new();
    // The classes of the file's own package come first: they hide those of an `import *`.
    body.push(Stmt::From { dotted: package, up: 0, names: Vec::new(), all: true, line: package_line });
    body.extend(imports);
    body.extend(types);
    let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
    Ok(Module {
        doc: None,
        body,
        lines: source.lines().count() as Line,
        has_errors: root.has_error(),
        exports: Some(exports),
        spaces,
        shared: Vec::new(),
        package: None,
        ..Module::default()
    })
}

struct Reader<'s> {
    source: &'s str,
    /// The type parameters of the classes and methods being read, as `T`: they name no type.
    generics: RefCell<Vec<String>>,
    /// Anonymous classes, written before the statement that makes them
    anonymous: RefCell<Vec<Stmt>>,
    /// Set when the code is Apex
    apex: Option<Apex<'s>>,
}

/// How Apex names are written: by all the code, and by the functions of this file
struct Apex<'s> {
    global: &'s Spellings,
    local: HashMap<String, String>,
}

impl Apex<'_> {
    /// How a name is written where it is declared: a type as a class, a method as a method, and
    /// any other name as a variable of the file first
    fn spelling(&self, node: Node, text: &str) -> Option<&String> {
        let g = self.global;
        if g.exact.contains(text) || self.local.values().any(|v| v == text) {
            return None;
        }
        let parent = node.parent();
        let is_field = |field: &str| parent.and_then(|p| p.child_by_field_name(field)) == Some(node);
        let order: &[&HashMap<String, String>] = match (node.kind(), parent.map(|p| p.kind())) {
            ("type_identifier", _) => &[&g.classes],
            ("identifier", Some("method_invocation" | "method_declaration")) if is_field("name") => &[&g.methods],
            ("identifier", Some("field_access")) if is_field("field") => &[&g.fields, &g.classes],
            _ => &[&self.local, &g.fields, &g.classes, &g.methods],
        };
        let lower = text.to_lowercase();
        order.iter().find_map(|map| map.get(&lower))
    }
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|n| !matches!(n.kind(), "line_comment" | "block_comment")).collect()
}

/// Whether a statement is `super(...)` or `this(...)`, as read into `super().constructor(...)`
/// and `this.constructor(...)`
fn calls_constructor(stmt: &Stmt) -> bool {
    let Stmt::Expr(Expr { kind: ExprKind::Call(callee, _), .. }) = stmt else { return false };
    matches!(&callee.kind, ExprKind::Attr(_, name) if name == "constructor")
}

/// Whether a child of the node, words such as `new` included, is one that `test` accepts
fn has_word(node: Node, test: impl Fn(Node) -> bool) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(test)
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line) -> Param {
    Param { name: "this".into(), line, hint: None, default: None, spread: false }
}

fn is_type(kind: &str) -> bool {
    matches!(kind, "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration" | "annotation_type_declaration")
}

impl<'s> Reader<'s> {
    fn text(&self, node: Node) -> String {
        let text = &self.source[node.byte_range()];
        if let Some(apex) = &self.apex
            && matches!(node.kind(), "identifier" | "type_identifier")
            && let Some(written) = apex.spelling(node, text)
        {
            return written.clone();
        }
        text.to_string()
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

    fn dotted(&self, node: Node) -> String {
        self.text(node).chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Whether a modifier such as `static` is written on a declaration
    fn has_modifier(&self, node: Node, word: &str) -> bool {
        children(node).into_iter().filter(|n| n.kind() == "modifiers").any(|m| has_word(m, |c| self.text(c).eq_ignore_ascii_case(word)))
    }

    /// Apex: `trigger ShipTrigger on Ship__c (before insert) { ... }`, a function of its own
    fn trigger(&self, node: Node) -> Option<Function> {
        let name = node.child_by_field_name("name")?;
        let mut body = Vec::new();
        if let Some(object) = node.child_by_field_name("object") {
            body.push(Stmt::Expr(Expr { line: self.line(object), kind: ExprKind::Other(vec![self.hint(object)]) }));
        }
        for b in node.child_by_field_name("body").map(children).unwrap_or_default() {
            body.extend(self.block(b));
        }
        Some(Function {
            name: self.text(name),
            line: self.line(name),
            end: self.end(node),
            params: Vec::new(),
            returns: None,
            decorators: Vec::new(),
            body,
            doc: None,
        })
    }

    /// Apex: `String name { get { return x; } set; }`, a field, and a property when it runs code
    fn property(&self, m: Node, accessors: Node, body: &mut Vec<Stmt>) {
        let mut out = Vec::new();
        self.variables(m, &mut out);
        body.extend(out);
        let Some(name) = m.child_by_field_name("declarator").and_then(|d| d.child_by_field_name("name")) else { return };
        let line = self.line(name);
        let hint = m.child_by_field_name("type").map(|t| self.hint(t));
        let mut code = Vec::new();
        for a in children(accessors) {
            let Some(block) = children(a).into_iter().find(|n| n.kind() == "block") else { continue };
            // A setter gets the new value as `value`.
            if has_word(a, |c| self.text(c).eq_ignore_ascii_case("set")) {
                code.push(Stmt::Assign { targets: vec![name_expr("value", self.line(a))], hint: hint.clone(), value: None });
            }
            code.extend(self.block(block));
        }
        if code.is_empty() {
            return;
        }
        let mut decorators = self.annotations(m);
        decorators.push(name_expr("property", line));
        body.push(Stmt::Function(Function {
            name: self.text(name),
            line,
            end: self.end(m),
            params: vec![this_param(line)],
            returns: hint,
            decorators,
            body: code,
            doc: None,
        }));
    }

    /// The values bound into an Apex query, as `:name` in `[SELECT Id FROM Ship WHERE Name = :name]`
    fn bound(&self, node: Node, out: &mut Vec<Expr>) {
        for c in children(node) {
            match c.kind() {
                "bound_apex_expression" => out.extend(children(c).into_iter().map(|e| self.expr(e))),
                _ => self.bound(c, out),
            }
        }
    }

    // ---------- imports ----------

    /// `import a.b.C;`, `import a.b.*;`, `import a.b.Outer.Inner;`, `import static a.b.C.m;`
    fn import(&self, node: Node) -> Option<Stmt> {
        let line = self.line(node);
        let path = children(node).into_iter().find(|n| matches!(n.kind(), "scoped_identifier" | "identifier"))?;
        let all = children(node).into_iter().any(|n| n.kind() == "asterisk");
        let dotted = self.dotted(path);
        let parts: Vec<&str> = dotted.split('.').collect();
        // A package is written in lower case and a class in upper case: `a.b` and `Outer.Inner`.
        let class_at = parts.iter().position(|p| p.starts_with(char::is_uppercase));
        let (space, rest) = match class_at {
            Some(at) => (parts[..at].join("."), parts[at..].to_vec()),
            None if all => (dotted.clone(), Vec::new()),
            None => (parts[..parts.len() - 1].join("."), parts[parts.len() - 1..].to_vec()),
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
        let imported = Imported { name: name.to_string(), known_as: name.to_string(), line };
        Some(Stmt::From { dotted, up: 0, names: vec![imported], all: false, line })
    }

    // ---------- types ----------

    /// Annotations are uses of their types: `@Test` is a use of `Test`.
    fn annotations(&self, node: Node) -> Vec<Expr> {
        let mut out = Vec::new();
        for m in children(node).into_iter().filter(|n| n.kind() == "modifiers") {
            for a in children(m).into_iter().filter(|n| matches!(n.kind(), "annotation" | "marker_annotation")) {
                out.push(self.annotation(a));
            }
        }
        out
    }

    fn annotation(&self, a: Node) -> Expr {
        let line = self.line(a);
        let mut parts = Vec::new();
        if let Some(name) = a.child_by_field_name("name") {
            parts.push(self.hint(name));
        }
        if let Some(args) = a.child_by_field_name("arguments") {
            for arg in children(args) {
                match arg.kind() {
                    "element_value_pair" => {
                        let value = arg.child_by_field_name("value").map(|v| self.element_value(v));
                        let key = arg.child_by_field_name("key").map(|k| self.text(k));
                        parts.extend(value.map(|value| named_part(Arg { name: key, spread: false, value })));
                    }
                    _ => parts.push(self.element_value(arg)),
                }
            }
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    fn element_value(&self, node: Node) -> Expr {
        match node.kind() {
            "annotation" | "marker_annotation" => self.annotation(node),
            "element_value_array_initializer" => {
                Expr { line: self.line(node), kind: ExprKind::List(children(node).into_iter().map(|v| self.element_value(v)).collect()) }
            }
            _ => self.expr(node),
        }
    }

    /// The names in `<T, U>` of a class or a method
    fn type_params(&self, node: Node) -> Vec<String> {
        node.child_by_field_name("type_parameters")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.kind() == "type_parameter")
            .filter_map(|p| children(p).into_iter().find(|n| matches!(n.kind(), "type_identifier" | "identifier")))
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
        let decorators = self.annotations(node);
        let mut bases = Vec::new();
        for part in children(node) {
            match part.kind() {
                "superclass" => {
                    for t in children(part) {
                        bases.push(Arg { name: None, spread: false, value: self.hint(t) });
                    }
                }
                "super_interfaces" | "extends_interfaces" => {
                    for list in children(part) {
                        for t in children(list) {
                            bases.push(Arg { name: None, spread: false, value: self.hint(t) });
                        }
                    }
                }
                _ => {}
            }
        }
        let mut body = Vec::new();
        // A record: a constructor, and a method for each of its parts
        if node.kind() == "record_declaration"
            && let Some(list) = node.child_by_field_name("parameters")
        {
            let mut params = vec![this_param(at)];
            for p in children(list).into_iter().filter(|n| matches!(n.kind(), "formal_parameter" | "spread_parameter")) {
                if let Some(param) = self.param(p, &mut body) {
                    body.push(Stmt::Function(Function {
                        name: param.name.clone(),
                        line: param.line,
                        end: param.line,
                        params: vec![this_param(param.line)],
                        returns: param.hint.clone(),
                        decorators: Vec::new(),
                        body: Vec::new(),
                        doc: None,
                    }));
                    params.push(param);
                }
            }
            // A compact constructor is the body of this one.
            let compact = node
                .child_by_field_name("body")
                .map(children)
                .unwrap_or_default()
                .into_iter()
                .find(|n| n.kind() == "compact_constructor_declaration");
            let code = compact.and_then(|c| c.child_by_field_name("body")).map(|b| self.block(b)).unwrap_or_default();
            body.push(Stmt::Function(Function {
                name: "constructor".into(),
                line: at,
                end: compact.map_or(at, |c| self.end(c)),
                params,
                returns: None,
                decorators: Vec::new(),
                body: code,
                doc: None,
            }));
        }
        if let Some(members) = node.child_by_field_name("body") {
            for m in children(members) {
                match m.kind() {
                    "enum_constant" => {
                        let Some(n) = m.child_by_field_name("name") else { continue };
                        let line = self.line(n);
                        for e in self.annotations(m) {
                            body.push(Stmt::Expr(e));
                        }
                        let args = m.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                        let made = match self.apex {
                            // Apex makes no object for a constant.
                            Some(_) => Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(Vec::new()) }), Box::new(name_expr(&name, line))) },
                            None => Expr { line, kind: ExprKind::Call(Box::new(name_expr(&name, line)), args) },
                        };
                        // A constant with a body is an object of a class of its own.
                        if let Some(own) = m.child_by_field_name("body") {
                            let class = self.class_body_class(&format!("{name}${}", self.text(n)), name_expr(&name, line), own, line);
                            body.push(Stmt::Class(class));
                        }
                        body.push(Stmt::Assign { targets: vec![name_expr(&self.text(n), line)], hint: None, value: Some(made) });
                    }
                    "enum_body_declarations" => {
                        for d in children(m) {
                            self.member(d, &mut body);
                        }
                    }
                    "compact_constructor_declaration" => {}
                    _ => self.member(m, &mut body),
                }
            }
        }
        // Java calls the constructor of the parent class when a constructor calls no other, and
        // gives a class with no constructor one that does that.
        if node.kind() == "class_declaration" && children(node).iter().any(|p| p.kind() == "superclass") {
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
                // An anonymous class in the arguments of `super(...)` comes before it.
                if !f.body.iter().find(|s| !matches!(s, Stmt::Class(_))).is_some_and(calls_constructor) {
                    f.body.insert(0, calls_parent(f.line));
                }
            }
            if !found {
                body.push(Stmt::Function(Function {
                    name: "constructor".into(),
                    line: at,
                    end: at,
                    params: vec![this_param(at)],
                    returns: None,
                    decorators: Vec::new(),
                    body: vec![calls_parent(at)],
                    doc: None,
                }));
            }
        }
        Some(Class { name, line: at, end: self.end(node), bases, decorators, body, doc: None })
    }

    /// The class of an anonymous `new Base() { ... }` or of an enum constant with a body
    fn class_body_class(&self, name: &str, base: Expr, body_node: Node, line: Line) -> Class {
        let mut body = Vec::new();
        for m in children(body_node) {
            self.member(m, &mut body);
        }
        let bases = vec![Arg { name: None, spread: false, value: base }];
        Class { name: name.to_string(), line, end: self.end(body_node), bases, decorators: Vec::new(), body, doc: None }
    }

    fn member(&self, m: Node, body: &mut Vec<Stmt>) {
        let is_static = self.has_modifier(m, "static");
        match m.kind() {
            kind if is_type(kind) => {
                if let Some(class) = self.type_declaration(m) {
                    body.extend(self.anonymous.take());
                    body.push(Stmt::Class(class));
                }
            }
            "field_declaration" if let Some(accessors) = children(m).into_iter().find(|n| n.kind() == "accessor_list") => {
                for e in self.annotations(m) {
                    body.push(Stmt::Expr(e));
                }
                self.property(m, accessors, body);
            }
            "field_declaration" | "constant_declaration" => {
                for e in self.annotations(m) {
                    body.push(Stmt::Expr(e));
                }
                let mut out = Vec::new();
                self.variables(m, &mut out);
                body.extend(self.anonymous.take());
                body.extend(out);
            }
            "method_declaration" | "annotation_type_element_declaration" => {
                let name = m.child_by_field_name("name").map(|n| self.text(n)).unwrap_or_default();
                let f = self.method(m, name, is_static);
                body.extend(self.anonymous.take());
                body.push(Stmt::Function(f));
            }
            "constructor_declaration" => {
                let f = self.method(m, "constructor".into(), false);
                body.extend(self.anonymous.take());
                body.push(Stmt::Function(f));
            }
            "static_initializer" | "block" => {
                let code = children(m).into_iter().flat_map(|b| self.block(b)).collect::<Vec<_>>();
                let code = if m.kind() == "block" { self.block(m) } else { code };
                let line = self.line(m);
                let params = if m.kind() == "block" { vec![this_param(line)] } else { Vec::new() };
                let decorators = if m.kind() == "block" { Vec::new() } else { vec![name_expr("classmethod", line)] };
                body.extend(self.anonymous.take());
                body.push(Stmt::Function(Function {
                    name: "initializer".into(),
                    line,
                    end: self.end(m),
                    params,
                    returns: None,
                    decorators,
                    body: code,
                    doc: None,
                }));
            }
            _ => {}
        }
    }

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
        let mut decorators = self.annotations(node);
        let mut params = Vec::new();
        let mut first = Vec::new();
        params.push(this_param(at));
        if is_static {
            decorators.push(name_expr("classmethod", at));
        }
        if let Some(list) = node.child_by_field_name("parameters") {
            for p in children(list).into_iter().filter(|n| matches!(n.kind(), "formal_parameter" | "spread_parameter")) {
                params.extend(self.param(p, &mut first));
            }
        }
        // `throws X` is a use of `X`.
        for t in children(node).into_iter().filter(|n| n.kind() == "throws") {
            for x in children(t) {
                first.push(Stmt::Expr(Expr { line: self.line(x), kind: ExprKind::Other(vec![self.hint(x)]) }));
            }
        }
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body") {
            body.extend(self.block(b));
        }
        if let Some(value) = node.child_by_field_name("value") {
            body.push(Stmt::Expr(self.element_value(value)));
        }
        Function {
            name,
            line: at,
            end: self.end(node),
            params,
            returns: node.child_by_field_name("type").map(|t| self.hint(t)),
            decorators,
            body,
            doc: None,
        }
    }

    /// One parameter. Its annotations are uses, at the start of the body.
    fn param(&self, node: Node, first: &mut Vec<Stmt>) -> Option<Param> {
        for e in self.annotations(node) {
            first.push(Stmt::Expr(e));
        }
        let spread = node.kind() == "spread_parameter";
        let name = match spread {
            true => children(node).into_iter().find(|n| n.kind() == "variable_declarator").and_then(|d| d.child_by_field_name("name")),
            false => node.child_by_field_name("name"),
        }?;
        let ty = node.child_by_field_name("type").or_else(|| children(node).into_iter().find(|n| n.kind() != "modifiers" && n.kind() != "variable_declarator"));
        let hint = ty.map(|t| self.hint(t));
        // `String... rest` is an array of strings.
        let hint = match (spread, hint) {
            (true, Some(h)) => Some(Expr { line: h.line, kind: ExprKind::Index(Box::new(name_expr("Array", h.line)), vec![h]) }),
            (_, h) => h,
        };
        Some(Param { name: self.text(name), line: self.line(name), hint, default: None, spread })
    }

    // ---------- statements ----------

    fn block(&self, node: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        match node.kind() {
            "block" | "constructor_body" | "switch_block_statement_group" => {
                for child in children(node) {
                    self.statement(child, &mut out);
                }
            }
            _ => self.statement(node, &mut out),
        }
        out
    }

    fn field_block(&self, node: Node, name: &str) -> Vec<Stmt> {
        node.child_by_field_name(name).map(|b| self.block(b)).unwrap_or_default()
    }

    /// `Ship a = x, b;` of a field or a local
    fn variables(&self, declaration: Node, out: &mut Vec<Stmt>) {
        let ty = declaration.child_by_field_name("type");
        // `var x = value` is marked as Go marks `:=`: the name is declared here.
        let hint = ty.map(|t| if self.text(t) == "var" { name_expr(crate::lang::golang::DECLARES, self.line(t)) } else { self.hint(t) });
        let mut cursor = declaration.walk();
        let declarators: Vec<Node> = declaration.children_by_field_name("declarator", &mut cursor).collect();
        for d in declarators {
            let Some(name) = d.child_by_field_name("name") else { continue };
            let value = d.child_by_field_name("value").map(|v| self.expr(v));
            let target = name_expr(&self.text(name), self.line(name));
            out.push(Stmt::Assign { targets: vec![target], hint: hint.clone(), value });
        }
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
            "block" => out.extend(self.block(node)),
            "local_variable_declaration" => self.variables(node, out),
            "expression_statement" => {
                for e in children(node) {
                    self.expression_statement(e, out);
                }
            }
            "explicit_constructor_invocation" => {
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                let callee = match node.child_by_field_name("constructor").map(|c| c.kind()) {
                    Some("super") => {
                        let base = Expr { line, kind: ExprKind::Call(Box::new(name_expr("super", line)), Vec::new()) };
                        Expr { line, kind: ExprKind::Attr(Box::new(base), "constructor".into()) }
                    }
                    _ => Expr { line, kind: ExprKind::Attr(Box::new(name_expr("this", line)), "constructor".into()) },
                };
                out.push(Stmt::Expr(Expr { line, kind: ExprKind::Call(Box::new(callee), args) }));
            }
            "return_statement" => out.push(Stmt::Return(children(node).first().map(|e| self.expr(*e)), line)),
            "throw_statement" => out.push(Stmt::Raise(children(node).into_iter().map(|e| self.expr(e)).collect())),
            "yield_statement" => {
                for e in children(node) {
                    out.push(Stmt::Expr(self.expr(e)));
                }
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
                let mut cursor = node.walk();
                let inits: Vec<Node> = node.children_by_field_name("init", &mut cursor).collect();
                for init in inits {
                    match init.kind() {
                        "local_variable_declaration" => self.variables(init, out),
                        _ => self.expression_statement(init, out),
                    }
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
            "enhanced_for_statement" => {
                let target = node.child_by_field_name("name").map(|n| name_expr(&self.text(n), self.line(n))).unwrap_or(self.plain(node));
                let hint = node.child_by_field_name("type").filter(|t| self.text(*t) != "var").map(|t| self.hint(t));
                let mut body = Vec::new();
                if let Some(hint) = hint {
                    body.push(Stmt::Assign { targets: vec![target.clone()], hint: Some(hint), value: None });
                }
                body.extend(self.field_block(node, "body"));
                out.push(Stmt::For {
                    target,
                    over: node.child_by_field_name("value").map(|r| self.expr(r)).unwrap_or(self.plain(node)),
                    body,
                    other: Vec::new(),
                });
            }
            "try_statement" | "try_with_resources_statement" => {
                let mut body = Vec::new();
                if let Some(resources) = node.child_by_field_name("resources") {
                    for r in children(resources) {
                        match (r.child_by_field_name("name"), r.child_by_field_name("value")) {
                            (Some(name), value) => {
                                let hint = r.child_by_field_name("type").map(|t| match self.text(t) == "var" {
                                    true => name_expr(crate::lang::golang::DECLARES, self.line(t)),
                                    false => self.hint(t),
                                });
                                let value = value.map(|v| self.expr(v));
                                body.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), self.line(name))], hint, value });
                            }
                            _ => {
                                for e in children(r) {
                                    body.push(Stmt::Expr(self.expr(e)));
                                }
                            }
                        }
                    }
                }
                body.extend(self.field_block(node, "body"));
                let mut catches = Vec::new();
                let mut last = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "catch_clause" => {
                            let declaration = children(c).into_iter().find(|n| n.kind() == "catch_formal_parameter");
                            let types: Vec<Expr> = declaration
                                .and_then(|d| children(d).into_iter().find(|n| n.kind() == "catch_type"))
                                .map(children)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|t| self.hint(t))
                                .collect();
                            let error = match <[Expr; 1]>::try_from(types) {
                                Ok([one]) => Some(one),
                                Err(many) if many.is_empty() => None,
                                Err(many) => Some(Expr { line: self.line(c), kind: ExprKind::Tuple(many) }),
                            };
                            let known_as = declaration.and_then(|d| d.child_by_field_name("name")).map(|n| self.text(n));
                            catches.push(Catch { error, known_as, body: self.field_block(c, "body") });
                        }
                        "finally_clause" => {
                            for b in children(c) {
                                last.extend(self.block(b));
                            }
                        }
                        _ => {}
                    }
                }
                out.push(Stmt::Try { body, catches, other: Vec::new(), last });
            }
            "switch_expression" | "switch_statement" => out.push(Stmt::Expr(self.switch(node))),
            "synchronized_statement" => {
                for c in children(node) {
                    match c.kind() {
                        "block" => out.extend(self.block(c)),
                        _ => out.push(Stmt::Expr(self.expr(c))),
                    }
                }
            }
            "labeled_statement" => {
                for c in children(node).into_iter().filter(|n| n.kind() != "identifier") {
                    self.statement_inside(c, out);
                }
            }
            "assert_statement" => {
                for e in children(node) {
                    out.push(Stmt::Expr(self.expr(e)));
                }
            }
            "local_class_declaration" | "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration" => {
                let decl = if node.kind() == "local_class_declaration" { children(node).into_iter().find(|n| is_type(n.kind())) } else { Some(node) };
                if let Some(class) = decl.and_then(|d| self.type_declaration(d)) {
                    out.push(Stmt::Class(class));
                }
            }
            "break_statement" | "continue_statement" => out.push(Stmt::Jump),
            ";" | "empty_statement" => {}
            _ => self.expression_statement(node, out),
        }
    }

    fn expression_statement(&self, node: Node, out: &mut Vec<Stmt>) {
        if node.kind() == "assignment_expression" {
            let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
                return;
            };
            let operator = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_else(|| "=".into());
            if operator == "=" {
                out.push(Stmt::Assign { targets: vec![self.expr(left)], hint: None, value: Some(self.expr(right)) });
            } else {
                out.push(Stmt::Change(self.expr(left), self.expr(right)));
            }
            return;
        }
        out.push(Stmt::Expr(self.expr(node)));
    }

    /// `switch (x) { case A -> f(); case Ship s -> s.sail(); default -> { ... } }`
    fn switch(&self, node: Node) -> Expr {
        let line = self.line(node);
        let subject = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node));
        let mut parts = vec![subject.clone()];
        for item in node.child_by_field_name("body").map(children).unwrap_or_default() {
            let mut code = Vec::new();
            for part in children(item) {
                match part.kind() {
                    "switch_label" => {
                        for p in children(part) {
                            parts.push(self.pattern(p, &subject, &mut code));
                        }
                    }
                    _ => self.statement(part, &mut code),
                }
            }
            // The code of each case runs inside a function written in place, which sees the
            // names around it.
            let f = Function { name: String::new(), line: self.line(item), end: self.end(item), params: Vec::new(), returns: None, decorators: Vec::new(), body: code, doc: None };
            parts.push(Expr { line: self.line(item), kind: ExprKind::Call(Box::new(Expr { line, kind: ExprKind::Func(Box::new(f)) }), Vec::new()) });
        }
        Expr { line, kind: ExprKind::Other(parts) }
    }

    /// A pattern of `instanceof` or `case`. A pattern that declares a name sets it at the start of
    /// `body`.
    fn pattern(&self, node: Node, subject: &Expr, body: &mut Vec<Stmt>) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "pattern" => children(node).first().map(|p| self.pattern(*p, subject, body)).unwrap_or(self.plain(node)),
            "type_pattern" => {
                let ty = children(node).into_iter().find(|n| n.kind() != "identifier" && n.kind() != "modifiers");
                let hint = ty.map(|t| self.hint(t)).unwrap_or(self.plain(node));
                if let Some(name) = children(node).into_iter().rfind(|n| n.kind() == "identifier") {
                    let value = Expr { line, kind: ExprKind::Cast(Box::new(subject.clone()), Box::new(hint.clone())) };
                    body.push(Stmt::Assign { targets: vec![name_expr(&self.text(name), line)], hint: None, value: Some(value) });
                }
                Expr { line, kind: ExprKind::Other(vec![hint]) }
            }
            "record_pattern" => {
                let mut parts = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "record_pattern_body" => {
                            for p in children(c) {
                                parts.push(self.pattern(p, &Expr { line, kind: ExprKind::Plain }, body));
                            }
                        }
                        _ => parts.push(self.hint(c)),
                    }
                }
                Expr { line, kind: ExprKind::Other(parts) }
            }
            "guard" => children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            _ => self.expr(node),
        }
    }

    // ---------- expressions ----------

    fn args(&self, list: Node) -> Vec<Arg> {
        children(list).into_iter().map(|a| Arg { name: None, spread: false, value: self.expr(a) }).collect()
    }

    fn expr(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => Name(self.text(node)),
            "this" => Name("this".into()),
            "super" => Call(Box::new(name_expr("super", line)), Vec::new()),
            "type_identifier" | "scoped_type_identifier" | "generic_type" => return self.hint(node),
            "scoped_identifier" => {
                let text = self.dotted(node);
                let mut parts = text.split('.');
                let first = name_expr(parts.next().unwrap_or(""), line);
                return parts.fold(first, |base, name| Expr { line, kind: Attr(Box::new(base), name.to_string()) });
            }
            "field_access" => {
                let object = node.child_by_field_name("object");
                let base = object.map(|e| self.expr(e)).unwrap_or(self.plain(node));
                let Some(field) = node.child_by_field_name("field") else { return base };
                // `Outer.this` is an object of the class around.
                if field.kind() == "this" {
                    let class = object.map(|o| self.hint(o)).unwrap_or(self.plain(node));
                    return Expr { line, kind: Cast(Box::new(Expr { line, kind: Other(Vec::new()) }), Box::new(class)) };
                }
                return Expr { line: self.line(field), kind: Attr(Box::new(base), self.text(field)) };
            }
            "method_invocation" => {
                let Some(name) = node.child_by_field_name("name") else { return self.plain(node) };
                let at = self.line(name);
                let callee = match node.child_by_field_name("object") {
                    Some(object) => Expr { line: at, kind: Attr(Box::new(self.expr(object)), self.text(name)) },
                    None => name_expr(&self.text(name), at),
                };
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                return Expr { line: at, kind: Call(Box::new(callee), args) };
            }
            "object_creation_expression" => {
                let class = node.child_by_field_name("type").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                let args = node.child_by_field_name("arguments").map(|a| self.args(a)).unwrap_or_default();
                let mut parts = Vec::new();
                if let Some(object) = children(node).into_iter().find(|n| Some(*n) != node.child_by_field_name("type") && n.kind() != "argument_list" && n.kind() != "class_body" && n.kind() != "type_arguments") {
                    parts.push(self.expr(object));
                }
                let made = Expr { line: class.line, kind: Call(Box::new(class.clone()), args) };
                // `new Base() { ... }`: an object of a class of its own, defined before the statement
                if let Some(body) = children(node).into_iter().find(|n| n.kind() == "class_body") {
                    let name = format!("{}${line}", plain_type(&class));
                    let own = self.class_body_class(&name, class, body, line);
                    self.anonymous.borrow_mut().push(Stmt::Class(own));
                    parts.push(made);
                    parts.push(name_expr(&name, line));
                    return Expr { line, kind: Cast(Box::new(Expr { line, kind: Other(parts) }), Box::new(name_expr(&name, line))) };
                }
                if parts.is_empty() {
                    return made;
                }
                parts.push(made.clone());
                Cast(Box::new(Expr { line, kind: Other(parts) }), Box::new(match made.kind { Call(c, _) => *c, _ => self.plain(node) }))
            }
            "array_creation_expression" => {
                let mut items = Vec::new();
                for c in children(node) {
                    match c.kind() {
                        "array_initializer" => items.extend(children(c).into_iter().map(|v| self.expr(v))),
                        "dimensions_expr" => items.extend(children(c).into_iter().map(|v| self.expr(v))),
                        "dimensions" => {}
                        _ => items.push(Expr { line, kind: Other(vec![self.hint(c)]) }),
                    }
                }
                List(items)
            }
            "array_initializer" => List(children(node).into_iter().map(|v| self.expr(v)).collect()),
            "array_access" => {
                let base = node.child_by_field_name("array").map(|e| self.expr(e)).unwrap_or(self.plain(node));
                let keys = node.child_by_field_name("index").map(|i| vec![self.expr(i)]).unwrap_or_default();
                Index(Box::new(base), keys)
            }
            "assignment_expression" => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
            "binary_expression" => {
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or_default();
                let left = node.child_by_field_name("left").map(|l| self.expr(l)).unwrap_or(self.plain(node));
                let right = node.child_by_field_name("right").map(|r| self.expr(r)).unwrap_or(self.plain(node));
                let op = match op.as_str() {
                    "||" => "or".to_string(),
                    "&&" => "and".to_string(),
                    _ => op,
                };
                Binary(op, Box::new(left), Box::new(right))
            }
            "instanceof_expression" => {
                let value = node.child_by_field_name("left").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                let mut parts = vec![value.clone()];
                if let Some(ty) = node.child_by_field_name("right") {
                    let hint = self.hint(ty);
                    // `x instanceof Ship s`: `s` is set where the test is.
                    if let Some(name) = node.child_by_field_name("name") {
                        let cast = Expr { line, kind: Cast(Box::new(value.clone()), Box::new(hint.clone())) };
                        parts.push(Expr { line, kind: Named(self.text(name), Box::new(cast)) });
                    }
                    parts.push(Expr { line, kind: Other(vec![hint]) });
                }
                if let Some(p) = node.child_by_field_name("pattern") {
                    let mut set = Vec::new();
                    parts.push(self.pattern(p, &value, &mut set));
                    for stmt in set {
                        if let Stmt::Assign { targets, value: Some(v), .. } = stmt
                            && let [Expr { kind: Name(name), .. }] = &targets[..]
                        {
                            parts.push(Expr { line, kind: Named(name.clone(), Box::new(v)) });
                        }
                    }
                }
                Other(parts)
            }
            "cast_expression" => {
                let value = node.child_by_field_name("value").map(|v| self.expr(v)).unwrap_or(self.plain(node));
                match node.child_by_field_name("type") {
                    Some(t) => Cast(Box::new(value), Box::new(self.hint(t))),
                    None => return value,
                }
            }
            "ternary_expression" => Choice {
                yes: Box::new(node.child_by_field_name("consequence").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                test: Box::new(node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
                no: Box::new(node.child_by_field_name("alternative").map(|c| self.expr(c)).unwrap_or(self.plain(node))),
            },
            "parenthesized_expression" => return children(node).last().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "unary_expression" | "update_expression" => return children(node).first().map(|e| self.expr(*e)).unwrap_or(self.plain(node)),
            "lambda_expression" => Func(Box::new(self.lambda(node))),
            "method_reference" => {
                let parts = children(node);
                let base = parts.first().map(|b| self.expr(*b)).unwrap_or(self.plain(node));
                let is_new = has_word(node, |c| !c.is_named() && c.kind() == "new");
                // `Ship::new` is a use of the class, and `Ship::sail` of the method.
                match (is_new, parts.get(1).filter(|n| n.kind() == "identifier")) {
                    (false, Some(name)) => return Expr { line: self.line(*name), kind: Attr(Box::new(base), self.text(*name)) },
                    _ => Other(vec![base]),
                }
            }
            "class_literal" => Other(children(node).into_iter().map(|t| self.hint(t)).collect()),
            "string_literal" => {
                let content: String = children(node)
                    .into_iter()
                    .filter(|c| matches!(c.kind(), "string_fragment" | "escape_sequence" | "multiline_string_fragment"))
                    .map(|c| self.text(c))
                    .collect();
                let values: Vec<Expr> = children(node).into_iter().filter(|c| c.kind() == "string_interpolation").flat_map(children).map(|e| self.expr(e)).collect();
                match values.is_empty() {
                    true => Text(content),
                    false => Other(values),
                }
            }
            "decimal_integer_literal" => match self.text(node).trim_end_matches(['l', 'L']).replace('_', "").parse() {
                Ok(n) => Int(n),
                Err(_) => Plain,
            },
            "null_literal" => Nothing,
            "switch_expression" => return self.switch(node),
            "query_expression" => {
                let mut values = Vec::new();
                self.bound(node, &mut values);
                Other(values)
            }
            "true" | "false" | "character_literal" | "hex_integer_literal" | "octal_integer_literal" | "binary_integer_literal"
            | "decimal_floating_point_literal" | "hex_floating_point_literal" => Plain,
            _ => Other(children(node).into_iter().map(|c| self.expr(c)).collect()),
        };
        Expr { line, kind }
    }

    fn lambda(&self, node: Node) -> Function {
        let at = self.line(node);
        let mut params = Vec::new();
        let mut first = Vec::new();
        if let Some(p) = node.child_by_field_name("parameters") {
            match p.kind() {
                "identifier" => params.push(Param { name: self.text(p), line: self.line(p), hint: None, default: None, spread: false }),
                "inferred_parameters" => {
                    for q in children(p).into_iter().filter(|n| n.kind() == "identifier") {
                        params.push(Param { name: self.text(q), line: self.line(q), hint: None, default: None, spread: false });
                    }
                }
                _ => {
                    for q in children(p).into_iter().filter(|n| matches!(n.kind(), "formal_parameter" | "spread_parameter")) {
                        params.extend(self.param(q, &mut first));
                    }
                }
            }
        }
        let mut body = first;
        if let Some(b) = node.child_by_field_name("body") {
            match b.kind() {
                "block" => body.extend(self.block(b)),
                _ => body.push(Stmt::Return(Some(self.expr(b)), self.line(b))),
            }
        }
        Function { name: String::new(), line: at, end: self.end(node), params, returns: None, decorators: Vec::new(), body, doc: None }
    }

    // ---------- types ----------

    fn hint(&self, node: Node) -> Expr {
        use ExprKind::*;
        let line = self.line(node);
        let kind = match node.kind() {
            "type_identifier" | "identifier" if self.generics.borrow().contains(&self.text(node)) => Plain,
            "type_identifier" | "identifier" => Name(self.text(node)),
            "scoped_type_identifier" | "scoped_identifier" => {
                let parts: Vec<Node> = children(node).into_iter().filter(|n| n.kind() != "annotation" && n.kind() != "marker_annotation").collect();
                let mut iter = parts.into_iter();
                let Some(first) = iter.next() else { return self.plain(node) };
                let base = self.hint(first);
                return iter.fold(base, |base, n| Expr { line, kind: Attr(Box::new(base), self.text(n)) });
            }
            "generic_type" => {
                let parts = children(node);
                let base = parts.first().map(|b| self.hint(*b)).unwrap_or(self.plain(node));
                let keys = parts.iter().filter(|n| n.kind() == "type_arguments").flat_map(|l| children(*l)).map(|k| self.hint(k)).collect();
                Index(Box::new(base), keys)
            }
            "array_type" => {
                let inner = node.child_by_field_name("element").map(|t| self.hint(t)).unwrap_or(self.plain(node));
                Index(Box::new(name_expr("Array", line)), vec![inner])
            }
            "annotated_type" => {
                return children(node).into_iter().rfind(|n| n.kind() != "annotation" && n.kind() != "marker_annotation").map(|t| self.hint(t)).unwrap_or(self.plain(node));
            }
            "wildcard" => return children(node).into_iter().rfind(|n| n.kind() != "annotation").map(|t| self.hint(t)).unwrap_or(self.plain(node)),
            "type_arguments" | "type_list" => Other(children(node).into_iter().map(|t| self.hint(t)).collect()),
            _ => Plain,
        };
        Expr { line, kind }
    }
}

/// The last name of a type, for the name of an anonymous class
fn plain_type(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Attr(_, n) => n.clone(),
        ExprKind::Index(base, _) => plain_type(base),
        _ => "Object".into(),
    }
}

/// Classes from Java that hold many values
pub fn is_collection(name: &str) -> bool {
    matches!(
        name,
        "List" | "ArrayList" | "LinkedList" | "Collection" | "Iterable" | "Set" | "HashSet" | "TreeSet" | "LinkedHashSet"
            | "SortedSet" | "NavigableSet" | "Queue" | "Deque" | "ArrayDeque" | "PriorityQueue" | "Stream" | "Iterator"
            | "ListIterator" | "Enumeration" | "Vector" | "Stack" | "CopyOnWriteArrayList" | "CopyOnWriteArraySet"
            | "BlockingQueue" | "LinkedBlockingQueue" | "ArrayBlockingQueue" | "ConcurrentLinkedQueue" | "EnumSet"
            | "ImmutableList" | "ImmutableSet" | "SequencedCollection" | "SequencedSet" | "AbstractList" | "AbstractCollection"
            // Kotlin
            | "MutableList" | "MutableCollection" | "MutableSet" | "MutableIterable" | "Sequence" | "MutableIterator"
    )
}

/// Classes from Java that map keys to values
pub fn is_map(name: &str) -> bool {
    matches!(
        name,
        "Map" | "HashMap" | "TreeMap" | "LinkedHashMap" | "SortedMap" | "NavigableMap" | "ConcurrentHashMap" | "ConcurrentMap"
            | "EnumMap" | "Hashtable" | "WeakHashMap" | "IdentityHashMap" | "ImmutableMap" | "SequencedMap" | "AbstractMap"
            | "MutableMap"
    )
}

/// What a method of a Java list or map gives back, when it is one of its things
pub fn method(container: &crate::types::Ty, name: &str) -> Option<crate::types::Val> {
    use crate::types::{Ty, each, one};
    Some(match (container, name) {
        (
            Ty::Each(_),
            "stream" | "parallelStream" | "filter" | "sorted" | "distinct" | "limit" | "skip" | "subList" | "toList" | "reversed"
            | "iterator" | "listIterator" | "descendingIterator" | "takeWhile" | "dropWhile" | "unmodifiableList" | "copyOf",
        ) => one(container.clone()),
        (
            Ty::Each(v),
            "get" | "next" | "previous" | "poll" | "pop" | "element" | "getFirst" | "getLast" | "first" | "last" | "removeFirst"
            | "removeLast" | "pollFirst" | "pollLast" | "peekFirst" | "peekLast" | "nextElement" | "orElseThrow",
        ) => v.clone(),
        (Ty::Dict(_, v), "get" | "getOrDefault" | "remove" | "put" | "computeIfAbsent" | "computeIfPresent" | "compute" | "merge" | "putIfAbsent") => v.clone(),
        (Ty::Dict(_, v), "values") => each(v.clone()),
        (Ty::Dict(k, _), "keySet" | "navigableKeySet" | "descendingKeySet") => each(k.clone()),
        _ => return None,
    })
}

/// The methods of a list or a map whose function argument gets its things: for a map, the key
/// and the value
pub fn passes_items(container: &crate::types::Ty, name: &str) -> Option<Vec<crate::types::Val>> {
    use crate::types::Ty;
    match (container, name) {
        (
            Ty::Each(v),
            "forEach" | "forEachOrdered" | "filter" | "anyMatch" | "allMatch" | "noneMatch" | "removeIf" | "map" | "flatMap" | "mapToInt"
            | "mapToLong" | "mapToDouble" | "mapToObj" | "peek" | "takeWhile" | "dropWhile" | "forEachRemaining" | "collect",
        ) => Some(vec![v.clone()]),
        (Ty::Each(v), "sorted" | "min" | "max" | "reduce" | "sort") => Some(vec![v.clone(), v.clone()]),
        (Ty::Dict(k, v), "forEach" | "computeIfPresent" | "compute" | "replaceAll") => Some(vec![k.clone(), v.clone()]),
        (Ty::Dict(k, _), "computeIfAbsent") => Some(vec![k.clone()]),
        _ => None,
    }
}

/// The parameters of the functional interfaces of Java, by the type argument each one has:
/// `Consumer<A>` takes an `A`, and `Comparator<A>` two.
pub fn delegate_params(name: &str) -> Option<&'static [usize]> {
    Some(match name {
        "Consumer" | "Predicate" | "Function" | "ToIntFunction" | "ToLongFunction" | "ToDoubleFunction" | "UnaryOperator" => &[0],
        "BiConsumer" | "BiPredicate" | "BiFunction" | "ToIntBiFunction" | "ToLongBiFunction" | "ToDoubleBiFunction" => &[0, 1],
        "BinaryOperator" | "Comparator" => &[0, 0],
        _ => return None,
    })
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
    fn packages_and_imports() {
        let m = read_ok(
            "package a.port;\nimport java.util.*;\nimport a.boats.Ship;\nimport a.boats.Outer.Inner;\nimport static a.Guard.notNull;\nimport static a.Guard.*;\npublic class Berth {}\n",
        );
        let froms: Vec<(String, Vec<String>, bool)> = m
            .body
            .iter()
            .filter_map(|s| match s {
                Stmt::From { dotted, names, all, .. } => Some((dotted.clone(), names.iter().map(|n| n.name.clone()).collect(), *all)),
                _ => None,
            })
            .collect();
        assert_eq!(
            froms,
            [
                ("a.port".to_string(), vec![], true),
                ("java.util".into(), vec![], true),
                ("a.boats".into(), vec!["Ship".to_string()], false),
                ("a.boats\u{0}Outer".into(), vec!["Inner".to_string()], false),
                ("a\u{0}Guard".into(), vec!["notNull".to_string()], false),
                ("a\u{0}Guard".into(), vec![], true),
            ]
        );
        assert_eq!(m.spaces, [("Berth".to_string(), "a.port".to_string(), 0)]);
    }

    #[test]
    fn classes_methods_and_records() {
        let m = read_ok(
            "class Ship<T> extends Boat implements Sail, Comparable<Ship<T>> {\n  private final List<Crew> crew = new ArrayList<>();\n  Ship(String n) { super(n); }\n  Ship() { this(\"a\"); }\n  @Override public static Ship make(T t, String... rest) throws IOException { return new Ship(); }\n  enum Kind { A, B(\"x\") { void f() {} } }\n  record Pair(int a, Ship b) { Pair { check(b); } }\n  static { count = 1; }\n}\n",
        );
        let ship = classes(&m.body)[0];
        assert_eq!(ship.bases.len(), 3);
        let names: Vec<&str> = functions(&ship.body).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["constructor", "constructor", "make", "initializer"]);
        let make = functions(&ship.body)[2];
        assert!(make.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "classmethod")));
        assert!(matches!(make.params[1].hint.as_ref().map(|h| &h.kind), Some(ExprKind::Plain)));
        let inner = classes(&ship.body);
        let kind = inner[0];
        assert_eq!(classes(&kind.body)[0].name, "Kind$B");
        let pair: Vec<&str> = functions(&inner[1].body).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(pair, ["a", "b", "constructor"]);
        assert_eq!(functions(&inner[1].body)[2].body.len(), 1);
    }

    #[test]
    fn apex_triggers_properties_queries_and_case() {
        let sources = ["public class Tide { public enum Kind { HIGH } public static Tide forPort(String p) { return null; } }".to_string()];
        let spellings = apex_spellings(&sources);
        let m = read_apex(
            "public class Berth {\n  public Decimal depth { get { return TIDE.FORPORT(name).level(); } set; }\n  public enum Mode { SLOW }\n  void plan(String name) {\n    List<Ship> s = [SELECT Id FROM Ship WHERE Name = :name];\n    tide x;\n  }\n}\n",
            &spellings,
        )
        .unwrap();
        assert!(!m.has_errors);
        assert_eq!(m.spaces, [("Berth".to_string(), String::new(), 0)]);
        let berth = classes(&m.body)[0];
        // The property runs code, so it is a function; `TIDE.FORPORT` is written as declared.
        let depth = functions(&berth.body)[0];
        assert_eq!(depth.name, "depth");
        assert!(depth.decorators.iter().any(|d| matches!(&d.kind, ExprKind::Name(n) if n == "property")));
        let text = format!("{:?}", depth.body);
        assert!(text.contains("Name(\"Tide\")") && text.contains("\"forPort\""), "{text}");
        // A constant of an enum is no call of it.
        let mode = classes(&berth.body)[0];
        assert!(matches!(&mode.body[0], Stmt::Assign { value: Some(Expr { kind: ExprKind::Cast(..), .. }), .. }));
        // A query uses only the values bound into it.
        let plan = functions(&berth.body)[1];
        let Stmt::Assign { value: Some(query), .. } = &plan.body[0] else { panic!() };
        assert!(matches!(&query.kind, ExprKind::Other(v) if matches!(&v[..], [Expr { kind: ExprKind::Name(n), .. }] if n == "name")));
        let Stmt::Assign { hint: Some(hint), .. } = &plan.body[1] else { panic!() };
        assert!(matches!(&hint.kind, ExprKind::Name(n) if n == "Tide"));
        let t = read_apex("trigger BerthTrigger on Berth__c (before insert) { new Planner().plan(Trigger.new); }", &spellings).unwrap();
        assert!(matches!(&t.body[1], Stmt::Function(f) if f.name == "BerthTrigger" && f.body.len() == 2));
    }

    #[test]
    fn statements_and_expressions() {
        let m = read_ok(
            "class A {\n  void f(Object x) {\n    var items = repo.list().stream().filter(i -> i.ok()).toList();\n    for (Ship s : items) { s.go(); }\n    if (x instanceof Boat b && b.big()) { b.sail(); }\n    Runnable r = new Runnable() { public void run() { go(); } };\n    items.forEach(Ship::sail);\n    try (var in = open()) { g(); } catch (IOException | RuntimeException e) { throw new Fail(e); } finally { h(); }\n    switch (k) { case 1 -> one(); default -> { two(); } }\n  }\n}\n",
        );
        let f = functions(&classes(&m.body)[0].body)[0];
        assert!(matches!(f.body[1], Stmt::For { .. }));
        assert!(matches!(f.body[2], Stmt::If { .. }));
        assert!(matches!(&f.body[3], Stmt::Class(c) if c.name == "Runnable$6"));
        assert!(matches!(f.body[6], Stmt::Try { .. }));
    }
}
