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
//! can share a name. A manifest is never the package that it asks for itself. A manifest of npm
//! with `"private": true` is never published, as a sample that is named after the package it
//! shows: it is meant only by a file of its own repository that takes it from there, with
//! `workspace:`, `file:`, `link:` or `portal:`. When two manifests name the same package, nothing
//! says which one is meant, and the line is reported as unresolved. A package that no manifest of the code names is not
//! kept: the map is about the code that was read.

use crate::facts::Line;
use crate::format::Format;
use crate::map::{Link, LinkKind, MapSymbol, Unresolved};
use crate::names::{Kind, Names, Step, SymId};
use rustc_hash::FxHashMap as HashMap;

const ASKED: &str = "the package is asked for here";
const PICKED: &str = "a tool picked this version of the package";
const NAMED: &str = "the package is named here";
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
    let mut named: HashMap<(&str, String), Vec<(SymId, Step, bool)>> = HashMap::default();
    for (at, config) in configs.iter().enumerate() {
        let (Some(tool), Some(package)) = (tool(config.format), &config.config.package) else { continue };
        let qual = match &package.version {
            Some(version) => format!("{} {version}", package.name),
            None => package.name.clone(),
        };
        let symbol = add(&mut out, files + at, qual, package.line);
        named.entry((tool, same_name(tool, &package.name))).or_default().push((symbol, Step { file: files + at, line: package.line, what: NAMED }, package.private));
    }
    for (at, config) in configs.iter().enumerate() {
        let Some(tool) = tool(config.format) else { continue };
        for need in &config.config.needs {
            let Some(makers) = named.get(&(tool, same_name(tool, &need.name))) else { continue };
            let local = ["workspace:", "file:", "link:", "portal:"].iter().any(|way| need.version.starts_with(way));
            let makers: Vec<&(SymId, Step, bool)> = makers
                .iter()
                .filter(|(_, named, private)| named.file != files + at && (!private || (local && configs[named.file - files].repo == config.repo)))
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
                [(to, at, _)] => out.links.push(Link { from, to: *to, kind: LinkKind::Package, line: need.line, likely: false, proof: vec![asked, at.clone()] }),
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
}
