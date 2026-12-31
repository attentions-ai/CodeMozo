//! An AI assistant asks over MCP, and must get the same answers as from the commands.

use codemozo::ask::Answers;
use codemozo::breaks::{Graph, Show};
use codemozo::map::LinkKind;
use codemozo::mcp::Server;
use codemozo::{like, link, store, world};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A folder of its own for each test, with the map of the invented harbor in it
struct Harbor {
    folder: PathBuf,
    server: Server,
}

impl Drop for Harbor {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn world() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor")
}

fn harbor(test: &str) -> Harbor {
    let folder = std::env::temp_dir().join(format!("codemozo-mcp-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let map = link::link(&world::load(&[world()], "").unwrap(), &Answers::default()).unwrap();
    store::save(&map, &folder.join(store::FILE)).unwrap();
    // The map is found from the working folder, as when an assistant starts the server there.
    let server = Server::new(folder.clone(), None);
    Harbor { folder, server }
}

impl Harbor {
    /// How much the map holds, which grows with the invented harbor
    fn counts(&self) -> store::Counts {
        store::counts(&store::open(&self.folder.join(store::FILE)).unwrap()).unwrap()
    }

    fn send(&self, message: Value) -> Option<Value> {
        self.server.reply(&message.to_string())
    }

    /// The text of a tool, and whether it failed
    fn call(&self, tool: &str, arguments: Value) -> (String, bool) {
        let call = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
        let reply = self.send(call).unwrap();
        let result = &reply["result"];
        assert_eq!(reply["id"], 7);
        (result["content"][0]["text"].as_str().unwrap().to_string(), result["isError"].as_bool().unwrap())
    }

    fn ok(&self, tool: &str, arguments: Value) -> String {
        let (text, failed) = self.call(tool, arguments);
        assert!(!failed, "{text}");
        text
    }
}

#[test]
fn it_says_hello_and_lists_its_tools() {
    let harbor = harbor("hello");
    let start = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } });
    let reply = harbor.send(start).unwrap();
    assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(reply["result"]["serverInfo"]["name"], "codemozo");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    // A version it does not know gets the newest one it speaks.
    let start = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } });
    assert_eq!(harbor.send(start).unwrap()["result"]["protocolVersion"], "2025-06-18");

    let reply = harbor.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
    let tools = reply["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["context", "check", "status", "index", "find", "search", "breaks", "tests", "like", "links", "questions", "answer", "view"]);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
        assert!(tool["description"].as_str().unwrap().len() > 40, "{}", tool["name"]);
    }
}

