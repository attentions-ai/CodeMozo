//! The page must give the same answers as `codemozo breaks`, because it works them out by itself.

use codemozo::ask::Answers;
use codemozo::breaks::Graph;
use codemozo::map::LinkKind;
use codemozo::{link, store, view, world};
use rusqlite::Connection;
use std::path::Path;
use std::process::Command;

/// Takes the file of a map away when the test ends. Windows does not let go of a file that is open,
/// so this is kept after the open map and is dropped after it.
struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// An open map, and its file
struct Map {
    db: Connection,
    _file: Gone,
}

impl std::ops::Deref for Map {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.db
    }
}

fn harbor(test: &str) -> Map {
    map_of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor"), test)
}

/// The map of the repositories in a folder
fn map_of(folder: &Path, test: &str) -> Map {
    let folder = folder.to_path_buf();
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codemozo-view-{test}-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    let db = store::open(&path).unwrap();
    Map { db, _file: Gone(path) }
}

#[test]
fn the_page_is_one_file_that_needs_no_network() {
    let page = view::page(&harbor("page")).unwrap();
    assert!(page.contains("default-src 'none'"));
    assert!(!page.contains("{{"), "a part of the page was not filled in");
    for outside in ["src=\"http", "href=\"http", "@import", "fetch(", "XMLHttpRequest"] {
        assert!(!page.contains(outside), "{outside}");
    }
    // The map is inside a script. Nothing in it may end that script.
    assert!(packed(&page).bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)));
}

/// The data as the page holds it
fn packed(page: &str) -> &str {
    let start = page.find("id=\"data\">").unwrap();
    page[start + 10..].split("</script>").next().unwrap()
}

