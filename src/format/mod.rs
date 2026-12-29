//! Every file format CodeMozo reads besides code: files that say how the code runs, as the settings
//! that a `.env` file or Docker Compose gives it. Each format lives in its own folder and describes
//! itself in a [`Spec`]: which files are its own and how to read one into a [`Config`].
//!
//! A format only says what its files hold. The shared core links it to the code: `settings.rs`
//! links the code that reads a setting to each place that sets it, and `web.rs` links routes and web
//! calls to the operations of a contract.
//!
//! To add a format, make its folder with a `mod.rs` that holds its `SPEC`, then add it to the `mod`
//! lines and to `formats!` below. `docs/adding-a-format.md` walks through it.

use crate::facts::Line;
use crate::world::RepoId;

pub mod shell;
pub mod yaml;

pub mod appsettings;
pub mod compose;
pub mod dockerfile;
pub mod env;
pub mod gateway;
pub mod graphql;
pub mod kubernetes;
pub mod kustomize;
pub mod lockfile;
pub mod makefile;
pub mod openapi;
pub mod package;
pub mod proto;
pub mod pyproject;
pub mod requirements;
pub mod skaffold;
pub mod spring;
pub mod tsconfig;
pub mod workflow;

/// What a format is and does
pub struct Spec {
    /// The name people know it by, as `Docker Compose`
    pub name: &'static str,
    /// Whether a file is of this format, by its name alone, as `docker-compose.yml`
    pub claims: fn(name: &str) -> bool,
    /// What one file holds. A file that turns out to be something else holds nothing.
    pub read: fn(source: &str) -> Config,
    /// The folder of the code that the file's settings count for, from its path in the repository.
    /// For most formats it is the file's own folder: [`folder`].
    pub home: fn(path: &str) -> &str,
    /// The size in bytes of the largest file that it reads. A larger one holds data, not settings.
    /// For most formats it is [`LARGEST`].
    pub largest: u64,
}

/// A larger file holds data, not what people write to say how code runs.
pub const LARGEST: u64 = 1 << 20;

/// The folder of a file, as `app` for `app/.env`, and empty for a file at the top
pub fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

macro_rules! formats {
    ($($format:ident => $spec:path),* $(,)?) => {
        /// A file format that CodeMozo reads
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Format {
            $($format),*
        }

        impl Format {
            /// Every format, in the order in which they claim a file
            pub const ALL: &[Format] = &[$(Format::$format),*];

            /// What the format is and does
            pub fn spec(self) -> &'static Spec {
                match self {
                    $(Format::$format => &$spec),*
                }
            }
        }
    };
}

// The first format that claims a file reads it. When it finds nothing there, the next one that claims
// the file reads it.
formats! {
    AppSettings => appsettings::SPEC,
    Compose => compose::SPEC,
    Dockerfile => dockerfile::SPEC,
    Env => env::SPEC,
    SpringYaml => spring::YAML,
    SpringProperties => spring::PROPERTIES,
    Skaffold => skaffold::SPEC,
    Package => package::SPEC,
    Requirements => requirements::SPEC,
    Pyproject => pyproject::SPEC,
    NpmLock => lockfile::NPM,
    PythonLock => lockfile::PYTHON,
    Makefile => makefile::SPEC,
    TsConfig => tsconfig::SPEC,
    Proto => proto::SPEC,
    GraphQl => graphql::SPEC,
    Kustomize => kustomize::SPEC,
    // These look at every YAML file that no other format reads.
    OpenApi => openapi::SPEC,
    Kubernetes => kubernetes::SPEC,
    Workflow => workflow::SPEC,
    Gateway => gateway::SPEC,
}

impl Format {
    /// The format that reads a file first, by its path in the repository
    pub fn of(path: &str) -> Option<Format> {
        Format::claiming(path).next()
    }

    /// Each format that may read a file, by its path in the repository, in the order in which they
    /// read it
    pub fn claiming(path: &str) -> impl Iterator<Item = Format> + '_ {
        let name = path.rsplit('/').next().unwrap_or(path);
        Format::ALL.iter().copied().filter(move |f| (f.spec().claims)(name))
    }
}

