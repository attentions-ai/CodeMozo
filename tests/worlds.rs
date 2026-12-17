//! Scores CodeZen against the invented repositories. See `tests/worlds/README.md`.

use codezen::ask::Answers;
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
    assert_eq!(count("symbol"), map.symbols.len());
    assert_eq!(count("proof"), map.links.iter().map(|l| l.proof.len()).sum::<usize>());
    std::fs::remove_file(&path).unwrap();
}
