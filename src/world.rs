//! Finds the repositories and reads every file in them. Never runs or changes anything.

use crate::facts::{ExprKind, Module, Stmt};
use crate::lists::{self, Entry};
use crate::{csharp, golang, java, php, python, typescript};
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

/// Folders of TypeScript and JavaScript that hold built or copied code, not the source.
const BUILT: [&str; 9] =
    ["dist", "build", "out", "coverage", ".next", "bower_components", ".angular", ".nuxt", ".svelte-kit"];

/// A larger YAML file holds data, not a list of services.
const LARGEST_LIST: u64 = 1 << 20;
/// A larger script is made by a tool, such as a bundle.
const LARGEST_SCRIPT: u64 = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Python,
    /// TypeScript and JavaScript, which one reader reads
    TypeScript,
    CSharp,
    Java,
    Php,
    /// Salesforce Apex, which the Java reader reads
    Apex,
    Go,
}

impl Lang {
    pub fn of(path: &str) -> Option<Lang> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = name.rsplit_once('.')?.1;
        match ext {
            "py" | "pyi" if ext == "py" => Some(Lang::Python),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" if !name.ends_with(".min.js") => {
                Some(Lang::TypeScript)
            }
            "cs" => Some(Lang::CSharp),
            "java" => Some(Lang::Java),
            "php" => Some(Lang::Php),
            "cls" | "trigger" => Some(Lang::Apex),
            "go" => Some(Lang::Go),
            _ => None,
        }
    }

    /// Whether code is found by namespace, as in C#, Java, PHP, Apex and Go, and not by file
    pub fn has_spaces(self) -> bool {
        matches!(self, Lang::CSharp | Lang::Java | Lang::Php | Lang::Apex | Lang::Go)
    }

    /// Java and Apex, which share a reader and most rules
    pub fn is_java_like(self) -> bool {
        matches!(self, Lang::Java | Lang::Apex)
    }
}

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
    /// npm packages, each with a `package.json`
    pub packages: Vec<Package>,
    /// What each `package.json` asks for, by its folder
    pub npm_needs: Vec<NpmNeeds>,
    /// `paths` and `baseUrl` from `tsconfig.json` files
    pub aliases: Vec<Alias>,
    /// .NET and Java: the names of the projects, which other code asks for as packages
    pub build_offers: BTreeSet<String>,
    /// .NET and Java: the packages that the projects ask for
    pub build_needs: BTreeSet<String>,
    /// .NET and Java: the projects, each a `.csproj`, `pom.xml` or `build.gradle` file
    pub build_projects: Vec<Project>,
}

/// A .NET or Java project: the folder of its build file, and the folders of the projects it refers to
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    pub dir: String,
    pub refers_to: Vec<String>,
}

/// The folder of a `package.json`, and the packages it asks for
pub type NpmNeeds = (String, BTreeSet<String>);

/// An npm package that a repository holds
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub name: String,
    pub dir: String,
    /// The source file that the package starts from, when it is in the code
    pub entry: Option<String>,
}

