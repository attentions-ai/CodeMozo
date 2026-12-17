# CodeZen

CodeZen reads many repositories together and answers one question: **if I change this function or
class, what breaks, in every repository, and why?**

- Links work across repositories, through shared packages and web calls between services.
- Every link keeps its proof (file and line) and how sure CodeZen is.
- When CodeZen is unsure it says so. It never links by name alone.
- It works offline, never runs the code it reads, and never changes it.

The first version reads Python. It is being built; see [the design](docs/design.md).

## Try it

```bash
cargo install --path .
codezen index ~/code          # a folder of repositories; writes codezen.db
codezen breaks Ship.sail      # what breaks if you change it, and why
codezen view                  # the whole map as one web page; writes codezen.html
codezen links --kind call     # every call as JSON, with how sure it is
codezen ask                   # optional: say where addresses go that are not in the code
```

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
yet: ask about the class instead.

## The view

`codezen view` writes one web page. Open it in a browser: it needs no server and has no access to the
network.

![What breaks when one method changes](docs/view.png)

- Start with all repositories, then go into a repository, a file, a class or function, and down to the
  lines that prove a link.
- A change always travels from left to right. What something depends on is on the left, and what it can
  break is on the right.
- **What breaks** shows the same answer as `codezen breaks`. Point at a place to see its route, and open
  **Why** to read it step by step.

The page holds names and places, never source code. The names can still be private, so share the page
only with people who may see them.

## Accuracy

`cargo test` scores CodeZen against [invented repositories](tests/worlds/README.md) where every line
has its right answer. A missing link and an extra link both fail. Two outside checks for any code are
in [accuracy](accuracy): right answers for imports made with Python's own parser, and a comparison of
calls with Jedi.

## Addresses that are not in the code

A service often finds another one through a setting, such as `papers_url`, and the code does not say
where it goes. CodeZen does not guess. `codezen ask` shows each one with the answers that fit, and
you can skip any of them. `codezen ask --json` gives the same list to other programs. Your answers go
in `codezen.answers.toml`, and the next `codezen index` uses them.

## Licence

CodeZen is free to use, change and share under the [Apache License 2.0](LICENSE).
