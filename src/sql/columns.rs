//! The columns that SQL defines and names. A column that SQL names without its table, as `name` in
//! `SELECT name FROM berths b JOIN docks d ...`, can be in any table of its query, or of a query
//! around it, so the use keeps them all, the innermost first. Which of them has the column is only
//! known once every table is known.

use super::{Found, VALUE, first_reference, name_of};
use crate::facts::{ColumnDef, ColumnUse, Line, TableHow};
use tree_sitter::Node;

/// What one query, or a subquery, reads from
#[derive(Default)]
struct Scope {
    /// Each table as written, with its alias
    tables: Vec<(String, Option<String>)>,
    /// Aliases of subqueries, and names that `WITH` gives, whose columns are not known
    hidden: Vec<String>,
    /// It reads from something whose columns are not known, as a subquery or a function.
    unknown: bool,
    /// The names that the query gives to what it gives back, as `n` in `count(*) AS n`
    outputs: Vec<String>,
    /// The table that `INSERT` writes to
    target: Option<String>,
    /// The columns of `JOIN ... USING (id)`, which are in each table that it joins
    using: Vec<String>,
}

struct Reader<'s> {
    source: &'s str,
    first: Line,
    /// The names that `WITH` gives, in lower case
    ctes: Vec<String>,
}

/// Reads the columns of a statement that is not inside another one.
pub(super) fn read(statement: Node, source: &str, first: Line, found: &mut Found) {
    let mut ctes = Vec::new();
    names_of_ctes(statement, source, &mut ctes);
    let reader = Reader { source, first, ctes };
    reader.visit(statement, &mut Vec::new(), false, found);
}

fn names_of_ctes(node: Node, source: &str, out: &mut Vec<String>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "cte" {
            let mut inner = child.walk();
            if let Some(name) = child.named_children(&mut inner).find(|c| c.kind() == "identifier") {
                out.push(bare(&source[name.byte_range()]).to_lowercase());
            }
        }
        names_of_ctes(child, source, out);
    }
}

/// The table, when the code fills in only its schema, as `"${db}"."answer"`. None when the code
/// fills in the table.
fn table_of(name: String) -> Option<String> {
    match name.rsplit_once('.') {
        Some((schema, table)) if schema.contains(VALUE) && !table.contains(VALUE) => Some(table.to_string()),
        _ if name.contains(VALUE) => None,
        _ => Some(name),
    }
}

/// A name without its quotes
fn bare(name: &str) -> &str {
    name.trim_matches(['"', '`', '[', ']'])
}

fn children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

