//! F#, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "F#",
    claims: |name| shallow::named(name, &[".fs", ".fsx"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  // ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "fsharp",
    language: grammar!(tree_sitter_fsharp, LANGUAGE_FSHARP),
    ends: &[],
    dotted: false,
    members_bare: true,
    inherits: true,
    any_case: false,
    ordered: true,
    module_files: false,
    module_wide: false,
    module_in_file: true,
    scopes: &[],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
