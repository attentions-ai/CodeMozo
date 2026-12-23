---
name: add-language
description: Add a language to CodeMozo at full depth, or move one from the shallow depth to full depth, from the branch to the pull request. Use when someone asks to add, support or improve a programming language in CodeMozo, as "/add-language Swift".
---

# Add a language to CodeMozo

The person you work with may not write code. Do the work yourself, explain each step in one or two plain
sentences before you start it, and stop to ask only where this guide says so. `CLAUDE.md` holds for every step.

The language is the one the person named. If they named none, ask which.

## 0. Check where you are

- Run `git status` and `git branch --show-current`. If there are changes that are not committed, stop and ask
  what to do with them.
- Run `git config core.hooksPath` and `git config codemozo.privateWords`. If either is empty, ask the person for
  the path of their private word list and set both, as `CONTRIBUTING.md` shows. Never go on without them.
- `git switch main`, `git pull`, then `git switch -c lang/<language>`. If the branch exists, ask whether to
  go on with it.
- Read `docs/adding-a-language.md` whole. It is the plan; the steps below follow it.
- Look at `src/lang/mod.rs`. If the language is in `languages!` with `..Spec::SHALLOW`, you are moving it to
  full depth. If it is there without, it is already at full depth: ask what the person wants improved.

## 1. Grammar

Follow step 2 of the guide. Check the licence and that `cargo build --release` passes with the grammar added.
If no grammar fits, stop and tell the person that a maintainer has to add one.

Commit: "Add the tree-sitter grammar of <Language>".

## 2. Test repositories first

Follow step 7 of the guide before you write the reader, so the test says what "done" means:

- Write two or three small invented repositories in `tests/worlds/harbor/`, in the harbor style, that use each
  other. Cover what code of this language does most: imports, packages, classes, methods, fields, parents,
  overrides, calls on objects, and what this language has that others lack.
- Mark every line with its right answer. Mark a use that cannot be known with `??`.
- Run `cargo test --release --test worlds`. It must fail now: tell the person how many links are missing.

Commit: "Add invented <Language> repositories with their right answers".

## 3. Spec and reader

Follow steps 3 to 6 of the guide. Start from the closest language's folder. Write the Spec, the two lines in
`src/lang/mod.rs`, and the reader, with unit tests for the reader at the end of its `mod.rs`.

Work in small rounds: read one kind of syntax into facts, run `cargo test --release`, look at which marks
still fail, and go on. Commit after each round that adds something that works, as "Read the classes of
<Language>".

Never change a core file (`CLAUDE.md` lists them) in this branch. When a mark fails because the linker lacks
a rule, and no Spec field gives it, write the rule and its example down for the pull request and go on with
the rest. Tell the person.

Never run `cargo fmt`.

## 4. All tests pass

`cargo test --release` passes in full. A test of another language that fails means your change reached it:
find out why and fix it in your folder.

## 5. Measure on public code

Follow step 9 of the guide and `accuracy/README.md`:

- Pick 5 to 10 public repositories of the language that use each other. Show the list to the person and ask
  before you download anything.
- Use a container with no network and the code read-only. Never build, install or run the downloaded code.
- Find or write the judge. If none can work without running code, use `accuracy/rules_score.py` and say so.
- Score CodeMozo, Graphify and codebase-memory-mcp.

If CodeMozo is below the goal (95% found between repositories, 96% inside, under 1% wrong), look at a sample of
what it missed and what it got wrong, fix what your folder can fix, and score again. Write down the rest.

Commit the judge and the corpus list: "Measure <Language> against <judge>".

## 6. Pull request

- Run `.githooks/check-private-names` on the text of the pull request, and `git log -p main..HEAD` through it:
  `git log -p main..HEAD > /tmp/x.txt && .githooks/check-private-names /tmp/x.txt`.
- Push the branch: `git push -u origin lang/<language>`. Ask the person first.
- Open the pull request with the template filled in: what CodeMozo now understands in this language, the numbers
  of all three tools inside and between repositories, what it still misses and why, and the core rules it needs.
- Tell the person the link, and that a maintainer will review and merge it.
