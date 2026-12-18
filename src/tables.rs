//! Links SQL to the database tables it names.
//!
//! A table is defined by a `.sql` file, a migration or a model class. A name is never enough to say
//! which of them SQL means, because two databases can each have a `users` table. Something must show
//! which database the SQL runs on: the repository defines the table itself, it uses the models of
//! a repository that defines it, or the user said which repository's database it uses. Otherwise
//! the use stays unresolved, and the repository gets a question.

use crate::ask::{Answer, Answers};
use crate::facts::{ExprKind, Line, Stmt, TableHow};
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

/// The table that a model class is: `__tablename__ = "berths"`, or SQLModel's `table=True`, which
/// names it after the class.
fn model_table(n: &Names, class: SymId) -> Option<String> {
    let symbol = &n.symbols[class];
    if n.world.files[symbol.file].lang != Lang::Python {
        return None;
    }
    for def in &symbol.defs {
        let Def::Class(c) = def else { continue };
        for stmt in &c.body {
            if let Stmt::Assign { targets, value: Some(value), .. } = stmt
                && targets.iter().any(|t| matches!(&t.kind, ExprKind::Name(n) if n == "__tablename__"))
                && let ExprKind::Text(table) = &value.kind
            {
                return Some(table.clone());
            }
        }
        if c.bases.iter().any(|a| a.name.as_deref() == Some("table") && matches!(a.value.kind, ExprKind::Plain)) {
            return Some(c.name.to_lowercase());
        }
    }
    None
}

/// `links` are the links found so far: they show whose models a repository uses.
pub fn follow(n: &Names, links: &[Link], answers: &Answers) -> Followed {
    let world = n.world;
    let repo_of = |s: SymId| world.files[n.symbols[s].file].repo;
    // Every definition of each table, by its name in lower case
    let mut tables: HashMap<String, Vec<Table>> = HashMap::new();
    let mut model_files: HashSet<FileId> = HashSet::new();
    for (id, s) in n.symbols.iter().enumerate() {
        let name = match s.kind {
            Kind::Table => s.qual.clone(),
            Kind::Class => match model_table(n, id) {
                Some(name) => name,
                None => continue,
            },
            _ => continue,
        };
        let (schema, bare) = split(&name);
        tables.entry(bare).or_default().push(Table { symbol: id, repo: repo_of(id), schema });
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
            let fits = |t: &&Table| t.symbol != from && (schema.is_none() || t.schema.is_none() || t.schema == schema);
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
