//! The finished map: every symbol, every link with its proof, and every use that stayed unclear.

use crate::facts::Line;
use crate::names::{Kind, Step, SymId};
use crate::world::{FileId, RepoId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LinkKind {
    Import,
    Call,
    Ref,
    /// A read or a write of a field of a class
    Field,
    /// A field that only says how two database tables belong together
    Relation,
    Inherits,
    Overrides,
    Web,
    /// SQL that reads, writes or changes a database table
    Table,
    /// SQL that reads, writes or changes a column of a table
    Column,
    /// Code that reads a setting, to each place that sets it
    Setting,
    /// A route, to the operation of a contract that it serves, as OpenAPI's `GET /ships/{id}`
    Contract,
    /// A line of a config file that starts a program, to the file of the code that it starts
    Runs,
    /// Code that puts a job in a queue or sends a message, to the code that handles it
    Queue,
    /// A line that asks for a package, to the manifest that names the package
    Package,
}

impl LinkKind {
    pub const ALL: [LinkKind; 15] = [
        LinkKind::Import,
        LinkKind::Call,
        LinkKind::Ref,
        LinkKind::Field,
        LinkKind::Relation,
        LinkKind::Inherits,
        LinkKind::Overrides,
        LinkKind::Web,
        LinkKind::Table,
        LinkKind::Column,
        LinkKind::Setting,
        LinkKind::Contract,
        LinkKind::Runs,
        LinkKind::Queue,
        LinkKind::Package,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            LinkKind::Import => "import",
            LinkKind::Call => "call",
            LinkKind::Ref => "ref",
            LinkKind::Field => "field",
            LinkKind::Relation => "relation",
            LinkKind::Inherits => "inherits",
            LinkKind::Overrides => "overrides",
            LinkKind::Web => "web",
            LinkKind::Table => "table",
            LinkKind::Column => "column",
            LinkKind::Setting => "setting",
            LinkKind::Contract => "contract",
            LinkKind::Runs => "runs",
            LinkKind::Queue => "queue",
            LinkKind::Package => "package",
        }
    }

    pub fn parse(text: &str) -> Option<LinkKind> {
        LinkKind::ALL.into_iter().find(|k| k.as_str() == text)
    }
}

pub struct Map {
    pub repos: Vec<String>,
    pub files: Vec<MapFile>,
    pub symbols: Vec<MapSymbol>,
    pub links: Vec<Link>,
    pub unresolved: Vec<Unresolved>,
    pub questions: Vec<Question>,
    /// Other names a symbol goes by: the table that a model class is, and the column, as
    /// `berths.name`, that a field of it is
    pub aliases: Vec<(SymId, String)>,
    /// Text that `search` reads and no link is made from: the first line of a comment of a
    /// symbol, and the route that a function serves, as the code writes it
    pub notes: Vec<Note>,
    /// What each service of a Docker Compose file is, and which one uses which. They are kept apart
    /// from the links, because they say how a system is built and not what a change breaks.
    pub services: Vec<crate::services::ServiceFact>,
    pub service_uses: Vec<crate::services::ServiceUse>,
    /// Where each repository is on the disk
    pub roots: Vec<std::path::PathBuf>,
    /// Every file that the map can depend on, as it was when it was read
    pub sources: Vec<crate::world::Source>,
    /// What `index` was asked to read, so that it can be read again and checked for changes
    pub asked: Option<Asked>,
}

/// Text about a symbol that is kept for `search`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Note {
    pub symbol: SymId,
    /// `comment`, `route`, or `under` for the prefix of the router of a route
    pub kind: &'static str,
    pub text: String,
}

/// What `index` was asked to read
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Asked {
    /// The folders, as full paths
    pub folders: Vec<std::path::PathBuf>,
    /// Only repositories whose name starts with this were read
    pub only: String,
    /// The file with the answers of the user, and the hash of its text when it was read
    pub answers: std::path::PathBuf,
    pub answers_hash: String,
    /// The user asked that answers hide what looks like a password
    pub hide_passwords: bool,
}

/// An address that is not in the code. Somebody who knows where it goes can say so.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub repo: RepoId,
    /// The name of the setting
    pub name: String,
    pub uses: Vec<AddressUse>,
    /// Answers that fit at least one use, the best one first
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AddressUse {
    pub from: SymId,
    pub line: Line,
    /// The method and path, such as `GET /ships/{}`
    pub call: String,
}

pub struct MapFile {
    pub repo: RepoId,
    pub path: String,
    pub is_test: bool,
    pub has_errors: bool,
    /// Rust: a module written inside a file, which the map keeps as part of that file
    pub part: bool,
    /// The language or the format that the file was read as, as `Python` or `Docker Compose`
    pub kind: &'static str,
}

pub struct MapSymbol {
    pub file: FileId,
    pub qual: String,
    pub kind: Kind,
    pub line: Line,
    pub end: Line,
    pub parent: Option<SymId>,
    /// Go: the methods of a type that another file declares belong to that type. Such a part is
    /// not kept in the map.
    pub part_of: Option<SymId>,
    /// Test code in a file that is not a file of tests, as a Rust module under `#[cfg(test)]`
    pub test: bool,
}

#[derive(Debug, Clone)]
pub struct Link {
    pub from: SymId,
    pub to: SymId,
    pub kind: LinkKind,
    pub line: Line,
    /// One step depends on something the code states but does not guarantee.
    pub likely: bool,
    /// The first step is the use itself.
    pub proof: Vec<Step>,
}

/// A use that may be one of our symbols, but there is no proof of which one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Unresolved {
    pub from: SymId,
    pub line: Line,
    pub name: String,
    pub why: String,
    /// For a web call: the functions that it may reach
    pub maybe: Vec<SymId>,
}
