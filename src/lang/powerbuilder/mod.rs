//! Reads PowerBuilder's PowerScript: the source that `.sr?` files hold, alone or inside a `.pbl`.
//!
//! An object, as a window `w_main`, is a class, and its controls, as `cb_ok` `within w_main`, are
//! classes inside it: a control's script sees the members of the window, as PowerBuilder allows.
//! Functions and events are methods. Global functions and global variables are members of one space
//! that every object sees, as are the objects themselves. PowerScript ignores case, so each name is
//! written the way its declaration writes it.

pub mod pbl;

use crate::facts::*;
use anyhow::{Result, bail};
use std::collections::HashMap;
use tree_sitter::{Node, Parser};
use super::{Spec};

pub static SPEC: Spec = Spec {
    name: "PowerBuilder",
    claims: |name| name.rsplit_once('.').is_some_and(|(_, ext)| SCRIPT_KINDS.contains(&ext.to_ascii_lowercase().as_str()) || ext.eq_ignore_ascii_case(DATAWINDOW)),
    // Its objects are read before all other code, from files and from `.pbl` libraries: see
    // `world.rs`.
    skip: |_, _| true,
    builtin: |name| GLOBALS.contains(&name.to_lowercase().as_str()),
    hides: |_, outside| outside,
    spaces: true,
    names_spaces: false,
    members_bare: true,
    space_variables: true,
    counted_calls: true,
    ..Spec::DEFAULT
};


unsafe extern "C" {
    fn tree_sitter_powerscript() -> *const ();
}

/// The grammar in `grammars/powerscript`, which `build.rs` builds.
pub const LANGUAGE: tree_sitter_language::LanguageFn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_powerscript) };

/// The space of every object, global function and global variable
pub const SPACE: &str = "powerbuilder";

/// The global variables that every application has. An application may declare its own, of a type
/// that inherits from PowerBuilder's: `global n_msg message`.
pub const GLOBALS: [&str; 5] = ["sqlca", "sqlda", "sqlsa", "error", "message"];

/// The kinds of object that hold PowerScript. `.srq` (query), `.srj` (project) and `.srp`
/// (pipeline) hold none and are not read. `.srd` (DataWindow) holds none either, but it holds SQL.
pub const SCRIPT_KINDS: [&str; 7] = ["sru", "srw", "srf", "srm", "sra", "srs", "srx"];

/// The kind of a DataWindow, which holds the SQL that fills it
pub const DATAWINDOW: &str = "srd";

/// Names of PowerBuilder's own functions that objects also have as events. Called as a function,
/// without `event`, the name is PowerBuilder's function, as `Resize(w, h)` or `Open(w_main)`.
const FUNCTION_OR_EVENT: [&str; 13] =
    ["open", "close", "resize", "move", "show", "hide", "timer", "getfocus", "idle", "print", "scroll", "drag", "setfocus"];

/// Functions that open a window or object that they get as their first argument: they run its
/// `open` event.
const OPENS: [&str; 4] = ["open", "openwithparm", "opensheet", "opensheetwithparm"];

/// The declared spelling of each name, found by its lower case
pub type Spellings = HashMap<String, String>;

fn parser() -> Result<Parser> {
    let mut parser = Parser::new();
    parser.set_language(&LANGUAGE.into())?;
    Ok(parser)
}

/// How every object, function, event and variable that the sources declare is written
pub fn spellings<'s>(sources: impl IntoIterator<Item = &'s str>) -> Spellings {
    let mut out = Spellings::new();
    let Ok(mut parser) = parser() else { return out };
    for source in sources {
        let Some(tree) = parser.parse(source, None) else { continue };
        let mut todo = vec![tree.root_node()];
        while let Some(node) = todo.pop() {
            let declares = match node.kind() {
                "type_declaration" | "function_definition" | "function_prototype" | "event_definition" | "event_declaration" => true,
                // Not the variables of a function: they are its own.
                "declarator" => !has_ancestor(node, "body"),
                _ => false,
            };
            if declares && let Some(name) = node.child_by_field_name("name") {
                let text = &source[name.byte_range()];
                out.entry(text.to_lowercase()).or_insert_with(|| text.to_string());
            }
            if node.kind() != "body" {
                let mut cursor = node.walk();
                todo.extend(node.named_children(&mut cursor));
            }
        }
    }
    out
}

fn has_ancestor(node: Node, kind: &str) -> bool {
    let mut up = node.parent();
    while let Some(n) = up {
        if n.kind() == kind {
            return true;
        }
        up = n.parent();
    }
    false
}

/// Reads one object. `kind` is the kind of object, as `srw`.
pub fn read(source: &str, kind: &str, spellings: &Spellings) -> Result<Module> {
    if kind == DATAWINDOW {
        return Ok(datawindow(source));
    }
    let mut parser = parser()?;
    let Some(tree) = parser.parse(source, None) else { bail!("tree-sitter gave no tree") };
    let root = tree.root_node();
    let reader = Reader { source, spellings, locals: Default::default(), kind };
    let mut module = reader.module(root);
    module.lines = source.lines().count() as Line;
    module.has_errors = root.has_error();
    Ok(module)
}

