use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use codemozo::ask::{self, Answers};
use codemozo::breaks::{self, Change, Graph, Show};
use codemozo::{change, demo, guard, hook, index, install, link, mcp, refresh, score, secrets, status, store, tested, view, world};
use std::path::PathBuf;

/// A quicker allocator: the linker makes and drops many small values.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Reads many repositories together and says what breaks when you change something.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Read repositories and write the map
    Index {
        /// A repository, or a folder of repositories. Without one: the folders that the map was made from
        folders: Vec<PathBuf>,
        /// Read only repositories whose name starts with this
        #[arg(long)]
        only: Option<String>,
        /// The file to write
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Your answers about addresses that are not in the code. The file does not have to exist.
        #[arg(long, default_value = "codemozo.answers.toml")]
        answers: PathBuf,
        /// Read every file again, and keep nothing for the next time. Without it, what each file
        /// says is kept next to the map, and only files that changed are read again
        #[arg(long)]
        read_all: bool,
        /// Hide what looks like a password or a key in every answer. The map remembers it
        #[arg(long, conflicts_with = "show_password")]
        no_password: bool,
        /// Show again what `--no-password` hid
        #[arg(long)]
        show_password: bool,
    },
    /// Try CodeMozo without code of your own: write small invented repositories into a folder
    /// and map them
    Demo {
        /// The folder to write. It must be new or empty, or one that `codemozo demo` wrote before
        #[arg(default_value = "codemozo-demo")]
        folder: PathBuf,
    },
    /// Show addresses that are not in the code, and ask where they go. Every answer is optional.
    Ask {
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// The file that keeps your answers
        #[arg(long, default_value = "codemozo.answers.toml")]
        answers: PathBuf,
        /// Print the questions as JSON and ask nothing
        #[arg(long)]
        json: bool,
    },
    /// The places that a few words name, as `search "remove slip"`: found in names, routes,
    /// tables and the first line of a comment. It finds words, not meaning
    Search {
        /// The words, as `login` or `invoice total`
        words: Vec<String>,
        /// The map to read. Without it: the nearest codemozo.db in this folder or one above it
        #[arg(long)]
        map: Option<PathBuf>,
        /// Print the answer as JSON
        #[arg(long)]
        json: bool,
        /// List every place, and say for each one which words it has
        #[arg(long)]
        all: bool,
    },
    /// The pieces that make up something in the code, in the order to write one like it:
    /// `codemozo like comments`. CodeMozo lists them and writes no code
    ///
    /// First what to copy, then what only uses it and may need the new one beside it. It starts
    /// at the class with this name, and follows what the map ties to it. It cuts Python and
    /// TypeScript files. Tests and migrations are left out.
    Like {
        /// What the new code should be like, as `comments`
        word: String,
        /// The repository, when the name is in more than one
        #[arg(long)]
        repository: Option<String>,
        /// Only files in this folder of the repository, as `backend/app`
        #[arg(long = "in")]
        inside: Option<String>,
        /// Show the lines of code of each piece
        #[arg(long)]
        code: bool,
        /// The map to read. Without it: the nearest codemozo.db in this folder or one above it
        #[arg(long)]
        map: Option<PathBuf>,
        /// Print the answer as JSON
        #[arg(long)]
        json: bool,
    },
    /// After an edit: the uses of what the change breaks that the change did not edit, in every
    /// repository. `git diff HEAD | codemozo check` for one repository. For several, print the
    /// patch of each one after the other. The map must be of the code before the change
    Check {
        /// The patches, as `git diff` wrote them: a file, or `-` for standard input
        #[arg(default_value = "-")]
        patch: PathBuf,
        /// The map to read. Without it: `codemozo.db` in this folder or the nearest folder above
        #[arg(long)]
        map: Option<PathBuf>,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
        /// List every place, not only the first ones
        #[arg(long)]
        all: bool,
    },
    /// Say what breaks when you change something, in every repository, and why
    ///
    /// Ask about one thing by its name, or about a whole change with --patch:
    /// `git diff main...HEAD | codemozo breaks --patch -` for the commits of a branch, and
    /// `git diff HEAD | codemozo breaks --patch -` for the working folder. The map must be of the
    /// code before the change.
    Breaks {
        /// A name such as `Ship.sail`, or `file.py::Ship.sail`, `file.py:12` or `file.py`
        #[arg(required_unless_present = "patch")]
        name: Option<String>,
        /// A change to ask about, as a patch that `git diff` wrote: a file, or `-` for standard
        /// input. The answer is everything that the change removes or touches, and what uses it
        #[arg(long, conflicts_with = "name")]
        patch: Option<PathBuf>,
        /// The kind of change, to list only what it breaks: rename, remove, parameters (a new
        /// parameter that must be given), returns (what it gives back, or `type` for the type of
        /// a field or a column), route (the path or the method of a route), body (only its
        /// inside). A patch says the kind by itself
        #[arg(long, conflicts_with = "patch")]
        change: Option<String>,
        /// The repository that the patch is of. Without it: the one that the working folder is
        /// in, or the only one that has the files of the patch
        #[arg(long, requires = "patch")]
        repository: Option<String>,
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
        /// Show the proof of each direct use
        #[arg(long)]
        proof: bool,
        /// Show every place, however many there are
        #[arg(long)]
        all: bool,
    },
    /// Everything to know before an edit, in one answer that fits a limit of size
    ///
    /// In the order of what matters: the definition, the uses that break, each as file and line
    /// (with --code: with their lines of code), what it is tied to, the tests that reach it, what is not proven, and
    /// whether the map is older than the code. What does not fit is cut from the end, and the
    /// answer says what was cut. The size is counted as 4 characters to a token.
    Context {
        /// A name such as `Ship.sail`, or `file.py::Ship.sail`, `file.py:12` or `file.py`
        #[arg(required_unless_present = "patch")]
        name: Option<String>,
        /// A change, as a patch that `git diff` wrote: a file, or `-` for standard input
        #[arg(long, conflicts_with = "name")]
        patch: Option<PathBuf>,
        /// The kind of change: rename, remove, parameters, returns, route, body
        #[arg(long, conflicts_with = "patch")]
        change: Option<String>,
        /// What you are about to do, in a few words. A kind of change is read from it when it names one
        #[arg(long)]
        task: Option<String>,
        /// The most that the answer may be, in tokens of about 4 characters. Without it: 1500, or
        /// 4000 with --code
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// Show the lines of code: the definition, and the lines around each use. Without it
        /// each place is one line, as file and line
        #[arg(long)]
        code: bool,
        /// The repository that the patch is of
        #[arg(long, requires = "patch")]
        repository: Option<String>,
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
    },
    /// List the tests that reach a change, with the command that the repository gives for them.
    /// CodeMozo lists them and never runs one
    ///
    /// First the tests that use the thing, then the tests that reach it through other code. A
    /// test is a file in a folder of tests, or with the name of a test.
    Tests {
        /// A name such as `Ship.sail`, or `file.py::Ship.sail`, `file.py:12` or `file.py`
        #[arg(required_unless_present = "patch")]
        name: Option<String>,
        /// A change, as a patch that `git diff` wrote: a file, or `-` for standard input
        #[arg(long, conflicts_with = "name")]
        patch: Option<PathBuf>,
        /// The kind of change: rename, remove, parameters, returns, route, body
        #[arg(long, conflicts_with = "patch")]
        change: Option<String>,
        /// The repository that the patch is of
        #[arg(long, requires = "patch")]
        repository: Option<String>,
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
        /// Show every test, however many there are
        #[arg(long)]
        all: bool,
    },
    /// List where the code holds what looks like a password or a key: file and line, never the value
    Passwords {
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
    },
    /// Say how far to trust the map: when it was made, whether the code changed since, what was
    /// read, how sure the links are, and what stayed open
    Status {
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// The file that keeps your answers
        #[arg(long, default_value = "codemozo.answers.toml")]
        answers: PathBuf,
        /// Print JSON for other programs
        #[arg(long)]
        json: bool,
    },
    /// Write one web page that shows the whole map. It works offline.
    View {
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// The page to write
        #[arg(long, default_value = "codemozo.html")]
        page: PathBuf,
    },
    /// Print every link as JSON
    Links {
        /// The map to read
        #[arg(long, default_value = "codemozo.db")]
        map: PathBuf,
        /// Only these kinds: import, call, ref, relation, inherits, overrides, web
        #[arg(long)]
        kind: Vec<String>,
    },
    /// Answer an AI assistant over MCP, on standard input and output
    Mcp {
        /// The map to read when a call names none. Without it: CODEMOZO_MAP, else codemozo.db here or in a folder above
        #[arg(long)]
        map: Option<PathBuf>,
    },
    /// Tell an AI assistant what the map knows, for one hook event as JSON on standard input
    Hook {
        /// The map to read. Without it: CODEMOZO_MAP, else codemozo.db in the folder of the event or a folder above
        #[arg(long)]
        map: Option<PathBuf>,
        /// Hide what looks like a password in the result of a tool, and nothing else. It reads no map
        #[arg(long, conflicts_with = "map")]
        guard: bool,
    },
    /// Set CodeMozo up in your AI assistants: Claude Code and Codex get the MCP server, the hooks, the skill
    /// and the agents. Cursor and VS Code get the MCP server
    Install {
        /// The tools: claude-code, codex, cursor, vs-code. Without it: the ones on this computer
        #[arg(long, value_delimiter = ',')]
        clients: Vec<String>,
        /// Say what would change, and write nothing
        #[arg(long)]
        plan: bool,
        /// Leave the hooks out, and take out the ones that are there
        #[arg(long)]
        no_hooks: bool,
        /// Hide what looks like a password from what the assistant reads by itself, as files and the output of commands
        #[arg(long)]
        guard: bool,
        /// Take that guard out again. Without either, it stays as it is
        #[arg(long, conflicts_with = "guard")]
        no_guard: bool,
        /// Replace files and entries that codemozo did not write, or that somebody edited
        #[arg(long)]
        force: bool,
        /// Print what to put in the settings of any other assistant, and change nothing
        #[arg(long, exclusive = true)]
        print: bool,
    },
    /// Take out what `codemozo install` wrote
    Uninstall {
        /// The tools: claude-code, codex, cursor, vs-code. Without it: all of them
        #[arg(long, value_delimiter = ',')]
        clients: Vec<String>,
        /// Say what would change, and write nothing
        #[arg(long)]
        plan: bool,
        /// Also remove files that codemozo wrote and somebody edited
        #[arg(long)]
        force: bool,
    },
    /// Compare the links with right answers
    Score {
        /// A folder of repositories
        folder: PathBuf,
        /// Read only repositories whose name starts with this
        #[arg(long, default_value = "")]
        only: String,
        /// A JSON file with right answers. Without it, they are read from comments in the code.
        #[arg(long)]
        answers: Option<PathBuf>,
        /// Your answers about addresses that are not in the code
        #[arg(long)]
        addresses: Option<PathBuf>,
        /// How many missed and wrong links to show
        #[arg(long, default_value_t = 10)]
        show: usize,
    },
}

