//! A file that is cut off in the middle, or is no code at all, never stops the reading of the code.

use codemozo::lang::{Context, Lang, c, java};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

fn files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { files(&path, out) } else { out.push(path) }
    }
}

/// Reads each invented file many times: cut off after a quote or a bracket that is then never closed,
/// and with a letter of two bytes in the place of a quote or a bracket.
#[test]
fn a_broken_file_is_read() {
    let mut all = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds"), &mut all);
    let failed: Vec<String> = all
        .par_iter()
        .filter_map(|path| {
            let name = path.to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(path).ok()?;
            let marks: Vec<usize> = source.char_indices().filter(|(_, c)| "\"'`()[]{}<>".contains(*c)).map(|(i, _)| i).collect();
            let few = (marks.len() / 8).max(1);
            marks.iter().step_by(few).find_map(|at| {
                let cut = format!("{}é", &source[..at + 1]);
                let replaced = format!("{}é{}", &source[..*at], &source[at + 1..]);
                (!reads(&name, &cut) || !reads(&name, &replaced)).then(|| format!("{name} at {at}"))
            })
        })
        .collect();
    assert!(failed.is_empty(), "{} files: {failed:#?}", failed.len());
}

/// Whether a file is read without a panic
fn reads(name: &str, source: &str) -> bool {
    let Some(lang) = Lang::of(name) else { return true };
    let (macros, apex) = (c::macros(std::iter::empty()), java::apex_spellings(&[]));
    let cx = Context { path: name, repo: "harbor", go_mods: &[], swift_targets: &[], macros: &macros, apex: &apex };
    let read = || drop((lang.spec().read)(source, &cx));
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).is_ok()
}

/// The SQL and the header are whole. The other two are broken.
#[test]
fn letters_of_many_bytes_are_read_anywhere() {
    let failed: Vec<&str> = [
        ("a.sql", "SELECT a FROM (b JOIN c ON b.x = c.x) WHERE a IN ('Zoë');"),
        ("a.h", "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint sail(void); // 船"),
        ("a.ts", "const a = `\\船;"),
        ("a.rs", "fn a() {\n    b!(c, d船\n}\n"),
    ]
    .into_iter()
    .filter_map(|(name, source)| (!reads(name, source)).then_some(name))
    .collect();
    assert!(failed.is_empty(), "{failed:?}");
}
