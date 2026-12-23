//! Finds the route that answers each web call.
//!
//! The HTTP method and the full path must fit a route, and something must show that the address is
//! that service: the path starts with its name, the setting is named after it, a gateway's list
//! says so, or the user said so. The path alone is not enough, because an outside company can use
//! the same one. When the address is the only thing missing, it becomes a question for the user.
//!
//! The routes are those of FastAPI and Flask. A blueprint of Flask is a router: the app adds it with
//! `register_blueprint`, and a prefix given there comes in the place of the blueprint's own.
//!
//! A contract, as an OpenAPI file, describes the routes of the service in its repository. A route
//! with the same method and path serves an operation of it. An operation that no route serves
//! stands in for the route that CodeMozo cannot read, as one of Spring or Express, so that a web call
//! to it is linked to the operation.

use crate::ask::{Answer, Answers};
use crate::facts::Line;
use crate::map::{AddressUse, Link, LinkKind, MapFile, Question, Unresolved};
use crate::names::{Kind, Names, Step, SymId};
use crate::settings::{Addresses, OperationAt, Set};
use crate::text::{Piece, Site, Text, Unknown, words};
use crate::world::{FileId, RepoId};
use std::collections::BTreeMap;
use crate::fast::{HashMap, HashSet};

// ---------- what the linker collects ----------

/// One web call, as far as the code around it says
#[derive(Debug, Clone, PartialEq)]
pub struct Send {
    pub method: Text,
    /// The address the client was made with
    pub base: Text,
    pub url: Text,
    pub likely: bool,
    pub why: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub from: SymId,
    pub file: FileId,
    pub line: Line,
    pub send: Send,
}

#[derive(Debug)]
pub struct RouteAt {
    /// Empty when they are not known
    pub methods: Vec<String>,
    pub paths: Vec<Text>,
    pub handler: SymId,
    pub file: FileId,
    pub line: Line,
}

#[derive(Debug)]
pub struct Mount {
    pub child: Site,
    pub prefixes: Vec<Text>,
    /// Flask: the prefix given here comes in the place of the child's own
    pub replaces: bool,
    pub file: FileId,
    pub line: Line,
}

#[derive(Debug)]
pub enum Entry {
    Route(RouteAt),
    Mount(Mount),
}

#[derive(Debug, Default)]
pub struct Traffic {
    pub asks: Vec<Ask>,
    /// Calls that wait for the callers of these functions
    pub waiting: Vec<(Vec<SymId>, Ask)>,
    pub reached: HashSet<SymId>,
    /// What callers give to a parameter. For a constructor, also the class that is made.
    pub given: HashMap<(SymId, Option<SymId>, String), Vec<Text>>,
    /// Whether it is an app, and its own prefixes
    pub routers: HashMap<Site, (bool, Vec<Text>)>,
    /// The apps and blueprints of Flask among them
    pub flask: HashSet<Site>,
    /// Flask: blueprints that serve under another host name, as `Blueprint(..., subdomain="pilots")`
    pub hosted: HashSet<Site>,
    /// In the order of the code, because the first route that fits gets the call
    pub entries: Vec<(Site, Entry)>,
    /// Calls of clients that a tool writes from a contract
    pub made: Vec<MadeCall>,
}

/// A call of a function of a client that a tool writes from a contract, as `useReadShip(1)`
#[derive(Debug, Clone, PartialEq)]
pub struct MadeCall {
    pub from: SymId,
    pub file: FileId,
    pub line: Line,
    /// The repository and the client in its list
    pub client: (RepoId, usize),
    /// The name that the code calls, as `useReadShip`, or `getShips().readShip` for a function that
    /// another function of the client gives
    pub name: String,
}

impl Send {
    /// The whole address, as the client puts it together
    fn whole(&self) -> Text {
        let absolute = match self.url.0.first() {
            Some(Piece::Known(t)) => t.contains("://"),
            Some(Piece::App(_)) => true,
            Some(Piece::Unknown(u)) => self.base.0.is_empty() || is_address(&u.name),
            Some(Piece::Param { name, object, .. }) => self.base.0.is_empty() || object.is_some() && is_address(name),
            None => false,
        };
        if absolute || self.base.0.is_empty() {
            return self.url.clone();
        }
        let starts = matches!(self.url.0.first(), None | Some(Piece::Param { .. }));
        let slashed = matches!(self.url.0.first(), Some(Piece::Known(t)) if t.starts_with('/'));
        let base = self.base.clone().trim("/", false, true);
        if starts || slashed { base.then(&self.url) } else { base.then(&Text::known("/")).then(&self.url) }
    }

    /// The functions whose callers decide where this goes. A parameter that fills one part of the
    /// path does not matter: `/ships/{ship_id}` is the same route for every ship.
    pub fn waits_for(&self) -> Vec<SymId> {
        let whole = self.whole();
        let in_path = whole.0.iter().enumerate().filter(|(i, _)| !whole.is_path_part(*i)).map(|(_, p)| p);
        let mut out = Vec::new();
        for piece in in_path.chain(&self.method.0) {
            if let Piece::Param { function, object: None, .. } = piece
                && !out.contains(function)
            {
                out.push(*function);
            }
        }
        out
    }
}

/// The name of a value that holds an address, not a path
fn is_address(name: &str) -> bool {
    let name = name.to_lowercase();
    ["url", "uri", "host", "address", "endpoint", "base", "server"].iter().any(|w| name.contains(w))
}

// ---------- addresses ----------

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Known(String),
    /// One part of the path that can be anything
    Any,
}

#[derive(Debug, Clone, PartialEq)]
enum Path {
    Parts(Vec<Part>),
    /// The whole address is one setting
    None,
    Unclear,
}

#[derive(Debug, Clone, PartialEq)]
enum Address {
    App(Site),
    /// Somebody else's
    Outside,
    Unknown(Option<Unknown>),
}

fn parts(path: &str) -> Vec<Part> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let part = |p: &str| if p.contains('\0') { Part::Any } else { Part::Known(p.to_string()) };
    path.split('/').filter(|p| !p.is_empty()).map(part).collect()
}

fn show(parts: &[Part]) -> String {
    parts.iter().map(|p| if let Part::Known(t) = p { format!("/{t}") } else { "/{}".into() }).collect()
}

/// The host, and everything after it
fn split_host(address: &str) -> (&str, &str) {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.find('/').map_or((rest, ""), |i| rest.split_at(i))
}

