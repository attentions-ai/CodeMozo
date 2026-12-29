//! Which service of a Docker Compose file uses which, and what each service is.
//!
//! A service uses another one when a setting gives it the other's address, as
//! `BELL_ADDR: bell:7070`, or when it waits for the other to start. Where code of the service reads
//! that setting, its place is kept as well, which proves the use.
//!
//! These uses are no links of the code: they say how a system is built, not what a change breaks.
//! So the map keeps them apart, and the answers about the code never hold them.
//!
//! The value of a setting may hold a password. It is only looked at here, and never kept.

use crate::facts::Line;
use crate::fast::{HashMap, HashSet};
use crate::format::compose::open_port;
use crate::format::gateway::is_gateway;
use crate::format::{Command, Format, Place, Service, Setting};
use crate::names::{Names, SymId};
use crate::settings::{Followed, image_name, is_under};
use crate::world::{ConfigFile, FileId, RepoId, World};
use std::cell::LazyCell;
use std::collections::{BTreeMap, HashMap as StdMap};

/// What a service is
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceFact {
    pub symbol: SymId,
    /// The name of its image without a tag, as `harbor/bell`. Empty when the file gives none.
    pub image: String,
    /// The image that its own Dockerfile starts from, in the same way
    pub base: String,
    /// The folder of the code that it is built from
    pub home: Option<(RepoId, String)>,
    /// The Dockerfile that it is built with, by its repository and its path there, and the stage of
    /// it, which is empty for the last one
    pub recipe: Option<(RepoId, String, String)>,
    /// Another service waits until it has done its work and ended
    pub runs_once: bool,
    /// The port that other computers can reach it by. Empty when it has one, but the number is not known.
    pub port: Option<String>,
    /// A service of another file is made from it
    pub is_part: bool,
}

/// One service uses another
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceUse {
    pub from: SymId,
    pub to: SymId,
    /// The line that says so: of the setting, or of `depends_on`
    pub place: (FileId, Line),
    /// The setting that holds the address, or `command` or `entrypoint` when that holds it. None when
    /// it only waits for the other to start.
    pub setting: Option<String>,
    /// Where code of the service reads that setting
    pub read_at: Option<(FileId, Line)>,
}

/// How often a variable may stand for another one
const MOST_ROUNDS: usize = 6;

/// The longest text that variables are filled into, and that they may make. A few of them can name
/// each other into any size. No address is that long.
const LONGEST: usize = 4_000;

/// The text with the variables of Compose filled in: `$X`, `${X}` and `${X:-other}`. One without a
/// value stays as it is written.
pub fn filled(text: &str, given: &StdMap<String, String>) -> String {
    let mut out = text.to_string();
    for _ in 0..MOST_ROUNDS {
        match once(&out, given) {
            Some(next) if next != out => out = next,
            _ => break,
        }
    }
    out
}

/// None when the text is too long, or gets too long
fn once(text: &str, given: &StdMap<String, String>) -> Option<String> {
    if text.len() > LONGEST {
        return None;
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // The end of `${X:-${Y}}` is the bracket that closes the first one.
        let mut deep = 0usize;
        let close = after.starts_with('{').then(|| {
            after.char_indices().find_map(|(i, c)| {
                deep = if c == '{' { deep + 1 } else if c == '}' { deep - 1 } else { deep };
                (deep == 0).then_some(i)
            })
        });
        let (inner, taken) = match close {
            Some(Some(end)) => (&after[1..end], end + 1),
            Some(None) => ("", 0),
            None => {
                let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(after.len());
                (&after[..end], end)
            }
        };
        let cut = inner.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(inner.len());
        let (name, or) = inner.split_at(cut);
        let or = or.strip_prefix(":-").or_else(|| or.strip_prefix('-'));
        match given.get(name).filter(|v| !v.is_empty()).map(String::as_str).or(or) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[at..at + 1 + taken]),
        }
        if out.len() > LONGEST {
            return None;
        }
        rest = &after[taken..];
    }
    Some(out + rest)
}

