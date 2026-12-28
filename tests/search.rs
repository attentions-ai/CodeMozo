//! `search`: the places that a few words name, found in names, routes, tables and the first line
//! of a comment, and put in order by what the map knows. The code is the invented harbor.

use codemozo::mcp::Server;
use codemozo::search::{self, Search};
use codemozo::{index, store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// One map of the invented harbor for every test here
fn map() -> &'static PathBuf {
    static MAP: OnceLock<PathBuf> = OnceLock::new();
    MAP.get_or_init(|| {
        let folder = std::env::temp_dir().join(format!("codemozo-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
        let map = folder.join(store::FILE);
        index::run(&[harbor], "", &map, &folder.join("codemozo.answers.toml"), true, None).unwrap();
        map
    })
}

fn ask(words: &str) -> Search {
    search::search(&store::open(map()).unwrap(), words, search::MOST).unwrap()
}

/// The places of an answer, as `repository/file::name`
fn places(found: &Search) -> Vec<String> {
    found.found.iter().map(|f| format!("{}/{}::{}", f.repository, f.file, f.name)).collect()
}

#[test]
fn the_words_of_a_name_are_found_however_it_is_written() {
    // `remove_slip` is written with a line between its words, and the question has the words apart.
    let found = ask("remove slip");
    assert_eq!(places(&found)[0], "slipway-api/app/slips.py::remove_slip", "{}", found.text(false));
    // A name written as `readShip` has the same two words.
    let camel = ask("camel hump");
    assert!(camel.found.is_empty(), "{}", camel.text(false));
    assert_eq!(search::words("readShip, read_ship and ReadShips"), ["read", "ship", "read", "ship", "and", "read", "ship"]);
}

#[test]
fn a_word_that_means_the_same_is_said() {
    // The code says `remove` and the route says DELETE. The question says `delete`.
    let found = ask("delete a slip");
    let first = &found.found[0];
    assert_eq!((first.name.as_str(), first.route.as_deref()), ("remove_slip", Some("DELETE /{slip_id:int}")), "{}", found.text(false));
    let text = found.text(false);
    assert!(text.contains("slipway-api/app/slips.py:36  function remove_slip  DELETE /{slip_id:int}\n"), "{text}");
    assert!(text.contains("  tender-app/app/slips.py:31  function remove_slip\n      has `delete` as `remove` in the name\n"), "{text}");
}

#[test]
fn a_route_is_found_by_its_path() {
    // No name has the word `pilots` in this app but the function of the route.
    let found = ask("pilots");
    assert!(places(&found).contains(&"slipway-api/app/slips.py::list_pilots".to_string()), "{}", found.text(false));
    // The path of the route has the word, and the name of its function has not.
    let found = ask("tides xml");
    assert_eq!(places(&found)[0], "slipway-api/app/slips.py::tide_feed", "{}", found.text(false));
    assert_eq!(found.found[0].route.as_deref(), Some("GET tides.xml"));
}

#[test]
fn the_first_line_of_a_comment_is_read() {
    // Nothing in the name `Stamped` says what it is for. Its comment does.
    let found = ask("when a row was made");
    assert_eq!(places(&found)[0], "harbor-kit/harbor_kit/models/crew.py::Stamped", "{}", found.text(false));
    assert!(found.text(false).contains("Each table of the crew keeps when its row was made."), "{}", found.text(false));
}

#[test]
fn a_table_is_found_by_its_name() {
    // The class is `Sailor` and its table is `sailors`.
    let found = ask("table sailors");
    let all = places(&found);
    assert!(all[..3].contains(&"harbor-kit/harbor_kit/models/crew.py::Sailor".to_string()), "{}", found.text(false));
}

#[test]
fn code_comes_before_its_tests_and_a_route_before_a_helper() {
    let found = ask("slip");
    assert!(!found.found.is_empty());
    // A place that serves a route stands above the places that only have the word.
    assert!(found.found[0].route.is_some(), "{}", found.text(false));
    // No test stands above code that fits as well.
    let first_test = found.found.iter().position(|f| f.is_test);
    let last_code = found.found.iter().rposition(|f| !f.is_test && f.words == found.found[0].words);
    if let (Some(test), Some(code)) = (first_test, last_code) {
        assert!(code < test || found.found[test].words > found.found[code].words, "{}", found.text(false));
    }
}

#[test]
fn the_answer_is_short_and_says_what_it_is() {
    let found = ask("slip");
    let text = found.text(false);
    assert!(text.starts_with("CodeMozo search for `slip`: "), "{text}");
    assert!(text.contains("found by their words, not by their meaning"), "{text}");
    assert!(found.found.len() <= search::MOST && found.more > 0, "{} {}", found.found.len(), found.more);
    assert!(text.contains(&format!("and {} more.", found.more)), "{text}");
    assert!(text.len() < 2500, "{}", text.len());
    // Words that every question has are not looked for.
    assert_eq!(ask("where is the slip handled?").words, ["slip"]);
    // Nothing fits: one line.
    let none = ask("zeppelin");
    assert_eq!(none.text(false), "CodeMozo search for `zeppelin`: nothing in the map has this word.\n");
    let empty = ask("where is the");
    assert!(empty.text(false).contains("has no word to look for"), "{}", empty.text(false));
}

#[test]
fn the_same_question_gives_the_same_answer() {
    assert_eq!(ask("read slip").text(true), ask("read slip").text(true));
}

#[test]
fn the_command_and_the_tool_give_the_same_answer() {
    let map = map();
    let by_hand = ask("delete a slip").text(false);
    let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).args(["search", "delete a slip", "--map"]).arg(map).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), by_hand.replace("`all` shows them", "--all shows them"));

    let server = Server::new(map.parent().unwrap().to_path_buf(), None);
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "search", "arguments": { "words": "delete a slip", "map": map } } });
    let reply = server.reply(&call.to_string()).unwrap();
    assert_eq!(reply["result"]["content"][0]["text"].as_str().unwrap(), by_hand);
    let list = server.reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string()).unwrap();
    let tool = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "search").unwrap().clone();
    assert!(tool["description"].as_str().unwrap().contains("by their words"), "{tool}");
    let as_json = server.reply(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "search", "arguments": { "words": "delete a slip", "map": map, "json": true } } }).to_string()).unwrap();
    let parsed: Value = serde_json::from_str(as_json["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["found"][0]["name"], "remove_slip");
}