/// The map that `CODEMOZO_MAP` names, for the commands that an assistant starts
fn map_from_env() -> Option<PathBuf> {
    std::env::var_os("CODEMOZO_MAP").filter(|m| !m.is_empty()).map(PathBuf::from)
}

/// Installs or uninstalls, and says what happened
fn set_up(clients: Vec<String>, how: install::How, plan: bool) -> Result<()> {
    let place = install::Place::here()?;
    let clients = if !clients.is_empty() {
        clients.iter().map(|c| install::Client::parse(c)).collect::<Result<Vec<_>>>()?
    } else if how.remove {
        install::Client::ALL.to_vec()
    } else {
        let found = place.found();
        if found.is_empty() {
            anyhow::bail!(
                "found none of {}. Name one with --clients, as --clients cursor. For any other, `codemozo install --print` \
                 gives what to put in its settings",
                install::listed(&install::Client::ALL.map(install::Client::title), "and")
            );
        }
        found
    };
    if !how.remove && place.program_is_a_build() {
        eprintln!(
            "The tools will start {}, a build that the next build replaces. Install codemozo with \
             `cargo install --path .` and run `codemozo install` from there, so that it stays.\n",
            place.program.display()
        );
    }
    let outcomes = install::run(&place, &clients, how, plan);
    print!("{}", install::report(&place, &outcomes, plan));
    if outcomes.iter().any(|o| o.error.is_some()) {
        std::process::exit(1);
    }
    Ok(())
}