/// The hosts that the value of a setting names: `bell` in `http://bell/ring`, `sam:pw@bell`,
/// `bell:7070` and `Server=bell;Port=1`. A word alone, as `bell`, may be anything, so it only counts
/// when the name of the setting says that it holds an address.
pub fn named_hosts<'a>(setting: &str, value: &'a str) -> Vec<&'a str> {
    let setting = setting.to_ascii_uppercase();
    let words: Vec<&str> = setting.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    // These name who may call the service, and not whom it calls.
    let callers = words.iter().any(|w| matches!(*w, "ALLOWED" | "ALLOW" | "CORS" | "ORIGIN" | "ORIGINS"));
    // `BELL_IMAGE: redis:7` is an image and its tag, and `IMAGE_BELL_HOST` is a host.
    if callers || matches!(words.last(), Some(&("IMAGE" | "TAG" | "VERSION"))) {
        return Vec::new();
    }
    // `PGHOST` holds a host, and `GHOST_THEME` does not.
    let ends = |w: &str| ["HOST", "HOSTNAME", "ADDR", "ADDRESS", "URL", "URI", "SERVER", "ENDPOINT"].iter().any(|e| w.trim_end_matches('S').ends_with(e.trim_end_matches('S')));
    let holds = words.iter().any(|w| *w != "GHOST" && ends(w));
    let mut out = Vec::new();
    let words = value.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\''));
    // `s3://ropes?endpoint=http://bell:8333` holds an address in its question.
    let inside = |word: &'a str| word.split_once('?').into_iter().flat_map(|(_, q)| q.split('&')).filter(|part| part.contains("://"));
    for word in words.flat_map(|word| std::iter::once(word).chain(inside(word))) {
        let (mut rest, mut sure) = match (word.split_once("://"), word.split_once('=')) {
            (Some((_, rest)), _) => (rest, true),
            (None, Some((key, rest))) if matches!(key.to_ascii_lowercase().as_str(), "server" | "host" | "source" | "addr" | "address") => (rest, true),
            // `User=sam` says that it is something else, and `--rpc-host=bell:7070` has a port.
            (None, Some((_, rest))) => (rest, false),
            (None, None) => (word, holds),
        };
        rest = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
        if let Some((user, after)) = rest.rsplit_once('@') {
            // `ops@mail` is a mail address, and `sam:pw@bell` is none.
            sure |= user.contains(':');
            rest = after;
        }
        // Go writes `tcp(tide-db:3306)`.
        if let Some((_, inner)) = rest.split_once('(') {
            rest = inner.trim_end_matches(')');
        }
        let (host, port) = rest.split_once(':').unwrap_or((rest, ""));
        sure |= !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
        if sure && !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            out.push(host);
        }
    }
    out
}

/// The text without the variables that have no value: `sam:$@bell` for `sam:${PW:?missing}@bell`.
/// What is inside the brackets is no part of an address.
fn without_variables(text: &str) -> String {
    let mut out = String::new();
    let mut deep = 0usize;
    let mut before = ' ';
    for c in text.chars() {
        match c {
            '{' if before == '$' || deep > 0 => deep += 1,
            '}' if deep > 0 => deep -= 1,
            _ if deep == 0 => out.push(c),
            _ => {}
        }
        before = c;
    }
    out
}

/// The paths that the main file of an override file can have: Docker reads `compose.override.yaml`
/// together with the `compose.yaml` beside it. None for a file that is no override.
pub fn main_files(path: &str) -> Option<[String; 2]> {
    let start = ["yml", "yaml"].iter().find_map(|end| path.strip_suffix(&format!(".override.{end}")))?;
    let name = start.rsplit('/').next().unwrap_or(start);
    matches!(name, "compose" | "docker-compose").then(|| ["yml", "yaml"].map(|end| format!("{start}.{end}")))
}