/// A name that everybody can reach, such as `api.example.com`, is not inside a cluster or a laptop.
fn is_public(host: &str) -> bool {
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h).split(':').next().unwrap_or("");
    let inside = [".internal", ".local", ".localhost", ".svc", ".lan", ".test"];
    host.contains('.') && !inside.iter().any(|end| host.ends_with(end)) && !host.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn read_address(text: &Text) -> (Address, Path) {
    let mut pieces = text.0.iter().peekable();
    let mut rest = String::new();
    let mut address = Address::Unknown(None);
    if let Some(Piece::Known(t)) = pieces.peek()
        && let Some((_, after)) = t.split_once("://")
    {
        pieces.next();
        if !after.is_empty() {
            let (host, path) = split_host(after);
            let name = Unknown { repo: 0, name: String::new(), default: Some(host.to_string()) };
            address = if is_public(host) { Address::Outside } else { Address::Unknown(Some(name)) };
            rest.push_str(path);
        }
    }
    if rest.is_empty() && address == Address::Unknown(None) {
        match pieces.peek() {
            Some(Piece::App(site)) => {
                address = Address::App(*site);
                pieces.next();
            }
            Some(Piece::Unknown(u)) => {
                address = Address::Unknown(Some(u.clone()));
                pieces.next();
            }
            _ => {}
        }
    }
    let mut first = true;
    for piece in pieces {
        match piece {
            Piece::Known(t) => rest.push_str(t),
            // What comes right after the address can hold any number of parts.
            _ if first && rest.is_empty() => return (address, Path::Unclear),
            _ => rest.push('\0'),
        }
        first = false;
    }
    let path = if rest.is_empty() { Path::None } else { Path::Parts(parts(&rest)) };
    (address, path)
}

// ---------- routes ----------

#[derive(Debug, Clone, PartialEq)]
enum Seg {
    Known(String),
    Param,
    /// `{name:int}`: only digits, as Flask's `<int:name>`
    Number,
    /// A part with fixed text before or after what can be anything, as `chart.{ext}`
    Around(String, String),
    /// `{name:path}`: everything that is left
    Rest,
}

#[derive(Debug, Clone)]
struct Route {
    methods: Vec<String>,
    path: Vec<Seg>,
    handler: SymId,
    why: Vec<Step>,
    /// The function of a test that set the route on an app it was given. Each test gets its own
    /// app from a fixture, so only a call in the same function reaches the route.
    only_in: Option<SymId>,
}

struct App {
    site: Site,
    repo: RepoId,
    is_test: bool,
    flask: bool,
    routes: Vec<Route>,
}

#[derive(PartialEq)]
enum Fit {
    No,
    /// Only if an unknown part of the path is this very word
    Maybe,
    Yes,
}

impl Route {
    fn fit(&self, path: &[Part]) -> Fit {
        let mut fit = Fit::Yes;
        for (i, seg) in self.path.iter().enumerate() {
            match (seg, path.get(i)) {
                (Seg::Rest, _) => return fit,
                (_, None) => return Fit::No,
                (Seg::Param, _) | (Seg::Number, Some(Part::Any)) => {}
                (Seg::Number, Some(Part::Known(b))) if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) => {}
                (Seg::Known(a), Some(Part::Known(b))) if a == b => {}
                (Seg::Around(start, end), Some(Part::Known(b))) if b.len() > start.len() + end.len() && b.starts_with(start) && b.ends_with(end) => {}
                (Seg::Around(..), Some(Part::Any)) => fit = Fit::Maybe,
                (Seg::Known(_), Some(Part::Any)) => fit = Fit::Maybe,
                _ => return Fit::No,
            }
        }
        if path.len() == self.path.len() { fit } else { Fit::No }
    }

    fn takes(&self, method: Option<&str>) -> bool {
        method.is_none_or(|m| self.methods.is_empty() || self.methods.iter().any(|x| x == m))
    }

    /// A route that takes every address only sends calls on.
    /// A route with no fixed part that takes any path, as `/<path:rest>` in Flask
    fn takes_any_path(&self) -> bool {
        self.path.last() == Some(&Seg::Rest) && !self.path.iter().any(|s| matches!(s, Seg::Known(_)))
    }

    fn is_forward(&self) -> bool {
        self.path.last() == Some(&Seg::Rest) && self.path.iter().rev().nth(1) == Some(&Seg::Param)
    }

    /// The known parts before the first one that can be anything
    fn start(&self) -> Vec<&str> {
        self.path.iter().map_while(|s| if let Seg::Known(t) = s { Some(t.as_str()) } else { None }).collect()
    }
}

fn segs(path: &str) -> Vec<Seg> {
    let seg = |p: &str| match p {
        _ if !p.contains('{') => Seg::Known(p.to_string()),
        _ if p.contains(":path}") => Seg::Rest,
        _ if p.starts_with('{') && p.ends_with(":int}") && p.matches('{').count() == 1 => Seg::Number,
        _ if p.matches('{').count() == 1 && !(p.starts_with('{') && p.ends_with('}')) => {
            let (start, rest) = p.split_once('{').unwrap_or((p, ""));
            Seg::Around(start.to_string(), rest.split_once('}').map_or("", |(_, end)| end).to_string())
        }
        _ => Seg::Param,
    };
    path.split('/').filter(|p| !p.is_empty()).map(seg).collect()
}

/// A path or a prefix that the code gives, when it is known. A setting that no file sets is the
/// value that the code gives it, as `prefix: str = "/ships"` in a class of settings.
fn known_path(text: &Text, set: &Set) -> Option<String> {
    let piece = |p: &Piece| match p {
        Piece::Known(t) => Some(t.clone()),
        Piece::Unknown(u) if !set.contains(&(u.repo, u.name.to_lowercase())) => u.default.clone(),
        _ => None,
    };
    text.0.iter().map(piece).collect()
}

/// All routes below a router, in the order in which they are tried
/// `bare` leaves out the router's own prefixes, as the place that adds it gives another one.
fn routes(traffic: &Traffic, set: &Set, site: Site, start: &str, why: &[Step], seen: &mut Vec<Site>, bare: bool) -> Vec<Route> {
    let mut out = Vec::new();
    // The code of a caller does not show the host name, so these routes get no call.
    if seen.contains(&site) || traffic.hosted.contains(&site) {
        return out;
    }
    seen.push(site);
    let no_prefix = vec![Text::default()];
    let own = traffic.routers.get(&site).filter(|_| !bare).map_or(&no_prefix, |(_, prefixes)| prefixes);
    // Flask puts one slash between a prefix and a path that starts without one.
    let slash = |start: &str, path: &str| traffic.flask.contains(&site) && !start.is_empty() && !path.is_empty() && !start.ends_with('/') && !path.starts_with('/');
    for own in own.iter().filter_map(|t| known_path(t, set)) {
        let start = format!("{start}{own}");
        let mut why = why.to_vec();
        if !own.is_empty() {
            why.push(Step { file: site.0, line: site.1, what: "router made here" });
        }
        for (_, entry) in traffic.entries.iter().filter(|(s, _)| *s == site) {
            match entry {
                Entry::Route(r) => {
                    for path in r.paths.iter().filter_map(|t| known_path(t, set)) {
                        let mut why = why.clone();
                        why.push(Step { file: r.file, line: r.line, what: "route set here" });
                        let path = segs(&format!("{start}{}{path}", if slash(&start, &path) { "/" } else { "" }));
                        out.push(Route { methods: r.methods.clone(), path, handler: r.handler, why, only_in: None });
                    }
                }
                Entry::Mount(m) => {
                    for prefix in m.prefixes.iter().filter_map(|t| known_path(t, set)) {
                        let mut why = why.clone();
                        why.push(Step { file: m.file, line: m.line, what: "router added here" });
                        out.extend(routes(traffic, set, m.child, &format!("{start}{prefix}"), &why, seen, m.replaces));
                    }
                }
            }
        }
    }
    seen.pop();
    out
}

