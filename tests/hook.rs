//! Before an assistant edits Python, the hook says what other code uses what the edit changes.

use codemozo::ask::Answers;
use codemozo::hook::hook;
use codemozo::{link, store, world};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Map(PathBuf);

impl Drop for Map {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn harbor() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor")
}

fn map(test: &str) -> Map {
    let made = link::link(&world::load(&[harbor()], "").unwrap(), &Answers::default()).unwrap();
    let path = std::env::temp_dir().join(format!("codemozo-hook-{test}-{}.db", std::process::id()));
    store::save(&made, &path).unwrap();
    Map(path)
}

fn routes() -> String {
    harbor().join("berths/app/routes/berth_routes.py").to_string_lossy().into_owned()
}

/// What the hook adds for one event, or nothing
fn context(map: &Map, event: Value) -> Option<String> {
    let out: Value = serde_json::from_str(&hook(&event.to_string(), Some(&map.0))?).unwrap();
    assert_eq!(out["hookSpecificOutput"]["hookEventName"], event["hook_event_name"]);
    Some(out["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string())
}

fn edit(file: &str, old: &str) -> Value {
    json!({
        "hook_event_name": "PreToolUse",
        "cwd": env!("CARGO_MANIFEST_DIR"),
        "tool_name": "Edit",
        "tool_input": { "file_path": file, "old_string": old, "new_string": "pass" },
    })
}

#[test]
fn an_edit_inside_a_function_says_who_uses_it() {
    let map = map("inside");
    let text = context(&map, edit(&routes(), "    return await service.book(berth_id, body[\"ship\"])")).unwrap();
    assert!(text.contains("function book_berth at berths/app/routes/berth_routes.py:28"), "{text}");
    assert!(text.contains("1 direct use in harbor-kit, 2 indirect places, 1 test"), "{text}");
    assert!(text.contains("`berths/app/routes/berth_routes.py::book_berth`"), "{text}");
}

#[test]
fn several_edits_name_each_function() {
    let map = map("several");
    let mut event = edit(&routes(), "");
    event["tool_name"] = json!("MultiEdit");
    event["tool_input"]["edits"] = json!([
        { "old_string": "    return await service.free()", "new_string": "pass" },
        { "old_string": "    return await service.book(berth_id, body[\"ship\"])", "new_string": "pass" },
    ]);
    let text = context(&map, event).unwrap();
    assert!(text.contains("function list_free_berths") && text.contains("function book_berth"), "{text}");
}

#[test]
fn writing_a_whole_file_speaks_of_the_file() {
    let map = map("write");
    let event = json!({
        "hook_event_name": "PreToolUse",
        "cwd": env!("CARGO_MANIFEST_DIR"),
        "tool_name": "Write",
        "tool_input": { "file_path": routes(), "content": "" },
    });
    let text = context(&map, event).unwrap();
    assert!(text.contains("the file at berths/app/routes/berth_routes.py"), "{text}");
}

#[test]
fn a_patch_from_codex_names_what_it_changes() {
    let map = map("patch");
    // Codex sends the patch as the command of `apply_patch`, with paths from its working folder.
    let patch = "*** Begin Patch\n\
                 *** Update File: tests/worlds/harbor/berths/app/routes/berth_routes.py\n\
                 @@\n-    return await service.book(berth_id, body[\"ship\"])\n+    pass\n\
                 *** Add File: tests/worlds/harbor/berths/app/routes/new_routes.py\n+x = 1\n\
                 *** End Patch\n";
    let event = json!({
        "hook_event_name": "PreToolUse",
        "cwd": env!("CARGO_MANIFEST_DIR"),
        "tool_name": "apply_patch",
        "tool_input": { "command": patch },
    });
    let text = context(&map, event.clone()).unwrap();
    assert!(text.contains("function book_berth at berths/app/routes/berth_routes.py:28"), "{text}");
    assert!(text.contains("1 direct use in harbor-kit, 2 indirect places, 1 test"), "{text}");
    // A patch that only adds files changes nothing that other code uses.
    let mut added = event;
    added["tool_input"]["command"] = json!("*** Begin Patch\n*** Add File: x.py\n+x = 1\n*** End Patch\n");
    assert!(context(&map, added).is_none());
}

#[test]
fn it_says_nothing_when_nothing_else_is_reached() {
    let map = map("nothing");
    // Imports are not a function or a class.
    assert!(context(&map, edit(&routes(), "from typing import Annotated")).is_none());
    // Text that is not in the file: the edit itself will fail.
    assert!(context(&map, edit(&routes(), "not in the file")).is_none());
    // Not Python, and a file that does not exist yet
    let readme = harbor().join("../README.md").to_string_lossy().into_owned();
    assert!(context(&map, edit(&readme, "the")).is_none());
    let new = harbor().join("berths/app/new_file.py").to_string_lossy().into_owned();
    assert!(context(&map, edit(&new, "x")).is_none());
    // A Python file that the map does not hold
    let accuracy = Path::new(env!("CARGO_MANIFEST_DIR")).join("accuracy/import_answers.py");
    assert!(context(&map, edit(&accuracy.to_string_lossy(), "import")).is_none());
    // Other tools and events
    let mut read = edit(&routes(), "def");
    read["tool_name"] = json!("Read");
    assert!(context(&map, read).is_none());
    assert!(hook("not json", Some(&map.0)).is_none());
}

#[test]
fn a_session_hears_where_the_map_is() {
    let map = map("session");
    let start = json!({ "hook_event_name": "SessionStart", "source": "startup", "cwd": env!("CARGO_MANIFEST_DIR") });
    let text = context(&map, start).unwrap();
    let c = store::counts(&store::open(&map.0).unwrap()).unwrap();
    let held = format!("{} repositories, {} files, {} links, {} of them between repositories", c.repositories, c.files, c.links, c.between);
    assert!(text.contains(&held), "{text}");
    assert!(text.contains("call the codemozo `context` tool first"), "{text}");
    assert!(text.contains("`breaks`"), "{text}");
    let agent = json!({ "hook_event_name": "SubagentStart", "cwd": env!("CARGO_MANIFEST_DIR") });
    assert!(context(&map, agent).unwrap().starts_with("CodeMozo map:"));
}

#[test]
fn without_a_map_only_a_session_in_python_code_hears_of_it() {
    let folder = std::env::temp_dir().join(format!("codemozo-hook-none-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("app")).unwrap();
    let event = |name: &str| json!({ "hook_event_name": name, "cwd": folder }).to_string();
    assert!(hook(&event("SessionStart"), None).is_none());
    std::fs::write(folder.join("app/main.py"), "x = 1\n").unwrap();
    let said = hook(&event("SessionStart"), None);
    let quiet = hook(&event("SubagentStart"), None);
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(said.unwrap().contains("`index`"));
    assert!(quiet.is_none());
}

#[test]
fn an_edit_in_another_language_says_who_uses_it() {
    let map = map("java");
    let beacon = harbor().join("buoy-core/src/main/java/harbor/buoy/Beacon.java");
    let text = context(&map, edit(&beacon.to_string_lossy(), "        return new Signal(Color.RED, label);")).unwrap();
    assert!(text.contains("method Beacon.signal at buoy-core/src/main/java/harbor/buoy/Beacon.java:20"), "{text}");
    assert!(text.contains("direct uses in buoy-app"), "{text}");
    assert!(text.contains("`buoy-core/src/main/java/harbor/buoy/Beacon.java::Beacon.signal`"), "{text}");
}

#[test]
fn a_patch_that_deletes_a_file_in_another_language_speaks_of_the_file() {
    let map = map("delete");
    let patch = "*** Begin Patch\n*** Delete File: tests/worlds/harbor/pier-kit/src/ships.ts\n*** End Patch\n";
    let event = json!({
        "hook_event_name": "PreToolUse",
        "cwd": env!("CARGO_MANIFEST_DIR"),
        "tool_name": "apply_patch",
        "tool_input": { "command": patch },
    });
    let text = context(&map, event).unwrap();
    assert!(text.contains("the file at pier-kit/src/ships.ts:1"), "{text}");
    assert!(text.contains("pier-web"), "{text}");
    assert!(text.contains("Ask `breaks` with `pier-kit/src/ships.ts`"), "{text}");
}