/// Every service of every Compose file, and which one uses which. `files` says where the config
/// files start in the map.
pub fn follow(n: &Names, settings: &Followed, files: usize) -> (Vec<ServiceFact>, Vec<ServiceUse>) {
    let configs = &n.world.configs;
    let at_path: Places = configs.iter().enumerate().map(|(i, c)| ((c.repo, c.path.as_str()), i)).collect();
    let mut override_of: HashMap<usize, usize> = HashMap::default();
    for (over, config) in configs.iter().enumerate().filter(|(_, c)| c.format == Format::Compose) {
        let main = main_files(&config.path).into_iter().flatten().find_map(|path| at_path.get(&(config.repo, path.as_str())).copied());
        override_of.extend(main.map(|main| (main, over)));
    }
    // Every folder that holds code which is no test
    let folders = LazyCell::new(|| -> HashSet<(RepoId, &str)> {
        let code = n.world.files.iter().filter(|f| !f.is_test);
        code.flat_map(|f| f.path.match_indices('/').map(|(end, _)| (f.repo, &f.path[..end]))).collect()
    });
    let mut facts: BTreeMap<SymId, ServiceFact> = BTreeMap::new();
    let mut uses: BTreeMap<(SymId, SymId, Option<String>), ServiceUse> = BTreeMap::new();
    let mut is_part: HashSet<SymId> = HashSet::default();
    for (at, config) in configs.iter().enumerate().filter(|(_, c)| c.format == Format::Compose) {
        let folder = config.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        // Docker reads a main file and the override file beside it as one, so each can name the
        // services of the other.
        let main = main_files(&config.path).into_iter().flatten().find_map(|path| at_path.get(&(config.repo, path.as_str())).copied());
        let over = override_of.get(&at).copied();
        let symbol = |name: &str| [Some(at), main, over].into_iter().flatten().find_map(|file| settings.services.get(&(file, name.to_string())).copied());
        // Compose fills in the variables of the file from the `.env` beside it.
        let beside = env_file(&at_path, config.repo, folder, ".env");
        let given: StdMap<String, String> = beside.map_or_else(StdMap::new, |env| {
            configs[env].config.settings.iter().filter_map(|s| Some((s.name.clone(), s.value.clone()?))).collect()
        });
        let services = &config.config.services;
        let made: Vec<Vec<(usize, &Service)>> = services.iter().map(|service| made_from(configs, &at_path, at, service)).collect();
        let once: HashSet<&str> = made.iter().flat_map(|made| kept(made, "depends_on")).flat_map(|(_, s)| &s.waits_for).filter(|w| w.until_done).map(|w| w.service.as_str()).collect();
        // The folder whose code each service runs
        let homes: Vec<Option<(RepoId, String)>> = made.iter().map(|made| {
            let named = dockerfile_by_variable(n.world, &at_path, made, &given).and_then(|(repo, path)| Some((repo, path.rsplit_once('/')?.0.to_string())));
            named.or_else(|| made.iter().find_map(|(_, s)| s.build.as_ref())?.found.clone())
        }).collect();
        // What each build is given. When many programs are built from one folder, it says which one.
        let args: Vec<Vec<String>> = made.iter().map(|made| {
            let built = made.iter().find(|(_, s)| s.build.is_some());
            built.map_or_else(Vec::new, |(_, s)| s.args.iter().map(|value| filled(value, &given)).collect())
        }).collect();
        for (((service, made), home), arg) in services.iter().zip(&made).zip(&homes).zip(&args) {
            let Some(from) = symbol(&service.name) else { continue };
            // The folders of its program, as `tools/desk` for `APP: desk`. When no argument names
            // one, and another service gives the same build something else, its code is not known.
            let inside = |value: &String| {
                let (repo, home) = home.as_ref()?;
                let folder = (*repo, crate::world::clean(&format!("{home}/{value}")));
                (is_under(*repo, &folder.1, &(*repo, home.clone())) && folders.contains(&(*repo, folder.1.as_str()))).then_some(folder)
            };
            let program: Vec<(RepoId, String)> = arg.iter().filter_map(inside).collect();
            let unknown = program.is_empty() && homes.iter().zip(&args).any(|(other, given)| other == home && given != arg);
            is_part.extend(made.iter().filter(|(file, _)| *file != at).filter_map(|(file, s)| settings.services.get(&(*file, s.name.clone())).copied()));
            // What a service does not say itself comes from the one that it is made from.
            let image = made.iter().find_map(|(_, s)| s.image.as_ref()).map(|(image, _)| image_name(&filled(image, &given))).unwrap_or_default();
            let built = made.iter().map(|(_, s)| *s).find(|s| s.build.is_some());
            let by_variable = dockerfile_by_variable(n.world, &at_path, made, &given);
            let made_by = by_variable.as_ref().or(built.and_then(|s| s.dockerfile.as_ref()?.found.as_ref()));
            let target = built.and_then(|s| s.target.as_deref());
            // A name that is there twice is one symbol, and the last one counts, as in Compose.
            facts.insert(from, ServiceFact {
                symbol: from,
                image,
                base: made_by.and_then(|place| base_of(n.world.bases.get(place)?, target)).map(image_name).unwrap_or_default(),
                home: home.clone(),
                recipe: made_by.map(|(repo, path)| (*repo, path.clone(), target.unwrap_or_default().to_string())),
                runs_once: once.contains(service.name.as_str()),
                port: kept(made, "ports").iter().flat_map(|(_, s)| &s.ports).find_map(|p| open_port(&filled(p, &given)).map(number_of)),
                is_part: false,
            });
            // Its own settings, and those of the files that it reads
            let own = made.iter().flat_map(|(file, s)| {
                configs[*file].config.settings.iter().enumerate().filter(|(_, set)| set.service.as_deref() == Some(s.name.as_str())).map(move |(i, set)| (*file, i, set))
            });
            let read = kept(made, "env_file").iter().flat_map(|(file, s)| s.env_files.iter().rev().map(move |env| (*file, env))).filter_map(|(file, env)| match &env.found {
                Some((repo, path)) => at_path.get(&(*repo, path.as_str())).copied(),
                None => env_file(&at_path, configs[file].repo, configs[file].path.rsplit_once('/').map_or("", |(folder, _)| folder), &filled(&env.path, &given)),
            });
            let read = read.flat_map(|other| configs[other].config.settings.iter().enumerate().rev().filter(|(_, s)| s.service.is_none()).map(move |(i, s)| (other, i, s)));
            // What the override file sets anew no longer counts here.
            let anew = over.into_iter().flat_map(|over| &configs[over].config.settings).filter(|s| s.service.as_deref() == Some(service.name.as_str()));
            let mut has = given.clone();
            let mut seen: HashSet<&str> = anew.map(|s| s.name.as_str()).collect();
            for (file, i, setting) in own.chain(read) {
                // What the service sets itself comes before what a file sets, and a later file
                // before an earlier one.
                if !seen.insert(&setting.name) {
                    continue;
                }
                let value = value_of(setting, &given);
                has.insert(setting.name.clone(), value.clone());
                for host in named_hosts(&setting.name, &value) {
                    if host == service.name {
                        continue;
                    }
                    let Some(to) = symbol(host) else { continue };
                    // The code of the service that it is made from is its code too.
                    let by = made.iter().filter_map(|(file, s)| settings.services.get(&(*file, s.name.clone())));
                    let read_at = by.filter_map(|owner| settings.read_by.get(&(*owner, settings.setting_of[file][i]))).flatten().copied();
                    // When all services are built from one folder, only the code in its own part of it counts.
                    let is_own = |(file, _): &(FileId, Line)| {
                        let code = &n.world.files[*file];
                        let holds = |folder: &(RepoId, String)| is_under(code.repo, &code.path, folder);
                        let deeper = |other: &&(RepoId, String)| home.as_ref().is_some_and(|home| *other != home && is_under(other.0, &other.1, home));
                        let in_program = !unknown && (program.is_empty() || program.iter().any(holds));
                        in_program && home.as_ref().is_none_or(holds) && !homes.iter().flatten().filter(deeper).any(holds)
                    };
                    let read_at = read_at.filter(is_own).min();
                    let place = (files + file, setting.line);
                    let name = Some(setting.name.clone());
                    uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at });
                }
            }
            // `--rpc-host=bell:50051` in a command. Only what is surely an address counts there.
            let on_top = over.and_then(|over| Some((over, configs[over].config.services.iter().rfind(|s| s.name == service.name)?)));
            for kind in ["command", "entrypoint"] {
                let of = |(file, s): &(usize, &Service)| -> Vec<(usize, &Command)> {
                    let all = configs[*file].config.commands.iter();
                    all.filter(|c| c.name == kind && c.service.as_deref() == Some(s.name.as_str())).map(|c| (*file, c)).collect()
                };
                // The one of the override file is there instead of this one.
                if on_top.is_some_and(|top| !of(&top).is_empty()) {
                    continue;
                }
                let Some(commands) = made.iter().map(of).find(|all| !all.is_empty()) else { continue };
                for (file, command) in commands {
                    for host in command.programs.iter().flatten().flat_map(|word| named_hosts("", word)) {
                        let Some(to) = symbol(host).filter(|to| *to != from) else { continue };
                        let (place, name) = ((files + file, command.line), Some(command.name.clone()));
                        uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at: None });
                    }
                }
            }
            // The files of a gateway, whose image an override file leaves to the main one
            let beside = main.into_iter().flat_map(|main| configs[main].config.services.iter().filter(|s| s.name == service.name));
            if made.iter().map(|(_, s)| *s).chain(beside).any(|s| has_gateway(n.world, s)) {
                let mounts = kept(made, "volumes").iter().flat_map(|(_, s)| &s.mounts);
                let built = built.filter(|_| on_top.is_none_or(|(_, top)| top.build.is_none() && top.image.is_none()));
                let gets = files_of_gateway(n.world, mounts, built, on_top.into_iter().flat_map(|(_, top)| &top.mounts));
                let names: HashSet<&str> = gets.iter().flat_map(|f| &configs[*f].config.route_names).map(String::as_str).collect();
                for (file, route) in gets.iter().flat_map(|f| configs[*f].config.routes.iter().map(move |r| (*f, r))) {
                    let to = without_variables(&filled(&route.to, &has));
                    for host in named_hosts(if route.sure { "HOST" } else { "" }, &to) {
                        // nginx looks at its own names first, unless it is the server itself.
                        if route.by != "server" && names.contains(host) {
                            continue;
                        }
                        let Some(to) = symbol(host).filter(|to| *to != from) else { continue };
                        let (place, name) = ((files + file, route.line), Some(route.by.clone()));
                        uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at: None });
                    }
                }
            }
            // Traefik reads the labels of the others. With two of them, nobody knows which one does.
            if let Some((file, (label, line))) = kept(made, "labels").iter().find_map(|(file, s)| Some((*file, s.label.as_ref()?))) {
                let mut doors: Vec<&str> = [Some(at), main, over].into_iter().flatten().flat_map(|f| &configs[f].config.services)
                    .filter(|s| s.image.as_ref().is_some_and(|(image, _)| image_name(&filled(image, &given)).rsplit('/').next() == Some("traefik")))
                    .map(|s| s.name.as_str()).collect();
                doors.sort_unstable();
                doors.dedup();
                if let [door] = doors[..]
                    && let Some(door) = symbol(door).filter(|door| *door != from)
                {
                    let (place, name) = ((files + file, *line), Some(label.clone()));
                    uses.entry((door, from, name.clone())).or_insert(ServiceUse { from: door, to: from, place, setting: name, read_at: None });
                }
            }
            for (file, wait) in kept(made, "depends_on").iter().flat_map(|(file, s)| s.waits_for.iter().map(move |w| (*file, w))) {
                let Some(to) = symbol(&wait.service).filter(|to| *to != from) else { continue };
                uses.entry((from, to, None)).or_insert(ServiceUse { from, to, place: (files + file, wait.line), setting: None, read_at: None });
            }
        }
    }
    for symbol in is_part {
        if let Some(fact) = facts.get_mut(&symbol) {
            fact.is_part = true;
        }
    }
    // A setting says more than a wait for the same service.
    let told: Vec<(SymId, SymId)> = uses.keys().filter(|(.., s)| s.is_some()).map(|(a, b, _)| (*a, *b)).collect();
    let uses = uses.into_values().filter(|u| u.setting.is_some() || told.binary_search(&(u.from, u.to)).is_err()).collect();
    (facts.into_values().collect(), uses)
}

