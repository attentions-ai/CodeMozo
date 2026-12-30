//! Finds the repositories and reads every file in them. Never runs or changes anything.

use crate::cache::Cache;
use crate::facts::{Expr, ExprKind, Module, Stmt};
use crate::fast::HashMap;
use crate::format::{Config, Format};
use crate::lists::{self, Entry};
use crate::lang::powerbuilder::pbl;
use crate::lang::{csharp, golang, java, powerbuilder, python};
use crate::secrets;
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use std::borrow::Cow;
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
pub use crate::lang::Lang;

pub struct World {
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    pub lists: Vec<List>,
    /// Files of the formats that say how code runs, as `.env` and Docker Compose
    pub configs: Vec<ConfigFile>,
    /// The stages of each Dockerfile and the images that they start from, by its repository and
    /// its path there
    pub bases: HashMap<(RepoId, String), Vec<(Option<String>, Option<String>)>>,
    /// Where each repository is on the disk
    pub roots: Vec<PathBuf>,
    /// Every file that the map can depend on, as it was when it was read
    pub sources: Vec<Source>,
}

/// A file as it was when the world was read, to see later whether it changed
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub repo: RepoId,
    /// Path inside the repository, with `/`
    pub path: String,
    pub size: u64,
    /// When it was last written, in nanoseconds
    pub modified: i64,
    /// The hash of its text, for a file of code. Other files are told apart by size and time.
    pub hash: Option<String>,
}

/// The size of a file and when it was last written, in nanoseconds
pub fn stamp(path: &Path) -> Option<(u64, i64)> {
    let meta = path.metadata().ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), modified.as_nanos() as i64))
}

/// Whether the map can depend on a file, by its path in the repository: code, a format that is
/// read, a list of addresses, or a file that says what a project is and asks for
pub fn matters(inside: &str) -> bool {
    let name = inside.rsplit('/').next().unwrap_or(inside);
    let ending = name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase());
    Lang::of(inside).is_some()
        || Format::claiming(inside).next().is_some()
        || crate::lang::c::is_header(inside)
        || crate::clients::is_settings(name)
        || matches!(&*ending, "yaml" | "yml" | "csproj" | "pbl" | "pbt" | "pbproj")
        || matches!(name, "go.mod" | "Cargo.toml" | "setup.cfg" | "pyproject.toml" | "package.json" | "jsconfig.json" | "packages.config")
        || matches!(name, "pom.xml" | "build.gradle" | "build.gradle.kts" | "sfdx-project.json" | "composer.json" | "mix.exs")
        || name.starts_with("requirements") && name.ends_with(".txt")
        || name.starts_with("tsconfig") && name.ends_with(".json")
}

/// The files below a repository that are looked at, in the order of their paths
pub fn walk(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) && !is_vendor(e.path()))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect();
    paths.sort();
    paths
}

