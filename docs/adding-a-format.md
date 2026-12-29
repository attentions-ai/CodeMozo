# Adding a format

This is how to add a file format to CodeMozo: a file that is not code but says how code runs, as a `.env` file,
Docker Compose, Kubernetes or Helm. With Claude Code, type `/add-format <format>` and it walks
you through these steps. Read `CLAUDE.md` first: its rules hold for every step.

## What a format gives

CodeMozo answers "if I change this, what breaks?". A format helps when its files and the code depend on each
other. Today that is **settings**: code reads `LOG_LEVEL`, and a file gives it a value. Rename the setting in
the code, and the file no longer sets it. Rename it in the file, and the code no longer gets it.

A format only says what its files hold. Its reader turns one file into a `Config` (`src/format/mod.rs`):

- **settings**: each name, its line, its value, and the service it is given to, if any;
- **services**: each program the file runs, the folder its code is built from, and the files of settings it
  reads;
- **operations**: each web call that a contract describes, as OpenAPI's `GET /ships/{id}`, with its whole
  path for each address of the service. `src/web.rs` links the route that serves it and the web calls that
  reach it.
- **shapes**: each type that a contract describes, with its fields, as a message of Protobuf or a type of
  GraphQL. A set of calls is a shape too, as a service of gRPC or GraphQL's `Query`: its fields are the
  calls. `src/rpc.rs` links gRPC code to them, and `src/graphql.rs` the resolvers of GraphQL.
- **asks**: each document that asks a service for fields, as a query of GraphQL, with the fields it picks.
  `src/graphql.rs` links each pick to the field of the schema.
- **package** and **needs**: the package that a manifest names, with its version, and each package that a
  file asks for, with the version it asks for, as `harbor-kit==1.2.0` in a `requirements.txt`. A lock file
  gives the version that a tool picked. `src/packages.rs` links each line that asks to the manifest that
  names the package.
- **commands**: each line that starts a program, as a Dockerfile's `CMD ["python", "app/worker.py"]`, with
  the words of each program. A Dockerfile also gives the **image**: the folder that a command runs in, and
  the files of the code that `COPY` put there. `src/runs.rs` links a command to the file of the code that
  it starts. Rename or move the file, and the command no longer starts. `src/format/shell.rs` reads a line
  of the shell into its programs.

The shared core then links the code to them (`src/settings.rs`). A setting is found by its name, but never by
its name alone, because two programs can each read a `PORT`. The place must set it for the code that reads it:

- a setting of no service, as a line of a `.env` file, counts for the code in the file's folder and the
  folders below it;
- a setting of a service, as one of Compose, counts for the code that the service is built from, in any
  repository, and so do the settings of the files that the service reads.

These rules depend on what a file says, not on its format. A new format whose settings follow one of them
needs nothing new in the core.

The map keeps the name and line of each setting, never its value, because a value may be a password.

## Which formats are built, and which are ready to add

A format is ready when everything it says fits in a `Config` and one of the rules above. Others need a new
rule in the core first: ask a maintainer, and do not start them.

| Format | State | What it needs |
|---|---|---|
| `.env` files | Built | |
| Docker Compose | Built | |
| `.flaskenv` | Built | Read as a `.env` file |
| Dockerfile (`ENV`) | Built | Only the stages of the image that runs count |
| Other files of `NAME=value` lines | Ready | Settings of no service, as in `.env` |
| Workflows of CI, as GitHub Actions (`env:`) | Not ready | A rule that a workflow's settings count for the code it runs |
| Kubernetes | Built | A container's code is found from a file that builds its image |
| Skaffold | Built | Says which code each image is built from |
| Kustomize (`kustomization.yaml`) | Built | A ConfigMap or Secret that a generator makes from `literals` is a group of settings. One made from files is not read |
| Helm | Not ready | A chart's templates are not YAML until Helm fills them in. Which settings a container gets depends on `if`, `range` and `include` of the template language and on the values of each release, so reading them without Helm would be a guess |
| `package.json` (`scripts`, `bin`) | Built | Commands that run in the folder of the file |
| Makefile | Built | Each line of a task is a command that runs in the folder of the file |
| GitHub workflow (`.github/workflows`) | Built | Each step with `run:` is a command that runs at the top of the repository |
| Gateways (nginx, Caddy, Envoy, Kong, HAProxy, Apache, Traefik) | Built | A line that sends people to a service of the same Compose file is a use of it. The file counts only when a gateway of a Compose file gets it. Routes that a program writes when it starts are not read |
| `tsconfig.json` (`outDir`, `rootDir`) | Built | The folder that the build writes, and the folder of its source |
| `appsettings.json` (.NET) | Built | C# reads `Configuration["Ships:Port"]` |
| `application.yml`, `.properties` (Spring) | Built | Java and Kotlin read `@Value("${ships.port}")` and `@ConfigurationProperties` |
| OpenAPI (Swagger) | Built | A route of the same repository serves an operation. An operation that no route serves stands in for one |
| Protobuf (`.proto`) | Built | The code that protoc writes for Go and Python says its contract, and its names are fixed by the tool |
| GraphQL (`.graphql`, `.graphqls`, `.gql`) | Built | Spring, DGS and NestJS mark the function that answers a field. A document picks fields of the schema |
| `requirements.txt`, `pyproject.toml` | Built | The package of the folder, and the packages it asks for with their versions |
| `package-lock.json`, `poetry.lock`, `uv.lock` | Built | The version of each package that a tool picked |
| Other manifests and lock files (`go.mod`, `Cargo.toml`, `pom.xml`, `Gemfile.lock`, `yarn.lock`) | Ready | Packages and versions, as the ones above |
| Terraform | Not ready | It needs a grammar for HCL, and a rule for each kind of resource of each cloud that says which code it runs and which settings it gets. `Config` cannot say what a resource is yet |