/// The Dockerfile of a service when a variable names it, as `dockerfile: ${DESK_DOCKERFILE}`. Its
/// folder says which code the service runs.
fn dockerfile_by_variable(world: &World, at_path: &Places, made: &[(usize, &Service)], given: &StdMap<String, String>) -> Option<(RepoId, String)> {
    let (file, service) = made.iter().find(|(_, s)| s.build.is_some())?;
    let place = service.dockerfile.as_ref().filter(|d| d.found.is_none() && d.path.contains('$'))?;
    let config = &world.configs[*file];
    let folder = config.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let place = (config.repo, crate::world::clean(&format!("{folder}/{}", filled(&place.path, given))));
    (at_path.contains_key(&(place.0, place.1.as_str())) || world.bases.contains_key(&place)).then_some(place)
}

/// Whether a service can be a gateway. One that says no image here may say it in another file.
pub fn may_be_gateway(world: &World, service: &Service) -> bool {
    service.image.is_none() && service.build.is_none() || has_gateway(world, service)
}

/// Whether a service runs the image of a gateway, or one that is built from it
fn has_gateway(world: &World, service: &Service) -> bool {
    let base = service.dockerfile.as_ref().and_then(|d| base_of(world.bases.get(d.found.as_ref()?)?, service.target.as_deref()));
    service.image.as_ref().map(|(image, _)| image.as_str()).into_iter().chain(base).any(is_gateway)
}

