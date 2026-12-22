//! Links the code and the documents of GraphQL to its schemas, which `format/graphql` reads.
//!
//! A function answers a field of a schema when a framework's own mark on it says so: Spring's
//! `@QueryMapping` and `@SchemaMapping`, the DGS framework's `@DgsQuery` and `@DgsData`, and
//! NestJS's `@Query()` and `@ResolveField()`. The mark gives the type and the field, or the name of
//! the function is the field. The function is linked to the field, as a route is to its operation.
//!
//! A document asks for fields. Each one it picks from `Query`, `Mutation` or `Subscription` is
//! linked to the function that answers the field, when exactly one does, and else to the field.
//! Each field it picks inside is linked to the field of the schema. A document that picks a field
//! that the schema does not have was written for another schema, and gets no link at all.
//!
//! The schema of a function is one of its own project: the folder with its build file, as
//! `package.json` or `pom.xml`. The schema of a document is one of its own project too. A document
//! of a project with no such field is linked to a schema of another project of the repository, or
//! else to the only schema read that has its fields, and that link is only likely. A field that two
//! schemas have, equally near, is not clear, and gets no link.

use crate::facts::{Expr, ExprKind, Function, Stmt};
use crate::format::graphql::ROOTS;
use crate::format::{Format, Pick};
use crate::lang::Lang;
use crate::map::{Link, LinkKind};
use crate::names::{Def, Kind, Names, Step, SymId, Target};
use crate::settings::{AskAt, ShapeAt};
use crate::world::{FileId, RepoId};
use std::collections::BTreeSet;
use crate::fast::HashMap;

const MARKED: &str = "this mark says that the function answers the field";
const ASKS: &str = "the document asks for the field";
const DESCRIBES: &str = "the schema describes it here";
const ANSWERS: &str = "this function answers the field";

#[derive(Default)]
pub struct Followed {
    /// From the functions that answer a field to the field
    pub served: Vec<Link>,
    /// From the documents to the fields they ask for, or to the functions that answer them
    pub asked: Vec<Link>,
}

/// A field of a schema: its shape, and its place among the fields of the shape
type Place = (usize, usize);

struct Schemas<'a> {
    n: &'a Names<'a>,
    shapes: &'a [ShapeAt],
    /// Each place that describes a field, by the type and the field
    fields: HashMap<(&'a str, &'a str), Vec<Place>>,
    /// The repositories that hold a schema
    homes: BTreeSet<RepoId>,
}

/// How many folders two paths share from their start
fn shared(a: &str, b: &str) -> usize {
    let folders = |p: &str| p.rsplit_once('/').map_or(Vec::new(), |(dir, _)| dir.split('/').map(str::to_string).collect::<Vec<_>>());
    folders(a).iter().zip(folders(b).iter()).take_while(|(x, y)| x == y).count()
}

impl Schemas<'_> {
    fn repo(&self, shape: usize) -> RepoId {
        self.n.world.configs[self.shapes[shape].config].repo
    }

    fn path(&self, shape: usize) -> &str {
        &self.n.world.configs[self.shapes[shape].config].path
    }

    /// The folder of the project that holds a file: the nearest folder above it with a build file,
    /// as `package.json` or `pom.xml`. The top of the repository when there is none.
    fn project(&self, repo: RepoId, path: &str) -> &str {
        let r = &self.n.world.repos[repo];
        let dirs = r.npm_needs.iter().map(|(dir, _)| dir.as_str()).chain(r.build_projects.iter().map(|p| p.dir.as_str()));
        let holds = |dir: &&str| path.strip_prefix(*dir).is_some_and(|rest| rest.starts_with('/'));
        dirs.map(|dir| dir.trim_matches('/')).filter(|dir| *dir != ".").filter(holds).max_by_key(|dir| dir.len()).unwrap_or("")
    }

    /// The field of a type, for a file of a repository: the one of the file's own project, in the
    /// folder that shares the most with the file. `far` allows one of another project too: of the
    /// same repository, or the only one of all the repositories when the file's own has no schema.
    /// The answer says whether it is such a far one.
    fn find(&self, repo: RepoId, path: &str, class: &str, field: &str, far: bool) -> Option<(Place, bool)> {
        let all = self.fields.get(&(class, field))?;
        let ours: Vec<Place> = all.iter().copied().filter(|(shape, _)| self.repo(*shape) == repo).collect();
        let project = self.project(repo, path);
        let mut found: Vec<Place> = ours.iter().copied().filter(|(shape, _)| self.project(repo, self.path(*shape)) == project).collect();
        let near = !found.is_empty();
        if !near && !far {
            return None;
        }
        if !near {
            found = if self.homes.contains(&repo) { ours } else { all.clone() };
        }
        let most = found.iter().map(|(shape, _)| shared(self.path(*shape), path)).max()?;
        if near || self.homes.contains(&repo) {
            found.retain(|(shape, _)| shared(self.path(*shape), path) == most);
        }
        match found[..] {
            [one] => Some((one, !near)),
            _ => None,
        }
    }

    fn symbol(&self, (shape, field): Place) -> SymId {
        self.shapes[shape].fields[field]
    }

    fn describes(&self, (shape, field): Place) -> Step {
        Step { file: self.shapes[shape].file, line: self.shapes[shape].shape.fields[field].line, what: DESCRIBES }
    }
}

