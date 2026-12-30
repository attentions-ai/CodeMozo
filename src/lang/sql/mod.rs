//! Reads SQL: the tables that `.sql` files define, and the tables that SQL names, in `.sql` files
//! and in the strings of code.

use crate::facts::{Arg, ColumnDef, ColumnUse, Expr, ExprKind, Function, Line, Module, Part, Stmt, TableDef, TableHow, TableUse};
use anyhow::{Result, anyhow};
use std::collections::HashMap;
use tree_sitter::{Language, Node, Parser};

mod columns;
use super::{Spec, large, one};

pub static SPEC: Spec = Spec {
    name: "SQL",
    claims: |name| name.ends_with(".sql"),
    // A large file is data, as a dump.
    skip: |_, file| large(file),
    read: |source, _| one(read(source)),
    mark: "  -- ",
    finds_sql: false,
    // SQL has no imports.
    hides: |_, _| true,
    ..Spec::DEFAULT
};


fn language() -> Language {
    Language::new(tree_sitter_sequel::LANGUAGE)
}

/// What a value put into the text of SQL becomes, as `{table}` in `f"SELECT * FROM {table}"`. A
/// table of that name is no table of the code.
const VALUE: &str = "codemozo_value";

/// Reads a `.sql` file: its tables, views, functions and procedures, and the tables its SQL names.
pub fn read(source: &str) -> Result<Module> {
    let mut found = Found::default();
    let has_errors = read_sql(source, 1, &mut found).ok_or_else(|| anyhow!("SQL could not be read"))?;
    let mut module = Module { lines: source.lines().count() as Line, has_errors, ..Module::default() };
    module.table_defs = found.defs;
    module.tables = found.uses;
    module.column_defs = found.column_defs;
    module.columns = found.columns;
    module.body = found.functions.into_iter().map(Stmt::Function).collect();
    Ok(module)
}

#[derive(Default)]
struct Found {
    defs: Vec<TableDef>,
    uses: Vec<TableUse>,
    column_defs: Vec<ColumnDef>,
    columns: Vec<ColumnUse>,
    functions: Vec<Function>,
}

/// Reads SQL that starts at line `first`. The body of a function in dollar quotes, as
/// `$body$ ... $body$`, is in a language of its own, as PL/pgSQL, so each statement in it is read
/// alone. Gives whether some of the SQL could not be read, or `None` when none could.
fn read_sql(text: &str, first: Line, found: &mut Found) -> Option<bool> {
    let (outer, bodies) = dollar_bodies(text);
    let mut parser = Parser::new();
    parser.set_language(&language()).ok()?;
    let tree = parser.parse(&outer, None)?;
    match tree.root_node().has_error() {
        false => walk(tree.root_node(), &outer, first, found, &mut Vec::new()),
        // A statement that the grammar cannot read can hide the ones after it, so each is read alone.
        true => {
            for (at, piece) in split_statements(&outer) {
                read_piece(&mut parser, piece, first + outer[..at].matches('\n').count() as Line, found);
            }
        }
    }
    named_by_words(&outer, first, false, found);
    for (start, body) in bodies {
        let line = first + text[..start].matches('\n').count() as Line;
        named_by_words(body, line, false, found);
        for (at, statement) in statements(body) {
            let line = line + body[..at].matches('\n').count() as Line;
            if let Some(tree) = parser.parse(statement, None) {
                walk(tree.root_node(), statement, line, found, &mut Vec::new());
            }
        }
    }
    Some(tree.root_node().has_error())
}

/// The text with the body inside each pair of dollar quotes blanked, keeping its lines, and each
/// body with where it starts
fn dollar_bodies(text: &str) -> (String, Vec<(usize, &str)>) {
    let mut outer = String::with_capacity(text.len());
    let mut bodies = Vec::new();
    let mut done = 0;
    let mut from = 0;
    while let Some(at) = text[from..].find('$').map(|i| from + i) {
        let tag_end = text[at + 1..].find(|c: char| !(c.is_alphanumeric() || c == '_')).map(|i| at + 1 + i);
        let opens = tag_end.filter(|&e| text[e..].starts_with('$') && !text[at + 1..e].starts_with(|c: char| c.is_ascii_digit()));
        let Some(tag_end) = opens else {
            from = at + 1;
            continue;
        };
        let tag = &text[at..=tag_end];
        let start = tag_end + 1;
        let Some(close) = text[start..].find(tag).map(|i| start + i) else { break };
        outer.push_str(&text[done..start]);
        outer.extend(text[start..close].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        bodies.push((start, &text[start..close]));
        done = close;
        from = close + tag.len();
    }
    outer.push_str(&text[done..]);
    (outer, bodies)
}

/// The words of SQL, each with where it starts. A name keeps its dots and its quotes, as
/// `harbor."Gates"`. Comments and the texts in single quotes are left out. Any other sign is a
/// word of its own.
fn words(text: &str) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = text[i..].find('\n').map_or(bytes.len(), |e| i + e);
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = text[i..].find("*/").map_or(bytes.len(), |e| i + e + 2);
        } else if c == b'\'' {
            i = text[i + 1..].find('\'').map_or(bytes.len(), |e| i + e + 2);
            out.push((i.min(bytes.len()), "''"));
        } else if c.is_ascii_alphabetic() || matches!(c, b'_' | b'"' | b'[' | b'`' | b'@' | b'#') {
            let start = i;
            let mut quote = None;
            while i < bytes.len() {
                let c = bytes[i];
                match quote {
                    Some(end) if c == end => quote = None,
                    Some(_) => {}
                    None if c == b'"' || c == b'`' => quote = Some(c),
                    None if c == b'[' => quote = Some(b']'),
                    None if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'@' | b'#' | b'$') => {}
                    None => break,
                }
                i += 1;
            }
            out.push((start, &text[start..i]));
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else {
            let end = (i + 1..=bytes.len()).find(|e| text.is_char_boundary(*e)).unwrap_or(bytes.len());
            out.push((i, &text[i..end]));
            i = end;
        }
    }
    out
}

/// A name of SQL without its quotes, as `harbor.gates` of `[harbor].[gates]`. None when it is
/// no name, as a variable `@sql` or a sign.
fn plain_name(word: &str) -> Option<String> {
    let name: String = word.chars().filter(|c| !matches!(c, '"' | '`' | '[' | ']')).collect();
    let fine = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && !name.ends_with('.') && !name.contains(VALUE);
    fine.then_some(name)
}

