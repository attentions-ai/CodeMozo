//! Finds the repositories and reads every file in them. Never runs or changes anything.

use crate::facts::{ExprKind, Module, Stmt};
use crate::lists::{self, Entry};
use crate::python;
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub type RepoId = usize;
pub type FileId = usize;

const SKIP: [&str; 9] = [
    ".git", "node_modules", "venv", ".venv", "site-packages", "__pycache__", ".tox", ".mypy_cache", ".nox",
];

/// A larger YAML file holds data, not a list of services.
const LARGEST_LIST: u64 = 1 << 20;

pub struct World {
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    pub lists: Vec<List>,
}

/// A YAML file that gives names to web addresses
pub struct List {
    pub repo: RepoId,
    pub path: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Default)]
pub struct Repo {
    pub name: String,
    /// Packages this repository offers to others
    pub offers: Vec<Offer>,
    /// Names of the packages it asks for, as in `requirements.txt`
    pub needs: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// The name used in `import`
    pub package: String,
    /// The folder that holds the package
    pub dir: String,
    /// The name used in `requirements.txt`, if it is written down
    pub listed_as: Option<String>,
}

pub struct File {
    pub repo: RepoId,
    /// Path inside the repository, with `/`
    pub path: String,
    pub module: Module,
    pub is_test: bool,
}

impl File {
    pub fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(dir, _)| dir)
    }

    pub fn is_package(&self) -> bool {
        self.path == "__init__.py" || self.path.ends_with("/__init__.py")
    }
}

/// Each folder is one repository if it holds `.git`, else a folder of repositories.
/// Repositories whose name does not start with `only` are left out.
pub fn load(folders: &[PathBuf], only: &str) -> Result<World> {
    let mut roots: BTreeMap<String, PathBuf> = BTreeMap::new();
    for folder in folders {
        let found = if folder.join(".git").exists() {
            vec![folder.canonicalize()?]
        } else {
            let entries = folder.read_dir().with_context(|| format!("cannot read {}", folder.display()))?;
            let mut found = Vec::new();
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
                    found.push(entry.path());
                }
            }
            found
        };
        for root in found {
            let name = root.file_name().context("a repository needs a folder name")?;
            let name = name.to_string_lossy().into_owned();
            if !name.starts_with(only) {
                continue;
            }
            if let Some(old) = roots.insert(name.clone(), root.clone())
                && old != root
            {
                bail!("two repositories are named {name}: {} and {}", old.display(), root.display());
            }
        }
    }
    let mut world = World { repos: Vec::new(), files: Vec::new(), lists: Vec::new() };
    for (name, root) in roots {
        let repo = world.repos.len();
        let mut paths: Vec<PathBuf> = WalkDir::new(&root)
            .into_iter()
            .filter_entry(|e| !SKIP.contains(&e.file_name().to_string_lossy().as_ref()))
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect();
        paths.sort();
        let files: Vec<File> = paths
            .par_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "py"))
            .map(|p| -> Result<File> {
                let path = relative(&root, p);
                let bytes = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
                let source = String::from_utf8_lossy(&bytes);
                let module = python::read(source.trim_start_matches('\u{feff}'))?;
                Ok(File { repo, is_test: is_test(&path), path, module })
            })
            .collect::<Result<_>>()?;
        for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "yaml" || e == "yml")) {
            let inside = relative(&root, path);
            if is_test(&inside) || path.metadata().is_ok_and(|m| m.len() > LARGEST_LIST) {
                continue;
            }
            let entries = std::fs::read_to_string(path).map(|text| lists::read(&text)).unwrap_or_default();
            if !entries.is_empty() {
                world.lists.push(List { repo, path: inside, entries });
            }
        }
        let (offers, needs) = packaging(&root, &paths, &files);
        world.repos.push(Repo { name, offers, needs });
        world.files.extend(files);
    }
    Ok(world)
}

fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn is_test(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    dir.split('/').any(|d| d == "tests" || d == "test")
        || name == "conftest.py"
        || name.starts_with("test_")
        || name.ends_with("_test.py")
}

// ---------- shared packages ----------

/// `Harbor_Kit` and `harbor-kit` are the same package to pip.
fn listed_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '-' | '_' | '.' if out.ends_with('-') => {}
            '-' | '_' | '.' => out.push('-'),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