/// The outermost function around a line of a file
fn function_at(n: &Names, file: FileId, line: Line) -> Option<SymId> {
    let around = |s: &crate::names::Symbol| s.file == file && matches!(s.kind, Kind::Function | Kind::Method) && (s.line..=s.end).contains(&line);
    n.symbols.iter().enumerate().filter(|(_, s)| around(s)).min_by_key(|(_, s)| s.line).map(|(id, _)| id)
}

// ---------- contracts ----------

/// Links each call of a client that a tool writes from a contract to the operation that it calls, by the
/// name that the tool gives the function: to the route that serves the operation, or else to the
/// operation itself.
fn made_calls(n: &Names, traffic: &Traffic, operations: &[OperationAt], served: &[Link], out: &mut Followed) {
    for call in &traffic.made {
        let (repo, at) = call.client;
        let Some(client) = n.world.repos.get(repo).and_then(|r| r.clients.get(at)) else { continue };
        let name = call.name.as_str();
        let shown = name.rsplit('.').next().unwrap_or(name);
        let not = |why: &str| Unresolved { from: call.from, line: call.line, name: shown.to_string(), why: format!("web call: {why}"), maybe: Vec::new() };
        let contract = client.found.as_ref().and_then(|(r, path)| n.world.configs.iter().position(|c| c.repo == *r && c.path == *path));
        // The files of the settings come after those of the code.
        let ours: Vec<&OperationAt> = contract.map_or(Vec::new(), |c| operations.iter().filter(|o| o.file == n.world.files.len() + c).collect());
        let (mut sends, mut names) = (Vec::new(), false);
        for at in &ours {
            let op = &at.operation;
            match crate::clients::fits(client, name, &crate::clients::orval_operation(op.id.as_deref(), &op.method, &op.path)) {
                Some(true) => sends.push(*at),
                Some(false) => names = true,
                None => {}
            }
        }
        // A name of the client that no operation is named after, as a class or the code that sends the
        // calls, is nothing to say. So is a method of what a call gives back, as `then`.
        if sends.is_empty() && !crate::clients::names_operation(client, name) {
            continue;
        }
        if client.writes == crate::clients::Writes::Renamed {
            out.unresolved.push(not("the settings of the client rename its functions or change its contract"));
            continue;
        }
        if client.found.is_none() {
            out.unresolved.push(not("the contract of the client is not in the code that was read"));
            continue;
        }
        let at = match &sends[..] {
            [at] => *at,
            [] if names => continue,
            [] if ours.is_empty() => {
                out.unresolved.push(not("the contract holds no operation that CodeMozo reads"));
                continue;
            }
            [] => {
                out.unresolved.push(not("the contract has no operation that the client names so"));
                continue;
            }
            _ => {
                out.unresolved.push(not("several operations of the contract fit the name"));
                continue;
            }
        };
        let settings = n.world.files.iter().position(|f| f.repo == repo && f.path == client.file);
        let mut proof = vec![Step { file: call.file, line: call.line, what: "used here" }];
        let what = match client.tool {
            crate::clients::ORVAL => "orval writes the client from the contract",
            crate::clients::HEY_API => "hey-api writes the client from the contract",
            crate::clients::GENERATOR => "openapi-generator writes the client from the contract",
            _ => "a tool writes the client from the contract",
        };
        proof.extend(settings.map(|file| Step { file, line: client.line, what }));
        let describes = Step { file: at.file, line: at.operation.line, what: "the contract describes it here" };
        proof.push(describes.clone());
        let to = match served.iter().find(|l| l.to == at.symbol) {
            // The operation is served by a route of the code.
            Some(route) => {
                proof.extend(route.proof.iter().filter(|s| **s != describes).cloned());
                route.from
            }
            None => at.symbol,
        };
        out.links.push(Link { from: call.from, to, kind: LinkKind::Web, line: call.line, likely: false, proof });
    }
}

/// A copy of a client that openapi-generator writes can be kept in the repository. Each function of its
/// classes is named after an operation of the contract that the settings name, so the function is
/// linked to the route that serves the operation, or else to the operation. Code that calls the
/// function reaches the route through it.
fn kept_clients(n: &Names, operations: &[OperationAt], served: &[Link], out: &mut Followed) {
    for (repo, at, client) in n.world.repos.iter().enumerate().flat_map(|(repo, r)| r.clients.iter().enumerate().map(move |(at, c)| (repo, at, c))) {
        if client.tool != crate::clients::GENERATOR || client.writes != crate::clients::Writes::Calls {
            continue;
        }
        let Some(contract) = client.found.as_ref().and_then(|(r, path)| n.world.configs.iter().position(|c| c.repo == *r && c.path == *path)) else { continue };
        let ours: Vec<&OperationAt> = operations.iter().filter(|o| o.file == n.world.files.len() + contract).collect();
        let settings = n.world.files.iter().position(|f| f.repo == repo && f.path == client.file);
        let _ = at;
        for (id, s) in n.symbols.iter().enumerate().filter(|(_, s)| s.kind == crate::names::Kind::Method) {
            let file = &n.world.files[s.file];
            let path = file.path.rsplit_once('.').map_or(file.path.as_str(), |(base, _)| base);
            let class = s.parent.map(|p| n.symbols[p].name()).unwrap_or_default();
            if file.repo != repo || !class.ends_with("Api") || client.writes_at(path).is_none() {
                continue;
            }
            let call = format!("{class}().{}", s.name());
            let fits = |o: &&&OperationAt| {
                let op = &o.operation;
                crate::clients::fits(client, &call, &crate::clients::orval_operation(op.id.as_deref(), &op.method, &op.path)) == Some(true)
            };
            let [at] = ours.iter().filter(fits).collect::<Vec<_>>()[..] else { continue };
            let mut proof = vec![Step { file: s.file, line: s.line, what: "openapi-generator names this function after the operation" }];
            proof.extend(settings.map(|file| Step { file, line: client.line, what: "openapi-generator writes the client from the contract" }));
            let describes = Step { file: at.file, line: at.operation.line, what: "the contract describes it here" };
            proof.push(describes.clone());
            let to = match served.iter().find(|l| l.to == at.symbol) {
                Some(route) => {
                    proof.extend(route.proof.iter().filter(|s| **s != describes).cloned());
                    route.from
                }
                None => at.symbol,
            };
            out.links.push(Link { from: id, to, kind: LinkKind::Web, line: s.line, likely: false, proof });
        }
    }
}

