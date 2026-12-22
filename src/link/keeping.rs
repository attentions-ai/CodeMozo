//! Follows what a web call of a page answered through the code of the page: into the state that keeps
//! it, as React's `useState`, and to each place that reads a field of it. `responses.rs` then links
//! those reads to the fields of what the route answers.
//!
//! Nothing is linked here. The linker only remembers what it saw: which state was set with which
//! answer, which setter was handed to other code, and which field of which answer was read where.

use super::*;
use crate::responses::{FieldRead, Stored};
use crate::text::Site;

/// What a function written in place gives back when it is called, as the answer in
/// `() => api.get(url).then((res) => res.data)`
pub(super) const GIVES: &str = "()";

/// Methods of a list that give the list again, with the same things or fewer
const KEEPS: [&str; 6] = ["filter", "slice", "sort", "reverse", "toSorted", "toReversed"];
/// Methods of a list that give one thing of it
const GIVES_ITEM: [&str; 5] = ["find", "findLast", "at", "pop", "shift"];
/// Methods of a list that give each thing of it to the function they get
const PASSES_ITEM: [&str; 9] = ["map", "forEach", "filter", "find", "findLast", "findIndex", "some", "every", "flatMap"];

fn is_react(name: &str, hook: &str) -> bool {
    name.strip_suffix(hook).and_then(|start| start.strip_suffix('.')).is_some_and(|from| {
        matches!(from, "react" | "react.default" | "preact/hooks" | "preact/compat" | "preact/compat.default")
    })
}

fn is_query(name: &str) -> bool {
    let Some((from, hook)) = name.rsplit_once('.') else { return false };
    matches!(from, "@tanstack/react-query" | "react-query") && matches!(hook, "useQuery" | "useSuspenseQuery")
}

/// A value that empties a state, which says nothing about what the state holds: `null`, `[]`, `{}`, `""`
fn is_empty(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Nothing | ExprKind::Plain | ExprKind::Int(_) | ExprKind::Text(_) => true,
        ExprKind::List(items) => items.is_empty(),
        ExprKind::Dict(pairs) => pairs.is_empty(),
        _ => false,
    }
}