/// `"@app/*": ["src/app/*"]` in a `tsconfig.json`, for the files below `dir`
#[derive(Debug, Clone, PartialEq)]
pub struct Alias {
    pub dir: String,
    pub pattern: String,
    /// Paths inside the repository, with `*` where the matched part goes
    pub targets: Vec<String>,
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
    pub lang: Lang,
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
    let listed: Vec<(String, PathBuf, Vec<PathBuf>)> = roots
        .into_iter()
        .map(|(name, root)| {
            let mut paths: Vec<PathBuf> = WalkDir::new(&root)
                .into_iter()
                .filter_entry(|e| !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) && !is_vendor(e.path()))
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
                .map(|e| e.into_path())
                .collect();
            paths.sort();
            (name, root, paths)
        })
        .collect();
    // Apex ignores case, so each name is written the way the code declares it, in every repository.
    let apex: Vec<&PathBuf> = listed.iter().flat_map(|(_, _, paths)| paths.iter().filter(|p| is_apex(p))).collect();
    let sources: Vec<String> = apex.par_iter().map(|p| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()).collect();
    let spellings = java::apex_spellings(&sources);
    for (name, root, paths) in listed {
        let repo = world.repos.len();
        let (go_mods, go_offers, go_needs, go_projects) = go_modules(&root, &paths);
        let files: Vec<File> = paths
            .par_iter()
            .filter_map(|p| {
                let path = relative(&root, p);
                let lang = Lang::of(&path)?;
                let built = match lang {
                    Lang::TypeScript => is_built(&path) || p.metadata().is_ok_and(|m| m.len() > LARGEST_SCRIPT),
                    // What the C# compiler writes
                    Lang::CSharp => path.split('/').rev().skip(1).any(|d| d == "bin" || d == "obj"),
                    Lang::Python | Lang::Java | Lang::Php => false,
                    // A `.cls` file of LaTeX
                    Lang::Apex => !is_apex(p),
                    // Folders that the Go tool leaves out
                    Lang::Go => path.split('/').rev().skip(1).any(|d| d == "testdata" || d.starts_with('_') || d.starts_with('.')),
                };
                (!built).then_some((p, path, lang))
            })
            .map(|(p, path, lang)| -> Result<File> {
                let bytes = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
                let source = String::from_utf8_lossy(&bytes);
                let source = source.trim_start_matches('\u{feff}');
                let module = match lang {
                    Lang::Apex => java::read_apex(source, &spellings)?,
                    Lang::Python => python::read(source)?,
                    Lang::TypeScript => typescript::read(source, &path)?,
                    Lang::CSharp => csharp::read(source)?,
                    Lang::Java => java::read(source)?,
                    Lang::Php => php::read(source)?,
                    Lang::Go => golang::read(source, &go_package(&name, &go_mods, &path))?,
                };
                Ok(File { repo, is_test: is_test(&path), path, module, lang })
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
        let (packages, npm_needs, aliases) = npm(&root, &paths, &files);
        let (mut build_offers, mut build_needs, mut build_projects) = dotnet(&root, &paths);
        let go = (go_offers, go_needs, go_projects);
        for (offers, needs, projects) in [java_builds(&root, &paths), composer(&root, &paths), salesforce(&paths), go] {
            build_offers.extend(offers);
            build_needs.extend(needs);
            build_projects.extend(projects);
        }
        world.repos.push(Repo {
            name,
            offers,
            needs,
            packages,
            npm_needs,
            aliases,
            build_offers,
            build_needs,
            build_projects,
        });
        world.files.extend(files);
    }
    // Go: an import is known by the name that its package gives itself.
    let go_names: std::collections::HashMap<String, String> =
        world.files.iter().filter_map(|f| f.module.package.clone()).filter(|(path, _)| !path.ends_with("_test")).collect();
    for file in world.files.iter_mut().filter(|f| f.lang == Lang::Go) {
        golang::name_imports(&mut file.module, &go_names);
    }
    Ok(world)
}

/// Go: the import path of the package of a file, from the nearest `go.mod` above it
fn go_package(repo: &str, mods: &[(String, String)], path: &str) -> String {
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let above = mods.iter().filter(|(d, _)| d.is_empty() || dir == d || dir.starts_with(&format!("{d}/"))).max_by_key(|(d, _)| d.len());
    match above {
        Some((d, module)) => {
            let rest = dir.strip_prefix(d.as_str()).unwrap_or(dir).trim_start_matches('/');
            if rest.is_empty() { module.clone() } else { format!("{module}/{rest}") }
        }
        // Code outside any module is known by its folder.
        None if dir.is_empty() => repo.to_string(),
        None => format!("{repo}/{dir}"),
    }
}

/// Go modules: the folder and path of each `go.mod`, the paths they offer, the modules they ask
/// for, and the projects, each of which refers to the modules of the repository that it asks for
#[allow(clippy::type_complexity)]
fn go_modules(root: &Path, paths: &[PathBuf]) -> (Vec<(String, String)>, BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut found: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "go.mod")) {
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        if dir.split('/').any(|d| d == "testdata" || d.starts_with('_')) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let (mut module, mut needs, mut block) = (String::new(), BTreeSet::new(), false);
        for line in text.lines().map(|l| l.split("//").next().unwrap_or("").trim()) {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["module", name, ..] => module = name.trim_matches('"').to_string(),
                ["require", "("] => block = true,
                [")"] => block = false,
                ["require", name, ..] => {
                    needs.insert(name.trim_matches('"').to_string());
                }
                [name, _version, ..] if block => {
                    needs.insert(name.trim_matches('"').to_string());
                }
                _ => {}
            }
        }
        if !module.is_empty() {
            found.push((dir, module, needs));
        }
    }
    let mut projects = Vec::new();
    for (dir, _, asks) in &found {
        let refers_to = found.iter().filter(|(d, m, _)| d != dir && asks.contains(m)).map(|(d, ..)| d.clone()).collect();
        projects.push(Project { dir: dir.clone(), refers_to });
    }
    let mods = found.iter().map(|(d, m, _)| (d.clone(), m.clone())).collect();
    let offers = found.iter().map(|(_, m, _)| m.clone()).collect();
    let needs = found.into_iter().flat_map(|(.., n)| n).collect();
    (mods, offers, needs, projects)
}

