//! Links the code that reads a setting to each place that sets it.
//!
//! A setting is found by its name, but never by its name alone, because two programs can each read
//! a `PORT`. The place must set it for the code that reads it:
//!
//! - a setting of no service, as a line of a `.env` file, counts for the code in the file's folder
//!   and the folders below it, in the same repository;
//! - a setting of a service, as one of Docker Compose, counts for the code that the service is
//!   built from, in any repository, and so do the settings of the files the service reads.
//!
//! These rules depend on what a file says, never on its format, so a new format needs none of
//! its own.
//!
//! The map keeps the name and the line of each setting, never its value, which may be a password.

use crate::facts::Line;
use crate::format::{Operation, Setting};
use crate::map::{Link, LinkKind, MapFile, MapSymbol};
use crate::names::{Kind, Names, Step, SymId};
use crate::world::{ConfigFile, FileId, RepoId};
use std::collections::BTreeSet;
use crate::fast::{HashMap, HashSet};

/// Code that reads a setting by its name
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Read {
    pub from: SymId,
    pub file: FileId,
    pub line: Line,
    pub name: String,
    /// The name the code knows it by: the setting's own, or the field of a settings class, as
    /// `beacon_url` for `BEACON_URL`
    pub known_as: String,
    /// How the name is matched with the names that files give
    pub style: Style,
    /// When the code gives the name to a function that reads the setting, as
    /// `must_env("PORT")`: where each function in between reads it, outermost first
    pub through: Vec<(FileId, Line)>,
}

/// How code finds a setting by its name. Each way is the one of the library that reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Style {
    /// The very same name, as `os.getenv("PORT")` needs
    #[default]
    Exact,
    /// The same name in any case, as the settings classes of pydantic read it
    AnyCase,
    /// .NET: any case, and `Ships__Port` is `Ships:Port`
    Sections,
    /// Spring: any case, and `ships.max-load`, `ships.maxLoad` and `SHIPS_MAXLOAD` are one name
    Relaxed,
}

impl Style {
    /// Whether code that reads `read` in this way gets the setting `given`
    pub fn same(self, read: &str, given: &str) -> bool {
        match self {
            Style::Exact => read == given,
            Style::AnyCase => read.eq_ignore_ascii_case(given),
            Style::Sections => read.replace("__", ":").eq_ignore_ascii_case(&given.replace("__", ":")),
            Style::Relaxed => relaxed(read) == relaxed(given),
        }
    }
}

/// A name as Spring compares it: `SHIPS_MAX-LOAD` and `ships.maxLoad` are both `ships.maxload`
fn relaxed(name: &str) -> String {
    name.chars().filter(|c| *c != '-').map(|c| if c == '_' { '.' } else { c.to_ascii_lowercase() }).collect()
}

/// The key under which names that some style may find the same are kept together
fn loose(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().filter(|c| *c != '-') {
        let c = if matches!(c, '_' | ':') { '.' } else { c.to_ascii_lowercase() };
        if !(c == '.' && out.ends_with('.')) {
            out.push(c);
        }
    }
    out
}

/// An address that a setting gives to code, as `http://signal-api:8000`
#[derive(Debug, Clone)]
pub struct Address {
    pub value: String,
    /// Where the setting is given, and why that counts for the code
    pub why: Vec<Step>,
    /// The repository whose code runs as the service that the address names, as a service of
    /// the same Compose file, with the steps that show it
    pub service: Option<(RepoId, Vec<Step>)>,
}

/// The addresses that settings give, by the repository of the code that reads them and the name
/// it knows them by, in lower case
pub type Addresses = HashMap<(RepoId, String), Vec<Address>>;

/// The settings that a file sets for code, by the repository of the code and the name it knows them
/// by, in lower case
pub type Set = HashSet<(RepoId, String)>;