/// What SQL names in ways that the grammar does not read, found by its words.
///
/// - `CREATE TABLE openings_2024 PARTITION OF openings ...`: the new table is a part of
///   `openings`, so it names that table as a foreign key names one.
/// - `CALL open_gate(3)`, and SQL Server's `EXEC open_gate 3` and `EXECUTE open_gate`, call a
///   procedure. `EXECUTE` of PL/pgSQL runs a text, and `EXEC (@sql)` a variable: they name none.
///
/// `strict` is for a text of code, which may not be SQL at all: the call must be the whole text.
fn named_by_words(text: &str, first: Line, strict: bool, found: &mut Found) {
    const BEFORE_CALL: [&str; 8] = [";", "begin", "then", "else", "loop", "do", "as", "go"];
    const NOT_A_NAME: [&str; 8] = ["function", "procedure", "immediate", "format", "as", "on", "sp_executesql", "using"];
    let words = words(text);
    let lower: Vec<String> = words.iter().map(|(_, w)| w.to_lowercase()).collect();
    let line = |at: usize| first + text[..at].matches('\n').count() as Line;
    let mut create_table = false;
    for i in 0..words.len() {
        let starts = i == 0 || BEFORE_CALL.contains(&lower[i - 1].as_str());
        match lower[i].as_str() {
            ";" => create_table = false,
            "create" if starts => create_table = lower[i + 1..].iter().take(6).take_while(|w| *w != ";").any(|w| w == "table"),
            "partition" if create_table && lower.get(i + 1).is_some_and(|w| w == "of") => {
                if let Some(name) = words.get(i + 2).and_then(|(_, w)| plain_name(w)) {
                    found.uses.push(TableUse { name, line: line(words[i + 2].0), how: TableHow::Refers });
                }
            }
            "call" | "exec" | "execute" if starts && (!strict || i == 0) => {
                // `EXEC @result = open_gate 3` keeps what the procedure gives back.
                let at = match (lower.get(i + 1), lower.get(i + 2)) {
                    (Some(var), Some(eq)) if lower[i] != "call" && var.starts_with('@') && eq == "=" => i + 3,
                    _ => i + 1,
                };
                let Some((start, word)) = words.get(at) else { continue };
                let Some(name) = plain_name(word).filter(|n| !NOT_A_NAME.contains(&n.to_lowercase().as_str())) else { continue };
                let then = lower.get(at + 1).map(String::as_str);
                let fits = match lower[i].as_str() {
                    "call" => then == Some("("),
                    // After the name come the values, or nothing. A word there is prose, or PL/pgSQL.
                    _ => then.is_none_or(|t| !t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '.') || t == "''"),
                };
                if fits {
                    found.uses.push(TableUse { name, line: line(*start), how: TableHow::Calls });
                }
            }
            _ => {}
        }
    }
}

/// Reads a statement that is read alone. When the grammar cannot read it, it is read again without
/// the brackets of its joins, as Postgres prints its views, or else split where a line starts a new
/// statement that nothing ended, as T-SQL scripts can.
fn read_piece(parser: &mut Parser, piece: &str, line: Line, found: &mut Found) {
    let Some(tree) = parser.parse(piece, None) else { return };
    if tree.root_node().has_error() {
        if let Some(plain) = join_brackets(piece) {
            if let Some(again) = parser.parse(&plain, None).filter(|t| !t.root_node().has_error()) {
                return walk(again.root_node(), &plain, line, found, &mut Vec::new());
            }
        }
        let starts = new_statements(piece);
        if !starts.is_empty() {
            let bounds: Vec<usize> = std::iter::once(0).chain(starts).chain([piece.len()]).collect();
            for pair in bounds.windows(2) {
                let lines = piece[..pair[0]].matches('\n').count() as Line;
                read_piece(parser, &piece[pair[0]..pair[1]], line + lines, found);
            }
            return;
        }
    }
    walk(tree.root_node(), piece, line, found, &mut Vec::new());
}

/// Where lines start with `CREATE`, `ALTER` or `DROP`, past the first line: words that start a
/// statement, never one that goes on
fn new_statements(piece: &str) -> Vec<usize> {
    let mut at = 0;
    let mut starts = Vec::new();
    for l in piece.split_inclusive('\n') {
        let word = l.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default();
        if at > 0 && ["create", "alter", "drop"].iter().any(|w| word.eq_ignore_ascii_case(w)) {
            starts.push(at);
        }
        at += l.len();
    }
    starts
}

/// The SQL with the brackets that only hold joins blanked, as in `FROM ((a JOIN b ON x) JOIN c ON y)`,
/// keeping every other character in its place. `None` when there are none.
fn join_brackets(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = bytes.to_vec();
    // Each open bracket, and whether it holds joins; and what came last: a word, or a bracket that
    // holds joins
    let mut open: Vec<(usize, bool)> = Vec::new();
    let (mut word, mut joins_open) = (String::new(), false);
    let mut blanked = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'\'' | b'"' | b'`' => {
                i += 1;
                while i < bytes.len() && bytes[i] != c {
                    i += 1;
                }
                (word, joins_open) = (String::from("_"), false);
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'(' => {
                let after = text[i + 1..].trim_start();
                let query = ["select", "with", "values"].iter().any(|w| after.get(..w.len()).is_some_and(|start| start.eq_ignore_ascii_case(w)));
                let joins = !query && (joins_open || word == "from" || word == "join");
                open.push((i, joins));
                (word, joins_open) = (String::new(), joins);
            }
            b')' => {
                if let Some((at, true)) = open.pop() {
                    (out[at], out[i]) = (b' ', b' ');
                    blanked = true;
                }
                (word, joins_open) = (String::from(")"), false);
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                (word, joins_open) = (text[start..i].to_ascii_lowercase(), false);
                continue;
            }
            c if c.is_ascii_whitespace() => {}
            _ => (word, joins_open) = (String::new(), false),
        }
        i += 1;
    }
    // Only brackets were changed, so the text is still UTF-8.
    blanked.then(|| String::from_utf8(out).ok()).flatten()
}