/// Reads a DataWindow: the SQL that fills it, and the table that it writes to.
///
/// `retrieve="..."` holds the SQL, either as text or in PowerBuilder's own form,
/// `PBSELECT( TABLE(NAME="gates") COLUMN(NAME="gates.name") ...)`. Inside the text `~"` is a quote
/// and `~~` a `~`. Of the own form, the tables and the columns that are shown are read. Its
/// `WHERE`, `JOIN` and computed columns are not. `update="gates"` names the table that changed
/// rows are written to.
fn datawindow(source: &str) -> Module {
    let mut module = Module { lines: source.lines().count() as Line, ..Module::default() };
    let line_at = |at: usize| 1 + source[..at].matches('\n').count() as Line;
    // The text of `key="..."`, without its escapes, and where it starts
    let value = |key: &str| -> Option<(usize, String)> {
        let at = source.match_indices(key).find(|(at, _)| source[..*at].ends_with(|c: char| c.is_whitespace() || c == '('))?.0 + key.len();
        let mut out = String::new();
        let mut chars = source[at..].chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some((at, out)),
                '~' => match chars.next()? {
                    'n' | 'r' | 't' => out.push(' '),
                    other => out.push(other),
                },
                // The files end their lines with `\r\n`: the `\r` is no part of the SQL.
                '\r' => out.push(' '),
                c => out.push(c),
            }
        }
        None
    };
    if let Some((at, text)) = value("retrieve=\"") {
        let first = line_at(at);
        if text.trim_start().starts_with("PBSELECT") {
            // The names inside are quoted once more: `TABLE(NAME="gates")`, or with `~"` again.
            let named = |part: &str| -> Vec<(usize, String)> {
                let mut out = Vec::new();
                for (found, _) in text.match_indices(part) {
                    let boundary = !text[..found].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                    let rest = text[found + part.len()..].trim_start();
                    let Some(rest) = rest.strip_prefix("NAME").map(str::trim_start).and_then(|r| r.strip_prefix('=')) else { continue };
                    let name: String = rest.trim_start().trim_start_matches(['"', '~']).chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '#')).collect();
                    if boundary && !name.is_empty() {
                        out.push((found, name));
                    }
                }
                out
            };
            let line = |found: usize| first + text[..found].matches('\n').count() as Line;
            for (found, table) in named("TABLE(") {
                module.tables.push(TableUse { name: table, line: line(found), how: TableHow::Read });
            }
            for (found, column) in named("COLUMN(") {
                if let Some((table, name)) = column.rsplit_once('.') {
                    module.columns.push(crate::lang::sql::column_use(table, name, line(found), TableHow::Read));
                }
            }
        } else {
            // `:ad_depth` is a value that the code gives when it fills the DataWindow.
            let mut sql = String::with_capacity(text.len());
            let mut chars = text.chars().peekable();
            let mut before = ' ';
            while let Some(c) = chars.next() {
                if c == ':' && before != ':' && chars.peek().is_some_and(|n| n.is_alphabetic() || *n == '_') {
                    sql.push('0');
                    while chars.next_if(|n| n.is_alphanumeric() || *n == '_').is_some() {}
                } else {
                    sql.push(c);
                }
                before = c;
            }
            crate::lang::sql::text_into(&mut module, &sql, first);
        }
    }
    if let Some((at, table)) = value("update=\"").filter(|(_, table)| !table.trim().is_empty()) {
        module.tables.push(TableUse { name: table.trim().to_string(), line: line_at(at), how: TableHow::Write });
    }
    module
}

struct Reader<'s> {
    source: &'s str,
    spellings: &'s Spellings,
    /// The parameters and variables of the function being read, by their lower case
    locals: std::cell::RefCell<HashMap<String, String>>,
    kind: &'s str,
}

/// A class while the file is read: the controls inside it are added at the end.
struct Building {
    class: Class,
}

fn children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

/// The first child of the kind
fn kid<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    named(node).into_iter().find(|c| c.kind() == kind)
}

/// A chain of more operators than this is read as a list
const LONG_CHAIN: usize = 64;

/// The named children, without comments and the `&` that goes on to the next line
fn named(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|c| !c.is_extra()).collect()
}

fn name_expr(name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Name(name.to_string()) }
}

fn this_param(line: Line) -> Param {
    Param { name: "this".into(), line, hint: None, default: None, spread: false }
}

fn call(function: Expr, args: Vec<Expr>) -> Expr {
    let line = function.line;
    let args = args.into_iter().map(|value| Arg { name: None, spread: false, value }).collect();
    Expr { line, kind: ExprKind::Call(Box::new(function), args) }
}

fn attr(object: Expr, name: &str, line: Line) -> Expr {
    Expr { line, kind: ExprKind::Attr(Box::new(object), name.to_string()) }
}

impl<'s> Reader<'s> {
    fn line(&self, node: Node) -> Line {
        node.start_position().row as Line + 1
    }

    fn end(&self, node: Node) -> Line {
        let end = node.end_position();
        // A node that ends at the start of a line ends on the line before.
        (end.row as Line + 1 - Line::from(end.column == 0 && end.row > node.start_position().row)).max(self.line(node))
    }

