# Groovy grammar

The tree-sitter grammar of Groovy by Murtaza Javaid, https://github.com/murtaza64/tree-sitter-groovy,
as it was at commit 2a6ddd558b6aa39c5b77d8db9fe9baf817486b2c (27 September 2026), unchanged. It is
under the MIT license (see `LICENSE`).

It reads real Groovy much better than the grammar on crates.io: typed declarations such as
`final String path`, Spock's `def "a name"()` methods, closures and command chains.

`build.rs` builds `src/parser.c`. To take a newer version, copy `grammar.js`, `LICENSE` and the
files of `src` from that repository.
