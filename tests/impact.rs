//! What breaks by the kind of change, in the invented harbor. A new name breaks every use, a new
//! parameter breaks the callers, a new path breaks the web calls, and a change inside breaks
//! nothing. What the map cannot tell is not proven.

use codemozo::ask::Answers;
use codemozo::breaks::{Breaks, Change, Graph, Show};
use codemozo::{link, store, world};
use rusqlite::Connection;
use std::collections::BTreeSet;
use std::path::Path;

/// Takes the file of a map away when the test ends. Windows does not let go of a file that is open,
/// so this is kept after the open map and is dropped after it.
struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Harbor {
    db: Connection,
    graph: Graph,
    _file: Gone,
}

fn harbor(test: &str) -> Harbor {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codemozo-impact-{test}-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    let db = store::open(&path).unwrap();
    let graph = Graph::load(&db).unwrap();
    Harbor { db, graph, _file: Gone(path) }
}

impl Harbor {
    fn by(&self, name: &str, change: Change) -> Breaks {
        let found = self.graph.find(name);
        assert_eq!(found.len(), 1, "{name}");
        self.graph.breaks_by(&self.db, found[0], Some(change)).unwrap()
    }
}

fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|s| s.to_string()).collect()
}

/// `repository name how line`
fn breaks(answer: &Breaks) -> BTreeSet<String> {
    answer.direct.iter().map(|d| format!("{} {} {} {}", d.hop.at.repository, d.hop.at.name, d.hop.how, d.hop.at.line)).collect()
}

/// `repository name how line`, with `~` after it when the use may behave differently
fn spared(answer: &Breaks) -> BTreeSet<String> {
    let differs = |d: bool| if d { " ~" } else { "" };
    answer.spared.iter().map(|s| format!("{} {} {} {}{}", s.hop.at.repository, s.hop.at.name, s.hop.how, s.hop.at.line, differs(s.differs))).collect()
}

/// `repository name line`
fn not_proven(answer: &Breaks) -> BTreeSet<String> {
    answer.not_proven.iter().map(|n| format!("{} {} {}", n.at.repository, n.at.name, n.at.line)).collect()
}

const IMPORTS: [&str; 2] = ["bollard-app  import 1", "bollard-kit  import 1"];
const CALLS: [&str; 2] = ["bollard-app tie call 5", "bollard-kit test_splice call 5"];

#[test]
fn a_new_name_breaks_every_use() {
    let harbor = harbor("name");
    for change in [Change::Rename, Change::Remove] {
        let answer = harbor.by("splice", change);
        let all: Vec<&str> = IMPORTS.iter().chain(&CALLS).copied().chain(["bollard-app plan ref 10"]).collect();
        assert_eq!(breaks(&answer), set(&all));
        assert!(answer.spared.is_empty() && answer.not_proven.is_empty());
    }
}

#[test]
fn a_new_parameter_breaks_the_callers_and_not_the_code_that_only_names_it() {
    let harbor = harbor("parameter");
    let answer = harbor.by("splice", Change::Parameters);
    assert_eq!(breaks(&answer), set(&CALLS));
    assert_eq!(spared(&answer), set(&IMPORTS));
    // The yard passes the function on. Whoever calls it there is not known.
    assert_eq!(not_proven(&answer), set(&["bollard-app plan 10"]));
    assert!(answer.not_proven[0].reason.starts_with("passes it on"));
    let text = answer.text(Show::default());
    assert!(text.contains("the change: new or changed parameters"), "{text}");
    assert!(text.contains("\nBREAKS: every caller must pass the parameters as they are now\n  1 use in 1 repository\n"), "{text}");
    assert!(text.contains("\nKEEPS WORKING: names it and does not call it\n  1 use in 1 repository\n"), "{text}");
    assert!(text.contains("\nNOT PROVEN"), "{text}");
}

#[test]
fn a_new_parameter_of_a_parent_method_does_not_prove_what_the_child_does() {
    let harbor = harbor("parent");
    let answer = harbor.by("Bollard.hold", Change::Parameters);
    assert_eq!(breaks(&answer), set(&["bollard-app moor call 14"]));
    assert_eq!(not_proven(&answer), set(&["bollard-kit IronBollard.hold 19"]));
    // A new name for the method of the child leaves the call to the parent as it is.
    let answer = harbor.by("IronBollard.hold", Change::Rename);
    assert!(answer.direct.is_empty());
    assert_eq!(spared(&answer), set(&["bollard-app moor call 14 ~"]));
    // The parameters of a class are those of its constructor: the code that only names the class stays.
    let answer = harbor.by("bollard-kit/bollard_kit/ropes.py::Bollard", Change::Parameters);
    assert!(answer.direct.is_empty());
    assert_eq!(spared(&answer), set(&["bollard-app  import 1", "bollard-app moor ref 13"]));
    assert_eq!(not_proven(&answer), set(&["bollard-kit IronBollard 18"]));
}

