//! Follows addresses and paths through the code, up to the web call that uses them, and collects
//! the routes of every FastAPI and Flask app. `web.rs` then finds the route for each call.

use super::*;
use crate::settings::{Read, Style};
use crate::text::{Site, Unknown};
use crate::web::{Ask, Entry, Mount, RouteAt};

/// Web calls that the same function makes with different addresses. More says nothing.
const MOST_SENDS: usize = 8;

/// The client that `axios.create()` makes
const AXIOS: &str = "axios";

/// Clients of a contract. They send to the contract's own path, with the name of each part in braces,
/// as `/ships/{shipId}`.
const OPENAPI_FETCH: &str = "openapi-fetch";
const OPENAPI_QUERY: &str = "openapi-react-query";
/// The client that hey-api writes from a contract, as the mark at the top of its files says
pub(super) const HEY_API: &str = "hey-api";
/// oazapfts writes a function for each operation, which puts the values in the path itself.
const OAZAPFTS: &str = "oazapfts";

/// What a path without an address, as `fetch("/ships/1")`, is sent to: the address of the page
pub const PAGE_ADDRESS: &str = "page_address";

/// One call of a function that was read
pub(super) struct Passing<'c> {
    pub function: SymId,
    pub object: Option<SymId>,
    pub line: Line,
    pub args: &'c [Arg],
    pub given: &'c [Val],
}

const CLIENTS: [&str; 10] = [
    "httpx.AsyncClient",
    "httpx.Client",
    "requests.Session",
    "requests.session",
    "requests.sessions.Session",
    "aiohttp.ClientSession",
    "aiohttp.client.ClientSession",
    "fastapi.testclient.TestClient",
    "starlette.testclient.TestClient",
    "httpx.ASGITransport",
];

fn is_app_class(name: &str) -> bool {
    matches!(name, "fastapi.FastAPI" | "fastapi.applications.FastAPI") || matches!(name, "flask.Flask" | "flask.app.Flask")
}

fn is_router_class(name: &str) -> bool {
    matches!(name, "fastapi.APIRouter" | "fastapi.routing.APIRouter" | "fastapi.routers.APIRouter")
        || matches!(name, "flask.Blueprint" | "flask.blueprints.Blueprint")
}

/// Whether the app or the router is one of Flask
fn is_flask_class(name: &str) -> bool {
    name.starts_with("flask.")
}

/// The client that the test client of a Flask app is
pub(super) const FLASK_CLIENT: &str = "flask.testing.FlaskClient";

/// Flask: whether a route, a blueprint or the place that adds one names another host, as
/// `subdomain="pilots"`. The code of a caller does not show which host name it calls.
fn other_host(args: &[Arg]) -> bool {
    args.iter().any(|a| matches!(a.name.as_deref(), Some("subdomain" | "host")))
}

/// A path as Flask writes it, as `/slips/<int:slip_id>`, in the way the routes are kept: `/slips/{slip_id}`.
/// `<path:name>` takes all that is left of the path, and `<int:name>` only digits.
fn flask_path(text: &Text) -> Text {
    let mut out = Text::default();
    for piece in &text.0 {
        let Piece::Known(t) = piece else {
            out.add(piece.clone());
            continue;
        };
        let mut known = String::new();
        let mut rest = t.as_str();
        while let Some(open) = rest.find('<')
            && let Some(close) = rest[open..].find('>')
        {
            let inside = &rest[open + 1..open + close];
            let (kind, name) = inside.rsplit_once(':').unwrap_or(("", inside));
            known.push_str(&rest[..open]);
            known.push_str(&match kind {
                "path" | "int" => format!("{{{name}:{kind}}}"),
                _ => format!("{{{name}}}"),
            });
            rest = &rest[open + close + 1..];
        }
        known.push_str(rest);
        out.add(Piece::Known(known));
    }
    out
}

fn is_str_class(name: &str) -> bool {
    name == "builtins.str" || name.starts_with("pydantic") && (name.ends_with("Url") || name.ends_with("SecretStr"))
}

pub(super) fn is_verb(name: &str) -> bool {
    matches!(name, "get" | "post" | "put" | "patch" | "delete" | "head" | "options")
        || matches!(name, "request" | "stream" | "build_request" | "ws_connect" | "websocket_connect")
}

/// Whether this method of a client sends a call
pub(super) fn sends(class: &str, name: &str) -> bool {
    match class {
        OPENAPI_FETCH => matches!(name, "GET" | "PUT" | "POST" | "DELETE" | "OPTIONS" | "HEAD" | "PATCH" | "TRACE"),
        OPENAPI_QUERY => matches!(name, "useQuery" | "useSuspenseQuery" | "useInfiniteQuery" | "useMutation" | "queryOptions"),
        HEY_API => matches!(name, "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"),
        OAZAPFTS => matches!(name, "fetchJson" | "fetchText" | "fetchBlob"),
        _ => is_verb(name),
    }
}

/// A path of a contract, as `/ships/{shipId}`: each part in braces can be any value.
fn with_holes(text: &Text) -> Text {
    let mut out = Text::default();
    for piece in &text.0 {
        let Piece::Known(t) = piece else {
            out.add(piece.clone());
            continue;
        };
        let mut rest = t.as_str();
        while let Some(open) = rest.find('{')
            && let Some(close) = rest[open..].find('}')
        {
            out.add(Piece::Known(rest[..open].to_string()));
            out.add(Piece::Unknown(Unknown { repo: 0, name: String::new(), default: None }));
            rest = &rest[open + close + 1..];
        }
        out.add(Piece::Known(rest.to_string()));
    }
    out
}

