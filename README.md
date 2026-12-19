<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/logo-dark.svg">
    <img src="docs/pictures/logo.svg" alt="" width="128" height="96">
  </picture>
</p>

<h1 align="center">CodeZen</h1>

<p align="center"><strong>If I change this function or class, what breaks, in every repository, and why?</strong></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-Apache_2.0-111111" alt="Licence: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/reads-31_languages-111111" alt="Reads 31 languages">
  <img src="https://img.shields.io/badge/works-offline-111111" alt="Works offline">
</p>

![From seven repositories down to the lines that prove one link](docs/pictures/demo.gif)

CodeZen reads many repositories together and makes one map of them.

- **Across repositories.** It follows shared packages, and web calls from one service to another, also
  through client classes and a gateway, and from web pages to the services they call.
- **31 languages.** From Python, TypeScript, Java and C# to Go, Rust, C++ and PowerBuilder.
- **Databases.** SQL in files and in the code, and the models of Django, SQLAlchemy, Entity Framework,
  JPA and TypeORM, linked to the tables and columns they use, in every repository.
- **Measured.** On public repositories it found more of the real calls than Graphify and
  codebase-memory-mcp in each of the 14 languages it fully supports, and far fewer wrong links between
  repositories. [See how it compares](#how-it-compares).
- **With proof.** Every link keeps the files and lines that prove it, and how sure CodeZen is.
- **Never by name alone.** When CodeZen is unsure it says so, and keeps that apart from what it knows.
- **Safe to run.** It works offline, never runs the code it reads, and never changes it.
- **For AI assistants.** Claude Code and Codex can ask it what breaks before they change your code.

## Try it

You need [Rust](https://rustup.rs) 1.90 or newer and a C compiler. It runs on macOS and Linux, and has
not been tried on Windows yet.

In a copy of this repository, install it and try it on the invented repositories that come with it:

```bash
cargo install --path .
codezen index tests/worlds/harbor
codezen breaks book_berth
codezen view
```

Then give it your own folder of repositories, such as `codezen index ~/code`.

| Command | What it does |
|---|---|
| `codezen index FOLDER` | Reads the repositories and writes the map, `codezen.db`. Run it again after the code changes. |
| `codezen breaks NAME` | Says what breaks when you change something, and why. |
| `codezen view` | Writes the map as one web page, `codezen.html`. |
| `codezen ask` | Asks where addresses go that are not in the code. Every answer is optional. |
| `codezen links` | Prints every link as JSON. |
| `codezen score` | Compares the links with a list of right answers. |
| `codezen mcp` | Answers an AI assistant over MCP. |
| `codezen install` | Sets CodeZen up in Claude Code and Codex. `--plan` says what would change and writes nothing. |
| `codezen uninstall` | Takes out what `codezen install` wrote. |
| `codezen hook` | What the hooks of an assistant run: it reads one event and says what the map knows. |

## What breaks

```text
$ codezen breaks book_berth
book_berth
  function in berths/app/routes/berth_routes.py:28

DIRECT: can break when the name or the parameters change
  1 use in 1 repository
  harbor-kit
    harbor_kit/clients/berth_client.py:11  _BerthRoutes.book calls book_berth over the web  (likely)

INDIRECT: may behave differently
  2 places in 1 repository
  cargo
    app/service/dispatch_service.py:12  DispatchService.send -> _BerthRoutes.book -> book_berth  (likely)
    app/service/item_service.py:42  ItemService.unload -> _BerthRoutes.book -> book_berth  (likely)

TESTS that reach it
  0 directly, 1 through something else
  cargo
    tests/test_dispatch.py  1 function
```

- Name it as `Ship.sail`, `ship.py::Ship.sail`, `ship.py:12` or `ship.py`. When several things fit,
  CodeZen lists them and you choose.
- Uses that may be this one, but have no proof, come last under **NOT PROVEN**.
- `--proof` shows why each direct use is linked, and `--all` shows every place.
- `--json` is for other programs. It always holds everything, with a `version` that changes when the
  meaning of a field changes.

The answer is about the code in the folder. A service that installs an older version of a shared
package gets the change only when it updates.

## The view

`codezen view` writes one web page. Open it in a browser: it needs no server and has no access to the
network.

![What breaks when one method changes](docs/pictures/what-breaks.png)

- Start with all repositories, then go into a repository, a file, a class or function, and down to the
  lines that prove a link.
- A change always travels from left to right. What something depends on is on the left, and what it can
  break is on the right.
- **What breaks** shows the same answer as `codezen breaks`. Point at a place to see its route, and open
  **Why** to read it step by step.

The map and the page hold names, places and the paths of web calls, never source code. These can still be
private, so share them only with people who may see them.

## With an AI assistant

Claude Code and Codex can ask CodeZen before they change your code. They get:

| | |
|---|---|
| **Tools** | `status`, `index`, `find`, `breaks`, `links`, `questions`, `answer` and `view`, over MCP from `codezen mcp`. They give the same answers as the commands. |
| **Hooks** | When a session or a subagent starts: where the map is. Before an edit to a file that the map holds, in any language: what other code uses the functions and classes that the edit changes. |
| **Skill** | `codezen`: when to ask what breaks, how to name things, and how to read the answer. |
| **Agents** | A scout for a quick first look, a verifier that reads the proof of each use in the source, and an auditor for a full audit of a change. They only read. |

### Setting it up

```bash
cargo install --path .
codezen install --plan
codezen install
```

Without `--clients claude-code,codex`, it sets up the tools that are on your computer. The tools start the
program that ran `codezen install`, so run the one that `cargo install` made, not a build in `target`. Then
restart the tool.

| | Claude Code | Codex |
|---|---|---|
| **Server** | `~/.claude.json` | its own part of `~/.codex/config.toml` |
| **Hooks** | `~/.claude/settings.json`, before Edit, MultiEdit and Write | `config.toml`, or `hooks.json` when there is one, before `apply_patch` |
| **Skill** | `~/.claude/skills/codezen/` | `~/.agents/skills/codezen/`, and a line in `~/.codex/AGENTS.md` |
| **Agents** | `codezen-scout`, `codezen-verifier`, `codezen-auditor` in `~/.claude/agents/` | `codezen_scout`, `codezen_verifier`, `codezen_auditor` in `~/.codex/agents/` |

It follows `CLAUDE_CONFIG_DIR` and `CODEX_HOME` when they are set, and `--no-hooks` leaves the hooks out. It
changes only what is its own:

- In a file that other things are in too, such as `~/.claude.json`, it changes only its own entry. The rest
  stays as the tool wrote it.
- A skill or an agent keeps a hash of what was written, so it is updated or removed only while nobody has
  edited it.
- A file, or a server named codezen, that it did not write is left alone. `--force` replaces it.
- When it cannot read the settings of a tool, it changes nothing in that tool.

`codezen uninstall` takes out what it wrote and nothing else. `--plan` works there too.

### The map

The tools and the hooks use `CODEZEN_MAP` when it is set, and else `codezen.db` in the working folder or the
nearest folder above it. So when your repositories are side by side in `~/code`, run `codezen index ~/code`
in `~/code`, and every session inside it finds the map. You can also ask the assistant to make it. Make it
again after the code changes.

Any other assistant that speaks MCP can start `codezen mcp` itself.

## What it understands

CodeZen reads 31 languages, at two depths.

| | Languages | What it follows |
|---|---|---|
| **Full** | Python, TypeScript, JavaScript, C#, Java, Kotlin, PHP, Apex, Go, Rust, Ruby, C, C++, PowerBuilder, and Razor views | Imports, calls, methods, parent classes and overrides, fields of a class, and the types of values, inside each repository and between repositories through shared packages |
| **Lighter** | Swift, Scala, Lua, Elixir, Haskell, OCaml, Bash, R, PowerShell, Dart, Zig, Erlang, Elm, Groovy, Julia, Objective-C, F# | Definitions, imports, and calls in the same file or through an import. A call on a value whose type is unknown is reported as unknown. Groovy and Scala also see the classes of Java and Kotlin. |

Web services and the calls between them are followed to FastAPI routes, also those of a router made from a
class of the code that inherits from FastAPI's, as `class LampRouter(APIRouter)`: from Python with `httpx`,
`requests` or `aiohttp`, through gateways that list their services in YAML, and from web pages in
JavaScript and TypeScript with `fetch`, axios and Angular's `HttpClient`. The fields of what a route
answers are linked to the fields of the type that the page reads the answer as, so removing a field
from an answer reaches the page that reads it. A path alone, as `fetch("/api/ships/1")`, goes to the
address of the page, which CodeZen asks about, and so does a client made with one, as
`axios.create({ baseURL: "/api" })`.

API contracts in OpenAPI (also called Swagger), in YAML or JSON, are read too. Each operation, as
`GET /ships/{id}`, is linked to the route of its repository that serves it, so `breaks` on an operation shows
the route and every call that reaches it. When no route of the code serves an operation, as in a service
written with Spring or Express, a web call to that service is linked to the operation instead.
Clients made from a contract are followed too: openapi-fetch and openapi-react-query, as
`client.GET("/ships/{id}")`, and the code that hey-api and oazapfts write, as `ShipService.getShip()`.
So is a client that orval writes when the code is built, also when the repository does not keep it:
`orval.config.ts` names its contract, and orval names each function after an operation, as `useGetShip()`.

Tables in databases are followed too:

- **Where a table is defined.** `CREATE TABLE` and `CREATE VIEW` in SQL files and in the code, Alembic
  and Entity Framework migrations, and model classes: SQLAlchemy, SQLModel, Django, Entity Framework,
  JPA in Java and Kotlin, and TypeORM.
- **Where it is used.** SQL in `.sql` files and in the strings of the code, also SQL that the code puts
  together, and the calls of Entity Framework migrations. A foreign key is a relation between two
  tables.
- **Which database.** A name is not enough, so SQL is linked to a table that its own repository defines,
  or one from a repository whose models it uses. Otherwise CodeZen asks which database the
  repository uses, and keeps the use unresolved until it knows.
- **Columns.** The columns of `CREATE TABLE`, of migrations, and the fields of models, with the names
  they have in the database. SQL that names a column is linked to it, in the table of its own query or
  of one around it. When the column is in more than one of the tables, CodeZen says so and does not
  choose. `breaks berths.depth` asks for a column by its table.

Settings are followed too. Code that reads a setting, as `os.getenv("LOG_LEVEL")`, a field of a pydantic settings
class, `process.env.LOG_LEVEL`, Go's `os.Getenv`, Java's `System.getenv` or the like in C#, PHP, Ruby, Rust, C,
C++, Dart and Scala, is linked to each line that sets it for that code: in a `.env` file or a Dockerfile's `ENV` in its folder or a
folder above, and in a Docker Compose service, in any repository, that is built from that code. Code that gives the
name to a function of its own that reads it, as `must_env("PORT")`, reads it too. A setting of the same name
somewhere else is not linked. The map keeps the name and line of a setting, never its value. So renaming a setting
shows the files that still set the old name, and the code that no longer gets it.

Spring's `application.yml` and `application.properties` count for the code of their module, read with
`@Value("${ships.port}")` or a class with `@ConfigurationProperties`, and .NET's `appsettings.json` counts for the
code of its project, read with `Configuration["Ships:Port"]`, `GetValue` or `GetSection`. Each is found by the
names its library finds, so `SHIPS_MAXLOAD` in a `.env` file counts for Spring's `ships.max-load`, and
`Ships__Port` for .NET's `Ships:Port`. A program's settings also count for the projects it is built with, as the
.NET library that reads the connection string of the program that runs it.

Kubernetes manifests count as well. A container of a Deployment, a StatefulSet, a Job or the like gets the settings
of its `env`, and all the settings of each ConfigMap or Secret that its `envFrom` names. Its image is only a name,
so the settings reach code only when a file of the repositories builds that image: a Docker Compose service with
both `image:` and `build:`, or an image of Skaffold. The values of a Secret are not read at all.

When a setting gives an address, as `SIGNAL_URL: http://signal-api:8000`, and `signal-api` is a service of the same
Compose file, a web call made to that address is linked to the route of the code that the service is built from.

Not yet: settings in Helm, the code of an image that only a CI workflow builds, a .NET class of options bound with
`Configure<T>`, a column's name outside SQL, as the key of a dict, stored procedures, message queues and jobs, web
calls made through a generated client, and web calls from the other languages.

[The design](docs/design.md) explains the rules.

## How it compares

We ran CodeZen, [Graphify](https://github.com/Graphify-Labs/graphify) 0.9.130 and
[codebase-memory-mcp](https://github.com/DeusData/codebase-memory-mcp) 0.13.0 on the same public
repositories in December 2026. For each language a judge that knows the types, such as its compiler,
named the right answers. Graphify finds no calls in Apex or PowerBuilder, and codebase-memory-mcp
reads no PowerBuilder.

| Language | Calls found inside a repository | Calls found between repositories |
|---|---|---|
| | **CodeZen** / Graphify / codebase-memory-mcp | **CodeZen** / Graphify / codebase-memory-mcp |
| Python | **97.5%** / 83.1% / 84.3% | **94.6%** / 36.4% / 60.5% |
| TypeScript | **96.0%** / 64.0% / 78.2% | **88.7%** / 18.3% / 41.7% |
| JavaScript | **93.7%** / 57.1% / 69.1% | **64.1%** / 0% / 21.8% |
| C# | **96.5%** / 52.0% / 53.5% | **100%** / 1.0% / 5.0% |
| Java | **98.1%** / 73.7% / 77.7% | **98.7%** / 64.6% / 79.9% |
| Kotlin | **95.2%** / 30.6% / 53.7% | **95.0%** / 6.9% / 47.2% |
| PHP | **97.8%** / 73.7% / 80.6% | **95.5%** / 47.6% / 30.5% |
| Apex | **99.7%** / 0% / 69.7% | **99.0%** / 0% / 49.2% |
| Go | **98.9%** / 57.0% / 89.8% | **99.5%** / 22.7% / 86.5% |
| Rust | **94.7%** / 36.6% / 66.0% | **91.9%** / 0.2% / 46.3% |
| Ruby | **96.2%** / 34.0% / 57.2% | **94.6%** / 8.8% / 46.4% |
| C | **94.3%** / 77.1% / 77.6% | **86.7%** / 2.2% / 11.1% |
| C++ | **85.5%** / 28.2% / 47.2% | **89.2%** / 0% / 1.1% |
| PowerBuilder | **99.7%** / 0% / 0% | none in these repositories |

Of the links between repositories that the judges checked, 5 of 2,342 of CodeZen's were wrong,
190 of 737 of Graphify's and 1,408 of 2,530 of codebase-memory-mcp's.

The 17 languages with lighter support have no such judge, so a rule and a hand-checked sample decided
there. Over all 17, CodeZen found 92.8% of the calls, Graphify 15.5% (it reads 10 of these languages)
and codebase-memory-mcp 54.1%.
In Swift codebase-memory-mcp found more, but about a quarter of its Swift links were wrong.

For tables, a checker written for the test named the uses of tables in CKAN and its extensions, in two
sample databases written in SQL, and in code with models in TypeScript, Python, C# and Java. CodeZen
found 99.1% to 100% of them at their line. Graphify and codebase-memory-mcp linked tables only from SQL
files: by file and table they found at most 17.2% and 88.2%. Neither links columns. For columns,
sqlglot named the uses in the two sample databases: CodeZen found 88.5% of them and none was wrong.

Both other tools are ahead in other ways: they read more languages, are made for AI assistants to ask,
update their map after a change, and run on Windows. [The accuracy page](docs/accuracy.md) has every
number, the judges, the repositories and how they were counted.

## Accuracy on its own tests

`cargo test` scores CodeZen against [invented repositories](tests/worlds/README.md) where every line has
its right answer. A missing link and an extra link both fail. It finds all 1,416 links in 35 small
repositories, 428 of them between repositories, and no wrong one.

Those repositories were written together with CodeZen, so your code can still hold something it gets
wrong. For Python you can check that yourself:

- [`import_answers.py`](accuracy/import_answers.py) makes right answers for the imports in your code with
  Python's own parser, and `codezen score` compares them.
- [`second_opinion.py`](accuracy/second_opinion.py) compares the calls with Jedi, a separate tool, and
  shows where the two differ.

If you find a wrong or missing link, please [tell us](CONTRIBUTING.md#a-wrong-or-missing-link).

## Addresses that are not in the code

A service often finds another one through a setting, such as `papers_url`, and the code does not say
where it goes. An address that is only a host, as `http://localhost:8000`, does not say it either.
CodeZen does not guess. `codezen ask` shows each one with the answers that fit, and
you can skip any of them. `codezen ask --json` gives the same list to other programs. Your answers go
in `codezen.answers.toml`, and the next `codezen index` uses them.

## Licence

CodeZen is free to use, change and share under the [Apache License 2.0](LICENSE).

It builds two tree-sitter grammars that are not on crates.io, each under the MIT License: one for
PowerBuilder in [`grammars/powerscript`](grammars/powerscript), which started from the grammar by
Mortimer Gibbons, and one for Groovy in [`grammars/groovy`](grammars/groovy), by Murtaza Javaid.