/// Links each route to the operation of a contract that it serves: one of the same repository, with
/// the same method and the same path. Each contract whose operations no route serves becomes an app
/// of its own, whose routes are those operations.
fn contracts(n: &Names, apps: &mut Vec<App>, operations: &[OperationAt]) -> Vec<Link> {
    let mut links = Vec::new();
    let mut stand_ins: BTreeMap<FileId, App> = BTreeMap::new();
    for at in operations {
        let op = &at.operation;
        let paths: Vec<Vec<Seg>> = op.full.iter().map(|p| segs(p)).collect();
        let fits = |r: &&Route| r.takes(Some(&op.method)) && paths.iter().any(|p| same_path(p, &r.path));
        let mut serving: Vec<&Route> = Vec::new();
        for app in apps.iter().filter(|a| !a.is_test && a.repo == at.repo) {
            // The first route that fits gets the call.
            if let Some(route) = app.routes.iter().find(fits).filter(|r| !serving.iter().any(|s| s.handler == r.handler)) {
                serving.push(route);
            }
        }
        let describes = Step { file: at.file, line: op.line, what: "the contract describes it here" };
        match serving[..] {
            [] => {
                let app = stand_ins.entry(at.file).or_insert_with(|| App { site: (at.file, 0), repo: at.repo, is_test: false, flask: false, routes: Vec::new() });
                for path in paths {
                    let route = Route { methods: vec![op.method.clone()], path, handler: at.symbol, why: vec![describes.clone()], only_in: None };
                    app.routes.push(route);
                }
            }
            [route] => {
                let handler = &n.symbols[route.handler];
                // The line of the route when it is in the function's file, as a decorator is
                let set = route.why.last().filter(|s| s.file == handler.file);
                let line = set.map_or(handler.line, |s| s.line);
                // The proof starts at the route, then says how its prefixes are added.
                let first = Step { file: handler.file, line, what: set.map_or("the function of the route", |s| s.what) };
                let own = (first.file, first.line);
                let rest = route.why.iter().filter(|s| (s.file, s.line) != own).cloned();
                let proof = std::iter::once(first).chain(rest).chain([describes]).collect();
                links.push(Link { from: route.handler, to: at.symbol, kind: LinkKind::Contract, line, likely: false, proof });
            }
            // Several services of the repository serve it: which one the contract is about is unclear.
            _ => {}
        }
    }
    apps.extend(stand_ins.into_values());
    links
}

/// Whether a route has the path that a contract writes. FastAPI's `{name:path}`, which takes the rest
/// of the path, is `{name}` in the contract that FastAPI makes.
fn same_path(contract: &[Seg], route: &[Seg]) -> bool {
    let last = route.len().saturating_sub(1);
    contract.len() == route.len()
        && contract.iter().zip(route).enumerate().all(|(i, pair)| match pair {
            (Seg::Param, Seg::Rest) => i == last,
            (Seg::Param, Seg::Number) => true,
            (Seg::Around(..), Seg::Around(..)) => true,
            (c, r) => c == r,
        })
}

// ---------- matching ----------

/// One service in a gateway's list
struct Behind {
    name: String,
    address: String,
    step: Step,
}

struct Gateway {
    app: usize,
    list: Vec<Behind>,
}

struct Target {
    app: usize,
    handler: SymId,
    why: Vec<Step>,
    /// What shows that the address is this service
    shown: Option<&'static str>,
}

/// What is known about the address of one call
#[derive(Default)]
struct About {
    /// Small words of the names that the address has
    words: Vec<String>,
    /// Only this repository, because the user said so, or a setting gives the address of a
    /// service built from it
    only: Option<RepoId>,
    /// What shows that it is only that repository, when the user did not say so
    because: Option<&'static str>,
    /// Where a setting gives the address, and the service that the address names
    why: Vec<Step>,
}

enum Outcome {
    Found(Vec<Target>),
    /// Why not, and answers that the user could give
    Not(String, Vec<Choice>),
}

#[derive(Debug, Clone)]
struct Choice {
    score: usize,
    /// `repository/path`, as the user would write it
    answer: String,
    /// The function that the call reaches if this is the answer
    handler: SymId,
}

struct Matcher<'a> {
    n: &'a Names<'a>,
    traffic: &'a Traffic,
    /// The addresses that settings give
    addresses: &'a Addresses,
    apps: Vec<App>,
    gateways: Vec<Gateway>,
    /// Words that only a few repositories have in their name
    repo_words: Vec<Vec<String>>,
}

/// Where an address that a setting gives goes
enum Given {
    Outside,
    /// A service built from the code of a repository
    Service { repo: RepoId, path: String, why: Vec<Step> },
    /// A host that names no such service
    Host { host: String, path: String, why: Vec<Step> },
}

impl Given {
    fn same(&self, other: &Given) -> bool {
        match (self, other) {
            (Given::Outside, Given::Outside) => true,
            (Given::Service { repo: a, path: p, .. }, Given::Service { repo: b, path: q, .. }) => a == b && p == q,
            (Given::Host { host: a, path: p, .. }, Given::Host { host: b, path: q, .. }) => a == b && p == q,
            _ => false,
        }
    }
}

const MOST_CHOICES: usize = 5;
const NAMED: &str = "the address is named after this service";

/// The links, the calls that stay unclear, and files that are not Python but are part of a proof
#[derive(Default)]
pub struct Followed {
    pub links: Vec<Link>,
    /// The links to the operations of contracts, which only the map has, not the code
    pub contracts: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
    pub questions: Vec<Question>,
    pub files: Vec<MapFile>,
}