/// The repositories that these folders hold, by name: each folder is one repository if it holds
/// `.git`, else a folder of repositories. Those whose name does not start with `only` are left out.
pub fn repositories(folders: &[PathBuf], only: &str) -> Result<BTreeMap<String, PathBuf>> {
    let mut roots: BTreeMap<String, PathBuf> = BTreeMap::new();
    for folder in folders {
        let found = if folder.join(".git").exists() {
            vec![full(folder)?]
        } else {
            let entries = folder.read_dir().with_context(|| format!("cannot read {}", folder.display()))?;
            let mut found = Vec::new();
            for entry in entries {
                let entry = entry?;
                // A link to a repository counts, so a folder of links can pick which ones to map.
                if entry.path().is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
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
    Ok(roots)
}

/// A file of settings or services, and what it holds
pub struct ConfigFile {
    pub repo: RepoId,
    pub path: String,
    pub format: Format,
    pub config: Config,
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
    /// PowerBuilder: the libraries of each target, in the order that PowerBuilder looks in them
    pub pb_targets: Vec<Vec<String>>,
    /// Rust: the name and the root file of each library crate, from `Cargo.toml`
    pub rust_crates: Vec<(String, String)>,
    /// Dart: the packages, each with a `pubspec.yaml`
    pub dart_packages: Vec<DartPackage>,
    /// Clients that a tool writes from a contract when the code is built, as orval's
    pub clients: Vec<crate::clients::Client>,
}

/// A Dart package that a repository holds
#[derive(Debug, Clone, PartialEq)]
pub struct DartPackage {
    /// The name in `package:name/x.dart`
    pub name: String,
    /// The folder of its `pubspec.yaml`. Others import the files of its `lib` folder.
    pub dir: String,
    /// The packages it asks for, to use or to test with
    pub needs: BTreeSet<String>,
}

/// A .NET or Java project: the folder of its build file, and the folders of the projects it refers to
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    pub dir: String,
    pub refers_to: Vec<String>,
    /// .NET: the namespace that the project's Razor components are in
    pub space: String,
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
    /// Rust: the path of a module written inside the file, as `x::y`, which is read as a file of
    /// its own with the same path. Empty for the file itself.
    pub within: String,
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
    load_with(folders, only, None, false)
}

/// As [`load`]. A file whose facts the cache holds is not read again. With `hide`, what looks like a
/// password is taken out of each text before anything reads it, so that no map and no cache holds it.
pub fn load_with(folders: &[PathBuf], only: &str, cache: Option<&Cache>, hide: bool) -> Result<World> {
    // Code that a program writes, as SQL built from thousands of strings, can be nested deeper
    // than a thread's usual stack allows.
    let pool = rayon::ThreadPoolBuilder::new().stack_size(READING_STACK).build()?;
    pool.install(|| load_all(folders, only, cache, hide))
}

/// The stack of each thread that reads files
const READING_STACK: usize = 256 << 20;

/// Tools that write code from a contract, by the mark that they put at the top of each file they write
const MADE_BY: [(&str, &str); 1] = [("auto-generated by @hey-api/openapi-ts", "hey-api")];

/// The tool that wrote a file, as its first lines say
fn made_by(source: &str) -> Option<&'static str> {
    let start = source.char_indices().nth(400).map_or(source, |(i, _)| &source[..i]);
    MADE_BY.iter().find(|(mark, _)| start.contains(mark)).map(|(_, tool)| *tool)
}

/// Whether this can be the name of a setting. The map keeps the names, and a mistake in a file can
/// put a password there, as `- postgres://sam:x@db` or `- DB_PASSWORD x` in Docker Compose.
fn is_name(name: &str, format: Format) -> bool {
    // Only a key of a program's own file can have a space, as `"Main Db"`. A variable has none.
    let of_program = matches!(format, Format::AppSettings | Format::SpringYaml | Format::SpringProperties);
    (of_program || !name.contains(char::is_whitespace)) && !name.contains(secrets::HIDDEN) && secrets::find(name, false).is_empty()
}

/// The contract that a tool wrote a file from. The tools of Protobuf say it in the first lines of the
/// code they write, as `// source: harbor/ship.proto`.
fn made_from(source: &str) -> Option<String> {
    let named = |line: &str| line.trim_start_matches(['/', '#', ' ']).strip_prefix("source: ").map(|path| path.trim().to_string());
    source.lines().take(40).find_map(named).filter(|path| path.ends_with(".proto"))
}

fn load_all(folders: &[PathBuf], only: &str, cache: Option<&Cache>, hide: bool) -> Result<World> {
    let roots = repositories(folders, only)?;
    let shown = |path: &str, text: String| if hide { secrets::hide(&text, secrets::settings(path)) } else { text };
    let mut world = World { repos: Vec::new(), files: Vec::new(), lists: Vec::new(), configs: Vec::new(), bases: HashMap::default(), roots: Vec::new(), sources: Vec::new() };
    let listed: Vec<(String, PathBuf, Vec<PathBuf>)> = roots
        .into_iter()
        .map(|(name, root)| {
            let paths = walk(&root);
            (name, root, paths)
        })
        .collect();
    // Apex ignores case, so each name is written the way the code declares it, in every repository.
    let apex: Vec<&PathBuf> = listed.iter().flat_map(|(_, _, paths)| paths.iter().filter(|p| java::is_apex(p))).collect();
    let sources: Vec<String> = apex.par_iter().map(|p| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()).collect();
    let spellings = java::apex_spellings(&sources);
    let apex_given = spellings.fingerprint();
    // PowerBuilder ignores case too. Its objects are read first, from files and from libraries.
    let mut powerbuilder: Vec<Vec<(String, String)>> = listed.par_iter().map(|(_, root, paths)| powerbuilder_sources(root, paths)).collect();
    // A DataWindow holds no PowerScript, so it spells no name.
    let scripts = powerbuilder.iter().flatten().filter(|(path, _)| !path.to_ascii_lowercase().ends_with(".srd"));
    let pb_spellings = powerbuilder::spellings(scripts.map(|(_, s)| s.as_str()));
    let pb_given = format!("{:?}", pb_spellings.iter().collect::<BTreeMap<_, _>>());
    // C: the macros that tree-sitter must see through, from the `#define`s of all the code
    let c_files: Vec<&PathBuf> = listed
        .iter()
        .flat_map(|(_, _, paths)| {
            paths.iter().filter(|p| p.extension().is_some_and(|e| e == "c" || e == "h") || crate::lang::c::is_cpp(&p.to_string_lossy()) || crate::lang::c::is_header(&p.to_string_lossy()))
        })
        .collect();
    let c_sources: Vec<String> = c_files.par_iter().map(|p| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()).collect();
    let c_paths: Vec<String> = c_files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let macros = crate::lang::c::macros(c_paths.iter().map(String::as_str).zip(c_sources.iter().map(String::as_str)));
    drop(c_sources);
    let macros_given = macros.fingerprint();
    // Where each repository is, to know which one a config file names
    let homes: Vec<PathBuf> = listed.iter().map(|(_, root, _)| full(root).unwrap_or_else(|_| root.clone())).collect();
    for (at, (name, root, paths)) in listed.into_iter().enumerate() {
        let repo = world.repos.len();
        let (go_mods, go_offers, go_needs, go_projects) = go_modules(&root, &paths);
        let swift_targets = swift_targets(&root, &paths);
        let headers = headers(&paths);
        // What a reader gets from other files. It is part of the key that a file's facts are kept under.
        let (go_given, swift_given) = (format!("{go_mods:?}"), format!("{swift_targets:?}"));
        let given = |lang: Lang| match lang {
            Lang::Go => go_given.as_str(),
            Lang::Swift => swift_given.as_str(),
            Lang::Apex => apex_given.as_str(),
            Lang::C | Lang::Cpp => macros_given.as_str(),
            _ => "",
        };
        let read: Vec<(Vec<File>, Source)> = paths
            .par_iter()
            .filter_map(|p| {
                let path = relative(&root, p);
                let lang = Lang::of(&path)?;
                let lang = if lang == Lang::C && path.ends_with(".h") { headers } else { lang };
                (!(lang.spec().skip)(&path, p)).then_some((p, path, lang))
            })
            .map(|(p, path, lang)| -> Result<(Vec<File>, Source)> {
                let (size, modified) = stamp(p).unwrap_or_default();
                let bytes = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
                let hash = crate::cache::hash(&bytes);
                let source = String::from_utf8_lossy(&bytes);
                let source = if hide { Cow::Owned(shown(&path, source.into_owned())) } else { source };
                let source = source.trim_start_matches('\u{feff}');
                let spec = lang.spec();
                let read = || -> Result<Vec<(String, Module)>> {
                    let cx = crate::lang::Context { path: &path, repo: &name, go_mods: &go_mods, swift_targets: &swift_targets, macros: &macros, apex: &spellings };
                    let mut modules = (spec.read)(source, &cx)?;
                    // SQL in the strings of the code
                    if spec.finds_sql {
                        modules.iter_mut().for_each(|(_, module)| crate::lang::sql::find(module));
                    }
                    // The quoted keys of the rows that a query gives
                    if lang == Lang::Python {
                        modules.iter_mut().for_each(|(_, module)| crate::lang::sql::row_keys(module));
                    }
                    Ok(modules)
                };
                let modules = match cache {
                    Some(cache) => {
                        let lang_name = format!("{lang:?}");
                        let key = crate::cache::key(&[b"code", lang_name.as_bytes(), name.as_bytes(), path.as_bytes(), given(lang).as_bytes(), hash.as_bytes(), if hide { b"hidden" } else { b"" }]);
                        match cache.get(&key) {
                            Some(kept) => kept,
                            None => {
                                let modules = read()?;
                                cache.put(&key, &modules);
                                modules
                            }
                        }
                    }
                    None => read()?,
                };
                let made_by = made_by(source);
                let made_from = made_from(source);
                let file = |(within, mut module): (String, Module)| {
                    module.made_by = made_by;
                    module.made_from = made_from.clone();
                    File { repo, is_test: is_test(&path) || module.test, path: path.clone(), module, lang, within }
                };
                let files = modules.into_iter().map(file).collect();
                Ok((files, Source { repo, path: path.clone(), size, modified, hash: Some(hash) }))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut hashed: BTreeSet<String> = BTreeSet::new();
        let mut files: Vec<File> = Vec::new();
        for (read, source) in read {
            files.extend(read);
            hashed.insert(source.path.clone());
            world.sources.push(source);
        }
        rust_test_files(&mut files);
        // The other files that the map can depend on, by their size and time
        for path in &paths {
            let inside = relative(&root, path);
            if matters(&inside) && !hashed.contains(&inside) {
                let (size, modified) = stamp(path).unwrap_or_default();
                world.sources.push(Source { repo, path: inside, size, modified, hash: None });
            }
        }
        // The whole path, so that the map still finds the code from another working folder.
        world.roots.push(full(&root).or_else(|_| std::path::absolute(&root)).unwrap_or_else(|_| root.clone()));
        let files: Vec<File> = files
            .into_iter()
            .chain(std::mem::take(&mut powerbuilder[at]).into_par_iter().map(|(path, source)| {
                let source = shown(&path, source);
                let kind = path.rsplit_once('.').map_or(String::new(), |(_, k)| k.to_ascii_lowercase());
                let key = cache.map(|_| crate::cache::key(&[b"powerbuilder", kind.as_bytes(), pb_given.as_bytes(), source.as_bytes()]));
                let module = match cache.zip(key.as_ref()).and_then(|(cache, key)| cache.get(key)) {
                    Some(kept) => kept,
                    None => {
                        let module = powerbuilder::read(&source, &kind, &pb_spellings)?;
                        if let (Some(cache), Some(key)) = (cache, key.as_ref()) {
                            cache.put(key, &module);
                        }
                        module
                    }
                };
                Ok(File { repo, is_test: is_test(&path), path, module, lang: Lang::PowerBuilder, within: String::new() })
            }).collect::<Result<Vec<_>>>()?)
            .collect();
        for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "yaml" || e == "yml")) {
            let inside = relative(&root, path);
            if is_test(&inside) || path.metadata().is_ok_and(|m| m.len() > LARGEST_LIST) {
                continue;
            }
            let entries = std::fs::read_to_string(path).map(|text| lists::read(&shown(&inside, text))).unwrap_or_default();
            if !entries.is_empty() {
                world.lists.push(List { repo, path: inside, entries });
            }
        }
        for path in &paths {
            let inside = relative(&root, path);
            let size = path.metadata().map_or(0, |m| m.len());
            let fits = |format: &Format| size <= format.spec().largest;
            if is_test(&inside) || !Format::claiming(&inside).any(|f| fits(&f)) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path).map(|text| shown(&inside, text)) else { continue };
            // A file may start with the mark of its byte order, which is not part of the text.
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            // The first format that finds something in the file
            let read = |format: Format| {
                let mut config = (format.spec().read)(text);
                config.settings.retain(|s| is_name(&s.name, format));
                Some((format, config)).filter(|(_, c)| *c != Config::default())
            };
            let Some((format, mut config)) = Format::claiming(&inside).filter(fits).find_map(read) else { continue };
            // What an image starts from belongs to the services built from it. It makes no file of the map.
            let bases = std::mem::take(&mut config.bases);
            if !bases.is_empty() {
                world.bases.insert((repo, inside.clone()), bases);
                if config == Config::default() {
                    continue;
                }
            }
            let folder = path.parent().unwrap_or(&root);
            for service in &mut config.services {
                let build = service.build.iter_mut().chain(service.context.iter_mut()).chain(service.dockerfile.iter_mut());
                let mounts = service.mounts.iter_mut().map(|(place, _)| place);
                for place in build.chain(service.env_files.iter_mut()).chain(mounts).chain(service.extends.iter_mut().filter_map(|(file, _)| file.as_mut())) {
                    place.found = found(&homes, folder, &place.path);
                }
            }
            // The paths of a contract that another file of the repository writes
            let mut read: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
            for part in std::mem::take(&mut config.elsewhere) {
                let Ok(other) = full(&folder.join(&part.file)) else { continue };
                let small = |p: &Path| p.metadata().is_ok_and(|m| m.len() <= format.spec().largest);
                let text = read.entry(other.clone()).or_insert_with(|| Some(&other).filter(|p| p.starts_with(&root) && small(p)).and_then(|p| std::fs::read_to_string(p).ok()).map(|text| shown(&part.file, text)));
                if let Some(text) = text {
                    config.operations.extend(crate::format::openapi::read_elsewhere(&part, text));
                }
            }
            world.configs.push(ConfigFile { repo, path: inside, format, config });
        }
        let (offers, needs) = packaging(&root, &paths, &files);
        let (packages, npm_needs, aliases) = npm(&root, &paths, &files);
        let (mut build_offers, mut build_needs, mut build_projects) = dotnet(&root, &paths);
        let mut files = files;
        views(&mut files, &build_projects);
        let go = (go_offers, go_needs, go_projects);
        let (pb_offers, pb_needs, pb_projects, pb_targets) = powerbuilder_targets(&root, &paths, &files);
        let pb = (pb_offers, pb_needs, pb_projects);
        for (offers, needs, projects) in [java_builds(&root, &paths), composer(&root, &paths), mix(&root, &paths), salesforce(&paths), go, pb] {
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
            pb_targets,
            rust_crates: cargo_crates(&root, &paths),
            dart_packages: pubspecs(&root, &paths),
            clients: clients(&root, &paths, &homes),
        });
        world.files.extend(files);
    }
    // The file of a gateway counts when a gateway gets it, and says nothing of the code otherwise.
    let got: BTreeSet<usize> = world.configs.iter().flat_map(|c| &c.config.services).filter(|s| crate::services::may_be_gateway(&world, s)).flat_map(|s| crate::services::gateway_files(&world, s)).collect();
    let mut at = 0..;
    world.configs.retain(|c| at.next().is_some_and(|at| c.format != Format::Gateway || got.contains(&at)));
    // Go: an import is known by the name that its package gives itself.
    let go_names: std::collections::HashMap<String, String> =
        world.files.iter().filter_map(|f| f.module.package.clone()).filter(|(path, _)| !path.ends_with("_test")).collect();
    for file in world.files.iter_mut().filter(|f| f.lang == Lang::Go) {
        golang::name_imports(&mut file.module, &go_names);
    }
    Ok(world)
}

