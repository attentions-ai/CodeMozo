//! Links SQL to the database tables it names.
//!
//! A table is defined by a `.sql` file, a migration or a model class. A name is never enough to say
//! which of them SQL means, because two databases can each have a `users` table. Something must show
//! which database the SQL runs on: the repository defines the table itself, it uses the models of
//! a repository that defines it, or the user said which repository's database it uses. Otherwise
//! the use stays unresolved, and the repository gets a question.

use crate::ask::{Answer, Answers};
use crate::facts::{Arg, Class, ColumnUse, Expr, ExprKind, Line, Stmt, TableHow};
use crate::map::{AddressUse, Link, LinkKind, Question, Unresolved};
use crate::names::{Def, Kind, Names, Step, SymId};
use crate::world::{FileId, Lang, RepoId};
use std::collections::{BTreeMap, BTreeSet};
use crate::fast::{HashMap, HashSet};

/// The answer that names the database of a repository's SQL
pub const DATABASE: &str = "database";

#[derive(Default)]
pub struct Followed {
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
    pub questions: Vec<Question>,
    /// Other names of model classes and their fields: the table, and the column, as `berths.name`
    pub aliases: Vec<(SymId, String)>,
}

/// A definition of a table
struct Table {
    symbol: SymId,
    repo: RepoId,
    schema: Option<String>,
}

/// The schema and the name of a table as written, in lower case: `harbor.berths` is
/// `(Some("harbor"), "berths")`
fn split(name: &str) -> (Option<String>, String) {
    let lower = name.to_lowercase();
    match lower.rsplit_once('.') {
        Some((schema, table)) => (Some(schema.rsplit('.').next().unwrap_or(schema).to_string()), table.to_string()),
        None => (None, lower),
    }
}

/// The tables that model classes are, with each name the table can go by: a model that names its
/// table has one, and one named after its class has the names that the usual ways of naming give.
///
/// - Python: SQLAlchemy's `__tablename__`, SQLModel's `table=True`, and Django's models, as
///   `app_model` or `Meta.db_table`.
/// - Java and Kotlin: JPA's `@Entity`, named by `@Table(name = ...)`.
/// - TypeScript: TypeORM's `@Entity("name")` and `@ViewEntity`.
/// - C#: Entity Framework's `[Table("name")]`, the name of a `DbSet<T>`, and `ToTable("name")` in an
///   `IEntityTypeConfiguration<T>`. `links` say which class each of these means.
fn model_tables(n: &Names, links: &[Link]) -> HashMap<SymId, Vec<String>> {
    let mut out: HashMap<SymId, Vec<String>> = HashMap::default();
    // C#: the classes that each line of a file names, to know which class `DbSet<Ship>` means
    let mut named: HashMap<(FileId, Line), Vec<SymId>> = HashMap::default();
    for l in links {
        if n.symbols[l.to].kind == Kind::Class {
            named.entry((n.symbols[l.from].file, l.line)).or_default().push(l.to);
        }
    }
    let class_at = |file: FileId, hint: &Expr| -> Option<SymId> {
        let name = last_name(hint)?;
        named.get(&(file, hint.line))?.iter().copied().find(|&c| n.symbols[c].name() == name.trim_end_matches("`1"))
    };
    let (mut sets, mut configured): (HashMap<SymId, String>, HashMap<SymId, Option<String>>) = Default::default();
    for (id, s) in n.symbols.iter().enumerate() {
        if s.kind != Kind::Class {
            continue;
        }
        let file = s.file;
        for def in &s.defs {
            let Def::Class(c) = def else { continue };
            let names = match n.world.files[file].lang {
                Lang::Python => python_model(n, file, c),
                lang if lang.spec().jvm => jpa_entity(c),
                Lang::TypeScript => typeorm_entity(c),
                Lang::CSharp => {
                    for (set, entity) in db_sets(c) {
                        if let Some(entity) = class_at(file, entity) {
                            sets.entry(entity).or_insert(set);
                        }
                    }
                    if let Some((entity, table)) = configuration(c)
                        && let Some(entity) = class_at(file, entity)
                    {
                        configured.insert(entity, table);
                    }
                    for (entity, table) in entities(c) {
                        let class = match entity {
                            Entity::Type(hint) => class_at(file, hint).or_else(|| last_name(hint).and_then(|name| one_class(n.lookup_class(file, name)))),
                            // `"Harbor.Quay.Data.Capstan"`: the class of that name in that namespace
                            Entity::Named(full) => full.rsplit_once('.').and_then(|(space, name)| one_class(n.space_attr(file, space, name))),
                        };
                        if let Some(class) = class {
                            configured.insert(class, Some(table));
                        }
                    }
                    table_attribute(c).into_iter().collect()
                }
                _ => Vec::new(),
            };
            if !names.is_empty() {
                out.insert(id, names);
                break;
            }
        }
    }
    // C#: `ToTable` before `[Table]`, and that before the name of the `DbSet`
    for (entity, set) in sets {
        out.entry(entity).or_insert_with(|| vec![set]);
    }
    for (entity, table) in configured {
        match table {
            Some(table) => drop(out.insert(entity, vec![table])),
            None => drop(out.entry(entity).or_insert_with(|| vec![n.symbols[entity].name().to_string()])),
        }
    }
    out
}

