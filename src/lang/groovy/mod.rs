//! Groovy, read at the shallow depth: what each file defines, what it imports and the calls
//! that stay inside the file. `query.scm` marks those in the syntax; `../shallow.rs` links them.

use super::{Spec, one, shallow};

unsafe extern "C" {
    fn tree_sitter_groovy() -> *const ();
}

/// The grammar in `grammars/groovy`, which `build.rs` builds
const GROOVY: tree_sitter_language::LanguageFn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_groovy) };

pub static SPEC: Spec = Spec {
    name: "Groovy",
    claims: |name| shallow::named(name, &[".groovy", ".gradle"]),
    read: |source, _| one(shallow::read(source, &SHALLOW)),
    mark: "  // ",
    shallow: Some(&SHALLOW),
    ..Spec::SHALLOW
};

static SHALLOW: shallow::Spec = shallow::Spec {
    name: "groovy",
    language: || tree_sitter::Language::new(GROOVY),
    ends: &[],
    dotted: false,
    members_bare: true,
    inherits: true,
    any_case: false,
    ordered: false,
    module_files: false,
    module_wide: false,
    module_in_file: false,
    scopes: &["argument_list>closure", "declaration>closure", "assignment>closure"],
    shared: &[],
    arity: false,
    selectors: false,
    jvm: true,
    query: include_str!("query.scm"),
};