pub(super) fn is_route_maker(name: &str) -> bool {
    matches!(name, "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "websocket" | "api_route" | "route")
        || matches!(name, "include_router" | "mount" | "add_api_route" | "add_api_websocket_route" | "add_route")
        || matches!(name, "register_blueprint" | "add_url_rule")
}

pub(super) fn is_text_method(name: &str) -> bool {
    matches!(name, "rstrip" | "lstrip" | "strip" | "removesuffix" | "removeprefix" | "lower" | "upper" | "format")
        || matches!(name, "replace" | "join" | "split" | "encode" | "startswith" | "endswith" | "title" | "capitalize")
}

/// The name says what it is, but not which address or which routes it has.
pub(super) fn is_vague(val: &Val) -> bool {
    val.iter().any(|a| match &a.ty {
        Ty::Outside(n) => CLIENTS.contains(&n.as_str()) || is_app_class(n) || is_router_class(n),
        Ty::Each(inner) => is_vague(inner),
        _ => false,
    })
}

pub(super) fn is_exact_for(hint: &Ty, given: &Ty) -> bool {
    match (hint, given) {
        (Ty::Outside(n), Ty::Text(_)) => is_str_class(n),
        (Ty::Outside(n), Ty::Client(..)) => CLIENTS.contains(&n.as_str()),
        (Ty::Outside(n), Ty::Router(_, true)) => is_app_class(n),
        (Ty::Outside(n), Ty::Router(_, false)) => is_router_class(n),
        (Ty::Each(h), Ty::Each(g)) => h.iter().any(|h| g.iter().any(|g| is_exact_for(&h.ty, &g.ty))),
        _ => false,
    }
}

pub(super) fn known_text(text: &str) -> Val {
    let text = Text::known(text);
    if text.fits() { one(Ty::Text(text)) } else { outside("builtins.str") }
}

pub(super) fn is_text(left: &Val, right: &Val) -> bool {
    let only = |v: &Val| v.iter().all(|a| matches!(&a.ty, Ty::Text(_)) || matches!(&a.ty, Ty::Outside(n) if is_str_class(n)));
    let some = |v: &Val| v.iter().any(|a| matches!(&a.ty, Ty::Text(t) if !t.is_param()));
    only(left) && only(right) && (some(left) || some(right))
}

/// Every text of the first followed by every text of the second
pub(super) fn join_texts(first: &Val, second: &Val) -> Val {
    let mut out = Vec::new();
    for a in first {
        for b in second {
            let (Ty::Text(x), Ty::Text(y)) = (&a.ty, &b.ty) else { return outside("builtins.str") };
            let text = x.clone().then(y);
            if !text.fits() {
                return outside("builtins.str");
            }
            let joined = Alt { ty: Ty::Text(text), likely: a.likely, why: a.why.clone() };
            merge(&mut out, vec![add_why(Alt { why: b.why.clone(), likely: b.likely, ..joined.clone() }, &joined)]);
        }
    }
    out
}

/// `"/ships/{}".format(x)` and `"/ships/%s" % x`: what fills the gaps is not followed.
pub(super) fn with_gaps(val: &Val, mark: &str, file: FileId, n: &Names) -> Val {
    let repo = n.world.files[file].repo;
    let fill = |known: &str| {
        let mut out = Text::default();
        let mut rest = known;
        while let Some(start) = rest.find(mark) {
            out.add(Piece::Known(rest[..start].to_string()));
            out.add(Piece::Unknown(Unknown { repo, name: String::new(), default: None }));
            let after = &rest[start + mark.len()..];
            let end = if mark == "{" { after.find('}') } else { after.find(|c: char| c.is_alphabetic()) };
            rest = end.map_or("", |e| &after[e + 1..]);
        }
        out.add(Piece::Known(rest.to_string()));
        out
    };
    val.iter()
        .map(|a| match &a.ty {
            Ty::Text(t) => {
                let filled = t.fill(|p| if let Piece::Known(k) = p { Some(vec![fill(k)]) } else { None });
                Alt { ty: Ty::Text(filled.into_iter().next().unwrap_or_default()), ..a.clone() }
            }
            _ => a.clone(),
        })
        .collect()
}

/// The name that the code gives to a value
fn label(e: &Expr) -> &str {
    match &e.kind {
        ExprKind::Name(n) => n,
        ExprKind::Attr(base, n) if n == "value" => label(base),
        ExprKind::Attr(_, n) => n,
        ExprKind::Index(_, keys) => match &keys[..] {
            [Expr { kind: ExprKind::Text(key), .. }] => key,
            _ => "",
        },
        ExprKind::Await(inner) => label(inner),
        ExprKind::Binary(op, left, _) if op == "or" => label(left),
        ExprKind::Call(f, args) => match (&f.kind, &args[..]) {
            (ExprKind::Attr(base, n), _) if is_text_method(n) => label(base),
            (ExprKind::Name(n), [only]) if n == "str" => label(&only.value),
            (_, []) => last_name(f).unwrap_or(""),
            _ => "",
        },
        _ => "",
    }
}

fn arg<'c>(args: &'c [Arg], given: &'c [Val], name: &str, place: Option<usize>) -> Option<(&'c Expr, &'c Val)> {
    let named = args.iter().position(|a| a.name.as_deref() == Some(name));
    let placed = || place.filter(|i| args.iter().take(i + 1).filter(|a| a.name.is_none() && !a.spread).count() == i + 1);
    let i = named.or_else(placed)?;
    Some((&args[i].value, &given[i]))
}

impl<'a> Linker<'a> {
    // ---------- text ----------

    /// Every text that a value can be. A value that is not known becomes a gap with a name.
    pub(super) fn texts(&self, e: &Expr, val: &Val, env: &Env<'a>) -> Val {
        let mut out = Vec::new();
        for alt in val.iter().filter(|a| matches!(a.ty, Ty::Text(_))) {
            merge(&mut out, vec![alt.clone()]);
        }
        out.retain(|a| matches!(a.ty, Ty::Text(_)));
        if out.is_empty() {
            let text = Text::unknown(self.n.world.files[env.file].repo, label(e));
            out = because(one(Ty::Text(text)), self.step(env, e.line, "value used here"), false);
        }
        out
    }

    pub(super) fn text_call(&mut self, text: &Text, name: &str, args: &[Arg], given: &[Val], env: &Env<'a>) -> Val {
        let itself = || one(Ty::Text(text.clone()));
        let chars = match args.first().map(|a| &a.value.kind) {
            Some(ExprKind::Text(t)) => t.as_str(),
            None => " \n\t",
            _ => "",
        };
        match name {
            "rstrip" | "removesuffix" => one(Ty::Text(text.clone().trim(chars, false, true))),
            "lstrip" | "removeprefix" => one(Ty::Text(text.clone().trim(chars, true, false))),
            "strip" => one(Ty::Text(text.clone().trim(chars, true, true))),
            "lower" | "upper" => match text.as_known() {
                Some(known) if name == "lower" => known_text(&known.to_lowercase()),
                Some(known) => known_text(&known.to_uppercase()),
                None => itself(),
            },
            "format" => with_gaps(&itself(), "{", env.file, self.n),
            "replace" => match (text.as_known(), &args.iter().map(|a| &a.value.kind).collect::<Vec<_>>()[..]) {
                (Some(known), [ExprKind::Text(old), ExprKind::Text(new)]) => known_text(&known.replace(old.as_str(), new)),
                _ => itself(),
            },
            "split" => each(outside("builtins.str")),
            "join" if !given.is_empty() => outside("builtins.str"),
            _ => outside("builtins.object"),
        }
    }

    /// `BaseSettings`: what the code gives is only used when nothing else sets it.
    pub(super) fn is_settings(&mut self, class: SymId) -> bool {
        let n = self.n;
        self.order(class).classes.iter().any(|c| {
            n.symbols[*c].defs.iter().any(|d| {
                matches!(d, Def::Class(c) if c.bases.iter().any(|b| last_name(&b.value) == Some("BaseSettings")))
            })
        })
    }

    /// A setting that code reads by a name it writes: a call of a function, an item or a field of
    /// an object, that the language's Spec lists by the dotted name the code writes, as
    /// `os.Getenv("PORT")`, `ENV["PORT"]` or `process.env.PORT`. One of the code's own of that
    /// name reads no setting. Gives the value it reads.
    pub(super) fn read_by_name(&mut self, what: &Expr, val: &Val, list: &[&str], name: &str, line: Line, env: &Env<'a>) -> Option<Val> {
        if list.is_empty() || is_ours(val) || !dotted(what).is_some_and(|d| list.contains(&d.as_str())) {
            return None;
        }
        Some(self.setting(name, None, line, env))
    }

    /// A setting that code reads by the name that a parameter of its function brings, as
    /// `os.Getenv(key)` in `func mustEnv(key string)`. The callers that give the name read it.
    pub(super) fn read_by_param(&mut self, what: &Expr, val: &Val, list: &[&str], param: &str, line: Line, env: &mut Env<'a>) {
        if list.is_empty() || is_ours(val) || !dotted(what).is_some_and(|d| list.contains(&d.as_str())) {
            return;
        }
        if self.is_param(env.from, param) {
            env.setting_params.push(ParamRead { param: param.to_string(), at: vec![(env.file, line)] });
        }
    }

    /// Whether the name is one of the parameters of the function
    fn is_param(&self, function: SymId, name: &str) -> bool {
        let Some(Def::Function(f)) = self.n.symbols[function].defs.last() else { return false };
        f.params.iter().any(|p| p.name == name && !p.spread)
    }

