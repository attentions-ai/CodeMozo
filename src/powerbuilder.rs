//! Reads PowerBuilder's PowerScript: the source that `.sr?` files hold, alone or inside a `.pbl`.

unsafe extern "C" {
    fn tree_sitter_powerscript() -> *const ();
}

/// The grammar in `grammars/powerscript`, which `build.rs` builds.
pub const LANGUAGE: tree_sitter_language::LanguageFn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_powerscript) };
