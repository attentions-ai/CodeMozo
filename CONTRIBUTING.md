# Contributing

## Private names

CodeZen is tested on private code, and that code must never leak into this repository: no company
names, people, addresses, repository names or copied code, in files, tests or commit messages.

A check runs before each commit. Turn it on once:

```bash
git config core.hooksPath .githooks
git config codezen.privateWords ~/.config/codezen/private-words.txt
```

The word list has one case-insensitive regular expression per line. Keep it outside this repository.

## Tests

`cargo test` scores CodeZen against the invented repositories in `tests/worlds`. Each line that uses
something carries its right answer as a comment, so a missing link and an extra link both fail.

The page of `codezen view` works out its answers in JavaScript. One test compares them with
`codezen breaks`. It needs Node.js, or the engine that comes with macOS, and says so when it finds neither.

## Licence

What you contribute is shared under the same [Apache License 2.0](LICENSE) as the rest of CodeZen.