fn packaging(root: &Path, paths: &[PathBuf], files: &[File]) -> (Vec<Offer>, BTreeSet<String>) {
    let packages: BTreeSet<&str> = files.iter().filter(|f| f.is_package()).map(|f| f.dir()).collect();
    let (mut offers, mut needs) = (Vec::new(), BTreeSet::new());
    for path in paths {
        let inside = relative(root, path);
        let (dir, name) = inside.rsplit_once('/').unwrap_or(("", &inside));
        let read = || std::fs::read_to_string(path).unwrap_or_default();
        let mut listed_as = None;
        match name {
            "setup.py" => {
                if let Some(file) = files.iter().find(|f| f.path == inside) {
                    listed_as = setup_name(&file.module.body);
                }
            }
            "setup.cfg" => {
                let text = read();
                let name = text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "name");
                listed_as = name.map(|(_, v)| v.trim().to_string());
            }
            "pyproject.toml" => {
                let Ok(table) = read().parse::<toml::Table>() else { continue };
                let at = |keys: &[&str]| {
                    let mut value = table.get(keys[0])?;
                    for key in &keys[1..] {
                        value = value.get(key)?;
                    }
                    Some(value.clone())
                };
                for list in [at(&["project", "dependencies"])].into_iter().flatten() {
                    let list = list.as_array().cloned().unwrap_or_default();
                    needs.extend(list.iter().filter_map(|v| needed(v.as_str()?)));
                }
                for extra in at(&["project", "optional-dependencies"]).and_then(|t| t.as_table().cloned()).into_iter() {
                    for list in extra.values().filter_map(|v| v.as_array()) {
                        needs.extend(list.iter().filter_map(|v| needed(v.as_str()?)));
                    }
                }
                if let Some(table) = at(&["tool", "poetry", "dependencies"]).and_then(|t| t.as_table().cloned()) {
                    needs.extend(table.keys().map(|k| listed_name(k)));
                }
                let name = at(&["project", "name"]).or_else(|| at(&["tool", "poetry", "name"]));
                // A pyproject.toml that only holds tool settings offers nothing.
                if name.is_none() && at(&["build-system"]).is_none() {
                    continue;
                }
                listed_as = name.and_then(|v| v.as_str().map(str::to_string));
            }
            _ if name.starts_with("requirements") && name.ends_with(".txt") => {
                needs.extend(read().lines().filter_map(needed));
                continue;
            }
            _ => continue,
        }
        for start in [dir.to_string(), join(dir, "src")] {
            for package in &packages {
                let (parent, package) = package.rsplit_once('/').unwrap_or(("", package));
                if parent == start && !package.is_empty() && !matches!(package, "tests" | "test") {
                    let offer = Offer {
                        package: package.to_string(),
                        dir: start.clone(),
                        listed_as: listed_as.as_deref().map(listed_name),
                    };
                    if !offers.iter().any(|o: &Offer| o.package == offer.package && o.dir == offer.dir) {
                        offers.push(offer);
                    }
                }
            }
        }
    }
    (offers, needs)
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

/// The package name in one line of `requirements.txt`
fn needed(line: &str) -> Option<String> {
    let line = line.split('#').next()?.trim();
    let end = line.find(|c: char| !(c.is_alphanumeric() || "-_.".contains(c))).unwrap_or(line.len());
    (end > 0 && !line.starts_with('-') && !line[end..].starts_with("://")).then(|| listed_name(&line[..end]))
}

fn setup_name(body: &[Stmt]) -> Option<String> {
    body.iter().find_map(|stmt| {
        let Stmt::Expr(expr) = stmt else { return None };
        let ExprKind::Call(function, args) = &expr.kind else { return None };
        if python::last_name(function) != Some("setup") {
            return None;
        }
        args.iter().find_map(|a| match &a.value.kind {
            ExprKind::Text(t) if a.name.as_deref() == Some("name") => Some(t.clone()),
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirement_lines() {
        assert_eq!(needed("Harbor_Kit[metrics]<=2.0.0  # note"), Some("harbor-kit".into()));
        assert_eq!(needed("-r other.txt"), None);
        assert_eq!(needed("https://example.com/x.whl"), None);
        assert_eq!(needed(""), None);
        assert_eq!(needed("a @ git+https://example.com/a"), Some("a".into()));
    }

    #[test]
    fn test_files() {
        assert!(is_test("tests/a.py") && is_test("app/test_x.py") && is_test("app/conftest.py"));
        assert!(!is_test("app/contest.py") && !is_test("app/latest/x.py"));
    }
}
