//! The systems that Docker Compose files describe: which service uses which, with its proof, and
//! how they are drawn.

use codemozo::ask::Answers;
use codemozo::breaks::Graph;
use codemozo::{link, store, view, world};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// A map in a file of its own, which goes away with the test. Windows does not let go of a file
/// that is open, so the open map comes first.
struct Map {
    db: Connection,
    file: Gone,
}

struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn map_of(folder: &Path, test: &str) -> Map {
    let map = link::link(&world::load(&[folder.to_path_buf()], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codemozo-architecture-{test}-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    Map { db: store::open(&path).unwrap(), file: Gone(path) }
}

/// The map of one small repository, `harbor-shop`, with these files
fn system(files: &[(&str, &str)], test: &str) -> Map {
    let folder = std::env::temp_dir().join(format!("codemozo-architecture-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    for (path, text) in files {
        let path = folder.join("harbor-shop").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let map = map_of(&folder, test);
    std::fs::remove_dir_all(&folder).unwrap();
    map
}

/// Each use as `desk > bell BELL_ADDR compose.yaml:5 read desk/app.py:2`
fn uses(map: &Map) -> Vec<String> {
    let sql = "SELECT a.name, b.name, IFNULL(u.setting, '(waits)'), f.path, u.line, r.path, u.read_line FROM service_use u
        JOIN symbol a ON a.id = u.from_symbol JOIN symbol b ON b.id = u.to_symbol JOIN file f ON f.id = u.file
        LEFT JOIN file r ON r.id = u.read_file ORDER BY 1, 2, 3";
    let text = |r: &rusqlite::Row| -> rusqlite::Result<String> {
        let (from, to, setting, file, line): (String, String, String, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        let read: Option<String> = r.get(5)?;
        let read = read.map_or(String::new(), |f| format!(" read {f}:{}", r.get::<_, i64>(6).unwrap()));
        Ok(format!("{from} > {to} {setting} {file}:{line}{read}"))
    };
    map.db.prepare(sql).unwrap().query_map([], text).unwrap().map(Result::unwrap).collect()
}

const BELL: &str = "  bell:\n    image: harbor/bell\n";

/// `desk` with these settings, and `bell` beside it
fn desk(settings: &str) -> String {
    format!("services:\n  desk:\n    build: ./desk\n    environment:\n{settings}{BELL}")
}

#[test]
fn an_address_names_a_service() {
    let map = system(&[("compose.yaml", &desk("      BELL_ADDR: bell:7070\n"))], "address");
    assert_eq!(uses(&map), ["desk > bell BELL_ADDR compose.yaml:5"]);
}

#[test]
fn code_that_reads_the_address_proves_it() {
    let code = "import os\nbell = os.environ[\"BELL_ADDR\"]\n";
    let map = system(&[("compose.yaml", &desk("      BELL_ADDR: bell:7070\n")), ("desk/app.py", code)], "read");
    assert_eq!(uses(&map), ["desk > bell BELL_ADDR compose.yaml:5 read desk/app.py:2"]);
}

/// One file of settings can belong to many services. The code of one proves nothing about another.
#[test]
fn a_shared_settings_file_proves_only_the_service_whose_code_reads_it() {
    let compose = format!("services:\n  desk:\n    build: ./desk\n    env_file: shop.env\n  lamp:\n    build: ./lamp\n    env_file: shop.env\n{BELL}");
    let files = [
        ("compose.yaml", compose.as_str()),
        ("shop.env", "BELL_ADDR=bell:7070\n"),
        ("desk/app.py", "import os\nbell = os.environ[\"BELL_ADDR\"]\n"),
        ("lamp/app.py", "print(1)\n"),
    ];
    assert_eq!(uses(&system(&files, "shared")), ["desk > bell BELL_ADDR shop.env:1 read desk/app.py:2", "lamp > bell BELL_ADDR shop.env:1"]);
}

#[test]
fn an_address_made_of_variables() {
    for (at, (settings, env, found)) in [
        ("      - BELL_ADDR\n", "BELL_ADDR=bell:7070\n", true),
        ("      - ROPE=${ONE}\n", "ONE=${TWO}\nTWO=http://bell:1\n", true),
        ("      - ROPE=http://${HOST:-bell}:1\n", "", true),
        ("      - ROPE=http://${HOST:-bell}:1\n", "HOST=other\n", false),
        ("      - ROPE=http://${HOST}:1\n", "", false),
        // Two that name each other, and one that grows: no use, and it ends.
        ("      - ROPE=http://${ONE}:1\n", "ONE=${TWO}\nTWO=${ONE}\n", false),
        ("      - ROPE=http://${ONE}:1\n", "ONE=${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}${ONE}\n", false),
    ]
    .into_iter()
    .enumerate()
    {
        let map = system(&[("compose.yaml", &desk(settings)), (".env", env)], &format!("variables-{at}"));
        assert_eq!(uses(&map).len(), usize::from(found), "{settings} {env}");
    }
}

#[test]
fn a_plain_word_is_no_address() {
    let map = system(&[("compose.yaml", &desk("      MODE: bell\n      PATHS: /srv,bell\n"))], "word");
    assert!(uses(&map).is_empty(), "{:?}", uses(&map));
    let map = system(&[("compose.yaml", &desk("      BELL_HOST: bell\n"))], "host");
    assert_eq!(uses(&map), ["desk > bell BELL_HOST compose.yaml:5"]);
}

#[test]
fn waiting_is_a_use_without_a_setting() {
    let compose = "services:\n  desk:\n    build: ./desk\n    depends_on: [bell, setup]\n    environment:\n      BELL_ADDR: bell:1\n  setup:\n    image: harbor/setup\n  bell:\n    image: harbor/bell\n    depends_on:\n      setup:\n        condition: service_completed_successfully\n";
    let map = system(&[("compose.yaml", compose)], "waits");
    // The setting says more than the wait, so the wait for the same service is not kept.
    assert_eq!(uses(&map), ["bell > setup (waits) compose.yaml:12", "desk > bell BELL_ADDR compose.yaml:6", "desk > setup (waits) compose.yaml:4"]);
    let once: Vec<String> = map
        .db
        .prepare("SELECT name FROM service JOIN symbol ON id = symbol WHERE runs_once")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(once, ["setup"]);
}

#[test]
fn what_a_service_is() {
    let compose = "services:\n  door:\n    image: ${DOOR_IMAGE}\n    ports: [\"${DOOR_PORT}:80\"]\n  store:\n    build: ./store\n";
    let files = [("compose.yaml", compose), (".env", "DOOR_IMAGE=docker.io/library/nginx:1.29\nDOOR_PORT=8300\n"), ("store/Dockerfile", "FROM postgres:16\n")];
    let map = system(&files, "facts");
    let all: Vec<(String, String, Option<String>, Option<String>)> = map
        .db
        .prepare("SELECT image, base, port, home_path FROM service ORDER BY symbol")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let text = |t: &str| Some(t.to_string());
    assert_eq!(all[0], ("nginx".into(), String::new(), text("8300"), None));
    assert_eq!(all[1], (String::new(), "postgres".into(), None, text("store")));
    // A Dockerfile that only says what it starts from is no file of the map, as before.
    let files: i64 = map.db.query_row("SELECT COUNT(*) FROM file WHERE path LIKE '%Dockerfile'", [], |r| r.get(0)).unwrap();
    assert_eq!(files, 0);
}

#[test]
fn a_password_in_an_address_is_not_kept() {
    let compose = "services:\n  desk:\n    build: ./desk\n    environment:\n      DB_URL: postgres://sam:harbor-5501@tide-db:5432/berths\n  tide-db:\n    image: postgres\n";
    let map = system(&[("compose.yaml", compose)], "password");
    assert_eq!(uses(&map), ["desk > tide-db DB_URL compose.yaml:5"]);
    let secret = b"harbor-5501";
    let bytes = std::fs::read(&map.file.0).unwrap();
    assert!(!bytes.windows(secret.len()).any(|w| w == secret), "the map holds the password");
    assert!(!view::page(&map.db).unwrap().contains("harbor-5501"), "the page holds the password");
}

/// The uses between services are kept apart from the links, so no answer changes.
#[test]
fn breaks_answers_as_before() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = map_of(&folder, "before");
    let count: i64 = map.db.query_row("SELECT COUNT(*) FROM service_use", [], |r| r.get(0)).unwrap();
    assert!(count > 0, "the harbor world has uses between services");
    let services = "SELECT COUNT(*) FROM link JOIN symbol a ON a.id = from_symbol JOIN symbol b ON b.id = to_symbol WHERE a.kind = 'service' AND b.kind = 'service'";
    assert_eq!(map.db.query_row(services, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let graph = Graph::load(&map.db).unwrap();
    let service: usize = map.db.query_row("SELECT to_symbol FROM service_use LIMIT 1", [], |r| r.get::<_, i64>(0)).unwrap() as usize;
    let answer = serde_json::to_string(&graph.breaks(&map.db, service).unwrap()).unwrap();
    map.file.0.exists().then_some(()).unwrap();
    let copy = Gone(map.file.0.with_extension("copy.db"));
    std::fs::copy(&map.file.0, &copy.0).unwrap();
    Connection::open(&copy.0).unwrap().execute_batch("DELETE FROM service_use; DELETE FROM service;").unwrap();
    let db = store::open(&copy.0).unwrap();
    assert_eq!(serde_json::to_string(&Graph::load(&db).unwrap().breaks(&db, service).unwrap()).unwrap(), answer);
}
