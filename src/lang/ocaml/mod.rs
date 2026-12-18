//! OCaml, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "OCaml",
    claims: |name| shallow::named(name, &[".ml"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  (* ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "ocaml",
    language: grammar!(tree_sitter_ocaml, LANGUAGE_OCAML),
    ends: &[],
    dotted: false,
    members_bare: true,
    inherits: false,
    any_case: false,
    ordered: true,
    module_files: true,
    module_wide: false,
    module_in_file: false,
    scopes: &[],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
