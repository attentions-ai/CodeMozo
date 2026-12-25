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

/// An assistant keeps the server running while the code changes. The map must be made again under
/// it, and the server must answer from the new one.
#[test]
fn a_map_is_made_again_while_a_server_reads_it() {
    use std::io::{BufRead, BufReader, Write};
    let at = folder("server");
    let first = index(&at.0, &[]).wait_with_output().unwrap();
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let mut server = Command::new(env!("CARGO_BIN_EXE_codemozo"))
        .args(["mcp", "--map"])
        .arg(at.0.join("codemozo.db"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut ask = |id: u32| -> String {
        let call = serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "breaks", "arguments": { "name": "book_berth" } } });
        writeln!(input, "{call}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    };
    assert!(ask(1).contains("harbor-kit"));
    for more in [&[][..], &["--read-all"][..]] {
        let again = index(&at.0, more).wait_with_output().unwrap();
        assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stderr));
    }
    assert!(ask(2).contains("harbor-kit"));
    drop(ask);
    drop(input);
    assert!(server.wait().unwrap().success());
}
