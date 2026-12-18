//! Links SQL to the database tables it names.
//!
//! A table is defined by a `.sql` file, a migration or a model class. A name is never enough to say
//! which of them SQL means, because two databases can each have a `users` table. Something must show
//! which database the SQL runs on: the repository defines the table itself, it uses the models of
//! a repository that defines it, or the user said which repository's database it uses. Otherwise
//! the use stays unresolved, and the repository gets a question.

use crate::ask::{Answer, Answers};
use crate::facts::{Arg, Class, Expr, ExprKind, Line, Stmt, TableHow};
use crate::map::{AddressUse, Link, LinkKind, Question, Unresolved};
use crate::names::{Def, Kind, Names, Step, SymId};
use crate::world::{FileId, Lang, RepoId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The answer that names the database of a repository's SQL
pub const DATABASE: &str = "database";

#[derive(Default)]
pub struct Followed {
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
    pub questions: Vec<Question>,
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
    let mut out: HashMap<SymId, Vec<String>> = HashMap::new();
    // C#: the classes that each line of a file names, to know which class `DbSet<Ship>` means
    let mut named: HashMap<(FileId, Line), Vec<SymId>> = HashMap::new();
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
                Lang::Java | Lang::Kotlin => jpa_entity(c),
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

/// `links` are the links found so far: they show whose models a repository uses.
pub fn follow(n: &Names, links: &[Link], answers: &Answers) -> Followed {
    let world = n.world;
    let repo_of = |s: SymId| world.files[n.symbols[s].file].repo;
    // Every definition of each table, by its name in lower case
    let mut tables: HashMap<String, Vec<Table>> = HashMap::new();
    let mut model_files: HashSet<FileId> = HashSet::new();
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
            tables.entry(bare).or_default().push(Table { symbol: id, repo: repo_of(id), schema });
        }
        model_files.insert(s.file);
    }
    let mut out = Followed::default();
    if tables.is_empty() {
        return out;
    }
    // The repositories whose models each repository uses, with the first place that shows it
    let mut uses_models: HashMap<(RepoId, RepoId), Step> = HashMap::new();
    for l in links {
        let to = n.symbols[l.to].file;
        let (from_repo, to_repo) = (repo_of(l.from), world.files[to].repo);
        if from_repo != to_repo && model_files.contains(&to) {
            let step = Step { file: n.symbols[l.from].file, line: l.line, what: "uses the models of that repository" };
            uses_models.entry((from_repo, to_repo)).or_insert(step);
        }
    }
    let answered = |repo: RepoId| -> Option<&Answer> { answers.get(&world.repos[repo].name, DATABASE) };
    let mut questions: BTreeMap<RepoId, (Vec<AddressUse>, BTreeMap<RepoId, BTreeSet<String>>)> = BTreeMap::new();
    let mut by_file: Vec<Vec<SymId>> = vec![Vec::new(); world.files.len()];
    for (id, s) in n.symbols.iter().enumerate() {
        by_file[s.file].push(id);
    }
    for (file, f) in world.files.iter().enumerate() {
        for used in &f.module.tables {
            let (schema, bare) = split(&used.name);
            let Some(defs) = tables.get(&bare) else { continue };
            let from = holder(n, &by_file[file], file, used.line);
            // SQL inside the definition of its own table, as a model's query of its own table or a
            // table's key to itself, is no use of another.
            let inside = |t: &Table| std::iter::successors(Some(from), |&s| n.symbols[s].parent).any(|s| s == t.symbol);
            if defs.iter().any(inside) {
                continue;
            }
            // A table that only tests define is not one that the code outside tests uses.
            let test_only = |t: &Table| world.files[n.symbols[t.symbol].file].is_test && !f.is_test;
            let fits = |t: &&Table| !test_only(t) && (schema.is_none() || t.schema.is_none() || t.schema == schema);
            let fit: Vec<&Table> = defs.iter().filter(fits).collect();
            if fit.is_empty() {
                continue;
            }
            let here = Step { file, line: used.line, what: "SQL names the table" };
            let kind = if used.how == TableHow::Refers { LinkKind::Relation } else { LinkKind::Table };
            // The first of these that shows a database: the repository's own tables, the user's
            // answer, the models it uses
            let own: Vec<&Table> = fit.iter().copied().filter(|t| t.repo == f.repo).collect();
            let own: Vec<(&Table, Option<Step>)> = nearest(n, file, own).into_iter().map(|t| (t, None)).collect();
            let chosen = if !own.is_empty() {
                own
            } else if let Some(Answer::Goes { repo, .. }) = answered(f.repo) {
                fit.iter().filter(|t| world.repos[t.repo].name == *repo).map(|t| (*t, None)).collect()
            } else {
                fit.iter().filter_map(|t| Some((*t, Some(uses_models.get(&(f.repo, t.repo))?.clone())))).collect()
            };
            let linked = !chosen.is_empty();
            for (t, through) in chosen {
                let def = &n.symbols[t.symbol];
                let proof = std::iter::once(here.clone())
                    .chain(through)
                    .chain([Step { file: def.file, line: def.line, what: "the table is defined here" }])
                    .collect();
                out.links.push(Link { from, to: t.symbol, kind, line: used.line, likely: true, proof });
            }
            if linked || answered(f.repo).is_some() {
                continue;
            }
            let elsewhere: BTreeSet<&str> = fit.iter().map(|t| world.repos[t.repo].name.as_str()).collect();
            let why = format!("the table is defined in {}, and which database this SQL runs on is not known", elsewhere.into_iter().collect::<Vec<_>>().join(", "));
            out.unresolved.push(Unresolved { from, line: used.line, name: used.name.clone(), why, maybe: fit.iter().map(|t| t.symbol).collect() });
            let (uses, choices) = questions.entry(f.repo).or_default();
            uses.push(AddressUse { from, line: used.line, call: format!("table {}", used.name) });
            for t in &fit {
                choices.entry(t.repo).or_default().insert(bare.clone());
            }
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