/// The page unpacks its data with its own code, in the way that a browser does.
#[test]
fn the_page_unpacks_the_whole_map() {
    let Some(engine) = engine().filter(|e| e.contains("node")) else {
        eprintln!("Node.js was not found, so the data was not unpacked. Install it to run this test");
        return;
    };
    let db = harbor("packed");
    let page = view::page(&db).unwrap();
    let data = view::data(&db).unwrap().to_string();
    assert!(packed(&page).len() * 3 < data.len(), "{} of {}", packed(&page).len(), data.len());
    let script = format!("{}\nunpack(\"{}\").then((data) => process.stdout.write(JSON.stringify(data)));", view::unpack_script(), packed(&page));
    let path = std::env::temp_dir().join(format!("codemozo-view-packed-{}.js", std::process::id()));
    std::fs::write(&path, script).unwrap();
    let out = Command::new(engine).arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(out.stdout == data.as_bytes(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn the_page_starts_with_the_question() {
    let page = view::page(&harbor("question")).unwrap();
    assert!(page.contains("What do you want to change?"));
    // The page writes names as text. Nothing in it builds HTML from text.
    for unsafe_way in ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write"] {
        assert!(!page.contains(unsafe_way), "{unsafe_way}");
    }
}

#[test]
fn the_page_holds_every_kind_of_link_and_of_symbol() {
    let data = view::data(&harbor("kinds")).unwrap();
    let texts = |part: &str| -> Vec<String> {
        data[part]["kind"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect()
    };
    let links = texts("links");
    for kind in LinkKind::ALL {
        assert!(links.iter().any(|k| k == kind.as_str()), "no link of the kind {}", kind.as_str());
    }
    let symbols = texts("symbols");
    for kind in ["table", "column", "setting", "service", "operation", "command", "package"] {
        assert!(symbols.iter().any(|k| k == kind), "no symbol of the kind {kind}");
    }
    // The other name of a symbol, as the table that a class is, and what each file was read as
    assert!(data["aliases"].as_array().is_some_and(|a| !a.is_empty()));
    assert!(data["fileKinds"].as_array().is_some_and(|k| k.iter().any(|k| k == "Docker Compose")));
    assert_eq!(data["files"]["kind"].as_array().map(Vec::len), data["files"]["path"].as_array().map(Vec::len));
}

/// The map of one small repository, `harbor-shop`, with these files
fn shop(files: &[(String, String)], test: &str) -> Map {
    let folder = std::env::temp_dir().join(format!("codemozo-view-{test}-{}", std::process::id()));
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

const COMPOSE: &str = "services:
  door:
    image: nginx
    ports: [\"80:80\"]
    volumes: [\"./door.conf:/etc/nginx/nginx.conf\"]
  desk:
    build: ./desk
    environment:
      BELL_ADDR: bell:7070
      TIDE_DB: tide-db:5432
  bell:
    image: harbor/bell
    command: ring --to rope:9000
    depends_on: [tide-db]
  rope:
    image: harbor/rope
  tide-db:
    image: postgres:16
  lamp:
    image: harbor/lamp
    ports: [\"81:81\"]
    depends_on: [bell]
";

fn harbor_shop(test: &str) -> Map {
    let files = [
        ("compose.yaml", COMPOSE),
        ("door.conf", "http {\n  server {\n    location / {\n      proxy_pass http://desk:8000;\n    }\n  }\n}\n"),
        ("desk/Dockerfile", "FROM python:3.12\nCOPY app.py .\nCMD [\"python\", \"app.py\"]\n"),
        ("desk/app.py", "import os\n\nBELL = os.environ[\"BELL_ADDR\"]\n"),
    ];
    shop(&files.map(|(p, t)| (p.to_string(), t.to_string())), test)
}

#[test]
fn the_page_holds_how_a_system_is_built() {
    let data = view::data(&harbor_shop("system")).unwrap();
    assert_eq!(data["architecture"]["count"], 1);
    let system = &data["architecture"]["systems"][0];
    assert_eq!(data["files"]["path"][system["file"].as_u64().unwrap() as usize], "compose.yaml");
    let names: Vec<&str> = system["parts"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["bell", "desk", "door", "lamp", "rope", "tide-db"]);
    // One picture for each part that people can open, the best one first
    let pictures = system["pictures"].as_array().unwrap();
    assert_eq!(pictures.iter().map(|p| names[p["main"][0].as_u64().unwrap() as usize]).collect::<Vec<_>>(), ["door", "lamp"]);
    for picture in pictures {
        assert!(picture["width"].as_i64().unwrap() > 100 && picture["leftOut"] == 0);
        assert!(picture["boxes"].as_array().unwrap().len() >= names.len());
        assert!(!picture["lines"].as_array().unwrap().is_empty());
    }
}

#[test]
fn a_map_without_a_compose_file_has_no_architecture() {
    let data = view::data(&shop(&[("desk.py".into(), "def ring():\n    return 1\n".into())], "none")).unwrap();
    assert_eq!(data["architecture"]["count"], 0);
    assert!(data["architecture"]["systems"].as_array().unwrap().is_empty());
}

#[test]
fn at_most_20_compose_files_are_in_the_page() {
    let files: Vec<(String, String)> = (0..30).map(|n| (format!("dock-{n}/compose.yaml"), COMPOSE.to_string())).collect();
    let data = view::data(&shop(&files, "thirty")).unwrap();
    assert_eq!(data["architecture"]["count"], 30);
    assert_eq!(data["architecture"]["systems"].as_array().unwrap().len(), 20);
}

/// What the page says about each use, the address of the tab, and the file that Save as picture writes
#[test]
fn the_architecture_tab_says_what_proves_each_use() {
    let Some(engine) = engine() else {
        eprintln!("No JavaScript engine was found, so the page was not tried. Install Node.js to run this test");
        return;
    };
    let script = format!(
        "{}\n{}\nconst data = {};\n{}",
        view::graph_script(),
        view::architecture_script(),
        view::data(&harbor_shop("sentences")).unwrap(),
        include_str!("architecture.js")
    );
    let path = std::env::temp_dir().join(format!("codemozo-view-architecture-{}.js", std::process::id()));
    std::fs::write(&path, script).unwrap();
    let out = Command::new(engine).arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    for want in [
        "door > desk: `door` sends requests to `desk`, by `proxy_pass` in door.conf:4",
        "desk > bell: `desk` reads `BELL_ADDR` in desk/app.py:3, and its address is in compose.yaml:9",
        "desk > tide-db: the settings of `desk` name `tide-db` in `TIDE_DB`, compose.yaml:10",
        "bell > rope: the `command` of `bell` names `rope`, compose.yaml:13",
        "bell > tide-db: `bell` waits for `tide-db`, compose.yaml:14",
        "all done",
    ] {
        assert!(said.lines().any(|l| l == want), "{want}\n--- said:\n{said}");
    }
    assert!(!said.contains("WRONG"), "{said}");
}

/// A name comes from code that was read, so it can hold anything. It must stay text.
#[cfg(unix)]
#[test]
fn a_name_with_html_in_it_stays_text() {
    let folder = std::env::temp_dir().join(format!("codemozo-view-names-{}", std::process::id()));
    let name = "rope-<img src=x onerror=alert(1)>";
    std::fs::create_dir_all(folder.join(name)).unwrap();
    std::fs::write(folder.join(name).join("knot.py"), "def tie():\n    return 1\n").unwrap();
    let db = map_of(&folder, "names");
    std::fs::remove_dir_all(&folder).unwrap();
    let page = view::page(&db).unwrap();
    assert!(!page.contains("<img"), "a name was written as HTML");
    assert_eq!(view::data(&db).unwrap()["repos"][0], name);
}

/// A JavaScript engine: the one in `CODEMOZO_JS`, Node.js, or the one that comes with macOS
fn engine() -> Option<String> {
    let mac = "/System/Library/Frameworks/JavaScriptCore.framework/Versions/Current/Helpers/jsc";
    let runs = |name: &String| Path::new(name).is_file() || Command::new(name).arg("--version").output().is_ok();
    std::env::var("CODEMOZO_JS").ok().into_iter().chain(["node".to_string(), mac.to_string()]).find(runs)
}

#[test]
fn the_page_gives_the_same_answers() {
    let Some(engine) = engine() else {
        eprintln!("No JavaScript engine was found, so the page was not compared. Install Node.js to run this test");
        return;
    };
    let db = harbor("answers");
    let graph = Graph::load(&db).unwrap();
    let answers: Vec<_> = (0..graph.count()).map(|s| graph.breaks(&db, s).unwrap()).collect();
    let kinds: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
    let script = format!(
        "{}\nconst data = {};\nconst answers = {};\nconst linkKinds = {};\n{}",
        view::graph_script(),
        view::data(&db).unwrap(),
        serde_json::to_string(&answers).unwrap(),
        serde_json::to_string(&kinds).unwrap(),
        include_str!("view.js")
    );
    let path = std::env::temp_dir().join(format!("codemozo-view-{}.js", std::process::id()));
    std::fs::write(&path, script).unwrap();
    let out = Command::new(engine).arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(said.contains(&format!("compared {}, different 0", graph.count())), "{said}");
    // Cargo calls the berths service through a client in the shared package.
    assert!(said.contains("cargo>berths web through"), "{said}");
    // The numbers at the top of an answer are the ones that `codemozo breaks` prints.
    assert!(said.contains("wrong totals 0"), "{said}");
    // Every kind of link has a family, and every family joins two repositories somewhere.
    assert!(said.contains("kinds without a family: none"), "{said}");
    assert!(said.contains("families between repositories: code contract data package queue runs setting web"), "{said}");
    for pair in ["tow-desk>tow-app queue", "harbor-deploy>lantern-app runs", "latch-app>latch-kit package", "bell-go>bell-proto code contract"] {
        assert!(said.contains(pair), "{pair}: {said}");
    }
    // A file with nothing in it has no page. A file that is not code has one, and so has each thing in it.
    assert!(said.contains("empty file: 0"), "{said}");
    assert!(said.contains("file that is not code: file|front-door|docker-compose.yml"), "{said}");
    for found in [
        "setting TIDE_NAME: anchor-app|.env|TIDE_NAME",
        "operation GET /berth/free: berths|openapi.yaml|GET /berth/free",
        "package latch-kit 1.4: latch-kit|pyproject.toml|latch-kit 1.4.0",
        "repository latch-kit: repo|latch-kit",
        "table fog_signal: buoy-core|src/main/java/harbor/buoy/FogSignal.java|FogSignal",
    ] {
        assert!(said.contains(found), "{found}: {said}");
    }
    assert!(said.contains("search: berths|app/service/berth_service.py|BerthService.get"), "{said}");
}

/// `codemozo view --page` takes any path, and a page of somebody else may be there.
#[test]
fn a_page_of_somebody_else_is_never_replaced() {
    let map = harbor("replaced");
    let folder = std::env::temp_dir().join(format!("codemozo-view-replaced-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let page = folder.join("page.html");
    let view = || Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("view").arg("--map").arg(&map._file.0).arg("--page").arg(&page).output().unwrap();
    std::fs::write(&page, "<title>CodeMozo</title> and what I think of it").unwrap();
    let out = view();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!out.status.success() && said.contains("page.html is there and CodeMozo did not make it"), "{said}");
    assert!(std::fs::read_to_string(&page).unwrap().ends_with("what I think of it"));
    std::fs::remove_file(&page).unwrap();
    // Its own page is written again, as often as somebody asks.
    assert!(view().status.success() && view().status.success());
    std::fs::remove_dir_all(&folder).unwrap();
}
