# PowerScript grammar

A tree-sitter grammar of PowerScript, the language of PowerBuilder, as PowerBuilder writes it in
`.sr?` files and in the source that a `.pbl` library keeps. It is under the MIT license (see
`LICENSE`).

It started from the grammar by Mortimer Gibbons, https://github.com/lmortimerl/tree-sitter-powerscript
(version 0.1.0), and was rewritten for CodeMozo so that it reads real exported code: keywords in any
case, new lines as the end of a statement, embedded SQL, event and dynamic calls, `::` calls,
controls `within` a window, `#IF DEFINED` lines, and strings and statements that go on over lines
ending with `&`.

To change it, edit `grammar.js` and run `tree-sitter generate --js-runtime native` here, with the
tree-sitter CLI of the version in `Cargo.toml`. `build.rs` builds `src/parser.c` and `src/scanner.c`.
