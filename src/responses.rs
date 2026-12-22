//! Links the fields of what a route answers to the fields of the type that the caller reads the
//! answer as, as `status` of the TypeScript `Ship` to `status` of FastAPI's `ShipResponse`. A field
//! that the route stops sending then reaches the code that reads it.
//!
//! The caller's type is the one that its function gives back, as `Promise<Ship>` or `res.data as
//! Ship`, or the type that the call names. The route's is its `response_model`, or else what its
//! function gives back, as the model that a service makes. Fields are paired by name, in the same
//! spelling or in the other one of `ship_id` and `shipId`. A web call that only may go to the route
//! gives fields that only may be paired, which are reported as unresolved.

use crate::facts::{Arg, Expr, ExprKind, Line};
use crate::map::{Link, LinkKind, Unresolved};
use crate::names::{Def, Kind, Names, Step, SymId};
use crate::types::{Flow, Hop, Source, Ty, Val};
use crate::lang::typescript::TYPE_ARG;
use crate::text::Site;
use crate::world::{FileId, Lang};
use std::collections::{BTreeMap, BTreeSet};
use crate::fast::{HashMap, HashSet};

/// A read of a field of what a web call answered, as `ship.name` in a page
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FieldRead {
    pub file: FileId,
    pub line: Line,
    pub from: SymId,
    /// The way from the answer to the field
    pub flow: Flow,
}

/// One place that sets a state of a page: with a part of an answer, or with something else
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stored {
    pub file: FileId,
    pub line: Line,
    pub flow: Option<Flow>,
}

/// What the linker saw of the answers that pages keep and read
#[derive(Debug, Default)]
pub struct Kept {
    pub reads: BTreeSet<FieldRead>,
    /// What each state is set with
    pub stores: BTreeMap<Site, BTreeSet<Stored>>,
    /// Setters that were used as a value, and where: other code can set the state with anything
    pub handed: BTreeMap<Site, BTreeSet<(FileId, Line)>>,
    /// The classes that a state says it holds, as `Ship` in `useState<Ship | null>(null)`
    pub typed: BTreeMap<Site, Vec<SymId>>,
}

/// The web call that a part of an answer comes from, with the way from the whole answer to the part
struct Origin {
    from: SymId,
    line: Line,
    path: Vec<Hop>,
    /// Where the answer was kept on its way
    steps: Vec<Step>,
}

/// A class that is answered, alone or as each thing of a list
#[derive(Clone)]
struct Shape {
    class: SymId,
    list: bool,
    why: Vec<Step>,
}

/// Names of types that are a list of what they hold
const LISTS: [&str; 9] = ["list", "List", "Sequence", "Iterable", "Array", "ReadonlyArray", "set", "Set", "frozenset"];
/// Names of types that are what they hold, or nothing
const MAYBE: [&str; 3] = ["Optional", "Awaitable", "Annotated"];

/// The name of the class that a type names, and whether it is a list of it: `Ship` and true for
/// `list[Ship]`. None for any other shape, as a dict or a list of lists.
fn shape_of(e: &Expr) -> Option<(&str, bool)> {
    match &e.kind {
        ExprKind::Index(of, items) => {
            let around = last_name(of)?;
            let (name, list) = shape_of(items.first()?)?;
            match () {
                _ if LISTS.contains(&around) && !list => Some((name, true)),
                _ if MAYBE.contains(&around) => Some((name, list)),
                _ => None,
            }
        }
        ExprKind::Binary(op, left, right) if op == "|" && matches!(right.kind, ExprKind::Nothing) => shape_of(left),
        ExprKind::Name(name) | ExprKind::Attr(_, name) => Some((name, false)),
        _ => None,
    }
}

/// Types around the type that is sent, which are not sent themselves
const AROUND: [&str; 14] = [
    "Promise", "Observable", "Array", "ReadonlyArray", "AxiosResponse", "HttpResponse", "list", "List", "Optional",
    "Sequence", "Iterable", "Page", "Awaitable", "Union",
];

