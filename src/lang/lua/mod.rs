//! Lua, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "Lua",
    claims: |name| shallow::named(name, &[".lua"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  -- ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "lua",
    language: grammar!(tree_sitter_lua),
    ends: &[".lua", "/init.lua"],
    dotted: true,
    members_bare: false,
    inherits: false,
    any_case: false,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: true,
    scopes: &["function_definition"],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
