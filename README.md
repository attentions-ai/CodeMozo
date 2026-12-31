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
  <a href="#what-it-understands"><img src="https://img.shields.io/badge/languages-31-7c3aed" alt="31 languages"></a>
  <img src="https://img.shields.io/badge/macOS_·_Linux_·_Windows-0e7490" alt="for macOS, Linux and Windows">
  <img src="https://img.shields.io/badge/local_·_offline-15803d" alt="local and offline">
  <a href="https://codemozo.ai"><img src="https://img.shields.io/badge/website-codemozo.ai-1d4ed8" alt="Website: codemozo.ai"></a>
  <a href="https://glama.ai/mcp/servers/attentions-ai/CodeMozo"><img src="https://glama.ai/mcp/servers/attentions-ai/CodeMozo/badges/score.svg" alt="CodeMozo on Glama, a directory of MCP servers"></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#what-you-can-do">What you can do</a> ·
  <a href="#with-an-ai-assistant">With an AI assistant</a> ·
  <a href="#how-it-compares">How it compares</a> ·
  <a href="docs/design.md">The design</a>
</p>

**Change a function in one repository, and code in another repository can break.** CodeMozo reads
all your repositories together and tells you what breaks, before you change it.

![The page that codemozo view writes. It shows what breaks when the function book_berth changes: 1 use can break and 2 places may behave differently, in 2 other repositories. Then the question it started from, and the lines that prove the use.](docs/pictures/demo.gif)

*What breaks when the function `book_berth` changes: 1 use can break and 2 places may behave differently,
in 2 other repositories. This is the page
that `codemozo view` writes, on the example that comes with CodeMozo.*

