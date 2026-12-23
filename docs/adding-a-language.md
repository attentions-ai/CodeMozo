# Adding a language

This is how to add a language to CodeMozo at full depth, or move one of the languages that CodeMozo reads at
the shallow depth up to full depth. With Claude Code, type `/add-language Swift` and it walks you through these
steps. Read `CLAUDE.md` first: its rules hold for every step.

## What full depth means

CodeMozo reads each file into **facts** (`src/facts.rs`): its imports, classes, functions, assignments and
calls, each with its line. The facts say nothing about what a name means. The **linker** then works out what
each name means, across all repositories, and keeps the proof.

A language at full depth gives the linker the whole body of each function, so the linker can follow the type of
a value: in `ship = Ship(); ship.sail()`, `sail` is `Ship.sail`. A language at the shallow depth gives only its
definitions, imports and plain calls, so a call on an object stays unknown.

The linker is shared by all languages. What differs from one language to another is in the language's `Spec`:
how its imports name code, whether it uses namespaces, whether fields are kept apart from methods, and so on.
So adding a language is mostly two things: a **reader** that turns its syntax into facts, and a **Spec** that
says which of the linker's rules apply to it.

## The steps

### 1. A branch

```bash
git switch main
git pull
git switch -c lang/swift
```

### 2. The grammar

Find the language's tree-sitter grammar on [crates.io](https://crates.io/search?q=tree-sitter). Check that its
licence is MIT or Apache, and that it works with the version of `tree-sitter` in `Cargo.toml`. Add it to
`Cargo.toml` with the other grammars. A language that CodeMozo reads at the shallow depth already has its grammar.

If the grammar is not on crates.io, or not in a version that works, stop and ask a maintainer: it has to be
built by `build.rs` from a copy in `grammars/`.

### 3. The closest language

Find the language that CodeMozo already reads at full depth and is most like yours, and read its folder in
`src/lang/`. Start your reader from it.

| Your language | Start from |
|---|---|
| Swift, Scala, Groovy | `kotlin`, then `java` |
| Dart, Solidity | `java`, then `typescript` |
| VB.NET, F# | `csharp` |
| Crystal, Elixir, Perl | `ruby` |
| Lua, R, Julia, MATLAB, Bash, PowerShell | `python` |
| Objective-C | `c` |
| Zig, Gleam | `golang`, then `rust` |
| Vue, Svelte | `typescript`, and `csharp`'s Razor views for a page with code inside |
| PL/SQL | `sql` |

### 4. The folder and its Spec

Make `src/lang/<language>/mod.rs`. Its first lines are the Spec:

```rust
pub static SPEC: Spec = Spec {
    name: "Swift",
    claims: |name| name.ends_with(".swift"),
    read: |source, _| one(read(source)),
    members_bare: true,
    ..Spec::DEFAULT
};
```

Go through every field of `Spec` in `src/lang/mod.rs`. Each has a comment that says what it means, with
the languages it holds for. Set the ones that hold for your language, and leave out the rest. Compare with the
Spec of the language you started from.