/// A mark on a function or a class: its name, the texts it is given in order, the types it is given
/// as `() => Ship`, and the values it is given by name
struct Mark<'e> {
    name: &'e str,
    at: &'e Expr,
    line: u32,
    plain: Vec<&'e str>,
    types: Vec<&'e str>,
    named: Vec<(&'e str, &'e str)>,
}

fn value(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Text(text) => Some(text),
        _ => None,
    }
}

fn pairs<'e>(items: &'e [(Option<Expr>, Expr)], named: &mut Vec<(&'e str, &'e str)>) {
    for (key, v) in items {
        let key = key.as_ref().and_then(|k| match &k.kind {
            ExprKind::Text(k) | ExprKind::Name(k) => Some(k.as_str()),
            _ => None,
        });
        if let (Some(key), Some(v)) = (key, value(v)) {
            named.push((key, v));
        }
    }
}

fn mark(e: &Expr) -> Option<Mark<'_>> {
    let (at, values): (&Expr, Vec<&Expr>) = match &e.kind {
        // Java and Kotlin: `@QueryMapping(name = "ships")`
        ExprKind::Other(parts) => (parts.first()?, parts[1..].iter().collect()),
        // TypeScript: `@Query('ships')`
        ExprKind::Call(callee, args) => (callee, args.iter().map(|a| &a.value).collect()),
        ExprKind::Name(_) => (e, Vec::new()),
        _ => return None,
    };
    let name = match &at.kind {
        ExprKind::Name(name) | ExprKind::Attr(_, name) => name.as_str(),
        _ => return None,
    };
    let (mut plain, mut types, mut named) = (Vec::new(), Vec::new(), Vec::new());
    for v in values {
        match &v.kind {
            ExprKind::Dict(items) => pairs(items, &mut named),
            ExprKind::Lambda(_, body) => {
                if let ExprKind::Name(class) = &body.kind {
                    types.push(class.as_str());
                }
            }
            _ => plain.extend(value(v)),
        }
    }
    Some(Mark { name, at, line: e.line, plain, types, named })
}

impl Mark<'_> {
    fn named(&self, keys: &[&str]) -> Option<&str> {
        self.named.iter().find(|(k, _)| keys.contains(k)).map(|(_, v)| *v)
    }
}

/// Whether a mark is the framework's own. In TypeScript the file imports it from the package
/// `@nestjs/graphql`, whose code may be read too. In Java and Kotlin it is not something that the
/// code read defines.
fn is_frameworks(n: &Names, file: FileId, mark: &Mark) -> bool {
    let ExprKind::Name(name) = &mark.at.kind else { return false };
    let at = &n.world.files[file];
    if at.lang == Lang::TypeScript {
        let imports = |s: &Stmt| matches!(s, Stmt::From { dotted, names, .. } if dotted == "@nestjs/graphql" && names.iter().any(|i| i.name == *name && i.known_as == *name));
        return at.module.body.iter().any(imports);
    }
    !n.lookup(file, name).iter().any(|f| matches!(f.target, Target::Symbol(_) | Target::File(_)))
}

/// The type and the field that the marks of a function say it answers
fn answered(n: &Names, schemas: &Schemas, file: FileId, f: &Function, class: &[Mark]) -> Option<(Place, u32)> {
    let at = &n.world.files[file];
    let jvm = matches!(at.lang, Lang::Java | Lang::Kotlin);
    if !jvm && at.lang != Lang::TypeScript {
        return None;
    }
    let find = |class: &str, field: &str| schemas.find(at.repo, &at.path, class, field, false).map(|(place, _)| place);
    for m in f.decorators.iter().filter_map(mark) {
        // `QueryMapping` and `DgsQuery` are for the type `Query`.
        let root = || ROOTS.iter().copied().find(|r| m.name.strip_suffix("Mapping") == Some(r) || m.name.strip_prefix("Dgs") == Some(r));
        let place = match m.name {
            // Spring and DGS: the field is the name of the function, unless the mark names it.
            "QueryMapping" | "MutationMapping" | "SubscriptionMapping" | "DgsQuery" | "DgsMutation" | "DgsSubscription" if jvm => {
                let field = m.named(&["name", "value", "field"]).or(m.plain.first().copied()).unwrap_or(&f.name);
                find(root()?, field)
            }
            "SchemaMapping" | "DgsData" if jvm => {
                let field = m.named(&["field", "value"]).or(m.plain.first().copied()).unwrap_or(&f.name);
                let of_class = class.iter().filter(|c| c.name == m.name).find_map(|c| c.named(&["typeName", "parentType"]));
                match m.named(&["typeName", "parentType"]).or(of_class) {
                    Some(class) => find(class, field),
                    // Spring: the type is the type of the object that the function is given.
                    None if m.name == "SchemaMapping" => {
                        let hints = f.params.iter().filter_map(|p| match p.hint.as_ref().map(|h| &h.kind) {
                            Some(ExprKind::Name(class)) => find(class, field),
                            _ => None,
                        });
                        match hints.collect::<BTreeSet<Place>>().into_iter().collect::<Vec<_>>()[..] {
                            [one] => Some(one),
                            _ => None,
                        }
                    }
                    None => None,
                }
            }
            // NestJS: the field is the name of the function, unless the mark names it.
            "Query" | "Mutation" | "Subscription" if !jvm => find(m.name, m.plain.first().copied().or(m.named(&["name"])).unwrap_or(&f.name)),
            "ResolveField" if !jvm => {
                let field = m.plain.first().copied().or(m.named(&["name"])).unwrap_or(&f.name);
                // The class says the type: `@Resolver('Ship')` or `@Resolver(() => Ship)`.
                let of = class.iter().find(|c| c.name == "Resolver" && is_frameworks(n, file, c))?;
                find(of.plain.first().or(of.types.first()).copied()?, field)
            }
            _ => continue,
        };
        if let Some(place) = place.filter(|_| is_frameworks(n, file, &m)) {
            return Some((place, m.line));
        }
    }
    None
}