/// The last name of a name or of a dotted name, as `Table` in `jakarta.persistence.Table`
fn last_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(name) | ExprKind::Attr(_, name) => Some(name),
        ExprKind::Index(of, _) | ExprKind::Call(of, _) => last_name(of),
        _ => None,
    }
}

fn text(e: &Expr) -> Option<&str> {
    if let ExprKind::Text(t) = &e.kind { Some(t) } else { None }
}

/// The table name with its schema, when it has one
fn in_schema(name: &str, schema: Option<&str>) -> String {
    match schema {
        Some(schema) if !schema.is_empty() => format!("{schema}.{name}"),
        _ => name.to_string(),
    }
}

/// The names a table named after its class can have: `ShipType` is `ship_type` in Spring, Hibernate
/// and TypeORM, and `shiptype` where the name is the class's.
fn named_after(class: &str) -> Vec<String> {
    let chars: Vec<char> = class.chars().collect();
    let mut snake = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| chars[b]);
        let after = chars.get(i + 1);
        let starts_word = c.is_uppercase()
            && (before.is_some_and(|b| b.is_lowercase() || b.is_ascii_digit())
                || before.is_some_and(|b| b.is_uppercase()) && after.is_some_and(|a| a.is_lowercase()));
        if starts_word {
            snake.push('_');
        }
        snake.extend(c.to_lowercase());
    }
    let plain = class.to_lowercase();
    if snake == plain { vec![plain] } else { vec![snake, plain] }
}

/// The value of a named part of an annotation or a call: `name = "x"`, `{ name: "x" }` or `Schema = "x"`
fn named<'e>(parts: &'e [Expr], args: &'e [Arg], key: &str) -> Option<&'e str> {
    let in_dict = |e: &'e Expr| match &e.kind {
        ExprKind::Dict(pairs) => pairs.iter().find_map(|(k, v)| {
            let k = k.as_ref()?;
            let name = text(k).or(if let ExprKind::Name(n) = &k.kind { Some(n.as_str()) } else { None })?;
            (name == key).then(|| text(v)).flatten()
        }),
        _ => None,
    };
    parts.iter().find_map(in_dict).or_else(|| {
        args.iter().find_map(|a| match a.name.as_deref() {
            Some(name) if name == key => text(&a.value),
            None => in_dict(&a.value),
            _ => None,
        })
    })
}

/// Python: SQLAlchemy's `__tablename__ = "berths"`, SQLModel's `table=True`, which names the table
/// after the class, and Django's models
fn python_model(n: &Names, file: FileId, c: &Class) -> Vec<String> {
    for stmt in &c.body {
        if let Stmt::Assign { targets, value: Some(value), .. } = stmt
            && targets.iter().any(|t| matches!(&t.kind, ExprKind::Name(n) if n == "__tablename__"))
            && let Some(table) = text(value)
        {
            return vec![table.to_string()];
        }
    }
    if c.bases.iter().any(|a| a.name.as_deref() == Some("table") && matches!(a.value.kind, ExprKind::Plain)) {
        return vec![c.name.to_lowercase()];
    }
    django_model(n, file, c).into_iter().collect()
}

/// Django: a model of a file that imports Django has the table `app_model`, where the app is the
/// folder of its `models.py` or of its `models` folder, unless its `Meta` names it with `db_table`.
/// An abstract model and a proxy have none of their own.
fn django_model(n: &Names, file: FileId, c: &Class) -> Option<String> {
    let is_model = |a: &Arg| match &a.value.kind {
        ExprKind::Attr(on, name) => name == "Model" && matches!(&on.kind, ExprKind::Name(m) if m == "models"),
        ExprKind::Name(name) => name == "Model",
        _ => false,
    };
    if !c.bases.iter().any(is_model) {
        return None;
    }
    let django = n.world.files[file].module.body.iter().any(|s| match s {
        Stmt::From { dotted, .. } | Stmt::Import { dotted, .. } => dotted == "django" || dotted.starts_with("django."),
        _ => false,
    });
    if !django {
        return None;
    }
    let meta = c.body.iter().find_map(|s| if let Stmt::Class(m) = s && m.name == "Meta" { Some(m) } else { None });
    let setting = |key: &str| {
        meta?.body.iter().find_map(|s| match s {
            Stmt::Assign { targets, value: Some(value), .. } if targets.iter().any(|t| matches!(&t.kind, ExprKind::Name(n) if n == key)) => Some(value),
            _ => None,
        })
    };
    // `abstract = True`: the reader keeps `True` and `False` alike, and only `True` is ever written.
    if ["abstract", "proxy"].iter().any(|key| setting(key).is_some_and(|v| matches!(v.kind, ExprKind::Plain))) {
        return None;
    }
    if let Some(table) = setting("db_table").and_then(text) {
        return Some(table.to_string());
    }
    let app = match setting("app_label").and_then(text) {
        Some(app) => app.to_string(),
        None => {
            let path = &n.world.files[file].path;
            let mut folders = path.split('/').rev().skip(1);
            let folder = folders.next()?;
            match folder == "models" {
                true => folders.next()?.to_string(),
                false => folder.to_string(),
            }
        }
    };
    Some(format!("{app}_{}", c.name.to_lowercase()))
}