    /// A call of a function that reads a setting by the name a parameter brings: when the call
    /// gives the name, the caller reads that setting, and when it passes on its own parameter,
    /// its own callers do.
    fn read_through(&mut self, call: &Passing<'_>, env: &mut Env<'a>) {
        self.uses(Memo::SettingParams(call.function));
        let Some(params) = self.setting_params.get(&call.function).cloned() else { return };
        if params.is_empty() {
            return;
        }
        let symbol = &self.n.symbols[call.function];
        let Some(Def::Function(f)) = symbol.defs.last() else { return };
        let is_method = call.object.is_some() && symbol.kind == Kind::Method;
        let skip = usize::from(is_method && !has_decorator(f, "staticmethod"));
        for (param, i) in given_to(f, skip, call.args) {
            for read in params.iter().filter(|r| r.param == param.name) {
                match &call.args[i].value.kind {
                    ExprKind::Text(name) if env.emit && call.line > 0 && !name.is_empty() => {
                        let (name, known_as, through) = (name.clone(), name.clone(), read.at.clone());
                        let (from, file, line) = (env.from, env.file, call.line);
                        self.reads.insert(Read { from, file, line, name, known_as, style: Style::Exact, through });
                    }
                    ExprKind::Name(own) if self.is_param(env.from, own) => {
                        let at = std::iter::once((env.file, call.line)).chain(read.at.iter().copied()).collect();
                        env.setting_params.push(ParamRead { param: own.clone(), at });
                    }
                    _ => {}
                }
            }
        }
    }

    /// .NET: reads a setting by its full name, as `Ships:Port`, and gives its value
    pub(super) fn section_read(&mut self, name: &str, line: Line, env: &Env<'a>) -> Val {
        let repo = self.n.world.files[env.file].repo;
        if env.emit && line > 0 && !name.is_empty() {
            let (name, known_as) = (name.to_string(), name.to_string());
            self.reads.insert(Read { from: env.from, file: env.file, line, name, known_as, style: Style::Sections, through: Vec::new() });
        }
        one(Ty::Text(Text(vec![Piece::Unknown(Unknown { repo, name: name.to_string(), default: None })])))
    }

    /// .NET: a property of a section of settings. `.Value` reads the section's own setting.
    pub(super) fn section_attr(&mut self, prefix: &str, name: &str, line: Line, role: Role, env: &Env<'a>) -> Val {
        match name {
            _ if role == Role::Callee => one(Ty::Method(Box::new(Ty::Settings(prefix.to_string())), name.to_string())),
            "Value" if !prefix.is_empty() => self.section_read(prefix, line, env),
            _ => one(Ty::Outside(format!("IConfiguration.{name}"))),
        }
    }

    /// .NET: a method of a section of settings, as `GetSection("Ships")` or `GetValue<int>("Port")`
    pub(super) fn section_call(&mut self, prefix: &str, name: &str, args: &[Arg], line: Line, env: &Env<'a>) -> Val {
        let key = match args.first().map(|a| &a.value.kind) {
            Some(ExprKind::Text(key)) => Some(key.as_str()),
            _ => None,
        };
        match (name, key) {
            ("GetSection" | "GetRequiredSection", Some(key)) => one(Ty::Settings(section(prefix, key))),
            ("GetValue", Some(key)) => self.section_read(&section(prefix, key), line, env),
            ("GetConnectionString", Some(key)) => self.section_read(&format!("ConnectionStrings:{key}"), line, env),
            _ => one(Ty::Outside(format!("IConfiguration.{name}"))),
        }
    }

    /// Spring: the settings that a text as `${ships.port:80}` names, which are found by Spring's
    /// relaxed names
    pub(super) fn placeholders(&mut self, text: &str, line: Line, env: &Env<'a>) {
        if !env.emit || line == 0 {
            return;
        }
        for name in placeholder_names(text) {
            let known_as = name.clone();
            self.reads.insert(Read { from: env.from, file: env.file, line, name, known_as, style: Style::Relaxed, through: Vec::new() });
        }
    }

    /// Spring: the field of the class below an annotation that names settings, as `@Value`
    pub(super) fn annotated_field(&self, body: &'a [Stmt], at: usize, env: &Env<'a>) -> Option<SymId> {
        let class = env.class_body?;
        let Stmt::Expr(Expr { kind: ExprKind::Other(parts), .. }) = &body[at] else { return None };
        let [Expr { kind: ExprKind::Name(annotation), .. }, ..] = &parts[..] else { return None };
        if !self.n.world.files[env.file].lang.spec().setting_annotations.contains(&annotation.as_str()) {
            return None;
        }
        for below in &body[at + 1..] {
            match below {
                Stmt::Expr(Expr { kind: ExprKind::Other(_), .. }) => continue,
                Stmt::Assign { targets, .. } => match &targets[..] {
                    [Expr { kind: ExprKind::Name(field), .. }] => return self.n.member(class, field),
                    _ => return None,
                },
                _ => return None,
            }
        }
        None
    }

    /// Spring: the settings that the fields of a class with `@ConfigurationProperties` read, each
    /// by its name after the class's prefix, as `ships.port`
    pub(super) fn spring_classes(&mut self) -> Vec<Read> {
        let n = self.n;
        let mut out = Vec::new();
        for class in 0..n.symbols.len() {
            let symbol = &n.symbols[class];
            let list = n.world.files[symbol.file].lang.spec().settings_classes;
            if symbol.kind != Kind::Class || list.is_empty() {
                continue;
            }
            let Some(Def::Class(c)) = symbol.defs.iter().find(|d| matches!(d, Def::Class(_))) else { continue };
            let Some((annotation, prefix)) = c.decorators.iter().find_map(|d| settings_prefix(d, list)) else { continue };
            let mut env = self.env(symbol.file, class);
            if is_ours(&self.quiet(annotation, Role::Use, &mut env)) {
                continue;
            }
            let mut fields: Vec<(&String, Line)> = Vec::new();
            for stmt in &c.body {
                match stmt {
                    Stmt::Assign { targets, .. } => {
                        if let [Expr { kind: ExprKind::Name(field), line, .. }] = &targets[..] {
                            fields.push((field, *line));
                        }
                    }
                    // A record's fields are the parameters of its constructor.
                    Stmt::Function(f) if f.name == "constructor" => {
                        fields.extend(f.params.iter().filter(|p| p.name != "this").map(|p| (&p.name, p.line)));
                    }
                    _ => {}
                }
            }
            let mut seen = HashSet::default();
            for (field, line) in fields.into_iter().filter(|(f, _)| seen.insert(f.as_str())) {
                let from = n.member(class, field).unwrap_or(class);
                let name = if prefix.is_empty() { field.clone() } else { format!("{prefix}.{field}") };
                out.push(Read { from, file: symbol.file, line, name, known_as: field.clone(), style: Style::Relaxed, through: Vec::new() });
            }
        }
        out
    }

    /// The settings that the settings classes of pydantic read: each field reads the setting of its
    /// name, in any case, after the class's `env_prefix`. A class or field that names its settings
    /// in another way that is not plain in the code reads none that the map can know.
    pub(super) fn settings_classes(&mut self) -> Vec<Read> {
        let n = self.n;
        let mut out = Vec::new();
        for class in 0..n.symbols.len() {
            let symbol = &n.symbols[class];
            if symbol.kind != Kind::Class || n.world.files[symbol.file].lang != Lang::Python {
                continue;
            }
            let Some(Def::Class(c)) = symbol.defs.iter().find(|d| matches!(d, Def::Class(_))) else { continue };
            if c.bases.is_empty() || !self.is_settings(class) {
                continue;
            }
            let Some((prefix, style)) = settings_options(c) else { continue };
            for stmt in &c.body {
                let Stmt::Assign { targets, hint: Some(_), value } = stmt else { continue };
                let [Expr { kind: ExprKind::Name(field), line, .. }] = &targets[..] else { continue };
                if field.starts_with('_') || field == "model_config" || value.as_ref().is_some_and(names_itself) {
                    continue;
                }
                let from = n.member(class, field).unwrap_or(class);
                out.push(Read { from, file: symbol.file, line: *line, name: format!("{prefix}{field}"), known_as: field.clone(), style, through: Vec::new() });
            }
        }
        out
    }

