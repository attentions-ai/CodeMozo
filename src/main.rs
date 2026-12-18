use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use codezen::ask::{self, Answers};
use codezen::breaks::{self, Graph, Show};
use codezen::{link, score, store, view, world};
use std::path::PathBuf;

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
        /// A repository, or a folder of repositories
        #[arg(required = true)]
        folders: Vec<PathBuf>,
        /// Read only repositories whose name starts with this
        #[arg(long, default_value = "")]
        only: String,
        /// The file to write
        #[arg(long, default_value = "codezen.db")]
        map: PathBuf,
        /// Your answers about addresses that are not in the code. The file does not have to exist.
        #[arg(long, default_value = "codezen.answers.toml")]
        answers: PathBuf,
    },
    /// Show addresses that are not in the code, and ask where they go. Every answer is optional.
    Ask {
        /// The map to read
        #[arg(long, default_value = "codezen.db")]
        map: PathBuf,
        /// The file that keeps your answers
        #[arg(long, default_value = "codezen.answers.toml")]
        answers: PathBuf,
        /// Print the questions as JSON and ask nothing
        #[arg(long)]
        json: bool,
    },
    /// Say what breaks when you change something, in every repository, and why
    Breaks {
        /// A name such as `Ship.sail`, or `file.py::Ship.sail`, `file.py:12` or `file.py`
        name: String,
        /// The map to read
        #[arg(long, default_value = "codezen.db")]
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
    /// Write one web page that shows the whole map. It works offline.
    View {
        /// The map to read
        #[arg(long, default_value = "codezen.db")]
        map: PathBuf,
        /// The page to write
        #[arg(long, default_value = "codezen.html")]
        page: PathBuf,
    },
    /// Print every link as JSON
    Links {
        /// The map to read
        #[arg(long, default_value = "codezen.db")]
        map: PathBuf,
        /// Only these kinds: import, call, ref, relation, inherits, overrides, web
        #[arg(long)]
        kind: Vec<String>,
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

fn many<'a>(n: usize, one: &'a str, more: &'a str) -> &'a str {
    if n == 1 { one } else { more }
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Index { folders, only, map, answers } => {
            let answers = Answers::load(&answers)?;
            let made = link::link(&world::load(&folders, &only)?, &answers)?;
            for repo in answers.not_read(&made.repos) {
                eprintln!("An answer names {repo}, but no repository with that name was read");
            }
            store::save(&made, &map)?;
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
            let databases = made.questions.iter().filter(|q| q.name == codezen::tables::DATABASE).count();
            let addresses = made.questions.len() - databases;
            let said = match (addresses, databases) {
                (0, 0) => None,
                (a, 0) => Some(format!("{a} {} not in the code", if a == 1 { "address is" } else { "addresses are" })),
                (0, d) => Some(format!("For {d} {}, which database is used is not in the code", many(d, "repository", "repositories"))),
                (a, d) => Some(format!(
                    "{a} {} and the database of {d} {} are not in the code",
                    many(a, "address", "addresses"),
                    many(d, "repository", "repositories")
                )),
            };
            if let Some(said) = said {
                println!("{said}. If you know them, run `codezen ask`");
            }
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
                println!("Wrote {}. Run `codezen index` again to use it", file.display());
            } else {
                println!("Nothing changed");
            }
        }
        Command::Breaks { name, map, json, proof, all } => {
            let db = store::open(&map)?;
            let graph = Graph::load(&db)?;
            let found = graph.find(&name);
            let [target] = found[..] else {
                if json {
                    let matches: Vec<_> = found.iter().map(|s| graph.target(*s)).collect();
                    let answer = serde_json::json!({ "version": breaks::VERSION, "matches": matches });
                    serde_json::to_writer(std::io::stdout().lock(), &answer)?;
                    std::process::exit(2);
                }
                if found.is_empty() {
                    let similar = graph.similar(&name);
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
            };
            let answer = graph.breaks(&db, target)?;
            if json {
                serde_json::to_writer(std::io::stdout().lock(), &answer)?;
            } else {
                print!("{}", answer.text(Show { all, proof }));
            }
        }
        Command::View { map, page } => {
            std::fs::write(&page, view::page(&store::open(&map)?)?)
                .with_context(|| format!("cannot write {}", page.display()))?;
            println!("Wrote {}. Open it in a browser", page.display());
            println!("It holds the names of your code, so share it only with people who may see them");
        }
        Command::Links { map, kind } => {
            let links = store::links(&store::open(&map)?, &kind)?;
            serde_json::to_writer(std::io::stdout().lock(), &links)?;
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