#[test]
fn what_a_function_gives_back_is_read_by_its_callers_but_which_part_is_not_proven() {
    let harbor = harbor("returns");
    let answer = harbor.by("splice", Change::Returns);
    assert!(answer.direct.is_empty());
    assert_eq!(spared(&answer), set(&IMPORTS));
    assert_eq!(not_proven(&answer), set(&["bollard-app tie 5", "bollard-app plan 10", "bollard-kit test_splice 5"]));
    assert!(answer.text(Show::default()).contains("\nBREAKS: nothing is proven"));
    // The field of what a route answers: only the page that reads that field breaks.
    let answer = harbor.by("ManifestOut.status", Change::Returns);
    assert_eq!(breaks(&answer), set(&["deck-ui Manifest.status field 12"]));
    // A column: only the SQL that reads or writes it.
    let answer = harbor.by("sailors.berth", Change::Remove);
    assert_eq!(breaks(&answer), set(&["night-jobs  column 8", "night-jobs move column 16", "night-jobs sign_on column 20"]));
}

#[test]
fn a_new_path_breaks_the_web_calls_and_not_the_code_that_calls_the_function() {
    let harbor = harbor("route");
    let answer = harbor.by("read_post", Change::Route);
    assert_eq!(breaks(&answer), set(&["bollard-app test_read_post web 9"]));
    assert_eq!(spared(&answer), set(&["bollard-app first_post call 15"]));
    // In another repository too
    let answer = harbor.by("book_berth", Change::Route);
    assert_eq!(breaks(&answer), set(&["harbor-kit _BerthRoutes.book web 11"]));
    assert!(answer.indirect.iter().any(|i| i.at.repository == "cargo"));
}

#[test]
fn a_new_name_of_a_route_spares_the_web_calls_which_use_its_path() {
    let harbor = harbor("route-name");
    // One caller names the function, and a test calls its path.
    let answer = harbor.by("read_post", Change::Rename);
    assert_eq!(breaks(&answer), set(&["bollard-app first_post call 15"]));
    assert_eq!(spared(&answer), set(&["bollard-app test_read_post web 9"]));
    // In another repository too
    let answer = harbor.by("book_berth", Change::Rename);
    assert!(answer.direct.is_empty(), "{:?}", breaks(&answer));
    assert_eq!(spared(&answer), set(&["harbor-kit _BerthRoutes.book web 11"]));
    assert!(answer.text(Show::default()).contains("KEEPS WORKING: calls it over the web by its path, which stays"), "{}", answer.text(Show::default()));
    // Without the function the route is gone, so the call breaks.
    assert_eq!(breaks(&harbor.by("book_berth", Change::Remove)), set(&["harbor-kit _BerthRoutes.book web 11"]));
    // The function that answers an rpc is found by its name, so a new name breaks its callers.
    assert_eq!(breaks(&harbor.by("tower.RingBell", Change::Rename)), set(&["bell-py ring web 9", "bell-ring ring web 12"]));
}

#[test]
fn a_change_inside_breaks_nothing_and_says_who_runs_it() {
    let harbor = harbor("body");
    let answer = harbor.by("bollard-app/app/yard.py::tie", Change::Body);
    assert!(answer.direct.is_empty());
    let runs = ["bollard-app read_post call 10 ~", "bollard-app test_tie call 5 ~"];
    let names = ["bollard-app  import 3", "bollard-app  import 1"];
    assert_eq!(spared(&answer), set(&[runs, names].concat()));
    let far: BTreeSet<String> = answer.indirect.iter().map(|i| format!("{} {}", i.at.name, i.distance)).collect();
    assert_eq!(far, set(&["first_post 2", "test_read_post 2"]));
    let text = answer.text(Show::default());
    assert!(text.contains("\nBREAKS: nothing. The name and the parameters stay\n"), "{text}");
    assert!(text.contains("\nRUNS IT: may behave differently\n  1 use in 1 repository\n"), "{text}");
    assert!(text.contains("\nTESTS that reach it\n  1 directly, 1 through something else\n"), "{text}");
}

#[test]
fn a_kind_of_change_must_fit_the_thing() {
    let harbor = harbor("fits");
    let ask = |name: &str, change: Change| {
        let found = harbor.graph.find(name);
        harbor.graph.breaks_by(&harbor.db, found[0], Some(change)).map(|_| ()).map_err(|e| e.to_string())
    };
    assert!(ask("sailors.berth", Change::Parameters).unwrap_err().contains("has no parameters"));
    assert!(ask("bollard-kit/bollard_kit/ropes.py::Bollard", Change::Returns).unwrap_err().contains("Bollard.post"));
    assert!(ask("sailors.berth", Change::Route).unwrap_err().contains("is no route"));
    assert_eq!(Change::parse("parameters"), Some(Change::Parameters));
    assert_eq!(Change::parse("type"), Some(Change::Returns));
    assert_eq!(Change::parse("anything"), None);
    // Without a kind, the answer is the one that `breaks` always gave.
    let plain = harbor.graph.breaks(&harbor.db, harbor.graph.find("splice")[0]).unwrap();
    assert!(plain.change.is_none() && plain.spared.is_empty() && plain.direct.len() == 5);
}
