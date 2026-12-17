//! Scores CodeZen against the invented repositories. See `tests/worlds/README.md`.

use codezen::ask::Answers;
use codezen::map::LinkKind;
use codezen::{link, score, store, world};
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
        let asked: Vec<(String, Vec<String>)> = map.questions.into_iter().map(|q| (q.name, q.choices)).collect();
        (links, asked)
    };
    let (before, asked) = web(&Answers::default());
    let choices = |name: &str| asked.iter().find(|(n, _)| n == name).map(|(_, choices)| choices.join(" "));
    assert_eq!(asked.len(), 5);
    assert_eq!(choices("papers_url").as_deref(), Some("document-store/document-desk"));
    assert_eq!(choices("customs_api_url").as_deref(), Some("document-store/document-desk/customs/check"));
    assert_eq!(choices("elevator_vendor_url").as_deref(), Some("cranes"));
    assert_eq!(choices("tides_url").as_deref(), Some(""));

    let (after, asked) = web(&Answers::load(&worlds.join("harbor.answers.toml")).unwrap());
    let new: Vec<_> = after.iter().filter(|l| !before.contains(l)).map(|(to, line, name)| (&**to, *line, &**name)).collect();
    let store = "document-store/app/main.py";
    assert_eq!(new, [(store, 35, "stamp"), (store, 40, "check_customs")]);
    let left: Vec<&str> = asked.iter().map(|(name, _)| &**name).collect();
    assert_eq!(left, ["crate_scales_url", "tides_url"]);
}

#[test]
fn every_link_has_proof_and_the_map_can_be_saved() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    assert!(map.links.iter().all(|l| l.proof.first().is_some_and(|s| s.line == l.line)));
    let path = std::env::temp_dir().join(format!("codezen-test-{}.db", std::process::id()));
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
    std::fs::remove_file(&path).unwrap();
}
