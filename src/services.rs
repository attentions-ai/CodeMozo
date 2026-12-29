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
use crate::fast::HashMap;
use crate::format::{Format, Setting};
use crate::names::{Names, SymId};
use crate::settings::{Followed, image_name};
use crate::world::{FileId, RepoId};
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
    /// The Dockerfile that it is built with, by its repository and its path there
    pub recipe: Option<(RepoId, String)>,
    /// Another service waits until it has done its work and ended
    pub runs_once: bool,
    /// The port that other computers can reach it by. Empty when it has one, but the number is not known.
    pub port: Option<String>,
}

/// One service uses another
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceUse {
    pub from: SymId,
    pub to: SymId,
    /// The line that says so: of the setting, or of `depends_on`
    pub place: (FileId, Line),
    /// The setting that holds the address. None when it only waits for the other to start.
    pub setting: Option<String>,
    /// Where code of the service reads that setting
    pub read_at: Option<(FileId, Line)>,
}

/// How often a variable may stand for another one
const MOST_ROUNDS: usize = 6;

/// The longest text that variables may make. A few of them can name each other into any size.
const LONGEST: usize = 10_000;

/// The text with the variables of Compose filled in: `$X`, `${X}` and `${X:-other}`. One without a
/// value stays as it is written.
pub fn filled(text: &str, given: &StdMap<String, String>) -> String {
    let mut out = text.to_string();
    for _ in 0..MOST_ROUNDS {
        let next = once(&out, given);
        if next == out || next.len() > LONGEST {
            break;
        }
        out = next;
    }
    out
}

fn once(text: &str, given: &StdMap<String, String>) -> String {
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
        rest = &after[taken..];
    }
    out + rest
}

/// The hosts that a value names, each with whether the value itself shows that it is an address:
/// `bell` in `http://bell/ring`, `sam:pw@bell`, `bell:7070` and `Server=bell;Port=1`. A word alone,
/// as `bell`, may be anything.
pub fn named_hosts(value: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    for word in value.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'')) {
        let (mut rest, mut sure) = match (word.split_once("://"), word.split_once('=')) {
            (Some((_, rest)), _) => (rest, true),
            (None, Some((key, rest))) => (rest, matches!(key.to_ascii_lowercase().as_str(), "server" | "host" | "source" | "addr" | "address")),
            (None, None) => (word, false),
        };
        rest = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
        if let Some((_, after)) = rest.rsplit_once('@') {
            (rest, sure) = (after, true);
        }
        // Go writes `tcp(tide-db:3306)`.
        if let Some((_, inner)) = rest.split_once('(') {
            rest = inner.trim_end_matches(')');
        }
        let (host, port) = rest.split_once(':').unwrap_or((rest, ""));
        let is_port = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
        if !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            out.push((host, sure || is_port));
        }
    }
    out
}

/// Whether the name of a setting says that it holds an address, as `BELL_ADDR`
fn holds_address(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["HOST", "ADDR", "URL", "URI", "SERVER", "ENDPOINT"].iter().any(|word| name.contains(word))
}

