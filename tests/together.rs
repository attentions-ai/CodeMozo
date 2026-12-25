//! Two runs of `codemozo index` on one map at the same time must both end well, and leave a whole map.

use codemozo::store;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// A folder for the map of one test, deleted at the end
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(test: &str) -> Folder {
    let folder = std::env::temp_dir().join(format!("codemozo-together-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    Folder(folder)
}

fn harbor() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor")
}

fn index(at: &Path, more: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_codemozo"))
        .arg("index")
        .arg(harbor())
        .arg("--map")
        .arg(at.join("codemozo.db"))
        .arg("--answers")
        .arg(at.join("none.toml"))
        .args(more)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn links(at: &Path) -> i64 {
    let db = store::open(&at.join("codemozo.db")).unwrap();
    db.query_row("SELECT count(*) FROM link", [], |row| row.get(0)).unwrap()
}

/// Starts a few runs at once, several times over, and looks at the map after each time.
fn runs_together(test: &str, more: &[&str]) {
    let at = folder(test);
    let alone = index(&at.0, more).wait_with_output().unwrap();
    assert!(alone.status.success(), "{}", String::from_utf8_lossy(&alone.stderr));
    let whole = links(&at.0);
    assert!(whole > 0);
    for round in 0..4 {
        let started: Vec<Child> = (0..3).map(|_| index(&at.0, more)).collect();
        for run in started {
            let out = run.wait_with_output().unwrap();
            assert!(out.status.success(), "round {round}: {}", String::from_utf8_lossy(&out.stderr));
        }
        assert_eq!(links(&at.0), whole, "round {round}");
    }
    // Nothing half-written is left next to the map.
    let left: Vec<String> = std::fs::read_dir(&at.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".new"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn runs_at_the_same_time_leave_a_whole_map() {
    runs_together("keep", &[]);
}

#[test]
fn runs_that_read_everything_again_leave_a_whole_map() {
    runs_together("read-all", &["--read-all"]);
}