/// Apex, and not a `.cls` file of LaTeX, which starts with `\` or `%`
fn is_apex(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("trigger") => true,
        Some("cls") => {
            let Ok(bytes) = std::fs::read(path) else { return false };
            let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
            let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
            !lines.next().is_some_and(|l| l.starts_with('\\') || l.starts_with('%'))
        }
        _ => false,
    }
}

/// The packages that Composer or Go copies into a repository: code of others
fn is_vendor(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == "vendor") && (dir.join("autoload.php").is_file() || dir.join("modules.txt").is_file())
}

fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn is_test(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    dir.split('/').any(|d| matches!(d, "tests" | "test" | "__tests__" | "e2e") || d.ends_with("Tests") || d.ends_with(".Test"))
        || name == "conftest.py"
        || name.starts_with("test_")
        || name.ends_with("_test.py")
        || [".spec.", ".test.", ".e2e-spec."].iter().any(|t| name.contains(t))
}

/// .NET projects: what each `.csproj` is named and the packages it asks for
fn dotnet(root: &Path, paths: &[PathBuf]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut offers = BTreeSet::new();
    let mut needs = BTreeSet::new();
    let mut projects = Vec::new();
    for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "csproj")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let refers_to = xml_values(&text, "<ProjectReference Include=\"", "\"")
            .into_iter()
            .map(|r| {
                let file = clean(&join(&dir, &r.replace('\\', "/")));
                file.rsplit_once('/').map_or("", |(d, _)| d).to_string()
            })
            .collect();
        projects.push(Project { dir, refers_to });
        if let Some(stem) = path.file_stem() {
            offers.insert(stem.to_string_lossy().to_lowercase());
        }
        for key in ["AssemblyName", "PackageId"] {
            for value in xml_values(&text, &format!("<{key}>"), &format!("</{key}>")) {
                if !value.contains("$(") {
                    offers.insert(value.to_lowercase());
                }
            }
        }
        for value in xml_values(&text, "<PackageReference Include=\"", "\"") {
            needs.insert(value.to_lowercase());
        }
    }
    // Older projects list their packages in `packages.config`.
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "packages.config")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        for value in xml_values(&text, "<package id=\"", "\"") {
            needs.insert(value.to_lowercase());
        }
    }
    (offers, needs, projects)
}

