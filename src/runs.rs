//! Links each line of a config file that starts a program to the file of the code that it starts,
//! as a Dockerfile's `CMD ["python", "app/worker.py"]` to `app/worker.py`. Nothing is run: the
//! lines are read as text.
//!
//! A command names a file by its place in the image, never by its name alone. The place is found
//! in the code through the lines that put it there: the folder that `WORKDIR` set, and the files
//! that `COPY` took from the folder that the image is built from. That folder is the one a
//! Compose file gives as the `context` of a service built with the Dockerfile, or else the
//! Dockerfile's own folder, which is only likely.
//!
//! A command starts a file when the file is its program, as `./tools/start.sh`, or when its
//! program is one that runs a file of code, as `python` or `node`, and the file is the word it
//! runs. Any other program is a tool from outside, and gives no link.

use crate::facts::Line;
use crate::format::Image;
use crate::map::{Link, LinkKind, MapSymbol, Unresolved};
use crate::names::{Kind, Names, Step, SymId};
use crate::world::{FileId, RepoId, clean, join};
use crate::fast::{HashMap, HashSet};

#[derive(Default)]
pub struct Followed {
    /// The commands that start something, which come after the symbols of the settings
    pub symbols: Vec<MapSymbol>,
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
}

/// An image that nothing is known of
static NOTHING: Image = Image { dir: String::new(), copies: Vec::new(), entry: None };

/// Why a file that a program runs was not found
const NOT_THERE: &str = "runs: no file of the code is at this place in the image";
const NOT_HERE: &str = "runs: no file of the code is at this path";

/// A folder: its repository and its path there, empty for the whole repository
type Folder = (RepoId, String);

/// What a program runs
#[derive(Debug, PartialEq)]
enum Runs {
    /// The file at this path, which is word number `at` of the program
    File(String, usize),
    /// A module of Python, named with dots as `app.main`: whether it is run itself, as after
    /// `python -m`, and the folder that it is looked for in, when the words move it
    Module(String, bool, Option<String>),
    /// A line of the shell, as after `sh -c`
    Shell(String),
    /// Nothing of the code, or nothing that the words say
    Nothing,
}

/// Words that only say how to start the program that follows them
const BEFORE: [&str; 11] = ["exec", "env", "nohup", "time", "command", "sudo", "tini", "dumb-init", "--", "cross-env", "npx"];

/// Tools of Python that run the words after `run` in the Python of the project, as `uv run`
const WITH_RUN: [&str; 6] = ["uv", "poetry", "pipenv", "pdm", "hatch", "rye"];

/// Programs that run a line of the shell after `-c`, or else a file of it
const SHELLS: [&str; 5] = ["sh", "bash", "zsh", "dash", "ash"];

/// Programs that run the file of code that they are given
const RUNNERS: [&str; 13] = ["node", "nodejs", "nodemon", "ruby", "php", "perl", "lua", "pwsh", "Rscript", "julia", "ts-node", "tsx", "pypy3"];

/// Programs that serve the object of a module of Python, as `uvicorn app.main:app`
const SERVERS: [&str; 5] = ["uvicorn", "gunicorn", "hypercorn", "daphne", "granian"];

