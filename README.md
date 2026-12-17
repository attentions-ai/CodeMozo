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
its right answer. A missing link and an extra link both fail. It finds all 297 links there, 52 of them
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