If the language reads settings, as environment variables, list how in `settings` (functions, as Go's
`os.Getenv`), `setting_maps` (objects whose items are settings, as Ruby's `ENV["PORT"]`) and `setting_objects`
(objects whose fields are settings, as `process.env.PORT`). Write each as the code writes it, with dots between
the parts: `std.env.var` for Rust's `std::env::var`. A call with no arguments is written with its brackets, as
Java's `System.getenv().get` for the map of all settings. A function that passes its own parameter to one of
these, as `mustEnv(key)`, is followed by the core: its callers read the setting they name. Read one in your test
repositories, with a `.env` file beside it, as `rope-app/tide.go` does. If the mark still fails, the reader may
not keep the name of the setting, or the linker does not reach that call in your language yet: write it down for
the pull request. Libraries that read settings in their own way have their own fields: `setting_annotations` and
`settings_classes` for Spring in Java and Kotlin, and `setting_sections` for .NET's configuration in C#.

For a language that is now at the shallow depth, its folder is already there: replace `..Spec::SHALLOW`, the
`shallow` field and `SHALLOW`, and delete `query.scm` once your reader works. Its tests in `src/lang/shallow.rs`
that call `sketch("<language>", ...)` go too.

### 5. Two lines in the list

In `src/lang/mod.rs`, add `pub mod swift;` to the `mod` lines and `Swift => swift::SPEC,` to `languages!`,
each in its alphabetical place among the languages after PowerBuilder. A language that is already there keeps
its lines.

### 6. The reader

`read` turns the text of one file into a `facts::Module`. Use tree-sitter to read the syntax; never write a
parser. Map each piece of syntax to the fact that means the same:

- an import to `Stmt::Import` or `Stmt::From`;
- a class, struct, protocol or interface to `Stmt::Class`, with its parents in `bases`;
- a function or method to `Stmt::Function`, with its parameters, their types in `hint`, and what it gives back
  in `returns`;
- `x = value`, or a declaration with a type, to `Stmt::Assign`;
- a call to `ExprKind::Call`, `a.b` to `ExprKind::Attr`, a name to `ExprKind::Name`.

Give each fact the line where its name is. What has no fact is left out: never invent a name to fill a gap.

Two things help:

- `cargo test print_tree -- --ignored` with the variables that a reader's `print_tree` or `print_facts` test asks
  for prints the syntax tree or the facts of one file. Add such a test to your reader.
- The reader's own unit tests, at the end of its `mod.rs`, read a few lines of code and check the facts.

### 7. The test repositories

In `tests/worlds/harbor/`, make two or three small invented repositories in the harbor style, as `rope-app`
and `rope-kit`. Make them use each other the way real code does: imports, calls, objects and their methods,
parents and overrides, fields, a package that one repository offers and another uses. Put in what is hard for
your language too: what it has that others do not.

End each line that uses something with its right answer, as `tests/worlds/README.md` explains, and end a line
whose use cannot be known with `??`. Write these first. Then run `cargo test` and see it fail.

Add a short paragraph on your language's rules to `tests/worlds/README.md`.

### 8. Make the tests pass

Change your reader and your Spec until `cargo test` passes. Every test must pass, not only yours.

If your language needs a rule that the linker does not have, stop. Write down the rule, with an example from
your test repositories, in the pull request. A maintainer adds it to the core in its own pull request. Do not
change `src/link.rs`, `src/names.rs`, `src/world.rs` or another core file in a language's pull request.

### 9. Measure it on public code

The test repositories show that the rules work. Public code shows how often they are enough.
`accuracy/README.md` explains each step.

1. Pick 5 to 10 public repositories of the language that use each other or share a package, with a licence that
   lets anyone read them. Add them to `accuracy/corpus.txt`.
2. Find a judge: the language's compiler, or a tool built on it, that says what each name means without running
   the code. Write it in `accuracy/judges/<language>/`. A compiler that runs code while it compiles, as macros
   or build scripts do, must have that turned off. With no judge, use `accuracy/rules_score.py`.
3. Build the maps of CodeMozo, Graphify and codebase-memory-mcp, and score them.

The goal for a language at full depth is the one CodeMozo was built for:

- at least 95% of the uses between repositories found, and at least 96% inside a repository;
- under 1% of the links wrong.

Where CodeMozo falls short, find out why: a missing fact, a Spec field, or a rule that the core lacks.

### 10. The pull request

Push your branch and open a pull request named, for example, "Read Swift at full depth". Fill in the template:
what CodeMozo now understands, the numbers of all three tools, what is still missed and why, and any rule the
core needs. A maintainer reviews and merges it.

## What a reviewer looks at

- Every test passes, and the new test repositories cover the language's own features.
- The numbers meet the goal, or the pull request says why not.
- The core is not changed, or the change is in its own pull request.
- Nothing private is in the code, the tests or the messages.