## The steps

### 1. A branch

```bash
git switch main
git pull
git switch -c format/dockerfile
```

### 2. How to read it

Never write a parser. Use one of these:

- YAML or JSON: `super::yaml::read`, which gives a tree that keeps the line of every value. See `compose`.
- Lines of `NAME=value`: the shell's grammar, as `env` does.
- Anything else: a tree-sitter grammar from crates.io, with an MIT or Apache licence, that works with the
  version of `tree-sitter` in `Cargo.toml`. If none fits, stop and ask a maintainer.

### 3. The folder and its Spec

Make `src/format/<format>/mod.rs`. Its first lines are the Spec, as in `src/format/env/mod.rs`:

```rust
pub static SPEC: Spec = Spec { name: ".env", claims, read, home: super::folder, largest: super::LARGEST };

/// `.env`, `.env.local`, `.env.example`, `lantern.env` and Flask's `.flaskenv`
fn claims(name: &str) -> bool {
    name == ".env" || name == ".flaskenv" || name.starts_with(".env.") || name.len() > 4 && name.ends_with(".env")
}
```

`claims` gets the file's name alone. It must claim no file that a language reads: the tests in
`src/format/mod.rs` check that. Two formats may claim the same files when the text tells whose a file is, as
OpenAPI and Kubernetes both claim every YAML file. The first one that finds something in a file keeps it.

`read` gets the text of the file and gives a `Config`. Give each setting the line where its name is. A file
that turns out to be something else gives an empty `Config`, and the next format that claims it reads it.

`home` gives the folder of the code that the file's settings count for. For most formats it is the file's own
folder. `largest` is the size of the largest file that the format reads, in bytes. For most formats it is
`LARGEST`, 1 MiB: a larger file holds data. A tool can write a larger one, as OpenAPI's contracts.

### 4. Two lines in the list

In `src/format/mod.rs`, add `pub mod <format>;` to the `mod` lines and `<Format> => <format>::SPEC,` to
`formats!`, as the formats there do. The first format that claims a file reads it.

### 5. Tests for the reader

At the end of your `mod.rs`, write tests that read a few lines and check every setting, service and line, as
`compose` and `env` do. Test the names your `claims` takes and some it must not take.

### 6. The test repositories

In `tests/worlds/harbor/`, add your format's file to a repository that reads its settings, or make a small
invented one in the harbor style. `lantern-app`, `signal-api` and `harbor-deploy` show how.

End each line of code that reads a setting with its right answer: `# => setting .env::LOG_LEVEL` for a setting
of a file in the same repository, and `# => setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL`
for a setting of a Compose service in another one. The config file itself has no marks.

Put in the traps too: a setting with the same name in a file that does not count for the code. That line must
have no mark, so a link there is wrong.

Run `cargo test` and see it fail. Then make it pass. Every test must pass, not only yours.

### 7. When it needs more

If your format says something that `Config` cannot hold, or its settings count for code by a rule that
`src/settings.rs` does not have, stop. Write down what it needs, with an example from your test repositories,
in the pull request. A maintainer adds it to the core in its own pull request. Do not change
`src/settings.rs`, `src/format/mod.rs` or another core file in a format's pull request.

The same holds for how code reads a setting. Each language lists its ways in its Spec: `settings` for
functions such as Go's `os.Getenv("PORT")`, `setting_maps` for objects whose items are settings, as Ruby's
`ENV["PORT"]`, and `setting_objects` for objects whose fields are settings, as `process.env.PORT`. A
language's own pull request adds them.

### 8. Check it on public code

There is no compiler that judges settings, so the check is by hand:

1. Pick 5 to 10 public repositories that use your format and read their settings. Ask before you download
   anything. Never build or run what you download.
2. Build CodeMozo's map and list its setting links: `codemozo links --kind setting`.
3. Check 50 of them by hand: is each one a real read of a setting that this file gives to this code? Then
   look for reads that have no link and should.

Put the numbers in the pull request: how many links, how many were right, and what was missed.

### 9. The pull request

Run `cargo test` once more, push your branch, and open a pull request with the template filled in.