/// What one file says about how code runs
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub settings: Vec<Setting>,
    pub services: Vec<Service>,
    /// Named sets of settings that services take all of, as a Kubernetes ConfigMap
    pub groups: Vec<Group>,
    /// The web calls that a contract says a service answers, as OpenAPI's
    pub operations: Vec<Operation>,
    /// The lines that start a program, as a Dockerfile's `CMD`
    pub commands: Vec<Command>,
    /// The image that the file builds, as it is when a container starts
    pub image: Option<Image>,
    /// The image of each stage that has a name, as `FROM python AS tidy`, which a build can ask for
    pub stages: Vec<(String, Image)>,
    /// Each stage of a Dockerfile, in order: its name, and the image of a registry that it starts
    /// from, without the tag, as `postgres` for `FROM postgres:16`. None when a variable without a
    /// value names the image.
    pub bases: Vec<(Option<String>, Option<String>)>,
    /// Where a gateway sends people, as nginx's `proxy_pass http://bell:7070`, and the names that
    /// the file gives to sets of servers, which are no services
    pub routes: Vec<Route>,
    pub route_names: Vec<String>,
    /// The folder that a build writes, and the folder of the source that it is made from
    pub made: Option<Made>,
    /// The paths of a contract that another file writes. The world reads that file, because only it
    /// knows where the files are, and adds the operations.
    pub elsewhere: Vec<Elsewhere>,
    /// The types that a contract describes, and its sets of calls
    pub shapes: Vec<Shape>,
    /// The documents that ask a service for fields of its contract, as a query of GraphQL
    pub asks: Vec<Ask>,
    /// The package that the file is the manifest of, as `harbor-kit` at version `1.4.0`
    pub package: Option<Package>,
    /// The packages that the file asks for, each with the version it asks for
    pub needs: Vec<Need>,
}

/// The package that a manifest describes, as `name = "harbor-kit"` and `version = "1.4.0"`
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub name: String,
    /// None when the file gives no version, or a tool gives it when the package is built
    pub version: Option<String>,
    /// The line of its name
    pub line: Line,
    /// `"private": true` of npm: the package is never published, so only its own repository
    /// can ask for it
    pub private: bool,
}

/// A package that a file asks for, as `harbor-kit==1.2.0`
#[derive(Debug, Clone, PartialEq)]
pub struct Need {
    pub name: String,
    /// The version as the file writes it, as `==1.2.0` or `^1.2`. Empty when any version will do.
    pub version: String,
    pub line: Line,
    /// The file is a lock file: the version is the one that a tool picked.
    pub locked: bool,
}

/// A document that asks a service for fields, as `query ShipList { ships { name } }` of GraphQL
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// As `query ShipList`, or `fragment ShipParts`
    pub name: String,
    pub line: Line,
    /// The type whose fields it picks first, as `Query`
    pub on: String,
    pub picks: Vec<Pick>,
}

/// A field that a document asks for, and the fields it asks for inside it
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub name: String,
    pub line: Line,
    /// The type that the document says the field is of, as `... on Ship { name }`. None when it is
    /// the type that the field around it gives.
    pub on: Option<String>,
    pub picks: Vec<Pick>,
}

/// A type that a contract describes, with its fields, as a message of Protobuf. A set of calls is
/// one too, as a service of gRPC: its fields are the calls.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// As `Ship`, and `Ship.Hull` for a type written inside another
    pub name: String,
    pub line: Line,
    pub fields: Vec<Field>,
    /// Its fields are calls that a service answers.
    pub calls: bool,
    /// The names of its sets of fields of which one is filled, as a `oneof` of Protobuf. Code that a
    /// tool writes from the contract has these names too.
    pub sets: Vec<String>,
}

/// A field of a type, or a call of a set of calls
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub line: Line,
    /// The name that a call has between the services, as `/harbor.v1.ShipService/GetShip`. Two
    /// files that give the same name describe the same call.
    pub wire: Option<String>,
    /// The type of what the field holds, as `Ship` for `[Ship!]!`, when the format says it
    pub gives: Option<String>,
}