/// `files` says where the files that web calls need for their proof start in the map.
pub fn follow(n: &Names, traffic: &Traffic, answers: &Answers, addresses: &Addresses, set: &Set, operations: &[OperationAt], files: usize) -> Followed {
    let mut out = Followed::default();
    let (matcher, served) = Matcher::new(n, traffic, addresses, set, operations, &mut out.files, files);
    let mut questions: BTreeMap<(RepoId, String), Question> = BTreeMap::new();
    let nobody_calls = |(waits, _): &&(Vec<SymId>, Ask)| !waits.iter().any(|f| traffic.reached.contains(f));
    let alone = traffic.waiting.iter().filter(nobody_calls).map(|(_, ask)| ask);
    for ask in traffic.asks.iter().chain(alone) {
        matcher.follow(ask, answers, &mut out, &mut questions);
    }
    made_calls(n, traffic, operations, &served, &mut out);
    kept_clients(n, operations, &served, &mut out);
    let mut seen = HashSet::default();
    out.links.retain(|l| seen.insert((l.from, l.to, l.line)));
    // One address of several can be unclear while another one is found.
    out.unresolved.retain(|u| !out.links.iter().any(|l| (l.from, l.line) == (u.from, u.line)));
    let code = n.symbols.len();
    out.contracts = out.links.extract_if(.., |l| l.to >= code).chain(served).collect();
    let mut seen = HashSet::default();
    out.unresolved.retain(|u| seen.insert(u.clone()));
    // A name such as `url` says nothing when the same call has a better one.
    let is_plain = |q: &Question| !q.name.trim_matches('_').contains('_') && words(&q.name).is_empty();
    let named: HashSet<(SymId, Line)> =
        questions.values().filter(|q| !is_plain(q)).flat_map(|q| &q.uses).map(|u| (u.from, u.line)).collect();
    questions.retain(|_, q| !is_plain(q) || q.uses.iter().any(|u| !named.contains(&(u.from, u.line))));
    out.questions = questions.into_values().collect();
    out.questions.sort_by_key(|q| (q.choices.is_empty(), std::cmp::Reverse(q.uses.len())));
    out
}

impl<'a> Matcher<'a> {
    /// Also gives the links from each route to the operation of a contract that it serves.
    fn new(
        n: &'a Names<'a>,
        traffic: &'a Traffic,
        addresses: &'a Addresses,
        set: &Set,
        operations: &[OperationAt],
        files: &mut Vec<MapFile>,
        first: usize,
    ) -> (Self, Vec<Link>) {
        let world = n.world;
        let mut sites: Vec<Site> = traffic.routers.iter().filter(|(_, (is_app, _))| *is_app).map(|(s, _)| *s).collect();
        sites.sort();
        let mut apps: Vec<App> = sites
            .into_iter()
            .map(|site| {
                let file = &world.files[site.0];
                let mut routes = routes(traffic, set, site, "", &[], &mut Vec::new(), false);
                let flask = traffic.flask.contains(&site);
                if flask {
                    for route in &mut routes {
                        let Some(set_at) = route.why.last() else { continue };
                        let inside = function_at(n, set_at.file, set_at.line).filter(|_| world.files[set_at.file].is_test);
                        let made_there = |f: SymId| site.0 == set_at.file && (n.symbols[f].line..=n.symbols[f].end).contains(&site.1);
                        route.only_in = inside.filter(|f| !made_there(*f));
                    }
                }
                App { site, repo: file.repo, is_test: file.is_test, flask, routes }
            })
            .collect();
        let served = contracts(n, &mut apps, operations);
        let mut repo_words: Vec<Vec<String>> = world.repos.iter().map(|r| words(&r.name)).collect();
        let mut counts: HashMap<String, usize> = HashMap::default();
        for word in repo_words.iter().flatten() {
            *counts.entry(word.clone()).or_default() += 1;
        }
        let most = (world.repos.len() / 4).max(1);
        repo_words.iter_mut().for_each(|all| all.retain(|w| counts[w] <= most));
        let mut gateways = Vec::new();
        for (i, app) in apps.iter().enumerate().filter(|(_, a)| !a.is_test && !a.flask && a.routes.iter().any(Route::is_forward)) {
            let mut list = Vec::new();
            for yaml in world.lists.iter().filter(|l| l.repo == app.repo) {
                // Two apps of a repository can send calls on with the same list, and the list can be in
                // a file that is in the map already for its settings: the file is in the map once.
                let config = world.configs.iter().position(|c| c.repo == yaml.repo && c.path == yaml.path);
                let known = files.iter().position(|f| f.repo == yaml.repo && f.path == yaml.path);
                let file = match config {
                    Some(at) => world.files.len() + at,
                    None => first + known.unwrap_or(files.len()),
                };
                if config.is_none() && known.is_none() {
                    files.push(MapFile { repo: yaml.repo, path: yaml.path.clone(), is_test: false, has_errors: false, part: false, kind: "YAML" });
                }
                list.extend(yaml.entries.iter().map(|e| Behind {
                    name: e.name.clone(),
                    address: plain_address(&e.address),
                    step: Step { file, line: e.line, what: "the gateway's list sends it here" },
                }));
            }
            gateways.push(Gateway { app: i, list });
        }
        (Matcher { n, traffic, addresses, apps, gateways, repo_words }, served)
    }

    fn forwards(&self, function: SymId) -> bool {
        self.gateways.iter().any(|g| self.apps[g.app].routes.iter().any(|r| r.handler == function && r.is_forward()))
    }

    fn is_test(&self, file: FileId) -> bool {
        self.n.world.files[file].is_test
    }

    /// Replaces what a constructor got with what its callers give.
    fn filled(&self, text: &Text, names: &mut Vec<String>, depth: usize) -> Vec<Text> {
        text.fill(|piece| {
            let Piece::Param { function, object, name } = piece else { return None };
            if let Some(class) = object {
                names.push(self.n.symbols[*class].name().to_string());
            }
            let known = self.traffic.given.get(&(*function, *object, name.clone())).filter(|_| depth < 6);
            let mut out: Vec<Text> = Vec::new();
            for text in known.into_iter().flatten() {
                out.extend(self.filled(text, names, depth + 1));
            }
            if out.is_empty() {
                // Only a constructor's parameter is something a user can know about.
                let symbol = object.unwrap_or(*function);
                let name = object.map(|_| format!("{}.{name}", self.n.symbols[symbol].name())).unwrap_or_default();
                out.push(Text::unknown(self.n.world.files[self.n.symbols[symbol].file].repo, &name));
            }
            Some(out)
        })
    }