/// JPA: `@Entity` with `@Table(name = "berths", schema = "harbor")`, or `@Entity(name = "Berth")`,
/// or else named after the class. Its entity name, which JPQL uses, names it too.
fn jpa_entity(c: &Class) -> Vec<String> {
    let annotation = |name: &str| {
        c.decorators.iter().find_map(|d| match &d.kind {
            ExprKind::Other(parts) if parts.first().and_then(last_name) == Some(name) => Some(&parts[1..]),
            _ => None,
        })
    };
    let Some(entity) = annotation("Entity") else { return Vec::new() };
    // JPQL, as `@Query("SELECT s FROM Ship s")`, names the entity, not its table.
    let entity_name = named(entity, &[], "name").unwrap_or(&c.name).to_string();
    let mut names = match annotation("Table").and_then(|t| Some((named(t, &[], "name")?, t))) {
        Some((name, table)) => vec![in_schema(name, named(table, &[], "schema"))],
        None if entity_name != c.name => vec![entity_name.clone()],
        None => named_after(&c.name),
    };
    if !names.iter().any(|n| n.eq_ignore_ascii_case(&entity_name)) {
        names.push(entity_name);
    }
    names
}

/// TypeORM: `@Entity("berths")`, `@Entity({ name: "berths", schema: "harbor" })` or `@Entity()`,
/// which names it after the class; and the same for `@ViewEntity`
fn typeorm_entity(c: &Class) -> Vec<String> {
    for d in &c.decorators {
        let ExprKind::Call(callee, args) = &d.kind else { continue };
        if !matches!(last_name(callee), Some("Entity" | "ViewEntity")) {
            continue;
        }
        let first = args.first().filter(|a| a.name.is_none()).and_then(|a| text(&a.value));
        let name = first.or_else(|| named(&[], args, "name")).or_else(|| named(&[], args, "tableName"));
        return match name {
            Some(name) => vec![in_schema(name, named(&[], args, "schema"))],
            None => named_after(&c.name),
        };
    }
    Vec::new()
}

/// Entity Framework: `[Table("berths", Schema = "harbor")]`
fn table_attribute(c: &Class) -> Option<String> {
    c.decorators.iter().find_map(|d| {
        let ExprKind::Call(callee, args) = &d.kind else { return None };
        if !matches!(last_name(callee), Some("Table" | "TableAttribute")) {
            return None;
        }
        let name = args.iter().find(|a| a.name.is_none()).and_then(|a| text(&a.value))?;
        Some(in_schema(name, named(&[], args, "Schema")))
    })
}

/// Entity Framework: each `DbSet<Ship> Ships` of a class, with the name, which names the table, and
/// the type of the entity
fn db_sets(c: &Class) -> Vec<(String, &Expr)> {
    c.body
        .iter()
        .filter_map(|s| {
            let Stmt::Assign { targets, hint: Some(hint), .. } = s else { return None };
            let ExprKind::Index(of, types) = &hint.kind else { return None };
            if !matches!(last_name(of), Some("DbSet`1" | "DbSet" | "IDbSet`1")) {
                return None;
            }
            let [ExprKind::Name(set)] = targets.iter().map(|t| &t.kind).collect::<Vec<_>>()[..] else { return None };
            Some((set.clone(), types.first()?))
        })
        .collect()
}

/// Entity Framework: a class that is `IEntityTypeConfiguration<Ship>`, with the table that its
/// `ToTable("ships")` names, if it does
fn configuration(c: &Class) -> Option<(&Expr, Option<String>)> {
    let entity = c.bases.iter().find_map(|b| match &b.value.kind {
        ExprKind::Index(of, types) if last_name(of).is_some_and(|n| n.starts_with("IEntityTypeConfiguration")) => types.first(),
        _ => None,
    })?;
    let mut table = None;
    let mut bodies: Vec<&[Stmt]> = vec![&c.body];
    let mut exprs: Vec<&Expr> = Vec::new();
    while let Some(body) = bodies.pop() {
        for stmt in body {
            let (e, b) = stmt.parts();
            exprs.extend(e);
            bodies.extend(b);
        }
    }
    while let Some(e) = exprs.pop() {
        if let ExprKind::Call(callee, args) = &e.kind
            && matches!(&callee.kind, ExprKind::Attr(_, m) if m == "ToTable")
        {
            let mut plain = args.iter().filter(|a| a.name.is_none()).filter_map(|a| text(&a.value));
            if let Some(name) = plain.next() {
                table = Some(in_schema(name, plain.next().or_else(|| named(&[], args, "schema"))));
            }
        }
        exprs.extend(e.parts());
    }
    Some((entity, table))
}

/// The one class that a name means
fn one_class(found: Vec<crate::names::Found>) -> Option<SymId> {
    match &found[..] {
        [crate::names::Found { target: crate::names::Target::Symbol(class), likely: false, .. }] => Some(*class),
        _ => None,
    }
}

