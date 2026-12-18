//! Reads SQL: the tables that `.sql` files define, and the tables that SQL names, in `.sql` files
//! and in the strings of code.

use crate::facts::{Arg, Expr, ExprKind, Function, Line, Module, Part, Stmt, TableDef, TableHow, TableUse};
use anyhow::{Result, anyhow};
use tree_sitter::{Language, Node, Parser};

fn language() -> Language {
    Language::new(tree_sitter_sequel::LANGUAGE)
}

/// What a value put into the text of SQL becomes, as `{table}` in `f"SELECT * FROM {table}"`. A
/// table of that name is no table of the code.
const VALUE: &str = "codezen_value";

/// Reads a `.sql` file: its tables, views, functions and procedures, and the tables its SQL names.
pub fn read(source: &str) -> Result<Module> {
    let mut parser = Parser::new();
    parser.set_language(&language())?;
    let tree = parser.parse(source, None).ok_or_else(|| anyhow!("SQL could not be read"))?;
    let root = tree.root_node();
    let mut module = Module { lines: source.lines().count() as Line, has_errors: root.has_error(), ..Module::default() };
    let mut found = Found::default();
    walk(root, source, 1, &mut found, &mut Vec::new());
    module.table_defs = found.defs;
    module.tables = found.uses;
    module.body = found.functions.into_iter().map(Stmt::Function).collect();
    Ok(module)
}

#[derive(Default)]
struct Found {
    defs: Vec<TableDef>,
    uses: Vec<TableUse>,
    functions: Vec<Function>,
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
                found.defs.push(TableDef { name: name_of(r, source), line: line(r), end: end(stmt) });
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
                let cte = !name.contains('.') && ctes.contains(&name.to_lowercase());
                if !name.is_empty() && !cte && !name.contains(VALUE) {
                    found.uses.push(TableUse { name, line: line(node), how });
                }
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk(child, source, first, found, ctes);
    }
    ctes.truncate(kept);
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
    ("truncate", &["table"]),
];

/// Whether text starts as SQL that names a table, as `SELECT ... FROM`
fn looks_like_sql(text: &str) -> bool {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).take(400).map(str::to_lowercase).collect();
    let Some(first) = words.first() else { return false };
    STARTS.iter().any(|(start, then)| first == start && words[1..].iter().any(|w| then.contains(&w.as_str())))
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
        return;
    }
    let clean = without_values(text);
    let mut parser = Parser::new();
    if parser.set_language(&language()).is_err() {
        return;
    }
    let Some(tree) = parser.parse(&clean, None) else { return };
    walk(tree.root_node(), &clean, first, found, &mut Vec::new());
}

/// Finds the SQL in the strings of a file of code, and Alembic's changes to tables, as
/// `op.create_table("berths", ...)`.
pub fn find(module: &mut Module) {
    let mut found = Found::default();
    in_body(&module.body, &mut found);
    module.table_defs.extend(found.defs);
    module.tables.extend(found.uses);
}

/// A body of statements, without its docstring, which is never SQL that runs
fn in_body(body: &[Stmt], found: &mut Found) {
    let doc = matches!(body.first(), Some(Stmt::Expr(Expr { kind: ExprKind::Text(_), .. })));
    for stmt in &body[doc as usize..] {
        in_stmt(stmt, found);
    }
}

fn in_stmt(stmt: &Stmt, found: &mut Found) {
    let mut exprs: Vec<&Expr> = Vec::new();
    let mut bodies: Vec<&[Stmt]> = Vec::new();
    match stmt {
        Stmt::Import { .. } | Stmt::From { .. } | Stmt::Global(_) | Stmt::Jump => {}
        Stmt::Assign { targets, hint, value } => {
            exprs.extend(targets);
            exprs.extend(hint);
            exprs.extend(value);
        }
        Stmt::Change(a, b) => exprs.extend([a, b]),
        Stmt::Delete(all) | Stmt::Raise(all) => exprs.extend(all),
        Stmt::Expr(e) => exprs.push(e),
        Stmt::Return(e, _) => exprs.extend(e),
        Stmt::If { test, body, other } | Stmt::While { test, body, other } => {
            exprs.push(test);
            bodies.extend([&body[..], &other[..]]);
        }
        Stmt::For { target, over, body, other } => {
            exprs.extend([target, over]);
            bodies.extend([&body[..], &other[..]]);
        }
        Stmt::With { items, body } => {
            for (e, name) in items {
                exprs.push(e);
                exprs.extend(name);
            }
            bodies.push(body);
        }
        Stmt::Try { body, catches, other, last } => {
            bodies.extend([&body[..], &other[..], &last[..]]);
            for c in catches {
                exprs.extend(&c.error);
                bodies.push(&c.body);
            }
        }
        Stmt::Match { subject, cases } => {
            exprs.push(subject);
            for (patterns, body) in cases {
                exprs.extend(patterns);
                bodies.push(body);
            }
        }
        Stmt::Function(f) => {
            exprs.extend(f.decorators.iter());
            exprs.extend(f.params.iter().filter_map(|p| p.default.as_ref()));
        }
        Stmt::Class(c) => {
            exprs.extend(c.decorators.iter());
            exprs.extend(c.bases.iter().map(|a| &a.value));
        }
    }
    match stmt {
        Stmt::Function(f) => in_body(&f.body, found),
        Stmt::Class(c) => in_body(&c.body, found),
        _ => {}
    }
    for e in exprs {
        in_expr(e, found);
    }
    for body in bodies {
        for s in body {
            in_stmt(s, found);
        }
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
        foreign_key(callee, args, expr.line, found);
        core_table(callee, args, expr, found);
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
    match reads {
        true => found.uses.push(TableUse { name, line: call.line, how: TableHow::Read }),
        false => found.defs.push(TableDef { name, line: call.line, end: call.last_line() }),
    }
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
    if let Some((table, _)) = column.rsplit_once('.') {
        found.uses.push(TableUse { name: table.to_string(), line, how: TableHow::Refers });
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
                found.defs.push(TableDef { name, line, end: call.last_line() });
            }
        }
        "add_column" | "drop_column" | "alter_column" | "drop_table" | "rename_table" | "create_check_constraint" => {
            if let Some(name) = at(0).or_else(|| named("table_name")) {
                found.uses.push(TableUse { name, line, how: TableHow::Change });
            }
        }
        "create_index" | "create_unique_constraint" | "create_primary_key" => {
            if let Some(name) = at(1).or_else(|| named("table_name")) {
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
        assert!(uses("Selected berths will be shown").is_empty());
        assert!(uses("Please select a berth").is_empty());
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
                if c.is_named() {
                    show(c, depth + 1, n.field_name_for_child(i as u32), source);
                }
            }
        }
        show(tree.root_node(), 0, None, &source);
    }
}