    fn text(&self, node: Node) -> &'s str {
        &self.source[node.byte_range()]
    }

    /// A name as its declaration writes it
    fn spelled(&self, text: &str) -> String {
        let lower = text.to_lowercase();
        if let Some(local) = self.locals.borrow().get(&lower) {
            return local.clone();
        }
        self.spellings.get(&lower).cloned().unwrap_or_else(|| text.to_string())
    }

    fn name(&self, node: Node) -> String {
        self.spelled(self.text(node))
    }

    fn field_name(&self, node: Node, field: &str) -> Option<String> {
        node.child_by_field_name(field).map(|n| self.name(n))
    }

    fn module(&self, root: Node) -> Module {
        let mut body = vec![Stmt::From { dotted: SPACE.into(), up: 0, names: Vec::new(), all: true, line: 1 }];
        let mut spaces: Vec<(String, String, usize)> = Vec::new();
        let mut classes: Vec<Building> = Vec::new();
        let mut functions: Vec<Function> = Vec::new();
        // The class that the events below a declaration belong to
        let mut current: Option<usize> = None;
        let mut declared_events: Vec<(usize, Function)> = Vec::new();
        let function_object = self.kind == "srf";
        // The name of a global function's object, by which PowerBuilder finds the function
        let mut object_name: Option<String> = None;
        // The object is the type declared `global`. The types before it are its structures.
        let mut main: Option<usize> = None;
        for node in named(root) {
            match node.kind() {
                "forward_block" => {
                    for d in named(node).into_iter().filter(|d| d.kind() == "variable_declaration") {
                        self.global_variables(d, &mut body, &mut spaces);
                    }
                }
                "variable_declaration" => self.global_variables(node, &mut body, &mut spaces),
                "variables_block" => {
                    let scope = children(node).first().map(|k| k.kind().to_lowercase()).unwrap_or_default();
                    let mut out = Vec::new();
                    for d in named(node).into_iter().filter(|d| d.kind() == "variable_declaration") {
                        if scope == "global" {
                            self.global_variables(d, &mut body, &mut spaces);
                        } else {
                            self.variables(d, &mut out);
                        }
                    }
                    if let Some(m) = main_of(main, &classes) {
                        classes[m].class.body.extend(out);
                    }
                }
                "type_declaration" => {
                    let global = children(node).iter().any(|c| c.kind() == "global");
                    // A global function is no class: its function is what other code uses.
                    if function_object && global {
                        object_name = self.field_name(node, "name");
                        current = None;
                        continue;
                    }
                    let building = self.type_declaration(node, &mut declared_events, classes.len());
                    if global && main.is_none() {
                        main = Some(classes.len());
                    }
                    current = Some(classes.len());
                    classes.push(building);
                }
                "prototypes_block" => {
                    // External functions are members of the object; the others are defined below.
                    for p in named(node).into_iter().filter(|p| p.kind() == "function_prototype") {
                        if children(p).iter().any(|c| matches!(c.kind(), "library" | "rpcfunc")) {
                            let f = self.function(p, None);
                            match main_of(main, &classes) {
                                Some(m) => classes[m].class.body.push(Stmt::Function(f)),
                                None => functions.push(f),
                            }
                        }
                    }
                }
                "function_definition" => {
                    let f = self.function(node, kid(node, "body"));
                    match main_of(main, &classes).filter(|_| !function_object) {
                        Some(m) => classes[m].class.body.push(Stmt::Function(f)),
                        None => functions.push(f),
                    }
                }
                "event_definition" => {
                    let control = self.field_name(node, "control");
                    let at = match control {
                        Some(c) => {
                            let m = main_of(main, &classes);
                            Some(self.class_for(&mut classes, m, &c, node))
                        }
                        None => current,
                    };
                    let f = self.function(node, kid(node, "body"));
                    if let Some(at) = at {
                        declared_events.retain(|(c, e)| !(*c == at && e.name.eq_ignore_ascii_case(&f.name)));
                        classes[at].class.body.push(Stmt::Function(f));
                    }
                }
                "on_block" => {
                    let at = match self.field_name(node, "object") {
                        Some(object) => classes.iter().position(|b| b.class.name.eq_ignore_ascii_case(&object)),
                        None => current,
                    };
                    if let Some(at) = at.or(current) {
                        let f = self.function(node, kid(node, "body"));
                        classes[at].class.body.push(Stmt::Function(f));
                    }
                }
                _ => {}
            }
        }
        // An event that the object declares and does not write still exists: others call it.
        for (at, f) in declared_events {
            classes[at].class.body.push(Stmt::Function(f));
        }
        for f in functions {
            // A function object saved under another name keeps a function that no name finds.
            if object_name.as_ref().is_none_or(|o| o.eq_ignore_ascii_case(&f.name)) {
                spaces.push((f.name.clone(), SPACE.into(), 0));
            }
            body.push(Stmt::Function(f));
        }
        if let Some(m) = main_of(main, &classes)
            && let Some(object) = self.nest(classes, m)
        {
            spaces.push((object.name.clone(), SPACE.into(), 0));
            body.push(Stmt::Class(object));
        }
        let exports = spaces.iter().map(|(name, ..)| name.clone()).collect();
        Module { body, spaces, exports: Some(exports), ..Module::default() }
    }

    /// The control `name` of this file, or a class for a control of the ancestor that the file
    /// only writes an event of, as `event cb_ok::clicked`
    fn class_for(&self, classes: &mut Vec<Building>, main: Option<usize>, name: &str, node: Node) -> usize {
        if let Some(at) = classes.iter().position(|b| b.class.name.eq_ignore_ascii_case(name)) {
            return at;
        }
        let line = self.line(node);
        let object = main.map(|m| &classes[m]);
        let base = object.and_then(|b| b.class.bases.first()).map(|b| attr(b.value.clone(), name, line));
        let bases = base.into_iter().map(|value| Arg { name: None, spread: false, value }).collect();
        let class = Class { name: name.to_string(), line, end: line, bases, decorators: Vec::new(), body: Vec::new(), doc: None };
        classes.push(Building { class });
        classes.len() - 1
    }

    /// Puts each control and structure inside the object, the class at `main`. PowerBuilder names
    /// a control by its object alone, as `w_main`cb_ok`, however deep it is: inside a tab page or a
    /// menu item. Its `within` is what `parent` means.
    fn nest(&self, mut classes: Vec<Building>, main: usize) -> Option<Class> {
        if main >= classes.len() {
            return None;
        }
        let mut object = classes.remove(main).class;
        for building in classes {
            let mut class = building.class;
            class.end = class.end.max(last_line(&class.body));
            object.body.push(Stmt::Class(class));
        }
        object.end = object.end.max(last_line(&object.body));
        Some(object)
    }

    /// `global type w_main from window` or `type cb_ok from commandbutton within w_main`. The
    /// events it declares are kept until the file writes them.
    fn type_declaration(&self, node: Node, declared: &mut Vec<(usize, Function)>, at: usize) -> Building {
        let line = self.line(node);
        let name = self.field_name(node, "name").unwrap_or_default();
        let bases = node
            .child_by_field_name("ancestor")
            .map(|a| self.class_name(a))
            .into_iter()
            .map(|value| Arg { name: None, spread: false, value })
            .collect();
        let global = children(node).iter().any(|c| c.kind() == "global");
        let mut body = Vec::new();
        for m in named(node) {
            match m.kind() {
                "event_declaration" => declared.push((at, self.function(m, None))),
                // `cb_ok cb_ok`, a control of a window, is the class of the control, read below.
                // A control inside a control, as a tab page of a tab, is put in the object with
                // the others, so the control around it holds an object of its class.
                "variable_declaration" => {
                    let ty = m.child_by_field_name("type").map(|t| self.text(t).to_lowercase()).unwrap_or_default();
                    let mut fields = Vec::new();
                    self.variables(m, &mut fields);
                    for field in fields {
                        let control = match &field {
                            Stmt::Assign { targets, .. } => match targets.first() {
                                Some(Expr { kind: ExprKind::Name(n), line }) if n.to_lowercase() == ty => Some((n.clone(), *line)),
                                _ => None,
                            },
                            _ => None,
                        };
                        match control {
                            None => body.push(field),
                            Some(_) if global => {}
                            Some((n, line)) => {
                                let class = name_expr(&n, line);
                                let object = Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(Vec::new()) }), Box::new(class)) };
                                body.push(Stmt::Assign { targets: vec![name_expr(&n, line)], hint: None, value: Some(object) });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let class = Class { name, line, end: self.end(node), bases, decorators: Vec::new(), body, doc: None };
        Building { class }
    }

    /// `w_ancestor`, or `w_ancestor`cb_ok` for a control of an ancestor window
    fn class_name(&self, node: Node) -> Expr {
        let mut out: Option<Expr> = None;
        for part in named(node) {
            let (name, line) = (self.name(part), self.line(part));
            out = Some(match out {
                None => name_expr(&name, line),
                Some(o) => attr(o, &name, line),
            });
        }
        out.unwrap_or_else(|| name_expr("", self.line(node)))
    }

    fn hint(&self, node: Node, array: bool) -> Expr {
        let line = self.line(node);
        let t = name_expr(&self.name(node), line);
        match array {
            true => Expr { line, kind: ExprKind::Index(Box::new(name_expr("[]", line)), vec![t]) },
            false => t,
        }
    }

    /// `global n_cst_appmanager gnv_app`. `global w_main w_main`, which each window has, is the
    /// window itself.
    fn global_variables(&self, node: Node, body: &mut Vec<Stmt>, spaces: &mut Vec<(String, String, usize)>) {
        let ty = node.child_by_field_name("type").map(|t| self.text(t).to_lowercase()).unwrap_or_default();
        let mut out = Vec::new();
        self.variables(node, &mut out);
        for stmt in out {
            if let Stmt::Assign { targets, .. } = &stmt
                && let Some(Expr { kind: ExprKind::Name(n), .. }) = targets.first()
            {
                if n.to_lowercase() == ty {
                    continue;
                }
                spaces.push((n.clone(), SPACE.into(), 0));
            }
            body.push(stmt);
        }
    }

    fn variables(&self, node: Node, out: &mut Vec<Stmt>) {
        let ty = node.child_by_field_name("type");
        for d in named(node).into_iter().filter(|d| d.kind() == "declarator") {
            let Some(name) = d.child_by_field_name("name") else { continue };
            let array = named(d).iter().any(|c| c.kind() == "dimensions");
            let hint = ty.map(|t| self.hint(t, array));
            let value = d.child_by_field_name("value").map(|v| self.expr(v));
            for dims in named(d).into_iter().filter(|c| c.kind() == "dimensions") {
                out.extend(named(dims).into_iter().map(|e| Stmt::Expr(self.expr(e))));
            }
            out.push(Stmt::Assign { targets: vec![name_expr(&self.name(name), self.line(name))], hint, value });
        }
    }

    /// A function, an event or an `on` block, with `this` first. `body` is `None` for one that the
    /// file only declares.
    fn function(&self, node: Node, body: Option<Node>) -> Function {
        let at = node.child_by_field_name("name").map(|n| self.line(n)).unwrap_or(self.line(node));
        let mut locals = HashMap::new();
        let parameters: Vec<Node> = named(node)
            .into_iter()
            .filter(|c| c.kind() == "parameters")
            .flat_map(named)
            .filter(|p| p.kind() == "parameter")
            .collect();
        for p in &parameters {
            if let Some(n) = p.child_by_field_name("name") {
                locals.insert(self.text(n).to_lowercase(), self.text(n).to_string());
            }
        }
        if let Some(b) = body {
            let mut todo = vec![b];
            while let Some(n) = todo.pop() {
                if n.kind() == "declarator"
                    && let Some(name) = n.child_by_field_name("name")
                {
                    let text = self.text(name);
                    locals.entry(text.to_lowercase()).or_insert_with(|| text.to_string());
                }
                todo.extend(named(n));
            }
        }
        let saved = self.locals.replace(locals);
        let name = self.field_name(node, "name").unwrap_or_default();
        let global = self.kind == "srf" || children(node).iter().any(|c| c.kind() == "access" && self.text(*c).eq_ignore_ascii_case("global"));
        let mut params = if global { Vec::new() } else { vec![this_param(at)] };
        for p in &parameters {
            let Some(n) = p.child_by_field_name("name") else { continue };
            let array = named(*p).iter().any(|c| c.kind() == "dimensions");
            let hint = p.child_by_field_name("type").map(|t| self.hint(t, array));
            params.push(Param { name: self.name(n), line: self.line(n), hint, default: None, spread: false });
        }
        // The script of an event of PowerBuilder's, as `event clicked;`, does not list the
        // arguments that PowerBuilder gives it.
        if node.kind() == "event_definition" && kid(node, "parameters").is_none() {
            params.push(Param { name: "arguments".into(), line: at, hint: None, default: None, spread: true });
        }
        let returns = node.child_by_field_name("returns").map(|t| self.hint(t, false));
        let mut code = Vec::new();
        // `throws n_cst_error` is a use of it.
        for (i, c) in children(node).into_iter().enumerate() {
            if c.kind() == "throws" {
                for t in children(node).into_iter().skip(i + 1).take_while(|t| matches!(t.kind(), "identifier" | ",")) {
                    if t.kind() == "identifier" {
                        code.push(Stmt::Expr(Expr { line: self.line(t), kind: ExprKind::Other(vec![self.hint(t, false)]) }));
                    }
                }
            }
        }
        if let Some(b) = body {
            code.extend(self.block(b));
        }
        let end = if body.is_some() { self.end(node) } else { at };
        self.locals.replace(saved);
        Function { name, line: at, end, params, returns, decorators: Vec::new(), body: code, doc: None }
    }

    fn block(&self, body: Node) -> Vec<Stmt> {
        let mut out = Vec::new();
        for s in named(body) {
            self.statement(s, &mut out);
        }
        out
    }

    /// The statements of `node`'s `body` child, if it has one
    fn body_of(&self, node: Node) -> Vec<Stmt> {
        named(node).into_iter().find(|c| c.kind() == "body").map(|b| self.block(b)).unwrap_or_default()
    }

    fn statement(&self, node: Node, out: &mut Vec<Stmt>) {
        let line = self.line(node);
        let field = |f: &str| node.child_by_field_name(f).map(|n| self.expr(n));
        match node.kind() {
            "variable_declaration" => self.variables(node, out),
            "assignment" => {
                let (Some(left), Some(right)) = (field("left"), field("right")) else { return };
                let op = node.child_by_field_name("operator").map(|o| self.text(o)).unwrap_or("=");
                match op {
                    // A variable of the object, or a shared or global one, keeps its declared type.
                    _ if !self.is_local(&left) => out.push(Stmt::Expr(right)),
                    "=" => out.push(Stmt::Assign { targets: vec![left], hint: None, value: Some(right) }),
                    _ => out.push(Stmt::Change(left, right)),
                }
            }
            "increment" => {
                if let Some(target) = field("target").filter(|t| self.is_local(t)) {
                    out.push(Stmt::Change(target, Expr { line, kind: ExprKind::Plain }));
                }
            }
            "expression_statement" => {
                if let Some(e) = named(node).first() {
                    out.push(Stmt::Expr(self.expr(*e)));
                }
            }
            "return_statement" => out.push(Stmt::Return(named(node).first().map(|e| self.expr(*e)), line)),
            "exit_statement" | "continue_statement" => out.push(Stmt::Jump),
            "throw_statement" => out.push(Stmt::Raise(named(node).first().map(|e| self.expr(*e)).into_iter().collect())),
            "destroy_statement" => {
                if let Some(e) = named(node).first() {
                    out.push(Stmt::Expr(Expr { line, kind: ExprKind::Other(vec![self.expr(*e)]) }));
                }
            }
            // `call super::clicked`
            "call_statement" => {
                let Some(name) = node.child_by_field_name("name") else { return };
                let object = node.child_by_field_name("ancestor").map(|a| self.ancestor(a)).unwrap_or_else(|| name_expr("this", line));
                out.push(Stmt::Expr(call(attr(object, &self.name(name), self.line(name)), Vec::new())));
            }
            "if_statement" => out.push(self.if_statement(node)),
            "for_statement" => {
                let Some(variable) = field("variable") else { return };
                let start = field("start").unwrap_or(Expr { line, kind: ExprKind::Plain });
                match self.is_local(&variable) {
                    true => out.push(Stmt::Assign { targets: vec![variable], hint: None, value: Some(start) }),
                    false => out.push(Stmt::Expr(start)),
                }
                let test = ["end", "step"].iter().filter_map(|f| field(f)).collect();
                out.push(Stmt::While { test: Expr { line, kind: ExprKind::Other(test) }, body: self.body_of(node), other: Vec::new() });
            }
            "do_statement" => {
                let test = field("condition").unwrap_or(Expr { line, kind: ExprKind::Plain });
                out.push(Stmt::While { test, body: self.body_of(node), other: Vec::new() });
            }
            "choose_statement" => {
                if let Some(value) = field("value") {
                    out.push(Stmt::Expr(value));
                }
                let mut chain: Vec<Stmt> = Vec::new();
                for case in named(node).into_iter().filter(|c| c.kind() == "case_clause").rev() {
                    let values: Vec<Expr> = named(case).into_iter().filter(|c| c.kind() != "body").map(|v| self.expr(v)).collect();
                    let body = self.body_of(case);
                    chain = match values.is_empty() {
                        // `case else`
                        true => body,
                        false => vec![Stmt::If { test: Expr { line: self.line(case), kind: ExprKind::Other(values) }, body, other: chain }],
                    };
                }
                out.extend(chain);
            }
            "try_statement" => {
                let catches = named(node)
                    .into_iter()
                    .filter(|c| c.kind() == "catch_clause")
                    .map(|c| Catch {
                        error: c.child_by_field_name("type").map(|t| self.hint(t, false)),
                        known_as: self.field_name(c, "name"),
                        body: self.body_of(c),
                    })
                    .collect();
                let last = named(node).into_iter().find(|c| c.kind() == "finally_clause").map(|f| self.body_of(f)).unwrap_or_default();
                out.push(Stmt::Try { body: self.body_of(node), catches, other: Vec::new(), last });
            }
            // Embedded SQL, `goto`, labels and `halt` name no code.
            _ => {}
        }
    }

    /// Whether the target of an assignment is a name of the function: a parameter or a variable it
    /// declares. Other names are the object's, or shared, or global.
    fn is_local(&self, target: &Expr) -> bool {
        match &target.kind {
            ExprKind::Name(n) => self.locals.borrow().contains_key(&n.to_lowercase()),
            // `ll_rows[1] = 0`
            ExprKind::Index(of, _) => self.is_local(of),
            _ => true,
        }
    }

    fn if_statement(&self, node: Node) -> Stmt {
        let line = self.line(node);
        let test = node.child_by_field_name("condition").map(|c| self.expr(c)).unwrap_or(Expr { line, kind: ExprKind::Plain });
        let mut body = Vec::new();
        let mut other = Vec::new();
        let mut clauses = Vec::new();
        let mut after_else = false;
        for c in children(node).into_iter().skip(1) {
            match c.kind() {
                "else" => after_else = true,
                "body" => body = self.block(c),
                "elseif_clause" | "else_clause" => clauses.push(c),
                _ if c.is_named() && Some(c) != node.child_by_field_name("condition") => {
                    let into = if after_else { &mut other } else { &mut body };
                    self.statement(c, into);
                }
                _ => {}
            }
        }
        // `elseif` is an `if` inside the `else` of the one before.
        for c in clauses.into_iter().rev() {
            other = match c.kind() {
                "else_clause" => self.body_of(c),
                _ => {
                    let test = c.child_by_field_name("condition").map(|e| self.expr(e)).unwrap_or(Expr { line: self.line(c), kind: ExprKind::Plain });
                    vec![Stmt::If { test, body: self.body_of(c), other }]
                }
            };
        }
        Stmt::If { test, body, other }
    }

    /// `super`, `w_ancestor` or `w_ancestor`cb_ok` before `::`
    fn ancestor(&self, node: Node) -> Expr {
        let line = self.line(node);
        match node.kind() {
            "super" => call(name_expr("super", line), Vec::new()),
            _ => self.class_name(node),
        }
    }

    fn args(&self, node: Option<Node>) -> Vec<Expr> {
        node.map(|a| named(a).into_iter().map(|e| self.expr(e)).collect()).unwrap_or_default()
    }

    fn expr(&self, node: Node) -> Expr {
        let line = self.line(node);
        let kind = match node.kind() {
            "identifier" => ExprKind::Name(self.name(node)),
            "this" => ExprKind::Name("this".into()),
            "super" => return call(name_expr("super", line), Vec::new()),
            "parent" => return self.parent(node),
            "number" => match self.text(node).parse() {
                Ok(n) => ExprKind::Int(n),
                Err(_) => ExprKind::Plain,
            },
            "string" => ExprKind::Text(unquote(self.text(node))),
            "boolean" | "enum_value" | "date" | "time" => ExprKind::Plain,
            "parenthesized_expression" => return named(node).first().map(|e| self.expr(*e)).unwrap_or(Expr { line, kind: ExprKind::Plain }),
            "array" => ExprKind::List(named(node).into_iter().map(|e| self.expr(e)).collect()),
            "member_expression" => {
                let object = node.child_by_field_name("object").map(|o| self.expr(o)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                let name = node.child_by_field_name("name").map(|n| (self.name(n), self.line(n)));
                let (name, at) = name.unwrap_or_default();
                return attr(object, &name, at);
            }
            "index_expression" => {
                let mut parts = named(node).into_iter();
                let object = parts.next().map(|o| self.expr(o)).unwrap_or(Expr { line, kind: ExprKind::Plain });
                ExprKind::Index(Box::new(object), parts.map(|k| self.expr(k)).collect())
            }
            "call_expression" => return self.call_expression(node),
            "ancestor_call" => {
                let name = node.child_by_field_name("name").map(|n| (self.name(n), self.line(n))).unwrap_or_default();
                let function = match node.child_by_field_name("ancestor") {
                    Some(a) => attr(self.ancestor(a), &name.0, name.1),
                    // `::Clipboard(x)`: the global function
                    None => name_expr(&name.0, name.1),
                };
                return call(function, self.args(named(node).into_iter().find(|c| c.kind() == "arguments")));
            }
            "create_expression" => match node.child_by_field_name("class") {
                Some(class) => return call(name_expr(&self.name(class), self.line(class)), Vec::new()),
                // `create using ls_class`: the class is known when the code runs.
                None => ExprKind::Other(node.child_by_field_name("name").map(|n| self.expr(n)).into_iter().collect()),
            },
            "binary_expression" => {
                let (Some(left), Some(right)) = (node.child_by_field_name("left"), node.child_by_field_name("right")) else {
                    return Expr { line, kind: ExprKind::Plain };
                };
                // A long chain, as SQL built from many strings, is a list of its parts, read
                // without going deeper for each one.
                let mut spine = vec![node];
                while let Some(next) = spine.last().and_then(|n| n.child_by_field_name("left")).filter(|n| n.kind() == "binary_expression") {
                    spine.push(next);
                }
                if spine.len() > LONG_CHAIN {
                    let bottom = spine.last().and_then(|n| n.child_by_field_name("left"));
                    let parts = bottom.into_iter().chain(spine.iter().rev().filter_map(|n| n.child_by_field_name("right")));
                    return Expr { line, kind: ExprKind::Other(parts.map(|e| self.expr(e)).collect()) };
                }
                let op = node.child_by_field_name("operator").map(|o| self.text(o).to_lowercase()).unwrap_or_default();
                let op = match op.as_str() {
                    "=" => "==".to_string(),
                    "<>" => "!=".to_string(),
                    _ => op,
                };
                ExprKind::Binary(op, Box::new(self.expr(left)), Box::new(self.expr(right)))
            }
            "unary_expression" | "not_expression" => ExprKind::Other(named(node).into_iter().map(|e| self.expr(e)).collect()),
            _ => ExprKind::Other(named(node).into_iter().map(|e| self.expr(e)).collect()),
        };
        Expr { line, kind }
    }

    /// `parent` in a control's script is an object of the class it is `within`. Elsewhere it is not
    /// known.
    fn parent(&self, node: Node) -> Expr {
        let line = self.line(node);
        let mut up = node.parent();
        let mut seen_type = None;
        // The type above is the one whose events come below it in the file: find it by position.
        while let Some(n) = up {
            if n.kind() == "source_file" {
                break;
            }
            up = n.parent();
            seen_type = Some(n);
        }
        let Some(top) = seen_type else { return Expr { line, kind: ExprKind::Plain } };
        let mut sibling = top.prev_named_sibling();
        while let Some(s) = sibling {
            if s.kind() == "type_declaration" {
                return match s.child_by_field_name("parent") {
                    // An object of that class, as Java's `Outer.this`
                    Some(p) => {
                        let class = name_expr(&self.name(p), line);
                        Expr { line, kind: ExprKind::Cast(Box::new(Expr { line, kind: ExprKind::Other(Vec::new()) }), Box::new(class)) }
                    }
                    None => Expr { line, kind: ExprKind::Plain },
                };
            }
            sibling = s.prev_named_sibling();
        }
        Expr { line, kind: ExprKind::Plain }
    }

    /// `of_save()`, `dw_1.Retrieve()`, `this.event ue_check()` or `this.TriggerEvent("ue_check")`,
    /// which calls the event that the text names
    fn call_expression(&self, node: Node) -> Expr {
        let Some(name_node) = node.child_by_field_name("name") else { return Expr { line: self.line(node), kind: ExprKind::Plain } };
        let (name, at) = (self.name(name_node), self.line(name_node));
        let object = node.child_by_field_name("object").map(|o| self.expr(o));
        let args = self.args(named(node).into_iter().find(|c| c.kind() == "arguments"));
        let lower = name.to_lowercase();
        let first_text = args.first().and_then(|a| match &a.kind {
            ExprKind::Text(t) => Some(t.clone()),
            _ => None,
        });
        let event = match (lower.as_str(), &first_text) {
            ("triggerevent" | "postevent", Some(event)) => Some(self.spelled(event)),
            _ => None,
        };
        let opened = match (lower.as_str(), args.first()) {
            (o, Some(Expr { kind: ExprKind::Name(window), line })) if OPENS.contains(&o) && object.is_none() => Some((window.clone(), *line)),
            _ => None,
        };
        let function = match &object {
            Some(o) => attr(o.clone(), &name, at),
            None => name_expr(&name, at),
        };
        let as_event = named(node).iter().any(|k| k.kind() == "call_kind" && self.text(*k).eq_ignore_ascii_case("event"));
        let called = match !as_event && FUNCTION_OR_EVENT.contains(&lower.as_str()) {
            // PowerBuilder's function: the object and the arguments are still uses.
            true => Expr { line: at, kind: ExprKind::Other(object.clone().into_iter().chain(args).collect()) },
            false => call(function, args),
        };
        let mut hidden = Vec::new();
        if let Some(event) = event {
            let target = object.unwrap_or_else(|| name_expr("this", at));
            hidden.push(call(attr(target, &event, at), Vec::new()));
        }
        if let Some((window, line)) = opened {
            hidden.push(call(attr(name_expr(&window, line), "open", line), Vec::new()));
        }
        if hidden.is_empty() {
            return called;
        }
        hidden.insert(0, called);
        Expr { line: at, kind: ExprKind::Other(hidden) }
    }
}

/// The class that is the object: the one declared `global`, or else the first
fn main_of(main: Option<usize>, classes: &[Building]) -> Option<usize> {
    main.or((!classes.is_empty()).then_some(0))
}

fn last_line(body: &[Stmt]) -> Line {
    body.iter()
        .map(|s| match s {
            Stmt::Function(f) => f.end,
            Stmt::Class(c) => c.end,
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

/// The text of a string: `~"` is `"`, and a line that ends with `&` goes on.
fn unquote(text: &str) -> String {
    let inner = text.get(1..text.len().saturating_sub(1)).unwrap_or("");
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '~' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => {}
            },
            '&' if chars.peek().is_some_and(|n| matches!(n, '\r' | '\n' | ' ' | '\t')) && inner_rest_is_break(&mut chars) => {}
            c => out.push(c),
        }
    }
    out
}

/// After `&`: whether only spaces and a new line follow, which it then skips
fn inner_rest_is_break(chars: &mut std::iter::Peekable<std::str::Chars>) -> bool {
    let rest: String = chars.clone().take_while(|c| *c != '\n').collect();
    if !rest.trim().is_empty() {
        return false;
    }
    for c in chars.by_ref() {
        if c == '\n' {
            break;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(source: &str, kind: &str) -> Module {
        let spellings = spellings([source]);
        read(source, kind, &spellings).unwrap()
    }

    fn class(m: &Module) -> &Class {
        m.body.iter().find_map(|s| if let Stmt::Class(c) = s { Some(c) } else { None }).unwrap()
    }

    fn functions(c: &Class) -> Vec<&str> {
        c.body.iter().filter_map(|s| if let Stmt::Function(f) = s { Some(f.name.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_datawindow_gives_the_tables_of_its_sql() {
        let text = "release 12.5;\r\ntable(column=(type=long name=gate_id dbname=\"gates.gate_id\" )\r\n retrieve=\"  SELECT gates.gate_id,\r\n         gates.name\r\n    FROM gates\r\n   WHERE gates.depth > :ad_depth\" update=\"gates\" updatewhere=1 )\r\n";
        let m = datawindow(text);
        let tables: Vec<_> = m.tables.iter().map(|t| (t.name.as_str(), t.line, t.how)).collect();
        assert_eq!(tables, [("gates", 5, TableHow::Read), ("gates", 6, TableHow::Write)]);
        let columns: Vec<_> = m.columns.iter().map(|c| (c.name.as_str(), c.line)).collect();
        assert_eq!(columns, [("gate_id", 3), ("name", 4), ("depth", 6)]);
        // PowerBuilder's own form names each table and each column that is shown.
        let own = "table(column=(type=long name=gate_id dbname=\"openings.gate_id\" )\n retrieve=\"PBSELECT( VERSION(400) TABLE(NAME=~\"openings~\" ) COLUMN(NAME=~\"openings.gate_id~\")WHERE(    EXP1 =~\"~~~\"openings~~~\".~~~\"opened_at~~~\"~\"   OP =~\">~\"    EXP2 =~\":ad_day~\" ) ) \" )\n";
        let m = datawindow(own);
        assert_eq!(m.tables.iter().map(|t| (t.name.as_str(), t.line, t.how)).collect::<Vec<_>>(), [("openings", 2, TableHow::Read)]);
        assert_eq!(m.columns.iter().map(|c| (c.name.as_str(), c.tables.clone())).collect::<Vec<_>>(), [("gate_id", vec![vec!["openings".to_string()]])]);
        // One that is filled by code has no SQL.
        assert!(datawindow("table(column=(type=long name=a dbname=\"a\" )\n )\n").tables.is_empty());
    }

    #[test]
    fn a_window_holds_its_controls_and_their_events() {
        let source = "forward\nglobal type w_dock from w_base\nend type\ntype cb_moor from commandbutton within w_dock\nend type\nend forward\n\nglobal type w_dock from w_base\nevent ue_tide ( string as_when )\ncb_moor cb_moor\nend type\nglobal w_dock w_dock\n\ntype variables\nProtected:\nn_cst_rope inv_rope\nend variables\n\nforward prototypes\npublic function integer of_Moor (long al_berth)\nend prototypes\n\npublic function integer of_Moor (long al_berth);inv_rope.of_tie(al_berth)\nreturn 1\nend function\n\ntype cb_moor from commandbutton within w_dock\nend type\n\nevent clicked;call super::clicked;OF_MOOR(1)\nparent.TriggerEvent(\"UE_TIDE\")\nend event\n";
        let m = module(source, "srw");
        assert_eq!(m.spaces, vec![("w_dock".to_string(), SPACE.to_string(), 0)]);
        let c = class(&m);
        assert!(matches!(&c.bases[0].value.kind, ExprKind::Name(n) if n == "w_base"));
        let fs = functions(c);
        assert_eq!(fs, ["of_Moor", "ue_tide"]);
        let control = c.body.iter().find_map(|s| if let Stmt::Class(k) = s { Some(k) } else { None }).unwrap();
        assert_eq!(control.name, "cb_moor");
        let Stmt::Function(clicked) = &control.body[0] else { panic!() };
        // `OF_MOOR` is written as declared, and `parent.TriggerEvent("UE_TIDE")` calls `ue_tide` of the window.
        let text = format!("{:?}", clicked.body);
        assert!(text.contains("\"of_Moor\"") && text.contains("\"ue_tide\"") && text.contains("\"w_dock\""), "{text}");
        assert!(!m.has_errors);
    }

    #[test]
    fn a_global_function_and_global_variables_are_in_the_space() {
        let m = module("global type f_tide from function_object\nend type\n\nforward prototypes\nglobal function long f_tide (string as_port)\nend prototypes\n\nglobal function long f_tide (string as_port);return len(as_port)\nend function\n", "srf");
        assert_eq!(m.spaces, vec![("f_tide".to_string(), SPACE.to_string(), 0)]);
        let Stmt::Function(f) = &m.body[1] else { panic!("{:?}", m.body) };
        assert_eq!((f.name.as_str(), f.params.len()), ("f_tide", 1));
        let m = module("forward\nglobal type harbor from application\nend type\nglobal n_cst_tr sqlca\nend forward\n\nglobal variables\nn_cst_app gnv_app\nend variables\n\nglobal type harbor from application\nend type\nglobal harbor harbor\n", "sra");
        let names: Vec<&str> = m.spaces.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(names, ["sqlca", "gnv_app", "harbor"]);
    }

    #[test]
    fn statements_and_calls() {
        let source = "global type n_ship from nonvisualobject\nend type\n\nforward prototypes\npublic subroutine of_sail ()\nend prototypes\n\npublic subroutine of_sail ();n_crane lnv_crane\nlong ll_i\nlnv_crane = create n_crane\nFOR ll_i = 1 TO 3\n\tlnv_crane.Post Event ue_lift(ll_i)\nNEXT\nif isvalid(lnv_crane) then destroy lnv_crane\nchoose case ll_i\n\tcase 1 to 2\n\t\tsuper::of_sail()\n\tcase else\n\t\tOpen(w_dock)\nend choose\nSELECT id INTO :ll_i FROM ship;\nend subroutine\n";
        let m = module(source, "sru");
        assert!(!m.has_errors);
        let c = class(&m);
        let Stmt::Function(f) = &c.body[0] else { panic!() };
        let text = format!("{:?}", f.body);
        for want in ["\"ue_lift\"", "\"n_crane\"", "\"super\"", "\"open\"", "\"w_dock\""] {
            assert!(text.contains(want), "{want} in {text}");
        }
    }

    #[test]
    fn the_object_is_the_global_type_and_holds_its_structures() {
        let source = "forward\nglobal type n_berth from nonvisualobject\nend type\ntype os_slot from structure within n_berth\nend type\nend forward\n\ntype os_slot from structure\n\tlong\t\tll_depth\nend type\n\nglobal type n_berth from nonvisualobject\nend type\n";
        let m = module(source, "sru");
        let c = class(&m);
        assert_eq!(c.name, "n_berth");
        let Some(Stmt::Class(slot)) = c.body.first() else { panic!("{:?}", c.body) };
        assert_eq!((slot.name.as_str(), slot.body.len()), ("os_slot", 1));
    }

    #[test]
    fn a_function_object_under_another_name_offers_nothing() {
        let m = module("global type f_tide_old from function_object\nend type\n\nforward prototypes\nglobal function long f_tide (string as_port)\nend prototypes\n\nglobal function long f_tide (string as_port);return 0\nend function\n", "srf");
        assert!(m.spaces.is_empty());
        assert!(matches!(&m.body[1], Stmt::Function(f) if f.name == "f_tide"));
    }

    #[test]
    fn a_call_over_two_lines_has_its_arguments_only() {
        let m = module("global type n_ship from nonvisualobject\nend type\n\nforward prototypes\npublic subroutine of_sail ()\nend prototypes\n\npublic subroutine of_sail ();of_dock(1, & // the berth\n\t2)\nend subroutine\n", "sru");
        let Stmt::Function(f) = &class(&m).body[0] else { panic!() };
        let Some(Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. })) = f.body.first() else { panic!("{:?}", f.body) };
        assert_eq!(args.len(), 2);
    }

    #[test]
    fn a_very_long_chain_does_not_go_deep() {
        let terms: Vec<String> = (0..20_000).map(|i| format!("ls_{i}")).collect();
        let source = format!("global type n_sql from nonvisualobject\nend type\n\nforward prototypes\npublic subroutine of_sql ()\nend prototypes\n\npublic subroutine of_sql ();string ls_sql\nls_sql = {} + of_where()\nend subroutine\n", terms.join(" + &\n"));
        let m = module(&source, "sru");
        let Stmt::Function(f) = &class(&m).body[0] else { panic!() };
        let value = f.body.iter().find_map(|s| match s {
            Stmt::Assign { value: Some(Expr { kind: ExprKind::Other(parts), .. }), .. } => Some(parts),
            _ => None,
        });
        let Some(parts) = value else { panic!("no list") };
        assert_eq!(parts.len(), 20_001);
        assert!(matches!(&parts[20_000].kind, ExprKind::Call(..)));
    }

    #[test]
    fn strings_lose_their_quotes_and_escapes() {
        assert_eq!(unquote("\"a ~\"b~\" c\""), "a \"b\" c");
        assert_eq!(unquote("'one &\r\n two'"), "one  two");
    }
}