/// The entity that a call of Entity Framework's `Entity` names
enum Entity<'e> {
    /// `Entity<Ship>()`
    Type(&'e Expr),
    /// `Entity("Harbor.Quay.Ship", ...)`, as the snapshots that the tools write
    Named(&'e str),
}

/// Entity Framework: the tables that a class names for entities with `Entity`, as a context does
/// in `OnModelCreating`: `modelBuilder.Entity<Ship>().ToTable("ships")`,
/// `modelBuilder.Entity<Ship>(b => { b.ToTable("ships", "harbor"); })` and
/// `modelBuilder.Entity("Harbor.Quay.Ship", b => { b.ToTable("ships"); })`.
fn entities(c: &Class) -> Vec<(Entity<'_>, String)> {
    /// The table that `ToTable("ships")` names, in an expression or in the function it holds
    fn to_table(e: &Expr, below: bool) -> Option<String> {
        if let ExprKind::Call(callee, args) = &e.kind
            && matches!(&callee.kind, ExprKind::Attr(_, m) if m == "ToTable")
        {
            let mut plain = args.iter().filter(|a| a.name.is_none()).filter_map(|a| text(&a.value));
            if let Some(name) = plain.next() {
                return Some(in_schema(name, plain.next().or_else(|| named(&[], args, "schema"))));
            }
        }
        if !below {
            return None;
        }
        if let ExprKind::Func(f) = &e.kind {
            let mut bodies: Vec<&[Stmt]> = vec![&f.body];
            while let Some(body) = bodies.pop() {
                for stmt in body {
                    let (exprs, inner) = stmt.parts();
                    if let Some(table) = exprs.into_iter().find_map(|e| to_table(e, true)) {
                        return Some(table);
                    }
                    bodies.extend(inner);
                }
            }
        }
        e.parts().into_iter().find_map(|part| to_table(part, true))
    }
    /// The entity of `x.Entity<Ship>(...)` or `x.Entity("Harbor.Quay.Ship", ...)`, with what the
    /// call is given
    fn entity(e: &Expr) -> Option<(Entity<'_>, &[Arg])> {
        let is_entity = |call: &Expr| matches!(&call.kind, ExprKind::Attr(_, m) if m == "Entity");
        match &e.kind {
            ExprKind::Other(parts) => match &parts[..] {
                [Expr { kind: ExprKind::Call(callee, args), .. }, hint] if is_entity(callee) => Some((Entity::Type(hint), &args[..])),
                _ => None,
            },
            ExprKind::Call(callee, args) if is_entity(callee) => {
                let full = args.first().filter(|a| a.name.is_none()).and_then(|a| text(&a.value))?;
                Some((Entity::Named(full), &args[..]))
            }
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut bodies: Vec<&[Stmt]> = vec![&c.body];
    let mut exprs: Vec<&Expr> = Vec::new();
    while let Some(body) = bodies.pop() {
        for stmt in body {
            let (e, b) = stmt.parts();
            exprs.extend(e);
            bodies.extend(b);
        }
    }
    while let Some(e) = exprs.pop() {
        // `Entity<Ship>().ToTable("ships")`: the table is named on what `Entity` gives.
        if let ExprKind::Call(callee, _) = &e.kind
            && let ExprKind::Attr(base, m) = &callee.kind
            && m == "ToTable"
            && let Some((found, _)) = entity(base)
            && let Some(table) = to_table(e, false)
        {
            out.push((found, table));
        } else if let Some((found, args)) = entity(e)
            && let Some(table) = args.iter().find_map(|a| to_table(&a.value, true))
        {
            // `Entity<Ship>(b => { b.ToTable("ships"); })`: it is named in the function it is given.
            out.push((found, table));
        }
        if let ExprKind::Func(f) = &e.kind {
            bodies.push(&f.body);
            while let Some(body) = bodies.pop() {
                for stmt in body {
                    let (e, b) = stmt.parts();
                    exprs.extend(e);
                    bodies.extend(b);
                }
            }
        }
        exprs.extend(e.parts());
    }
    out
}

/// What SQL in a file means by the name of a table
enum Choice<'t> {
    /// No table of the code has that name.
    None,
    /// The SQL is inside the definition of that table, as a model's query of its own table.
    Inside(&'t Table),
    /// The definitions that fit, and those that something shows the SQL runs on, each with the
    /// place that shows it when it is not the repository's own
    Fit(Vec<&'t Table>, Vec<(&'t Table, Option<Step>)>),
}

/// The tables, as code defines them, and what shows which database the SQL of a repository uses
struct Tables<'t> {
    n: &'t Names<'t>,
    /// Every definition of each table, by its name in lower case
    by_name: HashMap<String, Vec<Table>>,
    /// The repositories whose models each repository uses, with the first place that shows it
    uses_models: HashMap<(RepoId, RepoId), Step>,
    /// The model classes that each file imports or uses
    used_in: HashSet<(FileId, SymId)>,
    answers: &'t Answers,
}

impl Tables<'_> {
    fn answered(&self, repo: RepoId) -> Option<&Answer> {
        self.answers.get(&self.n.world.repos[repo].name, DATABASE)
    }

    fn choose(&self, file: FileId, name: &str, from: SymId) -> Choice<'_> {
        let (n, world) = (self.n, self.n.world);
        let f = &world.files[file];
        let (schema, bare) = split(name);
        let Some(defs) = self.by_name.get(&bare) else { return Choice::None };
        // SQL inside the definition of its own table, as a model's query of its own table or a
        // table's key to itself, is no use of another.
        let inside = |t: &&Table| std::iter::successors(Some(from), |&s| n.symbols[s].parent).any(|s| s == t.symbol);
        if let Some(t) = defs.iter().find(inside) {
            return Choice::Inside(t);
        }
        // A table that only tests define is not one that the code outside tests uses.
        let test_only = |t: &Table| world.files[n.symbols[t.symbol].file].is_test && !f.is_test;
        let fits = |t: &&Table| !test_only(t) && (schema.is_none() || t.schema.is_none() || t.schema == schema);
        let fit: Vec<&Table> = defs.iter().filter(fits).collect();
        // The first of these that shows a database: the repository's own tables, the user's
        // answer, the models it uses
        let own: Vec<&Table> = fit.iter().copied().filter(|t| t.repo == f.repo).collect();
        let mut own = nearest(n, file, own);
        // Of models that are as near, as one for each database, the ones that the file uses
        if own.len() > 1 && own.iter().any(|t| self.used_in.contains(&(file, t.symbol))) {
            own.retain(|t| self.used_in.contains(&(file, t.symbol)));
        }
        let own: Vec<(&Table, Option<Step>)> = own.into_iter().map(|t| (t, None)).collect();
        let chosen = if !own.is_empty() {
            own
        } else if let Some(Answer::Goes { repo, .. }) = self.answered(f.repo) {
            fit.iter().filter(|t| world.repos[t.repo].name == *repo).map(|t| (*t, None)).collect()
        } else {
            fit.iter().filter_map(|t| Some((*t, Some(self.uses_models.get(&(f.repo, t.repo))?.clone())))).collect()
        };
        Choice::Fit(fit, chosen)
    }
}

