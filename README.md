<h1 align="center">
  <img src="docs/pictures/banner.svg" alt="CodeMozo. Catch what your AI coding agent missed." width="100%">
</h1>

<p align="center">
<strong>Know what breaks before an edit · find the callers left behind after it · see the tests that reach it</strong><br>
across repositories, APIs, databases and message queues
</p>

<p align="center">
  <a href="https://github.com/attentions-ai/CodeMozo/actions/workflows/checks.yml"><img src="https://github.com/attentions-ai/CodeMozo/actions/workflows/checks.yml/badge.svg?branch=main" alt="checks on main"></a>
  <a href="https://github.com/attentions-ai/CodeMozo/releases/latest"><img src="https://img.shields.io/github/v/release/attentions-ai/CodeMozo?label=release&color=0f766e" alt="the newest release"></a>
  <img src="https://img.shields.io/badge/licence-Apache_2.0-d29922" alt="licence: Apache 2.0">
  <img src="https://img.shields.io/badge/macOS_·_Linux_·_Windows_(new)-0e7490" alt="for macOS, Linux and Windows (new)">
  <img src="https://img.shields.io/badge/local_·_offline-15803d" alt="local and offline">
</p>

<p align="center">
  <a href="https://codemozo.ai">Website</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#what-you-can-do">What you can do</a> ·
  <a href="#with-an-ai-assistant">With an AI assistant</a> ·
  <a href="#how-it-compares">How it compares</a> ·
  <a href="docs/design.md">The design</a>
</p>

A change in one repository often breaks code in another one. A search by name does not find it: the
caller is behind a client class, a gateway, a web call, a queue or a setting. CodeMozo reads all your
repositories together, makes one map of them (an index: a graph of the code), and keeps the lines
that prove every link.

Ask what breaks when a function changes:

```text
$ codemozo breaks book_berth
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

This is the real answer for the small invented repositories (test fixtures) that come with CodeMozo.
`codemozo demo` writes them, so you can ask it yourself.

Web calls are linked to the routes of FastAPI and Flask only, so far.
[What it does not do yet](#what-it-does-not-do-yet) has the other limits.

![From the question, to what breaks, to the lines that prove it](docs/pictures/demo.gif)

## Quick start

**1. Install.** One line, for macOS and Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.sh | sh
```