/// How the command says to make the map again
const AGAIN: &str = "Run `codemozo index` again";

/// Opens the map for an answer, with what the answer says of it. A question about a patch is
/// about an edit, and the map must stay as it was before the edit. Any other question refreshes
/// an old map first, when that is allowed.
fn open(map: &std::path::Path, patch: bool) -> Result<(rusqlite::Connection, refresh::Note)> {
    if patch {
        let db = store::open(map)?;
        let note = refresh::as_it_is(&db);
        return Ok((db, note));
    }
    let note = refresh::before_answer(map);
    Ok((store::open(map)?, note))
}

/// The map that was named, or the nearest one in this folder or one above it
fn nearest(map: Option<PathBuf>) -> Result<PathBuf> {
    let here = std::env::current_dir()?;
    map.or_else(|| store::nearest(&here)).with_context(|| format!("there is no map in {} or a folder above it. Make one with `codemozo index`", here.display()))
}

fn kind_of(change: Option<String>) -> Result<Option<Change>> {
    change.map(|c| Change::parse(&c).with_context(|| format!("{c} is no kind of change. The kinds are {}", Change::names()))).transpose()
}

/// The text of a patch: a file, or `-` for standard input
fn patch_text(patch: &std::path::Path) -> Result<String> {
    if patch.as_os_str() == "-" {
        return Ok(std::io::read_to_string(std::io::stdin().lock())?);
    }
    std::fs::read_to_string(patch).with_context(|| format!("cannot read {}", patch.display()))
}