/// The files with routes that a service gets, when no other file says more about it
pub fn gateway_files(world: &World, service: &Service) -> Vec<usize> {
    files_of_gateway(world, &service.mounts, Some(service), [])
}

/// The files with routes that a gateway reads: those that it sees at a place of its own, and those
/// that the Dockerfile of `built` copies into the image. Of two mounts at one place the first one is
/// there, and the mounts `on_top`, which are not its own, come before all.
fn files_of_gateway<'a>(world: &World, mounts: impl IntoIterator<Item = &'a (Place, String)>, built: Option<&Service>, on_top: impl IntoIterator<Item = &'a (Place, String)>) -> Vec<usize> {
    let mut seen: Vec<(&str, Option<&(RepoId, String)>)> = on_top.into_iter().map(|(_, to)| (to.as_str(), None)).collect();
    for (place, to) in mounts {
        if !seen.iter().any(|(other, _)| other == to) {
            seen.push((to, place.found.as_ref()));
        }
    }
    // A mount hides what the image or a mount above it has there.
    let on_top_of = |at: &str| (0..seen.len()).filter(|i| below(at, seen[*i].0).is_some()).max_by_key(|i| seen[*i].0.len());
    let recipe = built.and_then(|s| Some((s, s.dockerfile.as_ref()?.found.as_ref()?, s.context.as_ref()?.found.as_ref()?)));
    let recipe = recipe.and_then(|(s, (repo, path), context)| Some((s, world.configs.iter().find(|c| c.repo == *repo && c.path == *path)?, context)));
    let image = recipe.and_then(|(service, recipe, _)| match &service.target {
        Some(target) => recipe.config.stages.iter().rfind(|(name, _)| name == target).map(|(_, image)| image),
        None => recipe.config.image.as_ref(),
    });
    let mut copied: Vec<(RepoId, String, &str, bool)> = Vec::new();
    if let (Some((_, _, (repo, context))), Some(image)) = (recipe, image) {
        for copy in &image.copies {
            let into = copy.to.ends_with('/') || copy.from.len() > 1;
            copied.extend(copy.from.iter().map(|from| (*repo, crate::world::clean(&format!("{context}/{from}")), copy.to.trim_end_matches('/'), into)));
        }
    }
    let gets = |c: &ConfigFile| {
        let mounted = seen.iter().enumerate().any(|(i, (to, from))| {
            let Some(rest) = from.filter(|(repo, _)| c.repo == *repo).and_then(|(_, from)| below(&c.path, from)) else { return false };
            let at = format!("{to}{rest}");
            on_top_of(&at) == Some(i) && is_read(to, &at, rest.is_empty())
        });
        mounted || copied.iter().filter(|(repo, ..)| c.repo == *repo).any(|(_, from, to, into)| {
            let Some(rest) = below(&c.path, from) else { return false };
            let name = if rest.is_empty() && *into { c.path.rsplit('/').next().unwrap_or("") } else { "" };
            let at = if name.is_empty() { format!("{to}{rest}") } else { format!("{to}/{name}") };
            on_top_of(&at).is_none() && is_read(to, &at, rest.is_empty())
        })
    };
    world.configs.iter().enumerate().filter(|(_, c)| c.format == Format::Gateway && gets(c)).map(|(i, _)| i).collect()
}

