//! PowerShell, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

pub static SPEC: Spec = Spec {
    name: "PowerShell",
    claims: |name| shallow::named(name, &[".ps1", ".psm1"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  # ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "powershell",
    language: grammar!(tree_sitter_powershell),
    ends: &[],
    dotted: false,
    members_bare: false,
    inherits: false,
    any_case: true,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: false,
    scopes: &["script_block"],
    shared: &["BeforeAll", "BeforeEach", "BeforeDiscovery", "New-Module", "begin", "process", "end"],
    arity: false,
    selectors: false,
    jvm: false,
    query: include_str!("query.scm"),
};