#[test]
fn messages_that_need_no_answer_get_none() {
    let harbor = harbor("quiet");
    assert!(harbor.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    assert!(harbor.send(json!({ "jsonrpc": "2.0", "id": 3, "result": {} })).is_none());
    let reply = harbor.server.reply("{ not json").unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    let reply = harbor.send(json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" })).unwrap();
    assert_eq!(reply["error"]["code"], -32601);
    let reply = harbor.send(json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" })).unwrap();
    assert_eq!(reply["result"], json!({}));
}

#[test]
fn breaks_answers_like_the_command() {
    let harbor = harbor("breaks");
    let db = store::open(&harbor.folder.join(store::FILE)).unwrap();
    let graph = Graph::load(&db).unwrap();
    let [target] = graph.find("book_berth")[..] else { panic!() };
    let answer = graph.breaks(&db, target).unwrap();

    assert_eq!(harbor.ok("breaks", json!({ "name": "book_berth" })), answer.text(Show::default()));
    let proof = Show { proof: true, all: false };
    assert_eq!(harbor.ok("breaks", json!({ "name": "book_berth", "proof": true })), answer.text(proof));
    let mut json: Value = serde_json::from_str(&harbor.ok("breaks", json!({ "name": "book_berth", "json": true }))).unwrap();
    // The answer in JSON also says whether the code changed since the map was made.
    let map = json.as_object_mut().unwrap().remove("map").unwrap();
    assert_eq!(map["stale"], false);
    assert_eq!(json, serde_json::to_value(&answer).unwrap());
}

#[test]
fn like_answers_like_the_command() {
    let harbor = harbor("like");
    let db = store::open(&harbor.folder.join(store::FILE)).unwrap();
    let ask = |code| like::like(&db, &like::Ask { word: "ItemService", repository: None, inside: None, code }).unwrap();

    let text = harbor.ok("like", json!({ "name": "ItemService" }));
    assert_eq!(text, ask(false).text());
    assert!(text.contains("COPY") && text.contains("ADJUST") && text.contains("app/deps.py"), "{text}");
    let code = harbor.ok("like", json!({ "name": "ItemService", "code": true }));
    assert_eq!(code, ask(true).text());
    assert!(code.contains("class ItemService"), "{code}");
    let mut json: Value = serde_json::from_str(&harbor.ok("like", json!({ "name": "ItemService", "json": true }))).unwrap();
    let map = json.as_object_mut().unwrap().remove("map").unwrap();
    assert_eq!(map["stale"], false);
    assert_eq!(json, serde_json::to_value(ask(false)).unwrap());

    // `folder` keeps to one folder of the repository.
    let routes = harbor.ok("like", json!({ "name": "ItemService", "repository": "cargo", "folder": "app/service" }));
    assert!(!routes.contains("app/routes"), "{routes}");
}

#[test]
fn like_says_what_to_give_it_in_the_words_of_the_tools() {
    let harbor = harbor("like-errors");
    let (text, failed) = harbor.call("like", json!({}));
    assert!(failed && text.contains("`name`"), "{text}");
    let (text, failed) = harbor.call("like", json!({ "name": "Ship" }));
    assert!(failed && text.contains("harbor-kit") && text.contains("Say which with `repository`"), "{text}");
    let (text, failed) = harbor.call("like", json!({ "name": "NoSuchThingAtAll" }));
    assert!(failed && !text.contains("--"), "{text}");
}

#[test]
fn a_name_that_means_several_things_lists_how_to_ask_for_each() {
    let harbor = harbor("several");
    let text = harbor.ok("breaks", json!({ "name": "get" }));
    let choices: Vec<&str> = text.lines().skip(1).map(str::trim).collect();
    assert!(choices.len() > 1, "{text}");
    for choice in &choices {
        // Each way to ask means one thing only.
        let answer = harbor.ok("breaks", json!({ "name": choice }));
        assert!(answer.contains("DIRECT"), "{choice}: {answer}");
    }
    let found = harbor.ok("find", json!({ "name": "get" }));
    assert_eq!(found.lines().count(), choices.len());
    for choice in &choices {
        assert!(found.contains(&format!("`{choice}`")), "{choice}");
    }
}

#[test]
fn a_name_that_means_nothing_fails_with_similar_names() {
    let harbor = harbor("nothing");
    let (text, failed) = harbor.call("breaks", json!({ "name": "book_bert" }));
    assert!(failed);
    assert!(text.contains("nothing is named book_bert") && text.contains("book_berth"), "{text}");
    let (text, failed) = harbor.call("breaks", json!({}));
    assert!(failed && text.contains("`name`"), "{text}");
    let (text, failed) = harbor.call("breaks", json!({ "name": "book_berth", "proof": "yes" }));
    assert!(failed && text.contains("`proof`"), "{text}");

    let unknown = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": "delete" } });
    assert_eq!(harbor.send(unknown).unwrap()["error"]["code"], -32602);
}

#[test]
fn links_come_a_page_at_a_time() {
    let harbor = harbor("links");
    let page = |args: Value| -> Value { serde_json::from_str(&harbor.ok("links", args)).unwrap() };
    let links = harbor.counts().links;
    let all = page(json!({ "limit": links }));
    assert_eq!(all["total"], links);
    assert_eq!(all["links"].as_array().unwrap().len(), links);
    assert!(all["next_offset"].is_null());

    let web = page(json!({ "kind": ["web"], "limit": 5 }));
    let total = web["total"].as_u64().unwrap();
    assert!(total > 5);
    assert_eq!(web["next_offset"], 5);
    assert!(web["links"].as_array().unwrap().iter().all(|l| l["kind"] == "web"));
    let rest = page(json!({ "kind": "web", "limit": links, "offset": 5 }));
    assert_eq!(rest["links"].as_array().unwrap().len() as u64, total - 5);

    let cargo = page(json!({ "path": "cargo/", "limit": links }));
    let links = cargo["links"].as_array().unwrap();
    assert!(!links.is_empty());
    assert!(links.iter().all(|l| l["from"].as_str().unwrap().contains("cargo/") || l["to"].as_str().unwrap().contains("cargo/")));

    let (text, failed) = harbor.call("links", json!({ "kind": ["calls"] }));
    assert!(failed && text.contains("call, ref"), "{text}");

    // Every kind of link can be asked for, tables and fields too.
    let reply = harbor.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
    let tool = reply["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "links").unwrap().clone();
    let offered: Vec<&str> = tool["inputSchema"]["properties"]["kind"]["items"]["enum"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
    let all: Vec<&str> = LinkKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(offered, all);
    for kind in ["table", "field"] {
        let found = page(json!({ "kind": [kind], "limit": 3 }));
        assert!(found["total"].as_u64().unwrap() > 0, "{kind}");
        assert!(found["links"].as_array().unwrap().iter().all(|l| l["kind"] == kind), "{kind}");
    }
}

#[test]
fn status_says_what_the_map_holds() {
    let harbor = harbor("status");
    let text = harbor.ok("status", json!({}));
    let c = harbor.counts();
    assert!(text.contains(&format!("{} repositories: anchor-app, anchor-kit, bell-go", c.repositories)), "{text}");
    assert!(text.contains(&format!("{} symbols, {} links: ", c.symbols, c.links)), "{text}");
    assert!(text.contains(&format!("likely, {} between repositories", c.between)), "{text}");
    // The harbor has addresses and databases that the code does not say, as `codemozo index` words them.
    let asked = store::questions(&store::open(&harbor.folder.join(store::FILE)).unwrap()).unwrap();
    let databases = asked.iter().filter(|q| q.name == "database").count();
    let addresses = asked.len() - databases;
    assert!(databases > 1 && addresses > 1, "{text}");
    let said = format!("{addresses} addresses and the database of {databases} repositories are not in the code. The `questions` tool");
    assert!(text.contains(&said), "{text}");

    let empty = harbor.folder.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let server = Server::new(empty, Some(PathBuf::from("missing.db")));
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "breaks", "arguments": { "name": "x" } } });
    let reply = server.reply(&call.to_string()).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Make it with the `index` tool"), "{text}");
}

#[test]
fn an_answer_is_kept_and_the_question_goes_away() {
    let harbor = harbor("answer");
    let open = |harbor: &Harbor| -> Vec<String> {
        let text = harbor.ok("questions", json!({}));
        let all: Value = serde_json::from_str(&text).unwrap();
        all["questions"].as_array().unwrap().iter().map(|q| q["name"].as_str().unwrap().to_string()).collect()
    };
    assert!(open(&harbor).contains(&"papers_url".to_string()));

    let answer = json!({ "repository": "cargo", "name": "papers_url", "answer": "document-store/document-desk" });
    harbor.ok("answer", answer);
    let saved = Answers::load(&harbor.folder.join("codemozo.answers.toml")).unwrap();
    assert!(saved.get("cargo", "papers_url").is_some());
    assert!(!open(&harbor).contains(&"papers_url".to_string()));

    // Which database a repository's SQL uses is answered the same way.
    let in_berths = |harbor: &Harbor| -> bool {
        let all: Value = serde_json::from_str(&harbor.ok("questions", json!({}))).unwrap();
        all["questions"].as_array().unwrap().iter().any(|q| q["repository"] == "berths" && q["name"] == "database")
    };
    assert!(in_berths(&harbor));
    harbor.ok("answer", json!({ "repository": "berths", "name": "database", "answer": "dockyard-db" }));
    assert!(!in_berths(&harbor));

    // Only an address that the map asks about can get an answer.
    let (text, failed) = harbor.call("answer", json!({ "repository": "cargo", "name": "made_up_url", "answer": "outside" }));
    assert!(failed && text.contains("made_up_url"), "{text}");
}

#[test]
fn index_and_view_write_their_files_in_the_working_folder() {
    let harbor = harbor("index");
    std::fs::remove_file(harbor.folder.join(store::FILE)).unwrap();
    let text = harbor.ok("index", json!({ "folders": [world()], "only": "car" }));
    assert!(text.starts_with("1 repositories"), "{text}");
    assert!(harbor.folder.join(store::FILE).is_file());

    harbor.ok("view", json!({}));
    assert!(harbor.folder.join("codemozo.html").is_file());

    // Without folders it reads the folders of the last time, and only what changed.
    let text = harbor.ok("index", json!({ "folders": [] }));
    assert!(text.starts_with("1 repositories") && text.contains("were not read again, 0 were read"), "{text}");
    // A map that is not there yet needs them.
    let (text, failed) = harbor.call("index", json!({ "map": "other.db" }));
    assert!(failed && text.contains("folders"), "{text}");

    // Its own files it makes again.
    harbor.ok("index", json!({ "folders": [world()], "only": "car" }));
    harbor.ok("view", json!({}));
}

/// A desktop app starts the server with a map in the folder that the user chose. At first it is not there.
#[test]
fn a_named_map_that_is_not_there_yet_says_what_to_do() {
    let mut harbor = harbor("first");
    let code = harbor.folder.join("my code");
    std::fs::create_dir_all(code.join("boats")).unwrap();
    std::fs::write(code.join("boats/ship.py"), "def sail():\n    return 1\n").unwrap();
    let map = code.join(store::FILE);
    harbor.server = Server::new(harbor.folder.clone(), Some(map.clone()));
    let status = harbor.ok("status", json!({}));
    let (find, failed) = harbor.call("find", json!({ "name": "sail" }));
    assert!(failed);
    for text in [status, find] {
        assert!(text.contains(&format!("There is no map at {} yet", map.display())), "{text}");
        assert!(text.contains("`index` tool") && text.contains(&format!("as {}", code.display())), "{text}");
        assert!(!text.contains("Error code") && !text.contains("codemozo index"), "{text}");
        // Without the same `map`, the new one would lie in the working folder and never be found.
        assert!(text.contains(&format!("`map` as {}", map.display())), "{text}");
    }
    harbor.ok("index", json!({ "folders": [code] }));
    assert!(harbor.ok("find", json!({ "name": "sail" })).contains("ship.py"));
}

/// A desktop app may start the server in `/`, where nobody can write.
#[test]
fn index_says_where_a_map_can_go() {
    let mut harbor = harbor("nowhere");
    let code = harbor.folder.join("code");
    std::fs::create_dir_all(code.join("boats")).unwrap();
    std::fs::write(code.join("boats/ship.py"), "def sail():\n    return 1\n").unwrap();
    // No system lets anybody write in a folder that is not there.
    let nowhere = harbor.folder.join("no such folder");
    harbor.server = Server::new(nowhere.clone(), None);
    let (text, failed) = harbor.call("index", json!({ "folders": [code] }));
    let place = code.join(store::FILE);
    assert!(failed && text.contains("cannot write a map in") && text.contains(&*nowhere.to_string_lossy()), "{text}");
    assert!(text.contains("Give `map`") && text.contains(&*place.to_string_lossy()), "{text}");
    assert!(!text.contains("Error code") && !place.exists(), "{text}");
    // The same for a map that is named in such a folder, before any code is read.
    let (text, failed) = harbor.call("index", json!({ "folders": [code], "map": "mine.db" }));
    assert!(failed && text.contains("cannot write a map in") && !text.contains("Error code"), "{text}");
    // Beside a git repository and not in it, where the map could be committed.
    let boats = code.join("boats");
    std::fs::create_dir_all(boats.join(".git")).unwrap();
    let (text, _) = harbor.call("index", json!({ "folders": [boats] }));
    assert!(text.contains(&format!("as {},", place.display())), "{text}");
    // No place is named that cannot be written either.
    let (text, _) = harbor.call("index", json!({ "folders": ["."] }));
    assert!(text.contains("Give `map` a path in a folder of the user, and give"), "{text}");
    // What it says to do works.
    harbor.ok("index", json!({ "folders": [code], "map": place }));
    let found = harbor.ok("find", json!({ "name": "sail", "map": place }));
    assert!(found.contains("ship.py"), "{found}");
    // Without a folder it still asks for one first.
    let (text, _) = harbor.call("index", json!({}));
    assert!(text.contains("`folders` needs"), "{text}");
}

#[test]
fn the_tools_that_write_never_replace_what_codemozo_did_not_make() {
    let harbor = harbor("foreign");
    let code = "def sail():\n    return 1\n";
    for name in ["ship.py", "notes.db", "notes.html", "Cargo.toml"] {
        std::fs::write(harbor.folder.join(name), code).unwrap();
    }
    let calls = [
        ("index", json!({ "folders": [world()], "only": "car", "map": "ship.py" }), "ends with .db"),
        ("index", json!({ "folders": [world()], "only": "car", "map": "notes.db" }), "did not make it"),
        ("view", json!({ "page": "ship.py" }), "ends with .html"),
        ("view", json!({ "page": "notes.html" }), "did not make it"),
        ("answer", json!({ "repository": "cargo", "name": "papers_url", "answer": "outside", "answers": "Cargo.toml" }), "answers.toml"),
    ];
    for (tool, args, why) in calls {
        let (text, failed) = harbor.call(tool, args.clone());
        assert!(failed && text.contains(why), "{tool} {args}: {text}");
    }
    for name in ["ship.py", "notes.db", "notes.html", "Cargo.toml"] {
        assert_eq!(std::fs::read_to_string(harbor.folder.join(name)).unwrap(), code, "{name}");
    }
}

#[test]
fn the_command_answers_one_line_for_each_request() {
    let harbor = harbor("command");
    let mut server = Command::new(env!("CARGO_BIN_EXE_codemozo"))
        .args(["mcp", "--map"])
        .arg(harbor.folder.join(store::FILE))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let messages = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "breaks", "arguments": { "name": "book_berth" } } }),
    ];
    let mut input = server.stdin.take().unwrap();
    for m in &messages {
        writeln!(input, "{m}").unwrap();
    }
    drop(input);
    let out = server.wait_with_output().unwrap();
    assert!(out.status.success());
    let replies: Vec<Value> = String::from_utf8(out.stdout).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1]["id"], 2);
    assert!(replies[1]["result"]["content"][0]["text"].as_str().unwrap().contains("harbor-kit"));
}