    pub(super) fn only_default(&self, val: &mut Val, targets: &[Expr], file: FileId) {
        let [Expr { kind: ExprKind::Name(name), .. }] = targets else { return };
        for alt in val {
            if let Ty::Text(text) = &alt.ty {
                let repo = self.n.world.files[file].repo;
                let default = text.as_known().filter(|t| !t.is_empty());
                alt.ty = Ty::Text(Text(vec![Piece::Unknown(Unknown { repo, name: name.clone(), default })]));
            }
        }
    }

    /// Gives a name to text that comes from an object, such as `settings.berths_url`.
    pub(super) fn named_texts(&self, mut val: Val, class: SymId, name: &str, env: &Env<'a>) -> Val {
        for alt in &mut val {
            match &mut alt.ty {
                Ty::Outside(n) if is_str_class(n) => {
                    alt.ty = Ty::Text(Text::unknown(self.n.world.files[env.file].repo, name));
                }
                // The constructor of a parent class ran for this class.
                Ty::Text(text) | Ty::Client(_, text) => {
                    for piece in &mut text.0 {
                        if let Piece::Param { object: object @ Some(_), .. } = piece {
                            *object = Some(class);
                        }
                    }
                }
                _ => {}
            }
        }
        val
    }

    // ---------- what callers give ----------

    /// Marks text and web clients that a parameter brings in, so that a caller can fill them in.
    pub(super) fn given_by_caller(&self, f: &Function, p: &Param, val: Val, env: &Env<'a>) -> Val {
        if p.spread {
            return val;
        }
        let object = if f.name == "__init__" { env.object } else { None };
        let param = || Text(vec![Piece::Param { function: env.from, object, name: p.name.clone() }]);
        let mut out = Vec::new();
        let mut is_text = val.is_empty();
        for mut alt in val {
            match &alt.ty {
                // A default value. The caller's side knows about it.
                Ty::Text(_) => {
                    is_text = true;
                    continue;
                }
                Ty::Outside(n) if is_str_class(n) => is_text = true,
                Ty::Outside(n) if CLIENTS.contains(&n.as_str()) => alt.ty = Ty::Client(n.clone(), param()),
                _ => {}
            }
            merge(&mut out, vec![alt]);
        }
        if is_text {
            merge(&mut out, one(Ty::Text(param())));
        }
        out
    }

    /// The text that a call gives to each parameter
    fn bound(&self, call: &Passing<'_>, env: &Env<'a>) -> HashMap<String, Vec<Text>> {
        let n = self.n;
        let symbol = &n.symbols[call.function];
        let Some(Def::Function(f)) = symbol.defs.last() else { return HashMap::default() };
        let is_method = call.object.is_some() && symbol.kind == Kind::Method;
        let skip = usize::from(is_method && !has_decorator(f, "staticmethod"));
        let mut out = HashMap::default();
        for p in f.params.iter().skip(skip) {
            let text = p.default.as_ref().and_then(|d| if let ExprKind::Text(t) = &d.kind { Some(Text::known(t)) } else { None });
            let text = text.unwrap_or_else(|| Text::unknown(n.world.files[env.file].repo, &p.name));
            out.insert(p.name.clone(), vec![text]);
        }
        for (param, i) in given_to(f, skip, call.args) {
            let mut texts = Vec::new();
            for alt in &call.given[i] {
                match &alt.ty {
                    Ty::Text(t) | Ty::Client(_, t) => texts.push(t.clone()),
                    Ty::Outside(n) if CLIENTS.contains(&n.as_str()) => texts.push(Text::default()),
                    _ => {}
                }
            }
            if texts.is_empty() {
                texts.push(Text::unknown(n.world.files[env.file].repo, label(&call.args[i].value)));
            }
            out.insert(param.name.clone(), texts);
        }
        out
    }

    /// Puts the arguments of a call into what the function gives back.
    pub(super) fn with_passed(&self, mut val: Val, call: &Passing<'_>, env: &Env<'a>) -> Val {
        let here = |t: &Text| t.0.iter().any(|p| matches!(p, Piece::Param { function, .. } if *function == call.function));
        if !val.iter().any(|a| matches!(&a.ty, Ty::Text(t) | Ty::Client(_, t) if here(t))) {
            return val;
        }
        let bound = self.bound(call, env);
        let mut out = Vec::new();
        for alt in val.drain(..) {
            let (Ty::Text(text) | Ty::Client(_, text)) = &alt.ty else {
                merge(&mut out, vec![alt]);
                continue;
            };
            for text in filled(text, call.function, &bound) {
                let ty = match &alt.ty {
                    Ty::Client(class, _) => Ty::Client(class.clone(), text),
                    _ => Ty::Text(text),
                };
                merge(&mut out, vec![Alt { ty, ..alt.clone() }]);
            }
        }
        out
    }

    // ---------- web calls ----------

    /// Web calls in a function that wait for what its callers give
    fn sends_of(&mut self, function: SymId, object: Option<SymId>) -> Rc<Vec<Send>> {
        let memo = Memo::Sends(function, object);
        if self.sends.contains_key(&(function, object)) {
            self.uses(memo);
            return self.sends_of_inner(function, object);
        }
        self.begin();
        let found = self.sends_of_inner(function, object);
        self.end(memo);
        // The same reading says which settings the function reads by a parameter.
        if let Some(asked) = self.asked.get(&memo).cloned() {
            self.asked.entry(Memo::SettingParams(function)).or_insert(asked);
        }
        found
    }

    fn sends_of_inner(&mut self, function: SymId, object: Option<SymId>) -> Rc<Vec<Send>> {
        if let Some(known) = self.sends.get(&(function, object)) {
            return known.clone();
        }
        self.sends.insert((function, object), Rc::default());
        let n = self.n;
        let symbol = &n.symbols[function];
        let mut sends = Vec::new();
        if let Some(Def::Function(f)) = symbol.defs.last() {
            let mut env = self.env(symbol.file, function);
            env.class = symbol.parent.filter(|p| n.symbols[*p].kind == Kind::Class);
            env.object = object.or(env.class);
            env.follows_web = true;
            self.function_body(f, &mut env);
            let params = std::mem::take(&mut env.setting_params);
            self.setting_params.entry(function).or_insert_with(|| Rc::new(params));
            for send in env.sends {
                if send.waits_for().contains(&function) && !sends.contains(&send) && sends.len() < MOST_SENDS {
                    sends.push(send);
                }
            }
        }
        let sends = Rc::new(sends);
        self.sends.insert((function, object), sends.clone());
        sends
    }

    /// Completes the web calls of a function with what this call gives to it.
    pub(super) fn sent_inside(&mut self, call: &Passing<'_>, alt: &Alt, env: &mut Env<'a>) {
        let n = self.n;
        let symbol = &n.symbols[call.function];
        let is_test = |file: FileId| n.world.files[file].is_test;
        // What a test gives to real code is often a fake.
        if env.emit && (is_test(symbol.file) || !is_test(env.file)) {
            for (name, texts) in self.bound(call, env) {
                let object = call.object.filter(|_| symbol.name() == "__init__");
                let known = self.traffic.given.entry((call.function, object, name)).or_default();
                for text in texts {
                    if !known.contains(&text) && known.len() < MOST_SENDS {
                        known.push(text);
                    }
                }
            }
        }
        if !env.follows_web {
            return;
        }
        let object = call.object.filter(|_| symbol.kind == Kind::Method);
        let sends = self.sends_of(call.function, object);
        self.read_through(call, env);
        if sends.is_empty() {
            return;
        }
        if env.emit {
            self.traffic.reached.insert(call.function);
        }
        let bound = self.bound(call, env);
        for send in sends.iter() {
            for method in filled(&send.method, call.function, &bound) {
                for base in filled(&send.base, call.function, &bound) {
                    for url in filled(&send.url, call.function, &bound) {
                        let mut why = alt.why.clone();
                        why.extend(send.why.iter().filter(|s| !alt.why.contains(s)).cloned());
                        let likely = send.likely || alt.likely;
                        let send = Send { method: method.clone(), base: base.clone(), url, likely, why };
                        self.send(send, call.line, env);
                    }
                }
            }
        }
    }

