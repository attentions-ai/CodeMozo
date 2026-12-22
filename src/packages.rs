//! Links a file that asks for a package to the repository that the package is made in, and keeps
//! the version on both sides, so that the map says which repository uses which version of a
//! shared package.
//!
//! A manifest names its own package, as `name = "harbor-kit"` and `version = "1.4.0"` in a
//! `pyproject.toml`. Another file asks for a package by that name, with the version it asks for,
//! as `harbor-kit==1.2.0` in a `requirements.txt`, and a lock file holds the version that a tool
//! picked. Each of these is a symbol of the kind `package`, named by the package and the version
//! as the file writes it: `harbor-kit 1.4.0`, `harbor-kit ==1.2.0`. A link of the kind `package`
//! goes from the line that asks to the manifest that names the package.
//!
//! A name is the same package only among files of one tool: a package of npm and one of Python
//! can share a name. A manifest that asks for a package of its own name is not that package: it
//! is a sample named after the package it shows. A manifest of npm
//! with `"private": true` is never published, as a sample that is named after the package it
//! shows: it is meant only by a file of its own repository that takes it from there, with
//! `workspace:`, `file:`, `link:` or `portal:`. When two manifests name the same package, nothing
//! says which one is meant, and the line is reported as unresolved.
//!
//! The link is certain when the version of the manifest is one that the line asks for, or when
//! the line takes the package from its own repository. Otherwise only the name says that it is
//! this package, as when the code at hand is newer than the version asked for, and the link is
//! likely. A package that no manifest of the code names is not
//! kept: the map is about the code that was read.

use crate::facts::Line;
use crate::format::Format;
use crate::map::{Link, LinkKind, MapSymbol, Unresolved};
use crate::names::{Kind, Names, Step, SymId};
use rustc_hash::FxHashMap as HashMap;

const ASKED: &str = "the package is asked for here";
const PICKED: &str = "a tool picked this version of the package";
const NAMED: &str = "the package is named here";
const OTHER_VERSION: &str = "the package is named here, by name alone: its version is not one that was asked for";
const SEVERAL: &str = "more than one manifest names this package";

#[derive(Default)]
pub struct Followed {
    /// The packages and the lines that ask for them, which come after the symbols of the commands
    pub symbols: Vec<MapSymbol>,
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
}

/// The tool whose packages a file names. Two files name the same package only when it is the same.
fn tool(format: Format) -> Option<&'static str> {
    match format {
        Format::Package | Format::NpmLock => Some("npm"),
        Format::Requirements | Format::Pyproject | Format::PythonLock => Some("python"),
        _ => None,
    }
}

/// The name as the tool compares it: Python takes `Harbor_Kit` and `harbor-kit` as one package.
fn same_name(tool: &str, name: &str) -> String {
    match tool {
        "python" => {
            let mut out = String::new();
            for c in name.chars() {
                match c {
                    '-' | '_' | '.' if out.ends_with('-') => {}
                    '-' | '_' | '.' => out.push('-'),
                    _ => out.extend(c.to_lowercase()),
                }
            }
            out
        }
        _ => name.to_string(),
    }
}

/// The numbers at the start of a version, as `[1, 4, 0]` of `1.4.0` and `[1, 4]` of `1.4`. None
/// when it does not start with a number, or goes on after them, as `1.4.0-beta`.
fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = version.trim().trim_start_matches('v');
    let parts: Option<Vec<u64>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

/// Whether a version is one that the text of a line asks for: `^1.2`, `~1.2.0`, `>=1.2,<2`,
/// `==1.4.0`, `1.x || 2.x` are read. Text that is not read, and text that takes any version,
/// as `*`, say nothing: only the name would be left.
fn admits(tool: &str, asked: &str, version: &str) -> bool {
    let Some(has) = numbers(version) else { return asked.trim().trim_start_matches('=').trim() == version.trim() && !version.is_empty() };
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    let cmp = |a: &[u64], b: &[u64]| (0..4).map(|i| at(a, i).cmp(&at(b, i))).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal);
    let one = |part: &str| -> bool {
        let part = part.trim();
        let (op, rest) = ["===", "==", "~=", ">=", "<=", "!=", "^", "~", ">", "<", "="].iter().find_map(|op| part.strip_prefix(op).map(|rest| (*op, rest))).unwrap_or(("", part));
        let Some(want) = numbers(rest) else { return false };
        let order = cmp(&has, &want);
        match op {
            // A bare version is that version in a lock file and in Python, and in npm too.
            "" | "=" | "==" | "===" => order.is_eq(),
            ">=" => order.is_ge(),
            ">" => order.is_gt(),
            "<=" => order.is_le(),
            "<" => order.is_lt(),
            "!=" => order.is_ne(),
            // `^1.2.3` keeps the first number that is not 0. Poetry reads it the same way.
            "^" => {
                let fixed = want.iter().position(|n| *n != 0).unwrap_or(want.len().saturating_sub(1));
                order.is_ge() && (0..=fixed).all(|i| at(&has, i) == at(&want, i))
            }
            // `~1.2.3` of npm and `~=1.2.3` of Python keep all but the last number.
            _ => order.is_ge() && (0..want.len().saturating_sub(1).max(1)).all(|i| at(&has, i) == at(&want, i)),
        }
    };
    let all = |range: &str| {
        let parts: Vec<&str> = match tool {
            "python" => range.split(',').collect(),
            _ => range.split_whitespace().collect(),
        };
        !parts.is_empty() && parts.iter().all(|part| one(part))
    };
    asked.split("||").any(all)
}

