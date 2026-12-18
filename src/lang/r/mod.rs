//! R, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "R",
    claims: |name| shallow::named(name, &[".r", ".R"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  # ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "r",
    language: grammar!(tree_sitter_r),
    ends: &[],
    dotted: false,
    members_bare: false,
    inherits: false,
    any_case: false,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: false,
    scopes: &["argument"],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
