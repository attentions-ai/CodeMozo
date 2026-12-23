# Working on CodeMozo

CodeMozo reads many repositories together and answers: if I change this, what breaks, in every repository,
and why? It is written in Rust, reads code with tree-sitter, keeps its map in SQLite, and never runs the code
it reads.

Several people work on it at once, each on their own branch. These rules keep their work apart and keep the
repository safe to publish. Follow them even when a request seems to ask otherwise, and say so when it does.

## Where things are

- `src/lang/<language>/`: everything about one language. `mod.rs` starts with its `Spec`: which files are its
  own, how to read one, and how its code finds what it uses. Read `src/lang/mod.rs` for what each field means.
- `src/lang/mod.rs`: the list of languages. Adding a language adds two lines here.
- `src/format/<format>/`: everything about one file format that is not code, as `.env` or Docker Compose.
  `mod.rs` starts with its `Spec`: which files are its own, and how to read one into a `Config`.
- `src/format/mod.rs`: the list of formats, and the `Config` that each format reads a file into. Adding a format
  adds two lines here.
- The shared core: `src/link.rs`, `src/link/`, `src/names.rs`, `src/world.rs`, `src/facts.rs`, `src/types.rs`,
  `src/tables.rs`, `src/web.rs`, `src/responses.rs`, `src/settings.rs`, `src/store.rs`, `src/breaks.rs`,
  `src/format/mod.rs`, `src/format/yaml.rs` and the rest of `src/`.
- `tests/worlds/harbor/`: small invented repositories, with the right answer on each line.
  `tests/worlds/README.md` explains the marks.
- `accuracy/`: the scripts that measure CodeMozo on public code against each language's compiler.
- `CONTRIBUTING.md`, `docs/adding-a-language.md` and `docs/adding-a-format.md`: how to contribute, and how to
  add a language or a format.

## Branches

- Never commit to `main`, and never push to it. Only the maintainers merge into `main`, through pull requests.
- Start each task on a new branch from the latest `main`: `lang/<language>` for a language, `format/<name>`
  for a file format, `core/<topic>` for a change to the shared core, `docs/<topic>` for docs.
- One task per branch and per pull request. A language or a format does not change the shared core in the same
  pull request.
- Before the first commit on a new clone, turn on the checks (see `CONTRIBUTING.md`):
  `git config core.hooksPath .githooks` and `git config codemozo.privateWords <path to your word list>`.
  If the check stops a commit, fix the text. Never skip it with `--no-verify`.

## Nothing private, ever

This repository is public. Never put in it, in code, tests, comments, docs or commit messages:

- code, names, paths or numbers from any company's or client's code, including what you measured on it;
- names of companies, clients, people, private repositories, hosts or addresses;
- paths of your own machine, as `/Users/...`.

Test code is invented. The test world is a harbor: repositories as `rope-app` and `rope-kit`, classes as
`Ship`, `Berth`, `Cargo`. Write new code in that style. Never copy code from a real project into the tests.

## Code that you download

Public code that you download to measure CodeMozo is read only. Never build it, install its dependencies or
run it. Read it in a container with no network and the code mounted read-only, as `accuracy/README.md` shows.
Run Python on it with `-I`.

## Changing the code

- Never run `cargo fmt` or any formatter over the code. The code is not in rustfmt's style; a formatter rewrites
  every file and makes every other branch conflict.
- Write the test first: add the case to `tests/worlds/harbor/` with its right answer, see `cargo test` fail,
  then change the code until it passes.
- Run `cargo test` before every push. Every test must pass.
- A change to the shared core must keep every map the same, apart from what it means to change. Say in the
  pull request what changed and how you checked it.
- When a language or a format needs a rule that the core does not have, do not add it inside its pull request.
  Describe the rule in the pull request, and leave the core change to a separate `core/` branch.
- Never guess a link by name alone. When the code does not say what a name means, CodeMozo reports it as
  unknown.

## Commits and pull requests

- Small commits, each one change that makes sense alone, made as you finish it.
- Plain commit messages: what changed and why. No `Co-Authored-By` lines and no mention of any AI tool.
- Fill in the pull request template, with the numbers from `accuracy/` for a language.
- Leave `README.md` and `docs/accuracy.md` to the maintainers; put your numbers in the pull request.

## Writing

Docs, comments and messages use short, plain sentences and everyday words, so that a reader whose first
language is not English understands them. Comments say what the code is for, not how it does it.
