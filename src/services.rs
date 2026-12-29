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
use crate::format::{Command, Format, Service, Setting};
use crate::names::{Names, SymId};
use crate::settings::{Followed, image_name};
use crate::world::{ConfigFile, FileId, RepoId};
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
        let once: HashSet<&str> = made.iter().flatten().flat_map(|(_, s)| &s.waits_for).filter(|w| w.until_done).map(|w| w.service.as_str()).collect();
        for (service, made) in services.iter().zip(&made) {
            let Some(from) = symbol(&service.name) else { continue };
            is_part.extend(made.iter().filter(|(file, _)| *file != at).filter_map(|(file, s)| settings.services.get(&(*file, s.name.clone())).copied()));
            // What a service does not say itself comes from the one that it is made from.
            let image = made.iter().find_map(|(_, s)| s.image.as_ref()).map(|(image, _)| image_name(&filled(image, &given))).unwrap_or_default();
            let built = made.iter().map(|(_, s)| *s).find(|s| s.build.is_some());
            let made_by = built.and_then(|s| s.dockerfile.as_ref()?.found.as_ref());
            let target = built.and_then(|s| s.target.as_deref());
            // A name that is there twice is one symbol, and the last one counts, as in Compose.
            facts.insert(from, ServiceFact {
                symbol: from,
                image,
                base: made_by.and_then(|place| base_of(n.world.bases.get(place)?, target)).map(image_name).unwrap_or_default(),
                home: built.and_then(|s| s.build.as_ref()?.found.clone()),
                recipe: made_by.map(|(repo, path)| (*repo, path.clone(), target.unwrap_or_default().to_string())),
                runs_once: once.contains(service.name.as_str()),
                port: made.iter().flat_map(|(_, s)| &s.ports).find_map(|p| open_port(&filled(p, &given)).map(number_of)),
                is_part: false,
            });
            // Its own settings, and those of the files that it reads
            let own = made.iter().flat_map(|(file, s)| {
                configs[*file].config.settings.iter().enumerate().filter(|(_, set)| set.service.as_deref() == Some(s.name.as_str())).map(move |(i, set)| (*file, i, set))
            });
            let read = made.iter().flat_map(|(file, s)| s.env_files.iter().rev().map(move |env| (*file, env))).filter_map(|(file, env)| match &env.found {
                Some((repo, path)) => at_path.get(&(*repo, path.as_str())).copied(),
                None => env_file(&at_path, configs[file].repo, configs[file].path.rsplit_once('/').map_or("", |(folder, _)| folder), &filled(&env.path, &given)),
            });
            let read = read.flat_map(|other| configs[other].config.settings.iter().enumerate().rev().filter(|(_, s)| s.service.is_none()).map(move |(i, s)| (other, i, s)));
            // What the override file sets anew no longer counts here.
            let anew = over.into_iter().flat_map(|over| &configs[over].config.settings).filter(|s| s.service.as_deref() == Some(service.name.as_str()));
            let mut seen: HashSet<&str> = anew.map(|s| s.name.as_str()).collect();
            for (file, i, setting) in own.chain(read) {
                // What the service sets itself comes before what a file sets, and a later file
                // before an earlier one.
                if !seen.insert(&setting.name) {
                    continue;
                }
                let value = value_of(setting, &given);
                for host in named_hosts(&setting.name, &value) {
                    if host == service.name {
                        continue;
                    }
                    let Some(to) = symbol(host) else { continue };
                    // The code of the service that it is made from is its code too.
                    let by = made.iter().filter_map(|(file, s)| settings.services.get(&(*file, s.name.clone())));
                    let read_at = by.filter_map(|owner| settings.read_by.get(&(*owner, settings.setting_of[file][i]))).next().copied();
                    let place = (files + file, setting.line);
                    let name = Some(setting.name.clone());
                    uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at });
                }
            }
            // `--rpc-host=bell:50051` in a command. Only what is surely an address counts there.
            for kind in ["command", "entrypoint"] {
                let of = |(file, s): &(usize, &Service)| -> Vec<(usize, &Command)> {
                    let all = configs[*file].config.commands.iter();
                    all.filter(|c| c.name == kind && c.service.as_deref() == Some(s.name.as_str())).map(|c| (*file, c)).collect()
                };
                let Some(commands) = made.iter().map(of).find(|all| !all.is_empty()) else { continue };
                for (file, command) in commands {
                    for host in command.programs.iter().flatten().flat_map(|word| named_hosts("", word)) {
                        let Some(to) = symbol(host).filter(|to| *to != from) else { continue };
                        let (place, name) = ((files + file, command.line), Some(command.name.clone()));
                        uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at: None });
                    }
                }
            }
            for (file, wait) in made.iter().flat_map(|(file, s)| s.waits_for.iter().map(move |w| (*file, w))) {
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