/// Razor: the `@using`, `@inject` and `@namespace` of a `_ViewImports.cshtml` count in the views of
/// its folder and the folders below it, as those of an `_Imports.razor` do in components. A view is
/// in the namespace that they give, with the folders below it, and a component in that of its
/// project's folder if none does.
fn views(files: &mut [File], projects: &[Project]) {
    struct Gives {
        dir: String,
        component: bool,
        uses: Vec<Stmt>,
        fields: Vec<Stmt>,
        space: String,
    }
    let dir_of = |path: &str| path.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    let below = |dir: &str, top: &str| -> Option<String> {
        let rest = if top.is_empty() { dir } else { dir.strip_prefix(top)?.strip_prefix('/').or(dir.strip_prefix(top).filter(|r| r.is_empty()))? };
        Some(rest.replace('/', "."))
    };
    let join = |space: &str, rest: &str| [space, rest].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(".");
    let fields = |m: &Module| -> Vec<Stmt> {
        let Some(Stmt::Class(c)) = m.body.iter().find(|s| matches!(s, Stmt::Class(_))) else { return Vec::new() };
        let injected = |s: &&Stmt| matches!(s, Stmt::Assign { targets, hint: Some(_), .. } if !matches!(&targets[..], [Expr { kind: ExprKind::Name(n), .. }] if n == "Model"));
        c.body.iter().filter(injected).cloned().collect()
    };
    let gives: Vec<Gives> = files
        .iter()
        .filter(|f| f.path.ends_with("/_ViewImports.cshtml") || f.path.ends_with("/_Imports.razor") || matches!(f.path.as_str(), "_ViewImports.cshtml" | "_Imports.razor"))
        .map(|f| Gives {
            dir: dir_of(&f.path),
            component: f.path.ends_with(".razor"),
            uses: f.module.body.iter().filter(|s| matches!(s, Stmt::From { .. })).cloned().collect(),
            fields: fields(&f.module),
            space: f.module.spaces.first().map(|s| s.1.clone()).unwrap_or_default(),
        })
        .collect();
    for file in files.iter_mut().filter(|f| f.lang == Lang::CSharp && csharp::is_view(&f.path)) {
        let component = file.path.ends_with(".razor");
        let dir = dir_of(&file.path);
        let project = projects.iter().filter(|p| p.dir.is_empty() || file.path.starts_with(&format!("{}/", p.dir))).max_by_key(|p| p.dir.len());
        let top = project.map_or("", |p| p.dir.as_str());
        let mut around: Vec<&Gives> = gives.iter().filter(|g| g.component == component && g.dir.len() >= top.len() && below(&dir, &g.dir).is_some()).collect();
        around.sort_by_key(|g| g.dir.len());
        let own = file.module.spaces.first().map(|s| s.1.clone()).unwrap_or_default();
        let space = if !own.is_empty() {
            own
        } else if let Some(g) = around.iter().rev().find(|g| !g.space.is_empty()) {
            join(&g.space, &below(&dir, &g.dir).unwrap_or_default())
        } else if let Some(p) = project.filter(|_| component) {
            join(&p.space, &below(&dir, &p.dir).unwrap_or_default())
        } else {
            String::new()
        };
        if let Some(first) = file.module.spaces.first_mut() {
            first.1 = space.clone();
        }
        // The namespaces around come first, the innermost first, then the imports, outermost first.
        let mut front = Vec::new();
        let mut name = space.as_str();
        while !name.is_empty() {
            front.push(Stmt::From { dotted: name.to_string(), up: 0, names: Vec::new(), all: true, line: 1 });
            name = name.rsplit_once('.').map_or("", |(up, _)| up);
        }
        // What the imports files give has no place in the view.
        for g in &around {
            front.extend(g.uses.iter().cloned().map(|mut s| {
                if let Stmt::From { line, .. } = &mut s {
                    *line = 0;
                }
                s
            }));
        }
        let mut injected: Vec<Stmt> = around.iter().flat_map(|g| g.fields.iter().cloned()).collect();
        for stmt in &mut injected {
            if let Stmt::Assign { targets, hint, value } = stmt {
                targets.iter_mut().chain(hint.iter_mut()).chain(value.iter_mut()).for_each(Expr::unplace);
            }
        }
        if let Some(Stmt::Class(c)) = file.module.body.iter_mut().find(|s| matches!(s, Stmt::Class(_))) {
            c.body.splice(0..0, injected);
        }
        file.module.body.splice(0..0, front);
    }
}

