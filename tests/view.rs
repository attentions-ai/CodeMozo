//! The page must give the same answers as `codezen breaks`, because it works them out by itself.

use codezen::ask::Answers;
use codezen::breaks::Graph;
use codezen::{link, store, view, world};
use rusqlite::Connection;
use std::path::Path;
use std::process::Command;

fn harbor(test: &str) -> Connection {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codezen-view-{test}-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    let db = store::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    db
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
    let start = page.find("id=\"data\">").unwrap();
    let data = page[start..].split("</script>").next().unwrap();
    assert!(!data[10..].contains('<'));
    assert!(serde_json::from_str::<serde_json::Value>(&data[10..]).is_ok());
}

/// A JavaScript engine: the one in `CODEZEN_JS`, Node.js, or the one that comes with macOS
fn engine() -> Option<String> {
    let mac = "/System/Library/Frameworks/JavaScriptCore.framework/Versions/Current/Helpers/jsc";
    let runs = |name: &String| Path::new(name).is_file() || Command::new(name).arg("--version").output().is_ok();
    std::env::var("CODEZEN_JS").ok().into_iter().chain(["node".to_string(), mac.to_string()]).find(runs)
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
    let script = format!(
        "{}\nconst data = {};\nconst answers = {};\n{}",
        view::graph_script(),
        view::data(&db).unwrap(),
        serde_json::to_string(&answers).unwrap(),
        include_str!("view.js")
    );
    let path = std::env::temp_dir().join(format!("codezen-view-{}.js", std::process::id()));
    std::fs::write(&path, script).unwrap();
    let out = Command::new(engine).arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(said.contains(&format!("compared {}, different 0", graph.count())), "{said}");
    // Cargo calls the berths service through a client in the shared package.
    assert!(said.contains("cargo berths false true true"), "{said}");
    assert!(said.contains("not code: 0"), "{said}");
    assert!(said.contains("search: berths|app/service/berth_service.py|BerthService.get"), "{said}");
}
