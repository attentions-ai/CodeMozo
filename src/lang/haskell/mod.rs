//! Haskell, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "Haskell",
    claims: |name| shallow::named(name, &[".hs"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  -- ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "haskell",
    language: grammar!(tree_sitter_haskell),
    ends: &[".hs"],
    dotted: true,
    members_bare: false,
    inherits: false,
    any_case: false,
    ordered: false,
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