/// A path of a contract that another file writes, as `$ref: './paths/ships.yaml#/ship'`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Elsewhere {
    /// The path as the contract writes it, as `/ships/{id}`, and whole for each address of the service
    pub path: String,
    pub full: Vec<String>,
    /// The other file as the contract writes it, relative to the contract, as `./paths/ships.yaml`
    pub file: String,
    /// The place in that file, as `/ship`. Empty when the whole file is the path.
    pub at: String,
    /// The line of the contract that names the file
    pub line: Line,
}

/// A folder that a build writes, as `dist`, the folder of its source, as `src`, and the line that
/// says so
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Made {
    pub out: String,
    pub root: String,
    pub line: Line,
}

/// A line that starts programs, as `CMD ["python", "app/worker.py"]` or a Compose `command:`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Command {
    /// What the file calls it, as `CMD` or `command`
    pub name: String,
    pub line: Line,
    /// The service that it starts. None when it is of the file's own image.
    pub service: Option<String>,
    /// Each program that it starts, as the words written: `["python", "app/worker.py"]`. A word that
    /// the file does not give whole, as one with a variable, is empty.
    pub programs: Vec<Vec<String>>,
    /// The words that the image puts before the program, as its `ENTRYPOINT`, and their line
    pub entry: Option<(Vec<String>, Line)>,
    /// Whether it takes the place of the image's own entry words, as Compose's `entrypoint:`
    pub replaces_entry: bool,
    /// The folder of the repository that it runs in, when that is not the folder of its file, as
    /// `tools` for a step of a workflow, and empty for the top of the repository
    pub dir: Option<String>,
    /// The image as it is when the command runs. None when another file builds the image, and
    /// for a command of no service that runs in the folder of its file, as a script of
    /// `package.json`.
    pub image: Option<Image>,
}

/// What an image holds at one moment: the folder that a command runs in, and the files of the code
/// that were copied in
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Image {
    /// The folder that a command runs in, as `/srv`
    pub dir: String,
    pub copies: Vec<Copied>,
    /// The words that it puts before a command, as its `ENTRYPOINT`, and their line
    pub entry: Option<(Vec<String>, Line)>,
}

/// Files of the code copied into an image, as `COPY app tools/start.sh /srv/`
#[derive(Debug, Clone, PartialEq)]
pub struct Copied {
    /// The paths in the folder that the image is built from, as `app`
    pub from: Vec<String>,
    /// The whole path in the image, as `/srv`. It ends with `/` when it is a folder for sure.
    pub to: String,
    pub line: Line,
}

/// A web call that a contract describes, as `GET /ships/{id}`
#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    /// In capitals, as `GET`
    pub method: String,
    /// The path as the contract writes it, as `/ships/{id}`
    pub path: String,
    /// The whole path for each address the contract gives the service, as `/v1/ships/{id}`
    pub full: Vec<String>,
    /// The name the contract gives it, as `readShip`. A tool that writes a client names its functions after it.
    pub id: Option<String>,
    pub line: Line,
}

/// A named set of settings, as a Kubernetes ConfigMap or Secret. Its settings say its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub line: Line,
}

/// A setting that the file gives a value, as `LOG_LEVEL=debug`
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    /// The name the code reads it by, as `LOG_LEVEL`
    pub name: String,
    pub line: Line,
    /// The value, when the file writes one. It may be a password, so it is never kept in the map:
    /// only an address is used, to know where a web call goes.
    pub value: Option<String>,
    /// The service it is given to. None when it is for any code that reads the file.
    pub service: Option<String>,
    /// The group it is part of, which gives it to the services that take the group
    pub group: Option<String>,
}

