---
name: add-format
description: Add a file format to CodeZen, as a Dockerfile, Kubernetes or appsettings.json, from the branch to the pull request. Use when someone asks to add or support a config file or other format that is not code, as "/add-format Dockerfile".
---

# Add a format to CodeZen

The person you work with may not write code. Do the work yourself, explain each step in one or two plain
sentences before you start it, and stop to ask only where this guide says so. `CLAUDE.md` holds for every step.

The format is the one the person named. If they named none, ask which.

## 0. Check where you are

- Run `git status` and `git branch --show-current`. If there are changes that are not committed, stop and ask
  what to do with them.
- Run `git config core.hooksPath` and `git config codezen.privateWords`. If either is empty, ask the person for
  the path of their private word list and set both, as `CONTRIBUTING.md` shows. Never go on without them.
- `git switch main`, `git pull`, then `git switch -c format/<format>`. If the branch exists, ask whether to
  go on with it.
- Read `docs/adding-a-format.md` whole. It is the plan; the steps below follow it.
- Look at its table "Which formats are ready to add". If the format is not ready, stop: tell the person what
  it needs first and that a maintainer has to add that to the core. Do not start it.

## 1. Test repositories first

Follow step 6 of the guide before you write the reader, so the test says what "done" means:

- Add a file of the format to an invented repository in `tests/worlds/harbor/` whose code reads its
  settings, or make a small one in the harbor style. Read `lantern-app`, `signal-api` and `harbor-deploy`
  first.
- Mark each line of code that reads a setting with its right answer, and put in a trap: a setting with the
  same name that does not count for that code, on a line with no mark.
- Run `cargo test --release --test worlds`. It must fail now: tell the person how many links are missing.

Commit: "Add invented repositories that read settings from <Format>".

## 2. Spec and reader

Follow steps 2 to 5 of the guide. Start from the closest format: `compose` for YAML or JSON, `env` for
`NAME=value` lines. Write the Spec, the two lines in `src/format/mod.rs`, and the reader, with unit tests at
the end of its `mod.rs`. Never write a parser of your own.

Commit after each piece that works, as "Read the settings of <Format>".

Never change a core file (`CLAUDE.md` lists them; `src/settings.rs` and `src/format/mod.rs` are core) in this
branch. When a mark fails because the core lacks a rule, write the rule and its example down for the pull
request and tell the person.

Never run `cargo fmt`.

## 3. All tests pass

`cargo test --release` passes in full. A test that fails elsewhere means your change reached it, as a
`claims` that takes another format's or a language's files: fix it in your folder.

## 4. Check it on public code

Follow step 8 of the guide:

- Pick 5 to 10 public repositories that use the format. Show the list to the person and ask before you
  download anything.
- Use a container with no network and the code read-only. Never build, install or run the downloaded code.
- Build the map, list `codezen links --kind setting`, and check 50 links by hand. Look for reads with no link.

## 5. Pull request

- Run `git log -p main..HEAD > /tmp/x.txt && .githooks/check-private-names /tmp/x.txt`.
- Push the branch: `git push -u origin format/<format>`. Ask the person first.
- Open the pull request with the template filled in: what CodeZen now reads, the numbers of the hand check,
  what it still misses and why, and the core rules it needs.
- Tell the person the link, and that a maintainer will review and merge it.