/// What is left of a path below a folder, with its first `/`. Empty for the folder itself.
fn below(path: &str, folder: &str) -> Option<String> {
    if folder.is_empty() {
        return Some(format!("/{}", path.trim_start_matches('/')));
    }
    path.strip_prefix(folder).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(str::to_string)
}

/// Whether a gateway reads its routes from the file `at` this place, which came there as itself or
/// with all of the folder `to`. A project that mounts all its files as a website shows it many that
/// it does not read.
fn is_read(to: &str, at: &str, as_itself: bool) -> bool {
    if at.split('/').any(|part| matches!(part, "www" | "html" | "htdocs")) {
        return false;
    }
    let own = |part: &str| matches!(part, "etc" | "conf" | "conf.d" | "config" | "declarative");
    as_itself || at.starts_with("/etc/") || to.split('/').any(own) || to.rsplit('/').next().is_some_and(is_gateway)
}

/// The config files by their place
type Places<'a> = HashMap<(RepoId, &'a str), usize>;

/// A file of settings, by its path from a folder. A fresh clone has only the example of it, as
/// `.env.example`, which says the same names.
fn env_file(at_path: &Places, repo: RepoId, folder: &str, path: &str) -> Option<usize> {
    let path = crate::world::clean(&format!("{folder}/{path}"));
    ["", ".example", ".sample", ".template"].iter().find_map(|end| at_path.get(&(repo, format!("{path}{end}").as_str())).copied())
}

