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
use crate::types::{Ty, Val};
use crate::lang::typescript::TYPE_ARG;
use crate::world::Lang;
use std::collections::{HashMap, HashSet};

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
        let (mut next, mut seen, mut out) = (vec![class], HashSet::from([class]), Vec::new());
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
pub fn follow(n: &Names, links: &[Link], maybe: &[Unresolved], gives: &HashMap<SymId, Val>) -> (Vec<Link>, Vec<Unresolved>) {
    let is_class = |s: SymId| n.symbols[s].kind == Kind::Class;
    let mut types = Types { n, gives, refs: HashMap::new(), fields: HashMap::new(), parents: HashMap::new() };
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
                types.pairs(*read, *answer, &mut HashSet::new(), &mut pairs);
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
    let mut seen = HashSet::new();
    found.retain(|l: &Link| seen.insert((l.from, l.to)));
    // A field that is paired for sure is not also unclear.
    unclear.retain(|u: &Unresolved| !seen.contains(&(u.from, u.maybe[0])));
    let mut seen = HashSet::new();
    unclear.retain(|u| seen.insert((u.from, u.maybe[0])));
    (found, unclear)
}