/// `links` are the links found so far: they show whose models a repository uses, and the parents
/// of model classes.
pub fn follow(n: &Names, links: &[Link], answers: &Answers) -> Followed {
    let world = n.world;
    let repo_of = |s: SymId| world.files[n.symbols[s].file].repo;
    let mut by_name: HashMap<String, Vec<Table>> = HashMap::default();
    let mut model_files: HashSet<FileId> = HashSet::default();
    let models = model_tables(n, links);
    for (id, s) in n.symbols.iter().enumerate() {
        let names = match s.kind {
            Kind::Table => vec![s.qual.clone()],
            Kind::Class => match models.get(&id) {
                Some(names) => names.clone(),
                None => continue,
            },
            _ => continue,
        };
        for name in names {
            let (schema, bare) = split(&name);
            by_name.entry(bare).or_default().push(Table { symbol: id, repo: repo_of(id), schema });
        }
        model_files.insert(s.file);
    }
    // The procedures and functions that `.sql` files define. SQL that calls one means it by the
    // same rule as a table: something must show which database the SQL runs on.
    let mut procedures: HashMap<String, Vec<Table>> = HashMap::default();
    for (id, s) in n.symbols.iter().enumerate() {
        if s.kind == Kind::Function && world.files[s.file].lang == Lang::Sql {
            let (schema, bare) = split(&s.qual);
            procedures.entry(bare).or_default().push(Table { symbol: id, repo: repo_of(id), schema });
        }
    }
    let mut out = Followed::default();
    if by_name.is_empty() && procedures.is_empty() {
        return out;
    }
    let mut uses_models: HashMap<(RepoId, RepoId), Step> = HashMap::default();
    for l in links {
        let to = n.symbols[l.to].file;
        let (from_repo, to_repo) = (repo_of(l.from), world.files[to].repo);
        if from_repo != to_repo && model_files.contains(&to) {
            let step = Step { file: n.symbols[l.from].file, line: l.line, what: "uses the models of that repository" };
            // the earliest place, so the proof is the same on every run whatever order the links come in
            let kept = uses_models.entry((from_repo, to_repo)).or_insert_with(|| step.clone());
            if (step.file, step.line) < (kept.file, kept.line) {
                *kept = step;
            }
        }
    }
    let used_in = links.iter().filter(|l| models.contains_key(&l.to)).map(|l| (n.symbols[l.from].file, l.to)).collect();
    let procedures = Tables { n, by_name: procedures, uses_models: uses_models.clone(), used_in: HashSet::default(), answers };
    let tables = Tables { n, by_name, uses_models, used_in, answers };
    let columns = Columns::new(n, links, &models);
    out.aliases = columns.aliases(n, &models);
    let mut questions: BTreeMap<RepoId, (Vec<AddressUse>, BTreeMap<RepoId, BTreeSet<String>>)> = BTreeMap::new();
    let mut by_file: Vec<Vec<SymId>> = vec![Vec::new(); world.files.len()];
    for (id, s) in n.symbols.iter().enumerate() {
        by_file[s.file].push(id);
    }
    for (file, f) in world.files.iter().enumerate() {
        for used in &f.module.tables {
            let from = holder(n, &by_file[file], file, used.line);
            if used.how == TableHow::Calls {
                // A procedure that no database of the code defines is the database's own.
                let Choice::Fit(_, chosen) = procedures.choose(file, &used.name, from) else { continue };
                for (p, through) in chosen {
                    let def = &n.symbols[p.symbol];
                    let proof = std::iter::once(Step { file, line: used.line, what: "SQL calls the procedure" })
                        .chain(through)
                        .chain([Step { file: def.file, line: def.line, what: "the procedure is defined here" }])
                        .collect();
                    out.links.push(Link { from, to: p.symbol, kind: LinkKind::Call, line: used.line, likely: true, proof });
                }
                continue;
            }
            let Choice::Fit(fit, chosen) = tables.choose(file, &used.name, from) else { continue };
            if fit.is_empty() {
                continue;
            }
            let here = Step { file, line: used.line, what: "SQL names the table" };
            let kind = if used.how == TableHow::Refers { LinkKind::Relation } else { LinkKind::Table };
            let linked = !chosen.is_empty();
            for (t, through) in chosen {
                let def = &n.symbols[t.symbol];
                let proof = std::iter::once(here.clone())
                    .chain(through)
                    .chain([Step { file: def.file, line: def.line, what: "the table is defined here" }])
                    .collect();
                out.links.push(Link { from, to: t.symbol, kind, line: used.line, likely: true, proof });
            }
            if linked || tables.answered(f.repo).is_some() {
                continue;
            }
            let (_, bare) = split(&used.name);
            let elsewhere: BTreeSet<&str> = fit.iter().map(|t| world.repos[t.repo].name.as_str()).collect();
            let why = format!("the table is defined in {}, and which database this SQL runs on is not known", elsewhere.into_iter().collect::<Vec<_>>().join(", "));
            out.unresolved.push(Unresolved { from, line: used.line, name: used.name.clone(), why, maybe: fit.iter().map(|t| t.symbol).collect() });
            let (uses, choices) = questions.entry(f.repo).or_default();
            uses.push(AddressUse { from, line: used.line, call: format!("table {}", used.name) });
            for t in &fit {
                choices.entry(t.repo).or_default().insert(bare.clone());
            }
        }
        for used in &f.module.columns {
            let from = holder(n, &by_file[file], file, used.line);
            columns.follow(&tables, file, from, used, &mut out);
        }
    }
    for (repo, (uses, choices)) in questions {
        // The repository that defines the most of the tables first
        let mut ranked: Vec<(usize, &str)> = choices.iter().map(|(r, names)| (names.len(), world.repos[*r].name.as_str())).collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        out.questions.push(Question { repo, name: DATABASE.to_string(), uses, choices: ranked.into_iter().map(|(_, r)| r.to_string()).collect() });
    }
    out
}

