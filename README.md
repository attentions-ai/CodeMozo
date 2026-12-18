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
  <img src="https://img.shields.io/badge/reads-Python-111111" alt="Reads Python">
  <img src="https://img.shields.io/badge/works-offline-111111" alt="Works offline">
</p>

![From seven repositories down to the lines that prove one link](docs/pictures/demo.gif)

CodeZen reads many repositories together and makes one map of them.

- **Across repositories.** It follows shared packages, and web calls from one service to another, also
  through client classes and a gateway.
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
package gets the change only when it updates. Fields of a class, such as `ship.name`, are not followed
yet, so ask about the class instead.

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
| **Hooks** | When a session or a subagent starts: where the map is. Before an edit to a Python file that the map holds: what other code uses the functions and classes that the edit changes. |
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

| | Now | Not yet |
|---|---|---|
| Language | Python | TypeScript |
| Inside a repository | Imports, calls, methods, parent classes, decorators, type hints, functions passed as values | Fields of a class, such as `ship.name` |
| Between repositories | Shared packages, web calls | Databases, message queues, jobs |
| Web services | FastAPI | Flask, Django |
| Web calls | `httpx`, `requests`, `aiohttp` | |
| Gateways | A list of services in YAML | |

[The design](docs/design.md) explains the rules, and what comes later.

## Accuracy

`cargo test` scores CodeZen against [invented repositories](tests/worlds/README.md) where every line has
its right answer. A missing link and an extra link both fail. It finds all 328 links there, 52 of them
between repositories, and no wrong one.

Those repositories were written together with CodeZen, so your code can still hold something it gets
wrong. You can check that yourself:

- [`import_answers.py`](accuracy/import_answers.py) makes right answers for the imports in your code with
  Python's own parser, and `codezen score` compares them.
- [`second_opinion.py`](accuracy/second_opinion.py) compares the calls with Jedi, a separate tool, and
  shows where the two differ.

If you find a wrong or missing link, please [tell us](CONTRIBUTING.md#a-wrong-or-missing-link).

## Addresses that are not in the code

A service often finds another one through a setting, such as `papers_url`, and the code does not say
where it goes. CodeZen does not guess. `codezen ask` shows each one with the answers that fit, and
you can skip any of them. `codezen ask --json` gives the same list to other programs. Your answers go
in `codezen.answers.toml`, and the next `codezen index` uses them.

## Licence

CodeZen is free to use, change and share under the [Apache License 2.0](LICENSE).
