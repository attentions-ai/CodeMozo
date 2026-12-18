//! Scala, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "Scala",
    claims: |name| shallow::named(name, &[".scala", ".sc"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  // ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "scala",
    language: grammar!(tree_sitter_scala),
    ends: &[],
    dotted: false,
    members_bare: true,
    inherits: true,
    any_case: false,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: false,
    scopes: &["block", "indented_block", "lambda_expression"],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: true,
    query: include_str!("query.scm"),
};