    fn follow(
        &self,
        ask: &Ask,
        answers: &Answers,
        out: &mut Followed,
        questions: &mut BTreeMap<(RepoId, String), Question>,
    ) {
        let mut names = Vec::new();
        let send = &ask.send;
        let methods: Vec<Option<String>> =
            self.filled(&send.method, &mut Vec::new(), 0).iter().map(|m| m.as_known().map(|m| m.to_uppercase())).collect();
        let mut wholes: Vec<Text> = Vec::new();
        for base in self.filled(&send.base, &mut names, 0) {
            for url in self.filled(&send.url, &mut names, 0) {
                let whole = Send { base: base.clone(), url, ..send.clone() }.whole();
                if !wholes.contains(&whole) {
                    wholes.push(whole);
                }
            }
        }
        for whole in &wholes {
            let (mut address, path) = read_address(whole);
            // An address that is only a host, as `http://localhost:8000`, is asked about by its host.
            if let Address::Unknown(Some(u)) = &mut address
                && u.name.is_empty()
                && let Some(host) = &u.default
            {
                u.name = host.clone();
                u.repo = self.n.world.files[ask.file].repo;
            }
            for method in &methods {
                let method = method.as_deref();
                let known = if let Path::Parts(p) = &path { show(p) } else { String::new() };
                let call = format!("{} {known}", method.unwrap_or("?")).trim().to_string();
                let outcome = self.place(ask, &address, &path, method, &names, answers);
                match outcome {
                    None => {}
                    Some(Outcome::Found(targets)) => {
                        for t in targets.into_iter().filter(|t| t.handler != ask.from) {
                            let from_app = matches!(address, Address::App(_));
                            let mut proof = vec![Step { file: ask.file, line: ask.line, what: "used here" }];
                            for step in send.why.iter().chain(&t.why) {
                                if !proof.iter().any(|p| (p.file, p.line) == (step.file, step.line)) {
                                    proof.push(step.clone());
                                }
                            }
                            proof.extend(t.shown.map(|what| Step { file: ask.file, line: ask.line, what }));
                            let likely = !from_app || send.likely;
                            let kind = LinkKind::Web;
                            out.links.push(Link { from: ask.from, to: t.handler, kind, line: ask.line, likely, proof });
                        }
                    }
                    Some(Outcome::Not(why, choices)) => {
                        let name = if call.is_empty() { "?".into() } else { call.clone() };
                        let why = format!("web call: {why}");
                        let code = self.n.symbols.len();
                        let mut maybe: Vec<SymId> = choices.iter().map(|c| c.handler).filter(|h| *h < code).collect();
                        maybe.sort();
                        maybe.dedup();
                        out.unresolved.push(Unresolved { from: ask.from, line: ask.line, name, why, maybe });
                        self.question(ask, &address, &path, &call, choices, questions);
                    }
                }
            }
        }
    }

    /// Asks only about an address with a name, and only when neither the settings nor the path say whose
    /// it is.
    fn question(
        &self,
        ask: &Ask,
        address: &Address,
        path: &Path,
        call: &str,
        choices: Vec<Choice>,
        questions: &mut BTreeMap<(RepoId, String), Question>,
    ) {
        let Address::Unknown(Some(u)) = address else { return };
        if u.name.is_empty() || *path == Path::Unclear {
            return;
        }
        // The settings already say whose service the address is, so an answer would say nothing new.
        if matches!(self.configured(u), Some(Given::Service { .. })) {
            return;
        }
        if let Path::Parts(p) = path
            && choices.is_empty()
            && let Some(Part::Known(first)) = p.first()
            && self.names_a_service(first)
        {
            return;
        }
        let new = || Question { repo: u.repo, name: u.name.clone(), uses: Vec::new(), choices: Vec::new() };
        let question = questions.entry((u.repo, u.name.clone())).or_insert_with(new);
        let used = AddressUse { from: ask.from, line: ask.line, call: call.to_string() };
        if !question.uses.contains(&used) {
            question.uses.push(used);
        }
        for choice in choices {
            if question.choices.len() < MOST_CHOICES && !question.choices.contains(&choice.answer) {
                question.choices.push(choice.answer);
            }
        }
    }

    /// `None`: the call goes to somebody else, so there is nothing to say.
    fn place(
        &self,
        ask: &Ask,
        address: &Address,
        path: &Path,
        method: Option<&str>,
        names: &[String],
        answers: &Answers,
    ) -> Option<Outcome> {
        let unknown = match address {
            Address::App(site) => {
                let Path::Parts(parts) = path else { return None };
                let app = self.apps.iter().position(|a| a.site == *site)?;
                return Some(self.in_app(app, parts, method, Vec::new(), Some((ask.file, ask.line))));
            }
            // A test calls made-up addresses, unless it runs the app itself.
            _ if self.is_test(ask.file) => return None,
            // This is how a gateway sends calls on. Each caller has its own link.
            _ if self.forwards(ask.from) => return None,
            Address::Outside => return None,
            Address::Unknown(u) => u.as_ref(),
        };
        let mut about = About::default();
        let mut start = Vec::new();
        for name in names.iter().map(String::as_str).chain(unknown.map(|u| u.name.as_str())) {
            about.words.extend(words(name));
        }
        if let Some(u) = unknown {
            let repo = &self.n.world.repos[u.repo].name;
            match answers.get(repo, &u.name) {
                Some(Answer::Outside) => return None,
                Some(Answer::Goes { repo, path }) => {
                    about.only = self.n.world.repos.iter().position(|r| r.name == *repo);
                    start = parts(path);
                }
                None if let Some(given) = self.configured(u) => match given {
                    Given::Outside => return None,
                    Given::Service { repo, path, why } => {
                        about.only = Some(repo);
                        about.because = Some("a setting gives the address of this service");
                        about.why = why;
                        start = parts(&path);
                    }
                    Given::Host { host, path, why } => {
                        about.words.extend(words(&host));
                        about.why = why;
                        start = parts(&path);
                    }
                },
                None => {
                    if let Some(default) = &u.default {
                        let (host, path) = split_host(default);
                        if is_public(host) {
                            return None;
                        }
                        about.words.extend(words(host));
                        start = parts(path);
                    }
                }
            }
        }
        let parts = match path {
            Path::Unclear => return Some(Outcome::Not("the path is not known".into(), Vec::new())),
            Path::None if start.is_empty() => {
                let choices = self.whole_choices(&about, method);
                return Some(Outcome::Not("the whole address is a setting".into(), choices));
            }
            Path::None => start,
            Path::Parts(p) => start.into_iter().chain(p.iter().cloned()).collect(),
        };
        let mut outcome = self.in_services(&about, &parts, method);
        if let Outcome::Found(targets) = &mut outcome {
            for target in targets {
                target.why.splice(0..0, about.why.iter().cloned());
            }
        }
        Some(outcome)
    }

