# CodeZen

CodeZen reads many repositories together and answers one question: **if I change this function or
class, what breaks, in every repository, and why?**

- Links work across repositories, through shared packages and web calls between services.
- Every link keeps its proof (file and line) and how sure CodeZen is.
- When CodeZen is unsure it says so. It never links by name alone.
- It works offline, never runs the code it reads, and never changes it.

The first version reads Python. It is being built; see [the design](docs/design.md).