/// PowerBuilder: the source of each object of a repository, from `.sr?` files and from `.pbl`
/// libraries. An object of a library is `library.pbl/w_main.srw`. It is left out when the repository
/// also has it as a file, which is what source control keeps: in the library's own source folder, or
/// in a folder that belongs to no library.
fn powerbuilder_sources(root: &Path, paths: &[PathBuf]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = paths
        .iter()
        .filter(|p| Lang::of(&p.to_string_lossy()) == Some(Lang::PowerBuilder))
        .filter_map(|p| Some((relative(root, p), decode(&std::fs::read(p).ok()?))))
        .collect();
    let object = |path: &str| path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let exported: BTreeSet<(Option<String>, String)> =
        out.iter().map(|(path, _)| (pb_library(path).map(|(_, key)| key), object(path))).collect();
    for library in paths.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pbl"))) {
        let Ok(data) = std::fs::read(library) else { continue };
        let inside = relative(root, library);
        let key = inside.to_lowercase();
        for entry in pbl::sources(&data) {
            let kind = entry.name.rsplit_once('.').map_or(String::new(), |(_, k)| k.to_ascii_lowercase());
            let name = entry.name.to_lowercase();
            let kept = [Some(key.clone()), None].into_iter().any(|at| exported.contains(&(at, name.clone())));
            if (powerbuilder::SCRIPT_KINDS.contains(&kind.as_str()) || kind == powerbuilder::DATAWINDOW) && !kept {
                out.push((format!("{inside}/{}", entry.name), entry.source));
            }
        }
    }
    out
}