/// The last answer of the server, started in `here` with the folders that the editor has open
fn started_in(here: &Path, open: &str, tool: &str, arguments: Value) -> String {
    let mut server = Command::new(env!("CARGO_BIN_EXE_codemozo"))
        .arg("mcp")
        .current_dir(here)
        .env_remove("CODEMOZO_MAP")
        .env("WORKSPACE_FOLDER_PATHS", open)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
    writeln!(server.stdin.take().unwrap(), "{call}").unwrap();
    let out = server.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
}

/// Cursor starts the server in the home folder, and says in `WORKSPACE_FOLDER_PATHS` which project is open.
#[test]
fn the_project_that_is_open_in_cursor_is_the_working_folder() {
    let harbor = harbor("cursor");
    let home = harbor.folder.join("home");
    let [boats, cars] = ["boats, old", "cars"].map(|f| home.join(f));
    for (project, name) in [(&boats, "sail"), (&cars, "drive")] {
        std::fs::create_dir_all(project.join("app")).unwrap();
        std::fs::write(project.join("app/main.py"), format!("def {name}():\n    return 1\n")).unwrap();
    }
    let open = |folders: &[&PathBuf]| folders.iter().map(|f| f.to_str().unwrap()).collect::<Vec<_>>().join(",");
    // Each project gets a map of its own, and nothing is written in the home folder.
    for project in [&boats, &cars] {
        let made = started_in(&home, &open(&[project]), "index", json!({ "folders": ["."] }));
        assert!(made.contains(&format!("Wrote {}", project.join(store::FILE).display())), "{made}");
    }
    assert!(!home.join(store::FILE).exists());
    assert!(started_in(&home, &open(&[&cars]), "find", json!({ "name": "drive" })).contains("main.py"));
    assert!(!started_in(&home, &open(&[&cars]), "find", json!({ "name": "sail" })).contains("main.py"));
    // With several folders open, the first one counts.
    assert!(started_in(&home, &open(&[&cars, &boats]), "find", json!({ "name": "drive" })).contains("main.py"));
    // A server that was started inside the project stays where it is.
    started_in(&boats.join("app"), &open(&[&boats]), "index", json!({ "folders": ["."] }));
    assert!(boats.join("app").join(store::FILE).exists());
    // No project, or one that is gone, changes nothing.
    for open in ["", "/no/such/folder"] {
        let status = started_in(&cars, open, "status", json!({}));
        assert!(status.contains(&*cars.join(store::FILE).to_string_lossy()), "{status}");
    }
}