    fn send(&mut self, send: Send, line: Line, env: &mut Env<'a>) {
        let waits = send.waits_for();
        let ask = Ask { from: env.from, file: env.file, line, send };
        if !waits.is_empty() {
            if env.emit {
                self.traffic.waiting.push((waits, ask.clone()));
            }
            if env.sends.len() < MOST_SENDS && !env.sends.contains(&ask.send) {
                env.sends.push(ask.send);
            }
        } else if env.emit && !self.traffic.asks.contains(&ask) {
            self.traffic.asks.push(ask);
        }
    }

    /// A function of a client that a tool writes from a contract, as `2:0.useReadShip`: the repository,
    /// the client and the name, or `2:0.getShips().readShip` for a function that another one gives, as
    /// an object of a class of the client does: `new ShipsApi().readShip`.
    /// `web.rs` finds the operation it calls. A method of something else that the client gives, as
    /// `Status.forEach`, is no function of the client.
    fn made_call(&mut self, made: &str, line: Line, env: &Env<'a>) {
        let Some((client, path)) = made.split_once('.') else { return };
        let Some((repo, at)) = client.split_once(':') else { return };
        let (Ok(repo), Ok(at)) = (repo.parse::<usize>(), at.parse::<usize>()) else { return };
        let given = path.split_once("().").is_some_and(|(maker, name)| !maker.contains('.') && !name.contains('.'));
        // hey-api can write a class for each tag, whose functions are called on the class itself. An
        // object that the code only says the class of, as `api: ShipsApi`, is named as its class.
        let n = self.n;
        let tool = n.world.repos.get(repo).and_then(|r: &crate::world::Repo| r.clients.get(at)).map(|c: &crate::clients::Client| c.tool);
        let classes = matches!(tool, Some(crate::clients::HEY_API | crate::clients::GENERATOR));
        let of_class = classes && !path.contains("()") && path.matches('.').count() == 1;
        if path.contains('.') && !given && !of_class {
            return;
        }
        let name = path.to_string();
        let call = crate::web::MadeCall { from: env.from, file: env.file, line, client: (repo, at), name };
        if env.emit && !self.traffic.made.contains(&call) {
            self.traffic.made.push(call);
        }
    }

    /// `client.get(url)`, `httpx.post(url)` and the like
    pub(super) fn web_call(
        &mut self,
        client: Option<(&str, &Text)>,
        verb: &str,
        line: Line,
        args: &'a [Arg],
        given: &[Val],
        env: &mut Env<'a>,
    ) {
        if let Some((class, base)) = client
            && matches!(class, OPENAPI_FETCH | OPENAPI_QUERY | HEY_API | OAZAPFTS)
        {
            return self.contract_call(class, base, verb, line, args, given, env);
        }
        // An axios client takes what to send as one object.
        if client.is_some_and(|(class, _)| class == AXIOS) && verb == "request" {
            return self.axios_config(client, line, args, given, env);
        }
        let (method, url) = match verb {
            "request" | "stream" | "build_request" => {
                (arg(args, given, "method", Some(0)), arg(args, given, "url", Some(1)))
            }
            _ => (None, arg(args, given, "url", Some(0))),
        };
        let Some((url, url_val)) = url else { return };
        let methods = match (method, verb) {
            (Some((e, val)), _) => self.texts(e, val, env),
            (None, "ws_connect" | "websocket_connect" | "connect") => known_text("WS"),
            (None, _) => known_text(&verb.to_uppercase()),
        };
        self.send_to(client, &methods, url, url_val, line, env);
    }

    /// A call of a client of a contract: openapi-fetch's `api.GET("/ships/{id}")`, openapi-react-query's
    /// `api.useQuery("get", "/ships/{id}")`, hey-api's `client.get({ url: "/ships/{id}" })`, and
    /// oazapfts' `oazapfts.fetchJson("/ships/1", { method: "POST" })`
    #[allow(clippy::too_many_arguments)]
    fn contract_call(&mut self, class: &str, base: &Text, verb: &str, line: Line, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) {
        let at = |i: usize| args.get(i).map(|a| (&a.value, given.get(i).cloned().unwrap_or_default()));
        let (url, method) = match class {
            OPENAPI_FETCH => (at(0), None),
            OPENAPI_QUERY => (at(1), at(0)),
            HEY_API => (self.option(args.first(), "url", env), None),
            _ => {
                // The options can be given through a helper, as `oazapfts.json({ ...opts, method: "POST" })`.
                let options = match args.get(1).map(|a| &a.value.kind) {
                    Some(ExprKind::Call(_, inner)) => inner.first(),
                    _ => args.get(1),
                };
                (at(0), self.option(options, "method", env))
            }
        };
        let Some((url, url_val)) = url else { return };
        let methods = match method {
            Some((e, val)) => self.texts(e, &val, env),
            None if class == OAZAPFTS => known_text("GET"),
            None => known_text(&verb.to_uppercase()),
        };
        self.send_to(Some((class, base)), &methods, url, &url_val, line, env);
    }

    fn send_to(&mut self, client: Option<(&str, &Text)>, methods: &Val, url: &Expr, url_val: &Val, line: Line, env: &mut Env<'a>) {
        let step = self.step(env, line, "web call sent here");
        let script = self.n.world.files[env.file].lang == Lang::TypeScript;
        let holes = client.is_some_and(|(class, _)| matches!(class, OPENAPI_FETCH | OPENAPI_QUERY | HEY_API));
        for url in self.texts(url, url_val, env) {
            for method in methods {
                let (Ty::Text(method), Ty::Text(text)) = (&method.ty, &url.ty) else { continue };
                let text = &if holes { with_holes(text) } else { text.clone() };
                let mut why = url.why.clone();
                why.push(step.clone());
                let mut base = client.map(|(_, base)| base.clone()).unwrap_or_default();
                // In a browser, `/ships/1` goes to the address of the page, and so does a client made
                // with `/api`.
                let relative = |t: &Text| matches!(t.0.first(), Some(Piece::Known(t)) if t.starts_with('/') && !t.starts_with("//"));
                if script && (base.0.is_empty() && relative(text) || relative(&base)) {
                    base = Text::unknown(self.n.world.files[env.file].repo, PAGE_ADDRESS).then(&base);
                }
                let send = Send { method: method.clone(), base, url: text.clone(), likely: url.likely, why };
                self.send(send, line, env);
            }
        }
    }

    /// The value of a key of an object that a call gets, as `method` in `fetch(url, { method: "POST" })`
    pub(super) fn option(&mut self, given: Option<&'a Arg>, key: &str, env: &mut Env<'a>) -> Option<(&'a Expr, Val)> {
        self.option_in(given.map(|a| &a.value), key, env)
    }

    fn option_in(&mut self, given: Option<&'a Expr>, key: &str, env: &mut Env<'a>) -> Option<(&'a Expr, Val)> {
        let ExprKind::Dict(pairs) = &given?.kind else { return None };
        let named = |k: &Expr| matches!(&k.kind, ExprKind::Text(t) | ExprKind::Name(t) if t == key);
        let value = pairs.iter().find(|(k, _)| k.as_ref().is_some_and(named)).map(|(_, v)| v)?;
        let val = self.expr(value, Role::Use, env);
        Some((value, val))
    }