    /// What the settings say about an address that the code takes from one, when they all agree
    fn configured(&self, u: &Unknown) -> Option<Given> {
        let all = self.addresses.get(&(u.repo, u.name.to_lowercase()))?;
        let mut out: Option<Given> = None;
        for address in all {
            let (host, path) = split_host(&address.value);
            let mut why = address.why.clone();
            let given = match &address.service {
                Some((repo, named)) => {
                    why.extend(named.iter().cloned());
                    Given::Service { repo: *repo, path: path.to_string(), why }
                }
                None if is_public(host) => Given::Outside,
                None => Given::Host { host: host.to_string(), path: path.to_string(), why },
            };
            match &out {
                None => out = Some(given),
                Some(old) if old.same(&given) => {}
                Some(_) => return None,
            }
        }
        out
    }

    fn in_services(&self, about: &About, parts: &[Part], method: Option<&str>) -> Outcome {
        let is_named = |repo: RepoId| self.repo_words[repo].iter().any(|w| about.words.contains(w));
        let is_gateway = |g: &&Gateway| match about.only {
            Some(repo) => self.apps[g.app].repo == repo,
            None => is_named(self.apps[g.app].repo),
        };
        // The address is a gateway's: what counts is where it sends the call.
        let named: Vec<&Gateway> = self.gateways.iter().filter(is_gateway).collect();
        let mut last = None;
        for gateway in &named {
            match self.through(gateway, parts, method) {
                Outcome::Not(why, _) => last = Some(why),
                found => return found,
            }
        }
        if let Some(why) = last {
            return Outcome::Not(why, Vec::new());
        }
        let direct = self.direct(about, parts, method);
        if about.only.is_some() || matches!(direct, Outcome::Found(_)) {
            return direct;
        }
        for gateway in &self.gateways {
            if let found @ Outcome::Found(_) = self.through(gateway, parts, method) {
                return found;
            }
        }
        direct
    }

    /// The service whose own route fits, with something that shows it is that service
    fn direct(&self, about: &About, parts: &[Part], method: Option<&str>) -> Outcome {
        let (mut proven, mut only_path, mut other_method, mut maybe) = (Vec::new(), Vec::new(), false, false);
        for (i, app) in self.apps.iter().enumerate().filter(|(_, a)| !a.is_test) {
            if about.only.is_some_and(|repo| repo != app.repo) {
                continue;
            }
            match self.in_app(i, parts, method, Vec::new(), None) {
                Outcome::Found(found) => {
                    for target in found.into_iter().filter(|t| !self.sends_on(t)) {
                        let shown = self.shows(about, i, parts);
                        let target = Target { shown, ..target };
                        if shown.is_some() { proven.push(target) } else { only_path.push(target) }
                    }
                }
                Outcome::Not(why, _) => {
                    other_method |= why.contains("method");
                    maybe |= why.contains("part");
                }
            }
        }
        let mut seen = HashSet::default();
        proven.retain(|t| seen.insert(t.handler));
        // A route in the code says more than the contract of another service.
        let code = self.n.symbols.len();
        if proven.iter().any(|t| t.handler < code) {
            proven.retain(|t| t.handler < code);
        }
        match proven.len() {
            1 => return Outcome::Found(proven),
            0 => {}
            many => return Outcome::Not(format!("{many} routes fit"), Vec::new()),
        }
        let choices = self.choices(about, parts, method, &only_path);
        let why = match () {
            _ if !only_path.is_empty() => "a route fits, but nothing shows that the address is that service",
            _ if other_method => "a route has this path, but not this HTTP method",
            _ if maybe => "one part of the path is not known",
            _ => "no route has this path",
        };
        Outcome::Not(why.into(), choices)
    }

    /// The first route of an app that fits
    /// `from` is where a call that names the app is written.
    fn in_app(&self, app: usize, parts: &[Part], method: Option<&str>, why: Vec<Step>, from: Option<(FileId, Line)>) -> Outcome {
        let (mut other_method, mut maybe, mut any_path, mut other_test) = (false, false, false, false);
        let flask = self.apps[app].flask;
        let own = self.apps[app].routes.iter().any(|r| r.only_in.is_some());
        let caller = from.filter(|_| own).and_then(|(file, line)| function_at(self.n, file, line));
        for route in &self.apps[app].routes {
            match route.fit(parts) {
                Fit::No => {}
                // Flask: a route that was not read, as one that an extension adds, may take the
                // call before the route that takes any path.
                Fit::Yes if flask && route.takes_any_path() => any_path = true,
                Fit::Yes | Fit::Maybe if route.only_in.is_some() && route.only_in != caller => other_test = true,
                Fit::Maybe => maybe = true,
                Fit::Yes if !route.takes(method) => other_method = true,
                Fit::Yes => {
                    let why = why.into_iter().chain(route.why.iter().cloned()).collect();
                    return Outcome::Found(vec![Target { app, handler: route.handler, why, shown: None }]);
                }
            }
        }
        let why = match () {
            _ if other_method => "a route has this path, but not this HTTP method",
            _ if maybe => "one part of the path is not known",
            _ if any_path => "only a route that takes any path fits",
            _ if other_test => "only a route that another test sets fits",
            _ => "no route has this path",
        };
        Outcome::Not(why.into(), Vec::new())
    }

    /// A route that takes everything is never where a call ends.
    fn sends_on(&self, target: &Target) -> bool {
        let mut routes = self.apps[target.app].routes.iter().filter(|r| r.handler == target.handler);
        routes.any(|r| r.is_forward() || r.path.first() == Some(&Seg::Rest))
    }

