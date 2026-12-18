//! Julia, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "Julia",
    claims: |name| shallow::named(name, &[".jl"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  # ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "julia",
    language: grammar!(tree_sitter_julia),
    ends: &[],
    dotted: false,
    members_bare: true,
    inherits: false,
    any_case: false,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: true,
    scopes: &["macro_argument_list>compound_statement", "let_statement", "do_clause"],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