/// The one thing that a name means, or the list of what it can mean, and the end of the program
fn one(graph: &Graph, name: &str, json: bool) -> Result<usize> {
    let found = graph.find(name);
    if let [target] = found[..] {
        return Ok(target);
    }
    if json {
        let matches: Vec<_> = found.iter().map(|s| graph.target(*s)).collect();
        let answer = serde_json::json!({ "version": breaks::VERSION, "matches": matches });
        serde_json::to_writer(std::io::stdout().lock(), &answer)?;
        std::process::exit(2);
    }
    if found.is_empty() {
        let similar = graph.similar(name);
        let hint = if similar.is_empty() { String::new() } else { format!(". Similar: {}", similar.join(", ")) };
        anyhow::bail!("nothing is named {name}{hint}");
    }
    eprintln!("{name} can be any of these. Ask again with one of them:");
    let all: Vec<_> = found.iter().map(|s| graph.target(*s)).collect();
    for t in &all {
        // The same name can be written twice in one file. Then only the line says which.
        let same = all.iter().filter(|o| (&o.repository, &o.file, &o.name) == (&t.repository, &t.file, &t.name));
        let place = format!("{}/{}", t.repository, t.file);
        if same.count() > 1 { eprintln!("  {place}:{}", t.line) } else { eprintln!("  {place}::{}", t.name) }
    }
    std::process::exit(2);
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Index { folders, only, map, answers, read_all, no_password, show_password } => {
            // With no folder, the map is made again from the folders it was made from.
            let (folders, only) = match (folders.is_empty(), index::asked_before(&map)) {
                (false, _) => (folders, only.unwrap_or_default()),
                (true, Some(before)) => (before.folders, only.unwrap_or(before.only)),
                (true, None) => anyhow::bail!("give a repository, or a folder of repositories"),
            };
            let hide = (no_password || show_password).then_some(no_password);
            let index::Made { map: made, answers, files, left } = index::run(&folders, &only, &map, &answers, !read_all, hide)?;
            for repo in answers.not_read(&made.repos) {
                eprintln!("An answer names {repo}, but no repository with that name was read");
            }
            let broken = made.files.iter().filter(|f| f.has_errors).count();
            println!(
                "{} repositories, {} files, {} symbols, {} links, {} unresolved uses",
                made.repos.len(),
                made.files.len(),
                made.symbols.len(),
                made.links.len(),
                made.unresolved.len()
            );
            if broken > 0 {
                println!("{broken} files have syntax that could not be read in full");
            }
            println!("Wrote {}", map.display());
            if let Some(files) = files.filter(|f| f.kept > 0) {
                println!("{} files did not change and were not read again, {} were read", files.kept, files.read);
            }
            if let Some(left) = left {
                println!("{}", index::Made::about_left(&left));
            }
            let databases = made.questions.iter().filter(|q| q.name == codemozo::tables::DATABASE).count();
            let addresses = made.questions.len() - databases;
            if let Some(said) = status::not_in_code(addresses, databases) {
                println!("{said}. If you know them, run `codemozo ask`");
            }
            print!("{}", secrets::report(&map)?);
        }
        Command::Demo { folder } => {
            demo::write(&folder)?;
            let map = folder.join("codemozo.db");
            index::run(std::slice::from_ref(&folder), "", &map, &folder.join("codemozo.answers.toml"), true, None)?;
            println!("Wrote {} small invented repositories to {}, and mapped them.", demo::repositories(), folder.display());
            println!();
            println!("Now ask it something:");
            println!("  cd {}", folder.display());
            println!("  codemozo breaks book_berth");
            println!("  codemozo view");
        }
        Command::Ask { map, answers: file, json } => {
            let db = store::open(&map)?;
            let mut answers = Answers::load(&file)?;
            let mut questions = store::questions(&db)?;
            questions.retain(|q| answers.get(&q.repository, &q.name).is_none());
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &questions)?;
                return Ok(());
            }
            let repos = store::repositories(&db)?;
            let (mut input, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
            let given = ask::ask(&questions, &repos, &mut answers, &mut input, &mut out)?;
            if given > 0 {
                answers.save(&file)?;
                println!("Wrote {}. Run `codemozo index` again to use it", file.display());
            } else {
                println!("Nothing changed");
            }
        }
        Command::Breaks { name, patch, change, repository, map, json, proof, all } => {
            let change = kind_of(change)?;
            let (db, note) = open(&map, patch.is_some())?;
            if let Some(patch) = patch {
                let text = patch_text(&patch)?;
                let review = change::review(&db, &text, repository.as_deref(), &std::env::current_dir()?)?;
                if json {
                    let mut answer = serde_json::to_value(&review)?;
                    answer["map"] = note.json(AGAIN);
                    serde_json::to_writer(std::io::stdout().lock(), &answer)?;
                } else {
                    // The working folder of a change that is not committed is newer than the map,
                    // and the patch is placed all the same, so the warning comes after the answer.
                    print!("{}", review.text(Show { all, proof }));
                    if let Some(warning) = note.text(AGAIN) {
                        println!("\n{warning}");
                    }
                }
                return Ok(());
            }
            let graph = Graph::load(&db)?;
            let target = one(&graph, &name.unwrap_or_default(), json)?;
            let answer = graph.breaks_by(&db, target, change)?;
            if json {
                let mut answer = serde_json::to_value(&answer)?;
                answer["map"] = note.json(AGAIN);
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                if let Some(warning) = note.text(AGAIN) {
                    println!("{warning}\n");
                }
                print!("{}", answer.text(Show { all, proof }));
            }
        }
        Command::Search { words, map, json, all } => {
            let (db, note) = open(&nearest(map)?, false)?;
            let answer = codemozo::search::search(&db, &words.join(" "), if all { 0 } else { codemozo::search::MOST })?;
            if json {
                let mut answer = serde_json::to_value(&answer)?;
                answer["map"] = note.json(AGAIN);
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                if let Some(warning) = note.text(AGAIN) {
                    println!("{warning}\n");
                }
                print!("{}", answer.text(all).replace("`all` shows them", "--all shows them"));
            }
        }
        Command::Check { patch, map, json, all } => {
            let here = std::env::current_dir()?;
            let map = match map {
                Some(map) => map,
                None => store::nearest(&here).with_context(|| format!("there is no map in {} or a folder above it. Make one with `codemozo index`", here.display()))?,
            };
            let db = store::open(&map)?;
            let answer = codemozo::check::check(&db, &patch_text(&patch)?, &here)?;
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                print!("{}", answer.text(all).replace("`all` shows them", "--all shows them"));
            }
        }
        Command::Like { word, repository, inside, code, map, json } => {
            let (db, note) = open(&nearest(map)?, false)?;
            let ask = codemozo::like::Ask { word: &word, repository: repository.as_deref(), inside: inside.as_deref(), code };
            let answer = codemozo::like::like(&db, &ask)?;
            if json {
                let mut answer = serde_json::to_value(&answer)?;
                answer["map"] = note.json(AGAIN);
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                if let Some(warning) = note.text(AGAIN) {
                    println!("{warning}\n");
                }
                print!("{}", answer.text());
            }
        }
        Command::Context { name, patch, change, task, limit, code, repository, map, json } => {
            let (db, note) = open(&map, patch.is_some())?;
            let patch = patch.map(|p| patch_text(&p)).transpose()?;
            let here = std::env::current_dir()?;
            let ask = codemozo::context::Ask {
                name: name.as_deref(),
                patch: patch.as_deref(),
                repository: repository.as_deref(),
                change: kind_of(change)?,
                task: task.as_deref(),
                limit,
                code,
                here: &here,
            };
            let answer = codemozo::context::context_with(&db, &ask, &note, AGAIN)?;
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                print!("{}", answer.text);
            }
        }
        Command::Tests { name, patch, change, repository, map, json, all } => {
            let (db, note) = open(&map, patch.is_some())?;
            let (head, mut tests) = match patch {
                Some(patch) => {
                    let review = change::review(&db, &patch_text(&patch)?, repository.as_deref(), &std::env::current_dir()?)?;
                    (review.head(), review.tests())
                }
                None => {
                    let graph = Graph::load(&db)?;
                    let target = one(&graph, &name.unwrap_or_default(), json)?;
                    let answer = graph.breaks_by(&db, target, kind_of(change)?)?;
                    (answer.head(), answer.tests)
                }
            };
            tested::commands(&db, &mut tests);
            if json {
                let answer = serde_json::json!({ "version": breaks::VERSION, "tests": tests, "map": note.json(AGAIN) });
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                print!("{head}\n{}", breaks::tests_text(&tests, all));
                if let Some(warning) = note.text(AGAIN) {
                    println!("\n{warning}");
                }
            }
        }
        Command::Passwords { map, json } => {
            let db = store::open(&map)?;
            let hidden = store::hides_passwords(&db);
            let places = secrets::in_map(&db)?;
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &serde_json::json!({ "hidden": hidden, "places": places }))?;
                return Ok(());
            }
            for p in &places {
                println!("{}/{}:{}  {}{}", p.repository, p.file, p.line, p.name, if p.test { "  (test)" } else { "" });
            }
            match secrets::told(&places, hidden) {
                Some(said) => print!("\n{said}{}", if hidden { String::new() } else { secrets::how_to_hide(&map) }),
                None => println!("Nothing in this map looks like a password or a key"),
            }
        }
        Command::Status { map, answers, json } => {
            let status = status::status(&map, &answers)?;
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &status)?;
            } else {
                print!("{}", status.text(AGAIN, "If you know them, run `codemozo ask`"));
                let guarded = install::Place::here().map(|place| install::guarded(&place)).unwrap_or_default();
                if !guarded.is_empty() {
                    let names: Vec<&str> = guarded.iter().map(|c| c.title()).collect();
                    println!("Password guard: on in {}", names.join(" and "));
                }
            }
        }
        Command::View { map, page } => {
            if let Some(warning) = refresh::before_answer(&map).text(AGAIN) {
                println!("{warning}");
            }
            store::may_replace(&page, view::is_page)?;
            std::fs::write(&page, view::page(&store::open(&map)?)?)
                .with_context(|| format!("cannot write {}", page.display()))?;
            println!("Wrote {}. Open it in a browser", page.display());
            println!("It holds the names of your code, so share it only with people who may see them");
        }
        Command::Links { map, kind } => {
            let (db, note) = open(&map, false)?;
            if let Some(warning) = note.text(AGAIN) {
                eprintln!("{warning}");
            }
            let links = store::links(&db, &kind)?;
            serde_json::to_writer(std::io::stdout().lock(), &links)?;
        }
        Command::Mcp { map } => {
            let map = map.or_else(map_from_env);
            let open = std::env::var("WORKSPACE_FOLDER_PATHS").unwrap_or_default();
            let server = mcp::Server::new(mcp::project(std::env::current_dir()?, &open), map);
            server.serve(std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Command::Hook { map, guard } => {
            let map = map.or_else(map_from_env);
            // A hook that fails must not stop the assistant, so it says nothing instead.
            let mut event = String::new();
            if std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut event).is_ok()
                && let Some(out) = if guard { guard::guard(&event) } else { hook::hook(&event, map.as_deref()) }
            {
                println!("{out}");
            }
        }
        Command::Install { print: true, .. } => print!("{}", install::printed(&install::Place::here()?)),
        Command::Install { clients, plan, no_hooks, guard, no_guard, force, print: _ } => {
            let how = install::How { remove: false, hooks: !no_hooks, guard: (guard || no_guard).then_some(guard), force };
            set_up(clients, how, plan)?;
        }
        Command::Uninstall { clients, plan, force } => {
            let how = install::How { remove: true, hooks: false, guard: None, force };
            set_up(clients, how, plan)?;
        }
        Command::Score { folder, only, answers, addresses, show } => {
            let answers = match answers {
                Some(path) => {
                    let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
                    serde_json::from_str(&text)?
                }
                None => score::read_marks(&folder)?,
            };
            let addresses = addresses.map(|path| Answers::load(&path)).transpose()?.unwrap_or_default();
            let map = link::link(&world::load(&[folder], &only)?, &addresses)?;
            score::score(&map, &answers).print(show);
        }
    }
    Ok(())
}
