//! An update of the map after an edit must give the very map that reading everything again gives.

use codemozo::index;
use std::path::{Path, PathBuf};

/// A copy of the invented repositories that a test may change
struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn copy(test: &str) -> Copy {
    let folder = std::env::temp_dir().join(format!("codemozo-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor"), &folder.join("code"));
    Copy(folder)
}

/// Every row of the map, in order, with the numbers that the map gives its files, symbols and links
fn rows(map: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(map).unwrap();
    let mut out = Vec::new();
    let tables = [
        "repository", "file", "symbol", "link", "proof", "unresolved", "unresolved_target", "question", "question_use",
        "question_choice", "alias",
    ];
    for table in tables {
        // `proof` has no row numbers: it is kept in the order of its links and steps.
        let order = if table == "proof" { "link, step" } else { "rowid" };
        let mut all = db.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
        let columns = all.column_count();
        let mut found = all.query([]).unwrap();
        while let Some(row) = found.next().unwrap() {
            let values: Vec<String> = (0..columns).map(|i| format!("{:?}", row.get_ref(i).unwrap())).collect();
            out.push(format!("{table} {}", values.join(" | ")));
        }
    }
    out
}

/// Updates the map that keeps what it read, makes another from nothing, and compares the two.
/// Gives back how many files the update read again.
fn update_and_compare(at: &Copy, step: &str) -> usize {
    let (code, answers) = (at.0.join("code"), at.0.join("none.toml"));
    let (kept, full) = (at.0.join("kept.db"), at.0.join("full.db"));
    let update = index::run(std::slice::from_ref(&code), "", &kept, &answers, true, None).unwrap();
    index::run(&[code], "", &full, &answers, false, None).unwrap();
    let (updated, read_again) = (rows(&kept), rows(&full));
    assert!(updated.len() > 5000, "{step}: the code was not read");
    let differ = updated.iter().zip(&read_again).find(|(a, b)| a != b);
    assert!(differ.is_none() && updated.len() == read_again.len(), "{step}: the update differs from a full read: {differ:?}");
    update.files.unwrap().read
}

fn change(at: &Copy, file: &str, old: &str, new: &str) {
    let path = at.0.join("code").join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(old), "{file} does not hold {old}");
    std::fs::write(&path, text.replacen(old, new, 1)).unwrap();
}

#[test]
fn an_update_gives_the_map_of_a_full_read() {
    let at = copy("update");
    let code = at.0.join("code");
    let first = update_and_compare(&at, "the first read");
    assert!(first > 300, "the first read keeps nothing yet, and read {first} files");
    assert_eq!(update_and_compare(&at, "nothing changed"), 0);

    // A function gets a new name: only its file is read again.
    change(&at, "signal-api/app/lamps.py", "def read_lamp(", "def read_lantern(");
    assert_eq!(update_and_compare(&at, "an edit"), 1);

    // A new file, with a function that an old file now calls
    std::fs::write(code.join("rope-kit/spool.go"), "package rope\n\nfunc Wind(turns int) int {\n\treturn turns * 2\n}\n").unwrap();
    change(&at, "rope-kit/rope.go", "func (k Kind) Label() string {", "func Turns() int {\n\treturn Wind(3)\n}\n\nfunc (k Kind) Label() string {");
    assert_eq!(update_and_compare(&at, "a new file"), 2);

    // A file goes away, and what used it is left without it.
    std::fs::remove_file(code.join("cargo/app/adapters/pick.py")).unwrap();
    assert_eq!(update_and_compare(&at, "a deleted file"), 0);

    // A file gets a new name. Its path is part of what it is, so it is read again.
    std::fs::rename(code.join("signal-api/app/flares.py"), code.join("signal-api/app/flashes.py")).unwrap();
    assert_eq!(update_and_compare(&at, "a renamed file"), 1);

    // A config file changes what a service starts. No file of code is read again.
    change(&at, "harbor-deploy/docker-compose.yml", "python app/flags.py && exec python app/main.py", "exec python app/main.py");
    assert_eq!(update_and_compare(&at, "a config file"), 0);
    change(&at, "signal-api/.env", "HORN_PREFIX=/foghorns", "HORN_PREFIX=/horns");
    assert_eq!(update_and_compare(&at, "a file of settings"), 0);

    // A contract renames an operation.
    change(&at, "signal-api/openapi.yaml", "operationId: readLamp\n", "operationId: readLantern\n");
    assert_eq!(update_and_compare(&at, "a contract"), 0);

    // A header gets a macro, which every file of C and C++ is read through.
    change(&at, "winch-app/deck.h", "\n", "\n#define WINCH_DECK_API\n");
    assert!(update_and_compare(&at, "a macro") > 5);

    // A Go module gets a new path, which every Go file of its repository is named by.
    change(&at, "rope-kit/go.mod", "harbor.example/rope-kit", "harbor.example/rope-set");
    assert!(update_and_compare(&at, "a module path") >= 3);

    // The old text again: it is read again, because nothing of it was kept.
    change(&at, "signal-api/app/lamps.py", "def read_lantern(", "def read_lamp(");
    assert_eq!(update_and_compare(&at, "an edit taken back"), 1);
}