    /// A client of a contract, made from another client or from options with its address under one of
    /// `keys`. The options can be an object that a name of the code holds.
    pub(super) fn made_client(&mut self, class: &str, args: &'a [Arg], given: &[Val], keys: &[&str], env: &mut Env<'a>) -> Val {
        let mut out = Vec::new();
        // openapi-react-query's client sends through openapi-fetch's, and hey-api's through its config.
        for alt in given.first().into_iter().flatten() {
            if let Ty::Client(_, base) = &alt.ty {
                merge(&mut out, vec![Alt { ty: Ty::Client(class.into(), base.clone()), ..alt.clone() }]);
            }
        }
        let mut options = args.first().map(|a| &a.value);
        if let Some(e @ Expr { kind: ExprKind::Name(_), .. }) = options {
            let n = self.n;
            let held = self.place(e, env).into_iter().find_map(|f| match f.target {
                Target::Symbol(s) => n.symbols[s].defs.iter().find_map(|d| match d {
                    Def::Value { value: Some(v @ Expr { kind: ExprKind::Dict(_), .. }), .. } => Some(*v),
                    _ => None,
                }),
                _ => None,
            });
            options = held;
        }
        for key in keys {
            if !out.is_empty() {
                break;
            }
            let Some((e, val)) = self.option_in(options, key, env) else { continue };
            for alt in self.texts(e, &val, env) {
                if let Ty::Text(base) = alt.ty {
                    merge(&mut out, vec![Alt { ty: Ty::Client(class.into(), base), ..alt }]);
                }
            }
        }
        if out.is_empty() { one(Ty::Client(class.into(), Text::default())) } else { out }
    }

    /// `axios({ url, method })`, `axios(url, { method })` and `client.request({ url, method })`
    fn axios_config(&mut self, client: Option<(&str, &Text)>, line: Line, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) {
        let first = args.first();
        let (url, method) = match first.map(|a| &a.value.kind) {
            Some(ExprKind::Dict(_)) => (self.option(first, "url", env), self.option(first, "method", env)),
            Some(_) => (Some((&args[0].value, given.first().cloned().unwrap_or_default())), self.option(args.get(1), "method", env)),
            None => return,
        };
        let Some((url, url_val)) = url else { return };
        let methods = match method {
            Some((e, val)) => self.texts(e, &val, env),
            None => known_text("GET"),
        };
        self.send_to(client, &methods, url, &url_val, line, env);
    }