/// Whether a word is a name with dots, as `app.main`
fn is_dotted(word: &str) -> bool {
    !word.is_empty() && word.split('.').all(|part| !part.is_empty() && !part.starts_with(|c: char| c.is_ascii_digit()) && part.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

/// What a server of Python serves: the module before the colon of `app.main:app`. An address, as
/// `0.0.0.0:8000`, is no module. `--chdir` and `--app-dir` give the folder of the module.
fn served(words: &[String]) -> Runs {
    let module = words.iter().skip(1).find_map(|word| {
        let (module, object) = word.split_once(':')?;
        (is_dotted(module) && is_dotted(object.trim_end_matches("()")) && !object.contains('.')).then(|| module.to_string())
    });
    let moved = |flag: &str| words.iter().position(|w| w == flag).and_then(|at| words.get(at + 1)).cloned();
    let moved_to = |flag: &str| words.iter().find_map(|w| w.strip_prefix(flag).and_then(|rest| rest.strip_prefix('=')).map(str::to_string));
    let dir = ["--chdir", "--app-dir"].iter().find_map(|flag| moved(flag).or_else(|| moved_to(flag)));
    match module {
        Some(module) if dir.as_ref().is_none_or(|d| !d.is_empty()) => Runs::Module(module, false, dir),
        _ => Runs::Nothing,
    }
}

/// The name of a program without its folder, as `python` for `/usr/local/bin/python`
fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn is_python(name: &str) -> bool {
    name.strip_prefix("python").is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// What the words of one program run. `words[at..]` is the part to look at.
fn runs(words: &[String]) -> Runs {
    let mut at = 0;
    // After `uv run`, a file of Python is run as it is: `uv run tools/trim.py`.
    let mut python_next = false;
    // `env LOG=1 python x.py`, `tini -- python x.py`, `gosu app python x.py`
    loop {
        let Some(word) = words.get(at) else { return Runs::Nothing };
        let name = program(word);
        let next = words.get(at + 1).map(String::as_str);
        if matches!(name, "gosu" | "su-exec") {
            at += 2;
        } else if WITH_RUN.contains(&name) && next == Some("run") {
            // `uv run python x.py`, `poetry run python x.py`: the tool runs the words after it.
            python_next = true;
            at += 2;
        } else if matches!(name, "bundle" | "pnpm") && next == Some("exec") {
            at += 2;
        } else if BEFORE.contains(&name) || at > 0 && (word.starts_with('-') || word.contains('=')) && !word.contains('/') {
            at += 1;
        } else {
            break;
        }
    }
    let name = program(&words[at]);
    let (shell, python) = (SHELLS.contains(&name), is_python(name));
    if SERVERS.contains(&name) {
        return served(&words[at..]);
    }
    // `fastapi run app/main.py` serves the file that it names.
    if name == "fastapi" && matches!(words.get(at + 1).map(String::as_str), Some("run" | "dev")) {
        let file = words.iter().enumerate().skip(at + 2).find(|(_, w)| w.ends_with(".py") && !w.starts_with('-'));
        return file.map_or(Runs::Nothing, |(i, path)| Runs::File(path.clone(), i));
    }
    if !shell && !python && !RUNNERS.contains(&name) {
        // The program itself is a file, when it is written as a path.
        return match words[at].contains('/') || python_next && words[at].ends_with(".py") {
            true => Runs::File(words[at].clone(), at),
            false => Runs::Nothing,
        };
    }
    let mut i = at + 1;
    while let Some(word) = words.get(i) {
        match word.as_str() {
            // `bash -s` reads its lines from another program, not from a file.
            "-s" if shell => return Runs::Nothing,
            // `-c`, alone or with other letters, as `bash -lc`
            _ if shell && word.starts_with('-') && !word.starts_with("--") && word.contains('c') => return words.get(i + 1).filter(|w| !w.is_empty()).map_or(Runs::Nothing, |line| Runs::Shell(line.clone())),
            // `python -m app.main` runs the module, and `python -m uvicorn app.main:app` a server.
            "-m" if python => {
                return match words.get(i + 1) {
                    Some(module) if SERVERS.contains(&module.as_str()) => served(&words[i + 1..]),
                    Some(module) if is_dotted(module) => Runs::Module(module.clone(), true, None),
                    _ => Runs::Nothing,
                };
            }
            // Code or a module given in the words themselves
            "-c" | "-m" | "-e" | "-p" | "--eval" | "--print" | "-Command" | "-command" => return Runs::Nothing,
            // An option that takes the next word
            "-X" | "-W" if python => i += 2,
            "-r" | "--require" | "--import" | "--loader" if !python && !shell => i += 2,
            _ if word.starts_with('-') => i += 1,
            "" => return Runs::Nothing,
            _ => return Runs::File(word.clone(), i),
        }
    }
    Runs::Nothing
}

/// A path of the image, whole: `app` in the folder `/srv` is `/srv/app`
fn inside(dir: &str, path: &str) -> String {
    let whole = if path.starts_with('/') { path.to_string() } else { format!("{dir}/{path}") };
    format!("/{}", clean(&whole))
}

struct Follower<'a> {
    n: &'a Names<'a>,
    /// The files of the code, by their repository and their path there
    code: HashMap<(RepoId, &'a str), FileId>,
    /// The folders that hold files of the code
    folders: HashSet<(RepoId, &'a str)>,
    /// What each build writes: the folder that it writes, the folder of its source, and the step
    /// that says so. The nearest folder is first.
    made: Vec<(RepoId, String, String, Step)>,
}

/// An image, the folder it is built from, and how that is known
#[derive(Clone, Copy)]
struct Built<'a> {
    image: &'a Image,
    /// The folder that a command runs in, when it is known
    dir: Option<&'a str>,
    /// The folders and files of the code that the service sees at a place of its own, and the
    /// line of each. They hide what the image has at that place.
    mounts: &'a [(Folder, String, Step)],
    /// The image is known, so a file that is nowhere in it is not there.
    whole: bool,
    /// The command runs in the folder of its file, with no image: a path is a path of the code.
    here: bool,
    context: &'a Folder,
    /// The file that builds the image, in the map
    file: FileId,
    /// The steps that show which folder it is built from
    why: &'a [Step],
    /// Nothing says which folder it is built from, so it is taken to be the file's own.
    likely: bool,
}

/// A file of the code, the line that put it at its place in the image, and the line that says
/// which source the file is built from
type Found = (FileId, Option<Step>, Option<Step>);

impl Follower<'_> {
    /// The file of the code at a path of a repository. A file that a build writes, as
    /// `dist/main.js`, is its source, as `src/main.ts`, with the line that says so.
    fn code_at(&self, repo: RepoId, path: &str) -> Option<(FileId, Option<Step>)> {
        if let Some(file) = self.code.get(&(repo, path)) {
            return Some((*file, None));
        }
        let stem = [".js", ".mjs", ".cjs"].iter().find_map(|end| path.strip_suffix(end))?;
        self.made.iter().filter(|(r, ..)| *r == repo).find_map(|(_, out, root, step)| {
            let rest = stem.strip_prefix(out.as_str())?.strip_prefix('/')?;
            let source = if root.is_empty() { rest.to_string() } else { format!("{root}/{rest}") };
            [".ts", ".tsx", ".mts", ".cts"].iter().find_map(|end| self.code.get(&(repo, format!("{source}{end}").as_str())).copied()).map(|file| (file, Some(step.clone())))
        })
    }

    /// The file of the code that is at a path of the image, and the line that put it there
    fn at(&self, built: &Built, path: &str) -> Option<Found> {
        if built.here {
            let (repo, folder) = built.context;
            let known = built.dir.is_some() && !path.starts_with('/');
            let path = clean(&join(folder, path));
            return self.code_at(*repo, &path).filter(|_| known && !path.starts_with("..")).map(|(file, made)| (file, None, made));
        }
        let place = match built.dir {
            Some(dir) => inside(dir, path),
            None if path.starts_with('/') => inside("/", path),
            None => return None,
        };
        for ((repo, from), to, step) in built.mounts {
            let rest = match place.strip_prefix(to.as_str()) {
                Some("") => "",
                Some(rest) if rest.starts_with('/') => &rest[1..],
                _ => continue,
            };
            // What the service sees at this place is the folder of the code, whatever the image has.
            return self.code_at(*repo, &clean(&join(from, rest))).map(|(file, made)| (file, Some(step.clone()), made));
        }
        let got = |line| Step { file: built.file, line, what: "the image gets the file here" };
        let (repo, folder) = built.context;
        let code = |inside: &str| {
            let path = clean(&join(folder, inside));
            (!inside.starts_with("..")).then(|| self.code_at(*repo, &path)).flatten()
        };
        for copy in built.image.copies.iter().rev() {
            let to = copy.to.trim_end_matches('/');
            for from in copy.from.iter().filter(|f| !f.contains(['*', '?', '$'])) {
                let from = clean(from);
                // A folder: what it holds is put into the place.
                if let Some(rest) = place.strip_prefix(to).and_then(|r| r.strip_prefix('/'))
                    && let Some((file, made)) = code(&join(&from, rest))
                {
                    return Some((file, Some(got(copy.line)), made));
                }
                // A file: it is put into the folder, or gets the name of the place.
                let name = from.rsplit('/').next().unwrap_or(&from);
                let lands = if copy.to.ends_with('/') { format!("{to}/{name}") } else { to.to_string() };
                if lands == place
                    && let Some((file, made)) = code(&from)
                {
                    return Some((file, Some(got(copy.line)), made));
                }
            }
        }
        None
    }
}

/// `files` and `symbols` say where the config files and the free symbols start in the map, and
/// `services` where the symbol of each service of each config file is.
pub fn follow(n: &Names, files: usize, symbols: usize, services: &HashMap<(usize, String), SymId>) -> Followed {
    let configs = &n.world.configs;
    let mut out = Followed::default();
    let follower = Follower {
        n,
        folders: n.world.files.iter().filter(|f| f.within.is_empty()).map(|f| (f.repo, f.path.rsplit_once('/').map_or("", |(folder, _)| folder))).collect(),
        code: n.world.files.iter().enumerate().filter(|(_, f)| f.within.is_empty()).map(|(id, f)| ((f.repo, f.path.as_str()), id)).collect(),
        made: {
            let made = configs.iter().enumerate().filter_map(|(at, c)| c.config.made.as_ref().map(|made| (at, c, made)));
            let mut made: Vec<_> = made
                .map(|(at, c, made)| {
                    let folder = crate::format::folder(&c.path);
                    let step = Step { file: files + at, line: made.line, what: "the build makes this folder from the code here" };
                    (c.repo, clean(&join(folder, &made.out)), clean(&join(folder, &made.root)), step)
                })
                .filter(|(_, out, root, _)| !out.is_empty() && !out.starts_with("..") && !root.starts_with(".."))
                .collect();
            made.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| (a.3.file, a.3.line).cmp(&(b.3.file, b.3.line))));
            made
        },
    };
    let config_at: HashMap<(RepoId, &str), usize> = configs.iter().enumerate().map(|(i, c)| ((c.repo, c.path.as_str()), i)).collect();
    // The folders that each Dockerfile's image is built from, as the services built with it say
    let mut contexts: HashMap<usize, Vec<(Folder, Vec<Step>)>> = HashMap::default();
    for (at, config) in configs.iter().enumerate() {
        for service in &config.config.services {
            let (Some(context), Some(dockerfile)) = (&service.context, &service.dockerfile) else { continue };
            let (Some(folder), Some((repo, path))) = (&context.found, &dockerfile.found) else { continue };
            let Some(&built_by) = config_at.get(&(*repo, path.as_str())) else { continue };
            let step = Step { file: files + at, line: context.line, what: "the image is built from this folder" };
            let all = contexts.entry(built_by).or_default();
            if !all.iter().any(|(f, _)| f == folder) {
                all.push((folder.clone(), vec![step]));
            }
        }
    }
    for (at, config) in configs.iter().enumerate() {
        let file = files + at;
        let own: Folder = (config.repo, crate::format::folder(&config.path).to_string());
        for command in &config.config.commands {
            // A step of a workflow runs in a folder of the repository, and only a file of
            // `.github/workflows` at its top is a workflow that runs.
            let own = match &command.dir {
                Some(dir) if config.path.starts_with(".github/workflows/") && !dir.contains('$') && !dir.starts_with('/') => {
                    let dir = clean(dir);
                    if dir.starts_with("..") {
                        continue;
                    }
                    (config.repo, dir)
                }
                Some(_) => continue,
                None => own.clone(),
            };
            // The image that the command runs in, and each folder that it may be built from
            let mut places: Vec<(&Image, Option<&str>, usize, Folder, Vec<Step>, bool, bool)> = Vec::new();
            let mut entry = command.entry.clone().map(|(words, line)| (words, file, line));
            let mut mounts = Vec::new();
            match (&command.image, &command.service) {
                (Some(image), _) => match contexts.get(&at) {
                    Some(stated) => places.extend(stated.iter().map(|(folder, why)| (image, Some(image.dir.as_str()), at, folder.clone(), why.clone(), false, true))),
                    None => places.push((image, Some(image.dir.as_str()), at, own.clone(), Vec::new(), true, true)),
                },
                (None, Some(name)) => {
                    let Some(service) = config.config.services.iter().find(|s| &s.name == name) else { continue };
                    for (place, to) in &service.mounts {
                        let Some(folder) = &place.found else { continue };
                        let step = Step { file, line: place.line, what: "the service sees this folder of the code here" };
                        mounts.push((folder.clone(), to.clone(), step));
                    }
                    let built = || {
                        let (context, dockerfile) = (service.context.as_ref()?, service.dockerfile.as_ref()?);
                        let (folder, (repo, path)) = (context.found.as_ref()?, dockerfile.found.as_ref()?);
                        let built_by = *config_at.get(&(*repo, path.as_str()))?;
                        // The stage that the service asks for, or else the last one
                        let file = &configs[built_by].config;
                        let image = match &service.target {
                            Some(stage) => file.stages.iter().find(|(name, _)| name == stage).map(|(_, image)| image),
                            None => file.image.as_ref(),
                        };
                        Some((image?, built_by, folder, context.line))
                    };
                    match built() {
                        Some((image, built_by, folder, line)) => {
                            let why = vec![Step { file, line, what: "the service is built from this code" }];
                            let dir = service.dir.as_deref().unwrap_or(&image.dir);
                            places.push((image, Some(dir), built_by, folder.clone(), why, false, true));
                            // The entry words of the image stay, unless the service gives its own.
                            if entry.is_none() && !command.replaces_entry {
                                entry = image.entry.clone().map(|(words, line)| (words, files + built_by, line));
                            }
                        }
                        // Nothing says what the image holds: only what the service sees of the code counts.
                        None if !mounts.is_empty() => places.push((&NOTHING, service.dir.as_deref(), at, own.clone(), Vec::new(), false, false)),
                        None => continue,
                    }
                }
                // No image and no service: the command runs in the folder of its file.
                (None, None) => places.push((&NOTHING, Some(""), at, own.clone(), Vec::new(), false, true)),
            }
            // Each file that the command starts, or its path when no file of the code is there
            let mut found: Vec<Result<Start, String>> = Vec::new();
            for (image, dir, built_by, context, why, likely, whole) in &places {
                let here = command.image.is_none() && command.service.is_none();
                let built = Built { image, dir: *dir, mounts: &mounts, whole: *whole, here, context, file: files + built_by, why, likely: *likely };
                found.extend(follower.each(built, &command.programs, entry.as_ref()));
            }
            // A file that is found in one folder that the image is built from is not unknown.
            let known: Vec<String> = found.iter().flatten().map(|s| s.path.clone()).collect();
            found.retain(|f| f.as_ref().err().is_none_or(|path| !known.contains(path)));
            if found.is_empty() {
                continue;
            }
            let parent = command.service.as_ref().and_then(|s| services.get(&(at, s.clone())).copied());
            let qual = command.service.as_ref().map_or(command.name.clone(), |s| format!("{s}.{}", command.name));
            let from = symbols + out.symbols.len();
            out.symbols.push(MapSymbol { file, qual, kind: Kind::Command, line: command.line, end: command.line, parent, part_of: None, test: false });
            for one in found {
                match one {
                    Ok(start) => {
                        let mut proof = vec![Step { file, line: command.line, what: "used here" }];
                        proof.extend(start.why);
                        out.links.push(Link { from, to: start.module, kind: LinkKind::Runs, line: command.line, likely: start.likely, proof });
                    }
                    Err(name) => {
                        let why = if command.image.is_none() && command.service.is_none() { NOT_HERE } else { NOT_THERE };
                        out.unresolved.push(Unresolved { from, line: command.line, name, why: why.into(), maybe: Vec::new() });
                    }
                }
            }
        }
    }
    out.unresolved.dedup();
    out
}

