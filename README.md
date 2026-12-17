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
codezen links --kind call     # every call as JSON, with how sure it is
```

## Accuracy

`cargo test` scores CodeZen against [invented repositories](tests/worlds/README.md) where every line
has its right answer. A missing link and an extra link both fail. Two outside checks for any code are
in [accuracy](accuracy): right answers for imports made with Python's own parser, and a comparison of
calls with Jedi.

Web calls and the "what breaks" command are not built yet.
