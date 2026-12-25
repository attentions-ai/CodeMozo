# Contributing

## Where to start

The [issues](../../issues) list the work that is open.

- [`good first issue`](../../labels/good%20first%20issue) is small, and says which file to start in.
- [`help wanted`](../../labels/help%20wanted) is larger. Most of these change the shared core.
- [`design first`](../../labels/design%20first) needs a rule that a maintainer agrees to in the issue, before any code.

To take an issue, comment on it. If nothing has happened after two weeks, somebody else may take it.

Work that has no issue is welcome too. For anything larger than a small fix, open an issue first and say
what you plan, so that nobody does the same work twice.

## How we work

- Each task has its own branch, made from the latest `main`: `lang/<language>`, `format/<name>`,
  `core/<topic>` or `docs/<topic>`. Nobody commits to `main` directly.
- A task ends in a pull request. The checks must pass, and a maintainer reviews and merges it.
- A language or a format does not change the shared core in the same pull request. When it needs a new rule in
  the core, the pull request says so, and that change gets its own `core/` branch.
- [`CLAUDE.md`](CLAUDE.md) holds the rules for everyone, and Claude Code reads it on its own. Read it once.

## Where to start in the core

When fixing a wrong or missing link in the shared Rust core (outside a single language or format):

- `src/index.rs` — builds and stores the project index.
- `src/link.rs` and `src/link/` — resolves references and builds cross-file links.
- `src/facts.rs` — extracts facts from parsed files before linking.
- `src/check.rs` and `src/breaks.rs` — checks links and reports broken references.
- `src/lang/` and `src/format/` — per-language and per-format adapters (separate from shared core logic).

Run `cargo test` to verify changes against the invented repositories in `tests/worlds`.

## Adding a language

[`docs/adding-a-language.md`](docs/adding-a-language.md) walks through it, from the grammar to the numbers on
public code. In Claude Code, `/add-language <Language>` follows that guide step by step.

## Adding a format

[`docs/adding-a-format.md`](docs/adding-a-format.md) walks through a file format that is not code, as
Helm, and says which formats are built and which are ready to add. In Claude Code, `/add-format <Format>`
follows it.

## A wrong or missing link

This is the most useful thing to report. Write the smallest piece of code that shows it, and what the
right answer is. Please invent the names, and never paste private code into an issue.

If you want to fix it yourself, add that code to `tests/worlds` with its right answer first, and see the
test fail. Then change CodeMozo until it passes.

## Private names

Nothing private may go into this repository: no company names, people, addresses, repository names,
copied code, or numbers measured on private code, in files, tests or commit messages.

A check runs before each commit. Turn it on once:

```bash
git config core.hooksPath .githooks
git config codemozo.privateWords ~/.config/codemozo/private-words.txt
```

The word list has one case-insensitive regular expression per line. Keep it outside this repository.

The same check runs on GitHub for branches of this repository, with the list of the maintainers. It does
not run on a pull request from a fork, because a fork cannot read that list. If you work from a fork,
put the names that are private to you in a list of your own.

## Tests

`cargo test` scores CodeMozo against the invented repositories in `tests/worlds`. Each line that uses
something carries its right answer as a comment, so a missing link and an extra link both fail.

The page of `codemozo view` works out its answers in JavaScript. One test compares them with
`codemozo breaks`. It needs Node.js, or the engine that comes with macOS, and says so when it finds neither.

## Making a release

Only a maintainer does this. Set `version` in `Cargo.toml`, merge that, and push a tag of the same version, as
`v0.2.0`. The workflow `.github/workflows/release.yml` then builds CodeMozo for macOS on Apple and Intel chips,
for Linux on x86-64 and ARM, and for Windows on x86-64. It tries each binary, and adds the archives and a file
`SHA256SUMS` to the GitHub release of the tag. A tag that is not the version in `Cargo.toml` stops the workflow.

A pull request that changes that workflow runs the builds and publishes nothing.

## Licence

What you contribute is shared under the same [Apache License 2.0](LICENSE) as the rest of CodeMozo.