/// Every service of every Compose file, and which one uses which. `files` says where the config
/// files start in the map.
pub fn follow(n: &Names, settings: &Followed, files: usize) -> (Vec<ServiceFact>, Vec<ServiceUse>) {
    let configs = &n.world.configs;
    let at_path: HashMap<(RepoId, &str), usize> = configs.iter().enumerate().map(|(i, c)| ((c.repo, c.path.as_str()), i)).collect();
    let mut facts = Vec::new();
    let mut uses: BTreeMap<(SymId, SymId, Option<String>), ServiceUse> = BTreeMap::new();
    for (at, config) in configs.iter().enumerate().filter(|(_, c)| c.format == Format::Compose) {
        let symbol = |name: &str| settings.services.get(&(at, name.to_string())).copied();
        let folder = config.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let beside = if folder.is_empty() { ".env".to_string() } else { format!("{folder}/.env") };
        // Compose fills in the variables of the file from the `.env` beside it.
        let given: StdMap<String, String> = at_path.get(&(config.repo, beside.as_str())).map_or_else(StdMap::new, |&env| {
            configs[env].config.settings.iter().filter_map(|s| Some((s.name.clone(), s.value.clone()?))).collect()
        });
        let services = &config.config.services;
        for service in services {
            let Some(from) = symbol(&service.name) else { continue };
            let image = service.image.as_ref().map(|(image, _)| image_name(&filled(image, &given))).unwrap_or_default();
            let made_by = service.dockerfile.as_ref().and_then(|d| d.found.as_ref());
            facts.push(ServiceFact {
                symbol: from,
                image,
                base: made_by.and_then(|place| n.world.bases.get(place)).map(|b| image_name(b)).unwrap_or_default(),
                home: service.build.as_ref().and_then(|b| b.found.clone()),
                recipe: made_by.cloned(),
                runs_once: services.iter().flat_map(|s| &s.waits_for).any(|w| w.until_done && w.service == service.name),
                port: service.open_port.as_ref().map(|(port, _)| Some(filled(port, &given)).filter(|p| !p.contains('$')).unwrap_or_default()),
            });
            // Its own settings, and those of the files that it reads
            let own = config.config.settings.iter().enumerate().filter(|(_, s)| s.service.as_deref() == Some(service.name.as_str())).map(|(i, s)| (at, i, s));
            let read = service.env_files.iter().filter_map(|f| f.found.as_ref()).filter_map(|(r, p)| at_path.get(&(*r, p.as_str())).copied());
            let read = read.flat_map(|other| configs[other].config.settings.iter().enumerate().filter(|(_, s)| s.service.is_none()).map(move |(i, s)| (other, i, s)));
            let mut seen: Vec<&str> = Vec::new();
            for (file, i, setting) in own.chain(read) {
                // What the service sets itself comes before what a file sets.
                if seen.contains(&setting.name.as_str()) {
                    continue;
                }
                seen.push(&setting.name);
                let value = value_of(setting, &given);
                for (host, sure) in named_hosts(&value) {
                    if host == service.name || !(sure || holds_address(&setting.name)) {
                        continue;
                    }
                    let Some(to) = symbol(host) else { continue };
                    let read_at = settings.read_by.get(&(from, settings.setting_of[file][i])).copied();
                    let place = (files + file, setting.line);
                    let name = Some(setting.name.clone());
                    uses.entry((from, to, name.clone())).or_insert(ServiceUse { from, to, place, setting: name, read_at });
                }
            }
            for wait in &service.waits_for {
                let Some(to) = symbol(&wait.service).filter(|to| *to != from) else { continue };
                uses.entry((from, to, None)).or_insert(ServiceUse { from, to, place: (files + at, wait.line), setting: None, read_at: None });
            }
        }
    }
    // A setting says more than a wait for the same service.
    let told: Vec<(SymId, SymId)> = uses.keys().filter(|(.., s)| s.is_some()).map(|(a, b, _)| (*a, *b)).collect();
    let uses = uses.into_values().filter(|u| u.setting.is_some() || told.binary_search(&(u.from, u.to)).is_err()).collect();
    (facts, uses)
}

/// The value of a setting. One without a value takes the one that `.env` gives its name.
fn value_of(setting: &Setting, given: &StdMap<String, String>) -> String {
    let value = setting.value.as_ref().or_else(|| given.get(&setting.name));
    value.map(|v| filled(v, given)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_in_a_value() {
        let sure = |value: &str| named_hosts(value).into_iter().filter(|(_, sure)| *sure).map(|(h, _)| h.to_string()).collect::<Vec<_>>();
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
            assert_eq!(sure(value), hosts, "{value}");
        }
        assert_eq!(named_hosts("bell"), [("bell", false)]);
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