/// The longest way of services that are made from each other
const MOST_MADE: usize = 8;

/// A service, then the one that it is made from, and so on, each with its file
fn made_from<'a>(configs: &'a [ConfigFile], at_path: &Places, at: usize, service: &'a Service) -> Vec<(usize, &'a Service)> {
    let mut out = vec![(at, service)];
    while out.len() < MOST_MADE {
        let (at, last) = out[out.len() - 1];
        let Some((file, name)) = &last.extends else { break };
        let file = match file {
            Some(file) => file.found.as_ref().and_then(|(repo, path)| at_path.get(&(*repo, path.as_str())).copied()),
            None => Some(at),
        };
        let Some((file, next)) = file.and_then(|f| Some((f, configs[f].config.services.iter().rfind(|s| s.name == *name)?))) else { break };
        if out.iter().any(|(_, s)| std::ptr::eq(*s, next)) {
            break;
        }
        out.push((file, next));
    }
    out
}

/// The services that one is made from, as far as it still takes this key of them
fn kept<'a, 'b>(made: &'b [(usize, &'a Service)], key: &str) -> &'b [(usize, &'a Service)] {
    let last = made.iter().position(|(_, s)| s.cleared.contains(&key));
    &made[..last.map_or(made.len(), |last| last + 1)]
}

/// The value of a setting. One without a value takes the one that `.env` gives its name.
fn value_of(setting: &Setting, given: &StdMap<String, String>) -> String {
    let value = setting.value.as_ref().or_else(|| given.get(&setting.name));
    value.map(|v| without_variables(&filled(v, given))).unwrap_or_default()
}

/// The image that a stage of a Dockerfile starts from. The stage is given by its name or number,
/// and is the last one when none is given.
fn base_of<'a>(stages: &'a [(Option<String>, Option<String>)], target: Option<&str>) -> Option<&'a str> {
    let stage = match target {
        Some(target) => stages.iter().rfind(|(name, _)| name.as_deref() == Some(target)).or_else(|| stages.get(target.parse::<usize>().ok()?)),
        None => stages.last(),
    };
    stage?.1.as_deref()
}

/// The port as the map keeps it: a number, or some of them as `8300-8310`. Anything else, as a
/// variable without a value, is not known, and is not kept.
fn number_of(port: &str) -> String {
    let is_number = port.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    if is_number { port.to_string() } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_in_a_value() {
        for (value, hosts) in [
            ("bell-1:9092,bell-2:9092", vec!["bell-1", "bell-2"]),
            ("http://sam:x@bell/", vec!["bell"]),
            ("redis://cache", vec!["cache"]),
            ("jdbc:postgresql://tide-db:5432/berths?ssl=no", vec!["tide-db"]),
            ("Server=tide-db;Port=5432", vec!["tide-db"]),
            ("sam:pw@tcp(tide-db:3306)/berths", vec!["tide-db"]),
            ("bell", vec![]),
            ("/srv/bell", vec![]),
            ("level=bell", vec![]),
            ("http://${HOST}:1", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(named_hosts("ROPE", value), hosts, "{value}");
        }
        assert_eq!(named_hosts("BELL_HOST", "bell"), ["bell"]);
        assert_eq!(without_variables("sam:${PW:?a{b}c}@bell:${P"), "sam:$@bell:$");
    }

    #[test]
    fn variables() {
        let given: StdMap<String, String> = [("A", "1"), ("B", "${A}2"), ("EMPTY", "")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        for (text, want) in [
            ("$A-${A}", "1-1"),
            ("${B}", "12"),
            ("${C:-x}${C-y}", "xy"),
            ("${C:-${A}}", "1"),
            ("${EMPTY:-x}", "x"),
            ("${C}", "${C}"),
            ("${C", "${C"),
            ("5$", "5$"),
            ("${C:?say it}", "${C:?say it}"),
        ] {
            assert_eq!(filled(text, &given), want, "{text}");
        }
    }
}