It runs on your computer, works offline, and never runs or changes your code. Web calls are followed
for FastAPI and Flask so far: [what it does not do yet](#what-it-does-not-do-yet).

## Quick start

On macOS and Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.ps1 | iex
```

That is all. The script asks for no password. You can read [install.sh](install.sh) or
[install.ps1](install.ps1) first.

<details>
<summary><strong>Other ways to install</strong></summary>

**Download it by hand.**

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
curl -LO https://github.com/attentions-ai/CodeMozo/releases/download/v0.1.12/codemozo-0.1.12-$target.tar.gz
tar -xzf codemozo-0.1.12-$target.tar.gz
sudo mv codemozo-0.1.12-$target/codemozo /usr/local/bin/    # or any folder on your PATH
```

**Windows**, in PowerShell:

```powershell
curl.exe -LO https://github.com/attentions-ai/CodeMozo/releases/download/v0.1.12/codemozo-0.1.12-x86_64-pc-windows-msvc.zip
Expand-Archive codemozo-0.1.12-x86_64-pc-windows-msvc.zip -DestinationPath .
$bin = "$env:LOCALAPPDATA\Programs\codemozo"    # or any folder on your PATH
New-Item -ItemType Directory -Force $bin | Out-Null
Move-Item -Force codemozo-0.1.12-x86_64-pc-windows-msvc\codemozo.exe $bin
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$bin", "User")
```

Open a new PowerShell window after that, so that it knows the new `PATH`.

The [releases page](https://github.com/attentions-ai/CodeMozo/releases) has every version, with a
file `SHA256SUMS` to check a download against. The Linux binaries need glibc 2.35 or newer, as in
Ubuntu 22.04. The Windows binary needs nothing else installed.

**Build it from source**, with Rust on your computer:

```bash
cargo install --git https://github.com/attentions-ai/CodeMozo --locked codemozo
```

The build needs [Rust](https://rustup.rs) 1.90 or newer and a C compiler. On Windows that is the one of the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). The build
takes a few minutes. From a copy of the repository, it is `cargo install --path . --locked`.

</details>

## Try it

CodeMozo comes with a small example: 79 tiny made-up repositories (test fixtures). It reads them
all, makes one map, and answers from it:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/how-it-works-dark.svg">
    <img src="docs/pictures/how-it-works.svg" alt="How CodeMozo works. It reads the repositories of the example, here berths, harbor-kit and cargo. It makes one map, which stays on your computer. Asked what breaks when book_berth changes, it answers: a use in harbor-kit can break, 2 places in cargo may behave differently, and a test in cargo reaches it." width="100%">
  </picture>
</p>

Ask it what breaks when one of their functions changes:

```bash
codemozo demo
cd codemozo-demo
codemozo breaks book_berth
```

<p align="center">
  <img src="docs/pictures/answer.svg" alt="The answer in a terminal. book_berth is a function in the repository berths. Direct: 1 use in harbor-kit can break. Indirect: 2 places in cargo may behave differently. Tests: 1 test in cargo reaches it." width="100%">
</p>

One function, and three repositories are touched: a caller in `harbor-kit` can break, two places in
`cargo` may behave differently, and one test reaches it.

<details>
<summary><strong>The same answer as text</strong></summary>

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

`--proof` shows why each use is linked, `--all` shows every place, and `--json` is for other programs.

</details>

`codemozo view` shows the same as a page, as in the recording at the top.

## Use it on your code

```bash
cd ~/code                     # the folder that holds your repositories
codemozo index .              # makes the map
codemozo breaks Ship.sail     # Ship.sail stands for a name from your code
```

- **The map** (an index: a graph of your code) is the file `codemozo.db` in that folder. Do not commit
  `codemozo.db.facts`, the file next to it: it holds text of your code.
- **It is quick.** 16 public Go repositories take under a second. [The speed page](docs/speed.md) has
  the numbers for more code.
- **It stays current.** After a pull, a branch switch or a commit, the next question makes the map
  again first, when that takes a few seconds. After an edit that is not committed, run
  `codemozo index` again yourself. [When the map is old](#with-an-ai-assistant) has the rules.
- **You can do all of this in a chat too.** Run `codemozo install` once, restart Claude Code or Codex, and
  ask it to index the project. [More on that](#with-an-ai-assistant).

## What you can do

| You want to know | Ask | When |
|---|---|---|
| Where is the code for this? | `codemozo search "book berth"` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| What breaks when I change it? | `codemozo breaks book_berth` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| What breaks when I only rename it? | `codemozo breaks book_berth --change rename` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| What should I know before I edit it? | `codemozo context book_berth` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| Which tests reach it, and how do I run them? | `codemozo tests book_berth` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| What do I need to write one more like it? | `codemozo like ItemService` | <img src="https://img.shields.io/badge/before_you_edit-0f766e" alt="before you edit"> |
| I edited the code. Which callers did I leave behind? | `git diff HEAD \| codemozo check` | <img src="https://img.shields.io/badge/after_you_edit-b45309" alt="after you edit"> |
| What does this whole branch break? | `git diff main...HEAD \| codemozo breaks --patch -` | <img src="https://img.shields.io/badge/after_you_edit-b45309" alt="after you edit"> |
| How far can I trust this map? | `codemozo status` | <img src="https://img.shields.io/badge/any_time-475569" alt="any time"> |
| Does my code hold passwords that an answer can show? | `codemozo passwords` | <img src="https://img.shields.io/badge/any_time-475569" alt="any time"> |
| Show me all of it as a picture. | `codemozo view` | <img src="https://img.shields.io/badge/any_time-475569" alt="any time"> |
| How is my system built? | `codemozo view`, then the tab **Architecture** | <img src="https://img.shields.io/badge/any_time-475569" alt="any time"> |

<details>
<summary><strong>How to name a thing, and where these lines run</strong></summary>

- **Name a thing** as `book_berth`, `berth_routes.py::book_berth`, `berth_routes.py:28` or
  `berth_routes.py`.
- **The names are from the example** of [Try it](#try-it), so each line runs in `codemozo-demo` as it
  is. The two lines with `git diff` need a repository of your own.

</details>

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
codemozo install           # sets up the assistants that are on this computer
```

Then restart the assistant. **From here on you can stay in the chat.** Open a session in the folder of your
project and type:

```text
Use CodeMozo to index this project.
```

| Step | Where | How often |
|---|---|---|
| Install CodeMozo and run `codemozo install` | Terminal | Once per computer |
| Index a project | Chat or terminal | Once per project |
| Ask what breaks | Chat or terminal | Any time |

**Each project can have its own map.** In Claude Code and Codex, a session uses the map in the folder that you
opened it in, or in the nearest folder above it. So index each project in its own folder, and a session in one
answers from that one.

**In Claude Code and Codex,** the first of the three moments happens by itself: a hook runs before each edit. The
other two are tools that the assistant calls, and its skill says when.

**Cursor and VS Code (Copilot)** get the same thirteen tools from `codemozo install`, without the hooks, the
skill and the guard. For any other assistant that speaks MCP, `codemozo install --print` shows what to put in
its settings.

<details>
<summary><strong>Claude Desktop, without a terminal</strong></summary>

1. Download the file for your computer from the [latest release](https://github.com/attentions-ai/CodeMozo/releases/latest).
   Its name ends in `.mcpb`: `darwin-arm64` is a Mac with an Apple chip, `darwin-x64` a Mac with an Intel chip,
   and `win32-x64` is Windows.
2. Open it with Claude Desktop, and choose the folder with your code.
3. Ask in a chat: *Use CodeMozo to index my code.*

Every chat then uses that one folder. If you work on several projects, Claude Code or Codex fits better: there
the map follows the session.

</details>

**It works with small models that you host yourself.** Your model doesn't have to search the whole
repository for what to change. `codemozo like` lists the pieces of a feature that you already have, so you
can give your model one piece at a time. CodeMozo finds the places. Your model writes the code.
[What happened when a 7B model got a real feature to build](https://codemozo.ai/guides/adding-a-feature-with-a-7b-model)

**Send fewer passwords to the model.** Claude Code and Codex send what they read to a model that you do not
host. The guard sits in between. When the assistant opens a file, searches, or runs a command, what looks like a
password or a key reaches the model as `[hidden]`. Your files stay as they are.

```bash
codemozo install --guard      # --no-guard takes it out again
```

It is off until you ask for it. In Codex, type `/hooks` afterwards and trust the hooks of codemozo. The guard
lowers the risk and does not remove it: it can miss a password, and it does not hide what you type yourself.

<details>
<summary><strong>What the guard does not cover</strong></summary>

| | What still reaches the model |
|---|---|
| **Claude Code** | The output of a command that fails, and the new lines of a file that changes after it was read. Before version 2.1.299, the guard hides nothing. |
| **Codex** | What a slow command prints while it still runs. |
| **Both** | A password that does not look like one, and what you type or paste. When the guard itself fails, the text goes through as it is. |

The rest of your code goes to the model as before.

</details>

<details>
<summary><strong>Everything the assistant gets</strong></summary>

| | |
|---|---|
| **Thirteen tools over MCP** | `context`, `check`, `status`, `index`, `find`, `search`, `breaks`, `tests`, `like`, `links`, `questions`, `answer` and `view`. They give the same answers as the commands. |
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
| **Guard**, with `--guard` | `settings.json`: two more hooks, and a setting for files named with `@` | two more hooks, beside the others |
| **Skill** | `~/.claude/skills/codemozo/` | `~/.agents/skills/codemozo/`, and a line in `~/.codex/AGENTS.md` |
| **Agents** | `codemozo-scout`, `codemozo-verifier`, `codemozo-auditor` in `~/.claude/agents/` | `codemozo_scout`, `codemozo_verifier`, `codemozo_auditor` in `~/.codex/agents/` |

It changes only what is its own. In a file that other things are in too, it changes only its own
entry. A file that it did not write is left alone. `codemozo uninstall` takes out what it wrote and
nothing else.

Cursor gets one entry in `~/.cursor/mcp.json`, and VS Code (Copilot) one in `~/.copilot/mcp-config.json`.

</details>

<details>
<summary><strong>Where the assistant finds the map, and when the map is old</strong></summary>

The tools and the hooks use `CODEMOZO_MAP` when it is set, and else `codemozo.db` in the working folder
or the nearest folder above it. So run `codemozo index ~/code` in `~/code`, and every session inside it
finds the map.

After a pull, a branch switch or a commit, CodeMozo makes the map again by itself before it answers,
and the answer starts with `Map updated`. It does so when the last run of `codemozo index` took less
than 5 seconds. It reads the local `.git` only, and never pulls or fetches. `CODEMOZO_REFRESH=off`
turns this off, and `CODEMOZO_REFRESH=30` sets the limit to 30 seconds.

In every other case an answer from an old map says so first. That is so on large code, in a folder
that is no git repository, and after an edit that is not committed: `codemozo check` needs the map of
the code before the edit. Then run `codemozo index` again yourself: it reads only the files that changed.

</details>

## The view

`codemozo view` writes the whole map as one web page. It needs no server and has no access to the
network, so it can be sent like a document.

![The page that codemozo view writes, on the example. First all 79 repositories, with a line for each kind of link between them. Then one repository, berths, and the three repositories that use it. Then the connections of one function: what it uses and who uses it.](docs/pictures/view.gif)

- **It starts with a question:** what do you want to change? Type the name of a function, a class, a
  file, a table, a setting, a route or a repository.
- **What breaks comes first.** The uses that can break, the places that may behave differently, and
  the tests that reach it, by repository, with the same numbers as `codemozo breaks`.
- **Why** opens the proof of a row: each step, with its file and line.
- **Connections** is the second tab: what it uses and who uses it, with a colour for each kind of
  link.

**See how your system is built.** The tab **Architecture** on the first page draws the services of your
Docker Compose file: which one uses which, where the databases and queues are, and the way that a
request probably takes. You draw nothing yourself.

<p align="center">
  <a href="docs/pictures/architecture.svg"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/architecture-dark.svg">
    <img src="docs/pictures/architecture.svg" alt="The architecture of PostHog, a public product with 54 services, as CodeMozo draws it. People reach proxy, then web, then recording-api. Around them stand the services that each one uses, the databases and message queues, and the services that nothing was found to call." width="100%">
  </picture></a>
</p>

*[PostHog](https://github.com/PostHog/posthog), a public product with 54 services, drawn from its
`docker-compose.hobby.yml` and the settings files that belong to it, in December 2026. Click the picture
to see it larger.*

- **Click a service** to see everything it uses and what uses it, with the file and line that prove each one.
- **A solid line** was found in the code. **A dashed line** was found only in the settings,
  as every line of this picture.
- **Save as picture** gives you an SVG file for your own documents.
- **The picture leaves some lines out** so that you can read it, and the page says how many.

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
judges, the scorer, the list of repositories and the steps that ran all five tools are in
[`accuracy/`](accuracy/README.md), so you can run it again. Some languages have few calls between
repositories in this code, as C and Java, so read those numbers with care.

We ran five tools on the same public repositories in December 2026. For each language a judge that
knows the types, such as its compiler, named the right answers (the ground truth). The numbers are
the share of real calls that each tool found.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/between-dark.svg">
    <img src="docs/pictures/between.svg" alt="Calls between repositories that each tool found: CodeMozo 95%, CodeGraph 63%, codebase-memory-mcp 42%, GitNexus 36%, Graphify 9%, the middle of eleven languages." width="880">
  </picture>
</p>

The chart shows, for each tool, the middle of the eleven languages (the median). Language by
language:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/between-languages-dark.svg">
    <img src="docs/pictures/between-languages.svg" alt="Calls between repositories that each tool found, language by language. CodeMozo finds the most in ten of the eleven languages, and CodeGraph in C. The table below has every number." width="100%">
  </picture>
</p>

<details>
<summary><strong>Every number, inside a repository and between repositories</strong></summary>

Each cell is **found inside a repository / found between repositories**.

| Language | CodeMozo | CodeGraph | codebase-memory-mcp | GitNexus | Graphify |
|---|---|---|---|---|---|
| Python | **95.1% / 99.8%** | 92.3% / 95.0% | 70.0% / 4.9% | 51.0% / 68.1% | 66.0% / 14.9% |
| Rust | **94.7% / 91.8%** | 75.7% / 35.9% | 66.6% / 46.2% | 39.4% / 9.1% | 36.6% / 0.0% |
| Go | **98.9% / 99.5%** | 97.2% / 86.6% | 89.8% / 86.5% | 72.0% / 35.6% | 56.9% / 22.7% |
| Java | **98.1% / 98.7%** | 85.7% / 86.2% | 79.7% / 78.2% | 64.6% / 53.6% | 73.5% / 64.7% |
| TypeScript | **96.0% / 88.7%** | 86.3% / 13.0% | 78.2% / 41.7% | 83.0% / 58.2% | 64.0% / 18.3% |
| PHP | **97.6% / 95.5%** | 84.3% / 68.8% | 80.7% / 30.5% | 86.5% / 65.0% | 73.7% / 47.6% |
| Kotlin | **95.2% / 95.0%** | 64.2% / 62.7% | 53.1% / 47.2% | 45.8% / 33.5% | 30.6% / 6.9% |
| Ruby | **96.2% / 94.6%** | 33.2% / 24.9% | 57.3% / 47.1% | 34.1% / 7.3% | 34.0% / 8.8% |
| C# | **90.9% / 96.0%** | 62.9% / 34.7% | 54.5% / 26.7% | 33.0% / 0% | 51.6% / 1.0% |
| JavaScript | **93.7% / 64.1%** | 81.3% / 10.3% | 69.1% / 21.8% | 69.1% / 20.5% | 57.1% / 0% |
| C | **94.3%** / 86.7% | 80.4% / **91.1%** | 77.6% / 11.1% | 71.5% / 71.1% | 77.1% / 2.2% |

</details>

For Graphify and codebase-memory-mcp, which each have two ways to read several repositories, the
better of the two is shown. This table is from a
[second run](docs/accuracy.md#a-second-run-with-five-tools), so its C# numbers differ from the first.
[The accuracy page](docs/accuracy.md) has every language, the wrong links
of each tool, tables and columns, the judges, the repositories and how they were counted.

The Python row was scored on 27 December 2026, from the maps of that same run. Its judge, Jedi, was
asked about 6,000 call sites, and its answers move by about half a point from one run to the next.
The Rust row is from that run too, judged by rust-analyzer.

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
- It is new in Cursor and VS Code. `codemozo install` writes their settings, and a whole session in either has not
  been tried yet.
- It is not in Homebrew or on crates.io. You install it with the script above, or build it.
- It does not search by meaning. `search` finds words, with no model.
- Web routes are read for FastAPI and Flask only. A web call to a route of another framework, as Express,
  Spring or ASP.NET, is not linked to the function that serves it.
- The architecture picture is drawn from Docker Compose only, one picture for each file. The way that a
  request takes is a guess, and you can choose another start.
- Not read yet: settings in Helm and Terraform, gRPC in Java and JavaScript, the clients of Kafka and
  RabbitMQ outside Spring, and package versions in `go.mod`, `Cargo.toml`, Maven and Gradle.

## Privacy

> [!NOTE]
> The map stays on your computer. CodeMozo works offline, never runs the code it reads, and never
> changes it.

The map holds names, places, the paths of web calls and the first line of
each comment, never the code itself and never the value of a setting. These can still be private, so
share the map and the page only with people who may see them.

**You decide whether answers show passwords.** An answer with lines of code can show a password that is
written in them. `codemozo index` says how many values look like passwords or keys, and
`codemozo passwords` says where they are, without the values. To hide them in every answer, also from
your assistant:

```bash
codemozo index --no-password      # --show-password shows them again
```

It finds what looks like a password, so it can miss one. It changes only what CodeMozo gives out. For what
an assistant reads by itself, there is [the guard](#with-an-ai-assistant).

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