impl Reader<'_> {
    fn text(&self, node: Node) -> String {
        bare(&self.source[node.byte_range()]).to_string()
    }

    fn line(&self, node: Node) -> Line {
        self.first + node.start_position().row as Line
    }

    fn visit(&self, node: Node, scopes: &mut Vec<Scope>, no_target: bool, found: &mut Found) {
        match node.kind() {
            // `CREATE TABLE t AS SELECT ...`: the query does not read `t`.
            "statement" | "subquery" | "create_query" => {
                let mut scope = Scope::default();
                self.gather(node, &mut scope);
                scope.unknown |= !scope.hidden.is_empty() || node.has_error();
                scopes.push(scope);
                for child in children(node) {
                    self.visit(child, scopes, false, found);
                }
                scopes.pop();
                return;
            }
            // A query that `WITH` names sees no table of the query that uses it.
            "cte" => {
                for child in children(node) {
                    self.visit(child, &mut Vec::new(), false, found);
                }
                return;
            }
            // `INSERT INTO t SELECT ... FROM u`: the query does not read `t`.
            "insert" => {
                for child in children(node) {
                    let query = matches!(child.kind(), "select" | "from");
                    self.visit(child, scopes, query, found);
                }
                return;
            }
            "create_table" => self.defined(node, found),
            "add_column" => {
                let table = node.parent().and_then(first_reference).map(|r| name_of(r, self.source));
                let column = children(node).into_iter().find(|c| c.kind() == "column_definition");
                let name = column.and_then(|c| c.child_by_field_name("name"));
                if let (Some(table), Some(name)) = (table, name) {
                    self.define(&table, name, found);
                }
            }
            "drop_column" | "rename_column" | "alter_column" => {
                let table = node.parent().and_then(first_reference).map(|r| name_of(r, self.source));
                let name = node.child_by_field_name("name").or_else(|| node.child_by_field_name("old_name"));
                if let (Some(table), Some(name)) = (table, name) {
                    self.named(&table, name, TableHow::Change, found);
                }
                return;
            }
            "column_definition" | "constraint" => {
                self.referred(node, found);
                if node.kind() == "constraint" {
                    return;
                }
            }
            "field" => return self.field(node, scopes, no_target, found),
            "column" => return self.column(node, scopes, found),
            // `SELECT "name"`: in SQL, double quotes hold a name.
            "literal" if self.source[node.byte_range()].starts_with('"') && node.parent().is_some_and(|p| p.kind() == "term") => {
                return self.unqualified(node, scopes, no_target, false, TableHow::Read, found);
            }
            _ => {}
        }
        for child in children(node) {
            self.visit(child, scopes, no_target, found);
        }
    }

    /// The tables, aliases and names of results of one query, not of the queries inside it
    fn gather(&self, node: Node, scope: &mut Scope) {
        for child in children(node) {
            match child.kind() {
                "subquery" | "statement" | "cte" | "create_query" => {}
                "relation" => {
                    let alias = child.child_by_field_name("alias").map(|a| self.text(a).to_lowercase());
                    let inner = children(child).into_iter().find(|c| c.kind() != "identifier");
                    match inner.map(|i| (i.kind(), i)) {
                        Some(("object_reference", r)) => {
                            let name = name_of(r, self.source);
                            match table_of(name.clone()) {
                                Some(table) if !self.ctes.contains(&name.to_lowercase()) => scope.tables.push((table, alias)),
                                _ => scope.hidden.push(alias.unwrap_or_else(|| name.to_lowercase())),
                            }
                        }
                        _ => {
                            scope.unknown = true;
                            scope.hidden.extend(alias);
                        }
                    }
                }
                // `INSERT INTO t`, `DELETE FROM t`, `ALTER TABLE t`, `CREATE INDEX ... ON t`
                "object_reference" => {
                    let parent = child.parent().map(|p| p.kind()).unwrap_or_default();
                    let name = table_of(name_of(child, self.source));
                    if let Some(name) = name.filter(|_| matches!(parent, "insert" | "from" | "alter_table" | "create_index" | "create_table")) {
                        if parent == "insert" {
                            scope.target = Some(name.clone());
                        }
                        scope.tables.push((name, None));
                    }
                }
                "join" => {
                    for list in children(child).into_iter().filter(|c| c.kind() == "list") {
                        for column in children(list) {
                            scope.using.extend(children(column).into_iter().filter(|c| c.kind() == "identifier").map(|c| self.text(c).to_lowercase()));
                        }
                    }
                    self.gather(child, scope);
                }
                "term" => {
                    if let Some(alias) = child.child_by_field_name("alias") {
                        scope.outputs.push(self.text(alias).to_lowercase());
                    }
                    self.gather(child, scope);
                }
                _ => self.gather(child, scope),
            }
        }
    }

    /// The columns that `CREATE TABLE` defines
    fn defined(&self, node: Node, found: &mut Found) {
        let Some(table) = first_reference(node).map(|r| name_of(r, self.source)) else { return };
        if table.contains(VALUE) {
            return;
        }
        for list in children(node).into_iter().filter(|c| c.kind() == "column_definitions") {
            for column in children(list).into_iter().filter(|c| c.kind() == "column_definition") {
                if let Some(name) = column.child_by_field_name("name") {
                    self.define(&table, name, found);
                }
            }
        }
    }

    fn define(&self, table: &str, name: Node, found: &mut Found) {
        // The grammar reads a constraint before the columns, as `CONSTRAINT pk PRIMARY KEY (id)`, as a
        // column of that name. No column has an unquoted name that SQL keeps for itself.
        let written = &self.source[name.byte_range()];
        const KEPT: [&str; 7] = ["constraint", "primary", "unique", "foreign", "check", "exclude", "key"];
        if KEPT.contains(&written.to_lowercase().as_str()) {
            return;
        }
        let column = ColumnDef { table: table.to_string(), name: self.text(name), line: self.line(name) };
        if !column.name.is_empty() && !found.column_defs.contains(&column) {
            found.column_defs.push(column);
        }
    }

    /// A column of a table that SQL names with the table
    fn named(&self, table: &str, name: Node, how: TableHow, found: &mut Found) {
        let column = self.text(name);
        let Some(table) = table_of(table.to_string()) else { return };
        if column.is_empty() || column.contains(VALUE) {
            return;
        }
        let tables = vec![vec![table]];
        found.columns.push(ColumnUse { name: column, tables, unknown: vec![false], every: false, line: self.line(name), how });
    }

    /// `REFERENCES docks (id)`: the columns of the other table
    fn referred(&self, node: Node, found: &mut Found) {
        let parts = children(node);
        let Some(at) = parts.iter().position(|c| c.kind() == "object_reference") else { return };
        let after_references = parts[at].prev_sibling().is_some_and(|b| b.kind() == "keyword_references");
        if !after_references {
            return;
        }
        let table = name_of(parts[at], self.source);
        for column in parts[at + 1..].iter().take_while(|c| c.kind() == "identifier") {
            self.named(&table, *column, TableHow::Refers, found);
        }
        // `REFERENCES docks (id, berth)` keeps the names in a list.
        for list in parts[at + 1..].iter().filter(|c| matches!(c.kind(), "ordered_columns" | "list")) {
            for column in children(*list) {
                let name = column.child_by_field_name("name").or_else(|| children(column).into_iter().find(|c| c.kind() == "identifier"));
                if let Some(name) = name {
                    self.named(&table, name, TableHow::Refers, found);
                }
            }
        }
    }

    /// `b.name`, `name`, and `name` in `CREATE INDEX ... (name)`
    fn field(&self, node: Node, scopes: &[Scope], no_target: bool, found: &mut Found) {
        let Some(name) = node.child_by_field_name("name").or_else(|| node.child_by_field_name("column")) else { return };
        let in_index = node.parent().is_some_and(|p| p.kind() == "index_fields");
        let written = node.parent().is_some_and(|p| p.kind() == "assignment" && p.child_by_field_name("left").is_some_and(|l| l.id() == node.id()));
        let how = match (in_index, written) {
            (true, _) => TableHow::Change,
            (_, true) => TableHow::Write,
            _ => TableHow::Read,
        };
        let qualifier = children(node).into_iter().find(|c| c.kind() == "object_reference");
        // `UPDATE t SET b = ...` and `ON CONFLICT ... DO UPDATE SET b = ...` set a column of `t`.
        if written && qualifier.is_none() {
            let statement = std::iter::successors(node.parent(), |p| p.parent()).find(|p| matches!(p.kind(), "update" | "insert"));
            let table = statement.and_then(|s| match s.kind() {
                "update" => children(s).into_iter().find(|c| c.kind() == "relation").and_then(first_reference),
                _ => first_reference(s),
            });
            if let Some(table) = table {
                return self.named(&name_of(table, self.source), name, how, found);
            }
        }
        let Some(qualifier) = qualifier else {
            return self.unqualified(name, scopes, no_target, false, how, found);
        };
        let written_as = name_of(qualifier, self.source);
        let lower = written_as.to_lowercase();
        for scope in scopes.iter().rev() {
            if scope.hidden.contains(&lower) {
                return;
            }
            let by_alias = scope.tables.iter().find(|(_, alias)| alias.as_deref() == Some(lower.as_str()));
            let by_name = || {
                scope.tables.iter().find(|(table, alias)| {
                    let table = table.to_lowercase();
                    alias.is_none() && (table == lower || table.rsplit('.').next() == Some(lower.as_str()) || lower.ends_with(&format!(".{table}")))
                })
            };
            if let Some((table, _)) = by_alias.or_else(by_name) {
                return self.named(&table.clone(), name, how, found);
            }
        }
    }

    /// A column named without its table: it can be in any table of the queries it is in.
    fn unqualified(&self, name: Node, scopes: &[Scope], no_target: bool, every: bool, how: TableHow, found: &mut Found) {
        let column = self.text(name);
        let lower = column.to_lowercase();
        if column.is_empty() || column.contains(VALUE) || scopes.is_empty() {
            return;
        }
        // `ORDER BY n` after `count(*) AS n`
        if scopes.last().is_some_and(|s| s.outputs.contains(&lower)) && !every {
            return;
        }
        let every = every || scopes.last().is_some_and(|s| s.using.contains(&lower));
        let (mut tables, mut unknown) = (Vec::new(), Vec::new());
        for (i, scope) in scopes.iter().enumerate().rev() {
            let innermost = i + 1 == scopes.len();
            let level: Vec<String> = scope
                .tables
                .iter()
                .filter(|(table, _)| !(innermost && no_target && scope.target.as_ref() == Some(table)))
                .map(|(table, _)| table.clone())
                .collect();
            tables.push(level);
            unknown.push(scope.unknown);
        }
        found.columns.push(ColumnUse { name: column, tables, unknown, every, line: self.line(name), how });
    }

    /// `INSERT INTO t (a, b)`, and `JOIN u USING (a)`, which names the column of both tables
    fn column(&self, node: Node, scopes: &[Scope], found: &mut Found) {
        let list = node.parent();
        let owner = list.and_then(|l| l.parent());
        let name = node.child_by_field_name("name").or_else(|| children(node).into_iter().find(|c| c.kind() == "identifier"));
        let Some(name) = name else { return };
        match owner.map(|o| o.kind()) {
            Some("insert") => {
                let table = owner.and_then(first_reference).map(|r| name_of(r, self.source));
                if let Some(table) = table {
                    self.named(&table, name, TableHow::Write, found);
                }
            }
            Some("join") => self.unqualified(name, scopes, false, true, TableHow::Read, found),
            _ => {}
        }
    }
}