    /// Something other than the path shows that this is the service.
    fn shows(&self, about: &About, app: usize, parts: &[Part]) -> Option<&'static str> {
        if about.only.is_some() {
            return Some(about.because.unwrap_or("you said that the address is this service"));
        }
        let repo = &self.repo_words[self.apps[app].repo];
        let Part::Known(first) = parts.first()? else { return None };
        let first_words = words(first);
        let in_list = self.gateways.iter().flat_map(|g| &g.list).any(|b| {
            let start = crate::web::parts(split_host(&b.address).1);
            !start.is_empty() && parts.starts_with(&start)
        });
        match () {
            _ if first_words.iter().any(|w| repo.contains(w)) => Some("the path starts with the name of this service"),
            _ if about.words.iter().any(|w| repo.contains(w)) => Some(NAMED),
            _ if in_list => Some("a gateway's list has a service at the start of this path"),
            _ => None,
        }
    }

    /// Follows a gateway's list to the service behind it.
    fn through(&self, gateway: &Gateway, parts: &[Part], method: Option<&str>) -> Outcome {
        let mut not = Outcome::Not("no route has this path".into(), Vec::new());
        for route in &self.apps[gateway.app].routes {
            if route.fit(parts) != Fit::Yes || !route.takes(method) {
                continue;
            }
            if !route.is_forward() {
                let target = Target { app: gateway.app, handler: route.handler, why: route.why.clone(), shown: Some(NAMED) };
                return Outcome::Found(vec![target]);
            }
            let at = route.path.len() - 2;
            let Part::Known(name) = &parts[at] else {
                return Outcome::Not("one part of the path is not known".into(), Vec::new());
            };
            let mut found: Vec<Target> = Vec::new();
            let behind: Vec<&Behind> = gateway.list.iter().filter(|b| b.name == *name).collect();
            if behind.is_empty() {
                return Outcome::Not(format!("the gateway's list has no `{name}`"), Vec::new());
            }
            for b in behind {
                let (host, path) = split_host(&b.address);
                let mut next = crate::web::parts(path);
                next.extend_from_slice(&parts[at + 1..]);
                let about = About { words: words(name).into_iter().chain(words(host)).collect(), ..About::default() };
                match self.direct(&about, &next, method) {
                    Outcome::Found(all) => {
                        for mut t in all {
                            t.why.splice(0..0, route.why.iter().cloned().chain([b.step.clone()]));
                            if !found.iter().any(|f| f.handler == t.handler) {
                                found.push(t);
                            }
                        }
                    }
                    other => not = other,
                }
            }
            return match found.len() {
                0 => not,
                1 => Outcome::Found(found),
                many => Outcome::Not(format!("{many} routes fit"), Vec::new()),
            };
        }
        not
    }

    // ---------- answers to offer ----------

    /// This first part of a path belongs to a service that was read, or to a gateway's list.
    fn names_a_service(&self, first: &str) -> bool {
        let behind = self.gateways.iter().flat_map(|g| &g.list).any(|b| b.name == first);
        let words = words(first);
        behind
            || self.apps.iter().filter(|a| !a.is_test).any(|a| {
                a.routes.iter().any(|r| r.path.first() == Some(&Seg::Known(first.to_string())))
                    && words.iter().any(|w| self.repo_words[a.repo].contains(w))
            })
    }

    fn choice(&self, repo: RepoId, path: &[&str]) -> String {
        let path: String = path.iter().map(|p| format!("/{p}")).collect();
        format!("{}{path}", self.n.world.repos[repo].name)
    }

    /// Services that this call fits when the address already holds the start of the path
    fn choices(&self, about: &About, parts: &[Part], method: Option<&str>, fits: &[Target]) -> Vec<Choice> {
        let mut found: Vec<Choice> = Vec::new();
        for t in fits {
            let repo = self.apps[t.app].repo;
            let score = self.shared(about, repo, &[]) + 1;
            found.push(Choice { score, answer: self.choice(repo, &[]), handler: t.handler });
        }
        for app in self.apps.iter().filter(|a| !a.is_test) {
            for route in app.routes.iter().filter(|r| r.takes(method) && !r.is_forward()) {
                let start = route.start();
                let Some(ahead) = route.path.len().checked_sub(parts.len()).filter(|a| *a > 0 && *a <= start.len()) else {
                    continue;
                };
                let tail = Route { path: route.path[ahead..].to_vec(), ..route.clone() };
                let begins = matches!((tail.path.first(), parts.first()), (Some(Seg::Known(a)), Some(Part::Known(b))) if a == b);
                if begins && tail.fit(parts) == Fit::Yes {
                    let ahead = &start[..ahead];
                    let score = self.shared(about, app.repo, ahead);
                    found.push(Choice { score, answer: self.choice(app.repo, ahead), handler: route.handler });
                }
            }
        }
        best(found)
    }

    /// Routes that share a word with a setting that holds a whole address
    fn whole_choices(&self, about: &About, method: Option<&str>) -> Vec<Choice> {
        let mut found = Vec::new();
        for app in self.apps.iter().filter(|a| !a.is_test) {
            for route in app.routes.iter().filter(|r| r.takes(method) && r.start().len() == r.path.len()) {
                let score = self.shared(about, app.repo, &route.start());
                if score > 0 {
                    let answer = self.choice(app.repo, &route.start());
                    found.push(Choice { score, answer, handler: route.handler });
                }
            }
        }
        best(found)
    }

    fn shared(&self, about: &About, repo: RepoId, path: &[&str]) -> usize {
        let mut known: Vec<String> = self.repo_words[repo].clone();
        known.extend(path.iter().flat_map(|p| words(p)));
        about.words.iter().filter(|w| known.contains(w)).count()
    }
}

fn best(mut found: Vec<Choice>) -> Vec<Choice> {
    found.sort_by(|a, b| b.score.cmp(&a.score).then(a.answer.cmp(&b.answer)));
    let mut answers: Vec<String> = Vec::new();
    found.retain(|c| {
        if !answers.contains(&c.answer) && answers.len() < MOST_CHOICES {
            answers.push(c.answer.clone());
        }
        answers.contains(&c.answer)
    });
    found
}

/// `${NAME:-http://berths/berths}` holds its own default.
fn plain_address(address: &str) -> String {
    match address.strip_prefix("${").and_then(|rest| rest.split_once('}')) {
        Some((inside, after)) => {
            let default = inside.split_once(":-").map_or("http://unknown", |(_, default)| default);
            format!("{default}{after}")
        }
        None => address.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(all: &[&str]) -> Path {
        Path::Parts(all.iter().map(|p| if *p == "*" { Part::Any } else { Part::Known(p.to_string()) }).collect())
    }

    #[test]
    fn addresses() {
        let setting = Piece::Unknown(Unknown { repo: 0, name: "berths_url".into(), default: None });
        let text = Text(vec![setting.clone(), Piece::Known("/berth/".into()), setting.clone(), Piece::Known("/x?y=1".into())]);
        assert_eq!(read_address(&text).1, known(&["berth", "*", "x"]));
        assert_eq!(read_address(&Text(vec![setting.clone()])).1, Path::None);
        assert_eq!(read_address(&Text(vec![setting.clone(), setting.clone()])).1, Path::Unclear);
        assert_eq!(read_address(&Text::known("https://api.example.com/x")).0, Address::Outside);
        assert!(!is_public("berths:8080") && !is_public("10.0.0.1:80") && !is_public("berths.internal"));
    }

    #[test]
    fn routes_fit() {
        let route = |path: &str| Route { methods: vec!["GET".into()], path: segs(path), handler: 0, why: Vec::new(), only_in: None };
        let fit = |path: &str, call: &str| route(path).fit(&parts(call));
        assert!(fit("/a/{b}/c", "/a/7/c") == Fit::Yes && fit("/a/{b}", "/a/7/c") == Fit::No);
        assert!(fit("/a/free", "/a/\0") == Fit::Maybe && fit("/{x}/{y:path}", "/a/b/c") == Fit::Yes);
        assert!(route("/{x}/{y:path}").is_forward() && !route("/files/{y:path}").is_forward());
    }
}
