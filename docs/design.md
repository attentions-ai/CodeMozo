# Design

## Parts

| Part | Job |
|---|---|
| Reader | Turns each source file into plain facts: definitions, imports, calls, text. The only part that knows a language's syntax. Uses tree-sitter. |
| Linker | Turns facts into links: inside a repository, across repositories, then web calls. |
| Store | Keeps the map in one SQLite file. |
| Answer | Walks links backwards and prints text or JSON. |
| Scorer | Compares the map with a list of right answers. Runs with the tests. |
| View | One offline web page, from all repositories down to the line that proves a link. |

## What a link is

A link goes from the symbol that uses something to the symbol it uses. It has a kind, a sureness and
a proof. The proof is a list of steps, each with a file, a line and a reason, because one link can
depend on several places: an import, a name passed on by `__init__.py`, and the definition.

| Sureness | Meaning |
|---|---|
| `certain` | Every step is written in the code. |
| `likely` | One step depends on something the code states but does not guarantee, such as a type hint. |

Anything weaker is not a link. It is stored as an unresolved use with the reason, and answers show
it separately. A matching name is never enough.

The map stores no source code and no setting values, and `.env` files are never opened.

## Rules for finding links

- **Imports.** A dotted name means a file under the nearest source folder above the importing file.
  Many repositories use the same top-level name, such as `app`, and one repository can hold several.
  Only when the repository has no such module can the name mean a shared package in another one.
- **Shared packages.** The name must belong to exactly one other repository.
- **Calls and methods.** The type of the object comes from type hints, constructors, return types and
  parent classes.
- **No type hint.** A parameter is what its callers pass. Reading starts again until nothing new is
  learned. What a test passes to real code does not count, because it is often a fake.
- **Values.** A function passed as a value, used as a decorator or named in a type hint is a use too.
- **Web calls.** The HTTP method and the full path must match one route, following routers and their
  prefixes. A route that forwards anything to another service is never the final target.
- **Tests.** The same links, marked as coming from a test.

## What breaks

Answers keep two lists apart:

- **Direct:** code that uses the symbol. A new name or signature can break it.
- **Indirect:** code that reaches it through something else. It may only behave differently.

## Accuracy

Scoring is strict. A link that is not in the right answers is wrong, even when the file it points to
is loaded by the user's file.

## Later, in about this order

Databases, TypeScript, message queues and jobs, merge request checks, reading only what changed,
language add-ons, and a connection for AI assistants.