/// A cache that is broken or of no use never stops `index`, and never changes the map.
#[test]
fn a_broken_cache_is_started_again() {
    let at = copy("broken");
    update_and_compare(&at, "the first read");
    let cache = at.0.join("kept.db.facts");
    let whole = std::fs::read(&cache).unwrap();
    // As after a disk that was full: the start of the file is there, and then nothing that can be read.
    std::fs::write(&cache, [&whole[..64], &[7; 9000][..]].concat()).unwrap();
    assert!(update_and_compare(&at, "a broken cache") > 300);
    assert_eq!(update_and_compare(&at, "after it"), 0);
    std::fs::write(&cache, "").unwrap();
    assert!(update_and_compare(&at, "an empty file") > 300);
    assert_eq!(update_and_compare(&at, "after the empty file"), 0);
}

/// A file of somebody else can have the name that CodeMozo would give its own.
#[test]
fn a_file_of_somebody_else_is_never_replaced() {
    let at = copy("foreign");
    let (code, answers) = ([at.0.join("code")], at.0.join("none.toml"));
    let database = |path: &Path, tables: &str| {
        rusqlite::Connection::open(path).unwrap().execute_batch(tables).unwrap();
        std::fs::read(path).unwrap()
    };
    let is_same = |path: &Path, before: &[u8]| assert!(std::fs::read(path).unwrap() == before, "{} is another file now", path.display());

    // Beside the map: the map is made, and nothing is kept for the next time.
    for (name, tables) in [("text", ""), ("other", "CREATE TABLE orders (id)"), ("more", "CREATE TABLE facts (key, data); CREATE TABLE orders (id)")] {
        let map = at.0.join(format!("{name}.db"));
        let beside = at.0.join(format!("{name}.db.facts"));
        let before = if tables.is_empty() { b"my own notes".to_vec() } else { database(&beside, tables) };
        std::fs::write(&beside, &before).unwrap();
        for keep in [true, false, true] {
            let made = index::run(&code, "", &map, &answers, keep, None).unwrap();
            assert!(made.files.is_none());
            assert_eq!(made.left.as_deref(), Some(&*beside));
            is_same(&beside, &before);
        }
        // Hiding passwords deletes what an older run kept, and only that.
        index::run(&code, "", &map, &answers, true, Some(true)).unwrap();
        is_same(&beside, &before);
    }

    // In the place of the map: nothing is made.
    let own = at.0.join("orders.db");
    let before = database(&own, "CREATE TABLE orders (id)");
    let error = index::run(&code, "", &own, &answers, true, None).err().unwrap().to_string();
    assert!(error.contains("orders.db is there and CodeMozo did not make it"), "{error}");
    is_same(&own, &before);
    assert!(!at.0.join("orders.db.facts").exists());
}