/// PowerBuilder: the library that holds an object, from its path: the folder, and the library's path
/// in lower case. An object is inside `app.pbl/`, a library file or folder, or inside
/// `ws_objects/app.pbl.src/`, where source control keeps the objects of `app.pbl`.
pub fn pb_library(path: &str) -> Option<(String, String)> {
    let lower = path.to_lowercase();
    let end = lower.rfind(".pbl.src/").map(|at| at + ".pbl.src".len()).or_else(|| lower.rfind(".pbl/").map(|at| at + ".pbl".len()))?;
    let dir = path[..end].to_string();
    let key = lower[..end].trim_end_matches(".src");
    let key = match key.rsplit_once("ws_objects/") {
        Some((before, after)) if lower[..end].ends_with(".src") => format!("{before}{after}"),
        _ => key.to_string(),
    };
    Some((dir, key))
}

/// PowerBuilder: each library is a project, which sees the libraries of the targets that list it.
/// A target is a `.pbt` file, whose `LibList` names its libraries, or a `.pbproj` file. A library that
/// a target lists from outside the repository is asked for by its file name, which the repository
/// that has it offers.
fn powerbuilder_targets(root: &Path, paths: &[PathBuf], files: &[File]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>, Vec<Vec<String>>) {
    // The libraries that hold code, by their path in lower case
    let mut libraries: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in files.iter().filter(|f| f.lang == Lang::PowerBuilder) {
        if let Some((dir, key)) = pb_library(&file.path) {
            libraries.entry(key).or_default().insert(dir);
        }
    }
    let file_name = |key: &str| key.rsplit('/').next().unwrap_or(key).to_string();
    let offers: BTreeSet<String> = libraries.keys().map(|k| file_name(k)).collect();
    let mut needs = BTreeSet::new();
    let mut targets: Vec<Vec<String>> = Vec::new();
    for path in paths {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext != "pbt" && ext != "pbproj" {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let text = decode(&bytes);
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(d, _)| d);
        let listed: Vec<String> = match ext.as_str() {
            "pbt" => text
                .lines()
                .find_map(|l| l.trim().strip_prefix("LibList").or_else(|| l.trim().strip_prefix("liblist")))
                .map(|l| l.trim().trim_end_matches(';').trim().trim_matches('"').split(';').map(str::to_string).collect())
                .unwrap_or_default(),
            _ => text.split("<Library ").filter_map(|l| l.split("Path=\"").nth(1)?.split('"').next().map(str::to_string)).collect(),
        };
        let mut target = Vec::new();
        for library in listed {
            let library = library.replace("\\\\", "/").replace('\\', "/");
            let library = library.trim();
            if library.is_empty() {
                continue;
            }
            let wanted = normal(&join(dir, library)).to_lowercase();
            // A library outside the repository, as `C:/pfc/pfcmain.pbl`, by its name if only one has it
            let key = match libraries.contains_key(&wanted) {
                true => Some(wanted),
                false => {
                    let name = library.rsplit('/').next().unwrap_or(library).to_lowercase();
                    let mut same = libraries.keys().filter(|k| k.rsplit('/').next() == Some(name.as_str()));
                    match (same.next(), same.next()) {
                        (Some(one), None) => Some(one.clone()),
                        (None, _) => {
                            needs.insert(name);
                            None
                        }
                        _ => None,
                    }
                }
            };
            target.extend(key);
        }
        if !target.is_empty() {
            targets.push(target);
        }
    }
    let mut projects = Vec::new();
    for (key, dirs) in &libraries {
        let mut sees: BTreeSet<&String> = BTreeSet::new();
        for target in targets.iter().filter(|t| t.contains(key)) {
            sees.extend(target.iter().filter(|k| *k != key));
        }
        let refers_to: Vec<String> = sees.into_iter().flat_map(|k| libraries[k].iter().cloned()).collect();
        for dir in dirs {
            projects.push(Project { dir: dir.clone(), refers_to: refers_to.clone(), ..Default::default() });
        }
    }
    (offers, needs, projects, targets)
}

/// A path without `.` and `..`
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The text of a PowerBuilder file: UTF-16 with a byte order mark, UTF-8, or else the Windows code
/// page of an old export, read as Latin-1
fn decode(bytes: &[u8]) -> String {
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => {
            let (pairs, _) = rest.as_chunks::<2>();
            String::from_utf16_lossy(&pairs.iter().map(|p| u16::from_le_bytes(*p)).collect::<Vec<_>>())
        }
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    };
    text.trim_start_matches('\u{feff}').to_string()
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
        projects.push(Project { dir: dir.clone(), refers_to, ..Default::default() });
    }
    let mods = found.iter().map(|(d, m, _)| (d.clone(), m.clone())).collect();
    let offers = found.iter().map(|(_, m, _)| m.clone()).collect();
    let needs = found.into_iter().flat_map(|(.., n)| n).collect();
    (mods, offers, needs, projects)
}

/// Swift: the folder and module name of each SwiftPM target whose `path:` names its folder, as
/// `.target(name: "JettyCleats", path: "Sources/Cleats")`, from each `Package.swift`. SwiftPM runs a
/// manifest as Swift code; here it is only read as text. A target without a `path:` is in the folder
/// of its name, which the Swift reader finds without this.
fn swift_targets(root: &Path, paths: &[PathBuf]) -> Vec<(String, String)> {
    let is_manifest = |p: &&PathBuf| {
        p.file_name().map(|n| n.to_string_lossy()).is_some_and(|n| n == "Package.swift" || n.starts_with("Package@swift") && n.ends_with(".swift"))
    };
    let mut manifests: Vec<&PathBuf> = paths.iter().filter(is_manifest).collect();
    manifests.sort();
    let mut out: Vec<(String, String)> = Vec::new();
    for path in manifests {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let at = relative(root, path);
        let dir = at.rsplit_once('/').map_or("", |(d, _)| d);
        for (name, folder) in manifest_targets(&text) {
            let folder = normal(&join_path(dir, &folder));
            if !out.iter().any(|(f, _)| *f == folder) {
                out.push((folder, name));
            }
        }
    }
    out
}

