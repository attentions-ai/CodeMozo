//! What breaks in the invented repositories. The right answers were written by reading the code.

use codemozo::ask::Answers;
use codemozo::breaks::{Breaks, Graph, Show};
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

/// Each test gets its own file, because tests run at the same time.
fn harbor(test: &str) -> Harbor {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    let map = link::link(&world::load(&[folder], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codemozo-breaks-{test}-{}.db", std::process::id()));
    store::save(&map, &path).unwrap();
    let db = store::open(&path).unwrap();
    let graph = Graph::load(&db).unwrap();
    Harbor { db, graph, _file: Gone(path) }
}

impl Harbor {
    fn breaks(&self, name: &str) -> Breaks {
        let found = self.graph.find(name);
        assert_eq!(found.len(), 1, "{name}");
        self.graph.breaks(&self.db, found[0]).unwrap()
    }
}

/// `repository name how line`
fn direct(answer: &Breaks) -> BTreeSet<String> {
    answer.direct.iter().map(|d| format!("{} {} {} {}", d.hop.at.repository, d.hop.at.name, d.hop.how, d.hop.at.line)).collect()
}

/// `repository name distance`
fn indirect(answer: &Breaks) -> BTreeSet<String> {
    answer.indirect.iter().map(|i| format!("{} {} {}", i.at.repository, i.at.name, i.distance)).collect()
}

fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_route_reaches_callers_in_other_repositories() {
    let harbor = harbor("route");
    let answer = harbor.breaks("book_berth");
    assert_eq!(direct(&answer), set(&["harbor-kit _BerthRoutes.book web 11"]));
    let far = ["cargo ItemService.unload 2", "cargo DispatchService.send 2", "cargo test_send 3"];
    assert_eq!(indirect(&answer), set(&far));
    let send = answer.indirect.iter().find(|i| i.at.name == "test_send").unwrap();
    let way: Vec<&str> = send.through.iter().map(|h| &*h.uses).collect();
    assert_eq!(way, ["DispatchService.send", "_BerthRoutes.book", "book_berth"]);
    assert!(send.at.is_test && send.sureness == "likely");
}

#[test]
fn a_method_is_reached_through_its_parent_class() {
    let harbor = harbor("parent");
    let answer = harbor.breaks("SqlBerthRepository.get");
    assert_eq!(direct(&answer), set(&["berths BerthService.get call 20"]));
    assert!(answer.direct[0].hop.through_parent && answer.direct[0].hop.sureness == "likely");
    let reasons: Vec<&str> = answer.direct[0].proof.iter().map(|p| &*p.reason).collect();
    assert_eq!(reasons[reasons.len() - 2..], ["the method in the parent class", "this one replaces it"]);

    let answer = harbor.breaks("BerthRepository.get");
    assert_eq!(direct(&answer), set(&["berths BerthService.get call 20", "berths SqlBerthRepository.get overrides 12"]));
    // The class that replaces the method does not run it.
    assert!(!answer.indirect.iter().any(|i| i.through.iter().any(|h| h.uses.starts_with("SqlBerth"))));
}

#[test]
fn a_prefix_is_part_of_every_web_call_below_it() {
    let harbor = harbor("prefix");
    let callers = ["harbor-kit _BerthRoutes.get_berth", "harbor-kit _BerthRoutes.book", "harbor-kit _BerthRoutes.free_berths"];
    let more = ["harbor-kit _BerthRoutes.is_free", "cargo free_berths", "cargo berth_through_front_door"];
    for (name, distance) in [("SERVICE_NAME", 2), ("BERTH_ROUTE", 2)] {
        let reached = indirect(&harbor.breaks(name));
        for caller in callers.iter().chain(&more) {
            assert!(reached.contains(&format!("{caller} {distance}")), "{name}: {caller} is not in {reached:?}");
        }
    }
}

#[test]
fn text_is_short_but_says_when_something_is_left_out() {
    let harbor = harbor("text");
    let answer = harbor.breaks("SqlBerthRepository.get");
    let short = answer.text(Show::default());
    assert!(short.contains("DispatchService.send -> _BerthRoutes.book -> book_berth -> BerthService.book"));
    assert!(short.contains("0 directly, 3 through something else"));
    let answer = harbor.breaks("SERVICE_NAME");
    assert!(answer.text(Show::default()).contains("_BerthRoutes.book -> top of app/main.py -> SERVICE_NAME  (likely)"));
    let uses = harbor.breaks("cargo/app/config.py::settings");
    let (short, all) = (uses.text(Show::default()), uses.text(Show { all: true, proof: true }));
    assert!(short.contains("more here (--all shows them)") && !all.contains("more here"));
    assert!(all.lines().count() > short.lines().count() + uses.direct.len());
}

#[test]
fn every_line_that_uses_it_counts() {
    let harbor = harbor("lines");
    // The app is used on two lines at the top of the file. Only the second one adds the router.
    let answer = harbor.breaks("open_harbor");
    assert_eq!(direct(&answer), set(&["berths app ref 12"]));
    let caller = answer.indirect.iter().find(|i| i.at.name == "_BerthRoutes.book").unwrap();
    let lines: Vec<(&str, u32)> = caller.through.iter().map(|h| (&*h.at.file, h.at.line)).collect();
    assert_eq!(lines, [("harbor_kit/clients/berth_client.py", 11), ("app/main.py", 14), ("app/main.py", 12)]);
    assert_eq!(caller.distance, 3);
}

#[test]
fn the_top_of_a_file_reaches_the_commands_that_start_the_file() {
    let harbor = harbor("starts");
    let answer = harbor.breaks("lantern-app/tools/trim.py::trim");
    assert_eq!(direct(&answer), set(&["lantern-app  call 18", "lantern-app shorten call 12"]));
    // The top of the file calls it, and so does the value `SHORT`, which is set there.
    let far = [
        "lantern-app RUN 2",
        "lantern-app tidy 2",
        "lantern-app tidy.Trim 2",
        "lantern-app tidy.Start 2",
        "lantern-app tidy.7 2",
        "lantern-app serve 2",
        "lantern-app CMD 2",
        "harbor-deploy lantern-tidy.command 2",
        "harbor-deploy lantern-trim.command 2",
        "harbor-deploy lamp-watch.command 2",
        "harbor-deploy lamp-dusk.command 2",
        "lantern-app SHORT 2",
    ];
    assert_eq!(indirect(&answer), set(&far));
    let run = answer.indirect.iter().find(|i| i.at.name == "RUN").unwrap();
    assert_eq!((&*run.at.file, run.at.line, &*run.sureness), ("Dockerfile", 7, "certain"));
    let command = answer.indirect.iter().find(|i| i.at.name == "lantern-trim.command").unwrap();
    assert_eq!(command.sureness, "likely");
    // Nothing says what the image of this service starts with, so the command is only likely.
    let watch = answer.indirect.iter().find(|i| i.at.name == "lamp-watch.command").unwrap();
    assert_eq!(watch.sureness, "likely");
    // Only the command that starts this file is reached, not the one that starts another file.
    let answer = harbor.breaks("lantern-app/app/flags.py::flag");
    assert_eq!(indirect(&answer), set(&["harbor-deploy lantern-app.command 2", "lantern-app serve 2"]));
}

#[test]
fn tables_that_belong_together_do_not_run_each_other() {
    let harbor = harbor("tables");
    let answer = harbor.breaks("Ship");
    // A new name for `Ship` breaks `Captain`, but code that uses captains keeps working.
    assert!(direct(&answer).contains("harbor-kit Captain relation 11"));
    assert_eq!(indirect(&answer), set(&["cargo plan 2"]));
}

#[test]
fn a_column_is_found_by_its_table_and_sql_that_names_it_uses_it() {
    let harbor = harbor("column");
    // `sailors.berth` is the field `berth_code` of the model whose table is `sailors`.
    let found: Vec<String> = harbor.graph.find("sailors.berth").into_iter().map(|s| harbor.graph.target(s).name).collect();
    assert_eq!(found, ["Sailor.berth_code"]);
    let answer = harbor.breaks("sailors.berth");
    let jobs = ["night-jobs  column 8", "night-jobs move column 16", "night-jobs sign_on column 20"];
    assert_eq!(direct(&answer), set(&jobs));
    assert!(answer.text(Show::default()).contains("uses the column Sailor.berth_code"));
    // A column that a migration adds, and one of `CREATE TABLE`
    assert_eq!(harbor.breaks("berths.depth").direct.len(), 2);
    assert_eq!(direct(&harbor.breaks("sql/postgres/schema.sql::pilots.name")).len(), 2);
    // A table that two models keep and SQL defines in a schema: each is one of the meanings.
    let found: BTreeSet<String> = harbor.graph.find("tides.height").into_iter().map(|s| harbor.graph.target(s).name).collect();
    assert_eq!(found, set(&["LiveTide.height", "OldTide.height", "ops.tides.height"]));
}

#[test]
fn a_field_of_what_a_route_answers_reaches_the_page_that_reads_it() {
    let harbor = harbor("answer");
    let answer = harbor.breaks("ManifestOut.status");
    assert_eq!(direct(&answer), set(&["deck-ui Manifest.status field 12"]));
    assert_eq!(indirect(&answer), set(&["deck-ui isOpen 2", "deck-ui load 3"]));
    // The route reaches the page too, through the function that calls it.
    let route = harbor.breaks("read_manifest");
    assert!(indirect(&route).contains("deck-ui load 2"));
}

#[test]
fn a_class_is_everything_in_it() {
    let harbor = harbor("class");
    let answer = harbor.breaks("Winch");
    let uses = ["import 3", "call 10"];
    let names: BTreeSet<String> = answer.direct.iter().map(|d| d.hop.uses.clone()).collect();
    assert_eq!(names, set(&["Winch", "Winch.__enter__", "Winch.__exit__", "Winch.pull"]));
    assert!(uses.iter().all(|u| direct(&answer).iter().any(|d| d.ends_with(u))));
    let far = ["harbor-kit CraneClient.lift 2", "cargo start_lift 2", "cargo ItemService.unload 3"];
    assert_eq!(indirect(&answer), set(&far));
}

#[test]
fn a_use_that_is_not_proven_is_kept_apart() {
    let harbor = harbor("unproven");
    let answer = harbor.breaks("stamp");
    assert!(answer.direct.is_empty() && answer.indirect.is_empty());
    let maybe: Vec<(&str, u32, &str)> = answer.not_proven.iter().map(|n| (&*n.at.name, n.at.line, &*n.text)).collect();
    assert_eq!(maybe, [("stamp_papers", 35, "PUT /papers/{}/stamp")]);
    assert!(answer.text(Show::default()).contains("NOT PROVEN"));
    // `free` of an unknown object can be a berth repository only where berth repositories exist.
    let answer = harbor.breaks("BerthRepository.free");
    assert!(answer.not_proven.iter().all(|n| n.at.repository == "berths"));
}

#[test]
fn names_can_be_written_in_many_ways() {
    let harbor = harbor("names");
    let found = |text: &str| -> Vec<String> {
        let all = harbor.graph.find(text);
        all.into_iter().map(|s| harbor.graph.target(s)).map(|t| format!("{} {}", t.repository, t.name)).collect()
    };
    assert_eq!(found("BerthClient.get_berth"), ["harbor-kit _BerthRoutes.get_berth"]);
    assert_eq!(found("BerthService.get"), ["berths BerthService.get", "cargo BerthService.get"]);
    assert_eq!(found("berths/app/service/berth_service.py::BerthService.get"), ["berths BerthService.get"]);
    assert_eq!(found("/home/me/code/berths/app/service/berth_service.py:20"), ["berths BerthService.get"]);
    assert_eq!(found("sql_repository.py"), ["berths "]);
    assert_eq!(found("nothing_like_it"), Vec::<String>::new());
    assert_eq!(harbor.graph.similar("berthservice"), ["BerthService"]);
}

#[test]
fn the_json_has_a_version_and_every_link_is_in_it() {
    let harbor = harbor("json");
    let mut seen = 0;
    for symbol in 0..harbor.graph.count() {
        let answer = harbor.graph.breaks(&harbor.db, symbol).unwrap();
        assert!(answer.direct.iter().all(|d| !d.proof.is_empty()));
        assert!(answer.indirect.iter().all(|i| i.distance >= 2 && i.through[0].at.line == i.at.line));
        seen += answer.direct.len();
    }
    assert!(seen > 250);
    let json = serde_json::to_value(harbor.breaks("book_berth")).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["target"]["kind"], "function");
    let mut keys: Vec<&str> = json["direct"][0].as_object().unwrap().keys().map(|k| &**k).collect();
    keys.sort_unstable();
    let wanted = ["file", "how", "is_test", "kind", "line", "name", "proof", "repository", "sureness", "through_parent", "uses"];
    assert_eq!(keys, wanted);
}