/// The columns of each table, by their names in lower case
struct Columns {
    /// The columns that a table's definition has: `CREATE TABLE`, or the fields of a model class
    /// and of its parents
    of: HashMap<SymId, Vec<(String, SymId)>>,
    /// Columns that a migration adds to a table of its repository, by the table's name in lower
    /// case
    added: HashMap<(RepoId, String), Vec<(String, SymId)>>,
}

impl Columns {
    fn new(n: &Names, links: &[Link], models: &HashMap<SymId, Vec<String>>) -> Columns {
        let mut of: HashMap<SymId, Vec<(String, SymId)>> = HashMap::default();
        let mut added: HashMap<(RepoId, String), Vec<(String, SymId)>> = HashMap::default();
        let mut fields: HashMap<(SymId, &str), SymId> = HashMap::default();
        for (id, s) in n.symbols.iter().enumerate() {
            match (s.kind, s.parent) {
                (Kind::Column, Some(table)) if n.symbols[table].kind == Kind::Table => {
                    of.entry(table).or_default().push((s.name().to_lowercase(), id));
                }
                (Kind::Column, _) => {
                    let table = s.qual.rsplit_once('.').map_or("", |(t, _)| t);
                    let repo = n.world.files[s.file].repo;
                    added.entry((repo, split(table).1)).or_default().push((s.name().to_lowercase(), id));
                }
                (Kind::Variable, Some(class)) if n.symbols[class].kind == Kind::Class => drop(fields.insert((class, s.name()), id)),
                _ => {}
            }
        }
        let mut parents: HashMap<SymId, Vec<SymId>> = HashMap::default();
        for l in links.iter().filter(|l| l.kind == LinkKind::Inherits) {
            parents.entry(l.from).or_default().push(l.to);
        }
        for &model in models.keys() {
            // The model, then its parents, as a mixin that holds the columns every model has
            let (mut next, mut seen, mut columns) = (vec![model], HashSet::from_iter([model]), Vec::new());
            while let Some(class) = next.pop() {
                columns.extend(model_columns(n, class, &fields));
                next.extend(parents.get(&class).into_iter().flatten().copied().filter(|p| seen.insert(*p)));
            }
            of.insert(model, columns);
        }
        Columns { of, added }
    }