    /// JavaScript and TypeScript: `fetch`, axios, and Angular's `HttpClient`
    fn script_call(&mut self, name: &str, line: Line, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Option<Val> {
        if let Some(state) = self.page_state(name, line, args, given, env) {
            return Some(state);
        }
        let response = self.response(name, line, env);
        let result = || response.clone();
        let name = name.replace("axios.default", AXIOS);
        match name.as_str() {
            "builtins.fetch" => {
                let Some((url, url_val)) = arg(args, given, "url", Some(0)) else { return Some(result()) };
                let methods = match self.option(args.get(1), "method", env) {
                    Some((e, val)) => self.texts(e, &val, env),
                    None => known_text("GET"),
                };
                self.send_to(None, &methods, url, url_val, line, env);
                return Some(result());
            }
            "axios" | "axios.request" => {
                self.axios_config(None, line, args, given, env);
                return Some(result());
            }
            "openapi-fetch.default" | "openapi-fetch.createClient" => {
                return Some(self.made_client(OPENAPI_FETCH, args, given, &["baseUrl"], env));
            }
            "openapi-react-query.default" | "openapi-react-query.createClient" => {
                return Some(self.made_client(OPENAPI_QUERY, args, given, &[], env));
            }
            "@oazapfts/runtime.runtime" => return Some(self.made_client(OAZAPFTS, args, given, &["baseUrl"], env)),
            // The query string that oazapfts puts after the path. It is empty when nothing is in it.
            "@oazapfts/runtime/query.query" => return Some(known_text("?")),
            _ if name.starts_with("@hey-api/client-") && (name.ends_with(".createClient") || name.ends_with(".createConfig")) => {
                return Some(self.made_client(HEY_API, args, given, &["baseUrl", "baseURL"], env));
            }
            "axios.create" => {
                let base = self.option(args.first(), "baseURL", env);
                let Some((e, val)) = base else { return Some(one(Ty::Client(AXIOS.into(), Text::default()))) };
                let mut out = Vec::new();
                for alt in self.texts(e, &val, env) {
                    if let Ty::Text(base) = alt.ty {
                        merge(&mut out, vec![Alt { ty: Ty::Client(AXIOS.into(), base), ..alt }]);
                    }
                }
                return Some(out);
            }
            _ => {}
        }
        let (owner, last) = name.rsplit_once('.').unwrap_or(("", &name));
        if matches!(owner, "axios" | "@angular/common/http.HttpClient") && is_verb(last) {
            self.web_call(None, last, line, args, given, env);
            return Some(result());
        }
        None
    }

    /// A router or an app of FastAPI, or a blueprint or an app of Flask, made at this line, with the
    /// prefix it is given
    pub(super) fn new_router(&mut self, is_app: bool, flask: bool, line: Line, args: &'a [Arg], given: &[Val], env: &mut Env<'a>) -> Val {
        let site: Site = (env.file, line);
        let key = if flask { "url_prefix" } else { "prefix" };
        let prefix = arg(args, given, key, None).map(|(e, val)| self.known_parts(e, val, env));
        self.traffic.routers.entry(site).or_insert((is_app, prefix.unwrap_or(vec![Text::default()])));
        if flask {
            self.traffic.flask.insert(site);
            if other_host(args) {
                self.traffic.hosted.insert(site);
            }
        }
        one(Ty::Router(site, is_app))
    }

    /// A class of the code that is FastAPI's router or app, because it inherits from it at any depth,
    /// as `class AirflowRouter(APIRouter)`: whether it is an app, and whether it is Flask's. None for
    /// any other class.
    pub(super) fn router_class(&mut self, class: SymId) -> Option<(bool, bool)> {
        let n = self.n;
        for c in self.order(class).classes.clone() {
            let s = &n.symbols[c];
            // The names of the parents are those of the code around the class.
            let mut env = self.env(s.file, s.parent.unwrap_or(n.modules[s.file]));
            for d in s.defs.iter().filter_map(|d| if let Def::Class(d) = d { Some(d) } else { None }) {
                for base in d.bases.iter().filter(|b| b.name.is_none()) {
                    for alt in self.quiet(&base.value, Role::Use, &mut env) {
                        match &alt.ty {
                            Ty::Outside(name) if is_app_class(name) => return Some((true, is_flask_class(name))),
                            Ty::Outside(name) if is_router_class(name) => return Some((false, is_flask_class(name))),
                            _ => {}
                        }
                    }
                }
            }
        }
        None
    }

    /// Outside functions and classes that matter for web calls
    pub(super) fn made_for_web(
        &mut self,
        name: &str,
        line: Line,
        args: &'a [Arg],
        given: &[Val],
        env: &mut Env<'a>,
    ) -> Option<Val> {
        if let Some(made) = name.strip_prefix(crate::clients::MADE) {
            self.made_call(made, line, env);
            // What it gives can have functions of the client too, as orval's `getShips()` does.
            return Some(one(Ty::Outside(format!("{name}()"))));
        }
        if self.n.world.files[env.file].lang == Lang::TypeScript
            && let Some(val) = self.script_call(name, line, args, given, env)
        {
            return Some(val);
        }
        if CLIENTS.contains(&name) {
            let mut out = Vec::new();
            for (key, place) in [("app", Some(0)), ("transport", None), ("base_url", Some(0))] {
                let Some((e, val)) = arg(args, given, key, place) else { continue };
                let is_test_client = name.ends_with("TestClient") || name.ends_with("ASGITransport");
                for alt in val {
                    let base = match &alt.ty {
                        Ty::Router(site, true) if key == "app" => Text(vec![Piece::App(*site)]),
                        Ty::Client(_, base) if key == "transport" && !base.0.is_empty() => base.clone(),
                        _ => continue,
                    };
                    merge(&mut out, vec![Alt { ty: Ty::Client(name.into(), base), ..alt.clone() }]);
                }
                if out.is_empty() && key == "base_url" && !is_test_client {
                    for alt in self.texts(e, val, env) {
                        if let Ty::Text(base) = alt.ty {
                            merge(&mut out, vec![Alt { ty: Ty::Client(name.into(), base), ..alt }]);
                        }
                    }
                }
                if !out.is_empty() {
                    return Some(out);
                }
            }
            return Some(one(Ty::Client(name.into(), Text::default())));
        }
        if is_app_class(name) || is_router_class(name) {
            return Some(self.new_router(is_app_class(name), is_flask_class(name), line, args, given, env));
        }
        let (owner, last) = name.rsplit_once('.').unwrap_or(("", name));
        if matches!(owner, "httpx" | "requests" | "requests.api") && is_verb(last)
            || matches!(name, "websockets.connect" | "websockets.client.connect" | "websockets.asyncio.client.connect")
        {
            self.web_call(None, last, line, args, given, env);
            return None;
        }
        // Settings that are read by name
        let setting = match name {
            _ if self.n.world.files[env.file].lang.spec().settings.contains(&name) => true,
            "pydantic.Field" | "pydantic.fields.Field" | "dataclasses.field" => {
                let default = arg(args, given, "default", (!name.starts_with("data")).then_some(0));
                let factory = || args.iter().position(|a| a.name.as_deref() == Some("default_factory"));
                return Some(match (default, factory()) {
                    (Some((_, val)), _) => val.clone(),
                    (None, Some(i)) => given[i]
                        .iter()
                        .filter_map(|a| match &a.ty {
                            Ty::Class(c) => Some(Alt { ty: Ty::Object(*c), ..a.clone() }),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                });
            }
            "urllib.parse.urljoin" => {
                let (Some((a, x)), Some((b, y))) = (arg(args, given, "base", Some(0)), arg(args, given, "url", Some(1)))
                else {
                    return None;
                };
                let slash = known_text("/");
                return Some(join_texts(&join_texts(&self.texts(a, x, env), &slash), &self.texts(b, y, env)));
            }
            "httpx.URL" | "urllib.parse.quote" | "builtins.str" | "str" => {
                let (e, val) = arg(args, given, "url", Some(0))?;
                return Some(self.texts(e, val, env));
            }
            _ => false,
        };
        let (key, default) = (args.first()?, arg(args, given, "default", Some(1)));
        let (true, ExprKind::Text(key)) = (setting, &key.value.kind) else { return None };
        let default = default.and_then(|(_, val)| match val.first().map(|a| &a.ty) {
            Some(Ty::Text(t)) => t.as_known().filter(|t| !t.is_empty()),
            _ => None,
        });
        Some(self.setting(key, default, line, env))
    }

    /// The value of an environment variable
    pub(super) fn setting(&mut self, name: &str, default: Option<String>, line: Line, env: &Env<'a>) -> Val {
        let repo = self.n.world.files[env.file].repo;
        if env.emit && line > 0 {
            let (name, known_as) = (name.to_string(), name.to_string());
            self.reads.insert(Read { from: env.from, file: env.file, line, name, known_as, style: Style::Exact, through: Vec::new() });
        }
        one(Ty::Text(Text(vec![Piece::Unknown(Unknown { repo, name: name.to_string(), default })])))
    }

    // ---------- routes ----------

    fn known_parts(&self, e: &Expr, val: &Val, env: &Env<'a>) -> Vec<Text> {
        self.texts(e, val, env).into_iter().filter_map(|a| if let Ty::Text(t) = a.ty { Some(t) } else { None }).collect()
    }

    /// `@router.get("/ships")`
    pub(super) fn route(&mut self, decorator: &'a Expr, handler: SymId, env: &mut Env<'a>) {
        let ExprKind::Call(f, args) = &decorator.kind else { return };
        let ExprKind::Attr(..) = &f.kind else { return };
        if !env.emit || !last_name(f).is_some_and(is_route_maker) {
            return;
        }
        for alt in self.quiet(f, Role::Callee, env) {
            let Ty::Method(router, verb) = &alt.ty else { continue };
            let Ty::Router(site, _) = **router else { continue };
            if self.traffic.flask.contains(&site) && other_host(args) {
                continue;
            }
            let given: Vec<Val> = args.iter().map(|a| self.quiet(&a.value, Role::Use, env)).collect();
            let Some((e, val)) = arg(args, &given, "path", Some(0)).or_else(|| arg(args, &given, "rule", None)) else { continue };
            let mut paths = self.known_parts(e, val, env);
            if self.traffic.flask.contains(&site) {
                paths = paths.iter().map(flask_path).collect();
            }
            let methods = methods(verb, args);
            let route = RouteAt { methods, paths, handler, file: env.file, line: decorator.line };
            self.traffic.entries.push((site, Entry::Route(route)));
        }
    }

    pub(super) fn router_call(
        &mut self,
        site: Site,
        name: &str,
        line: Line,
        args: &'a [Arg],
        given: &[Val],
        env: &mut Env<'a>,
    ) {
        if !env.emit {
            return;
        }
        let file = env.file;
        let flask = self.traffic.flask.contains(&site);
        match name {
            "include_router" | "mount" if !flask => {
                let (child, prefix) = match name {
                    "mount" => (arg(args, given, "app", Some(1)), arg(args, given, "path", Some(0))),
                    _ => (arg(args, given, "router", Some(0)), arg(args, given, "prefix", None)),
                };
                let prefixes = prefix.map_or(vec![Text::default()], |(e, val)| self.known_parts(e, val, env));
                for alt in child.map(|(_, val)| val.clone()).unwrap_or_default() {
                    if let Ty::Router(child, _) = alt.ty {
                        let mount = Mount { child, prefixes: prefixes.clone(), replaces: false, file, line };
                        self.traffic.entries.push((site, Entry::Mount(mount)));
                    }
                }
            }
            // Flask: a prefix given here comes in the place of the blueprint's own.
            "register_blueprint" | "add_url_rule" if flask && other_host(args) => {}
            "register_blueprint" if flask => {
                let prefix = arg(args, given, "url_prefix", None);
                let prefixes = prefix.map_or(vec![Text::default()], |(e, val)| self.known_parts(e, val, env));
                for alt in arg(args, given, "blueprint", Some(0)).map(|(_, val)| val.clone()).unwrap_or_default() {
                    if let Ty::Router(child, false) = alt.ty {
                        let mount = Mount { child, prefixes: prefixes.clone(), replaces: prefix.is_some(), file, line };
                        self.traffic.entries.push((site, Entry::Mount(mount)));
                    }
                }
            }
            // Flask: `add_url_rule("/slips", view_func=list_slips)`, or a class of views with one
            // function for each HTTP method: `view_func=SlipView.as_view("slip")`
            "add_url_rule" if flask => {
                let Some((e, val)) = arg(args, given, "rule", Some(0)) else { return };
                let Some(at) = args.iter().position(|a| a.name.as_deref() == Some("view_func")).or((args.len() > 2 && args[2].name.is_none()).then_some(2)) else { return };
                let paths: Vec<Text> = self.known_parts(e, val, env).iter().map(flask_path).collect();
                if let ExprKind::Call(made, _) = &args[at].value.kind
                    && let ExprKind::Attr(class, name) = &made.kind
                    && name == "as_view"
                {
                    for alt in self.quiet(class, Role::Use, env) {
                        let Ty::Class(class) = alt.ty else { continue };
                        for verb in ["get", "post", "put", "patch", "delete"] {
                            let Some(handler) = self.find_member(class, verb).filter(|m| self.n.symbols[*m].kind == Kind::Method) else { continue };
                            let route = RouteAt { methods: vec![verb.to_uppercase()], paths: paths.clone(), handler, file, line };
                            self.traffic.entries.push((site, Entry::Route(route)));
                        }
                    }
                    return;
                }
                for alt in &given[at] {
                    if let Ty::Function(handler, _) = alt.ty {
                        let route = RouteAt { methods: methods(name, args), paths: paths.clone(), handler, file, line };
                        self.traffic.entries.push((site, Entry::Route(route)));
                    }
                }
            }
            "add_api_route" | "add_api_websocket_route" | "add_route" if !flask => {
                let (Some((e, val)), Some((_, handlers))) =
                    (arg(args, given, "path", Some(0)), arg(args, given, "endpoint", Some(1)))
                else {
                    return;
                };
                let paths = self.known_parts(e, val, env);
                for alt in handlers {
                    if let Ty::Function(handler, _) = alt.ty {
                        let methods = methods(name, args);
                        let route = RouteAt { methods, paths: paths.clone(), handler, file, line };
                        self.traffic.entries.push((site, Entry::Route(route)));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The HTTP methods of a route. Empty when they are not known.
fn methods(verb: &str, args: &[Arg]) -> Vec<String> {
    match verb {
        "websocket" | "add_api_websocket_route" => return vec!["WS".into()],
        "api_route" | "route" | "add_api_route" | "add_route" | "add_url_rule" => {}
        _ => return vec![verb.to_uppercase()],
    }
    let Some(list) = args.iter().find(|a| a.name.as_deref() == Some("methods")) else { return vec!["GET".into()] };
    let (ExprKind::List(all) | ExprKind::Tuple(all)) = &list.value.kind else { return Vec::new() };
    all.iter()
        .filter_map(|e| if let ExprKind::Text(t) = &e.kind { Some(t.to_uppercase()) } else { None })
        .collect()
}

/// Puts what a call gives in the place of the parameters of one function.
fn filled(text: &Text, function: SymId, bound: &HashMap<String, Vec<Text>>) -> Vec<Text> {
    text.fill(|piece| match piece {
        Piece::Param { function: f, name, .. } if *f == function => bound.get(name).cloned(),
        _ => None,
    })
}

/// The options of a settings class of pydantic that change the names of its settings: the
/// `env_prefix` of its `model_config` or its inner `class Config`, and whether case counts. None
/// when they are not plain in the code.
fn settings_options(c: &Class) -> Option<(String, Style)> {
    let (mut prefix, mut style) = (String::new(), Style::AnyCase);
    let mut option = |name: &str, value: &Expr| -> Option<()> {
        match name {
            "env_prefix" => match &value.kind {
                ExprKind::Text(text) => prefix = text.clone(),
                _ => return None,
            },
            // `True` and `False` are not told apart, so case counts either way: a setting written
            // in another case is not linked.
            "case_sensitive" => style = Style::Exact,
            "alias_generator" => return None,
            _ => {}
        }
        Some(())
    };
    for stmt in &c.body {
        match stmt {
            Stmt::Assign { targets, value, .. } if matches!(&targets[..], [Expr { kind: ExprKind::Name(n), .. }] if n == "model_config") => {
                match value.as_ref().map(|v| &v.kind) {
                    Some(ExprKind::Call(_, args)) => {
                        for a in args {
                            option(a.name.as_deref()?, &a.value)?;
                        }
                    }
                    Some(ExprKind::Dict(pairs)) => {
                        for (key, value) in pairs {
                            let Some(Expr { kind: ExprKind::Text(key), .. }) = key else { return None };
                            option(key, value)?;
                        }
                    }
                    _ => return None,
                }
            }
            Stmt::Class(inner) if inner.name == "Config" => {
                for stmt in &inner.body {
                    if let Stmt::Assign { targets, value: Some(value), .. } = stmt
                        && let [Expr { kind: ExprKind::Name(n), .. }] = &targets[..]
                    {
                        option(n, value)?;
                    }
                }
            }
            _ => {}
        }
    }
    Some((prefix, style))
}

/// The dotted name of an expression, as `os.Getenv` or `process.env`
fn dotted(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Attr(base, n) => Some(format!("{}.{n}", dotted(base)?)),
        // `System.getenv()`, which gives all the settings
        ExprKind::Call(f, args) if args.is_empty() => Some(format!("{}()", dotted(f)?)),
        _ => None,
    }
}

/// A value that is something of the code's own: a class, a function, an object or a module
pub(super) fn is_ours(val: &Val) -> bool {
    fn ours(ty: &Ty) -> bool {
        match ty {
            Ty::Object(_) | Ty::Class(_) | Ty::Function(..) | Ty::Module(_) | Ty::Dir(..) | Ty::Super(..) => true,
            Ty::Method(inner, _) => ours(inner),
            _ => false,
        }
    }
    val.iter().any(|a| ours(&a.ty))
}

/// .NET: the full name of a setting in a section, as `Ships:Port`
pub(super) fn section(prefix: &str, key: &str) -> String {
    if prefix.is_empty() { key.to_string() } else { format!("{prefix}:{key}") }
}

/// .NET: an outside object of a type that reads settings is a section of settings: all of them
pub(super) fn as_settings(val: Val, types: &[&str]) -> Val {
    if types.is_empty() {
        return val;
    }
    let reads = |name: &str| types.contains(&name.rsplit('.').next().unwrap_or(name));
    val.into_iter()
        .map(|alt| match &alt.ty {
            Ty::Outside(name) if reads(name) => Alt { ty: Ty::Settings(String::new()), ..alt },
            _ => alt,
        })
        .collect()
}

/// The names of the settings in a text as `${ships.port:80}/${ships.name}`: before a default
fn placeholder_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        let after = &rest[at + 2..];
        let end = after.find([':', '}']).unwrap_or(after.len());
        let name = after[..end].trim();
        if !name.is_empty() && !name.contains("${") {
            out.push(name.to_string());
        }
        rest = &after[end..];
    }
    out
}

/// `@ConfigurationProperties(prefix = "ships")` or `@ConfigurationProperties("ships")`: the name
/// of the annotation and its prefix
fn settings_prefix<'e>(decorator: &'e Expr, list: &[&str]) -> Option<(&'e Expr, String)> {
    let ExprKind::Other(parts) = &decorator.kind else { return None };
    let (name @ Expr { kind: ExprKind::Name(annotation), .. }, rest) = parts.split_first()? else { return None };
    if !list.contains(&annotation.as_str()) {
        return None;
    }
    let prefix = match rest.first().map(|e| &e.kind) {
        None => String::new(),
        Some(ExprKind::Text(prefix)) => prefix.clone(),
        Some(ExprKind::Dict(items)) => items.iter().find_map(|(key, value)| match (key.as_ref().map(|k| &k.kind), &value.kind) {
            (Some(ExprKind::Text(k)), ExprKind::Text(v)) if k == "prefix" || k == "value" => Some(v.clone()),
            _ => None,
        })?,
        Some(_) => return None,
    };
    Some((name, prefix))
}

/// `Field(alias="...")`: a field that names its own setting
fn names_itself(value: &Expr) -> bool {
    let ExprKind::Call(_, args) = &value.kind else { return false };
    args.iter().any(|a| matches!(a.name.as_deref(), Some("alias" | "validation_alias" | "env")))
}