/// A file of the code that a command starts
struct Start {
    /// The path as the command writes it
    path: String,
    module: SymId,
    likely: bool,
    /// The steps of the proof after the use
    why: Vec<Step>,
}

impl Follower<'_> {
    /// Each file that the programs of one line start. After `cd`, the folder that the next
    /// programs run in is not known.
    fn each(&self, mut built: Built, programs: &[Vec<String>], entry: Option<&(Vec<String>, FileId, Line)>) -> Vec<Result<Start, String>> {
        let mut out = Vec::new();
        for words in programs {
            if matches!(words.first().map(String::as_str), Some("cd" | "pushd" | "popd")) {
                built.dir = None;
            }
            out.extend(self.started(&built, words, entry));
        }
        out
    }

    /// Whether the code is put at this place of the image or below it, so that a file that is
    /// not found there is missing, and not a tool that the image brings
    fn holds(&self, built: &Built, path: &str) -> bool {
        let Some(dir) = built.dir else { return false };
        if built.here {
            // A word alone can be a word for the program, and a folder that is not in the code
            // is made later, as `dist`.
            let (repo, folder) = built.context;
            let whole = clean(&join(folder, path));
            let folder = whole.rsplit_once('/').map_or("", |(folder, _)| folder);
            // What a build makes is left out of the map, so nothing is known of it.
            let made = crate::world::is_built(&whole);
            // A file with no ending, as `tools/run`, can be there and still not be read as code.
            let named = whole.rsplit('/').next().is_some_and(|name| name.trim_start_matches('.').contains('.'));
            return named && !path.starts_with('/') && !made && self.folders.contains(&(*repo, folder));
        }
        if !path.starts_with('/') {
            return true;
        }
        let place = inside(dir, path);
        built.image.copies.iter().any(|c| c.to != "/" && place.starts_with(&format!("{}/", c.to.trim_end_matches('/'))))
    }

    /// Each file that the words of one program start. A file that a program should run and that
    /// is no file of the code is given by its path. `entry` is the words that the image puts
    /// before the program, with the file and the line that give them.
    fn started(&self, built: &Built, words: &[String], entry: Option<&(Vec<String>, FileId, Line)>) -> Vec<Result<Start, String>> {
        let Some((first, entry_file, entry_line)) = entry else { return self.alone(built, words, None) };
        match runs(first) {
            // The entry words are a script of the code, which gets the command and runs it.
            Runs::File(path, at) if !is_run(first, at) && self.at(built, &path).is_some() => {
                let step = Step { file: *entry_file, line: *entry_line, what: "the entry script of the image gets this command" };
                self.alone(built, words, Some(step))
            }
            // The entry words run something themselves: the command is only more words for it.
            Runs::File(..) | Runs::Shell(_) | Runs::Module(..) => Vec::new(),
            // The entry words give the program and the command the file, as `python` and `app/main.py`.
            Runs::Nothing => {
                let whole: Vec<String> = first.iter().chain(words).cloned().collect();
                self.alone(built, &whole, None)
            }
        }
    }

    /// The file at a path, as the program that runs it finds it: Node takes `src/server` for
    /// `src/server.js` or `src/server/index.js`, and the tools that run TypeScript for the same
    /// with `.ts`.
    fn file(&self, built: &Built, words: &[String], path: &str) -> Option<Found> {
        let exact = self.at(built, path);
        let runner = words.iter().map(|w| program(w)).find(|w| matches!(*w, "node" | "nodejs" | "nodemon" | "ts-node" | "tsx"));
        let ends: &[&str] = match runner {
            _ if exact.is_some() || path.ends_with('/') => &[],
            Some("ts-node" | "tsx") => &[".ts", ".tsx", ".js", "/index.ts", "/index.js"],
            Some(_) => &[".js", "/index.js"],
            None => &[],
        };
        exact.or_else(|| ends.iter().find_map(|end| self.at(built, &format!("{path}{end}"))))
    }

    /// The same, for words with nothing before them. `through` is the step of an entry script that
    /// runs them, which makes the link only likely.
    fn alone(&self, built: &Built, words: &[String], through: Option<Step>) -> Vec<Result<Start, String>> {
        match runs(words) {
            Runs::File(path, at) => match self.file(built, words, &path) {
                Some((file, got, made)) => {
                    // A file that the service sees in a folder of the code needs no image.
                    let mounted = got.as_ref().is_none_or(|got| got.file != built.file || got.what != "the image gets the file here");
                    let mut why = if mounted { Vec::new() } else { built.why.to_vec() };
                    why.extend(got);
                    // Another tool can write the same folder, so a file that is built is only likely.
                    let likely = !mounted && built.likely || !built.whole || through.is_some() || made.is_some();
                    why.extend(made);
                    why.extend(through);
                    vec![Ok(Start { path, module: self.n.modules[file], likely, why })]
                }
                // A program that is no file of the code is a tool of the image.
                None if !is_run(words, at) || !built.whole || !self.holds(built, &path) => Vec::new(),
                None => vec![Err(path)],
            },
            // The module is a file of the folder that the command runs in, or of the one that
            // the words give. A module that is not there comes with Python or is installed.
            Runs::Module(module, main, dir) => {
                let path = format!("{}{}", dir.map(|d| format!("{}/", d.trim_end_matches('/'))).unwrap_or_default(), module.replace('.', "/"));
                let ends: [&str; 2] = if main { [".py", "/__main__.py"] } else { [".py", "/__init__.py"] };
                let Some((file, got, _)) = ends.iter().find_map(|end| self.at(built, &format!("{path}{end}"))) else { return Vec::new() };
                let mounted = got.as_ref().is_none_or(|got| got.file != built.file || got.what != "the image gets the file here");
                let mut why = if mounted { Vec::new() } else { built.why.to_vec() };
                why.extend(got);
                let likely = !mounted && built.likely || !built.whole || through.is_some();
                why.extend(through);
                vec![Ok(Start { path: module, module: self.n.modules[file], likely, why })]
            }
            Runs::Shell(line) => {
                let mut built = *built;
                let mut out = Vec::new();
                for words in crate::format::shell::programs(&line) {
                    if matches!(words.first().map(String::as_str), Some("cd" | "pushd" | "popd")) {
                        built.dir = None;
                    }
                    out.extend(self.alone(&built, &words, through.clone()));
                }
                out
            }
            Runs::Nothing => Vec::new(),
        }
    }
}