/// The statements of SQL, each with where it starts: split at each `;` outside quotes and comments,
/// and at T-SQL's `GO` on a line of its own
fn split_statements(text: &str) -> Vec<(usize, &str)> {
    fn cut<'t>(text: &'t str, from: usize, to: usize, out: &mut Vec<(usize, &'t str)>) {
        if text[from..to].trim().len() > 1 {
            out.push((from, &text[from..to]));
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut start) = (0, 0);
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' | b'`' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map_or(bytes.len(), |e| i + 2 + e + 2);
                continue;
            }
            b';' => {
                cut(text, start, i + 1, &mut out);
                start = i + 1;
            }
            b'\n' => {
                let next = text[i + 1..].find('\n').map_or(text.len(), |e| i + 1 + e);
                if text[i + 1..next].trim().eq_ignore_ascii_case("go") {
                    cut(text, start, i + 1, &mut out);
                    start = next;
                    i = next;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    cut(text, start, text.len(), &mut out);
    out
}

/// The statements of a body, as PL/pgSQL's, each from its first word of SQL to its `;`, with where
/// it starts. What comes before that word, as `BEGIN` or `RETURN (`, is left out.
fn statements(body: &str) -> Vec<(usize, &str)> {
    const FIRST: [&str; 10] = ["select", "insert", "update", "delete", "with", "merge", "create", "alter", "drop", "truncate"];
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let (mut i, mut first) = (0, None);
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b';' => {
                if let Some(f) = first.take() {
                    out.push((f, &body[f..i]));
                }
            }
            c if first.is_none() && c.is_ascii_alphabetic() && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')) => {
                let end = body[i..].find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(body.len(), |e| i + e);
                if FIRST.contains(&body[i..end].to_lowercase().as_str()) {
                    first = Some(i);
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(f) = first {
        out.push((f, &body[f..]));
    }
    out
}

/// The name of a table or a function as written, as `harbor.berths`, without quotes
fn name_of(reference: Node, source: &str) -> String {
    let mut cursor = reference.walk();
    reference
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "identifier")
        .map(|c| source[c.byte_range()].trim_matches(['"', '`', '[', ']']).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

fn first_reference(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|c| c.kind() == "object_reference")
}

/// `ctes` holds the names that `WITH` gives the statements being read, which are no tables.
fn walk<'s>(node: Node, source: &'s str, first: Line, found: &mut Found, ctes: &mut Vec<String>) {
    let line = |n: Node| first + n.start_position().row as Line;
    let end = |n: Node| first + n.end_position().row as Line;
    let kept = ctes.len();
    let outermost = |n: Node| std::iter::successors(n.parent(), |p| p.parent()).all(|p| p.kind() != "statement");
    if node.kind() == "statement" && outermost(node) {
        columns::read(node, source, first, found);
    }
    if node.kind() == "statement" {
        let mut cursor = node.walk();
        for cte in node.named_children(&mut cursor).filter(|c| c.kind() == "cte") {
            let mut inner = cte.walk();
            if let Some(name) = cte.named_children(&mut inner).find(|c| c.kind() == "identifier") {
                ctes.push(source[name.byte_range()].trim_matches('"').to_lowercase());
            }
        }
    }
    match node.kind() {
        "create_table" | "create_view" | "create_materialized_view" => {
            if let Some(r) = first_reference(node) {
                let stmt = node.parent().filter(|p| p.kind() == "statement").unwrap_or(node);
                let name = name_of(r, source);
                if !name.contains(VALUE) {
                    found.defs.push(TableDef { name, line: line(r), end: end(stmt) });
                }
            }
        }
        // A create that the grammar could not read in full, as `CREATE TEMP TABLE t ()`, still has
        // its words and its name.
        "ERROR" => {
            if let Some(r) = created(node) {
                let name = name_of(r, source);
                if !name.is_empty() && !name.contains(VALUE) {
                    found.defs.push(TableDef { name, line: line(r), end: end(node) });
                }
            }
        }
        "create_function" | "create_procedure" => {
            if let Some(r) = first_reference(node) {
                let name = name_of(r, source);
                let name = name.rsplit('.').next().unwrap_or(&name).to_string();
                found.functions.push(Function {
                    name,
                    line: line(r),
                    end: end(node),
                    params: Vec::new(),
                    returns: None,
                    decorators: Vec::new(),
                    body: Vec::new(),
                    doc: None,
                });
            }
        }
        "object_reference" => {
            if let Some(how) = node.parent().and_then(|p| how_used(p, node)) {
                let name = name_of(node, source);
                // A schema that the code puts in, as `"${db}"."answer"`, leaves the table.
                let name = match name.rsplit_once('.') {
                    Some((schema, table)) if schema.contains(VALUE) && !table.contains(VALUE) => table.to_string(),
                    _ => name,
                };
                let cte = !name.contains('.') && ctes.contains(&name.to_lowercase());
                if !name.is_empty() && !cte && !name.contains(VALUE) {
                    found.uses.push(TableUse { name, line: line(node), how });
                }
            }
        }
        // In a part the grammar could not read, a table named with a word of SQL, as `language`, is
        // read as that word. After `REFERENCES` it can only be the table.
        kind if kind.starts_with("keyword_") && node.prev_sibling().is_some_and(|b| b.kind() == "keyword_references") => {
            let name = source[node.byte_range()].trim_matches(['"', '`']).to_string();
            found.uses.push(TableUse { name, line: line(node), how: TableHow::Refers });
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk(child, source, first, found, ctes);
    }
    ctes.truncate(kept);
}

/// The name in `CREATE [OR REPLACE] [TEMP] TABLE [IF NOT EXISTS] name`, when these are the first
/// parts of a piece the grammar could not read
fn created(node: Node) -> Option<Node> {
    const BEFORE: [&str; 11] = [
        "keyword_or", "keyword_replace", "keyword_temp", "keyword_temporary", "keyword_unlogged", "keyword_if",
        "keyword_not", "keyword_exists", "keyword_global", "keyword_local", "keyword_materialized",
    ];
    let mut cursor = node.walk();
    let mut parts = node.children(&mut cursor);
    if parts.next()?.kind() != "keyword_create" {
        return None;
    }
    let mut table = false;
    for part in parts {
        match part.kind() {
            "keyword_table" | "keyword_view" => table = true,
            "object_reference" if table => return Some(part),
            kind if BEFORE.contains(&kind) => {}
            _ => return None,
        }
    }
    None
}

/// How SQL uses the table that `reference`, a child of `parent`, names. `None` when it is no table.
fn how_used(parent: Node, reference: Node) -> Option<TableHow> {
    // Only a reference that is a child of its own, not a field of one, as a column's type
    let mut cursor = parent.walk();
    let at = parent.children(&mut cursor).position(|c| c.id() == reference.id())?;
    if parent.field_name_for_child(at as u32).is_some() {
        return None;
    }
    let grand = parent.parent().map(|g| g.kind()).unwrap_or_default();
    // `REFERENCES t` says so wherever it is, in pieces the grammar could not read too.
    if reference.prev_sibling().map(|b| b.kind()) == Some("keyword_references") {
        return Some(TableHow::Refers);
    }
    match parent.kind() {
        "relation" if grand == "update" => Some(TableHow::Write),
        "relation" => Some(TableHow::Read),
        // `DELETE FROM t`: the table is right inside `FROM`, without a relation
        "from" => Some(TableHow::Write),
        "insert" => Some(TableHow::Write),
        "alter_table" | "drop_table" | "create_index" | "create_trigger" | "comment_statement" | "alter_view"
        | "drop_view" | "alter_materialized_view" | "drop_materialized_view" | "refresh_materialized_view"
        | "rename_object" => Some(TableHow::Change),
        "column_definition" | "constraint" => Some(TableHow::Refers),
        // SQL that the code finishes later, as `"INSERT INTO t VALUES " + rows`, which the grammar
        // cannot read: the words before the name still say what it is.
        "ERROR" => {
            // The two words before the name, past `ONLY` and `IF EXISTS`
            let skip = ["keyword_only", "keyword_if", "keyword_not", "keyword_exists"];
            let words: Vec<&str> = std::iter::successors(reference.prev_sibling(), |b| b.prev_sibling())
                .map(|b| b.kind())
                .filter(|k| !skip.contains(k))
                .take(2)
                .collect();
            match (words.first().copied(), words.get(1).copied()) {
                (Some("keyword_into"), Some("keyword_insert" | "keyword_merge"))
                | (Some("keyword_from"), Some("keyword_delete"))
                | (Some("keyword_update" | "keyword_truncate"), _)
                | (Some("keyword_table"), Some("keyword_truncate")) => Some(TableHow::Write),
                (Some("keyword_table"), Some("keyword_alter" | "keyword_drop")) => Some(TableHow::Change),
                (Some("keyword_from" | "keyword_join" | "keyword_using"), _) => Some(TableHow::Read),
                _ => None,
            }
        }
        // `MERGE INTO t USING s` and `TRUNCATE t, u` are written right inside the statement.
        "statement" => {
            let first = parent.child(0).map(|c| c.kind()).unwrap_or_default();
            let before = reference.prev_sibling().map(|c| c.kind()).unwrap_or_default();
            match (first, before) {
                ("keyword_truncate", _) => Some(TableHow::Write),
                ("keyword_merge", "keyword_into") => Some(TableHow::Write),
                ("keyword_merge", "keyword_using") => Some(TableHow::Read),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The first words of SQL, and a word that must come after each
const STARTS: [(&str, &[&str]); 10] = [
    ("select", &["from"]),
    ("insert", &["into"]),
    ("update", &["set"]),
    ("delete", &["from"]),
    ("with", &["select", "insert", "update", "delete"]),
    ("create", &["table", "view", "index", "function", "procedure", "trigger"]),
    ("alter", &["table", "view"]),
    ("drop", &["table", "view", "index"]),
    ("merge", &["into", "using"]),
    ("truncate", &[]),
];

/// Whether text starts as SQL that names a table, as `SELECT ... FROM`
fn looks_like_sql(text: &str) -> bool {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).take(400).map(str::to_lowercase).collect();
    let Some(first) = words.first() else { return false };
    // A word that must come after the first, when there is one: `TRUNCATE t` needs none.
    let after = |then: &[&str]| match then.is_empty() {
        true => words.len() > 1,
        false => words[1..].iter().any(|w| then.contains(&w.as_str())),
    };
    STARTS.iter().any(|(start, then)| first == start && after(then))
}

/// Takes the values out of SQL that code sends, as `%s`, `%(name)s`, `:name`, `?` and `@name`, so
/// that the grammar reads the rest. The lines stay where they are.
fn without_values(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        let before = if i > 0 { chars[i - 1] } else { ' ' };
        match c {
            // `%s`, `%d` and `%(name)s`
            '%' if next == '(' => {
                let close = chars[i..].iter().position(|&c| c == ')').map_or(chars.len(), |p| i + p);
                out.push('0');
                i = (close + 2).min(chars.len());
                continue;
            }
            '%' if matches!(next, 's' | 'd' | 'f' | 'b') => {
                out.push('0');
                i += 2;
                continue;
            }
            // `:name`, but not the cast `::int`
            ':' if next.is_alphabetic() && before != ':' => out.push(' '),
            '?' | '@' => out.push(if c == '?' { '0' } else { ' ' }),
            // `{table}` in text that `.format()` fills
            '{' => {
                let close = chars[i..].iter().position(|&c| c == '}' || c == '\n').map_or(chars.len(), |p| i + p);
                if chars.get(close) == Some(&'}') {
                    out.push_str(VALUE);
                    i = close + 1;
                    continue;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// The tables that a text of SQL defines and names, when it is SQL. `first` is the line where the
/// text starts.
fn read_text(text: &str, first: Line, found: &mut Found) {
    if !looks_like_sql(text) {
        // A text that is only the call of a procedure, as `CALL open_gate(%s)`
        let start = text.trim_start().split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or("").to_lowercase();
        if matches!(start.as_str(), "call" | "exec" | "execute") {
            named_by_words(&without_values(text), first, true, found);
        }
        return;
    }
    read_sql(&without_values(text), first, found);
}

/// Adds what a text of SQL names to a module. `first` is the line where the text starts. It is for
/// a file that keeps SQL in a form of its own, as a DataWindow of PowerBuilder.
pub fn text_into(module: &mut Module, text: &str, first: Line) {
    let mut found = Found::default();
    read_text(text, first, &mut found);
    module.tables.extend(found.uses);
    module.columns.extend(found.columns);
}

/// Finds the SQL in the strings of a file of code, and Alembic's changes to tables, as
/// `op.create_table("berths", ...)`.
pub fn find(module: &mut Module) {
    let mut found = Found::default();
    in_body(&module.body, &mut found);
    module.table_defs.extend(found.defs);
    module.tables.extend(found.uses);
    module.column_defs.extend(found.column_defs);
    module.columns.extend(found.columns);
}

/// The rows that a query gives: the columns that its SQL names, and its tables when it takes
/// every column with `*`
#[derive(Clone, PartialEq)]
struct Query {
    columns: Vec<ColumnUse>,
    /// The tables that `SELECT *` reads, or none when the columns are listed
    star: Vec<String>,
}

/// What a function knows about its queries at one place, by the name of the variable
#[derive(Clone, Default, PartialEq)]
struct Rows {
    /// The query that a cursor or a connection ran last
    ran: HashMap<String, Query>,
    /// The variables that hold a row, or the rows, of a query
    rows: HashMap<String, Query>,
    /// The variables that hold the text of a query
    texts: HashMap<String, Query>,
}

/// Python: a quoted key of a row is a column of the query that gave the row, as `row["depth"]`
/// after `cur.execute("SELECT depth FROM gates")` and `row = cur.fetchone()`. The row must come
/// from a query of the same function, through `execute`, the fetches, and a loop over the rows.
/// A dict that no query gave is no row, whatever its keys are, and a query that ran inside an
/// `if` or a loop is not the one that is known to have run after it.
pub fn row_keys(module: &mut Module) {
    let mut found = Found::default();
    rows_in(&module.body, &mut Rows::default(), &mut found);
    module.columns.extend(found.columns);
}

/// The query of a text of SQL that reads rows
fn query_of(text: &str, first: Line) -> Option<Query> {
    let lower = text.trim_start().to_lowercase();
    if !(lower.starts_with("select") || lower.starts_with("with")) {
        return None;
    }
    let mut found = Found::default();
    read_text(text, first, &mut found);
    let read: Vec<String> = found.uses.iter().filter(|u| u.how == TableHow::Read).map(|u| u.name.clone()).collect();
    if read.is_empty() || found.uses.len() != read.len() {
        return None;
    }
    // `SELECT *` or `SELECT g.*`, in a query that is not put together from others
    let listed = lower.strip_prefix("select").and_then(|rest| rest.split_once(" from ")).map(|(list, _)| list.to_string()).unwrap_or_default();
    let whole = listed.split(',').any(|item| item.trim() == "*" || item.trim().ends_with(".*"));
    let simple = lower.matches("select").count() == 1;
    Some(Query { columns: found.columns, star: if whole && simple { read } else { Vec::new() } })
}

fn rows_in<'m>(body: &'m [Stmt], state: &mut Rows, found: &mut Found) {
    for stmt in body {
        // A function has its own rows: nothing is known when it starts.
        if let Stmt::Function(f) = stmt {
            rows_in(&f.body, &mut Rows::default(), found);
            continue;
        }
        if let Stmt::Class(c) = stmt {
            rows_in(&c.body, &mut Rows::default(), found);
            continue;
        }
        let (exprs, _) = stmt.parts();
        for e in &exprs {
            keys_in(e, state, found);
        }
        for e in &exprs {
            runs_in(e, state);
        }
        match stmt {
            Stmt::Assign { targets, value: Some(value), .. } => {
                if let [Expr { kind: ExprKind::Name(name), .. }] = &targets[..] {
                    state.rows.remove(name);
                    state.ran.remove(name);
                    state.texts.remove(name);
                    if let Some(query) = joined(value).and_then(|text| query_of(&text, value.line)) {
                        state.texts.insert(name.clone(), query);
                    } else if let Some(query) = rows_of(value, state) {
                        state.rows.insert(name.clone(), query);
                    }
                }
            }
            Stmt::For { target, over, body, other } => {
                let before = state.clone();
                if let (ExprKind::Name(name), Some(query)) = (&target.kind, rows_of(over, state)) {
                    state.rows.insert(name.clone(), query);
                }
                rows_in(body, state, found);
                rows_in(other, state, found);
                forget_changed(state, before);
            }
            // What these hold runs for sure, in order.
            Stmt::With { body, .. } => rows_in(body, state, found),
            Stmt::Try { body, catches, other, last } => {
                rows_in(body, state, found);
                let before = state.clone();
                for catch in catches {
                    rows_in(&catch.body, state, found);
                }
                rows_in(other, state, found);
                forget_changed(state, before);
                rows_in(last, state, found);
            }
            _ => {
                // A branch or a loop: what it changes is not known after it.
                let (_, bodies) = stmt.parts();
                for inner in bodies {
                    let before = state.clone();
                    rows_in(inner, state, found);
                    forget_changed(state, before);
                }
            }
        }
    }
}

/// Forgets every variable that a branch changed: after it, nothing says whether the branch ran.
fn forget_changed(state: &mut Rows, before: Rows) {
    for (now, was) in [(&mut state.ran, before.ran), (&mut state.rows, before.rows), (&mut state.texts, before.texts)] {
        now.retain(|name, query| was.get(name) == Some(query));
    }
}

/// Keeps the query that each `x.execute(sql)` of an expression runs, and forgets the one before
/// when the SQL is not known.
fn runs_in(e: &Expr, state: &mut Rows) {
    for part in e.parts() {
        runs_in(part, state);
    }
    if let ExprKind::Call(callee, args) = &e.kind
        && let ExprKind::Attr(on, method) = &callee.kind
        && method == "execute"
        && let ExprKind::Name(name) = &on.kind
    {
        match args.first().and_then(|a| text_query(&a.value, state)) {
            Some(query) => drop(state.ran.insert(name.clone(), query)),
            None => drop(state.ran.remove(name)),
        }
    }
}

/// The query of the SQL that an expression is: a text, or a variable that holds one
fn text_query(e: &Expr, state: &Rows) -> Option<Query> {
    match &e.kind {
        ExprKind::Name(name) => state.texts.get(name).cloned(),
        _ => joined(e).and_then(|text| query_of(&text, e.line)),
    }
}

/// The query whose rows an expression gives: `cur.fetchall()` after `cur.execute(sql)`,
/// `conn.execute(sql).fetchone()`, `rows[0]`, or a variable that holds them
fn rows_of(e: &Expr, state: &Rows) -> Option<Query> {
    const GIVE_ROWS: [&str; 8] = ["fetchone", "fetchall", "fetchmany", "mappings", "all", "first", "one", "one_or_none"];
    match &e.kind {
        ExprKind::Name(name) => state.rows.get(name).or_else(|| state.ran.get(name)).cloned(),
        ExprKind::Await(inner) => rows_of(inner, state),
        ExprKind::Index(of, keys) if !matches!(keys.first().map(|k| &k.kind), Some(ExprKind::Text(_))) => rows_of(of, state),
        ExprKind::Call(callee, args) => match &callee.kind {
            ExprKind::Attr(_, method) if method == "execute" => args.first().and_then(|a| text_query(&a.value, state)),
            ExprKind::Attr(on, method) if GIVE_ROWS.contains(&method.as_str()) => rows_of(on, state),
            _ => None,
        },
        _ => None,
    }
}

/// The quoted keys of rows in an expression: `row["depth"]` and `row.get("depth")`
fn keys_in(e: &Expr, state: &Rows, found: &mut Found) {
    let key = match &e.kind {
        ExprKind::Index(of, keys) => match &keys[..] {
            [Expr { kind: ExprKind::Text(key), .. }] => Some((of, key)),
            _ => None,
        },
        ExprKind::Call(callee, args) => match (&callee.kind, &args[..]) {
            (ExprKind::Attr(of, method), [Arg { name: None, value: Expr { kind: ExprKind::Text(key), .. }, .. }, ..]) if method == "get" => Some((of, key)),
            _ => None,
        },
        _ => None,
    };
    if let Some((of, key)) = key
        && let Some(query) = rows_of(of, state)
    {
        if !query.star.is_empty() {
            found.columns.push(ColumnUse { name: key.clone(), tables: vec![query.star.clone()], unknown: vec![false], every: false, line: e.line, how: TableHow::Read });
        } else if let Some(named) = query.columns.iter().find(|c| c.name.eq_ignore_ascii_case(key)) {
            found.columns.push(ColumnUse { line: e.line, how: TableHow::Read, ..named.clone() });
        }
    }
    for part in e.parts() {
        keys_in(part, state, found);
    }
}

/// A body of statements, without its docstring, which is never SQL that runs
fn in_body(body: &[Stmt], found: &mut Found) {
    let doc = matches!(body.first(), Some(Stmt::Expr(Expr { kind: ExprKind::Text(_), .. })));
    for stmt in &body[doc as usize..] {
        in_stmt(stmt, found);
    }
}

fn in_stmt(stmt: &Stmt, found: &mut Found) {
    let (exprs, bodies) = stmt.parts();
    for e in exprs {
        in_expr(e, found);
    }
    for body in bodies {
        in_body(body, found);
    }
}

fn in_expr(expr: &Expr, found: &mut Found) {
    if let Some(text) = joined(expr) {
        read_text(&text, expr.line, found);
        // What is put into the text can hold SQL of its own.
        for part in pieces(expr).into_iter().filter(|p| joined(p).is_none()) {
            in_expr(part, found);
        }
        return;
    }
    if let ExprKind::Call(callee, args) = &expr.kind {
        migration(callee, args, expr, found);
        ef_migration(callee, args, expr, found);
        foreign_key(callee, args, expr.line, found);
        core_table(callee, args, expr, found);
        // Python's `cursor.callproc("open_gate", [3])` calls the procedure that the text names.
        if let (ExprKind::Attr(_, method), Some(Arg { name: None, value: Expr { kind: ExprKind::Text(name), line, .. }, .. })) = (&callee.kind, args.first())
            && method == "callproc"
            && let Some(name) = plain_name(name)
        {
            found.uses.push(TableUse { name, line: *line, how: TableHow::Calls });
        }
    }
    // A function written inside the expression, as `rows.map(r => { ... })`
    if let ExprKind::Func(f) = &expr.kind {
        in_body(&f.body, found);
    }
    for part in expr.parts() {
        in_expr(part, found);
    }
}

/// The parts of a text that `+` or a template puts together
fn pieces(expr: &Expr) -> Vec<&Expr> {
    match &expr.kind {
        ExprKind::Binary(op, a, b) if op == "+" => [pieces(a), pieces(b)].concat(),
        ExprKind::Format(parts) => parts.iter().filter_map(|p| if let Part::Value(e) = p { Some(e) } else { None }).collect(),
        _ => vec![expr],
    }
}

/// The text of a string, or of strings that `+` puts together, with a stand-in for each value put
/// in. A new line stands for each line between two parts, so the lines stay right.
fn joined(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Text(t) => Some(t.clone()),
        ExprKind::Format(parts) => Some(
            parts
                .iter()
                .map(|p| match p {
                    Part::Text(t) => t.clone(),
                    Part::Value(_) => VALUE.to_string(),
                })
                .collect(),
        ),
        ExprKind::Binary(op, a, b) if op == "+" => {
            let left = joined(a);
            let right = joined(b);
            if left.is_none() && right.is_none() {
                return None;
            }
            let left = left.unwrap_or_else(|| VALUE.to_string());
            let right = right.unwrap_or_else(|| VALUE.to_string());
            let gap = b.line.saturating_sub(a.last_line()) as usize;
            let lines_in_left = left.matches('\n').count();
            let gap = gap.saturating_sub(lines_in_left.saturating_sub(a.last_line().saturating_sub(a.line) as usize));
            Some(format!("{left}{}{right}", "\n".repeat(gap)))
        }
        _ => None,
    }
}

/// SQLAlchemy Core: `Table("berths", metadata, Column(...))` defines a table. With `autoload_with`
/// it reads one that is defined elsewhere.
fn core_table(callee: &Expr, args: &[Arg], call: &Expr, found: &mut Found) {
    if !matches!(&callee.kind, ExprKind::Name(n) | ExprKind::Attr(_, n) if n == "Table") {
        return;
    }
    let mut plain = args.iter().filter(|a| a.name.is_none());
    let (Some(Arg { value: Expr { kind: ExprKind::Text(name), .. }, .. }), Some(_)) = (plain.next(), plain.next()) else { return };
    let schema = args.iter().find(|a| a.name.as_deref() == Some("schema"));
    let name = match schema.map(|a| &a.value.kind) {
        Some(ExprKind::Text(schema)) => format!("{schema}.{name}"),
        _ => name.clone(),
    };
    let reads = args.iter().any(|a| matches!(a.name.as_deref(), Some("autoload_with" | "autoload")));
    if !reads {
        sa_columns(&name, args, found);
    }
    match reads {
        true => found.uses.push(TableUse { name, line: call.line, how: TableHow::Read }),
        false => found.defs.push(TableDef { name, line: call.line, end: call.last_line() }),
    }
}

/// The columns that SQLAlchemy's `Column("berth_id", ...)` define, among the arguments of a call
fn sa_columns(table: &str, args: &[Arg], found: &mut Found) {
    for a in args.iter().filter(|a| a.name.is_none()) {
        let ExprKind::Call(callee, inner) = &a.value.kind else { continue };
        if !matches!(&callee.kind, ExprKind::Name(n) | ExprKind::Attr(_, n) if n == "Column") {
            continue;
        }
        if let Some(Arg { value: Expr { kind: ExprKind::Text(name), line, .. }, .. }) = inner.iter().find(|a| a.name.is_none()) {
            found.column_defs.push(ColumnDef { table: table.to_string(), name: name.clone(), line: *line });
        }
    }
}

/// A column of a table that a migration names, as `op.drop_column("berths", "depth")`
pub(crate) fn column_use(table: &str, name: &str, line: Line, how: TableHow) -> ColumnUse {
    ColumnUse { name: name.to_string(), tables: vec![vec![table.to_string()]], unknown: vec![false], every: false, line, how }
}

/// SQLAlchemy's `ForeignKey("berths.berth_id")` and SQLModel's `Field(foreign_key="berths.berth_id")`
/// name the table of the column.
fn foreign_key(callee: &Expr, args: &[Arg], line: Line, found: &mut Found) {
    let is_key = match &callee.kind {
        ExprKind::Name(n) | ExprKind::Attr(_, n) => n == "ForeignKey",
        _ => false,
    };
    let column = args.iter().find(|a| match is_key {
        true => a.name.is_none() || a.name.as_deref() == Some("column"),
        false => a.name.as_deref() == Some("foreign_key"),
    });
    let Some(ExprKind::Text(column)) = column.map(|a| &a.value.kind) else { return };
    if let Some((table, name)) = column.rsplit_once('.') {
        found.uses.push(TableUse { name: table.to_string(), line, how: TableHow::Refers });
        found.columns.push(column_use(table, name, line, TableHow::Refers));
    }
}

/// Entity Framework's migrations: `migrationBuilder.CreateTable(name: "Berths", schema: "harbor")`
/// defines a table, and its other changes name their table with `table:`, or `name:` for a whole
/// table. A foreign key names the table it refers to with `principalTable:`, in a migration or in
/// the constraints of `CreateTable`.
fn ef_migration(callee: &Expr, args: &[Arg], call: &Expr, found: &mut Found) {
    let ExprKind::Attr(on, method) = &callee.kind else { return };
    let text = |key: &str| {
        let arg = args.iter().find(|a| a.name.as_deref() == Some(key));
        arg.and_then(|a| if let ExprKind::Text(t) = &a.value.kind { Some(t.clone()) } else { None })
    };
    let in_schema = |name: String, schema: Option<String>| match schema {
        Some(schema) => format!("{schema}.{name}"),
        None => name,
    };
    let line = call.line;
    if let Some(table) = text("principalTable") {
        found.uses.push(TableUse { name: in_schema(table, text("principalSchema")), line, how: TableHow::Refers });
    }
    if !matches!(&on.kind, ExprKind::Name(n) if n == "migrationBuilder") {
        return;
    }
    let (name, how) = match method.as_str() {
        "CreateTable" => {
            if let Some(name) = text("name") {
                found.defs.push(TableDef { name: in_schema(name, text("schema")), line, end: call.last_line() });
            }
            return;
        }
        "DropTable" | "RenameTable" => (text("name"), TableHow::Change),
        "InsertData" | "UpdateData" | "DeleteData" => (text("table"), TableHow::Write),
        _ => (text("table"), TableHow::Change),
    };
    if let Some(name) = name {
        found.uses.push(TableUse { name: in_schema(name, text("schema")), line, how });
    }
}

/// Alembic: `op.create_table("berths", ...)` defines a table, and `op.add_column("berths", ...)`
/// changes one.
fn migration(callee: &Expr, args: &[Arg], call: &Expr, found: &mut Found) {
    let ExprKind::Attr(on, method) = &callee.kind else { return };
    if !matches!(&on.kind, ExprKind::Name(n) if n == "op" || n == "batch_op") {
        return;
    }
    let text = |a: &Arg| if let ExprKind::Text(t) = &a.value.kind { Some(t.clone()) } else { None };
    let named = |name: &str| args.iter().find(|a| a.name.as_deref() == Some(name)).and_then(text);
    let at = |i: usize| args.iter().filter(|a| a.name.is_none()).nth(i).and_then(text);
    let line = call.line;
    match method.as_str() {
        "create_table" => {
            if let Some(name) = at(0).or_else(|| named("table_name")) {
                sa_columns(&name, args, found);
                found.defs.push(TableDef { name, line, end: call.last_line() });
            }
        }
        "add_column" | "drop_column" | "alter_column" | "drop_table" | "rename_table" | "create_check_constraint" => {
            if let Some(name) = at(0).or_else(|| named("table_name")) {
                match method.as_str() {
                    "add_column" => sa_columns(&name, args, found),
                    "drop_column" | "alter_column" => {
                        if let Some(column) = at(1).or_else(|| named("column_name")) {
                            found.columns.push(column_use(&name, &column, line, TableHow::Change));
                        }
                    }
                    _ => {}
                }
                found.uses.push(TableUse { name, line, how: TableHow::Change });
            }
        }
        "create_index" | "create_unique_constraint" | "create_primary_key" => {
            if let Some(name) = at(1).or_else(|| named("table_name")) {
                let list = args.iter().filter(|a| a.name.is_none()).nth(2).or_else(|| args.iter().find(|a| matches!(a.name.as_deref(), Some("columns"))));
                if let Some(ExprKind::List(items)) = list.map(|a| &a.value.kind) {
                    for item in items {
                        if let ExprKind::Text(column) = &item.kind {
                            found.columns.push(column_use(&name, column, item.line, TableHow::Change));
                        }
                    }
                }
                found.uses.push(TableUse { name, line, how: TableHow::Change });
            }
        }
        "create_foreign_key" => {
            if let Some(name) = at(1).or_else(|| named("source_table")) {
                found.uses.push(TableUse { name, line, how: TableHow::Change });
            }
            if let Some(name) = at(2).or_else(|| named("referent_table")) {
                found.uses.push(TableUse { name, line, how: TableHow::Refers });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uses(text: &str) -> Vec<(String, Line, TableHow)> {
        let mut found = Found::default();
        read_text(text, 10, &mut found);
        found.uses.into_iter().map(|u| (u.name, u.line, u.how)).collect()
    }

    #[test]
    fn a_migration_of_entity_framework_defines_and_changes_tables() {
        let mut module = crate::lang::csharp::read(
            r#"
public partial class Initial : Migration {
    protected override void Up(MigrationBuilder migrationBuilder) {
        migrationBuilder.CreateTable(name: "Berths", schema: "harbor", columns: table => new { Id = table.Column<int>() },
            constraints: table => { table.ForeignKey(name: "FK_x", column: x => x.QuayId, principalTable: "Quays"); });
        migrationBuilder.AddColumn<int>(name: "Depth", table: "Berths", schema: "harbor", nullable: true);
        migrationBuilder.InsertData(table: "Quays", columns: new[] { "Id" }, values: new object[] { 1 });
        migrationBuilder.DropTable(name: "Old");
        migrationBuilder.Sql("UPDATE Quays SET Id = 2");
    }
}"#,
        )
        .unwrap();
        find(&mut module);
        let defs: Vec<_> = module.table_defs.iter().map(|d| (d.name.as_str(), d.line)).collect();
        assert_eq!(defs, [("harbor.Berths", 4)]);
        let mut used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect();
        used.sort_by_key(|u| u.1);
        use TableHow::*;
        assert_eq!(used, [("Quays", 5, Refers), ("harbor.Berths", 6, Change), ("Quays", 7, Write), ("Old", 8, Change), ("Quays", 9, Write)]);
    }

    #[test]
    fn sql_in_a_string_names_its_tables() {
        use TableHow::*;
        let got = uses("\n  SELECT b.id FROM harbor.berths b\n  JOIN bookings k ON k.berth_id = b.id WHERE b.name = :name AND k.day > %s");
        assert_eq!(got, [("harbor.berths".into(), 11, Read), ("bookings".into(), 12, Read)]);
        assert_eq!(uses("UPDATE berths SET name = ? WHERE id = ?"), [("berths".into(), 10, Write)]);
        assert_eq!(uses("DELETE FROM \"Bookings\" WHERE id = %(id)s"), [("Bookings".into(), 10, Write)]);
        assert_eq!(uses("insert into booking_log (berth_id) values (@id)"), [("booking_log".into(), 10, Write)]);
        // A name that `WITH` gives is no table.
        assert_eq!(uses("WITH recent AS (SELECT * FROM bookings) SELECT * FROM recent"), [("bookings".into(), 10, Read)]);
        // A value put into the text is no table of the code.
        assert_eq!(uses("SELECT * FROM {table} JOIN docks d ON true"), [("docks".into(), 10, Read)]);
        assert_eq!(
            uses("MERGE INTO berths b USING staged AS s ON b.id = s.id WHEN MATCHED THEN UPDATE SET name = s.name"),
            [("berths".into(), 10, Write), ("staged".into(), 10, Read)]
        );
        assert_eq!(uses("TRUNCATE TABLE ONLY harbor.berths, docks"), [("harbor.berths".into(), 10, Write), ("docks".into(), 10, Write)]);
        // A schema that the code puts in
        assert_eq!(uses("SELECT a FROM \"codemozo_value\".\"answer\" WHERE id = 1"), [("answer".into(), 10, Read)]);
        // The code finishes these.
        assert_eq!(uses("insert into harbor.berths values {rows}"), [("harbor.berths".into(), 10, Write)]);
        assert_eq!(uses("INSERT INTO bookings (berth_id, "), [("bookings".into(), 10, Write)]);
        assert!(uses("Selected berths will be shown").is_empty());
        assert!(uses("Delete group view").is_empty());
        assert!(uses("Please select a berth").is_empty());
    }

    #[test]
    fn a_part_of_a_table_names_it_and_a_call_names_its_procedure() {
        let named = |text: &str, strict: bool| {
            let mut found = Found::default();
            named_by_words(text, 1, strict, &mut found);
            found.uses.into_iter().map(|u| (u.name, u.line, u.how)).collect::<Vec<_>>()
        };
        let part = "CREATE TABLE IF NOT EXISTS openings_2024\n  PARTITION OF harbor.openings FOR VALUES FROM (1) TO (2);";
        assert_eq!(named(part, false), [("harbor.openings".to_string(), 2, TableHow::Refers)]);
        // A window of a query is no part of a table.
        assert_eq!(named("SELECT row_number() OVER (PARTITION BY gate_id) FROM openings", false), []);
        let calls = "CALL open_gate(3);\nEXEC [dbo].[open_all];\nEXEC @done = open_gate 3;\nBEGIN\n  EXECUTE open_all;\nEND";
        let call = |name: &str, line| (name.to_string(), line, TableHow::Calls);
        assert_eq!(named(calls, false), [call("open_gate", 1), call("dbo.open_all", 2), call("open_gate", 3), call("open_all", 5)]);
        // PL/pgSQL runs a text, a trigger names its function in another way, and a variable is no name.
        assert_eq!(named("EXECUTE format('DROP TABLE %I', t);\nEXEC (@sql);\nCREATE TRIGGER t AFTER INSERT ON g EXECUTE FUNCTION f();\nEXECUTE 'SELECT 1';", false), []);
        // A text of code must be the call and nothing else.
        assert_eq!(named("CALL open_gate(?)", true), [call("open_gate", 1)]);
        assert_eq!(named("Call open_gate now", true), []);
        assert_eq!(named("exec summary for the board", true), []);
        assert_eq!(named("EXEC open_gate @gate = ?", true), [call("open_gate", 1)]);
    }

    #[test]
    fn a_sql_file_defines_tables_and_functions() {
        let source = "CREATE TABLE harbor.berths (\n  id INT,\n  dock_id INT REFERENCES docks(id)\n);\n\
                      CREATE VIEW free AS SELECT * FROM harbor.berths;\n\
                      CREATE FUNCTION count_free() RETURNS int AS $$\nBEGIN\n  RETURN (SELECT count(*) FROM free);\nEND;\n$$ LANGUAGE plpgsql;\n";
        let module = read(source).unwrap();
        let defs: Vec<_> = module.table_defs.iter().map(|d| (d.name.as_str(), d.line, d.end)).collect();
        assert_eq!(defs, [("harbor.berths", 1, 4), ("free", 5, 5)]);
        let used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect();
        assert_eq!(used, [("docks", 3, TableHow::Refers), ("harbor.berths", 5, TableHow::Read), ("free", 8, TableHow::Read)]);
        let Stmt::Function(f) = &module.body[0] else { panic!() };
        assert_eq!((f.name.as_str(), f.line, f.end), ("count_free", 6, 10));
    }

    #[test]
    fn each_statement_of_a_plpgsql_body_is_read() {
        let source = "CREATE OR REPLACE FUNCTION recount(t name) RETURNS bigint AS $body$\n    DECLARE\n        n BIGINT;\n    BEGIN\n\
                      EXECUTE format('SELECT count(*) FROM %I', t) INTO n;\n        INSERT INTO \"_stats\" VALUES (t, n)\n\
                      ON CONFLICT (name) DO UPDATE SET rows = n;\n        RETURN n;\n    END;\n$body$ LANGUAGE plpgsql;\n\
                      DO $$ BEGIN DELETE FROM old_stats; END $$;\n";
        let module = read(source).unwrap();
        let used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect();
        assert_eq!(used, [("_stats", 6, TableHow::Write), ("old_stats", 11, TableHow::Write)]);
        let Stmt::Function(f) = &module.body[0] else { panic!() };
        assert_eq!((f.name.as_str(), f.line, f.end), ("recount", 1, 10));
    }

    #[test]
    fn a_create_that_is_not_read_in_full_still_defines() {
        let defs = |text: &str| {
            let mut found = Found::default();
            read_text(text, 1, &mut found);
            found.defs.into_iter().map(|d| d.name).collect::<Vec<_>>()
        };
        assert_eq!(defs("CREATE TEMP TABLE _scratch ()"), ["_scratch"]);
        assert_eq!(defs("CREATE TEMPORARY TABLE IF NOT EXISTS stage (id int) ON COMMIT DROP"), ["stage"]);
        // A name that the code puts in is no table of the code.
        assert!(defs("CREATE VIEW \"{alias}\" AS SELECT * FROM \"{main}\"").is_empty());
    }

    #[test]
    fn a_statement_that_is_not_read_hides_no_other() {
        let source = "CREATE TABLE store (id INT NOT NULL GENERATED ALWAYS AS IDENTITY (START WITH 1 INCREMENT BY 1), name VARCHAR(45)) IN space1;\n\
                      CREATE INDEX idx_store ON store(name);\nGO\nSELECT 'a;b' FROM store -- ; in a comment\n";
        let module = read(source).unwrap();
        let used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line)).collect();
        assert_eq!(used, [("store", 2), ("store", 4)]);
        assert_eq!(module.table_defs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["store"]);
        let module = read("CREATE TABLE film (\n  id int unsigned NOT NULL AUTO_INCREMENT,\n  CONSTRAINT fk FOREIGN KEY (id) REFERENCES `language` (id) ON DELETE RESTRICT\n) ENGINE=InnoDB;\n").unwrap();
        let used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect();
        assert_eq!(used, [("language", 3, TableHow::Refers)]);
        // `language` is a word of SQL too, and this table is not read in full.
        let module = read("CREATE TABLE film (\n  rating ENUM('G','PG') DEFAULT 'G',\n  extras SET('a','b') DEFAULT NULL,\n  \
                           CONSTRAINT fk FOREIGN KEY (language_id) REFERENCES language (language_id) ON DELETE RESTRICT\n) ENGINE=InnoDB;\n").unwrap();
        assert_eq!(module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect::<Vec<_>>(), [("language", 4, TableHow::Refers)]);
        // T-SQL that ends a table with neither `;` nor `GO`
        let module = read("CREATE TABLE film_text (\n  film_id INT NOT NULL,\n  PRIMARY KEY NONCLUSTERED (film_id),\n)\n\n\
                           CREATE TABLE inventory (\n  inventory_id INT NOT NULL IDENTITY\n)\nGO\n ALTER TABLE inventory ADD x INT\nGO\n").unwrap();
        assert_eq!(module.table_defs.iter().map(|d| (d.name.as_str(), d.line)).collect::<Vec<_>>(), [("film_text", 1), ("inventory", 6)]);
        assert_eq!(module.tables.iter().map(|u| (u.name.as_str(), u.line)).collect::<Vec<_>>(), [("inventory", 10)]);
        // Postgres prints the joins of a view in brackets.
        let module = read("CREATE VIEW sales AS\n    SELECT c.name, sum(p.amount) FROM (((payment p JOIN rental r ON ((p.rental_id = r.rental_id))) \
                           JOIN inventory i ON ((r.inventory_id = i.inventory_id))) JOIN (SELECT * FROM category) c ON ((c.id = i.id))) GROUP BY c.name;\n").unwrap();
        let used: Vec<_> = module.tables.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(used, ["payment", "rental", "inventory", "category"]);
        // Statements the grammar cannot read, whose first words still say what they do
        let module = read("ALTER TABLE ONLY public.berths ALTER COLLATE \"x\" ~~ weird;\n\
                           DELETE FROM bookings b USING berths ~~ x WHERE b.id = 1;\n\
                           SELECT * FROM (((bookings ~~ k LEFT JOIN cranes c ~~ ON 1)));\n").unwrap();
        let used: Vec<_> = module.tables.iter().map(|u| (u.name.as_str(), u.line, u.how)).collect();
        assert!(used.contains(&("public.berths", 1, TableHow::Change)), "{used:?}");
        assert!(used.contains(&("bookings", 2, TableHow::Write)), "{used:?}");
    }

    /// Each column that SQL names, as `name in t|u, then v`, with how it is used
    fn columns(text: &str) -> Vec<String> {
        let mut found = Found::default();
        read_text(text, 1, &mut found);
        let show = |c: &ColumnUse| {
            let levels: Vec<String> = c.tables.iter().zip(&c.unknown).map(|(t, u)| format!("{}{}", t.join("|"), if *u { "+?" } else { "" })).collect();
            format!("{} in {}{} {:?}", c.name, levels.join(", then "), if c.every { " each" } else { "" }, c.how)
        };
        found.columns.iter().map(show).collect()
    }

    #[test]
    fn a_column_is_in_a_table_of_its_query_or_of_one_around_it() {
        assert_eq!(
            columns("SELECT b.name, size FROM berths b JOIN docks d ON d.id = b.dock_id"),
            ["name in berths Read", "size in berths|docks Read", "id in docks Read", "dock_id in berths Read"]
        );
        // The innermost query first. The alias of a subquery hides what it gives.
        assert_eq!(
            columns("SELECT x.id FROM (SELECT id FROM berths WHERE free AND berths.dock = d.id) x, docks d"),
            ["id in berths, then docks+? Read", "free in berths, then docks+? Read", "dock in berths Read", "id in docks Read"]
        );
        // `WITH` gives names that are no tables, and its query sees no table of the query after it.
        assert_eq!(
            columns("WITH r AS (SELECT id FROM berths) SELECT id, depth FROM r JOIN docks USING (depth)"),
            ["id in berths Read", "id in docks+? Read", "depth in docks+? each Read", "depth in docks+? each Read"]
        );
    }

    #[test]
    fn writes_and_changes_of_columns_name_their_table() {
        assert_eq!(columns("INSERT INTO berths (id, name) SELECT id, label FROM docks"), [
            "id in berths Write",
            "name in berths Write",
            "id in docks Read",
            "label in docks Read"
        ]);
        assert_eq!(columns("UPDATE berths SET name = d.name FROM docks d WHERE berths.id = d.id"), [
            "name in berths Write",
            "name in docks Read",
            "id in berths Read",
            "id in docks Read"
        ]);
        assert_eq!(columns("ALTER TABLE berths DROP COLUMN name"), ["name in berths Change"]);
        // A schema that the code fills in leaves the table.
        assert_eq!(columns("UPDATE \"${db}\".berths SET name = 'x'"), ["name in berths Write"]);
        assert_eq!(columns("SELECT count(*) AS n FROM berths ORDER BY n"), Vec::<String>::new());
    }

    #[test]
    fn a_table_defines_its_columns_and_a_key_names_the_column_of_another() {
        let module = read("CREATE TABLE berths (id int, dock int REFERENCES docks (id));\nALTER TABLE berths ADD COLUMN depth real;").unwrap();
        let defs: Vec<(String, String, Line)> = module.column_defs.into_iter().map(|d| (d.table, d.name, d.line)).collect();
        let want = [("berths", "id", 1), ("berths", "dock", 1), ("berths", "depth", 2)];
        assert_eq!(defs, want.map(|(t, n, l)| (t.to_string(), n.to_string(), l)));
        let uses: Vec<(String, Vec<Vec<String>>, TableHow)> = module.columns.into_iter().map(|c| (c.name, c.tables, c.how)).collect();
        assert_eq!(uses, [("id".to_string(), vec![vec!["docks".to_string()]], TableHow::Refers)]);
    }

    /// The grammar reads a constraint before the columns as a column, and loses the columns after it.
    /// It must at least not make a column named CONSTRAINT.
    #[test]
    fn a_constraint_before_the_columns_is_no_column() {
        let module = read("CREATE TABLE berths (\n  CONSTRAINT berths_pkey PRIMARY KEY (id),\n  id int\n);").unwrap();
        assert!(module.column_defs.iter().all(|d| !d.name.eq_ignore_ascii_case("constraint")));
    }

    /// Prints the columns that a file defines and names: `SQL_FILE=x.sql`
    #[test]
    #[ignore]
    fn print_columns() {
        let module = read(&std::fs::read_to_string(std::env::var("SQL_FILE").unwrap()).unwrap()).unwrap();
        for d in &module.column_defs {
            println!("def {}.{} @{}", d.table, d.name, d.line);
        }
        for c in &module.columns {
            println!("use {} in {:?} unknown {:?} every {} {:?} @{}", c.name, c.tables, c.unknown, c.every, c.how, c.line);
        }
    }

    /// Prints the syntax tree of a file: `SQL_FILE=x.sql`
    #[test]
    #[ignore]
    fn print_tree() {
        let source = std::fs::read_to_string(std::env::var("SQL_FILE").unwrap()).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&language()).unwrap();
        let tree = parser.parse(&source, None).unwrap();
        fn show(n: Node, depth: usize, field: Option<&str>, source: &str) {
            let leaf = if n.child_count() == 0 { format!(" {:?}", &source[n.byte_range()]) } else { String::new() };
            let field = field.map(|f| format!("{f}: ")).unwrap_or_default();
            println!("{}{field}{}{leaf} @{}", "  ".repeat(depth), n.kind(), n.start_position().row + 1);
            let mut cursor = n.walk();
            for (i, c) in n.children(&mut cursor).enumerate() {
                // `SQL_ALL=1` shows the words that are not named too
                if c.is_named() || std::env::var("SQL_ALL").is_ok() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }
}