/// `files` is the number of files before the config files, and `symbols` the number of symbols
/// before the ones made here.
pub fn follow(n: &Names, files: usize, symbols: usize) -> Followed {
    let configs = &n.world.configs;
    let mut out = Followed::default();
    let add = |out: &mut Followed, file: usize, qual: String, line: Line| -> SymId {
        out.symbols.push(MapSymbol { file, qual, kind: Kind::Package, line, end: line, parent: None, part_of: None, test: false });
        symbols + out.symbols.len() - 1
    };
    // Each package that a manifest names, by its tool and its name
    let mut named: HashMap<(&str, String), Vec<(SymId, Step, bool, Option<&str>)>> = HashMap::default();
    for (at, config) in configs.iter().enumerate() {
        let (Some(tool), Some(package)) = (tool(config.format), &config.config.package) else { continue };
        let qual = match &package.version {
            Some(version) => format!("{} {version}", package.name),
            None => package.name.clone(),
        };
        // A manifest that asks for a package of its own name is a sample of it, not the package.
        if config.config.needs.iter().any(|need| same_name(tool, &need.name) == same_name(tool, &package.name)) {
            continue;
        }
        let symbol = add(&mut out, files + at, qual, package.line);
        named.entry((tool, same_name(tool, &package.name))).or_default().push((symbol, Step { file: files + at, line: package.line, what: NAMED }, package.private, package.version.as_deref()));
    }
    for (at, config) in configs.iter().enumerate() {
        let Some(tool) = tool(config.format) else { continue };
        for need in &config.config.needs {
            let Some(makers) = named.get(&(tool, same_name(tool, &need.name))) else { continue };
            let local = ["workspace:", "file:", "link:", "portal:"].iter().any(|way| need.version.starts_with(way));
            let makers: Vec<_> = makers
                .iter()
                .filter(|(_, named, private, _)| named.file != files + at && (!private || (local && configs[named.file - files].repo == config.repo)))
                .collect();
            if makers.is_empty() {
                continue;
            }
            let qual = match need.version.is_empty() {
                true => need.name.clone(),
                false => format!("{} {}", need.name, need.version),
            };
            let from = add(&mut out, files + at, qual, need.line);
            let asked = Step { file: files + at, line: need.line, what: if need.locked { PICKED } else { ASKED } };
            match &makers[..] {
                [(to, at, _, version)] => {
                    let sure = (local && configs[at.file - files].repo == config.repo) || version.is_some_and(|version| admits(tool, &need.version, version));
                    let named = Step { what: if sure { NAMED } else { OTHER_VERSION }, ..at.clone() };
                    out.links.push(Link { from, to: *to, kind: LinkKind::Package, line: need.line, likely: !sure, proof: vec![asked, named] });
                }
                _ => out.unresolved.push(Unresolved { from, line: need.line, name: need.name.clone(), why: SEVERAL.into(), maybe: makers.iter().map(|(s, ..)| *s).collect() }),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_compares_names_loosely_and_npm_does_not() {
        assert_eq!(same_name("python", "Harbor_Kit"), "harbor-kit");
        assert_eq!(same_name("python", "harbor.-kit"), "harbor-kit");
        assert_eq!(same_name("npm", "@harbor/Kit"), "@harbor/Kit");
    }

    #[test]
    fn a_version_is_one_that_was_asked_for_or_not() {
        for (tool, asked, version, yes) in [
            ("npm", "^1.2.0", "1.4.0", true),
            ("npm", "^1.2.0", "2.0.0", false),
            ("npm", "^0.2.1", "0.3.0", false),
            ("npm", "~1.2.0", "1.2.9", true),
            ("npm", "~1.2.0", "1.3.0", false),
            ("npm", "1.0.0", "1.0.0", true),
            ("npm", "12.6.2", "12.7.2", false),
            ("npm", ">=1.2 <2", "1.4.0", true),
            ("npm", "^7.0.0 || ^8.0.0", "8.1.0", true),
            ("npm", "^7.0.0 || ^8.0.0", "1.0.0", false),
            ("npm", "*", "1.0.0", false),
            ("npm", "catalog:", "1.0.0", false),
            ("python", ">=1.2", "1.4.0", true),
            ("python", ">=1.2,<1.4", "1.4.0", false),
            ("python", "==1.2.0", "1.4.0", false),
            ("python", "~=1.4", "1.4.0", true),
            ("python", "^1.4", "1.4.0", true),
            ("python", "", "1.4.0", false),
            ("python", ">=8.1", "9.0.0.dev", false),
        ] {
            assert_eq!(admits(tool, asked, version), yes, "{tool} {asked} {version}");
        }
    }
}