#[derive(Default)]
pub struct Followed {
    /// The config files, which come after the files of the code
    pub files: Vec<MapFile>,
    /// Their services and settings, which come after the symbols of the code
    pub symbols: Vec<MapSymbol>,
    pub links: Vec<Link>,
    pub addresses: Addresses,
    pub set: Set,
    /// The operations of contracts, which `web.rs` links routes and web calls to
    pub operations: Vec<OperationAt>,
    /// The types and the sets of calls of contracts, which `rpc.rs` links the code to
    pub shapes: Vec<ShapeAt>,
    /// The documents that ask for fields of a contract, which `graphql.rs` links to it
    pub asks: Vec<AskAt>,
    /// The symbol of each service, by the number of its config file and its name
    pub services: HashMap<(usize, String), SymId>,
    /// The symbol of each setting, by the number of its config file and its place there
    pub setting_of: Vec<Vec<SymId>>,
    /// The places where code of a service can read a setting that the service is given, by the
    /// symbols of the two
    pub read_by: HashMap<(SymId, SymId), BTreeSet<(FileId, Line)>>,
}

/// An operation of a contract, and where it is in the map
pub struct OperationAt {
    pub symbol: SymId,
    /// The contract's file in the map
    pub file: FileId,
    pub repo: RepoId,
    pub operation: Operation,
}

/// A type or a set of calls of a contract, and where it is in the map
pub struct ShapeAt {
    pub symbol: SymId,
    /// The contract's file in the map
    pub file: FileId,
    /// The number of the contract among the config files
    pub config: usize,
    pub shape: crate::format::Shape,
    /// The symbol of each field, in the order of the shape
    pub fields: Vec<SymId>,
}

/// A document that asks for fields of a contract, and where it is in the map
pub struct AskAt {
    pub symbol: SymId,
    /// The document's file in the map
    pub file: FileId,
    /// The number of its file among the config files
    pub config: usize,
    pub ask: crate::format::Ask,
}

/// A setting given to some code, and how that is known
struct Given {
    symbol: SymId,
    /// The service that gives it to its code. None for a setting of no service.
    service: Option<SymId>,
    /// The name as the config file writes it
    name: String,
    /// The folder of the code it counts for
    under: Vec<Folder>,
    /// The steps after the read: where the setting is set, and why that counts for the code
    why: Vec<Step>,
    /// Its value. It is only used for an address, never kept.
    value: Option<String>,
    /// The Compose file through which it reaches the code, whose services an address may name
    compose: Option<usize>,
}

/// A folder: its repository and its path there, empty for the whole repository
type Folder = (RepoId, String);

/// The folder of a program and the folders of the projects it is built with: a setting given to
/// a .NET or Java program counts for the code of the projects that its project refers to, as a
/// library that reads its connection string.
fn with_libraries(n: &Names, folder: Folder) -> Vec<Folder> {
    let projects = &n.world.repos[folder.0].build_projects;
    let mut out = vec![folder];
    let mut at = 0;
    while at < out.len() {
        let dir = out[at].1.clone();
        for project in projects.iter().filter(|p| p.dir == dir) {
            for next in &project.refers_to {
                if !out.iter().any(|f| &f.1 == next) {
                    out.push((out[0].0, next.clone()));
                }
            }
        }
        at += 1;
    }
    out
}

/// The images that a file builds, as a Compose service with both `image:` and `build:`, by their
/// name: each with the code it is built from, and the steps that show it
fn images(configs: &[ConfigFile], files: usize) -> HashMap<String, Vec<(Folder, Vec<Step>)>> {
    let mut out: HashMap<String, Vec<(Folder, Vec<Step>)>> = HashMap::default();
    for (at, config) in configs.iter().enumerate() {
        for service in &config.config.services {
            let (Some((image, line)), Some(build)) = (&service.image, &service.build) else { continue };
            let Some(home) = build.found.clone() else { continue };
            let file = files + at;
            let named = Step { file, line: *line, what: "this service builds the image" };
            let built = Step { file, line: build.line, what: "the service is built from this code" };
            out.entry(image_name(image)).or_default().push((home, vec![named, built]));
        }
    }
    out.retain(|name, _| !name.is_empty());
    out
}

