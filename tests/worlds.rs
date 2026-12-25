//! Scores CodeMozo against the invented repositories. See `tests/worlds/README.md`.

use codemozo::ask::Answers;
use codemozo::map::LinkKind;
use codemozo::{link, score, store, tables, world};
use std::path::Path;

#[test]
fn every_link_is_found_and_none_is_wrong() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let answers = score::read_marks(&folder).unwrap();
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let score = score::score(&map, &answers);
    score.print(100);
    assert!(score.total(false).right > 150 && score.total(true).right > 30, "the answers were not read");
    assert_eq!((score.missed.len(), score.wrong.len(), score.missed_unresolved.len()), (0, 0, 0));
}

/// `tests/worlds/harbor.answers.toml` is what a user could answer.
#[test]
fn an_answer_about_an_address_makes_the_link() {
    let worlds = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds");
    let world = world::load(&[worlds.join("harbor")], "").unwrap();
    let web = |answers: &Answers| {
        let map = link::link(&world, answers).unwrap();
        let links: Vec<(String, u32, String)> = map
            .links
            .iter()
            .filter(|l| l.kind == LinkKind::Web && score::place(&map, l.from).ends_with("/web_calls.py"))
            .map(|l| (score::place(&map, l.to), l.line, map.symbols[l.to].qual.clone()))
            .collect();
        let asked: Vec<(String, Vec<String>)> =
            map.questions.into_iter().filter(|q| q.name != tables::DATABASE).map(|q| (q.name, q.choices)).collect();
        (links, asked)
    };
    let (before, asked) = web(&Answers::default());
    let choices = |name: &str| asked.iter().find(|(n, _)| n == name).map(|(_, choices)| choices.join(" "));
    assert_eq!(asked.len(), 10);
    assert_eq!(choices("page_address").as_deref(), Some("manifest-api"));
    assert_eq!(choices("papers_url").as_deref(), Some("document-store/document-desk"));
    assert_eq!(choices("customs_api_url").as_deref(), Some("document-store/document-desk/customs/check"));
    assert_eq!(choices("elevator_vendor_url").as_deref(), Some("cranes"));
    assert_eq!(choices("tides_url").as_deref(), Some(""));
    assert_eq!(choices("localhost:8040").as_deref(), Some("document-store"));
    // A setting says that `beacon_url` is the signals' service, so there is nothing to ask about it.
    assert_eq!(choices("beacon_url"), None);

    let (after, asked) = web(&Answers::load(&worlds.join("harbor.answers.toml")).unwrap());
    let new: Vec<_> = after.iter().filter(|l| !before.contains(l)).map(|(to, line, name)| (&**to, *line, &**name)).collect();
    let store = "document-store/app/main.py";
    assert_eq!(new, [(store, 35, "stamp"), (store, 40, "check_customs"), (store, 45, "measure")]);
    let left: Vec<&str> = asked.iter().map(|(name, _)| &**name).collect();
    assert_eq!(left, ["crate_scales_url", "YARD_URL", "SLIPWAY_API_URL", "tides_url", "VITE_SIGNAL_API_URL"]);
}

/// A path alone, in the code of a web page, goes to the address of the page. Once that is known, the
/// calls are links, and the fields of what the route answers are paired with those the page reads.
#[test]
fn an_answer_about_the_address_of_a_page_makes_the_links_and_pairs_the_fields() {
    let worlds = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds");
    let world = world::load(&[worlds.join("harbor")], "").unwrap();
    let holds = |answers: &Answers| {
        let map = link::link(&world, answers).unwrap();
        let mut links: Vec<String> = map
            .links
            .iter()
            .filter(|l| score::place(&map, l.from).starts_with("deck-ui/") && map.symbols[l.to].qual.to_lowercase().contains("hold"))
            .filter(|l| score::place(&map, l.to).starts_with("manifest-api/"))
            .map(|l| format!("{} {}:{} {}", l.kind.as_str(), score::place(&map, l.from), l.line, map.symbols[l.to].qual))
            .collect();
        links.sort();
        let asked = map.questions.iter().any(|q| q.name == codemozo::link::PAGE_ADDRESS);
        (links, asked)
    };
    assert_eq!(holds(&Answers::default()), (Vec::new(), true));
    let (links, asked) = holds(&Answers::load(&worlds.join("harbor.answers.toml")).unwrap());
    assert_eq!(links, [
        "field deck-ui/src/api/manifests.ts:19 HoldOut.hold_id",
        "web deck-ui/src/api/manifests.ts:33 read_hold",
        "web deck-ui/src/api/manifests.ts:41 read_hold",
        "web deck-ui/src/app/hold.service.ts:8 read_hold"
    ]);
    assert!(!asked);
}