/// A program that the file runs, as a service of Docker Compose
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Service {
    pub name: String,
    pub line: Line,
    /// The folder its code is built from, as the file writes it, relative to the file
    pub build: Option<Place>,
    /// Files of settings that it reads, as the file writes them, relative to the file
    pub env_files: Vec<Place>,
    /// The image it runs or builds, as `ghcr.io/harbor/signal-api:1.2`, and its line
    pub image: Option<(String, Line)>,
    /// The groups of settings that it takes all of, as Kubernetes' `envFrom`, and the line of each
    pub takes: Vec<(String, Line)>,
    /// The folder that its image is built from, which the paths of `COPY` start in, and the file
    /// that says how, as the file writes them, relative to the file
    pub context: Option<Place>,
    pub dockerfile: Option<Place>,
    /// The stage of the Dockerfile that it is built to, as Compose's `target:`. None for the last one.
    pub target: Option<String>,
    /// What the file gives to the build, as `api` for Compose's `args: { APP: api }`. A value may be
    /// a password, so it is never kept in the map.
    pub args: Vec<String>,
    /// The folder of the image that its command runs in, when the file gives one
    pub dir: Option<String>,
    /// The folders and files of the code that it sees at a place of its own, as Compose's
    /// `volumes: ["./docker:/app/docker"]`: the path as the file writes it, and the place
    pub mounts: Vec<(Place, String)>,
    /// The services that it waits for before it starts, as Compose's `depends_on`
    pub waits_for: Vec<Wait>,
    /// The service that it is made from, as Compose's `extends`, and the file that has it. No file
    /// is this one.
    pub extends: Option<(Option<Place>, String)>,
    /// What it takes back of the service that it is made from, as `ports` for Compose's `ports: !reset []`
    pub cleared: Vec<&'static str>,
    /// The label by which Traefik sends people to it, as `traefik.http.routers.bell.rule`
    pub label: Option<(String, Line)>,
    /// The ports that it opens, in the short form of Compose, as `127.0.0.1:8300:80`
    pub ports: Vec<String>,
}

/// A line of a gateway's file that says where people go
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// The word that says it, as `proxy_pass`
    pub by: String,
    /// What is written after it, as `http://${BELL_HOST}:7070`. It may hold a password, so it is
    /// never kept in the map.
    pub to: String,
    pub line: Line,
    /// Whether the word alone says that an address follows, so that `bell` is one too
    pub sure: bool,
}

/// A service that another one waits for
#[derive(Debug, Clone, PartialEq)]
pub struct Wait {
    pub service: String,
    pub line: Line,
    /// Whether it waits until that service has done its work and ended, so that one runs once
    pub until_done: bool,
}

/// A folder or file that a config file names, and the line that names it
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub path: String,
    pub line: Line,
    /// Where it is among the repositories that are read: the repository and the path inside it.
    /// The world fills this in, because only it knows where each repository is.
    pub found: Option<(RepoId, String)>,
}

impl Place {
    pub fn new(path: &str, line: Line) -> Place {
        Place { path: path.to_string(), line, found: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_has_its_own_name() {
        let mut names: Vec<&str> = Format::ALL.iter().map(|f| f.spec().name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Format::ALL.len());
    }

    #[test]
    fn code_is_no_format() {
        for path in ["app/main.py", "src/ship.ts", "Cargo.toml", "envoy.py", "environment.ts"] {
            assert_eq!(Format::of(path), None, "{path}");
        }
        // Any YAML file may be a contract, a Kubernetes manifest or a workflow, which its text tells.
        let formats: Vec<Format> = Format::claiming("app/services.yaml").collect();
        assert_eq!(formats, [Format::OpenApi, Format::Kubernetes, Format::Workflow, Format::Gateway]);
        for path in ["src/ship.py", "lib/rope.rb", "app/main.go"] {
            assert!(crate::lang::Lang::of(path).is_some(), "{path}");
        }
    }

    #[test]
    fn no_language_claims_a_format() {
        for path in [".env", "deploy/.env.local", "lantern.env", "docker-compose.yml", "compose.yaml", "Dockerfile", "web/api.Dockerfile"] {
            assert!(Format::of(path).is_some(), "{path}");
            assert_eq!(crate::lang::Lang::of(path), None, "{path}");
        }
    }
}