/// The code an image is built from, when every file that builds it builds it from the same code
fn one_home(all: &[(Folder, Vec<Step>)]) -> Option<(Folder, Vec<Step>)> {
    let (home, steps) = all.first()?;
    all.iter().all(|(other, _)| other == home).then(|| (home.clone(), steps.clone()))
}

/// The name of an image without its tag or digest, and without Docker Hub's own registry, as
/// `harbor/signal-api` for `docker.io/harbor/signal-api:1.4`. Empty for a name that a variable
/// makes, which is not known.
pub fn image_name(image: &str) -> String {
    if image.contains(['$', '{']) {
        return String::new();
    }
    let image = image.split('@').next().unwrap_or(image);
    let image = match image.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => name,
        _ => image,
    };
    let image = ["docker.io/library/", "docker.io/", "index.docker.io/library/", "index.docker.io/"]
        .iter()
        .find_map(|registry| image.strip_prefix(registry))
        .unwrap_or(image);
    image.to_lowercase()
}

/// Whether the code at `path` of `repo` is in the folder or a folder below it
pub fn is_under(repo: RepoId, path: &str, folder: &Folder) -> bool {
    repo == folder.0 && (folder.1.is_empty() || path.strip_prefix(folder.1.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

/// The service of a Compose file that an address names by its host, as `signal-api` in
/// `http://signal-api:8000`, and the repository it is built from
fn named_service(n: &Names, config: usize, file: FileId, address: &str) -> Option<(RepoId, Vec<Step>)> {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split('/').next()?.rsplit('@').next()?.split(':').next()?;
    let service = n.world.configs[config].config.services.iter().find(|s| s.name == host)?;
    let build = service.build.as_ref()?;
    let (repo, _) = build.found.as_ref()?;
    let named = Step { file, line: service.line, what: "the address names this service" };
    let built = Step { file, line: build.line, what: "the service is built from this code" };
    Some((*repo, vec![named, built]))
}

/// `files` and `symbols` say where the files and symbols of the config files start in the map.
pub fn follow(n: &Names, reads: &BTreeSet<Read>, files: usize, symbols: usize) -> Followed {
    let configs = &n.world.configs;
    let mut out = Followed::default();
    // The symbols: each service, each setting, inside its service when it has one, and each
    // operation of a contract
    let mut setting_of: Vec<Vec<SymId>> = Vec::new();
    for (at, config) in configs.iter().enumerate() {
        let file = files + at;
        out.files.push(MapFile { repo: config.repo, path: config.path.clone(), is_test: false, has_errors: false, part: false, kind: config.format.spec().name });
        let mut services = HashMap::default();
        for service in &config.config.services {
            services.insert(service.name.as_str(), symbols + out.symbols.len());
            out.services.insert((at, service.name.clone()), symbols + out.symbols.len());
            let (line, qual) = (service.line, service.name.clone());
            out.symbols.push(MapSymbol { file, qual, kind: Kind::Service, line, end: line, parent: None, part_of: None, test: false });
        }
        let mut settings = Vec::new();
        for s in &config.config.settings {
            let parent = s.service.as_deref().and_then(|name| services.get(name).copied());
            let qual = match (&s.service, &s.group) {
                (Some(owner), _) | (None, Some(owner)) => format!("{owner}.{}", s.name),
                (None, None) => s.name.clone(),
            };
            settings.push(symbols + out.symbols.len());
            out.symbols.push(MapSymbol { file, qual, kind: Kind::Setting, line: s.line, end: s.line, parent, part_of: None, test: false });
        }
        setting_of.push(settings);
        for operation in &config.config.operations {
            let symbol = symbols + out.symbols.len();
            let (qual, line) = (format!("{} {}", operation.method, operation.path), operation.line);
            out.symbols.push(MapSymbol { file, qual, kind: Kind::Operation, line, end: line, parent: None, part_of: None, test: false });
            out.operations.push(OperationAt { symbol, file, repo: config.repo, operation: operation.clone() });
        }
        // Each type of a contract, with its fields inside it. The fields of a set of calls are operations.
        for shape in &config.config.shapes {
            let symbol = symbols + out.symbols.len();
            out.symbols.push(MapSymbol { file, qual: shape.name.clone(), kind: Kind::Class, line: shape.line, end: shape.line, parent: None, part_of: None, test: false });
            let kind = if shape.calls { Kind::Operation } else { Kind::Variable };
            let mut fields = Vec::new();
            for field in &shape.fields {
                fields.push(symbols + out.symbols.len());
                let qual = format!("{}.{}", shape.name, field.name);
                out.symbols.push(MapSymbol { file, qual, kind, line: field.line, end: field.line, parent: Some(symbol), part_of: None, test: false });
            }
            out.shapes.push(ShapeAt { symbol, file, config: at, shape: shape.clone(), fields });
        }
        for ask in &config.config.asks {
            let symbol = symbols + out.symbols.len();
            out.symbols.push(MapSymbol { file, qual: ask.name.clone(), kind: Kind::Operation, line: ask.line, end: ask.line, parent: None, part_of: None, test: false });
            out.asks.push(AskAt { symbol, file, config: at, ask: ask.clone() });
        }
    }
    // The files of each repository, by their path there, as Compose's `env_file` names them
    let file_at: HashMap<(RepoId, &str), usize> = configs.iter().enumerate().map(|(i, c)| ((c.repo, c.path.as_str()), i)).collect();
    // For each repository, the settings it may be given, by name
    let mut given: HashMap<(RepoId, String), Vec<Given>> = HashMap::default();
    let mut give = |repo: RepoId, under: Folder, s: &Setting, symbol: SymId, why: Vec<Step>, compose: Option<usize>, service: Option<SymId>| {
        let (name, value, under) = (s.name.clone(), s.value.clone(), with_libraries(n, under));
        given.entry((repo, loose(&s.name))).or_default().push(Given { symbol, service, name, under, why, value, compose });
    };
    let images = images(configs, files);
    // The settings of each group, as a ConfigMap, by the repository and the name of the group
    let mut groups: HashMap<(RepoId, &str), Vec<(usize, usize)>> = HashMap::default();
    for (at, config) in configs.iter().enumerate() {
        for (i, s) in config.config.settings.iter().enumerate() {
            if let Some(group) = s.group.as_deref() {
                groups.entry((config.repo, group)).or_default().push((at, i));
            }
        }
    }
    for (at, config) in configs.iter().enumerate() {
        let file = files + at;
        let set = |s: &Setting| Step { file, line: s.line, what: "the setting is given here" };
        // A setting of no service and no group counts for the code in the file's folder and below it.
        let free = |s: &&Setting| s.service.is_none() && s.group.is_none();
        for (s, &symbol) in config.config.settings.iter().zip(&setting_of[at]).filter(|(s, _)| free(s)) {
            let folder = (config.repo, (config.format.spec().home)(&config.path).to_string());
            give(config.repo, folder, s, symbol, vec![set(s)], None, None);
        }
        // A setting of a service counts for the code that the service is built from, and so do
        // the settings of the files that the service reads.
        // A service that only runs an image runs the code that another file builds that image from.
        for service in &config.config.services {
            let owner = out.services.get(&(at, service.name.clone())).copied();
            let (home, built, compose) = match (&service.build, &service.image) {
                (Some(build), _) => {
                    let Some(home) = build.found.clone() else { continue };
                    (home, vec![Step { file, line: build.line, what: "the service is built from this code" }], Some(at))
                }
                (None, Some((image, line))) => {
                    let Some((home, steps)) = images.get(&image_name(image)).and_then(|all| one_home(all)) else { continue };
                    let runs = Step { file, line: *line, what: "the service runs this image" };
                    (home, std::iter::once(runs).chain(steps).collect(), None)
                }
                (None, None) => continue,
            };
            for (s, &symbol) in config.config.settings.iter().zip(&setting_of[at]) {
                if s.service.as_deref() == Some(service.name.as_str()) {
                    give(home.0, home.clone(), s, symbol, [vec![set(s)], built.clone()].concat(), compose, owner);
                }
            }
            for (group, line) in &service.takes {
                let takes = Step { file, line: *line, what: "the service takes all the settings of this group" };
                for &(other, i) in groups.get(&(config.repo, group.as_str())).map(Vec::as_slice).unwrap_or_default() {
                    let s = &configs[other].config.settings[i];
                    let set = Step { file: files + other, line: s.line, what: "the setting is given here" };
                    give(home.0, home.clone(), s, setting_of[other][i], [vec![set, takes.clone()], built.clone()].concat(), None, owner);
                }
            }
            for env_file in &service.env_files {
                let Some(&other) = env_file.found.as_ref().and_then(|(r, p)| file_at.get(&(*r, p.as_str()))) else { continue };
                let named = Step { file, line: env_file.line, what: "the service reads this file of settings" };
                for (s, &symbol) in configs[other].config.settings.iter().zip(&setting_of[other]).filter(|(s, _)| s.service.is_none()) {
                    let set = Step { file: files + other, line: s.line, what: "the setting is given here" };
                    give(home.0, home.clone(), s, symbol, [vec![set, named.clone()], built.clone()].concat(), compose, owner);
                }
            }
        }
    }
    for read in reads {
        let code = &n.world.files[read.file];
        let Some(all) = given.get(&(code.repo, loose(&read.name))) else { continue };
        for g in all {
            if !read.style.same(&read.name, &g.name) {
                continue;
            }
            if !g.under.iter().any(|folder| is_under(code.repo, &code.path, folder)) {
                continue;
            }
            let mut proof = vec![Step { file: read.file, line: read.line, what: "used here" }];
            let inside = |&(file, line): &(FileId, Line)| Step { file, line, what: "the function reads the setting it is given here" };
            proof.extend(read.through.iter().map(inside));
            proof.extend(g.why.iter().cloned());
            out.links.push(Link { from: read.from, to: g.symbol, kind: LinkKind::Setting, line: read.line, likely: false, proof });
            // A test sets up what it needs by itself, so it says nothing about the service.
            if let Some(service) = g.service.filter(|_| !code.is_test && !n.in_test_function(read.from)) {
                out.read_by.entry((service, g.symbol)).or_default().insert((read.file, read.line));
            }
            out.set.insert((code.repo, read.known_as.to_lowercase()));
            if let Some(value) = g.value.as_ref().filter(|v| v.contains("://")) {
                let service = g.compose.and_then(|c| named_service(n, c, files + c, value));
                let address = Address { value: value.clone(), why: g.why.clone(), service };
                out.addresses.entry((code.repo, read.known_as.to_lowercase())).or_default().push(address);
            }
        }
    }
    out.setting_of = setting_of;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_style_finds_its_own_names() {
        let finds = [
            (Style::Exact, "PORT", "PORT"),
            (Style::AnyCase, "port", "PORT"),
            (Style::Sections, "Ships:Port", "SHIPS__PORT"),
            (Style::Sections, "Ships:Port", "ships:port"),
            (Style::Relaxed, "ships.maxLoad", "SHIPS_MAXLOAD"),
            (Style::Relaxed, "ships.maxLoad", "ships.max-load"),
        ];
        for (style, read, given) in finds {
            assert!(style.same(read, given), "{style:?} {read} {given}");
            assert_eq!(loose(read), loose(given), "{read} {given}");
        }
        let misses = [
            (Style::Exact, "PORT", "port"),
            (Style::AnyCase, "Ships:Port", "SHIPS__PORT"),
            (Style::Sections, "Ships:Port", "SHIPS_PORT"),
            (Style::Relaxed, "ships.maxLoad", "SHIPS_MAX_LOAD"),
        ];
        for (style, read, given) in misses {
            assert!(!style.same(read, given), "{style:?} {read} {given}");
        }
    }
}
