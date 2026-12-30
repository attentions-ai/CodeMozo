//! The systems that Docker Compose files describe: which service uses which, with its proof, and
//! how they are drawn.

mod packed;

use codemozo::architecture::{End, Picture, Place, Plan, System, Tile, crossings, draw, draw_with, entrances, not_drawn, plan, systems};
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
    assert!(!packed::whole(&view::page(&map.db).unwrap()).contains("harbor-5501"), "the page holds the password");
}

/// The uses between services are kept apart from the links, so no answer about the code holds them.
#[test]
fn breaks_does_not_know_the_uses() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = map_of(&folder, "before");
    let count: i64 = map.db.query_row("SELECT COUNT(*) FROM service_use", [], |r| r.get(0)).unwrap();
    assert!(count > 0, "the harbor world has uses between services");
    let services = "SELECT COUNT(*) FROM link JOIN symbol a ON a.id = from_symbol JOIN symbol b ON b.id = to_symbol WHERE a.kind = 'service' AND b.kind = 'service'";
    assert_eq!(map.db.query_row(services, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let graph = Graph::load(&map.db).unwrap();
    let service: usize = map.db.query_row("SELECT to_symbol FROM service_use LIMIT 1", [], |r| r.get::<_, i64>(0)).unwrap() as usize;
    let answer = serde_json::to_string(&graph.breaks(&map.db, service).unwrap()).unwrap();
    let copy = Gone(map.file.0.with_extension("copy.db"));
    std::fs::copy(&map.file.0, &copy.0).unwrap();
    Connection::open(&copy.0).unwrap().execute_batch("DELETE FROM service_use; DELETE FROM service;").unwrap();
    let db = store::open(&copy.0).unwrap();
    assert_eq!(serde_json::to_string(&Graph::load(&db).unwrap().breaks(&db, service).unwrap()).unwrap(), answer);
}

// ---------- the rules ----------

/// A system in short: each part as `name`, `name=image`, `name!` with an open port, `name.` that runs
/// once, and each use as `a>b`
fn short(parts: &str, uses: &str) -> System {
    let mut compose = String::from("services:\n");
    for part in parts.split_whitespace() {
        let (part, image) = part.split_once('=').unwrap_or((part, ""));
        let name = part.trim_end_matches(['!', '.']);
        let image = if image.is_empty() { format!("harbor/{name}") } else { image.to_string() };
        compose += &format!("  {name}:\n    image: {image}\n");
        if part.ends_with('!') {
            compose += "    ports: [\"80:80\"]\n";
        }
        let waits: Vec<&str> = uses.split_whitespace().filter_map(|u| u.split_once('>')).filter(|(a, _)| *a == name).map(|(_, b)| b).collect();
        if !waits.is_empty() {
            compose += "    depends_on:\n";
        }
        for to in waits {
            let once = parts.split_whitespace().any(|p| p == format!("{to}."));
            compose += &format!("      {to}:\n        condition: {}\n", if once { "service_completed_successfully" } else { "service_started" });
        }
    }
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let test = format!("short-{}", COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let map = system(&[("compose.yaml", &compose)], &test);
    systems(&map.db).unwrap().remove(0)
}

/// The main path, and each group with its title and who is in it
fn planned(system: &System) -> (Vec<&str>, Vec<(String, Vec<&str>)>) {
    let plan = plan(system, entrances(system)[0]);
    let names = |parts: &[usize]| parts.iter().map(|p| system.parts[*p].name.as_str()).collect::<Vec<_>>();
    let groups = plan.groups.iter().map(|g| (g.title.clone(), [names(&g.parts), names(&g.more)].concat())).collect();
    (names(&plan.main), groups)
}

fn group<'a>(groups: &'a [(String, Vec<&'a str>)], title: &str) -> &'a [&'a str] {
    groups.iter().find(|(t, _)| t == title).map_or(&[], |(_, parts)| parts)
}

#[test]
fn known_images_are_data() {
    let s = short("desk! tide-db=postgres:16 ropes=confluentinc/cp-kafka:7 lamp=harbor/postgres-tool", "desk>tide-db desk>ropes desk>lamp");
    let (main, groups) = planned(&s);
    assert_eq!(main, ["desk"]);
    assert_eq!(group(&groups, "Data and messages"), ["ropes", "tide-db"]);
    assert_eq!(group(&groups, "Used by desk"), ["lamp"]);
    let tile = |name: &str| s.parts.iter().find(|p| p.name == name).map(|p| (p.tile.clone(), p.say.clone())).unwrap();
    assert_eq!(tile("tide-db"), (Tile::Store, "PostgreSQL".into()));
    assert_eq!(tile("ropes"), (Tile::Queue, "Kafka".into()));
}

#[test]
fn a_database_that_everybody_uses_stays_in_data() {
    let s = short("a! b c d e f tide-db=postgres", "a>tide-db b>tide-db c>tide-db d>tide-db e>tide-db f>tide-db a>b");
    let plan = plan(&s, entrances(&s)[0]);
    let db = s.parts.iter().position(|p| p.name == "tide-db").unwrap();
    assert!(plan.busy.contains(&db) && plan.strip.is_empty());
    assert!(plan.groups.iter().any(|g| g.title == "Data and messages" && g.parts == [db]));
    assert!(plan.lines.iter().all(|l| l.to != End::Part(db)), "its lines are left out");
    assert_eq!(s.parts[db].used_by, 6);
}

#[test]
fn a_part_that_nearly_everybody_uses_has_no_lines() {
    let five = "a>log b>log c>log d>log e>log a>b";
    let s = short("a! b c d e f g h i j k log", five);
    let plan_of = |s: &System| plan(s, entrances(s)[0]).strip.iter().map(|p| s.parts[*p].name.clone()).collect::<Vec<_>>();
    assert_eq!(plan_of(&s), ["log"]);
    // Four users are too few, also when they are half of all.
    assert!(plan_of(&short("a! b c d e f g log", "a>log b>log c>log d>log a>b")).is_empty());
    // Five of eighteen are less than a third.
    assert!(plan_of(&short("a! b c d e f g h i j k l m n o p q log", five)).is_empty());
}

#[test]
fn a_job_that_runs_once_is_not_on_the_main_path() {
    let s = short("desk! setup. tide-db=postgres bell", "desk>setup desk>tide-db setup>tide-db setup>bell");
    let (main, groups) = planned(&s);
    assert_eq!(main, ["desk"]);
    assert_eq!(group(&groups, "Runs once at the start"), ["setup"]);
}

#[test]
fn the_main_path_starts_where_most_can_be_reached() {
    let s = short("admin! desk! bell rope lamp", "admin>lamp desk>bell bell>rope bell>lamp");
    let (main, groups) = planned(&s);
    assert_eq!(main, ["desk", "bell"]);
    assert_eq!(group(&groups, "Also open to people"), ["admin"]);
    let names: Vec<&str> = entrances(&s).iter().map(|p| s.parts[*p].name.as_str()).collect();
    assert_eq!(names, ["desk", "admin"]);
    // The user can start from the other one.
    assert_eq!(plan(&s, entrances(&s)[1]).main.len(), 1);
}

#[test]
fn the_main_path_stops_at_a_helper_of_both() {
    let s = short("door! desk pay rope bell lamp=postgres", "door>desk desk>pay door>rope desk>rope pay>rope pay>lamp rope>lamp rope>bell");
    let (main, groups) = planned(&s);
    assert_eq!(main, ["door", "desk", "pay"]);
    assert_eq!(group(&groups, "Used by 3 on the main path"), ["rope"]);
}

#[test]
fn what_nearly_everybody_uses_does_not_make_a_part_important() {
    let all = "a>log b>log c>log d>log e>log a>flags b>flags c>flags d>flags e>flags";
    let s = short("a! b c d e f g log flags", &format!("{all} a>b"));
    assert_eq!(planned(&s).0, ["a"]);
}

#[test]
fn three_with_one_image_are_one_card() {
    let s = short("desk! w1=harbor/work w2=harbor/work w3=harbor/work bell", "w1>bell w2>bell desk>bell");
    let card = s.parts.iter().find(|p| !p.members.is_empty()).unwrap();
    assert_eq!((card.name.as_str(), card.say.as_str(), card.members.len()), ("work ×3", "3 services, one image", 3));
    assert_eq!(s.services, 5);
    let bell = s.parts.iter().find(|p| p.name == "bell").unwrap();
    assert_eq!(bell.used_by, 3, "it counts services, not cards");
    let two = short("desk! w1=harbor/work w2=harbor/work", "");
    assert!(two.parts.iter().all(|p| p.members.is_empty()));
    // One that somebody calls keeps its own card.
    let called = short("desk! w1=harbor/work w2=harbor/work w3=harbor/work", "desk>w1");
    assert!(called.parts.iter().all(|p| p.members.is_empty()));
}

#[test]
fn no_entrance_a_ring_and_only_data() {
    assert_eq!(planned(&short("a b c", "a>b b>c")).0, ["a"]);
    assert_eq!(planned(&short("a b c", "a>b b>c c>a")).0[0], "a");
    let data = short("x=redis y=postgres", "");
    let (main, groups) = planned(&data);
    assert_eq!(main.len() + groups.iter().map(|(_, p)| p.len()).sum::<usize>(), 2);
    // Everybody uses everybody.
    let all: Vec<String> = ('a'..='h').flat_map(|a| ('a'..='h').filter(move |b| *b != a).map(move |b| format!("{a}>{b}"))).collect();
    let s = short("a! b c d e f g h", &all.join(" "));
    assert!(!plan(&s, entrances(&s)[0]).main.is_empty());
    // One service is no system.
    let map = system(&[("compose.yaml", "services:\n  desk:\n    image: harbor/desk\n")], "one");
    assert!(systems(&map.db).unwrap().is_empty());
}

#[test]
fn a_large_group_shows_five_and_counts_the_rest() {
    let s = short("desk! a b c d e f g", "desk>a desk>b desk>c desk>d desk>e desk>f desk>g");
    let plan = plan(&s, entrances(&s)[0]);
    assert_eq!((plan.groups[0].parts.len(), plan.groups[0].more.len()), (5, 2));
    assert_eq!(plan.lines.len(), 1);
    assert!(plan.lines[0].whole && plan.lines[0].to == End::Group(0));
}

/// Each part is in one place, and has a line unless nothing is known that joins it to another.
#[test]
fn every_part_is_somewhere_and_joined() {
    let s = short("door! desk pay rope lamp bell far=redis lone", "door>desk desk>pay desk>rope pay>lamp pay>bell bell>far");
    let plan = plan(&s, entrances(&s)[0]);
    let mut all: Vec<usize> = plan.main.iter().chain(&plan.strip).copied().chain(plan.groups.iter().flat_map(|g| g.parts.iter().chain(&g.more).copied())).collect();
    all.sort_unstable();
    assert_eq!(all, (0..s.parts.len()).collect::<Vec<_>>());
    let joined = |p: usize| {
        let holds = |e: &End| match e {
            End::Part(q) => *q == p,
            End::Group(g) => plan.groups[*g].parts.contains(&p) || plan.groups[*g].more.contains(&p),
        };
        plan.main.contains(&p) || plan.lines.iter().any(|l| holds(&l.from) || holds(&l.to))
    };
    for (p, part) in s.parts.iter().enumerate() {
        assert_eq!(joined(p), part.name != "lone", "{}", part.name);
    }
}

#[test]
fn the_same_system_gives_the_same_plan() {
    let uses = "door>desk desk>pay desk>rope pay>lamp pay>bell bell>far";
    let one = short("door! desk pay rope lamp bell far=redis", uses);
    let other = short("far=redis bell lamp rope pay desk door!", uses);
    let text = |s: &System| format!("{:?} {:?}", planned(s), plan(s, entrances(s)[0]).lines);
    assert_eq!(text(&one), text(&other));
}

#[test]
fn the_main_file_comes_first() {
    let two = "services:\n  a:\n    image: x\n  b:\n    image: y\n";
    let three = format!("{two}  c:\n    image: z\n");
    let files = [("compose.dev.yaml", three.as_str()), ("deploy/compose.yaml", two), ("docker-compose.prod.yml", three.as_str())];
    let map = system(&files, "order");
    let names: Vec<String> = systems(&map.db).unwrap().into_iter().map(|s| s.path).collect();
    assert_eq!(names[0], "deploy/compose.yaml");
    assert_eq!(names.len(), 3);
}

#[test]
fn the_language_of_a_service() {
    let compose = "services:\n  desk:\n    build: ./desk\n  web:\n    build: ./web\n  all:\n    build: .\n";
    let files = [("compose.yaml", compose), ("desk/a.py", "x = 1\n"), ("desk/b.py", "y = 1\n"), ("desk/run.sh", "echo 1\n"), ("web/a.ts", "export const a = 1;\n")];
    let s = systems(&system(&files, "language").db).unwrap().remove(0);
    let tiles: Vec<(&str, &Tile)> = s.parts.iter().map(|p| (p.name.as_str(), &p.tile)).collect();
    assert_eq!(tiles, [("all", &Tile::Plain), ("desk", &Tile::Language("Python".into())), ("web", &Tile::Language("TypeScript".into()))]);
}

/// A large project builds every service from its top folder and keeps the paths of the Dockerfiles in `.env`.
#[test]
fn a_dockerfile_named_by_a_variable() {
    let compose = "services:\n  desk:\n    build:\n      context: ./\n      dockerfile: ${DESK_DOCKERFILE}\n    depends_on: [ropes]\n  ropes:\n    build:\n      context: ./\n      dockerfile: ${ROPES_DOCKERFILE}\n  lost:\n    build:\n      context: ./\n      dockerfile: ${NOBODY}\n";
    let files = [
        ("compose.yaml", compose),
        (".env", "DESK_DOCKERFILE=./src/desk/Dockerfile\nROPES_DOCKERFILE=./src/ropes/Dockerfile\n"),
        ("src/desk/Dockerfile", "FROM python:3.12\n"),
        ("src/desk/a.py", "x = 1\n"),
        ("src/ropes/Dockerfile", "FROM apache/kafka:3.9\n"),
        ("web/a.ts", "export const a = 1;\n"),
    ];
    let s = systems(&system(&files, "dockerfile-variable").db).unwrap().remove(0);
    let tiles: Vec<(&str, &Tile)> = s.parts.iter().map(|p| (p.name.as_str(), &p.tile)).collect();
    assert_eq!(tiles, [("desk", &Tile::Language("Python".into())), ("lost", &Tile::Plain), ("ropes", &Tile::Queue)]);
}

/// When all services are built from the top folder, code of another service is no proof for this one.
#[test]
fn only_its_own_code_proves_what_a_service_uses() {
    let build = |name: &str| format!("    build:\n      context: .\n      dockerfile: {name}/Dockerfile\n    environment:\n      BELL_ADDR: bell:7070\n");
    let top = "  all:\n    build: .\n    environment:\n      BELL_ADDR: bell:7070\n";
    let by_variable = build("lamp").replace("lamp/Dockerfile", "${LAMP}");
    let compose = format!("services:\n  desk:\n{}  lamp:\n{by_variable}{top}{BELL}", build("desk"));
    let reads = "import os\nbell = os.environ[\"BELL_ADDR\"]\n";
    let files = [
        ("compose.yaml", compose.as_str()), (".env", "LAMP=lamp/Dockerfile\n"),
        ("desk/Dockerfile", "FROM python:3\n"), ("desk/app.py", reads), ("lamp/Dockerfile", "FROM python:3\n"), ("lamp/app.py", reads),
    ];
    assert_eq!(uses(&system(&files, "own-code")), [
        "all > bell BELL_ADDR compose.yaml:17",
        "desk > bell BELL_ADDR compose.yaml:7 read desk/app.py:2",
        "lamp > bell BELL_ADDR compose.yaml:13 read lamp/app.py:2",
    ]);
}

/// Four services and a gateway, with these lines for the gateway
fn door(lines: &str) -> String {
    let others: String = ["desk", "bell", "rope", "lamp"].iter().map(|n| format!("  {n}:\n    image: harbor/{n}\n")).collect();
    format!("services:\n  door:\n{lines}{others}")
}

/// A project that mounts all its files, as many in PHP do, shows the gateway more files than it reads.
#[test]
fn a_gateway_reads_only_the_place_of_its_settings() {
    let mounted = door("    image: nginx\n    volumes: [\"./:/var/www/html\", \"./door.conf:/etc/nginx/conf.d/default.conf\"]\n");
    let conf = "location / { proxy_pass http://desk:80; }\n";
    let old = "location / { proxy_pass http://lamp:80; }\n";
    let map = system(&[("compose.yaml", &mounted), ("door.conf", conf), ("old/conf/unused.conf", old)], "whole-mount");
    assert_eq!(uses(&map), ["door > desk proxy_pass door.conf:1"]);

    let copied = door("    build: .\n");
    let recipe = "FROM nginx\nWORKDIR /app\nCOPY . .\nCOPY root /\n";
    let map = system(&[("compose.yaml", &copied), ("Dockerfile", recipe), ("root/etc/nginx/door.conf", conf), ("old/unused.conf", old)], "whole-copy");
    assert_eq!(uses(&map), ["door > desk proxy_pass root/etc/nginx/door.conf:1"]);
}

/// Of two mounts at one place, and of two commands, only the one of the override file is there.
#[test]
fn what_an_override_file_replaces() {
    let main = door("    image: nginx\n    command: run --peer=bell:7070\n    volumes: [\"./door.conf:/etc/nginx/nginx.conf\"]\n");
    let over = "services:\n  door:\n    command: run --peer=rope:7070\n    volumes: [\"./dev.conf:/etc/nginx/nginx.conf\"]\n";
    let files = [("compose.yaml", main.as_str()), ("compose.override.yaml", over), ("door.conf", "proxy_pass http://desk:80;\n"), ("dev.conf", "proxy_pass http://lamp:80;\n")];
    assert_eq!(uses(&system(&files, "replaced")), ["door > lamp proxy_pass dev.conf:1", "door > rope command compose.override.yaml:3"]);
}

/// `set` of nginx keeps any text. It sends somebody only when a `proxy_pass` goes to the variable.
#[test]
fn a_variable_of_nginx() {
    let compose = door("    image: nginx\n    volumes: [\"./door.conf:/etc/nginx/nginx.conf\"]\n");
    let conf = "set $allowed_origin http://bell:3000;\nset $up rope;\nproxy_pass http://$up:3000;\nproxy_pass http://desk$request_uri;\nproxy_pass http://lam$uri_p;\n";
    let map = system(&[("compose.yaml", &compose), ("door.conf", conf)], "nginx-set");
    assert_eq!(uses(&map), ["door > desk proxy_pass door.conf:4", "door > rope set door.conf:2"]);
}

/// HAProxy gives a server a name first, which is no host.
#[test]
fn the_name_of_a_server_is_no_host() {
    let compose = door("    image: haproxy\n    volumes: [\"./haproxy.cfg:/usr/local/etc/haproxy/haproxy.cfg\"]\n");
    let conf = "backend a\n  server lamp 10.0.0.1 check\n  server rope unix@/run/x\n  server one desk check\n";
    let map = system(&[("compose.yaml", &compose), ("haproxy.cfg", conf)], "server-name");
    assert_eq!(uses(&map), ["door > desk server haproxy.cfg:4"]);
}

/// Many programs are built from one folder, and an argument of the build says which one. Code of
/// another program there is no proof for this one.
#[test]
fn an_argument_of_the_build_names_the_program() {
    let build = |args: &str| format!("    build:\n      context: ./tools\n      args:\n        {args}\n    environment:\n      BELL_ADDR: bell:7070\n");
    let (desk, lamp, rope, list) = (build("APP: desk"), build("APP: lamp"), build("APP: rope"), build("- APP=desk"));
    let compose = format!("services:\n  desk:\n{desk}  lamp:\n{lamp}  rope:\n{rope}  twin:\n{list}{BELL}");
    let reads = "import os\nbell = os.environ[\"BELL_ADDR\"]\n";
    let files = [
        ("compose.yaml", compose.as_str()), ("tools/Dockerfile", "FROM python:3\n"),
        ("tools/bench/app.py", reads), ("tools/desk/app.py", reads), ("tools/lamp/app.py", "x = 1\n"),
    ];
    assert_eq!(uses(&system(&files, "build-argument")), [
        "desk > bell BELL_ADDR compose.yaml:8 read tools/desk/app.py:2",
        "lamp > bell BELL_ADDR compose.yaml:15",
        "rope > bell BELL_ADDR compose.yaml:22",
        "twin > bell BELL_ADDR compose.yaml:29 read tools/desk/app.py:2",
    ]);
}

/// An argument that says something else, as the version, changes nothing.
#[test]
fn an_argument_that_names_no_program() {
    let compose = format!("services:\n  desk:\n    build:\n      context: ./desk\n      args:\n        VERSION: dev\n    environment:\n      BELL_ADDR: bell:7070\n{BELL}");
    let files = [("compose.yaml", compose.as_str()), ("desk/app.py", "import os\nbell = os.environ[\"BELL_ADDR\"]\n")];
    assert_eq!(uses(&system(&files, "other-argument")), ["desk > bell BELL_ADDR compose.yaml:8 read desk/app.py:2"]);
}

/// A test sets up what it needs by itself, so it does not prove what the service uses.
#[test]
fn a_test_proves_no_use() {
    let compose = desk("      BELL_ADDR: bell:7070\n      ROPE_ADDR: rope:7070\n") + "  rope:\n    image: harbor/rope\n";
    let inside = "pub fn run() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn rings() {\n        let rope = std::env::var(\"ROPE_ADDR\").unwrap();\n    }\n}\n";
    let files = [
        ("compose.yaml", compose.as_str()), ("desk/tests/test_bell.py", "import os\n\ndef test_bell():\n    assert os.environ[\"BELL_ADDR\"]\n"),
        ("desk/Cargo.toml", "[package]\nname = \"desk\"\n"), ("desk/src/lib.rs", inside),
    ];
    assert_eq!(uses(&system(&files, "test-proof")), ["desk > bell BELL_ADDR compose.yaml:5", "desk > rope ROPE_ADDR compose.yaml:6"]);
}

// ---------- odd files ----------

fn ports(map: &Map) -> Vec<Option<String>> {
    map.db.prepare("SELECT port FROM service ORDER BY symbol").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// A name that is there twice is one symbol of the map, and must not stop the index.
#[test]
fn a_service_named_twice() {
    let twice = "services:\n  bell:\n    image: harbor/bell\n  bell:\n    image: redis\n  desk:\n    image: harbor/desk\n";
    let documents = "services:\n  bell:\n    image: harbor/bell\n---\nservices:\n  bell:\n    image: redis\n  desk:\n    image: harbor/desk\n";
    let template = "services:\n  {{ harbor.door }}:\n    image: harbor/bell\n  {{ harbor.desk }}:\n    image: harbor/desk\n";
    for (at, text) in [twice, documents, template].into_iter().enumerate() {
        let map = system(&[("compose.yaml", text)], &format!("twice-{at}"));
        let count = |sql: &str| map.db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert!(count("SELECT COUNT(*) FROM service") <= 2, "{text}");
        systems(&map.db).unwrap();
    }
}

/// Neither brackets that are never closed nor variables that make a huge text may cost much.
#[test]
fn a_huge_value_ends_quickly() {
    let start = std::time::Instant::now();
    let open = "${".repeat(100_000);
    system(&[("compose.yaml", &desk(&format!("      BELL_ADDR: \"{open}\"\n")))], "open");
    let many = "$A".repeat(20_000);
    let env = format!("A={}\n", "x".repeat(20_000));
    system(&[("compose.yaml", &desk(&format!("      BELL_ADDR: \"{many}\"\n"))), (".env", &env)], "many");
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// What is open to others is only known after the variables are filled in.
#[test]
fn a_port_with_its_address_in_a_variable() {
    for (at, (port, env, open)) in [
        ("\"${BIND:-127.0.0.1}:8300:80\"", "", None),
        ("\"${BIND}:8300:80\"", "BIND=127.0.0.1\n", None),
        ("{target: 80, published: 8300, host_ip: \"${BIND}\"}", "BIND=127.0.0.1\n", None),
        ("\"${BIND}:80\"", "BIND=127.0.0.1:8300\n", None),
        ("\"${BIND}:8300:80\"", "BIND=0.0.0.0\n", Some("8300")),
        ("\"8300-8310:80-90\"", "", Some("8300-8310")),
        // It is open, but the number is not known. A value that is no port is not kept.
        ("\"${BIND}:80\"", "", Some("")),
        ("\"${BIND}:80\"", "BIND=harbor-5501\n", Some("")),
    ]
    .into_iter()
    .enumerate()
    {
        let text = format!("services:\n  door:\n    image: harbor/door\n    ports: [{port}]\n");
        let map = system(&[("compose.yaml", &text), (".env", env)], &format!("bind-{at}"));
        assert_eq!(ports(&map), [open.map(String::from)], "{port} {env}");
    }
}

#[test]
fn the_stage_that_a_service_is_built_to() {
    let compose = "services:\n  api:\n    build: {context: ., target: api}\n    ports: [\"80:80\"]\n  store:\n    build: {context: ., target: store}\n  last:\n    build: .\n  first:\n    build: {context: ., target: \"0\"}\n";
    let file = "FROM node:22 AS api\nFROM postgres:16 AS store\nFROM redis:7\n";
    let map = system(&[("compose.yaml", compose), ("Dockerfile", file)], "stage");
    let s = systems(&map.db).unwrap().remove(0);
    let say: Vec<(&str, &str)> = s.parts.iter().map(|p| (p.name.as_str(), p.say.as_str())).collect();
    assert_eq!(say, [("api", "built here"), ("first", "built here"), ("last", "Redis"), ("store", "PostgreSQL")]);
}

/// One Dockerfile can hold several programs, each in a stage of its own.
#[test]
fn other_stages_are_not_one_card() {
    let build = |target: &str| format!("  {target}:\n    build: {{context: ., target: {target}}}\n");
    let compose = format!("services:\n{}{}{}", build("web"), build("api"), build("cron"));
    let file = "FROM node AS web\nFROM node AS api\nFROM node AS cron\n";
    let s = systems(&system(&[("compose.yaml", &compose), ("Dockerfile", file)], "stages").db).unwrap().remove(0);
    assert_eq!(s.parts.len(), 3);
    let same = compose.replace("target: api", "target: web").replace("target: cron", "target: web");
    let s = systems(&system(&[("compose.yaml", &same), ("Dockerfile", file)], "same-stage").db).unwrap().remove(0);
    assert_eq!(s.parts.len(), 1);
}

/// Each part has one place, also when nearly everybody uses everybody.
#[test]
fn nobody_is_drawn_twice() {
    for names in ["abcdef", "abcdefgh"] {
        let all: Vec<String> = names.chars().flat_map(|a| names.chars().filter(move |b| *b != a).map(move |b| format!("{a}>{b}"))).collect();
        let open: Vec<String> = names.chars().map(|a| format!("{a}!")).collect();
        let s = short(&open.join(" "), &all.join(" "));
        for start in entrances(&s) {
            let plan = plan(&s, start);
            let mut found: Vec<usize> = plan.main.iter().chain(&plan.strip).copied().chain(plan.groups.iter().flat_map(|g| g.parts.iter().chain(&g.more).copied())).collect();
            found.sort_unstable();
            assert_eq!(found, (0..names.len()).collect::<Vec<_>>());
        }
    }
}

/// `bell` has a caller, though it is one that runs only once.
#[test]
fn a_part_that_only_a_job_uses_has_a_caller() {
    let s = short("desk! setup. bell rope", "desk>setup setup>bell");
    let (_, groups) = planned(&s);
    assert_eq!(group(&groups, "Used only at the start"), ["bell"]);
    assert_eq!(group(&groups, "No caller found"), ["rope"]);
}

/// In Compose a later settings file comes before an earlier one.
#[test]
fn the_last_settings_file_wins() {
    let compose = format!("services:\n  desk:\n    build: ./desk\n    env_file: [a.env, b.env]\n  lamp:\n    image: harbor/lamp\n{BELL}");
    let map = system(&[("compose.yaml", &compose), ("a.env", "L_ADDR=lamp:1\n"), ("b.env", "L_ADDR=bell:1\n")], "last");
    assert_eq!(uses(&map), ["desk > bell L_ADDR b.env:1"]);
}

/// Each of these names a service and is no use of it.
#[test]
fn settings_that_are_no_use() {
    for (at, setting) in ["BELL_IMAGE: bell:7", "ADMIN: ops@bell", "GHOST_THEME: bell", "ALLOWED_HOSTS: bell", "CORS_ORIGINS: http://bell:3000", "DB_URL: Server=far;User=bell"].into_iter().enumerate() {
        let map = system(&[("compose.yaml", &desk(&format!("      {setting}\n")))], &format!("no-use-{at}"));
        assert!(uses(&map).is_empty(), "{setting}: {:?}", uses(&map));
    }
    for (at, setting) in ["DB_URL: \"postgres://sam:${PW:?missing}@bell:5432/x\"", "PGHOST: bell", "DB_URL: Server=bell;User=sam", "BELL_HOST_1: bell", "IMAGE_BELL_HOST: bell"].into_iter().enumerate() {
        let map = system(&[("compose.yaml", &desk(&format!("      {setting}\n")))], &format!("use-{at}"));
        assert_eq!(uses(&map).len(), 1, "{setting}");
    }
}

// ---------- found on real projects ----------

/// Docker always reads the override file with the main one, so the two are one system.
#[test]
fn the_override_file_belongs_to_the_main_one() {
    let main = "services:\n  desk:\n    build: ./desk\n    environment:\n      BELL_ADDR: bell:1\n  bell:\n    image: harbor/bell\n    ports: [\"81:81\"]\n";
    let over = "services:\n  desk:\n    ports: [\"80:80\"]\n    environment:\n      BELL_ADDR: bell:2\n    depends_on: [bell, lamp]\n  lamp:\n    image: harbor/lamp\n";
    let map = system(&[("compose.yaml", main), ("compose.override.yaml", over), ("deploy/compose.yaml", main)], "override");
    let all = systems(&map.db).unwrap();
    let paths: Vec<&str> = all.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["compose.yaml", "deploy/compose.yaml"]);
    let s = &all[0];
    let parts: Vec<(&str, Option<&str>, usize)> = s.parts.iter().map(|p| (p.name.as_str(), p.port.as_deref(), p.used_by)).collect();
    assert_eq!(parts, [("bell", Some("81"), 1), ("desk", Some("80"), 0), ("lamp", None, 1)]);
    assert_eq!(s.services, 3);
    assert_eq!(planned(s).0, ["desk"]);
    assert_eq!(all[1].parts.len(), 2);
}

#[test]
fn more_images_that_hold_data() {
    let s = short("desk! a=pgvector/pgvector:pg16 b=postgis/postgis c=bitnami/postgresql d=harbor/ropes-postgres e=qdrant/qdrant f=mcr.microsoft.com/mssql/server g=harbor/postgres-tool h=harbor/server", "");
    let data: Vec<&str> = s.parts.iter().filter(|p| p.tile == Tile::Store).map(|p| p.name.as_str()).collect();
    assert_eq!(data, ["a", "b", "c", "d", "e", "f"]);
}

#[test]
fn a_shared_network_is_a_wait() {
    let text = "services:\n  desk:\n    image: harbor/desk\n    network_mode: service:bell\n  lamp:\n    image: harbor/lamp\n    network_mode: host\n  bell:\n    image: harbor/bell\n";
    assert_eq!(uses(&system(&[("compose.yaml", text)], "network")), ["desk > bell (waits) compose.yaml:4"]);
}

#[test]
fn an_address_inside_an_address() {
    let value = "s3://ropes?region=east&endpoint=http://bell:8333&style=true";
    assert_eq!(uses(&system(&[("compose.yaml", &desk(&format!("      STORE: {value}\n")))], "inside")).len(), 1);
}

#[test]
fn an_address_in_a_command() {
    for (at, (command, found)) in [
        ("command: run --rpc-host=bell:50051", true),
        ("command: [\"wait-for\", \"bell:5432\", \"--\", \"run\"]", true),
        ("entrypoint: run http://bell/ring", true),
        ("command: run bell", false),
        ("command: run /etc/bell/config.yml", false),
    ]
    .into_iter()
    .enumerate()
    {
        let text = format!("services:\n  desk:\n    image: harbor/desk\n    {command}\n{BELL}");
        let map = system(&[("compose.yaml", &text)], &format!("command-{at}"));
        let name = command.split(':').next().unwrap();
        let want: Vec<String> = found.then(|| format!("desk > bell {name} compose.yaml:4")).into_iter().collect();
        assert_eq!(uses(&map), want, "{command}");
    }
}

/// A service can be made from one of another file, which gives it all that it does not say itself.
#[test]
fn a_service_made_from_another_one() {
    let base = "services:\n  store:\n    image: postgres:16\n  work:\n    image: harbor/work\n    environment:\n      BELL_ADDR: bell:1\n      ROPE_ADDR: rope:1\n    depends_on: [store]\n  far:\n    extends: work\n    ports: [\"82:80\"]\n";
    let main = "services:\n  store:\n    extends: {file: parts/base.yml, service: store}\n  desk:\n    extends:\n      file: parts/base.yml\n      service: far\n    environment:\n      ROPE_ADDR: lamp:1\n  bell:\n    image: harbor/bell\n  rope:\n    image: harbor/rope\n  lamp:\n    image: harbor/lamp\n";
    let base_name = "parts/docker-compose.base.yml";
    let main = main.replace("parts/base.yml", base_name);
    let map = system(&[("docker-compose.hobby.yml", &main), (base_name, &format!("{base}  bell:\n    image: x\n  a:\n    image: x\n  b:\n    image: x\n  c:\n    image: x\n"))], "extends");
    let of = |text: &str| uses(&map).into_iter().filter(|u| u.starts_with(text)).collect::<Vec<_>>();
    assert!(of("desk").contains(&format!("desk > bell BELL_ADDR {base_name}:7")), "{:?}", of("desk"));
    assert!(of("desk").contains(&"desk > lamp ROPE_ADDR docker-compose.hobby.yml:9".to_string()));
    assert!(of("desk").contains(&format!("desk > store (waits) {base_name}:9")));
    assert_eq!(of("desk").len(), 3);
    let all = systems(&map.db).unwrap();
    let s = all.iter().find(|s| s.path == "docker-compose.hobby.yml").unwrap();
    let part = |name: &str| s.parts.iter().find(|p| p.name == name).unwrap();
    assert_eq!((part("store").tile.clone(), part("store").say.as_str()), (Tile::Store, "PostgreSQL"));
    assert_eq!((part("desk").port.as_deref(), part("desk").say.as_str()), (Some("82"), "image work"));
}

/// A file that others take their services from is a store of parts, and no system of its own.
#[test]
fn a_file_of_parts_comes_last() {
    let base = "services:\n  a:\n    image: x\n  b:\n    image: y\n  c:\n    image: z\n";
    let main = "services:\n  a:\n    extends: {file: compose.base.yml, service: a}\n  b:\n    extends: {file: compose.base.yml, service: b}\n";
    let map = system(&[("compose.base.yml", base), ("compose.hobby.yml", main)], "parts");
    let paths: Vec<String> = systems(&map.db).unwrap().into_iter().map(|s| s.path).collect();
    assert_eq!(paths, ["compose.hobby.yml", "compose.base.yml"]);
}

/// Two services made from each other must not stop anything.
#[test]
fn services_made_from_each_other() {
    let text = "services:\n  a:\n    extends: b\n  b:\n    extends: {service: a}\n  c:\n    extends: c\n  d:\n    extends: {file: far.yml, service: d}\n";
    assert!(uses(&system(&[("compose.yaml", text)], "ring")).is_empty());
}

/// A fresh clone has only the example of its settings.
#[test]
fn the_example_of_the_settings() {
    let compose = desk("      BELL_ADDR: ${WHERE}\n    env_file: desk/.env\n");
    let files = [("compose.yaml", compose.as_str()), (".env.example", "WHERE=bell:1\n"), ("desk/.env.example", "ROPE_ADDR=bell:2\n")];
    assert_eq!(uses(&system(&files, "example")), ["desk > bell BELL_ADDR compose.yaml:5", "desk > bell ROPE_ADDR desk/.env.example:1"]);
    // The real file comes first when it is there.
    let real = [files[0], files[1], files[2], (".env", "WHERE=other\n"), ("desk/.env", "X=1\n")];
    assert!(uses(&system(&real, "real")).is_empty());
}

/// One file of settings for all does not make a database use the other services.
#[test]
fn a_database_does_not_use_what_a_shared_file_names() {
    let compose = "services:\n  desk:\n    image: harbor/desk\n    env_file: .env\n  store:\n    image: postgres\n    env_file: .env\n    environment:\n      LAMP_ADDR: lamp:1\n  cache:\n    image: redis\n    env_file: .env\n  lamp:\n    image: harbor/lamp\n";
    let map = system(&[("compose.yaml", compose), (".env", "CACHE_HOST=cache\nSTORE_HOST=store\n")], "shared-data");
    let s = systems(&map.db).unwrap().remove(0);
    let pairs: Vec<String> = s.uses.iter().map(|u| format!("{}>{}", s.parts[u.from].name, s.parts[u.to].name)).collect();
    assert_eq!(pairs, ["desk>cache", "desk>store", "store>lamp"]);
}

/// The main file can name a service that only the override file has, and the override file can say
/// a setting anew.
#[test]
fn the_main_file_and_the_override_file_know_each_other() {
    let main = "services:\n  desk:\n    image: harbor/desk\n    environment:\n      LAMP_HOST: lamp\n      BELL_HOST: bell\n  bell:\n    image: harbor/bell\n";
    let over = "services:\n  desk:\n    environment:\n      BELL_HOST: far\n  lamp:\n    image: harbor/lamp\n";
    let map = system(&[("docker-compose.yml", main), ("docker-compose.override.yml", over)], "both");
    assert_eq!(uses(&map), ["desk > lamp LAMP_HOST docker-compose.yml:5"]);
}

/// The service that most others call and that keeps its data in several stores is the middle of the
/// system, and no helper at its side.
#[test]
fn the_middle_of_the_system_is_no_helper() {
    let mut text = "services:\n  door:\n    image: harbor/door\n    ports: [\"80:80\"]\n    depends_on: [core]\n  core:\n    image: harbor/core\n    depends_on: [store, cache]\n  store:\n    image: postgres\n  cache:\n    image: redis\n".to_string();
    for name in ["ash", "elm", "fir", "oak"] {
        text += &format!("  {name}:\n    image: harbor/{name}\n    depends_on: [core]\n");
    }
    let map = system(&[("compose.yaml", &text)], "middle");
    let s = systems(&map.db).unwrap().remove(0);
    let p = plan(&s, entrances(&s)[0]);
    let names = |all: &[usize]| all.iter().map(|i| s.parts[*i].name.clone()).collect::<Vec<_>>();
    assert_eq!((names(&p.main), names(&p.strip)), (vec!["door".to_string(), "core".to_string()], vec![]));
}

/// A small file with the usual name, deep in a folder, does not come before the real system. Of two
/// that are as large, the one that is less deep comes first.
#[test]
fn the_real_system_comes_first() {
    let of = |count: usize| (0..count).fold("services:\n".to_string(), |text, i| format!("{text}  s{i}:\n    image: harbor/s{i}\n"));
    let (large, small, middle) = (of(12), of(3), of(5));
    let files = [("tools/docker-compose.yml", small.as_str()), ("docker-compose.hobby.yml", large.as_str())];
    let paths = |files: &[(&str, &str)], name: &str| systems(&system(files, name).db).unwrap().into_iter().map(|s| s.path).collect::<Vec<_>>();
    assert_eq!(paths(&files, "large-first"), ["docker-compose.hobby.yml", "tools/docker-compose.yml"]);
    let files = [("a/b/c/compose.yaml", middle.as_str()), ("run/compose.yaml", middle.as_str()), ("run/compose.dev.yaml", large.as_str())];
    assert_eq!(paths(&files, "less-deep"), ["run/compose.yaml", "a/b/c/compose.yaml", "run/compose.dev.yaml"]);
}

/// The file of a gateway says where it sends people: nginx, in a file that the service sees.
#[test]
fn the_routes_of_a_mounted_file() {
    let compose = "services:\n  door:\n    image: nginx:1.27\n    volumes: [\"./door/nginx.conf:/etc/nginx/nginx.conf:ro\", \"./door/more:/etc/nginx/templates\"]\n    environment:\n      ROPE_PLACE: rope\n  desk:\n    image: harbor/desk\n  bell:\n    image: harbor/bell\n  rope:\n    image: harbor/rope\n  lamp:\n    image: harbor/lamp\n  deck:\n    image: harbor/deck\n";
    let conf = "http {\n  upstream deck {\n    server desk:9000 weight=2;\n  }\n  server {\n    listen 80;\n    server_name lamp;\n    # proxy_pass http://lamp;\n    add_header Access-Control-Allow-Origin http://lamp:3000;\n    location / { proxy_pass http://deck; }\n    location /ring { proxy_pass http://bell:7070/ring; }\n    location /far { proxy_pass http://lamp.example.com; }\n  }\n}\n";
    let more = "location /rope {\n  set $to http://${ROPE_PLACE}:80;\n  proxy_pass $to;\n}\n";
    let map = system(&[("compose.yaml", compose), ("door/nginx.conf", conf), ("door/more/rope.conf.template", more)], "nginx");
    // `deck` is the name of a set of servers here, and not the service of that name.
    assert_eq!(uses(&map), ["door > bell proxy_pass door/nginx.conf:11", "door > desk server door/nginx.conf:3", "door > rope set door/more/rope.conf.template:2"]);
}

/// Caddy, in a file that the Dockerfile copies into the image
#[test]
fn the_routes_of_a_copied_file() {
    let compose = "services:\n  door:\n    build: ./door\n  desk:\n    image: harbor/desk\n  bell:\n    image: harbor/bell\n  api:\n    image: harbor/api\n";
    let caddy = "{\n  email {$MAIL}\n}\n:80 {\n  @api path /api/*\n  reverse_proxy @api {$DESK_PLACE:desk}:8000\n  reverse_proxy /ring/* {\n    to bell:7070\n  }\n}\n";
    let map = system(&[("compose.yaml", compose), ("door/Dockerfile", "FROM caddy:2\nCOPY Caddyfile.prod /etc/caddy/Caddyfile\n"), ("door/Caddyfile.prod", caddy)], "caddy");
    assert_eq!(uses(&map), ["door > bell to door/Caddyfile.prod:8", "door > desk reverse_proxy door/Caddyfile.prod:6"]);
}

/// Envoy, Kong, HAProxy, Apache and Traefik's own files
#[test]
fn the_routes_of_other_gateways() {
    let run = |image: &str, name: &str, text: &str| {
        let compose = format!("services:\n  door:\n    image: {image}\n    volumes: [\"./conf:/etc/door\"]\n  desk:\n    image: harbor/desk\n  bell:\n    image: harbor/bell\n");
        uses(&system(&[("compose.yaml", &compose), (&format!("conf/{name}"), text)], &format!("other-{name}")))
    };
    let envoy = "resources:\n  - name: bell\n    load_assignment:\n      endpoints:\n        - lb_endpoints:\n            - endpoint:\n                address:\n                  socket_address:\n                    address: desk\n                    port_value: 80\n";
    assert_eq!(run("envoyproxy/envoy:v1", "cds.yaml", envoy), ["door > desk address conf/cds.yaml:9"]);
    let kong = "_format_version: '2.1'\nservices:\n  - name: bell\n    url: http://desk:9999/verify\n";
    assert_eq!(run("kong:3", "kong.yml", kong), ["door > desk url conf/kong.yml:4"]);
    let haproxy = "backend bell\n  server one desk:80 check\n";
    assert_eq!(run("haproxy:3", "haproxy.cfg", haproxy), ["door > desk server conf/haproxy.cfg:2"]);
    let apache = "ServerName bell\nProxyPass /desk http://desk:80/\nProxyPassReverse /desk http://bell:80/\n";
    assert_eq!(run("httpd:2.4", "door.conf", apache), ["door > desk ProxyPass conf/door.conf:2"]);
    let traefik = "http:\n  services:\n    bell:\n      loadBalancer:\n        servers:\n          - url: \"http://desk:80\"\n";
    assert_eq!(run("traefik:v3", "dynamic.yml", traefik), ["door > desk url conf/dynamic.yml:6"]);
}

/// A file with routes that no gateway gets says nothing, and is no file of the map.
#[test]
fn routes_without_a_gateway() {
    let compose = "services:\n  door:\n    image: harbor/door\n    volumes: [\"./nginx.conf:/data/nginx.conf\"]\n  desk:\n    image: harbor/desk\n";
    let conf = "server { location / { proxy_pass http://desk:80; } }\n";
    let map = system(&[("compose.yaml", compose), ("nginx.conf", conf), ("old/nginx.conf", conf)], "no-gateway");
    assert!(uses(&map).is_empty());
    let count: i64 = map.db.query_row("SELECT COUNT(*) FROM file WHERE path LIKE '%nginx.conf'", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
}

/// Traefik finds its routes in the labels of the services that it sends people to.
#[test]
fn the_routes_in_labels() {
    let services = "  desk:\n    image: harbor/desk\n    labels:\n      - traefik.enable=true\n      - traefik.http.routers.desk.rule=PathPrefix(`/`)\n  bell:\n    image: harbor/bell\n    labels:\n      traefik.tcp.routers.bell.rule: HostSNI(`*`)\n  rope:\n    image: harbor/rope\n    labels:\n      - traefik.enable=false\n      - traefik.http.routers.rope.rule=PathPrefix(`/rope`)\n  lamp:\n    image: harbor/lamp\n    labels: [\"traefik.docker.network=door\"]\n";
    let one = format!("services:\n{services}  door:\n    image: traefik:3.8\n    ports: [\"80:80\"]\n");
    let map = system(&[("compose.yaml", &one)], "labels");
    assert_eq!(uses(&map), ["door > bell traefik.tcp.routers.bell.rule compose.yaml:10", "door > desk traefik.http.routers.desk.rule compose.yaml:6"]);
    // Without Traefik here, or with two of them, nobody knows which one it is.
    assert!(uses(&system(&[("compose.yaml", &format!("services:\n{services}"))], "labels-none")).is_empty());
    assert!(uses(&system(&[("compose.yaml", &format!("{one}  gate:\n    image: traefik:3.8\n"))], "labels-two")).is_empty());
}

/// `!reset` takes away what a service has from the one that it is made from.
#[test]
fn what_a_service_takes_back() {
    let compose = "services:\n  door:\n    image: traefik:3.8\n  desk:\n    image: harbor/desk\n    ports: [\"81:80\"]\n    depends_on: [bell]\n    labels:\n      - traefik.http.routers.desk.entrypoints=web\n      - traefik.http.routers.desk.rule=Path(`/`)\n  bell:\n    image: harbor/bell\n  shade:\n    extends: desk\n    labels: !reset []\n    ports: !reset []\n    depends_on: !reset null\n";
    let map = system(&[("compose.yaml", compose)], "takes-back");
    assert_eq!(uses(&map), ["desk > bell (waits) compose.yaml:7", "door > desk traefik.http.routers.desk.rule compose.yaml:10"]);
    let s = systems(&map.db).unwrap().remove(0);
    let port = |name: &str| s.parts.iter().find(|p| p.name == name).unwrap().port.clone();
    assert_eq!((port("desk").as_deref(), port("shade")), (Some("81"), None));
}

/// Prints the plans of the folders or finished maps in `CODEMOZO_TRY`, with spaces between them, and
/// writes each as JSON into the folder `CODEMOZO_JSON`
// ---------- the drawing ----------

/// 40 parts with 90 uses, in no order that helps the drawing
fn crowd() -> System {
    let name = |n: usize| if n % 9 == 4 { format!("p{n}=redis") } else if n % 13 == 0 { format!("p{n}!") } else { format!("p{n}") };
    let parts: Vec<String> = (0..40).map(name).collect();
    let mut uses = std::collections::BTreeSet::new();
    let mut number = 1u32;
    while uses.len() < 90 {
        number = number.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let (a, b) = (number / 65_536 % 40, number / 4_194_304 % 40);
        if a % 9 != 4 && a != b {
            uses.insert(format!("p{a}>p{b}"));
        }
    }
    short(&parts.join(" "), &uses.into_iter().collect::<Vec<_>>().join(" "))
}

/// Systems of every size and shape, each with the plan from each of its entrances
fn drawings() -> &'static [(System, Plan, Picture)] {
    static ALL: std::sync::OnceLock<Vec<(System, Plan, Picture)>> = std::sync::OnceLock::new();
    ALL.get_or_init(make_drawings)
}

fn make_drawings() -> Vec<(System, Plan, Picture)> {
    let all = [
        short("a b", "a>b"),
        short("a b c", ""),
        short("tide-db=postgres ropes=redis", ""),
        short("a! b c d e f g h i j k log", "a>log b>log c>log d>log e>log a>b"),
        short("desk! a b c d e f g", "desk>a desk>b desk>c desk>d desk>e desk>f desk>g"),
        short("door! desk pay rope lamp bell far=redis lone", "door>desk desk>pay desk>rope pay>lamp pay>bell bell>far"),
        short("door! desk pay rope bell lamp=postgres admin! setup.", "door>desk desk>pay door>rope desk>rope pay>rope pay>lamp rope>lamp rope>bell admin>desk setup>lamp pay>door"),
        crowd(),
    ];
    let one = |s: System| {
        let starts = entrances(&s);
        starts.into_iter().map(move |start| (s.clone(), plan(&s, start), draw(&plan(&s, start)))).collect::<Vec<_>>()
    };
    all.into_iter().flat_map(one).collect()
}

fn overlap(a: &Place, b: &Place) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The boxes that no line may go through: the main path, the groups, and the strip
fn solid(plan: &Plan, picture: &Picture) -> Vec<(End, Place)> {
    picture.boxes.iter().filter(|(end, _)| matches!(end, End::Group(_)) || matches!(end, End::Part(p) if plan.main.contains(p))).copied().collect()
}

#[test]
fn every_part_that_is_shown_has_one_box() {
    for (s, plan, picture) in drawings() {
        let mut boxes: Vec<End> = picture.boxes.iter().map(|(end, _)| *end).collect();
        boxes.sort();
        let shown = plan.main.iter().chain(&plan.strip).chain(plan.groups.iter().flat_map(|g| &g.parts));
        let mut want: Vec<End> = shown.map(|p| End::Part(*p)).chain((0..plan.groups.len()).map(End::Group)).collect();
        want.sort();
        assert_eq!(boxes, want, "{} parts", s.parts.len());
        for (_, b) in &picture.boxes {
            assert!(b.x >= 0 && b.y >= 0 && b.x + b.w <= picture.width && b.y + b.h <= picture.height, "{b:?} is outside");
        }
        for (x, y) in picture.lines.iter().flat_map(|l| &l.points) {
            assert!((0..=picture.width).contains(x) && (0..=picture.height).contains(y), "a line goes outside");
        }
    }
}

#[test]
fn no_box_lies_on_another() {
    for (_, plan, picture) in drawings() {
        let mut solid: Vec<Place> = solid(plan, picture).into_iter().map(|(_, b)| b).collect();
        solid.extend(picture.strip);
        solid.push(picture.person);
        for (i, a) in solid.iter().enumerate() {
            assert!(solid[..i].iter().all(|b| !overlap(a, b)), "{a:?}");
        }
        let at = |end: End| picture.boxes.iter().find(|(e, _)| *e == end).unwrap().1;
        for (g, group) in plan.groups.iter().enumerate() {
            let frame = at(End::Group(g));
            let cards: Vec<Place> = group.parts.iter().map(|p| at(End::Part(*p))).collect();
            for (i, card) in cards.iter().enumerate() {
                assert!(card.x >= frame.x && card.y >= frame.y && card.x + card.w <= frame.x + frame.w && card.y + card.h <= frame.y + frame.h);
                assert!(cards[..i].iter().all(|b| !overlap(card, b)));
            }
        }
    }
}

#[test]
fn no_line_goes_through_a_box() {
    for (_, plan, picture) in drawings() {
        let mut solid: Vec<Place> = solid(plan, picture).into_iter().map(|(_, b)| b).collect();
        solid.extend(picture.strip);
        solid.push(picture.person);
        for line in &picture.lines {
            assert!(line.points.len() > 1);
            for (a, b) in line.points.iter().zip(&line.points[1..]) {
                assert!(a.0 == b.0 || a.1 == b.1, "a line is not straight: {a:?} {b:?}");
                let way = Place { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() };
                assert!(solid.iter().all(|s| !overlap(&way, s)), "{way:?} goes through a box");
            }
        }
    }
}

#[test]
fn a_line_begins_and_ends_at_its_boxes() {
    for (_, plan, picture) in drawings() {
        // A card in a group is reached at the edge of the group.
        let solid = solid(plan, picture);
        let frame = |end: End| match end {
            End::Part(p) if !plan.main.contains(&p) => End::Group(plan.groups.iter().position(|g| g.parts.contains(&p)).unwrap()),
            end => end,
        };
        let edge = |end: End, (x, y): (i32, i32)| {
            let b = solid.iter().find(|(e, _)| *e == frame(end)).unwrap().1;
            let (across, down) = (x == b.x || x == b.x + b.w, y == b.y || y == b.y + b.h);
            across && (b.y..=b.y + b.h).contains(&y) || down && (b.x..=b.x + b.w).contains(&x)
        };
        for line in &picture.lines {
            let (from, to) = match line.line {
                Some(l) => (plan.lines[l].from, plan.lines[l].to),
                None => continue,
            };
            assert!(edge(from, line.points[0]) && edge(to, line.points[line.points.len() - 1]), "{from:?} {to:?} {:?}", line.points);
        }
    }
}

#[test]
fn every_line_is_drawn_or_counted() {
    for (_, plan, picture) in drawings() {
        let drawn: std::collections::BTreeSet<usize> = picture.lines.iter().filter_map(|l| l.line).collect();
        assert_eq!(drawn.len() + picture.left_out, plan.lines.len());
        // The steps of the main path are always there.
        assert_eq!(picture.lines.iter().filter(|l| l.line.is_none()).count(), plan.main.len() - 1);
    }
}

/// The page says how many uses have no line, also those that the plan never gave one.
#[test]
fn a_use_without_a_line_is_counted() {
    // With more than ten uses, a part away from the main path gets one line.
    let s = short("a! b c d e f g h i", "a>b a>c b>d b>e d>e d>f d>g e>g e>h f>h g>h h>i f>i");
    let plan = plan(&s, 0);
    let picture = draw(&plan);
    let ends = |e: End| match e {
        End::Part(p) => vec![p],
        End::Group(g) => plan.groups[g].parts.clone(),
    };
    let mut drawn: std::collections::BTreeSet<(usize, usize)> = plan.main.windows(2).map(|w| (w[0], w[1])).collect();
    for line in picture.lines.iter().filter_map(|l| l.line) {
        let line = &plan.lines[line];
        drawn.extend(ends(line.from).into_iter().flat_map(|a| ends(line.to).into_iter().map(move |b| (a, b))));
    }
    let missing = s.uses.iter().filter(|u| !drawn.contains(&(u.from, u.to)) && !plan.busy.contains(&u.to) && !plan.strip.contains(&u.to)).count();
    assert!(missing > picture.left_out, "{missing}");
    assert_eq!(not_drawn(&s, &plan, &picture), missing);
}

/// A very large system is drawn too, with less care, and always in the same way.
#[test]
fn a_very_large_system_is_drawn_soon() {
    let names: Vec<String> = (0..200).map(|n| format!("p{n}")).collect();
    let uses: Vec<String> = (0..199).flat_map(|n| [format!("p{n}>p{}", n + 1), format!("p{n}>p{}", (n * 7 + 3) % 200)]).collect();
    let s = short(&names.join(" "), &uses.join(" "));
    let begin = std::time::Instant::now();
    let plan = plan(&s, 0);
    let (one, two) = (draw(&plan), draw(&plan));
    assert!(begin.elapsed().as_secs() < 60, "{:?}", begin.elapsed());
    assert_eq!(format!("{one:?}"), format!("{two:?}"));
    let few = draw_with(&plan, 1);
    assert_eq!(few.lines.iter().filter(|l| l.line.is_some()).count() + few.left_out, plan.lines.len());
}

#[test]
fn at_most_one_crossing_for_three_lines() {
    for (s, _, picture) in drawings() {
        assert!(crossings(picture) * 3 <= picture.lines.len(), "{} of {} lines in a system of {} parts", crossings(picture), picture.lines.len(), s.parts.len());
    }
}

/// Lines of two parts that lie on each other look like one line, which says something untrue.
#[test]
fn lines_of_two_parts_never_run_together() {
    for (_, plan, picture) in drawings() {
        let from = |line: &codemozo::architecture::Drawn, at: usize| line.line.map_or(format!("step {at}"), |l| format!("{:?}", plan.lines[l].from));
        let ways: Vec<(String, Place)> = picture.lines.iter().enumerate().flat_map(|(at, l)| {
            let name = from(l, at);
            l.points.iter().zip(&l.points[1..]).map(move |(a, b)| {
                (name.clone(), Place { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() })
            }).collect::<Vec<_>>()
        }).collect();
        for (i, (one, a)) in ways.iter().enumerate() {
            for (other, b) in ways[..i].iter().filter(|(other, _)| other != one && !other.starts_with("step") && !one.starts_with("step")) {
                let flat = a.h == 0 && b.h == 0 && a.y == b.y && a.x < b.x + b.w && b.x < a.x + a.w;
                let tall = a.w == 0 && b.w == 0 && a.x == b.x && a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(!flat && !tall, "{one} and {other} run together: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn the_same_plan_gives_the_same_picture() {
    let s = crowd();
    let plan = plan(&s, entrances(&s)[0]);
    assert_eq!(format!("{:?}", draw(&plan)), format!("{:?}", draw(&plan)));
}

/// A card in a group has its place for a line at the left and at the right, and more than one line can end there.
#[test]
fn a_card_can_have_many_lines() {
    let s = short("a! b=redis c=redis d! e! f! g", "a>g a>c d>c e>c g>c f>b");
    let plan = plan(&s, entrances(&s)[0]);
    let card = End::Part(s.parts.iter().position(|p| p.name == "c").unwrap());
    assert!(plan.lines.iter().filter(|l| l.to == card).count() > 2, "{:?}", plan.lines);
    assert_eq!(draw(&plan).left_out, 0);
}

/// With few uses there is room for all of them.
#[test]
fn a_small_system_shows_all_its_uses() {
    let s = short("vote! result! worker redis=redis db=postgres", "vote>redis worker>redis worker>db result>db vote>db");
    let plan = plan(&s, entrances(&s)[0]);
    for u in &s.uses {
        let holds = |e: &End, p: usize| match e {
            End::Part(q) => *q == p,
            End::Group(g) => plan.groups[*g].parts.contains(&p),
        };
        let step = plan.main.windows(2).any(|w| w == [u.from, u.to]);
        assert!(step || plan.lines.iter().any(|l| holds(&l.from, u.from) && holds(&l.to, u.to)), "{} > {}", s.parts[u.from].name, s.parts[u.to].name);
    }
    assert_eq!(draw(&plan).left_out, 0);
}

#[test]
#[ignore = "reads projects that are not part of this repository"]
fn plans() {
    for (at, folder) in std::env::var("CODEMOZO_TRY").unwrap().split_whitespace().enumerate() {
        let made = (!folder.ends_with(".db")).then(|| map_of(Path::new(folder), &format!("try-{at}")));
        let kept = made.is_none().then(|| store::open(Path::new(folder)).unwrap());
        for s in systems(made.as_ref().map(|m| &m.db).or(kept.as_ref()).unwrap()).unwrap().iter().take(3) {
            let (main, groups) = planned(s);
            let plan = plan(s, entrances(s)[0]);
            let begin = std::time::Instant::now();
            let picture = draw(&plan);
            println!("DRAWN {} {}: {}x{}, {} lines, {} left out, {} crossings, {} ms", s.repository, s.path, picture.width, picture.height, picture.lines.len(),
                picture.left_out, crossings(&picture), begin.elapsed().as_millis());
            println!("{} {}: {} services, {} parts, {} uses\n  main {main:?}\n  strip {:?}, lines {}", s.repository, s.path, s.services, s.parts.len(), s.uses.len(),
                plan.strip.iter().map(|p| &s.parts[*p].name).collect::<Vec<_>>(), plan.lines.len());
            for (title, parts) in groups {
                println!("  {title}: {parts:?}");
            }
            if let Ok(folder) = std::env::var("CODEMOZO_JSON") {
                let end = |e: &End| match e {
                    End::Part(p) => serde_json::json!(p),
                    End::Group(g) => serde_json::json!({ "group": g }),
                };
                let part = |p: &codemozo::architecture::Part| serde_json::json!({ "name": p.name, "say": p.say, "tile": format!("{:?}", p.tile), "port": p.port, "used_by": p.used_by, "members": p.members });
                let json = serde_json::json!({
                    "repository": s.repository, "path": s.path, "services": s.services,
                    "parts": s.parts.iter().map(part).collect::<Vec<_>>(),
                    "uses": s.uses.iter().map(|u| (u.from, u.to, u.in_code)).collect::<Vec<_>>(),
                    "main": plan.main, "strip": plan.strip,
                    "picture": {
                        "size": [picture.width, picture.height], "left_out": picture.left_out,
                        "boxes": picture.boxes.iter().map(|(e, b)| (end(e), [b.x, b.y, b.w, b.h])).collect::<Vec<_>>(),
                        "lines": picture.lines.iter().map(|l| (l.line, &l.points)).collect::<Vec<_>>(),
                    },
                    "groups": plan.groups.iter().map(|g| serde_json::json!({ "title": g.title, "look": format!("{:?}", g.look), "parts": g.parts, "more": g.more })).collect::<Vec<_>>(),
                    "lines": plan.lines.iter().map(|l| serde_json::json!({ "from": end(&l.from), "to": end(&l.to), "whole": l.whole, "in_code": l.in_code })).collect::<Vec<_>>(),
                });
                std::fs::write(Path::new(&folder).join(format!("{}-{}.json", s.repository, s.path.replace('/', "_"))), json.to_string()).unwrap();
            }
        }
    }
}