/// The same answers file says whose tables the SQL of a repository uses.
#[test]
fn an_answer_about_a_database_makes_the_links() {
    let worlds = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds");
    let world = world::load(&[worlds.join("harbor")], "").unwrap();
    let tables = |answers: &Answers| {
        let map = link::link(&world, answers).unwrap();
        let mut links: Vec<(String, u32, String)> = map
            .links
            .iter()
            .filter(|l| l.kind == LinkKind::Table && score::place(&map, l.from).ends_with("/raw_queries.py"))
            .map(|l| (score::place(&map, l.to), l.line, map.symbols[l.to].qual.clone()))
            .collect();
        links.sort();
        let asked: Vec<(String, String)> = map
            .questions
            .iter()
            .filter(|q| q.name == tables::DATABASE)
            .map(|q| (map.repos[q.repo].clone(), q.choices.join(" ")))
            .collect();
        (links, asked)
    };
    let asked = |all: &[(&str, &str)]| all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    let (before, questions) = tables(&Answers::default());
    assert!(before.is_empty());
    // The repository that defines the most of the tables comes first.
    assert_eq!(questions, asked(&[("berths", "dockyard-db cranes"), ("night-jobs", "cranes dockyard-db")]));

    let (after, questions) = tables(&Answers::load(&worlds.join("harbor.answers.toml")).unwrap());
    let migration = "dockyard-db/alembic/versions/0001_berths.py";
    let found: Vec<_> = after.iter().map(|(to, line, name)| (&**to, *line, &**name)).collect();
    assert_eq!(found, [(migration, 7, "bookings"), (migration, 12, "berths"), (migration, 12, "bookings"), ("dockyard-db/sql/views.sql", 6, "free_berths")]);
    assert_eq!(questions, asked(&[("night-jobs", "cranes dockyard-db")]));
}

/// A tool writes the contract of a large service, which can be larger than any file that people write.
#[test]
fn a_large_contract_is_read() {
    let folder = std::env::temp_dir().join(format!("codemozo-large-contract-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("lamp-store")).unwrap();
    let words = "Each lamp of the harbor. ".repeat(60_000);
    let contract = format!(
        r#"{{"openapi": "3.0.0", "info": {{"title": "Lamps", "version": "1", "description": "{words}"}},
        "paths": {{"/lamps/{{lampId}}": {{"get": {{"operationId": "readLamp"}}}}}}}}"#
    );
    assert!(contract.len() > 1 << 20);
    std::fs::write(folder.join("lamp-store/openapi.json"), contract).unwrap();
    let map = link::link(&world::load(std::slice::from_ref(&folder), "").unwrap(), &Answers::default()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let operations: Vec<&str> = map.symbols.iter().map(|s| s.qual.as_str()).filter(|q| q.starts_with("GET ")).collect();
    assert_eq!(operations, ["GET /lamps/{lampId}"]);
}

#[test]
fn every_link_has_proof_and_the_map_can_be_saved() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    assert!(map.links.iter().all(|l| l.proof.first().is_some_and(|s| s.line == l.line)));
    let path = std::env::temp_dir().join(format!("codemozo-test-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    store::save(&map, &path).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let count = |table: &str| -> usize {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap() as usize
    };
    assert_eq!(count("link"), map.links.len());
    // Go: a part of a type that only holds methods is kept as the type itself.
    assert_eq!(count("symbol"), map.symbols.iter().filter(|s| s.part_of.is_none()).count());
    assert_eq!(count("proof"), map.links.iter().map(|l| l.proof.len()).sum::<usize>());
    // Windows does not let go of a file that is open.
    drop(db);
    std::fs::remove_file(&path).unwrap();
}

/// A map says the same each time the same code is read: the links, how sure each is, and its proof.
#[test]
fn the_same_code_gives_the_same_map() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor/davit-kit");
    let read = || {
        let map = link::link(&world::load(&[folder.clone()], "").unwrap(), &Answers::default()).unwrap();
        let links: Vec<String> = map.links.iter().map(|l| format!("{l:?}")).collect();
        let unresolved: Vec<String> = map.unresolved.iter().map(|u| format!("{u:?}")).collect();
        (links, unresolved)
    };
    let first = read();
    assert!(first.0.len() > 20, "the code was not read");
    for _ in 0..12 {
        let again = read();
        let changed: Vec<_> = first.0.iter().zip(&again.0).filter(|(a, b)| a != b).collect();
        assert!(changed.is_empty() && again == first, "a link changed: {changed:?}");
    }
}