pub fn follow(n: &Names, shapes: &[ShapeAt], asks: &[AskAt]) -> Followed {
    let configs = &n.world.configs;
    let mut schemas = Schemas { n, shapes, fields: HashMap::default(), homes: BTreeSet::new() };
    for (at, shape) in shapes.iter().enumerate().filter(|(_, s)| configs[s.config].format == Format::GraphQl) {
        schemas.homes.insert(configs[shape.config].repo);
        for (i, field) in shape.shape.fields.iter().enumerate() {
            schemas.fields.entry((shape.shape.name.as_str(), field.name.as_str())).or_default().push((at, i));
        }
    }
    let mut out = Followed::default();
    if schemas.fields.is_empty() {
        return out;
    }
    // The functions that answer each field
    let mut answers: HashMap<SymId, Vec<(SymId, Step)>> = HashMap::default();
    for (id, s) in n.symbols.iter().enumerate().filter(|(_, s)| matches!(s.kind, Kind::Function | Kind::Method)) {
        let of_class = |p: SymId| n.symbols[p].defs.iter().find_map(|d| match d {
            Def::Class(c) => Some(c.decorators.iter().filter_map(mark).collect::<Vec<_>>()),
            _ => None,
        });
        let class = s.parent.and_then(of_class).unwrap_or_default();
        for def in &s.defs {
            let Def::Function(f) = def else { continue };
            let Some((place, line)) = answered(n, &schemas, s.file, f, &class) else { continue };
            let first = Step { file: s.file, line: f.line, what: ANSWERS };
            let proof = vec![first.clone(), Step { file: s.file, line, what: MARKED }, schemas.describes(place)];
            answers.entry(schemas.symbol(place)).or_default().push((id, first));
            out.served.push(Link { from: id, to: schemas.symbol(place), kind: LinkKind::Contract, line: f.line, likely: false, proof });
        }
    }
    for ask in asks {
        let config = &configs[ask.config];
        let mut links = Vec::new();
        let root = ROOTS.contains(&ask.ask.on.as_str());
        if picked(&schemas, config.repo, &config.path, &ask.ask.on, &ask.ask.picks, root, ask, &answers, &mut links) {
            out.asked.extend(links);
        }
    }
    out
}

/// Links each field that a document picks of a type, and those it picks inside. False when the
/// schema does not have one of them: then the document was written for another schema.
#[allow(clippy::too_many_arguments)]
fn picked(schemas: &Schemas, repo: RepoId, path: &str, class: &str, picks: &[Pick], root: bool, ask: &AskAt, answers: &HashMap<SymId, Vec<(SymId, Step)>>, links: &mut Vec<Link>) -> bool {
    for pick in picks {
        // Every type has this field, and no schema writes it.
        if pick.name == "__typename" {
            continue;
        }
        let class = pick.on.as_deref().unwrap_or(class);
        // A schema of another project fits the document, but nothing says that the document was
        // written for it: the link is only likely.
        let Some((place, likely)) = schemas.find(repo, path, class, &pick.name, true) else { return false };
        let field = schemas.symbol(place);
        let mut proof = vec![Step { file: ask.file, line: pick.line, what: ASKS }, schemas.describes(place)];
        // A field of the type that the document starts from is a call, when that type is `Query`,
        // `Mutation` or `Subscription`.
        let call = root && pick.on.is_none();
        let to = match answers.get(&field).map(Vec::as_slice) {
            Some([(function, step)]) if call => {
                proof.push(step.clone());
                *function
            }
            _ => field,
        };
        let kind = if call { LinkKind::Web } else { LinkKind::Field };
        links.push(Link { from: ask.symbol, to, kind, line: pick.line, likely, proof });
        if !pick.picks.is_empty() {
            let (shape, at) = place;
            let Some(inside) = &schemas.shapes[shape].shape.fields[at].gives else { return false };
            if !picked(schemas, repo, path, inside, &pick.picks, false, ask, answers, links) {
                return false;
            }
        }
    }
    true
}