/// Java projects: the artifact each `pom.xml` makes and the ones it asks for, and the modules of
/// Gradle builds. A project refers to the projects of the repository that it asks for.
fn java_builds(root: &Path, paths: &[PathBuf]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut found: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !matches!(name, "pom.xml" | "build.gradle" | "build.gradle.kts") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let mut needs = BTreeSet::new();
        let artifact = if name == "pom.xml" {
            let own = without(&without(&without(&without(&text, "parent"), "dependencyManagement"), "build"), "reporting");
            for dependency in xml_values(&without(&text, "dependencyManagement"), "<dependency>", "</dependency>") {
                if let Some(a) = xml_values(&dependency, "<artifactId>", "</artifactId>").first() {
                    needs.insert(a.trim().to_lowercase());
                }
            }
            xml_values(&own, "<artifactId>", "</artifactId>").first().map(|a| a.trim().to_lowercase())
        } else {
            // `project(':core')` and `"group:artifact:1.0"`
            for quote in ['\'', '"'] {
                for value in xml_values(&text, &quote.to_string(), &quote.to_string()) {
                    let parts: Vec<&str> = value.split(':').collect();
                    if parts.len() >= 2 && !value.contains(' ') && !value.contains('/') {
                        needs.insert(parts[if parts[0].is_empty() { parts.len() - 1 } else { 1 }].to_lowercase());
                    }
                }
            }
            Some(dir.rsplit('/').next().unwrap_or("").to_lowercase()).filter(|n| !n.is_empty())
        };
        match found.iter_mut().find(|(d, ..)| *d == dir) {
            Some((_, _, known)) => known.extend(needs),
            None => found.push((dir, artifact.unwrap_or_default(), needs)),
        }
    }
    let mut offers = BTreeSet::new();
    let mut needs = BTreeSet::new();
    let mut projects = Vec::new();
    for (dir, artifact, asks) in &found {
        let refers_to = found.iter().filter(|(d, a, _)| d != dir && !a.is_empty() && asks.contains(a)).map(|(d, ..)| d.clone()).collect();
        projects.push(Project { dir: dir.clone(), refers_to });
        if !artifact.is_empty() {
            offers.insert(artifact.clone());
        }
        needs.extend(asks.iter().cloned());
    }
    (offers, needs, projects)
}

/// Salesforce projects: the packages each `sfdx-project.json` makes, and the packages they ask for
fn salesforce(paths: &[PathBuf]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut offers = BTreeSet::new();
    let mut needs = BTreeSet::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "sfdx-project.json")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let json = loose_json(&text);
        let package = |v: &serde_json::Value| v.as_str().map(|n| n.split('@').next().unwrap_or(n).to_string());
        for dir in json.get("packageDirectories").and_then(|d| d.as_array()).into_iter().flatten() {
            offers.extend(dir.get("package").and_then(package));
            for dep in dir.get("dependencies").and_then(|d| d.as_array()).into_iter().flatten() {
                needs.extend(dep.get("package").and_then(package));
            }
        }
    }
    (offers, needs, Vec::new())
}

/// PHP projects: the package each `composer.json` makes and the packages it asks for
fn composer(root: &Path, paths: &[PathBuf]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut found: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "composer.json")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let json = loose_json(&text);
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let name = json.get("name").and_then(|n| n.as_str()).unwrap_or("").to_lowercase();
        let needs = ["require", "require-dev"]
            .iter()
            .filter_map(|k| json.get(*k).and_then(|r| r.as_object()))
            .flat_map(|r| r.keys().map(|k| k.to_lowercase()))
            .collect();
        found.push((dir, name, needs));
    }
    let mut offers = BTreeSet::new();
    let mut needs = BTreeSet::new();
    let mut projects = Vec::new();
    for (dir, name, asks) in &found {
        let refers_to = found.iter().filter(|(d, n, _)| d != dir && !n.is_empty() && asks.contains(n)).map(|(d, ..)| d.clone()).collect();
        projects.push(Project { dir: dir.clone(), refers_to });
        if !name.is_empty() {
            offers.insert(name.clone());
        }
        needs.extend(asks.iter().cloned());
    }
    (offers, needs, projects)
}

