//! `codemozo demo` must work on a computer that has the program and nothing else of this
//! repository: it writes the invented repositories and maps them.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder for one test, deleted at the end
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(test: &str) -> Folder {
    let folder = std::env::temp_dir().join(format!("codemozo-demo-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    Folder(folder)
}

/// Runs the program in a folder, and gives whether it ended well, what it printed, and its errors.
fn codemozo(at: &Path, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).args(args).current_dir(at).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn the_demo_is_written_and_mapped_and_answers() {
    let at = folder("answers");
    let (ok, said, errors) = codemozo(&at.0, &["demo"]);
    assert!(ok, "{said}{errors}");
    // It says what to type next.
    assert!(said.contains("cd codemozo-demo") && said.contains("codemozo breaks book_berth"), "{said}");
    let demo = at.0.join("codemozo-demo");
    assert!(demo.join("berths/app/routes/berth_routes.py").is_file());
    assert!(demo.join("codemozo.db").is_file());
    // The answer that the README shows
    let (ok, said, errors) = codemozo(&demo, &["breaks", "book_berth"]);
    assert!(ok, "{said}{errors}");
    assert!(said.contains("berths/app/routes/berth_routes.py:28"), "{said}");
    assert!(said.contains("_BerthRoutes.book calls book_berth over the web"), "{said}");
    assert!(!said.contains("older than"), "a map that was made just now is not old: {said}");
}

#[test]
fn the_demo_holds_every_file_of_the_invented_repositories() {
    fn files(folder: &Path, from: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files(&path, from, out)
            } else {
                out.push(path.strip_prefix(from).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let at = folder("every");
    let (ok, said, errors) = codemozo(&at.0, &["demo", "here"]);
    assert!(ok, "{said}{errors}");
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let (mut written, mut source) = (Vec::new(), Vec::new());
    files(&at.0.join("here"), &at.0.join("here"), &mut written);
    files(&harbor, &harbor, &mut source);
    written.retain(|file| !file.starts_with("codemozo.") && file != ".codemozo-demo");
    written.sort();
    source.sort();
    assert_eq!(written, source);
    let same = |file: &String| std::fs::read(at.0.join("here").join(file)).unwrap() == std::fs::read(harbor.join(file)).unwrap();
    assert!(source.iter().all(same));
}

#[test]
fn the_demo_does_not_write_into_a_folder_that_holds_something_else() {
    let at = folder("else");
    std::fs::create_dir_all(at.0.join("mine")).unwrap();
    std::fs::write(at.0.join("mine/notes.txt"), "keep").unwrap();
    let (ok, said, errors) = codemozo(&at.0, &["demo", "mine"]);
    assert!(!ok, "{said}");
    assert!(errors.contains("mine") && errors.contains("not empty"), "{errors}");
    assert_eq!(std::fs::read_dir(at.0.join("mine")).unwrap().count(), 1);
    // A folder that an earlier `codemozo demo` wrote is written again.
    assert!(codemozo(&at.0, &["demo", "again"]).0);
    let (ok, said, errors) = codemozo(&at.0, &["demo", "again"]);
    assert!(ok, "{said}{errors}");
}