    /// The other names of model classes and of their fields: the table that a class is, and the
    /// column, as `berths.name`, that a field is
    fn aliases(&self, n: &Names, models: &HashMap<SymId, Vec<String>>) -> Vec<(SymId, String)> {
        let mut out = BTreeSet::new();
        for (&model, tables) in models {
            for table in tables {
                out.insert((model, table.clone()));
                for (column, field) in self.of.get(&model).into_iter().flatten() {
                    if n.symbols[*field].kind == Kind::Variable {
                        out.insert((*field, format!("{table}.{column}")));
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// Whether the columns of a table are known to SQL in `file`
    fn known(&self, n: &Names, file: FileId, t: &Table, table: &str) -> bool {
        let files = &n.world.files;
        let seen = |c: &SymId| files[file].is_test || !files[n.symbols[*c].file].is_test;
        self.of.get(&t.symbol).is_some_and(|l| !l.is_empty())
            || self.added.get(&(t.repo, split(table).1)).is_some_and(|l| l.iter().any(|(_, c)| seen(c)))
    }

    /// The columns of that name in a definition of a table, as SQL in `file` names the table
    fn in_table(&self, n: &Names, file: FileId, t: &Table, table: &str, column: &str) -> Vec<SymId> {
        let named = |list: &Vec<(String, SymId)>| list.iter().filter(|(c, _)| c == column).map(|(_, s)| *s).collect::<Vec<_>>();
        let own = self.of.get(&t.symbol).map(named).unwrap_or_default();
        if !own.is_empty() || n.symbols[t.symbol].kind == Kind::Class {
            return own;
        }
        // A column that only a test adds is not one that the code outside tests uses.
        let files = &n.world.files;
        let mut added = self.added.get(&(t.repo, split(table).1)).map(named).unwrap_or_default();
        added.retain(|c| files[file].is_test || !files[n.symbols[*c].file].is_test);
        added
    }

    /// Links a column that SQL names to its table's column. A column named without its table is
    /// in the innermost query that has a table with that column.
    fn follow(&self, tables: &Tables, file: FileId, from: SymId, used: &ColumnUse, out: &mut Followed) {
        let n = tables.n;
        let column = used.name.to_lowercase();
        for (level, names) in used.tables.iter().enumerate() {
            let mut unknown = used.unknown.get(level).copied().unwrap_or(true);
            // Each column found, with its table as the SQL names it
            let mut found: Vec<(&str, SymId, Option<Step>)> = Vec::new();
            for name in names {
                let chosen = match tables.choose(file, name, from) {
                    Choice::None => Vec::new(),
                    // The definition of a table names its own columns, as a key or a check.
                    Choice::Inside(t) if !in_code(n, from, t.symbol) => return,
                    Choice::Inside(t) => vec![(t, None)],
                    Choice::Fit(_, chosen) => chosen,
                };
                if chosen.is_empty() {
                    unknown = true;
                }
                for (t, through) in chosen {
                    // A table whose columns are not known, as one that `CREATE TABLE ... AS SELECT`
                    // makes, or a view, may have the column.
                    unknown |= !self.known(n, file, t, name);
                    for c in self.in_table(n, file, t, name, &column) {
                        found.push((name, c, through.clone()));
                    }
                }
            }
            if found.is_empty() {
                if unknown {
                    return;
                }
                continue;
            }
            let in_tables: BTreeSet<String> = found.iter().map(|(t, ..)| split(t).1).collect();
            if in_tables.len() > 1 && !used.every {
                let why = format!("the column is in more than one of the tables {}", in_tables.into_iter().collect::<Vec<_>>().join(", "));
                out.unresolved.push(Unresolved { from, line: used.line, name: used.name.clone(), why, maybe: found.iter().map(|f| f.1).collect() });
                return;
            }
            let kind = if used.how == TableHow::Refers { LinkKind::Relation } else { LinkKind::Column };
            let here = Step { file, line: used.line, what: "SQL names the column" };
            for (_, c, through) in found {
                let def = &n.symbols[c];
                let proof = std::iter::once(here.clone())
                    .chain(through)
                    .chain([Step { file: def.file, line: def.line, what: "the column is defined here" }])
                    .collect();
                out.links.push(Link { from, to: c, kind, line: used.line, likely: true, proof });
            }
            return;
        }
    }
}

/// Whether SQL in `from`, inside the definition of a table, is in code that runs, as a method of a
/// model, and not a part of the definition itself
fn in_code(n: &Names, from: SymId, table: SymId) -> bool {
    std::iter::successors(Some(from), |&s| n.symbols[s].parent)
        .take_while(|&s| s != table)
        .any(|s| matches!(n.symbols[s].kind, Kind::Function | Kind::Method))
}

/// The columns that the fields of a model class are, with each name the column can go by
fn model_columns(n: &Names, class: SymId, fields: &HashMap<(SymId, &str), SymId>) -> Vec<(String, SymId)> {
    let s = &n.symbols[class];
    let lang = n.world.files[s.file].lang;
    let Some(Def::Class(c)) = s.defs.iter().find(|d| matches!(d, Def::Class(_))) else { return Vec::new() };
    let mut out = Vec::new();
    // The annotations of a field come before it.
    let mut notes: Vec<&Expr> = Vec::new();
    for stmt in &c.body {
        match stmt {
            Stmt::Expr(e) => notes.push(e),
            Stmt::Assign { targets, hint, value } => {
                if let [Expr { kind: ExprKind::Name(field), .. }] = &targets[..]
                    && let Some(&symbol) = fields.get(&(class, field.as_str()))
                {
                    for column in column_names(lang, field, hint.as_ref(), value.as_ref(), &notes) {
                        out.push((column.to_lowercase(), symbol));
                    }
                }
                notes.clear();
            }
            _ => notes.clear(),
        }
    }
    out
}

/// The name of an annotation, a decorator or an attribute, with what it is given
fn annotation(e: &Expr) -> Option<(&str, &[Expr], &[Arg])> {
    match &e.kind {
        ExprKind::Other(parts) => Some((parts.first().and_then(last_name)?, &parts[1..], &[])),
        ExprKind::Call(callee, args) => Some((last_name(callee)?, &[], args)),
        ExprKind::Name(name) | ExprKind::Attr(_, name) => Some((name, &[], &[])),
        _ => None,
    }
}

/// TypeORM's decorators of a column
const TYPEORM_COLUMNS: [&str; 8] = [
    "Column",
    "PrimaryColumn",
    "PrimaryGeneratedColumn",
    "CreateDateColumn",
    "UpdateDateColumn",
    "DeleteDateColumn",
    "VersionColumn",
    "ObjectIdColumn",
];

/// The names of the column that a field of a model class is. None when it is no column, as a
/// relation to many rows.
fn column_names(lang: Lang, field: &str, hint: Option<&Expr>, value: Option<&Expr>, notes: &[&Expr]) -> Vec<String> {
    let note = |names: &[&str]| notes.iter().find_map(|e| annotation(e).filter(|(name, ..)| names.contains(name)));
    let given = |names: &[&str]| note(names).and_then(|(_, parts, args)| named(parts, args, "name")).map(str::to_string);
    match lang {
        Lang::Python => python_column(field, hint, value),
        // JPA, on the JVM, where Spring names a column `berth_id` after the field `berthId`
        lang if lang.spec().jvm => {
            if note(&["Transient", "OneToMany", "ManyToMany"]).is_some() {
                return Vec::new();
            }
            if let Some(name) = given(&["Column", "JoinColumn"]) {
                return vec![name];
            }
            if note(&["ManyToOne", "OneToOne"]).is_some() {
                return named_after(field).into_iter().map(|f| format!("{f}_id")).collect();
            }
            named_after(field)
        }
        Lang::TypeScript => {
            if let Some(name) = given(&["JoinColumn"]) {
                return vec![name];
            }
            if note(&["ManyToOne", "OneToOne"]).is_some() {
                return vec![format!("{field}Id"), format!("{}_id", named_after(field)[0])];
            }
            if note(&TYPEORM_COLUMNS).is_none() {
                return Vec::new();
            }
            given(&TYPEORM_COLUMNS).map_or_else(|| named_after(field), |name| vec![name])
        }
        // Entity Framework: every property, but a collection of other rows
        Lang::CSharp => {
            if note(&["NotMapped", "NotMappedAttribute"]).is_some() {
                return Vec::new();
            }
            let column = note(&["Column", "ColumnAttribute"]).and_then(|(_, _, args)| args.iter().find(|a| a.name.is_none()).and_then(|a| text(&a.value)));
            if let Some(name) = column {
                return vec![name.to_string()];
            }
            let many = ["ICollection", "IList", "List", "IEnumerable", "HashSet", "ISet", "IReadOnlyCollection"];
            if hint.and_then(last_name).is_some_and(|h| many.contains(&h.split('`').next().unwrap_or(h))) {
                return Vec::new();
            }
            vec![field.to_string()]
        }
        _ => Vec::new(),
    }
}

/// SQLAlchemy's `Column` and `mapped_column`, `Mapped[...]`, SQLModel's fields, and Django's
fn python_column(field: &str, hint: Option<&Expr>, value: Option<&Expr>) -> Vec<String> {
    if field.starts_with("__") {
        return Vec::new();
    }
    let keyword = |args: &[Arg], key: &str| args.iter().find(|a| a.name.as_deref() == Some(key)).and_then(|a| text(&a.value)).map(str::to_string);
    let Some(value) = value else {
        // `name: Mapped[str]`, and a field of SQLModel
        return match hint.and_then(last_name) {
            Some("ClassVar") | None => Vec::new(),
            Some(_) => vec![field.to_string()],
        };
    };
    let ExprKind::Call(callee, args) = &value.kind else { return Vec::new() };
    match last_name(callee).unwrap_or_default() {
        "Column" | "mapped_column" => {
            let first = args.iter().find(|a| a.name.is_none()).and_then(|a| text(&a.value)).map(str::to_string);
            vec![first.or_else(|| keyword(args, "name")).unwrap_or_else(|| field.to_string())]
        }
        // Django keeps a key to another row in `ship_id`.
        "ForeignKey" | "OneToOneField" => vec![keyword(args, "db_column").unwrap_or_else(|| format!("{field}_id"))],
        "ManyToManyField" => Vec::new(),
        name if name.ends_with("Field") => vec![keyword(args, "db_column").unwrap_or_else(|| field.to_string())],
        _ => Vec::new(),
    }
}

/// Of a repository's own definitions of a table, the ones nearest to the SQL that names it: in its
/// file, or else in the folder that shares the most of its path. A repository that keeps a schema
/// for each database it runs on, in a folder for each, means the one beside the SQL. Definitions
/// equally near are all kept, as a table that later migrations make again.
fn nearest<'t>(n: &Names, file: FileId, own: Vec<&'t Table>) -> Vec<&'t Table> {
    let files = &n.world.files;
    let folders = |f: FileId| files[f].path.rsplit_once('/').map_or("", |(dir, _)| dir).split('/').collect::<Vec<_>>();
    let here = folders(file);
    let near = |t: &Table| {
        let def = n.symbols[t.symbol].file;
        match def == file {
            true => usize::MAX,
            false => here.iter().zip(folders(def)).take_while(|(a, b)| *a == b).count(),
        }
    };
    let best = own.iter().map(|t| near(t)).max();
    own.into_iter().filter(|t| Some(near(t)) == best).collect()
}

/// The innermost symbol of a file that holds a line: a function, a class, a view, or the file.
/// `symbols` are the file's.
fn holder(n: &Names, symbols: &[SymId], file: FileId, line: Line) -> SymId {
    let mut best = n.modules[file];
    for &id in symbols {
        let s = &n.symbols[id];
        let inside = s.line <= line && line <= s.end && s.kind != Kind::Module;
        let tighter = n.symbols[best].kind == Kind::Module || s.end - s.line <= n.symbols[best].end - n.symbols[best].line;
        if inside && tighter {
            best = id;
        }
    }
    best
}