And for Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.ps1 | iex
```

The script finds the built binary for your computer in the newest release, checks it against the
release's checksums, and says where it puts it before it does: `~/.local/bin` on macOS and Linux,
and a folder of your user on Windows, which it adds to your `PATH`. It asks for no password. Read
[install.sh](install.sh) or [install.ps1](install.ps1) first if you like.

<details>
<summary><strong>Or download it by hand</strong></summary>

| Computer | `target` |
|---|---|
| Mac with an Apple chip | `aarch64-apple-darwin` |
| Mac with an Intel chip | `x86_64-apple-darwin` |
| Linux on x86-64 | `x86_64-unknown-linux-gnu` |
| Linux on ARM | `aarch64-unknown-linux-gnu` |
| Windows on x86-64 | `x86_64-pc-windows-msvc` |

**macOS and Linux**, with `target` from the table:

```bash
target=aarch64-apple-darwin
curl -LO https://github.com/attentions-ai/CodeMozo/releases/download/v0.1.5/codemozo-0.1.5-$target.tar.gz
tar -xzf codemozo-0.1.5-$target.tar.gz
sudo mv codemozo-0.1.5-$target/codemozo /usr/local/bin/    # or any folder on your PATH
```

**Windows**, in PowerShell:

```powershell
curl.exe -LO https://github.com/attentions-ai/CodeMozo/releases/download/v0.1.5/codemozo-0.1.5-x86_64-pc-windows-msvc.zip
Expand-Archive codemozo-0.1.5-x86_64-pc-windows-msvc.zip -DestinationPath .
$bin = "$env:LOCALAPPDATA\Programs\codemozo"    # or any folder on your PATH
New-Item -ItemType Directory -Force $bin | Out-Null
Move-Item -Force codemozo-0.1.5-x86_64-pc-windows-msvc\codemozo.exe $bin
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$bin", "User")
```

Open a new PowerShell window after that, so that it knows the new `PATH`.

</details>

The [releases page](https://github.com/attentions-ai/CodeMozo/releases) has every version, with a
file `SHA256SUMS` to check a download against. The Linux binaries need glibc 2.35 or newer, as in
Ubuntu 22.04. The Windows binary needs nothing else installed.

With Rust on your computer, one line builds it from source instead:

```bash
cargo install --git https://github.com/attentions-ai/CodeMozo --locked codemozo
```

<details>
<summary><strong>What a build from source needs</strong></summary>

[Rust](https://rustup.rs) 1.90 or newer and a C compiler. On Windows that is the one of the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). The build
takes a few minutes. From a copy of the repository, it is `cargo install --path . --locked`.

</details>

**2. Try it**, on the small invented repositories that come with it:

```bash
codemozo demo                 # writes them to the folder codemozo-demo, and maps them
cd codemozo-demo
codemozo breaks book_berth    # prints the answer shown above
```

**3. Map your own code, and ask.** The same on every system:

```bash
cd ~/code                     # the folder that holds your repositories (on Windows: cd C:\code)
codemozo index .              # read them, and write the map
codemozo breaks Ship.sail     # Ship.sail stands for a name from your code
```

`codemozo index` writes the map, `codemozo.db`, into the folder that you run it in. Next to it, it
keeps `codemozo.db.facts`, which holds text of your code: do not commit that file. [Privacy](#privacy)
says what is in each.

**How long it takes.** On a MacBook Pro with an Apple M3 Max chip, 16 public Go repositories (1,037
files) take 0.7 seconds to map, and the map is 11 MB. All the public code of the accuracy run read
together (46,805 files) takes 70 seconds, and 59 seconds again after one file changed: a run after a
change still works out every link again. [The speed page](docs/speed.md) has the method.

To use it from Claude Code or Codex, run `codemozo install` and restart the assistant. It sets up
the ones that are on your computer. Start the assistant inside the folder that you mapped, so that
it finds the map.

## What you can do

| You want to know | Ask |
|---|---|
| Where is the code for this? | `codemozo search "book berth"` |
| What breaks when I change it? | `codemozo breaks book_berth` |
| What breaks when I only rename it? | `codemozo breaks book_berth --change rename` |
| What should I know before I edit it? | `codemozo context book_berth` |
| Which tests reach it, and how do I run them? | `codemozo tests book_berth` |
| What does this whole branch break? | `git diff main...HEAD \| codemozo breaks --patch -` |
| I edited the code. Which callers did I leave behind? | `git diff HEAD \| codemozo check` |
| How far can I trust this map? | `codemozo status` |
| Show me all of it as a picture. | `codemozo view` |

The names are from the invented repositories of step 2 of the quick start, so each line runs in
`codemozo-demo` as it is. The two lines with `git diff` need a repository of your own.

Name a thing as `book_berth`, `berth_routes.py::book_berth`, `berth_routes.py:28` or
`berth_routes.py`. `--proof` shows why each use is linked, `--all` shows every place, and `--json` is
for other programs.

> [!IMPORTANT]
> **Every answer comes with proof.** Each link keeps the files and lines that prove it, and says
> whether it is certain or likely. Two things with the same name are never linked because of the
> name. What CodeMozo cannot prove is listed apart, as not proven.

## With an AI assistant

An assistant edits the callers it can see. The ones in another file or another repository stay as
they were. CodeMozo gives the assistant the map, at the moments that matter:

<p align="center">
  <img src="docs/pictures/moments.svg" alt="Before an edit: codemozo context. After an edit: codemozo check. Before a merge: codemozo breaks with a patch." width="100%">
</p>

```bash
codemozo install --plan    # says what would change, and writes nothing
codemozo install           # sets up Claude Code and Codex
```

Then restart the assistant. The first of the three happens by itself: a hook runs before each edit.
The other two are tools that the assistant calls, and its skill says when. Any other assistant that speaks MCP can start `codemozo mcp` itself.

<details>
<summary><strong>Everything the assistant gets</strong></summary>

| | |
|---|---|
| **Twelve tools over MCP** | `context`, `check`, `status`, `index`, `find`, `search`, `breaks`, `tests`, `links`, `questions`, `answer` and `view`. They give the same answers as the commands. |
| **Hooks** | When a session or a subagent starts: where the map is. Before an edit: what other code uses the functions and classes that the edit changes. |
| **A skill** | When to ask what breaks, how to name things, and how to read the answer. |
| **Three agents** | A scout for a first look, a verifier that reads the proof of each use, and an auditor for a whole change. They only read. |

</details>

<details>
<summary><strong>What <code>codemozo install</code> writes, and where</strong></summary>

| | Claude Code | Codex |
|---|---|---|
| **Server** | `~/.claude.json` | its own part of `~/.codex/config.toml` |
| **Hooks** | `~/.claude/settings.json`, before Edit, MultiEdit and Write | `config.toml`, or `hooks.json` when there is one, before `apply_patch` |
| **Skill** | `~/.claude/skills/codemozo/` | `~/.agents/skills/codemozo/`, and a line in `~/.codex/AGENTS.md` |
| **Agents** | `codemozo-scout`, `codemozo-verifier`, `codemozo-auditor` in `~/.claude/agents/` | `codemozo_scout`, `codemozo_verifier`, `codemozo_auditor` in `~/.codex/agents/` |

It changes only what is its own. In a file that other things are in too, it changes only its own
entry. A file that it did not write is left alone. `codemozo uninstall` takes out what it wrote and
nothing else.

</details>

<details>
<summary><strong>Where the assistant finds the map, and when the map is old</strong></summary>

The tools and the hooks use `CODEMOZO_MAP` when it is set, and else `codemozo.db` in the working folder
or the nearest folder above it. So run `codemozo index ~/code` in `~/code`, and every session inside it
finds the map.

When the code changed after the map was made, every answer says so first. Run `codemozo index` again:
it reads only the files that changed.

</details>

## The view

`codemozo view` writes the whole map as one web page. It needs no server and has no access to the
network, so it can be sent like a document.

![What breaks when book_berth changes](docs/pictures/what-breaks.png)

- **It starts with a question:** what do you want to change? Type the name of a function, a class, a
  file, a table, a setting, a route or a repository.
- **What breaks comes first.** The uses that can break, the places that may behave differently, and
  the tests that reach it, by repository, with the same numbers as `codemozo breaks`.
- **Why** opens the proof of a row: each step, with its file and line.
- **Connections** is the second tab: what it uses and who uses it, with a colour for each kind of
  link.

## What it understands

**31 languages, at two depths.**

| | Languages | What it follows |
|---|---|---|
| <img src="https://img.shields.io/badge/Full-166534" alt="Full"> | Python, TypeScript, JavaScript, C#, Java, Kotlin, PHP, Apex, Go, Rust, Ruby, C, C++, Swift, Scala, Dart, Groovy, Objective-C, Lua, Elixir, PowerBuilder, and Razor views | Imports, calls, methods, parent classes and overrides, fields of a class, and the types of values, inside each repository and between them. |
| <img src="https://img.shields.io/badge/Lighter-0e7490" alt="Lighter"> | Haskell, OCaml, Bash, R, PowerShell, Zig, Erlang, Elm, Julia, F# | Definitions, imports, and calls in the same file or through an import. |

**What ties one repository to another.**

| | It follows |
|---|---|
| <img src="https://img.shields.io/badge/Shared_packages-0f766e" alt="Shared packages"> | An import of a package that another repository makes, and the version that is asked for. |
| <img src="https://img.shields.io/badge/Web_calls-0e7490" alt="Web calls"> | `httpx`, `requests`, `aiohttp`, `fetch`, axios and Angular's `HttpClient`, to routes of FastAPI and Flask, also through gateways. |
| <img src="https://img.shields.io/badge/Contracts-047857" alt="Contracts"> | OpenAPI, gRPC and GraphQL, and the clients that are written from them. |
| <img src="https://img.shields.io/badge/Fields_of_an_answer-115e59" alt="Fields of an answer"> | Removing a field from what a route answers (a response field) reaches the page that reads it. |
| <img src="https://img.shields.io/badge/Databases-166534" alt="Databases"> | SQL in files and in code, and models of Django, SQLAlchemy, Entity Framework, JPA and TypeORM, down to the column, and stored procedures. |
| <img src="https://img.shields.io/badge/Jobs_and_messages-b45309" alt="Jobs and messages"> | Celery, dramatiq, RQ, Sidekiq, Active Job, and Kafka and RabbitMQ with Spring. |
| <img src="https://img.shields.io/badge/Settings-d29922" alt="Settings"> | `.env`, Docker Compose, Kubernetes, Kustomize, Spring and .NET settings, to the code that reads them. The map keeps the name, never the value. |
| <img src="https://img.shields.io/badge/What_starts_the_code-a16207" alt="What starts the code"> | Dockerfiles, Compose, `package.json` scripts, Makefiles and CI steps, to the file they start (the entry points). |

[The design](docs/design.md) explains every rule, and what each one leaves out.

## How it compares

We made CodeMozo, and we ran this comparison ourselves, so read it as our own measurement. The
judges, the scorer and the list of repositories are in [`accuracy/`](accuracy/README.md). The script
there builds the maps of CodeMozo, Graphify and codebase-memory-mcp. The steps that ran CodeGraph and
GitNexus are not in the repository yet. Some languages have few calls between repositories in this
code, as C and Java, so read those numbers with care.

We ran five tools on the same public repositories in December 2026. For each language a judge that
knows the types, such as its compiler, named the right answers (the ground truth). The numbers are
the share of real calls that each tool found.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/between-dark.svg">
    <img src="docs/pictures/between.svg" alt="Calls between repositories that each tool found: CodeMozo 95%, CodeGraph 63%, codebase-memory-mcp 42%, GitNexus 36%, Graphify 9%, the middle of nine languages." width="880">
  </picture>
</p>

The chart shows, for each tool, the middle one of the nine languages (the median). In the table,
each cell is **found inside a repository / found between repositories**.

| Language | CodeMozo | CodeGraph | codebase-memory-mcp | GitNexus | Graphify |
|---|---|---|---|---|---|
| Go | **98.9% / 99.5%** | 97.2% / 86.6% | 89.8% / 86.5% | 72.0% / 35.6% | 56.9% / 22.7% |
| Java | **98.1% / 98.7%** | 85.7% / 86.2% | 79.7% / 78.2% | 64.6% / 53.6% | 73.5% / 64.7% |
| TypeScript | **96.0% / 88.7%** | 86.3% / 13.0% | 78.2% / 41.7% | 83.0% / 58.2% | 64.0% / 18.3% |
| PHP | **97.6% / 95.5%** | 84.3% / 68.8% | 80.7% / 30.5% | 86.5% / 65.0% | 73.7% / 47.6% |
| Kotlin | **95.2% / 95.0%** | 64.2% / 62.7% | 53.1% / 47.2% | 45.8% / 33.5% | 30.6% / 6.9% |
| Ruby | **96.2% / 94.6%** | 33.2% / 24.9% | 57.3% / 47.1% | 34.1% / 7.3% | 34.0% / 8.8% |
| C# | **90.9% / 96.0%** | 62.9% / 34.7% | 54.5% / 26.7% | 33.0% / 0% | 51.6% / 1.0% |
| JavaScript | **93.7% / 64.1%** | 81.3% / 10.3% | 69.1% / 21.8% | 69.1% / 20.5% | 57.1% / 0% |
| C | **94.3%** / 86.7% | 80.4% / **91.1%** | 77.6% / 11.1% | 71.5% / 71.1% | 77.1% / 2.2% |

For Graphify and codebase-memory-mcp, which each have two ways to read several repositories, the
better of the two is shown. This table is from a
[second run](docs/accuracy.md#a-second-run-with-five-tools), so its C# numbers differ from the first.
[The accuracy page](docs/accuracy.md) has every language, the wrong links
of each tool, tables and columns, the judges, the repositories and how they were counted.

Python and Rust are not in this table, because the second run did not cover them. The first run did,
with three of the tools: [its table](docs/accuracy.md#calls) has both.

> [!WARNING]
> **Where the others are ahead.** CodeGraph finds more calls between repositories in C. The others
> read more languages.

`cargo test` scores CodeMozo against [invented repositories](tests/worlds/README.md) where every line
has its right answer: all 3,430 links in 79 small repositories, and no wrong one. Your code can still
hold something it gets wrong. If you find a wrong or missing link, please
[tell us](CONTRIBUTING.md#a-wrong-or-missing-link).

## What it does not do yet

- It is new on Windows. Every test passes there on every change, and the hook that `codemozo install`
  writes is run there in Git Bash and in PowerShell. A whole session of Claude Code or Codex on
  Windows has not been tried yet. If you try one, please
  [tell us](https://github.com/attentions-ai/CodeMozo/issues/81) how it went.
- It is not in Homebrew or on crates.io. You install it with the script above, or build it.
- It does not search by meaning. `search` finds words, with no model.
- Web routes are read for FastAPI and Flask only. A web call to a route of another framework, as Express,
  Spring or ASP.NET, is not linked to the function that serves it.
- Not read yet: settings in Helm and Terraform, gRPC in Java and JavaScript, the clients of Kafka and
  RabbitMQ outside Spring, and package versions in `go.mod`, `Cargo.toml`, Maven and Gradle.

## Privacy

> [!NOTE]
> The map stays on your computer. CodeMozo works offline, never runs the code it reads, and never
> changes it.

The map holds names, places, the paths of web calls and the first line of
each comment, never the code itself and never the value of a setting. These can still be private, so
share the map and the page only with people who may see them.

**One file does hold text of your code.** Next to the map, `codemozo index` keeps a second file,
`codemozo.db.facts`, so that a file that did not change is not read again. It holds what was read
from each file, and with it strings that the code writes, as the text of an SQL query. It is for
the computer that made it: do not share it, and leave it out of what you commit or copy elsewhere.
`codemozo index --read-all` keeps no such file, and deletes one that an older run kept.

## Contributing

Every kind of help is welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how each one works.

- **Report a wrong or missing link.** This is the most useful report. Send the smallest piece of
  code that shows it, with invented names.
- **Add a language or a file format.** Each has a step-by-step guide.
- **Improve the core:** the linking rules, the commands, the view page, the tools for assistants,
  or the speed.
- **Improve the docs.**

For a security problem, see [SECURITY.md](SECURITY.md).

## Licence

CodeMozo is free to use, change and share under the [Apache License 2.0](LICENSE).

It builds two tree-sitter grammars that are not on crates.io, each under the MIT License: one for
PowerBuilder in [`grammars/powerscript`](grammars/powerscript), which started from the grammar by
Mortimer Gibbons, and one for Groovy in [`grammars/groovy`](grammars/groovy), by Murtaza Javaid.