/// The text without each `<tag>...</tag>`
fn without(text: &str, tag: &str) -> String {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        out.push_str(&rest[..at]);
        match rest[at..].find(&close) {
            Some(end) => rest = &rest[at + end + close.len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// The text between each `start` and the `end` after it
fn xml_values(text: &str, start: &str, end: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(start) {
        rest = &rest[at + start.len()..];
        let Some(stop) = rest.find(end) else { break };
        out.push(rest[..stop].trim().to_string());
        rest = &rest[stop..];
    }
    out
}

fn is_built(path: &str) -> bool {
    path.split('/').rev().skip(1).any(|d| BUILT.contains(&d))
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

// ---------- npm packages ----------

/// `package.json` files give npm packages, `tsconfig.json` files give other names for folders.
fn npm(root: &Path, paths: &[PathBuf], files: &[File]) -> (Vec<Package>, Vec<NpmNeeds>, Vec<Alias>) {
    let scripts: BTreeSet<&str> =
        files.iter().filter(|f| f.lang == Lang::TypeScript).map(|f| f.path.as_str()).collect();
    let (mut packages, mut needs, mut aliases) = (Vec::new(), Vec::new(), Vec::new());
    for path in paths {
        let inside = relative(root, path);
        if is_built(&inside) {
            continue;
        }
        let (dir, name) = inside.rsplit_once('/').unwrap_or(("", &inside));
        match name {
            "package.json" => {
                let Ok(json) = std::fs::read_to_string(path).map(|t| loose_json(&t)) else { continue };
                let mut asked = BTreeSet::new();
                for key in ["dependencies", "devDependencies", "peerDependencies", "optionalDependencies"] {
                    if let Some(list) = json.get(key).and_then(|v| v.as_object()) {
                        asked.extend(list.keys().cloned());
                    }
                }
                needs.push((dir.to_string(), asked));
                if let Some(name) = json.get("name").and_then(|v| v.as_str()) {
                    let entry = entry(dir, &json, &scripts);
                    packages.push(Package { name: name.to_string(), dir: dir.to_string(), entry });
                }
            }
            _ if name.starts_with("tsconfig") && name.ends_with(".json") || name == "jsconfig.json" => {
                let options = compiler_options(path, 0);
                let at = |key: &str| options.get(key).and_then(|v| v.as_str()).map(|s| s.to_string());
                let base = at("baseUrl").map(|b| clean(&join(dir, &b)));
                let paths = options.get("paths").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                let start = base.clone().unwrap_or_else(|| dir.to_string());
                for (pattern, targets) in paths {
                    let targets: Vec<String> = targets
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|t| t.as_str())
                        .map(|t| clean(&join(&start, t)))
                        .collect();
                    aliases.push(Alias { dir: dir.to_string(), pattern, targets });
                }
                if let Some(base) = base {
                    aliases.push(Alias { dir: dir.to_string(), pattern: "*".into(), targets: vec![join(&base, "*")] });
                }
            }
            _ => {}
        }
    }
    // The nearest folder first
    aliases.sort_by_key(|a| std::cmp::Reverse(a.dir.len()));
    aliases.dedup();
    (packages, needs, aliases)
}

/// `compilerOptions`, with what an `extends` file in the same repository adds
fn compiler_options(path: &Path, depth: usize) -> serde_json::Map<String, serde_json::Value> {
    let json = std::fs::read_to_string(path).map(|t| loose_json(&t)).unwrap_or_default();
    let mut out = serde_json::Map::new();
    if let Some(parent) = json.get("extends").and_then(|v| v.as_str())
        && parent.starts_with('.')
        && depth < 5
    {
        let parent = path.parent().unwrap_or(Path::new("")).join(parent);
        let parent = if parent.extension().is_none() { parent.with_extension("json") } else { parent };
        let mut inherited = compiler_options(&parent, depth + 1);
        // Paths in the parent are relative to the parent's folder.
        let from =
            parent.parent().and_then(|p| p.strip_prefix(path.parent()?).ok()).map(|p| p.to_string_lossy().into_owned());
        if let (Some(from), Some(serde_json::Value::String(base))) = (from, inherited.get_mut("baseUrl")) {
            *base = join(&from, base);
        }
        out.append(&mut inherited);
    }
    if let Some(own) = json.get("compilerOptions").and_then(|v| v.as_object()) {
        out.extend(own.clone());
    }
    out
}

/// The source file an npm package starts from: what `package.json` names, else `index`
fn entry(dir: &str, json: &serde_json::Value, scripts: &BTreeSet<&str>) -> Option<String> {
    let mut tried = Vec::new();
    // The code itself before a file that only describes its types
    for key in ["source", "main", "module", "types", "typings"] {
        let Some(field) = json.get(key).and_then(|v| v.as_str()) else { continue };
        let plain = field.trim_start_matches("./");
        tried.push(plain.to_string());
        let plain =
            ["d.ts", "js", "cjs", "mjs"].iter().find_map(|e| plain.strip_suffix(&format!(".{e}"))).unwrap_or(plain);
        tried.push(plain.to_string());
        for built in ["dist/", "lib/", "build/", "out/"] {
            if let Some(rest) = plain.strip_prefix(built) {
                tried.push(rest.to_string());
                tried.push(format!("src/{rest}"));
            }
        }
    }
    tried.extend(["index", "src/index", "lib/index"].map(String::from));
    tried.iter().find_map(|base| script_at(&clean(&join(dir, base)), scripts))
}

/// The script file for a path written without its ending, or a folder with an `index` file
pub fn script_at(path: &str, scripts: &BTreeSet<&str>) -> Option<String> {
    // A file that only describes the types of JavaScript code comes after that code.
    const ENDINGS: [&str; 10] = ["", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".d.ts"];
    for ending in ENDINGS {
        let p = format!("{path}{ending}");
        if scripts.contains(p.as_str()) {
            return Some(p);
        }
    }
    ENDINGS[1..].iter().map(|e| join(path, &format!("index{e}"))).find(|p| scripts.contains(p.as_str()))
}

/// `a/./b/../c` is `a/c`. Paths that go above the repository keep their `..`.
pub fn clean(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if out.last().is_some_and(|l| *l != "..") => {
                out.pop();
            }
            _ => out.push(part),
        }
    }
    out.join("/")
}

/// JSON with comments and trailing commas, as `tsconfig.json` allows
pub fn loose_json(text: &str) -> serde_json::Value {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_text = false;
    while let Some(c) = chars.next() {
        if in_text {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_text = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_text = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            _ => out.push(c),
        }
    }
    // Trailing commas
    let mut clean = String::with_capacity(out.len());
    let bytes: Vec<char> = out.chars().collect();
    let mut in_text = false;
    for (i, c) in bytes.iter().enumerate() {
        if *c == '"' && (i == 0 || bytes[i - 1] != '\\') {
            in_text = !in_text;
        }
        if *c == ','
            && !in_text
            && bytes[i + 1..].iter().find(|c| !c.is_whitespace()).is_some_and(|n| *n == '}' || *n == ']')
        {
            continue;
        }
        clean.push(*c);
    }
    serde_json::from_str(&clean).unwrap_or_default()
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
    fn json_with_comments() {
        let json = loose_json("{ // a\n \"a\": \"x//y\", /* b */ \"c\": [1, 2,], }");
        assert_eq!(json["a"], "x//y");
        assert_eq!(json["c"][1], 2);
        assert_eq!(clean("a/./b/../c"), "a/c");
        assert_eq!(clean("../a"), "../a");
    }

    #[test]
    fn test_files() {
        assert!(is_test("tests/a.py") && is_test("app/test_x.py") && is_test("app/conftest.py"));
        assert!(!is_test("app/contest.py") && !is_test("app/latest/x.py"));
        assert!(is_test("src/a.spec.ts") && is_test("e2e/a.ts") && !is_test("src/testing.ts"));
        assert!(is_built("dist/a.js") && !is_built("src/a.ts") && !is_built("dist"));
    }
}
