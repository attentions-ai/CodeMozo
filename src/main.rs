use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use codezen::ask::Answers;
use codezen::{link, score, store, world};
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
    },
    /// Print every link as JSON
    Links {
        /// The map to read
        #[arg(long, default_value = "codezen.db")]
        map: PathBuf,
        /// Only these kinds: import, call, ref, inherits, overrides, web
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
        /// How many missed and wrong links to show
        #[arg(long, default_value_t = 10)]
        show: usize,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Index { folders, only, map } => {
            let made = link::link(&world::load(&folders, &only)?, &Answers::default())?;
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
        }
        Command::Links { map, kind } => {
            let links = store::links(&store::open(&map)?, &kind)?;
            serde_json::to_writer(std::io::stdout().lock(), &links)?;
        }
        Command::Score { folder, only, answers, show } => {
            let answers = match answers {
                Some(path) => {
                    let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
                    serde_json::from_str(&text)?
                }
                None => score::read_marks(&folder)?,
            };
            let map = link::link(&world::load(&[folder], &only)?, &Answers::default())?;
            score::score(&map, &answers).print(show);
        }
    }
    Ok(())
}