/// Whether the file at word `at` is run by a program before it, as `python` runs `app/main.py`,
/// and is not the program itself
fn is_run(words: &[String], at: usize) -> bool {
    words[..at].iter().any(|w| {
        let name = program(w);
        SHELLS.contains(&name) || is_python(name) || RUNNERS.contains(&name) || name == "fastapi"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn the_file_that_a_program_runs() {
        let file = |path: &str, at| Runs::File(path.to_string(), at);
        assert_eq!(runs(&words("python app/main.py --port 8000")), file("app/main.py", 1));
        assert_eq!(runs(&words("exec python3.12 -u -X dev app/main.py")), file("app/main.py", 5));
        assert_eq!(runs(&words("env LOG=1 node --require dotenv/config server.js")), file("server.js", 5));
        assert_eq!(runs(&words("tini -- /srv/tools/start.sh now")), file("/srv/tools/start.sh", 2));
        assert_eq!(runs(&words("gosu app bash tools/start.sh")), file("tools/start.sh", 3));
        assert_eq!(runs(&words("./tools/start.sh")), file("./tools/start.sh", 0));
        assert_eq!(runs(&words("uv run --no-sync tools/trim.py --all")), file("tools/trim.py", 3));
        assert_eq!(runs(&words("uv run trim.py")), file("trim.py", 2));
        assert_eq!(runs(&words("bundle exec ruby tools/trim.rb")), file("tools/trim.rb", 3));
        assert_eq!(runs(&words("poetry run pytest tests/test_trim.py")), Runs::Nothing);
        assert_eq!(runs(&words("fastapi run --workers 4 app/main.py")), file("app/main.py", 4));
    }

    #[test]
    fn the_module_that_a_program_runs_or_serves() {
        let module = |name: &str, main, dir: Option<&str>| Runs::Module(name.to_string(), main, dir.map(str::to_string));
        assert_eq!(runs(&words("python -m app.main --once")), module("app.main", true, None));
        assert_eq!(runs(&words("uvicorn app.main:app --host 0.0.0.0 --port 8000")), module("app.main", false, None));
        assert_eq!(runs(&words("gunicorn -b 0.0.0.0:8000 --chdir /srv harbor.wsgi:application")), module("harbor.wsgi", false, Some("/srv")));
        assert_eq!(runs(&words("python -m uvicorn --app-dir=src app.main:create()")), module("app.main", false, Some("src")));
    }

    #[test]
    fn a_tool_or_code_in_the_words_runs_no_file() {
        for line in ["bash -s -- v1.2", "uvicorn --port 80", "gunicorn -b 0.0.0.0:8000", "python -m", "python -c print(1)", "node -e 1", "pip install -r requirements.txt", "python", "python "] {
            assert_eq!(runs(&words(line)), Runs::Nothing, "{line}");
        }
        assert_eq!(runs(&["sh".into(), "-c".into(), "python a.py && node b.js".into()]), Runs::Shell("python a.py && node b.js".into()));
        assert_eq!(runs(&["bash".into(), "-lc".into(), ". /opt/x.sh && go".into()]), Runs::Shell(". /opt/x.sh && go".into()));
    }
}