/// The targets of a `Package.swift` that name their folder: their name and `path:`, each written as
/// plain text. The `name:` of a product or of a dependency is not a target's, and a target that a
/// helper of the manifest makes counts only where it calls SwiftPM with plain text.
fn manifest_targets(text: &str) -> Vec<(String, String)> {
    let code = without_swift_comments(text);
    let mut found: Vec<(usize, String, String)> = Vec::new();
    for kind in [".target(", ".testTarget(", ".executableTarget(", ".macro(", ".plugin("] {
        let mut from = 0;
        while let Some(at) = code[from..].find(kind) {
            let open = from + at + kind.len() - 1;
            from = open + 1;
            let args = call_arguments(&code, open);
            let value = |label: &str| {
                args.iter().find_map(|a| {
                    let (l, v) = a.split_once(':')?;
                    if l.trim() != label {
                        return None;
                    }
                    let v = v.trim().strip_prefix('"')?.strip_suffix('"')?;
                    (!v.is_empty() && !v.contains(['"', '\\'])).then(|| v.to_string())
                })
            };
            if let (Some(name), Some(path)) = (value("name"), value("path")) {
                found.push((open, name, path));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, name, path)| (name, path)).collect()
}

/// Swift code with its comments as spaces, so that only code is read
fn without_swift_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut string = false;
    while let Some(c) = chars.next() {
        if string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' | '\n' => string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                out.push(' ');
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                    out.push(' ');
                }
            }
            ('/', Some('*')) => {
                out.push(' ');
                let mut last = ' ';
                for n in chars.by_ref() {
                    out.push(if n == '\n' { '\n' } else { ' ' });
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The arguments of the call whose `(` is at `open`, each as its text
fn call_arguments(code: &str, open: usize) -> Vec<&str> {
    let bytes = code.as_bytes();
    let mut args = Vec::new();
    let (mut depth, mut start, mut string) = (0usize, open + 1, false);
    let mut i = open;
    while i < bytes.len() {
        let b = bytes[i];
        if string {
            match b {
                b'\\' => i += 1,
                b'"' | b'\n' => string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => string = true,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth <= 1 => {
                args.push(&code[start..i]);
                return args;
            }
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 1 => {
                args.push(&code[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    args
}

/// Rust: the library crate of each `Cargo.toml`, by the name that code uses for it, and its root
/// file: `[lib] path`, or `src/lib.rs`
fn cargo_crates(root: &Path, paths: &[PathBuf]) -> Vec<(String, String)> {
    let inside: BTreeSet<String> = paths.iter().map(|p| relative(root, p)).collect();
    let mut out = Vec::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "Cargo.toml")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let at = relative(root, path);
        let dir = at.rsplit_once('/').map_or("", |(d, _)| d);
        let (mut section, mut package, mut lib_name, mut lib_path) = (String::new(), None, None, None);
        for line in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()) {
            if line.starts_with('[') {
                section = line.trim_matches(['[', ']']).trim().to_string();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim().trim_matches('"').to_string();
            match (section.as_str(), key.trim()) {
                ("package", "name") => package = Some(value),
                ("lib", "name") => lib_name = Some(value),
                ("lib", "path") => lib_path = Some(value),
                _ => {}
            }
        }
        let Some(package) = package else { continue };
        let name = lib_name.unwrap_or(package).replace('-', "_");
        let file = join_path(dir, lib_path.as_deref().unwrap_or("src/lib.rs"));
        if inside.contains(&file) {
            out.push((name, file));
        }
    }
    out
}

/// Dart: the package of each `pubspec.yaml`
fn pubspecs(root: &Path, paths: &[PathBuf]) -> Vec<DartPackage> {
    let mut out = Vec::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "pubspec.yaml")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let at = relative(root, path);
        let dir = at.rsplit_once('/').map_or("", |(d, _)| d);
        out.extend(pubspec(&text, dir));
    }
    out
}

/// A package from the text of its `pubspec.yaml`: its name, and the packages it asks for
fn pubspec(text: &str, dir: &str) -> Option<DartPackage> {
    let docs = yaml_rust2::YamlLoader::load_from_str(text).ok()?;
    let doc = docs.first()?;
    let name = doc["name"].as_str()?.to_string();
    let mut needs = BTreeSet::new();
    for list in ["dependencies", "dev_dependencies", "dependency_overrides"] {
        let keys = doc[list].as_hash().into_iter().flat_map(|h| h.keys());
        needs.extend(keys.filter_map(|k| k.as_str()).map(str::to_string));
    }
    Some(DartPackage { name, dir: dir.to_string(), needs })
}

/// Rust: a file that the code takes in only for its tests is a file of tests, as `tests.rs` for
/// `#[cfg(test)] mod tests;`, and so is each file that such a file takes in with `mod`. A file
/// that code outside the tests names too is no file of tests. `files` are those of one repository.
fn rust_test_files(files: &mut [File]) {
    let mut at: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (id, f) in files.iter().enumerate().filter(|(_, f)| f.lang == Lang::Rust) {
        at.entry(f.path.clone()).or_default().push(id);
    }
    // Each file of a module, with every file that names it and whether it does so only for the tests
    let mut named: BTreeMap<String, Vec<(usize, bool)>> = BTreeMap::new();
    for (id, f) in files.iter().enumerate().filter(|(_, f)| f.lang == Lang::Rust) {
        for stmt in &f.module.body {
            let Stmt::Import { dotted, known_as: Some(name), line } = stmt else { continue };
            if *line == 0 {
                continue;
            }
            let places = match (dotted.strip_prefix("self."), dotted.strip_prefix(crate::lang::rust::PATH)) {
                (Some(_), _) => crate::lang::rust::module_places(&f.path, &f.within, name),
                (None, Some(path)) => vec![clean(&join_path(f.dir(), path))],
                _ => continue,
            };
            if let Some(child) = places.into_iter().find(|p| at.contains_key(p)) {
                named.entry(child).or_default().push((id, f.module.test_modules.contains(name)));
            }
        }
    }
    // A file of tests makes the files that it takes in files of tests, so go on until nothing changes.
    loop {
        let mut more: Vec<usize> = Vec::new();
        for (child, by) in &named {
            if by.iter().all(|(parent, for_tests)| *for_tests || files[*parent].is_test) {
                more.extend(at[child].iter().copied().filter(|id| !files[*id].is_test));
            }
        }
        if more.is_empty() {
            break;
        }
        more.into_iter().for_each(|id| files[id].is_test = true);
    }
}

fn join_path(dir: &str, path: &str) -> String {
    let path = path.trim_start_matches("./");
    if dir.is_empty() { path.to_string() } else { format!("{dir}/{path}") }
}

/// The packages that Composer or Go copies into a repository: code of others
fn is_vendor(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == "vendor") && (dir.join("autoload.php").is_file() || dir.join("modules.txt").is_file())
}

/// The repository that holds a folder or file that a config file in `folder` names, and its path
/// there. Nothing when it is in none of the repositories read.
/// The clients that the settings of a tool make, as orval's, each with its contract when that is in the
/// code that was read
fn clients(root: &Path, paths: &[PathBuf], homes: &[PathBuf]) -> Vec<crate::clients::Client> {
    let mut out = Vec::new();
    for path in paths {
        let inside = relative(root, path);
        let (dir, name) = inside.rsplit_once('/').unwrap_or(("", &inside));
        if !crate::clients::is_settings(name) || is_built(&inside) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(path) else { continue };
        let folder = path.parent().unwrap_or(root);
        for mut client in crate::clients::read(name, &source) {
            let output = clean(&join(dir, &client.output));
            // `src/api/ships.ts` is `src/api/ships`, as an import names it.
            client.output = match output.rsplit_once('.') {
                Some((base, ending)) if !ending.contains('/') && Lang::of(&output).is_some() => base.to_string(),
                _ => output,
            };
            client.found = if client.contract.contains("://") { None } else { found(homes, folder, &client.contract) };
            client.file = inside.clone();
            out.push(client);
        }
    }
    out
}

fn found(homes: &[PathBuf], folder: &Path, path: &str) -> Option<(RepoId, String)> {
    let target = full(&folder.join(path)).ok()?;
    let (repo, home) = homes.iter().enumerate().filter(|(_, h)| target.starts_with(h)).max_by_key(|(_, h)| h.as_os_str().len())?;
    Some((repo, relative(home, &target)))
}

/// The whole path of a file or folder that is there, with links followed. On Windows the system
/// gives it as `\\?\C:\code`, a form in which `/` and `.` are no longer read as parts of a path, and
/// which is not the start of the same path written as `C:\code`. So that start is taken off.
pub fn full(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        // `\\?\UNC\server\share` has no shorter form that is a path of a disk.
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// A path with `/` between its parts, as the map writes every path. Only Windows writes another.
pub fn slashes(path: &Path) -> String {
    let text = path.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' { text.into_owned() } else { text.replace(std::path::MAIN_SEPARATOR, "/") }
}

pub fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The language of a repository's `.h` headers: Objective-C where it has more files of
/// Objective-C than of C and C++ together, C++ where it has more files of C++ than of C, and C
/// otherwise
fn headers(paths: &[PathBuf]) -> Lang {
    let count = |is: &dyn Fn(&Path) -> bool| paths.iter().filter(|p| is(p)).count();
    let cpp = count(&|p| crate::lang::c::is_cpp(&p.to_string_lossy()));
    let c = count(&|p| p.extension().is_some_and(|e| e == "c"));
    let objc = count(&|p| p.extension().is_some_and(|e| e == "m" || e == "mm"));
    if objc > c + cpp {
        Lang::ObjC
    } else if cpp > c {
        Lang::Cpp
    } else {
        Lang::C
    }
}

fn is_test(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    dir.split('/').any(|d| matches!(d, "tests" | "test" | "__tests__" | "e2e" | "spec") || d.ends_with("Tests") || d.ends_with(".Test"))
        || name == "conftest.py"
        || name.starts_with("test_")
        || name.ends_with("_test.py")
        || name.ends_with("_test.go")
        || name.ends_with("_spec.rb")
        || name.ends_with("_test.rb")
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
        let space = xml_values(&text, "<RootNamespace>", "</RootNamespace>").into_iter().find(|v| !v.contains("$("));
        let space = space.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        projects.push(Project { dir, refers_to, space });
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
        projects.push(Project { dir: dir.clone(), refers_to, ..Default::default() });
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
        projects.push(Project { dir: dir.clone(), refers_to, ..Default::default() });
        if !name.is_empty() {
            offers.insert(name.clone());
        }
        needs.extend(asks.iter().cloned());
    }
    (offers, needs, projects)
}

/// The text without each `<tag>...</tag>`
/// Elixir: the package of each `mix.exs`, and the packages that it asks for. The file is code, so it
/// is read as text and never run.
fn mix(root: &Path, paths: &[PathBuf]) -> (BTreeSet<String>, BTreeSet<String>, Vec<Project>) {
    let mut found: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    for path in paths.iter().filter(|p| p.file_name().is_some_and(|n| n == "mix.exs")) {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let inside = relative(root, path);
        let dir = inside.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let (name, needs) = mix_project(&text);
        found.push((dir, name, needs));
    }
    let mut offers = BTreeSet::new();
    let mut needs = BTreeSet::new();
    let mut projects = Vec::new();
    for (dir, name, asks) in &found {
        let refers_to = found.iter().filter(|(d, n, _)| d != dir && !n.is_empty() && asks.contains(n)).map(|(d, ..)| d.clone()).collect();
        projects.push(Project { dir: dir.clone(), refers_to, ..Default::default() });
        if !name.is_empty() {
            offers.insert(name.clone());
        }
        needs.extend(asks.iter().cloned());
    }
    (offers, needs, projects)
}

/// The name that a `mix.exs` gives its package, as `app: :pier`, and the packages of its `deps`, as
/// `{:wharf_kit, path: "../wharf-kit"}`
fn mix_project(text: &str) -> (String, BTreeSet<String>) {
    let atom = |s: &str| s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>();
    let name = text.split("app:").nth(1).map(|rest| atom(rest.trim_start().trim_start_matches(':'))).unwrap_or_default();
    // The packages are the tuples in the function `deps`, up to the next function.
    let deps = text.find("defp deps").or_else(|| text.find("def deps")).map_or(text, |at| &text[at..]);
    let deps = deps.get(1..).and_then(|rest| rest.find("\n  def")).map_or(deps, |end| &deps[..end + 1]);
    let needs = deps.split("{:").skip(1).map(atom).filter(|n| !n.is_empty()).collect();
    (name, needs)
}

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

pub fn is_built(path: &str) -> bool {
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

    /// Windows gives a whole path in a form that is not the start of the same path written plainly.
    #[test]
    fn the_whole_path_of_windows_is_written_plainly() {
        let plainly = |text: &str| plain(PathBuf::from(text)).to_string_lossy().into_owned();
        assert_eq!(plainly(r"\\?\C:\code\berths"), r"C:\code\berths");
        assert_eq!(plainly(r"\\?\UNC\server\share\berths"), r"\\?\UNC\server\share\berths");
        assert_eq!(plainly(r"C:\code\berths"), r"C:\code\berths");
        assert_eq!(plainly("/code/berths"), "/code/berths");
    }

    #[test]
    fn requirement_lines() {
        assert_eq!(needed("Harbor_Kit[metrics]<=2.0.0  # note"), Some("harbor-kit".into()));
        assert_eq!(needed("-r other.txt"), None);
        assert_eq!(needed("https://example.com/x.whl"), None);
        assert_eq!(needed(""), None);
        assert_eq!(needed("a @ git+https://example.com/a"), Some("a".into()));
    }

    #[test]
    fn swift_targets_that_name_their_folder() {
        let manifest = r#"
// swift-tools-version:5.9
let package = Package(
    name: "jetty-kit",
    products: [.library(name: "JettyCleats", targets: ["JettyCleats"]), .plugin(name: "Tar", targets: ["Tar"])],
    dependencies: [.package(path: "../rope-kit"), .package(url: "https://example.com/a.git", from: "1.0.0")],
    targets: [
        .target(name: "JettyKit"),
        // .target(name: "Old", path: "Sources/Old"),
        .target(
            name: "JettyCleats",
            dependencies: [.product(name: "RopeKit", package: "rope-kit"), .target(name: "JettyKit")],
            path: "Sources/Cleats",
            exclude: ["a, b (c)"]
        ),
        .testTarget(name: "CleatTests", path: "Tests/Cleats"), /* .macro(name: "M", path: "M") */
        .target(name: makeName("x"), path: "Sources/X"),
        .target(name: "Y", path: "Sources/\(y)"),
    ]
)
"#;
        let found = manifest_targets(manifest);
        assert_eq!(found, vec![("JettyCleats".to_string(), "Sources/Cleats".to_string()), ("CleatTests".to_string(), "Tests/Cleats".to_string())]);
        assert_eq!(normal(&join_path("Packages/Dock", "./Sources/Dock/")), "Packages/Dock/Sources/Dock");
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
    fn dart_packages() {
        let text = "name: rope_kit\nenvironment:\n  sdk: ^3.0.0\ndependencies:\n  path: ^1.8.0\n  hawser_kit:\n    path: ../hawser-kit\ndev_dependencies:\n  test: any\n";
        let package = pubspec(text, "packages/rope").unwrap();
        assert_eq!(package.name, "rope_kit");
        assert_eq!(package.dir, "packages/rope");
        assert_eq!(package.needs.iter().collect::<Vec<_>>(), ["hawser_kit", "path", "test"]);
        // A file with no name is no package, and one that is not YAML is none either.
        assert_eq!(pubspec("flutter:\n  uses-material-design: true\n", ""), None);
        assert_eq!(pubspec("name: [", ""), None);
    }

    /// A `mix.exs` names its package by `app:`, and the packages it asks for in `deps`.
    #[test]
    fn mix_project_names_its_package_and_what_it_asks_for() {
        let text = "defmodule Pier.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :pier, deps: deps()]\n  end\n\n  defp deps do\n    [{:wharf_kit, path: \"../wharf-kit\"}, {:plug, \"~> 1.14\"}]\n  end\n\n  defp aliases, do: [{:setup, \"deps.get\"}]\nend\n";
        let (name, needs) = mix_project(text);
        assert_eq!(name, "pier");
        assert_eq!(needs.into_iter().collect::<Vec<_>>(), ["plug", "wharf_kit"]);
        assert_eq!(mix_project("defmodule Umbrella.MixProject do\nend\n"), (String::new(), BTreeSet::new()));
    }

    #[test]
    fn header_languages() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(headers(&paths(&["a/ship.h", "a/ship.c"])), Lang::C);
        assert_eq!(headers(&paths(&["a/ship.h"])), Lang::C);
        assert_eq!(headers(&paths(&["a/Ship.h", "a/Ship.cpp", "a/dock.c"])), Lang::C);
        assert_eq!(headers(&paths(&["a/Ship.h", "a/Ship.cpp", "a/Dock.cc", "a/dock.c"])), Lang::Cpp);
        // Objective-C: `.m` and `.mm` files, more than those of C and C++ together
        assert_eq!(headers(&paths(&["a/Ship.h", "a/Ship.m", "a/Dock.mm", "a/dock.c"])), Lang::ObjC);
        assert_eq!(headers(&paths(&["a/Ship.h", "a/Ship.m", "a/Dock.cpp", "a/Rope.cc"])), Lang::Cpp);
        assert_eq!(headers(&paths(&["a/Ship.h", "a/Ship.m", "a/dock.c"])), Lang::C);
    }

    #[test]
    fn test_files() {
        assert!(is_test("tests/a.py") && is_test("app/test_x.py") && is_test("app/conftest.py"));
        assert!(!is_test("app/contest.py") && !is_test("app/latest/x.py"));
        assert!(is_test("src/a.spec.ts") && is_test("e2e/a.ts") && !is_test("src/testing.ts"));
        assert!(is_test("knot/knot_test.go") && !is_test("knot/knot.go") && !is_test("knot/latest.go"));
        assert!(is_built("dist/a.js") && !is_built("src/a.ts") && !is_built("dist"));
    }
}
