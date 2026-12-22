//! What a value in the code can be.

use crate::facts::Line;
use crate::names::{Step, SymId};
use crate::text::{Site, Text};
use crate::world::{FileId, RepoId};

/// Where a value that a web page reads comes from
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// The web call that this function makes on this line
    Call(SymId, Line),
    /// A state of the page, as React's `useState` makes on this line
    State(Site),
}

/// One step from an answer to a part of it
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hop {
    /// `answer.name`
    Field(String),
    /// One thing of a list, as in `answer[0]` or `answer.map((one) => ...)`
    Item,
}

/// A part of what a web call answered, as the code reaches it: `res.data.rail` is the field `rail` of
/// the answer of the call that gave `res`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Flow {
    pub source: Source,
    /// Still the response around the answer, before `.data` or `.json()` takes the answer out
    pub whole: bool,
    pub path: Vec<Hop>,
}

/// Longer ways into an answer are not followed.
const MOST_HOPS: usize = 6;

impl Flow {
    pub fn then(&self, hop: Hop) -> Option<Flow> {
        let mut path = self.path.clone();
        path.push(hop);
        (!self.whole && path.len() <= MOST_HOPS).then(|| Flow { source: self.source.clone(), whole: false, path })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    /// An object of a class that was read
    Object(SymId),
    Class(SymId),
    /// A function or a method, with the class it was reached through
    Function(SymId, Option<SymId>),
    Module(FileId),
    Dir(RepoId, String),
    /// A C# namespace
    Space(String),
    /// `super()` in this class, for an object of that class
    Super(SymId, SymId),
    /// A list, a set or anything else to loop over
    Each(Val),
    Dict(Val, Val),
    /// JavaScript: an object written in place whose keys hold clients that a tool writes from a
    /// contract, as `{ ships: new ShipsApi() }`, with what each key holds
    Keyed(Vec<(String, Val)>),
    Tuple(Vec<Val>),
    /// A method of a list, a dict or a tuple, such as `.items`
    Method(Box<Ty>, String),
    /// Something by name from outside the code that was read: a module, a class, an object of it
    Outside(String),
    /// Text that is known at least in part
    Text(Text),
    /// An object of an outside class that makes web calls, with the address it was made with
    Client(String, Text),
    /// A router of FastAPI or a blueprint of Flask, or an app when the second value is set
    Router(Site, bool),
    /// What an outside function gave back. It can be anything, also one of our objects.
    Result(String),
    /// What a web call of a page gave back, or a part of it, or a state that may keep it. It is a
    /// `Result` of that name whose way through the code is remembered.
    Answer(String, Flow),
    /// The function that sets a state of a page, as `setShip` of `const [ship, setShip] = useState()`
    Setter(Site),
    /// An outside object that reads settings by name in sections, as .NET's configuration, with
    /// the section it is, as `Ships` for `GetSection("Ships")`, or empty for all of them
    Settings(String),
}

/// One thing that a value can be, with its proof
#[derive(Debug, Clone, PartialEq)]
pub struct Alt {
    pub ty: Ty,
    pub likely: bool,
    pub why: Vec<Step>,
}

/// Everything a value can be. Empty when it is not known.
pub type Val = Vec<Alt>;

const MOST_ALTS: usize = 12;
/// Beyond this it is a list of words, and which one it is does not matter.
const MOST_TEXTS: usize = 4;
const MOST_STEPS: usize = 8;

pub fn one(ty: Ty) -> Val {
    vec![Alt { ty, likely: false, why: Vec::new() }]
}

pub fn outside(name: &str) -> Val {
    one(Ty::Outside(name.to_string()))
}

pub fn merge(into: &mut Val, more: Val) {
    for mut alt in more {
        let is_text = |a: &Alt| matches!(a.ty, Ty::Text(_));
        if is_text(&alt) && into.iter().filter(|a| is_text(a) && a.ty != alt.ty).count() >= MOST_TEXTS {
            alt.ty = Ty::Outside("builtins.str".to_string());
        }
        let old = into.iter().position(|a| a.ty == alt.ty);
        match old {
            Some(i) if into[i].likely && !alt.likely => into[i] = alt,
            Some(_) => {}
            None if into.len() < MOST_ALTS || matches!(alt.ty, Ty::Router(..)) => into.push(alt),
            None => {}
        }
    }
}

/// Adds a step to the proof of every alternative.
pub fn because(mut val: Val, step: Step, likely: bool) -> Val {
    for alt in &mut val {
        alt.likely |= likely;
        if alt.why.len() < MOST_STEPS && !alt.why.contains(&step) {
            alt.why.push(step.clone());
        }
    }
    val
}

/// Keeps nested values small, so that code such as `x = [x]` cannot grow without end.
pub fn depth(val: &Val) -> usize {
    val.iter()
        .map(|a| match &a.ty {
            Ty::Each(v) => 1 + depth(v),
            Ty::Dict(k, v) => 1 + depth(k).max(depth(v)),
            Ty::Tuple(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
            Ty::Method(t, _) => depth(&vec![Alt { ty: (**t).clone(), likely: false, why: Vec::new() }]),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

pub fn each(val: Val) -> Val {
    if depth(&val) > 4 { one(Ty::Each(Vec::new())) } else { one(Ty::Each(val)) }
}

/// What you get when you loop over a value
pub fn items(val: &Val) -> Val {
    let mut out = Vec::new();
    for alt in val {
        let inner = match &alt.ty {
            Ty::Each(v) | Ty::Dict(v, _) => v.clone(),
            Ty::Tuple(all) => all.iter().flatten().cloned().collect(),
            Ty::Result(name) => one(Ty::Result(name.clone())),
            Ty::Answer(name, flow) => one(item_of(name, flow)),
            _ => Vec::new(),
        };
        merge(&mut out, inner.into_iter().map(|a| carry(a, alt)).collect());
    }
    out
}

/// One thing of a list that a web call answered
pub fn item_of(name: &str, flow: &Flow) -> Ty {
    match flow.then(Hop::Item) {
        Some(item) => Ty::Answer(name.to_string(), item),
        None => Ty::Result(name.to_string()),
    }
}

/// What you get from `value[key]`
pub fn at(val: &Val, key: Option<usize>, is_slice: bool) -> Val {
    let mut out = Vec::new();
    for alt in val {
        let inner = match &alt.ty {
            Ty::Each(_) if is_slice => one(alt.ty.clone()),
            Ty::Each(v) | Ty::Dict(_, v) => v.clone(),
            Ty::Tuple(all) => match key {
                Some(i) => all.get(i).cloned().unwrap_or_default(),
                None => all.iter().flatten().cloned().collect(),
            },
            Ty::Result(name) => one(Ty::Result(name.clone())),
            Ty::Answer(name, flow) => one(item_of(name, flow)),
            Ty::Outside(name) if !name.starts_with("builtins.") => one(Ty::Result(name.clone())),
            _ => Vec::new(),
        };
        merge(&mut out, inner.into_iter().map(|a| carry(a, alt)).collect());
    }
    out
}

/// Gives a value taken out of a container the proof of the container too.
fn carry(mut inner: Alt, from: &Alt) -> Alt {
    inner.likely |= from.likely;
    for step in &from.why {
        if inner.why.len() < MOST_STEPS && !inner.why.contains(step) {
            inner.why.push(step.clone());
        }
    }
    inner
}

/// What a method of a list, a dict or a tuple gives back
pub fn method(container: &Ty, name: &str, args: &[Val]) -> Val {
    let itself = one(container.clone());
    match (container, name) {
        (Ty::Dict(k, v), "items") => each(one(Ty::Tuple(vec![k.clone(), v.clone()]))),
        (Ty::Dict(k, _), "keys") => each(k.clone()),
        (Ty::Dict(_, v), "values") => each(v.clone()),
        (Ty::Dict(_, v), "get" | "pop" | "setdefault") => {
            let mut out = v.clone();
            merge(&mut out, args.get(1).cloned().unwrap_or_default());
            out
        }
        (Ty::Dict(k, v), "popitem") => one(Ty::Tuple(vec![k.clone(), v.clone()])),
        (Ty::Each(v), "pop" | "popleft") => v.clone(),
        (_, "copy" | "union" | "intersection" | "difference") => itself,
        // C#: LINQ and the methods of lists and dictionaries
        (Ty::Each(_), n) if crate::lang::csharp::keeps_items(n) => itself,
        (Ty::Each(v), n) if crate::lang::csharp::gives_item(n) => v.clone(),
        (Ty::Dict(k, _), "Keys") => each(k.clone()),
        (Ty::Dict(_, v), "Values") => each(v.clone()),
        (Ty::Dict(_, v), "GetValueOrDefault") => v.clone(),
        _ => outside("builtins.object"),
    }
}