/// The answers in a value, when the value is nothing else
fn answers(val: &Val) -> Option<Vec<Flow>> {
    let mut out = Vec::new();
    for alt in val {
        match &alt.ty {
            Ty::Answer(_, flow) if !flow.whole => out.push(flow.clone()),
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Whether the function that a call runs is a method of an answer, which may pass the answer on to
/// a function that it gets
pub(super) fn on_answer(callee: &Val) -> bool {
    callee.iter().any(|a| match &a.ty {
        Ty::Method(container, _) => matches!(**container, Ty::Answer(..)),
        Ty::Answer(_, flow) => matches!(flow.path.last(), Some(Hop::Field(_))),
        _ => false,
    })
}

/// What a method of an answer gives to the function that it gets: `then` the answer, and `map` and
/// the like one thing of the list
pub(super) fn answer_params(callee: &Val) -> Vec<Val> {
    for alt in callee {
        match &alt.ty {
            Ty::Method(container, name) if matches!(**container, Ty::Answer(..)) && name == "then" => {
                return vec![one((**container).clone())];
            }
            Ty::Answer(from, flow) => {
                let Some((Hop::Field(method), before)) = flow.path.split_last() else { continue };
                let of = Flow { source: flow.source.clone(), whole: false, path: before.to_vec() };
                match method.as_str() {
                    "then" => return vec![one(Ty::Answer(from.clone(), of))],
                    m if PASSES_ITEM.contains(&m) => return vec![one(item_of(from, &of))],
                    "reduce" => return vec![Vec::new(), one(item_of(from, &of))],
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

impl<'a> Linker<'a> {
    /// What a web call of a page gives back: the response, whose `data` or `json()` is the answer
    pub(super) fn response(&self, name: &str, line: Line, env: &Env<'a>) -> Val {
        match self.n.world.files[env.file].lang {
            Lang::TypeScript => one(Ty::Answer(name.to_string(), Flow { source: Source::Call(env.from, line), whole: true, path: Vec::new() })),
            _ => one(Ty::Result(name.to_string())),
        }
    }

    /// `answer.name`: a read of a field of the answer
    pub(super) fn answer_attr(&mut self, from: &str, flow: &Flow, name: &str, line: Line, env: &Env<'a>) -> Val {
        let result = || one(Ty::Result(from.to_string()));
        if flow.whole {
            return match name {
                "data" | "json" => one(Ty::Answer(from.to_string(), Flow { whole: false, ..flow.clone() })),
                "then" | "catch" | "finally" => one(Ty::Method(Box::new(Ty::Answer(from.to_string(), flow.clone())), name.to_string())),
                _ => result(),
            };
        }
        let Some(read) = flow.then(Hop::Field(name.to_string())) else { return result() };
        if env.emit && line > 0 {
            self.kept.reads.insert(FieldRead { file: env.file, line, from: env.from, flow: read.clone() });
        }
        one(Ty::Answer(from.to_string(), read))
    }

    /// A call of a method of an answer, as `answer.then(...)` or `answers.filter(...)`
    pub(super) fn answer_call(&mut self, from: &str, flow: &Flow, method: Option<&str>, args: &[Arg], given: &[Val], line: Line, env: &Env<'a>) -> Val {
        let result = || one(Ty::Result(from.to_string()));
        let itself = || one(Ty::Answer(from.to_string(), flow.clone()));
        match method {
            // `res.json()`, or the call of a function that gives the answer
            None | Some(GIVES) => itself(),
            Some("then") => {
                let mut out = Vec::new();
                for alt in given.first().into_iter().flatten() {
                    match &alt.ty {
                        Ty::Method(inner, name) if name == GIVES && matches!(**inner, Ty::Answer(..)) => merge(&mut out, one((**inner).clone())),
                        // `.then(setShip)`: the setter gets the answer, and is not handed to code that is not read.
                        Ty::Setter(site) => {
                            self.keep(*site, args.first(), &itself(), line, env);
                            if let Some(Expr { kind: ExprKind::Name(_), line: at }) = args.first().map(|a| &a.value) {
                                self.kept.handed.entry(*site).or_default().remove(&(env.file, *at));
                            }
                        }
                        _ => {}
                    }
                }
                if out.is_empty() { result() } else { out }
            }
            Some("catch" | "finally") => itself(),
            Some(m) if !flow.whole && KEEPS.contains(&m) => itself(),
            Some(m) if !flow.whole && GIVES_ITEM.contains(&m) => one(item_of(from, flow)),
            _ => result(),
        }
    }

    /// `useState()` of React: the state, and the function that sets it. The state may come to hold an
    /// answer, so a read of it is remembered as one.
    pub(super) fn page_state(&mut self, name: &str, line: Line, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Option<Val> {
        if is_query(name) {
            return Some(self.query(name, args, given, env));
        }
        if !is_react(name, "useState") {
            return None;
        }
        let site: Site = (env.file, line);
        // The type that the state says it holds, as `useState<Ship | null>(null)`
        if let Some(typed) = args.iter().find(|a| a.name.as_deref() == Some(crate::lang::typescript::TYPE_ARG)) {
            let emit = std::mem::replace(&mut env.emit, false);
            let hinted = self.hint(&typed.value, env);
            env.emit = emit;
            let mut classes = Vec::new();
            let mut next = vec![hinted];
            while let Some(val) = next.pop() {
                for alt in val {
                    match alt.ty {
                        Ty::Object(c) | Ty::Class(c) if !classes.contains(&c) => classes.push(c),
                        Ty::Each(inner) => next.push(inner),
                        _ => {}
                    }
                }
            }
            if !classes.is_empty() {
                self.kept.typed.entry(site).or_insert(classes);
            }
        }
        let state = Ty::Answer(name.to_string(), Flow { source: Source::State(site), whole: false, path: Vec::new() });
        Some(one(Ty::Tuple(vec![one(state), one(Ty::Setter(site))])))
    }

    /// `useQuery({ queryFn })` of react-query: its `data` is what the function of the query gives back.
    fn query(&mut self, name: &str, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Val {
        let asked = match self.option(args.first(), "queryFn", env) {
            Some((_, val)) => val,
            None => given.get(1).cloned().unwrap_or_default(),
        };
        let mut out = Vec::new();
        for alt in asked {
            let gives = match alt.ty {
                Ty::Method(inner, method) if method == GIVES => one(*inner),
                Ty::Function(f, object) => self.returned(f, object),
                _ => Vec::new(),
            };
            for flow in answers(&gives).unwrap_or_default() {
                merge(&mut out, one(Ty::Answer(name.to_string(), Flow { whole: true, ..flow })));
            }
        }
        if out.is_empty() { one(Ty::Result(name.to_string())) } else { out }
    }

    /// `setShip(value)`: what the state is set with
    pub(super) fn keep(&mut self, site: Site, arg: Option<&Arg>, given: &Val, line: Line, env: &Env<'a>) {
        let Some(arg) = arg.filter(|_| env.emit) else { return };
        let mut value = &arg.value;
        if is_empty(value) {
            return;
        }
        // `setShips(res.data || [])`
        let (mut plain, mut given) = (true, given.clone());
        if let ExprKind::Binary(op, left, right) = &value.kind {
            plain = matches!(op.as_str(), "||" | "??" | "or") && is_empty(right);
            value = left;
            // What is left of the value is the answer alone.
            given.retain(|a| !plain || matches!(a.ty, Ty::Answer(..)));
        }
        let flows = answers(&given).filter(|_| plain && !matches!(value.kind, ExprKind::Func(_)));
        for flow in flows.map_or(vec![None], |all| all.into_iter().map(Some).collect()) {
            // A state that is set with itself says nothing new.
            if flow.as_ref().is_some_and(|f| f.source == Source::State(site) && f.path.is_empty()) {
                continue;
            }
            self.kept.stores.entry(site).or_default().insert(Stored { file: env.file, line, flow });
        }
    }

    /// A setter that is used as a value, and not called, is handed to code that can set anything.
    pub(super) fn handed_on(&mut self, val: &Val, line: Line, env: &Env<'a>) {
        if !env.emit {
            return;
        }
        for alt in val {
            if let Ty::Setter(site) = alt.ty {
                self.kept.handed.entry(site).or_default().insert((env.file, line));
            }
        }
    }
}