#[test]
fn the_map_says_which_file_asks_for_which_version_of_a_package() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let place = |s: usize| {
        let symbol = &map.symbols[s];
        format!("{}:{}::{}", map.repos[map.files[symbol.file].repo], map.files[symbol.file].path, symbol.qual)
    };
    let mut asked: Vec<String> = map
        .links
        .iter()
        .filter(|l| l.kind == codemozo::map::LinkKind::Package)
        .map(|l| {
            assert_eq!(l.proof.len(), 2, "{}", place(l.from));
            format!("{}{} -> {}", if l.likely { "likely " } else { "" }, place(l.from), place(l.to))
        })
        .collect();
    asked.sort();
    let kit = "latch-kit:pyproject.toml::latch-kit 1.4.0";
    let pier = "pier-kit:package.json::@harbor/pier-kit 1.0.0";
    assert_eq!(
        asked,
        [
            // The kit is 1.4.0, which `>=1.2` and `^1.4` ask for.
            format!("latch-app:pyproject.toml::latch-kit >=1.2 -> {kit}"),
            format!("latch-spare:pyproject.toml::latch-kit ^1.4 -> {kit}"),
            format!("latch-ui:package-lock.json::@harbor/pier-kit 1.0.0 -> {pier}"),
            // A private package is meant by its own repository, which takes it from the workspace.
            "latch-ui:package.json::@harbor/hinge workspace:* -> latch-ui:packages/hinge/package.json::@harbor/hinge 0.1.0".to_string(),
            format!("latch-ui:package.json::@harbor/pier-kit ^1.0.0 -> {pier}"),
            // These ask for an older kit than the one at hand: only the name says it is this package.
            format!("likely latch-app:pyproject.toml::Latch_Kit ==1.3.0 -> {kit}"),
            format!("likely latch-app:requirements.txt::latch-kit ==1.2.0 -> {kit}"),
            format!("likely latch-app:uv.lock::latch-kit 1.2.0 -> {kit}"),
            format!("pier-web:package.json::@harbor/pier-kit 1.0.0 -> {pier}"),
        ]
    );
    // A private sample named after a package is not that package: nothing asks for it.
    assert!(!asked.iter().any(|link| link.contains("@harbor/bolt") || link.contains("left-pad")), "{asked:?}");
    // Two manifests name `latch-twin`, so the line that asks for it is reported, with both.
    let twins: Vec<_> = map.unresolved.iter().filter(|u| u.why == "more than one manifest names this package").collect();
    assert_eq!(twins.len(), 1);
    assert_eq!((place(twins[0].from), twins[0].line, twins[0].maybe.len()), ("latch-app:requirements.txt::latch-twin ==0.1.0".to_string(), 5, 2));
    // A package that no manifest of the code names is not kept.
    assert!(!map.symbols.iter().any(|s| s.qual.starts_with("requests") || s.qual.starts_with("left-pad")));
}

/// A job or a message that another repository handles is found by its name alone, so the link is
/// only likely and its proof says so. One that the same repository handles is certain. A name that
/// the code does not say is reported with the reason.
#[test]
fn a_queue_link_to_another_repository_is_only_likely() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let repo = |s: usize| map.repos[map.files[map.symbols[s].file].repo].as_str();
    let queued: Vec<_> = map.links.iter().filter(|l| l.kind == LinkKind::Queue).collect();
    assert!(queued.len() >= 18, "the queue links were not made: {}", queued.len());
    for l in &queued {
        let elsewhere = repo(l.from) != repo(l.to);
        assert_eq!(l.likely, elsewhere, "{} line {}", score::place(&map, l.from), l.line);
        let says_why = l.proof.iter().any(|s| s.what.contains("nothing says that both use one broker"));
        assert_eq!(says_why, elsewhere, "{} line {}", score::place(&map, l.from), l.line);
        assert!(l.proof.len() >= 2, "a queue link needs the use and what makes the handler one");
    }
    let why = |file: &str, line: u32| {
        let found = map.unresolved.iter().find(|u| score::place(&map, u.from) == file && u.line == line);
        found.map(|u| u.why.clone()).unwrap_or_default()
    };
    assert_eq!(why("tow-app/tow/orders.py", 31), "the name is made when the code runs");
    assert_eq!(why("tow-desk/desk/calls.py", 13), "more than one task has this name");
    let sender = "gong-app/src/main/java/harbor/gong/GongSender.java";
    assert_eq!(why(sender, 20), "the name is made when the code runs");
    assert!(why(sender, 39).contains("goes through an exchange"));
    assert!(why(sender, 37).contains("the call gives no name"));
    assert_eq!(why("rig-app/app/models/yard.rb", 16), "the class of the job is chosen when the code runs");
    assert!(why("gong-app/src/main/java/harbor/gong/GongListener.java", 16).contains("a setting gives the name"));
}