/// The name of the type that is sent, without what is around it: `Ship` in `Promise<Ship[]>`
fn sent(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Index(of, items) if last_name(of).is_some_and(|n| AROUND.contains(&n)) => sent(items.first()?),
        // `Ship | null`
        ExprKind::Binary(op, left, _) if op == "|" => sent(left),
        ExprKind::Name(name) | ExprKind::Attr(_, name) => Some(name),
        ExprKind::Text(name) => Some(name),
        _ => None,
    }
}

fn last_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(name) | ExprKind::Attr(_, name) => Some(name),
        _ => None,
    }
}

/// `ship_id` for `shipId`, and the name itself, in lower case, to compare names
fn spelling(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

struct Types<'n, 'a> {
    n: &'n Names<'a>,
    /// What functions at the ends of web calls give back, as the linker worked it out
    gives: &'n HashMap<SymId, Val>,
    /// The classes that each symbol names as a type, by line
    refs: HashMap<SymId, Vec<(Line, SymId)>>,
    /// The fields of each class
    fields: HashMap<SymId, Vec<SymId>>,
    parents: HashMap<SymId, Vec<SymId>>,
}

impl Types<'_, '_> {
    /// The class of that name that a symbol names as a type, on one of these lines
    fn named(&self, from: SymId, name: &str, lines: impl Fn(Line) -> bool) -> Option<SymId> {
        let refs = self.refs.get(&from)?;
        refs.iter().find(|(line, to)| lines(*line) && self.n.symbols[*to].name() == name).map(|(_, to)| *to)
    }

    /// The classes of the objects in a value, with the steps that show each
    fn classes(&self, val: &Val, out: &mut Vec<(SymId, Vec<Step>)>) {
        for alt in val {
            match &alt.ty {
                Ty::Object(c) if self.n.symbols[*c].kind == Kind::Class && !out.iter().any(|(o, _)| o == c) => out.push((*c, alt.why.clone())),
                Ty::Each(inner) => self.classes(inner, out),
                _ => {}
            }
        }
    }

    /// What a function gives back, as the linker worked it out
    fn given(&self, function: SymId) -> Vec<(SymId, Vec<Step>)> {
        let mut out = Vec::new();
        if let Some(val) = self.gives.get(&function) {
            self.classes(val, &mut out);
        }
        out
    }

    /// The classes that a route answers with: its `response_model`, or what its function gives back
    fn answered(&self, handler: SymId) -> Vec<(SymId, Vec<Step>)> {
        let s = &self.n.symbols[handler];
        let Some(Def::Function(f)) = s.defs.last() else { return Vec::new() };
        let model = f.decorators.iter().find_map(|d| match &d.kind {
            ExprKind::Call(_, args) => args.iter().find(|a: &&Arg| a.name.as_deref() == Some("response_model")).map(|a| &a.value),
            _ => None,
        });
        let first = f.decorators.iter().map(|d| d.line).min().unwrap_or(s.line);
        if let Some(model) = model {
            let step = Step { file: s.file, line: model.line, what: "the route answers with this model" };
            return sent(model).and_then(|name| self.named(handler, name, |line| first <= line && line <= s.line)).map(|c| vec![(c, vec![step])]).unwrap_or_default();
        }
        let given = self.given(handler);
        if !given.is_empty() {
            return given;
        }
        let Some(name) = f.returns.as_ref().and_then(sent) else { return Vec::new() };
        self.named(handler, name, |line| first <= line && line <= s.line).map(|c| vec![(c, Vec::new())]).unwrap_or_default()
    }

    /// The classes that the caller reads the answer as: what its function gives back, or else the
    /// type that the call names, as `Ship` in `http.get<Ship>(url)`
    fn read_as(&self, function: SymId, line: Line) -> Vec<(SymId, Vec<Step>)> {
        let script = |c: &(SymId, Vec<Step>)| self.n.world.files[self.n.symbols[c.0].file].lang == Lang::TypeScript;
        let given: Vec<_> = self.given(function).into_iter().filter(script).collect();
        if !given.is_empty() {
            return given;
        }
        self.declared(function, line).map(|c| vec![(c, Vec::new())]).unwrap_or_default()
    }

    /// The class that a function says it gives back, or that its call names
    fn declared(&self, function: SymId, line: Line) -> Option<SymId> {
        let s = &self.n.symbols[function];
        let Some(Def::Function(f)) = s.defs.last() else { return None };
        if let Some(returns) = &f.returns {
            return self.named(function, sent(returns)?, |at| at == returns.line);
        }
        let mut exprs: Vec<&Expr> = Vec::new();
        let mut bodies = vec![&f.body[..]];
        while let Some(body) = bodies.pop() {
            for stmt in body {
                let (e, b) = stmt.parts();
                exprs.extend(e);
                bodies.extend(b);
            }
        }
        while let Some(e) = exprs.pop() {
            if let ExprKind::Call(_, args) = &e.kind
                && e.line == line
                && let Some(typed) = args.iter().find(|a| a.name.as_deref() == Some(TYPE_ARG))
            {
                return self.named(function, sent(&typed.value)?, |at| at == line);
            }
            exprs.extend(e.parts());
        }
        None
    }

    /// The fields of a class and of its parents, the class's own first
    fn all_fields(&self, class: SymId) -> Vec<SymId> {
        let (mut next, mut seen, mut out) = (vec![class], HashSet::from_iter([class]), Vec::new());
        while let Some(c) = next.pop() {
            out.extend(self.fields.get(&c).into_iter().flatten());
            next.extend(self.parents.get(&c).into_iter().flatten().copied().filter(|p| seen.insert(*p)));
        }
        out
    }

    /// The class that a field holds, as `Owner` in `owner: Owner`
    fn held(&self, field: SymId) -> Option<SymId> {
        let s = &self.n.symbols[field];
        let Some(Def::Value { hint: Some(hint), .. }) = s.defs.last() else { return None };
        let name = sent(hint)?;
        let owner = s.parent?;
        self.named(field, name, |line| line == s.line).or_else(|| self.named(owner, name, |line| line == s.line))
    }

    /// The classes that a route answers with, and whether with one or with a list of them. It reads
    /// what [`Self::answered`] reads, and leaves out an answer whose shape is not plain.
    fn shapes(&self, handler: SymId) -> Vec<Shape> {
        let s = &self.n.symbols[handler];
        let Some(Def::Function(f)) = s.defs.last() else { return Vec::new() };
        let model = f.decorators.iter().find_map(|d| match &d.kind {
            ExprKind::Call(_, args) => args.iter().find(|a: &&Arg| a.name.as_deref() == Some("response_model")).map(|a| &a.value),
            _ => None,
        });
        let first = f.decorators.iter().map(|d| d.line).min().unwrap_or(s.line);
        let named = |e: &Expr, why: Vec<Step>| {
            let (name, list) = shape_of(e)?;
            let class = self.named(handler, name, |line| first <= line && line <= s.line)?;
            Some(Shape { class, list, why })
        };
        if let Some(model) = model {
            let step = Step { file: s.file, line: model.line, what: "the route answers with this model" };
            return named(model, vec![step]).into_iter().collect();
        }
        let mut out: Vec<Shape> = Vec::new();
        for alt in self.gives.get(&handler).into_iter().flatten() {
            let (inner, list) = match &alt.ty {
                Ty::Each(inner) => (&inner[..], true),
                _ => (std::slice::from_ref(alt), false),
            };
            for one in inner {
                match one.ty {
                    Ty::Object(class) if self.n.symbols[class].kind == Kind::Class && !out.iter().any(|o| o.class == class) => {
                        let why = alt.why.iter().chain(&one.why).cloned().collect();
                        out.push(Shape { class, list, why });
                    }
                    _ => {}
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
        f.returns.as_ref().and_then(|e| named(e, Vec::new())).into_iter().collect()
    }

    /// The class that a field holds, and whether it holds a list of it
    fn held_shape(&self, field: SymId) -> Option<(SymId, bool)> {
        let s = &self.n.symbols[field];
        let Some(Def::Value { hint: Some(hint), .. }) = s.defs.last() else { return None };
        let (name, list) = shape_of(hint)?;
        let owner = s.parent?;
        let class = self.named(field, name, |line| line == s.line).or_else(|| self.named(owner, name, |line| line == s.line))?;
        Some((class, list))
    }

    /// Follows the way from an answer into its parts. Gives the class that the way ends in, and
    /// the field that its last step reads.
    fn walk(&self, shape: &Shape, path: &[Hop]) -> Option<((SymId, bool), Option<SymId>)> {
        let (mut class, mut list, mut last) = (shape.class, shape.list, None);
        for (i, hop) in path.iter().enumerate() {
            match hop {
                Hop::Item if list => list = false,
                Hop::Field(name) if !list => {
                    let name = spelling(name);
                    let field = self.all_fields(class).into_iter().find(|f| spelling(self.n.symbols[*f].name()) == name)?;
                    last = Some(field);
                    match self.held_shape(field) {
                        Some(held) => (class, list) = held,
                        None if i + 1 == path.len() => return Some(((class, false), last)),
                        None => return None,
                    }
                    continue;
                }
                _ => return None,
            }
            last = None;
        }
        Some(((class, list), last))
    }

    /// Pairs the fields of the caller's type with those of the answer, and the fields of the types
    /// they hold in turn. Each pair is the caller's field, the answer's field and the way to them.
    fn pairs(&self, read: SymId, answer: SymId, seen: &mut HashSet<(SymId, SymId)>, out: &mut Vec<(SymId, SymId)>) {
        if !seen.insert((read, answer)) || seen.len() > 200 {
            return;
        }
        let answered: Vec<(String, SymId)> = self.all_fields(answer).into_iter().map(|f| (spelling(self.n.symbols[f].name()), f)).collect();
        for field in self.all_fields(read) {
            let name = spelling(self.n.symbols[field].name());
            let Some(&(_, other)) = answered.iter().find(|(n, _)| *n == name) else { continue };
            out.push((field, other));
            if let (Some(inner), Some(other_inner)) = (self.held(field), self.held(other)) {
                self.pairs(inner, other_inner, seen, out);
            }
        }
    }
}

/// `links` are every link so far, with the web links; `maybe` are the web calls that may go to
/// routes, each with the routes it may go to.
pub fn follow(n: &Names, links: &[Link], maybe: &[Unresolved], gives: &HashMap<SymId, Val>, kept: &Kept) -> (Vec<Link>, Vec<Unresolved>) {
    let is_class = |s: SymId| n.symbols[s].kind == Kind::Class;
    let mut types = Types { n, gives, refs: HashMap::default(), fields: HashMap::default(), parents: HashMap::default() };
    for l in links {
        match l.kind {
            LinkKind::Ref | LinkKind::Relation if is_class(l.to) => types.refs.entry(l.from).or_default().push((l.line, l.to)),
            LinkKind::Inherits => types.parents.entry(l.from).or_default().push(l.to),
            _ => {}
        }
    }
    for (id, s) in n.symbols.iter().enumerate() {
        if s.kind == Kind::Variable && s.parent.is_some_and(is_class) {
            types.fields.entry(s.parent.expect("checked")).or_default().push(id);
        }
    }
    let script = |s: SymId| n.world.files[n.symbols[s].file].lang == Lang::TypeScript;
    let (mut found, mut unclear) = (Vec::new(), Vec::new());
    let calls = links.iter().filter(|l| l.kind == LinkKind::Web).map(|l| (l.from, l.line, vec![l.to], l.proof.clone(), true));
    let calls = calls.chain(maybe.iter().map(|u| (u.from, u.line, u.maybe.clone(), Vec::new(), false)));
    for (caller, line, handlers, proof, sure) in calls {
        if !script(caller) {
            continue;
        }
        let read_as = types.read_as(caller, line);
        for handler in handlers {
            let answers = types.answered(handler);
            for ((read, read_why), (answer, answer_why)) in read_as.iter().flat_map(|r| answers.iter().map(move |a| (r, a))) {
                let mut pairs = Vec::new();
                types.pairs(*read, *answer, &mut HashSet::default(), &mut pairs);
                let call = Step { file: n.symbols[caller].file, line, what: "the answer of this web call is read as that type" };
                let route = Step { file: n.symbols[handler].file, line: n.symbols[handler].line, what: "the route answers with this type" };
                for (field, other) in pairs {
                    let (f, o) = (&n.symbols[field], &n.symbols[other]);
                    let mut steps = vec![Step { file: f.file, line: f.line, what: "the field of the type that the caller reads" }, call.clone()];
                    let rest = read_why.iter().chain(proof.iter().skip(1)).chain([&route]).chain(answer_why.iter());
                    for step in rest {
                        if !steps.iter().any(|s| (s.file, s.line) == (step.file, step.line)) {
                            steps.push(step.clone());
                        }
                    }
                    steps.push(Step { file: o.file, line: o.line, what: "the field of the answer" });
                    match sure {
                        true => found.push(Link { from: field, to: other, kind: LinkKind::Field, line: f.line, likely: true, proof: steps }),
                        false => {
                            let at = format!("{}:{line}", n.world.files[n.symbols[caller].file].path);
                            let why = format!("the field of what the route answers, if the web call at {at} goes to {}", n.symbols[handler].qual);
                            unclear.push(Unresolved { from: field, line: f.line, name: f.name().to_string(), why, maybe: vec![other] });
                        }
                    }
                }
            }
        }
    }
    let (typed, read, unknown) = kept_answers(&types, links, maybe, kept);
    found.extend(typed);
    let mut seen = HashSet::default();
    found.retain(|l: &Link| seen.insert((l.from, l.to)));
    // A field that is paired for sure is not also unclear.
    unclear.retain(|u: &Unresolved| !seen.contains(&(u.from, u.maybe[0])));
    let mut seen = HashSet::default();
    unclear.retain(|u| seen.insert((u.from, u.maybe[0])));
    found.extend(read);
    unclear.extend(unknown);
    (found, unclear)
}

/// The web calls that a part of an answer can come from, through the states that keep it. The second
/// value is false when a state on the way is also set with something that is no answer, or its
/// setter was handed to other code: then nothing says what the state holds.
fn origins(kept: &Kept, flow: &Flow, depth: usize) -> (Vec<Origin>, bool) {
    let site = match &flow.source {
        Source::Call(from, line) => return (vec![Origin { from: *from, line: *line, path: flow.path.clone(), steps: Vec::new() }], true),
        Source::State(site) => *site,
    };
    let mut clean = depth < 4 && kept.handed.get(&site).is_none_or(|at| at.is_empty());
    let mut out: Vec<Origin> = Vec::new();
    for stored in kept.stores.get(&site).into_iter().flatten() {
        let Some(inner) = stored.flow.as_ref().filter(|_| depth < 4) else {
            clean = false;
            continue;
        };
        let (from, inner_clean) = origins(kept, inner, depth + 1);
        clean &= inner_clean;
        for mut origin in from {
            origin.path.extend(flow.path.iter().cloned());
            origin.steps.push(Step { file: stored.file, line: stored.line, what: "the answer is kept in the state here" });
            origin.steps.push(Step { file: site.0, line: site.1, what: "the state is made here" });
            if !out.iter().any(|o| (o.from, o.line, &o.path) == (origin.from, origin.line, &origin.path)) {
                out.push(origin);
            }
        }
    }
    (out, clean)
}

/// Links what pages do with the answers that they keep: each read of a field of an answer to the
/// field of what the route answers, and the fields of the type that a state says it holds to the
/// fields of the answer that the state is set with. A read of a state that is set in more than one
/// way is not linked. It is reported with the fields that it may read.
fn kept_answers(types: &Types, links: &[Link], maybe: &[Unresolved], kept: &Kept) -> (Vec<Link>, Vec<Link>, Vec<Unresolved>) {
    let n = types.n;
    let mut web: HashMap<(SymId, Line), Vec<&Link>> = HashMap::default();
    for l in links.iter().filter(|l| l.kind == LinkKind::Web) {
        web.entry((l.from, l.line)).or_default().push(l);
    }
    let mut may: HashMap<(SymId, Line), Vec<SymId>> = HashMap::default();
    for u in maybe.iter().filter(|u| !u.maybe.is_empty()) {
        may.entry((u.from, u.line)).or_default().extend(u.maybe.iter().copied());
    }
    // Where a way into the answer of a web call ends: for each route that the call goes to, the class
    // and the field, with the proof up to the answer. The last value says that the call goes there for sure.
    let ends = |origin: &Origin| -> Vec<((SymId, bool), Option<SymId>, Vec<Step>, bool)> {
        let mut out = Vec::new();
        let call = Step { file: n.symbols[origin.from].file, line: origin.line, what: "the answer of this web call" };
        let sure = web.get(&(origin.from, origin.line)).into_iter().flatten().map(|l| (l.to, &l.proof[..], true));
        let unsure = may.get(&(origin.from, origin.line)).into_iter().flatten().map(|h| (*h, &[][..], false));
        for (handler, proof, sure) in sure.chain(unsure) {
            if handler >= n.symbols.len() {
                continue;
            }
            for shape in types.shapes(handler) {
                let Some((class, field)) = types.walk(&shape, &origin.path) else { continue };
                let route = Step { file: n.symbols[handler].file, line: n.symbols[handler].line, what: "the route answers with this type" };
                let steps = origin.steps.iter().chain([&call]).chain(proof.iter().skip(1)).chain([&route]).chain(&shape.why).cloned().collect();
                out.push((class, field, steps, sure));
            }
        }
        out
    };
    let proof = |first: Step, steps: &[Step], last: Step| {
        let mut out = vec![first];
        for step in steps.iter().chain([&last]) {
            if !out.iter().any(|s| (s.file, s.line) == (step.file, step.line)) {
                out.push(step.clone());
            }
        }
        out
    };
    let (mut typed, mut found, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
    for read in &kept.reads {
        let (from, clean) = origins(kept, &read.flow, 0);
        let mut targets: Vec<(SymId, Vec<Step>, bool)> = Vec::new();
        for origin in &from {
            for (_, field, steps, sure) in ends(origin) {
                if let Some(field) = field
                    && !targets.iter().any(|(t, _, _)| *t == field)
                {
                    targets.push((field, steps, sure));
                }
            }
        }
        let name = match read.flow.path.last() {
            Some(Hop::Field(name)) => name.clone(),
            _ => continue,
        };
        match &targets[..] {
            [] => {}
            [(field, steps, true)] if clean && from.len() == 1 => {
                let f = &n.symbols[*field];
                let first = Step { file: read.file, line: read.line, what: "a field of the answer of a web call is read here" };
                let last = Step { file: f.file, line: f.line, what: "the field of the answer" };
                found.push(Link { from: read.from, to: *field, kind: LinkKind::Field, line: read.line, likely: true, proof: proof(first, steps, last) });
            }
            _ => {
                let why = match () {
                    _ if from.len() > 1 => "the field of what a route answers, if the state holds the answer of that web call: it is set from several",
                    _ if !clean => "the field of what a route answers, if the state still holds that answer: it is also set in a way that was not followed",
                    _ => "the field of what a route answers, if the web call goes to that route",
                };
                let mut fields: Vec<SymId> = targets.iter().map(|(t, _, _)| *t).collect();
                fields.sort();
                unknown.push(Unresolved { from: read.from, line: read.line, name, why: why.into(), maybe: fields });
            }
        }
    }
    // The type that a state says it holds is the type that the page reads the answer as.
    for (site, classes) in &kept.typed {
        let state = Flow { source: Source::State(*site), whole: false, path: Vec::new() };
        let (from, clean) = origins(kept, &state, 0);
        let [origin] = &from[..] else { continue };
        if !clean {
            continue;
        }
        for ((answer, _), _, steps, sure) in ends(origin) {
            if !sure {
                continue;
            }
            for read in classes {
                let mut pairs = Vec::new();
                types.pairs(*read, answer, &mut HashSet::default(), &mut pairs);
                for (field, other) in pairs {
                    let (f, o) = (&n.symbols[field], &n.symbols[other]);
                    let first = Step { file: f.file, line: f.line, what: "the field of the type that the state holds" };
                    let last = Step { file: o.file, line: o.line, what: "the field of the answer" };
                    typed.push(Link { from: field, to: other, kind: LinkKind::Field, line: f.line, likely: true, proof: proof(first, &steps, last) });
                }
            }
        }
    }
    let mut seen = HashSet::default();
    found.retain(|l: &Link| seen.insert((l.from, l.to, l.line)));
    let mut seen = HashSet::default();
    unknown.retain(|u: &Unresolved| seen.insert((u.from, u.line, u.name.clone())));
    (typed, found, unknown)
}
