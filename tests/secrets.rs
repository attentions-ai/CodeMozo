//! What looks like a password: found, counted, and hidden when the user asks. All values here are
//! invented. A known shape is put together from two pieces, so that nobody takes it for a real key.

mod packed;

use codemozo::mcp::Server;
use codemozo::secrets::{HIDDEN, find, hide, hide_output};
use codemozo::store;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[test]
fn a_value_beside_a_name() {
    assert_eq!(hide("API_KEY = \"harbor-4472\"\n", false), "API_KEY = \"[hidden]\"\n");
    assert_eq!(hide("const apiKey = 'harbor-4472';", false), "const apiKey = '[hidden]';");
    assert_eq!(hide("let secret: &str = \"harbor-4472\";", false), "let secret: &str = \"[hidden]\";");
    assert_eq!(hide("password := `harbor-4472`", false), "password := `[hidden]`");
    assert_eq!(hide("{\"access_key\": \"harbor-4472\", 'secret' => 'tide-1'}", false), "{\"access_key\": \"[hidden]\", 'secret' => '[hidden]'}");
}

#[test]
fn a_default_and_a_call() {
    assert_eq!(
        hide("def pay(key, password=\"tide-4474\"): dock(token='tide-4476')", false),
        "def pay(key, password=\"[hidden]\"): dock(token='[hidden]')"
    );
}

#[test]
fn a_line_of_settings() {
    assert_eq!(hide("DB_PASSWORD=tide-4471\nPORT=5432\n", true), "DB_PASSWORD=[hidden]\nPORT=5432\n");
    assert_eq!(hide("export DB_PASSWORD='tide-4471'\r\nPORT=5432\r\n", true), "export DB_PASSWORD='[hidden]'\r\nPORT=5432\r\n");
    assert_eq!(hide("db.password = tide-4471\n", true), "db.password = [hidden]\n");
}

#[test]
fn a_line_of_compose() {
    assert_eq!(hide("      DB_PASSWORD: tide-4477\n", true), "      DB_PASSWORD: [hidden]\n");
    assert_eq!(hide("      - DB_PASSWORD=tide-4477\n", true), "      - DB_PASSWORD=[hidden]\n");
}

/// Quotes around the name and the value stay both, or the file cannot be read any more.
#[test]
fn quotes_around_a_whole_setting() {
    for (text, want) in [
        ("- \"DB_PASSWORD=tide-4477\"\n", "- \"DB_PASSWORD=[hidden]\"\n"),
        ("- 'DB_PASSWORD=tide-4477'\n", "- 'DB_PASSWORD=[hidden]'\n"),
        ("- \"DB_PASSWORD: tide-4477\" # one\n", "- \"DB_PASSWORD: [hidden]\" # one\n"),
        ("- \"DB_PASSWORD=tide-4477 #2\"\n", "- \"DB_PASSWORD=[hidden] #2\"\n"),
        ("- \"DB_PASSWORD=tide\\\"4477\"\n", "- \"DB_PASSWORD=[hidden]\"\n"),
        ("- 'DB_PASSWORD=tide''4477'\n", "- 'DB_PASSWORD=[hidden]'\n"),
        ("- \"DB_PASSWORD='tide-4477'\"\n", "- \"DB_PASSWORD='[hidden]'\"\n"),
        ("- \"DB_PASSWORD=tide-4477\n", "- \"DB_PASSWORD=[hidden]\n"),
        ("\"DB_PASSWORD\": \"tide-4477\"\n", "\"DB_PASSWORD\": \"[hidden]\"\n"),
    ] {
        assert_eq!(hide(text, true), want, "{text}");
    }
}

/// Hiding a password leaves the services and the links of the file.
#[test]
fn a_compose_file_with_quotes_stays_in_the_map() {
    let shop = Shop::new("quoted-setting");
    shop.write("compose.yaml", "services:\n  desk:\n    image: desk\n    environment:\n      - \"DB_PASSWORD=harbor-4471\"\n");
    shop.run(&["index", "shop", "--no-password"]);
    let answer = shop.run(&["context", "desk.DB_PASSWORD"]);
    assert!(answer.contains("compose.yaml"), "{answer}");
}

#[test]
fn a_line_of_json() {
    assert_eq!(hide("  \"password\": \"tide-4477\",\n", true), "  \"password\": \"[hidden]\",\n");
    assert_eq!(hide("  \"js-tokens\": \"^10.0.0\",\n", true), "  \"js-tokens\": \"^10.0.0\",\n");
    assert_eq!(hide("- name: API_KEY\n  value: \"tide-4477\" # one\n", true), "- name: API_KEY\n  value: \"[hidden]\" # one\n");
}

/// The map keeps the names of settings. A password that stands where a name belongs is not one.
#[test]
fn a_password_in_the_place_of_a_name() {
    let shop = Shop::new("no-name");
    shop.write(
        "compose.yaml",
        "services:\n  desk:\n    image: desk\n    environment:\n      - PORT\n      - TIDE_LEVEL=2\n      - postgres://crew:harbor-6601@db/berths\n      \
         - postgres://crew:harbor-6602@db/berths?ssl=off\n      - DB_PASSWORD harbor-6603\n      - \"DB_PASSWORD: harbor-6604\"\n  \
         bell:\n    image: bell\n    environment:\n      BELL_TONE: low\n      \"redis://:harbor-6605@db\": x\n",
    );
    shop.write(
        "k8s/desk.yaml",
        "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: tides}\ndata:\n  \"postgres://crew:harbor-6606@db/x\": x\n  nginx.conf: x\n---\n\
         apiVersion: apps/v1\nkind: Deployment\nmetadata: {name: rope}\nspec:\n  template:\n    spec:\n      containers:\n        - name: rope\n          image: rope\n          \
         env:\n            - name: postgres://crew:harbor-6607@db/x\n              value: x\n            - name: ROPE_LENGTH\n              value: x\n",
    );
    shop.write("appsettings.json", "{\"Main Db\": \"x\", \"postgres://crew:harbor-6608@db/x\": \"x\"}\n");
    shop.run(&["index", "shop"]);
    let db = store::open(&shop.map()).unwrap();
    let names: Vec<String> = db.prepare("SELECT name FROM symbol").unwrap().query_map([], |r| r.get(0)).unwrap().map(|n| n.unwrap()).collect();
    let kept: Vec<_> = names.iter().filter(|n| n.contains("harbor-66")).collect();
    assert!(kept.is_empty(), "{kept:?}");
    for name in ["desk.PORT", "desk.TIDE_LEVEL", "bell.BELL_TONE", "tides.nginx.conf", "rope.ROPE_LENGTH", "Main Db"] {
        assert!(names.iter().any(|n| n == name), "{name} is not in {names:?}");
    }
}

/// Kubernetes writes the name and the value on two lines.
#[test]
fn a_name_and_its_value_on_two_lines() {
    assert_eq!(
        hide("- name: DB_PASSWORD\n  value: tide-4477\n- name: PORT\n  value: tide-4478\n", true),
        "- name: DB_PASSWORD\n  value: [hidden]\n- name: PORT\n  value: tide-4478\n"
    );
}

#[test]
fn a_type_between() {
    assert_eq!(hide("password: Optional[str] = \"tide-4474\"", false), "password: Optional[str] = \"[hidden]\"");
    assert_eq!(hide("const password string = \"tide-4474\"", false), "const password string = \"[hidden]\"");
    assert_eq!(hide("env[\"PASSWORD\"] = f\"tide-4474\"", false), "env[\"PASSWORD\"] = f\"[hidden]\"");
}

/// Code that looks for a key is not one, and neither is a mark without its end.
#[test]
fn the_mark_of_a_key_alone() {
    let text = concat!("if \"-----BEGIN PRIVATE", " KEY-----\" in text:\n    return 1\n");
    assert_eq!(hide(text, false), text);
}

/// The words before a command, as `NAME=value command`, and its options
#[test]
fn a_command() {
    assert_eq!(hide("run: API_TOKEN=tide-4478 pytest tests\n", true), "run: API_TOKEN=[hidden] pytest tests\n");
    assert_eq!(hide("mysql --password=tide-4478 --port=3306\n", true), "mysql --password=[hidden] --port=3306\n");
    assert_eq!(hide("curl \"$URL?token=tide-4478\"\n", true), "curl \"$URL?token=[hidden]\"\n");
}

#[test]
fn a_name_inside_a_text() {
    assert_eq!(hide("var db = \"Server=pier;Password=tide-4478;Port=1\";", false), "var db = \"Server=pier;Password=[hidden];Port=1\";");
    let code = "pay(password=user.password1, token=token_2)";
    assert_eq!(hide(code, false), code, "outside a text, a name is code");
}

#[test]
fn a_known_shape_in_a_sentence() {
    let text = concat!("# use sk-", "abcdefgh12345678 here");
    assert_eq!(hide(text, false), "# use [hidden] here");
    let text = concat!("x = 'AK", "IAABCDEFGHIJ234567'");
    assert_eq!(hide(text, false), "x = '[hidden]'");
    let text = concat!("task-", "abcdefgh12345678");
    assert_eq!(hide(text, false), text, "`sk-` inside a word is no key");
}

#[test]
fn the_password_of_an_address() {
    assert_eq!(hide("\"postgres://crew:tide4479@db/ships\"", false), "\"postgres://crew:[hidden]@db/ships\"");
    for text in ["\"http://db:5432/ships\"", "\"postgres://crew:${PASSWORD}@db/ships\"", "\"https://host/a:b@c\"", "f\"postgres://{user}:{password}@db\""] {
        assert_eq!(hide(text, false), text);
    }
}

#[test]
fn a_quote_inside() {
    assert_eq!(hide(r#"password = "ab\"cd12" + x"#, false), r#"password = "[hidden]" + x"#);
}

#[test]
fn harmless() {
    for text in [
        "token_type = \"bearer\"",
        "PASSWORD_FIELD = \"password\"",
        "label = \"Your password 1\"",
        "password = \"${DB_PASSWORD_1}\"",
        "secret = os.getenv(\"SECRET_1\")",
        "password: str = None",
        "passwords = [\"a1b2c3d4\"]",
        "if password == \"\": pass",
    ] {
        assert_eq!(hide(text, false), text);
    }
    for text in ["DB_PASSWORD=${OTHER_1}\n", "DB_PASSWORD=\n", "secretRef: harbor\n", "password: {{ .Values.p1 }}\n"] {
        assert_eq!(hide(text, true), text);
    }
}

/// What public code is full of, and what is no password
#[test]
fn harmless_in_public_code() {
    for text in [
        "\"js-tokens\": \"^10.0.0\"",
        "\"token\": \"1.20.3\"",
        "\"@tokenizer/token\": \"0.3.0-beta1\"",
        "\"berth/api_token.py\": \"95d91b3b7b5e3dcb\"",
        "    role: to moor, pass :data:`pier.BERTH1`",
        "secret_date = \"****/**/**\"",
        "url = \"http://user:pass@pier/ships\"",
        "url = \"http://username:password@pier/ships\"",
        "url = \"http://user:***@pier/ships\"",
        "url = \"http://USER:PASS@pier/ships\"",
        concat!("add(\"-----BEGIN PRIVATE", " KEY-----\")\nadd(encode(key.bytes, 64))\nadd(\"-----END PRIVATE", " KEY-----\")\n"),
    ] {
        assert_eq!(hide(text, false), text);
        assert_eq!(hide(text, true), text);
    }
    for text in ["max_tokens: 100000\n", "MAX_TOKENS=128000\n"] {
        assert_eq!(hide(text, true), text);
    }
    assert_eq!(hide("DB_PASSWORD=100000\n", true), "DB_PASSWORD=[hidden]\n");
}

/// A known limit, which the design names: words around a value say nothing.
#[test]
fn a_plain_sentence_is_not_found() {
    assert!(find("# the password is tide-4473", false).is_empty());
}

#[test]
fn a_private_key_keeps_its_lines() {
    let text = concat!("A = 1\n-----BEGIN RSA PRIVATE", " KEY-----\nharborAAA1\nharborBBB2\nharborCCC3\nharborDDD4\n-----END RSA PRIVATE", " KEY-----\nB = 2\n");
    let hidden = hide(text, false);
    assert_eq!(hidden.lines().count(), text.lines().count());
    assert!(!hidden.contains("harbor"));
    assert!(hidden.starts_with(concat!("A = 1\n-----BEGIN RSA PRIVATE", " KEY-----\n[hidden]\n")));
    assert!(hidden.ends_with(concat!("-----END RSA PRIVATE", " KEY-----\nB = 2\n")));
    assert_eq!(find(text, false).len(), 1, "one key is one value");
}

#[test]
fn hiding_twice_changes_nothing() {
    let once = hide("password = \"tide-4474\"\nDB = \"x://a:tide4479@b\"", false);
    assert_eq!(hide(&once, false), once);
    assert_eq!(once.matches(HIDDEN).count(), 2);
}

#[test]
fn letters_of_any_language() {
    assert_eq!(hide("# ключ é\npassword = \"тайна-4474\" # é", false), "# ключ é\npassword = \"[hidden]\" # é");
}

#[test]
fn it_says_the_line_and_the_name_and_not_the_value() {
    let found = find("a = 1\nAPI_KEY = \"harbor-4472\"\n", false);
    assert_eq!((found.len(), found[0].line, found[0].name.as_deref()), (1, 2, Some("API_KEY")));
    assert!(!format!("{found:?}").contains("harbor"));
}

// ---------- a repository, its map, and what the user chose ----------

/// A key of a known shape, as two pieces
const KEY: &str = concat!("sk-", "harborINVENTED4475");
/// The values of the repository `shop` that are found
const VALUES: [&str; 9] =
    ["harbor-4471", "harbor-4472", "harbor-4474", KEY, "harbor-4476", "harbor-4477", "harbor-4478", "harbor-4479", "harbor-4480"];

/// The values that a text holds
fn seen(text: &str) -> Vec<&'static str> {
    VALUES.into_iter().filter(|v| text.contains(v)).collect()
}

struct Shop(PathBuf);

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(folder: &Path, args: &[&str]) {
    let who = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"];
    let out = Command::new("git").arg("-C").arg(folder).args(who).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn said(out: Output) -> String {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

impl Shop {
    /// The invented repository `shop`, with a password in each place that code has for one, and no map
    fn new(test: &str) -> Shop {
        let folder = std::env::temp_dir().join(format!("codemozo-secrets-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let shop = Shop(folder);
        shop.write(".env", "DB_PASSWORD=harbor-4471\n");
        shop.write(
            "pay.py",
            &format!(
                "import os\n\nAPI_KEY = \"harbor-4472\"\n\n\ndef pay(ship, password=\"harbor-4474\"):\n    \"\"\"Pays with {KEY} at the pier\"\"\"\n    \
                 return dock(ship, API_KEY, os.getenv(\"DB_PASSWORD\"), token=\"harbor-4476\")\n\n\ndef dock(ship, key, word, token):\n    return ship\n"
            ),
        );
        shop.write("docker-compose.yml", "services:\n  db:\n    image: postgres\n    environment:\n      DB_PASSWORD: harbor-4477\n");
        shop.write(".github/workflows/test.yml", "jobs:\n  test:\n    steps:\n      - run: pytest tests/test_pay.py --token=harbor-4478\n");
        shop.write("tests/test_pay.py", "from pay import pay\n\n\ndef test_pay():\n    assert pay(1)\n");
        shop.write(
            "buoy.py",
            "import requests\n\n\nclass Buoy:\n    api_key = \"harbor-4480\"\n\n    def ring(self):\n        \
             return requests.get(\"https://crew:harbor-4479@pier.example.com/ships\")\n\n\ndef tie():\n    return Buoy().ring()\n",
        );
        git(&shop.code(), &["init", "--quiet"]);
        shop.keep();
        shop
    }

    /// Commits everything as it is. A question refreshes the map for a change that is committed.
    fn keep(&self) {
        git(&self.code(), &["add", "--all"]);
        git(&self.code(), &["commit", "--quiet", "--message", "a change"]);
    }

    fn code(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.code().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn command(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_codemozo")).args(args).current_dir(&self.0).env("CODEMOZO_REFRESH", "60").output().unwrap()
    }

    fn run(&self, args: &[&str]) -> String {
        said(self.command(args))
    }

    /// What a tool answers to an assistant
    fn tool(&self, name: &str, arguments: Value) -> String {
        let call = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
        let reply = Server::new(self.0.clone(), None).reply(&call.to_string()).unwrap();
        let reply: Value = serde_json::to_value(reply).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{name}: {reply}");
        reply["result"]["content"][0]["text"].as_str().unwrap().to_string()
    }

    /// The row of the map that keeps the choice
    fn chosen(&self) -> Option<String> {
        let db = store::open(&self.map()).unwrap();
        db.query_row("SELECT value FROM made WHERE name = 'hide_passwords'", [], |r| r.get(0)).ok()
    }

    fn hides(&self) -> bool {
        store::hides_passwords(&store::open(&self.map()).unwrap())
    }
}

#[test]
fn the_choice_stays_after_a_plain_index() {
    let shop = Shop::new("plain");
    shop.run(&["index", "shop"]);
    assert!(!shop.hides(), "nothing is hidden unless the user asks");
    shop.run(&["index", "--no-password"]);
    assert!(shop.hides());
    shop.run(&["index"]);
    assert!(shop.hides());
    shop.run(&["index", "shop", "--read-all"]);
    assert!(shop.hides());
}

#[test]
fn the_choice_stays_after_a_refresh() {
    let shop = Shop::new("refresh");
    shop.run(&["index", "shop", "--no-password"]);
    shop.write("pay.py", "def pay(password=\"harbor-4474\"):\n    return moor()\n\n\ndef moor():\n    return 1\n");
    shop.keep();
    let answer = shop.run(&["breaks", "moor"]);
    assert!(answer.contains("pay"), "the map was refreshed: {answer}");
    assert!(shop.hides());
}

#[test]
fn show_password_takes_it_back() {
    let shop = Shop::new("back");
    shop.run(&["index", "shop", "--no-password"]);
    shop.run(&["index", "--show-password"]);
    assert!(!shop.hides());
    shop.run(&["index"]);
    assert!(!shop.hides());
}

#[test]
fn both_options_are_refused() {
    let shop = Shop::new("both");
    let out = shop.command(&["index", "shop", "--no-password", "--show-password"]);
    assert!(!out.status.success());
    assert!(!shop.map().exists());
}

/// A map of 0.1.7 has no such row. A map of another version keeps its choice when it is made again.
#[test]
fn a_map_of_another_version() {
    let shop = Shop::new("older");
    shop.run(&["index", "shop", "--no-password"]);
    let change = |sql: &str| rusqlite::Connection::open(shop.map()).unwrap().execute_batch(sql).unwrap();
    change("PRAGMA user_version = 6");
    shop.run(&["index", "shop"]);
    assert!(shop.hides());
    change("DELETE FROM made WHERE name = 'hide_passwords'");
    assert_eq!(shop.chosen(), None);
    assert!(!shop.hides());
    shop.run(&["index"]);
    assert!(!shop.hides());
}

#[test]
fn the_map_holds_none_when_they_are_hidden() {
    let shop = Shop::new("bytes");
    let holds = || {
        let bytes = std::fs::read(shop.map()).unwrap();
        VALUES.iter().filter(|v| bytes.windows(v.len()).any(|w| w == v.as_bytes())).count()
    };
    shop.run(&["index", "shop"]);
    assert_eq!(holds(), 1, "the map keeps the first line of a description");
    shop.run(&["index", "--no-password"]);
    assert_eq!(holds(), 0);
}

// ---------- the answers ----------

#[test]
fn nothing_is_hidden_without_the_option() {
    let shop = Shop::new("shown");
    shop.run(&["index", "shop"]);
    let answer = shop.run(&["context", "pay.py::pay", "--code"]);
    assert_eq!(seen(&answer), ["harbor-4474", KEY, "harbor-4476", "harbor-4478"], "{answer}");
    assert!(!answer.contains("hidden"), "{answer}");
    assert!(shop.run(&["context", "DB_PASSWORD", "--code"]).contains("DB_PASSWORD=harbor-4471"));
    let answer = shop.run(&["like", "buoy", "--code"]);
    assert_eq!(seen(&answer), ["harbor-4479", "harbor-4480"], "{answer}");
    assert!(!answer.contains("hidden"), "{answer}");
    let answer: Value = serde_json::from_str(&shop.run(&["context", "pay.py::pay", "--code", "--json"])).unwrap();
    assert!(answer.get("hidden").is_none());
}

#[test]
fn an_answer_says_how_many_it_hides() {
    let shop = Shop::new("count");
    shop.run(&["index", "shop", "--no-password"]);
    let answer = shop.run(&["context", "pay.py::pay", "--code"]);
    assert!(answer.contains("password=\"[hidden]\"") && answer.contains("Pays with [hidden] at the pier"), "{answer}");
    assert!(answer.contains("\n5 values hidden\n"), "{answer}");
    let answer = shop.run(&["context", "DB_PASSWORD", "--code"]);
    assert!(answer.contains("DB_PASSWORD=[hidden]"), "{answer}");
    let answer = shop.run(&["context", "docker-compose.yml:5", "--code"]);
    assert!(answer.contains("DB_PASSWORD: [hidden]") && answer.contains("\n1 value hidden\n"), "{answer}");
    let answer = shop.run(&["like", "buoy", "--code"]);
    assert!(answer.contains("api_key = \"[hidden]\"") && answer.contains("\n2 values hidden\n"), "{answer}");
    let answer: Value = serde_json::from_str(&shop.run(&["context", "pay.py::pay", "--code", "--json"])).unwrap();
    assert_eq!(answer["hidden"], 5);
    let answer: Value = serde_json::from_str(&shop.run(&["like", "buoy", "--code", "--json"])).unwrap();
    assert_eq!(answer["hidden"], 2);
    // The size that the answer gives counts the new line too.
    let answer = shop.run(&["context", "pay.py::pay", "--code"]);
    assert!(answer.contains(&format!(": {} characters,", answer.chars().count())), "{answer}");
}

/// Every command and every tool, about every place that holds a value
#[test]
fn no_answer_shows_one() {
    let shop = Shop::new("none");
    shop.run(&["index", "shop", "--no-password"]);
    let names = ["pay.py::pay", "pay.py::dock", "API_KEY", "DB_PASSWORD", "shop/.env:1", "docker-compose.yml:5", "Buoy", "ring", "tie"];
    let check = |what: String, answer: String| {
        assert_eq!(seen(&answer), [""; 0], "{what}: {answer}");
    };
    for name in names {
        for args in [
            &["context", name, "--code"][..],
            &["context", name, "--code", "--json"],
            &["context", name],
            &["breaks", name, "--proof"],
            &["breaks", name, "--json"],
            &["tests", name],
            &["tests", name, "--json"],
        ] {
            check(args.join(" "), shop.run(args));
        }
        check(format!("tool context {name}"), shop.tool("context", json!({ "name": name, "code": true })));
        check(format!("tool breaks {name}"), shop.tool("breaks", json!({ "name": name })));
        check(format!("tool tests {name}"), shop.tool("tests", json!({ "name": name })));
    }
    for args in [
        &["like", "buoy", "--code"][..],
        &["like", "buoy", "--code", "--json"],
        &["search", "pays at the pier"],
        &["search", "pays at the pier", "--json"],
        &["links"],
        &["status"],
        &["status", "--json"],
        &["index"],
    ] {
        check(args.join(" "), shop.run(args));
    }
    check("tool like".into(), shop.tool("like", json!({ "name": "buoy", "code": true })));
    check("tool search".into(), shop.tool("search", json!({ "words": "pays at the pier" })));
    for tool in ["links", "questions", "status", "index", "view"] {
        check(format!("tool {tool}"), shop.tool(tool, json!({})));
    }
    shop.run(&["view", "--page", "page.html"]);
    check("the page".into(), packed::whole(&std::fs::read_to_string(shop.0.join("page.html")).unwrap()));
}

#[test]
fn line_numbers_stay() {
    let shop = Shop::new("lines");
    let key = concat!("-----BEGIN PRIVATE", " KEY-----\nharborAAA1\nharborBBB2\nharborCCC3\n-----END PRIVATE", " KEY-----");
    shop.write("pier.py", &format!("KEY = \"\"\"{key}\"\"\"\n\n\ndef sail():\n    return KEY\n"));
    shop.run(&["index", "shop"]);
    let before = shop.run(&["context", "sail", "--code"]);
    assert!(before.contains("    8  def sail():"), "{before}");
    shop.run(&["index", "--no-password"]);
    assert_eq!(shop.run(&["context", "sail", "--code"]), before);
    assert!(!shop.run(&["context", "pier.py:1", "--code"]).contains("harborAAA1"));
}

// ---------- what the user is told ----------

const TOLD: &str = "\
9 values in your code look like passwords or keys, and 1 more in tests. Answers with code can show them.
See where they are:  codemozo passwords
Hide them:           codemozo index --no-password
";

/// The shop with one more value, in a test
fn with_a_test(test: &str) -> Shop {
    let shop = Shop::new(test);
    shop.write("tests/test_pay.py", "from pay import pay\n\n\ndef test_pay():\n    assert pay(1, password=\"harbor-4471\")\n");
    shop
}

#[test]
fn index_says_how_many() {
    let shop = with_a_test("told");
    let answer = shop.run(&["index", "shop"]);
    assert!(answer.ends_with(TOLD), "{answer}");
    let answer = shop.run(&["index", "--no-password"]);
    assert!(answer.ends_with("9 values in your code look like passwords or keys, and 1 more in tests. Answers hide them.\n"), "{answer}");
    assert!(shop.run(&["status"]).contains("\nAnswers hide what looks like a password or a key\n"));
    shop.run(&["index", "--show-password"]);
    assert!(!shop.run(&["status"]).contains("password"));
    // The commands name the map when it is not the usual one.
    let answer = shop.run(&["index", "shop", "--map", "other.db"]);
    assert!(answer.contains("codemozo passwords --map other.db\n") && answer.contains("codemozo index --no-password --map other.db\n"), "{answer}");
}

#[test]
fn index_says_nothing_when_there_are_none() {
    let shop = Shop::new("clean");
    for file in [".env", "pay.py", "docker-compose.yml", "buoy.py", ".github/workflows/test.yml"] {
        shop.write(file, "");
    }
    assert!(!shop.run(&["index", "shop"]).contains("password"));
    assert_eq!(shop.run(&["passwords"]), "Nothing in this map looks like a password or a key\n");
    shop.write(".env", "DB_PASSWORD=harbor-4471\n");
    let answer = shop.run(&["index"]);
    assert!(answer.contains("\n1 value in your code looks like a password or a key. Answers with code can show it.\n"), "{answer}");
}

#[test]
fn passwords_lists_places_and_no_value() {
    let shop = with_a_test("places");
    shop.run(&["index", "shop"]);
    let answer = shop.run(&["passwords"]);
    assert_eq!(
        answer,
        "\
shop/.env:1  DB_PASSWORD
shop/.github/workflows/test.yml:4  token
shop/buoy.py:5  api_key
shop/buoy.py:8  an address with a password
shop/docker-compose.yml:5  DB_PASSWORD
shop/pay.py:3  API_KEY
shop/pay.py:6  password
shop/pay.py:7  the form of a key
shop/pay.py:8  token
shop/tests/test_pay.py:5  password  (test)

9 values in your code look like passwords or keys, and 1 more in tests. Answers with code can show them.
Hide them:           codemozo index --no-password
"
    );
    let json: Value = serde_json::from_str(&shop.run(&["passwords", "--json"])).unwrap();
    assert_eq!(json["hidden"], false);
    assert_eq!(json["places"][0], json!({ "repository": "shop", "file": ".env", "line": 1, "name": "DB_PASSWORD", "test": false }));
    assert_eq!(seen(&json.to_string()), [""; 0]);
    shop.run(&["index", "--no-password"]);
    assert!(shop.run(&["passwords"]).ends_with(" Answers hide them.\n"));
}

/// The assistant tells the user, and the user decides.
#[test]
fn a_tool_gives_the_count_and_no_place() {
    let shop = with_a_test("assistant");
    shop.run(&["index", "shop"]);
    let answer = shop.tool("index", json!({}));
    let told = "Tell the user, who decides: `codemozo passwords` lists them, and `codemozo index --no-password` hides them in every answer";
    assert!(answer.contains("look like passwords or keys") && answer.contains(told), "{answer}");
    assert!(!answer.contains("pay.py"), "{answer}");
    // Whatever it asks for, the choice stays as it was.
    shop.tool("index", json!({ "no_password": true, "hide": true }));
    assert!(!shop.hides());
    shop.run(&["index", "--no-password"]);
    let answer = shop.tool("index", json!({ "show_password": true, "hide": false }));
    assert!(shop.hides() && answer.contains("Answers hide them.") && !answer.contains("Tell the user"), "{answer}");
    let list = Server::new(shop.0.clone(), None).reply(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string()).unwrap();
    assert!(!list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "passwords"));
}

/// The map knows which files of code are tests. A file of data is one by its folder.
#[test]
fn a_file_of_data_can_be_of_tests() {
    let shop = Shop::new("data");
    for file in ["tests/data.json", "src/jvmTest/data.json", "e2e/data.json", "latest/data.json"] {
        shop.write(file, "{ \"password\": \"harbor-4471\" }\n");
    }
    shop.run(&["index", "shop"]);
    let answer = shop.run(&["passwords"]);
    for (file, end) in [("tests/data.json", "  (test)"), ("src/jvmTest/data.json", "  (test)"), ("e2e/data.json", "  (test)"), ("latest/data.json", "")] {
        assert!(answer.contains(&format!("shop/{file}:1  password{end}\n")), "{file}: {answer}");
    }
}

#[test]
fn files_that_are_gone_or_not_utf8() {
    let shop = Shop::new("odd");
    std::fs::write(shop.code().join("old.py"), b"# caf\xe9\nPASSWORD = \"harbor-4471\"\n").unwrap();
    shop.run(&["index", "shop"]);
    std::fs::remove_file(shop.code().join("pay.py")).unwrap();
    let answer = shop.run(&["passwords"]);
    assert!(answer.contains("shop/old.py:2  PASSWORD\n") && !answer.contains("pay.py"), "{answer}");
}

// ---------- what the review found ----------

/// No part of a value stays, whatever quotes and signs are in it.
#[test]
fn no_tail_of_a_value_stays() {
    for (text, hidden) in [
        ("P_PASSWORD='tide-1a''s-tail'\n", "P_PASSWORD='[hidden]'\n"),
        ("P_PASSWORD='tide-1a'\\''tail'\n", "P_PASSWORD='[hidden]'\n"),
        ("P_PASSWORD=\"tide-1a\"tail\n", "P_PASSWORD=[hidden]\n"),
        ("P_PASSWORD='tide-1a #tail'\n", "P_PASSWORD='tide-1a #tail'\n"),
        ("A_URL=Server=x;Password=tide-1a,tail;Port=1\n", "A_URL=Server=x;Password=[hidden];Port=1\n"),
        ("run --password=tide-1a,tail now\n", "run --password=[hidden] now\n"),
    ] {
        assert_eq!(hide(text, true), hidden);
    }
    for (text, hidden) in [
        ("password = @\"tide-1a\"\"tail\";", "password = @\"[hidden]\";"),
        ("db = \"Server=a;Password=tide-1a'tail;X=1\"", "db = \"Server=a;Password=[hidden];X=1\""),
        ("password = \"\"\"tide-1a\"\"\"", "password = \"\"\"[hidden]\"\"\""),
        ("secret = \"tide-1a\" \"tail\"", "secret = \"[hidden]\" \"[hidden]\""),
        ("secret = \"tide-1a\" + \\\n    \"tail\"\nx = \"y\"", "secret = \"[hidden]\" + \\\n    \"[hidden]\"\nx = \"y\""),
        ("secret = 'tide-1a'\n    + 'tail';", "secret = '[hidden]'\n    + '[hidden]';"),
    ] {
        assert_eq!(hide(text, false), hidden);
        assert_eq!(find(text, false).iter().filter(|f| !f.part).count(), 1, "one value: {text}");
    }
    // The next line is its own.
    let yaml = "password: \"tide-1a\"\n\"other\": \"x\"\n";
    assert_eq!(hide(yaml, true), "password: \"[hidden]\"\n\"other\": \"x\"\n");
}

#[test]
fn code_and_numbers_are_not_eaten() {
    for text in ["  \"max_tokens\": 128000,\n", "  \"tokens\": [1,2,3],\n"] {
        assert_eq!(hide(text, true), text);
    }
    // The name of a template is no name of a setting.
    let text = "val part = Regex(\";(?:$TOKEN=(?:$TOKEN|$QUOTED1))?\")";
    assert_eq!(hide(text, false), text);
    let text = "const re = /'/; login(user, token=getToken1(user), 'x')";
    assert_eq!(hide(text, false), text);
}

#[test]
fn a_private_key_in_pieces() {
    let text = concat!("KEY = (\"-----BEGIN PRIVATE", " KEY-----\\n\"\n  \"harborAAA1harborAAA1\\n\" +\n  \"harbor+B2=\\n\"\n  \"-----END PRIVATE", " KEY-----\")\n");
    let hidden = concat!("KEY = (\"-----BEGIN PRIVATE", " KEY-----\\n\"\n  \"[hidden]\\n\" +\n  \"\\n\"\n  \"-----END PRIVATE", " KEY-----\")\n");
    assert_eq!(hide(text, false), hidden);
    let text = concat!("-----BEGIN PGP PRIVATE", " KEY BLOCK-----\nVersion: GnuPG v2.0 (GNU/Linux)\n\nharborAAA1harborAAA1\n-----END PGP PRIVATE", " KEY BLOCK-----\n");
    assert!(!hide(text, false).contains("harbor"));
}

/// A line of generated code can be very long. The time must grow with it, and not with its square.
#[test]
fn a_very_long_line_is_quick() {
    let began = std::time::Instant::now();
    for (one, times) in [
        ("{\\\"a\\\":1},", 100_000),
        ("\\\"'", 200_000),
        ("a=\"b\",", 150_000),
        ("=", 1_000_000),
        ("sk-", 300_000),
        ("://a:b", 150_000),
        ("a:", 400_000),
        (concat!("-----BEGIN PRIVATE", " KEY-----"), 20_000),
    ] {
        let text = format!("var x=\"{}\";", one.repeat(times));
        find(&text, false);
        find(&text, true);
    }
    assert!(began.elapsed().as_secs() < 30, "{:?}", began.elapsed());
}

/// The map takes names and descriptions out of the code, and cuts them. None may hold a value.
#[test]
fn what_the_map_takes_from_the_code() {
    let shop = Shop::new("taken");
    let long = "word ".repeat(37);
    shop.write(
        "pier.py",
        &format!(
            "import requests\nfrom fastapi import FastAPI\n\napp = FastAPI()\n\n\n\
             def quay():\n    \"\"\"password = \"harbor-4471\" \"\"\"\n    return requests.get(\"http://crew:harbor-4472@pier:8000/berths\")\n\n\n\
             def slip():\n    \"\"\"{long} password = \"harbor-4474-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" \"\"\"\n    return requests.get(\"http://pier:8000/berths/{KEY}/x\")\n\n\n\
             @app.get(\"/ships?token=harbor-4476\")\ndef ships():\n    return 1\n"
        ),
    );
    let all = |shop: &Shop| {
        let mut text = String::new();
        for args in [&["search", "password quay slip word"][..], &["search", "ships"], &["context", "slip"], &["context", "slip", "--json"], &["breaks", "slip", "--json"]] {
            text += &shop.run(args);
        }
        text += &shop.tool("questions", json!({}));
        text += &shop.tool("search", json!({ "words": "password quay slip word" }));
        for file in ["codemozo.db", "codemozo.db.facts"] {
            text += &String::from_utf8_lossy(&std::fs::read(shop.0.join(file)).unwrap());
        }
        text
    };
    shop.run(&["index", "shop"]);
    assert!(!seen(&all(&shop)).is_empty());
    shop.run(&["index", "--no-password"]);
    let text = all(&shop);
    assert_eq!(seen(&text), [""; 0]);
    assert!(text.contains("crew:[hidden]@pier:8000"), "the question is still asked");
    // Turned back, everything is as it was.
    shop.run(&["index", "--show-password"]);
    assert!(!seen(&all(&shop)).is_empty());
}

/// An answer that was given under the one name counts under the other.
#[test]
fn an_answer_stays_when_its_address_is_hidden() {
    let shop = Shop::new("answer");
    shop.write("pier.py", "import requests\n\n\ndef quay():\n    return requests.get(\"http://crew:harbor-4472@pier:8000/berths\")\n");
    let open = |shop: &Shop| shop.tool("questions", json!({})).contains("@pier:8000");
    shop.run(&["index", "shop"]);
    assert!(open(&shop));
    shop.tool("answer", json!({ "repository": "shop", "name": "crew:harbor-4472@pier:8000", "answer": "outside" }));
    shop.run(&["index", "--no-password"]);
    assert!(!open(&shop));
    std::fs::remove_file(shop.0.join("codemozo.answers.toml")).unwrap();
    shop.run(&["index"]);
    assert!(open(&shop));
    shop.tool("answer", json!({ "repository": "shop", "name": "crew:[hidden]@pier:8000", "answer": "outside" }));
    shop.run(&["index", "--show-password"]);
    assert!(!open(&shop));
}

/// A new map that an assistant makes takes the choice from the user's map.
#[test]
fn a_tool_cannot_make_a_map_that_shows() {
    let shop = Shop::new("around");
    shop.run(&["index", "shop", "--no-password"]);
    shop.tool("index", json!({ "map": "other.db", "folders": ["shop"] }));
    let answer = shop.tool("context", json!({ "map": "other.db", "name": "Buoy", "code": true }));
    assert_eq!(seen(&answer), [""; 0], "{answer}");
}

/// Hiding changes no link: the map is the same but for the values.
#[test]
fn the_links_stay() {
    let shop = Shop::new("links");
    shop.run(&["index", "shop"]);
    let links = shop.run(&["links"]);
    shop.run(&["index", "--no-password"]);
    assert_eq!(shop.run(&["links"]), links);
}

// ---------- the output of a command ----------

#[test]
fn the_output_of_a_command() {
    for (command, text, hidden, count) in [
        ("cat .env", "A=1\nDB_PASSWORD=harbor-5501\n", "A=1\nDB_PASSWORD=[hidden]\n", 1),
        ("printenv", "HOME=/x\nDB_PASSWORD=harbor-5501\n", "HOME=/x\nDB_PASSWORD=[hidden]\n", 1),
        ("kubectl get secret pier -o yaml", "data:\n  password: harbor5501\n", "data:\n  password: [hidden]\n", 1),
        (
            "grep -rn harbor .",
            "./.env:1:DB_PASSWORD=harbor-5501\n./pay.py:1:API_KEY = \"harbor-4472\"\n",
            "./.env:1:DB_PASSWORD=[hidden]\n./pay.py:1:API_KEY = \"[hidden]\"\n",
            2,
        ),
        ("grep -r harbor .", "./.env:DB_PASSWORD=harbor-5501\n", "./.env:DB_PASSWORD=[hidden]\n", 1),
        ("grep -rn -A1 A= .", "./.env:1:A=1\n./.env-2-DB_PASSWORD=harbor-5501\n", "./.env:1:A=1\n./.env-2-DB_PASSWORD=[hidden]\n", 1),
        ("grep -n harbor .env", "2:DB_PASSWORD=harbor-5501\n", "2:DB_PASSWORD=[hidden]\n", 1),
        ("grep password app.yml", "pier.db.password: harbor-5501\n", "pier.db.password: [hidden]\n", 1),
        ("cat -n .env", "     1\tDB_PASSWORD=harbor-5501\n", "     1\tDB_PASSWORD=[hidden]\n", 1),
        (
            "git diff",
            "diff --git a/.env b/.env\n--- a/.env\n+++ b/.env\n@@ -1 +1 @@\n-db_password=harbor-5501\n+db_password=harbor-5502\n",
            "diff --git a/.env b/.env\n--- a/.env\n+++ b/.env\n@@ -1 +1 @@\n-db_password=[hidden]\n+db_password=[hidden]\n",
            2,
        ),
        (
            "git show",
            "diff --git a/.env b/.env\n--- a/.env\n+++ /dev/null\n@@ -1 +0,0 @@\n-db_password=harbor-5501\n",
            "diff --git a/.env b/.env\n--- a/.env\n+++ /dev/null\n@@ -1 +0,0 @@\n-db_password=[hidden]\n",
            1,
        ),
        ("", "", "", 0),
    ] {
        assert_eq!(hide_output(text, command), (hidden.to_string(), count), "{command}");
    }
}

#[test]
fn code_in_the_output_of_a_command_stays() {
    for (command, text) in [
        ("cat login.py", "login(user, password=form.password1)\ntoken=request.token_of(user1)\n"),
        ("grep -rn password src", "src/login.py:4:    password=form1.password,\n"),
        ("git diff", "diff --git a/login.py b/login.py\n--- a/login.py\n+++ b/login.py\n@@ -1 +1 @@\n+    password=form1.password,\n"),
        ("cargo test", "test token=ok1234 ... ok\n12:30:01 password reset sent\n"),
        ("python3.11 -m pytest", "token=ok1234\n"),
        ("grep -n 'self.token' src/a.py", "4:        self.token = tokens[0]\n"),
        ("cd ~/shop.app && cat a.py", "    token = tokens[0]\n    password = hash1(form)\n"),
        ("cat a.py && cat package.json", "password = hash1(form)\nkey = os.environ[\"API_KEY1\"]\n"),
        ("cat a.ts b.json", "  token: tokenSha256,\n  password: password12,\n  secret: opts.secretV2x10\n  token::x1234567\n"),
        ("cargo test 2>&1 | tee out.log", "error: unexpected token: `foo1bar`\ntoken == other-12345\n"),
        ("npm test", "tokens used: 12-34567\n  1) password: at least 8-12 letters\n"),
        ("cat a.html", "<b>token</b>\n<script>\ntoken = tokens[0]\n</script>\n"),
        ("curl -h", "  -u, --user <user:password1>\n  --password <value-1>\n"),
    ] {
        assert_eq!(hide_output(text, command), (text.to_string(), 0), "{command}");
    }
}

#[test]
fn a_private_key_with_marks_before_its_lines() {
    let key = [concat!("-----BEGIN PRIVATE", " KEY-----"), "harborAAA1harborAAA1", "harborBBB2==", concat!("-----END PRIVATE", " KEY-----")];
    let numbered: String = key.iter().enumerate().map(|(i, l)| format!("{:>6}\t{l}\n", i + 1)).collect();
    let diff: String = "diff --git a/k.pem b/k.pem\n--- /dev/null\n+++ b/k.pem\n@@ -0,0 +1,4 @@\n".to_string() + &key.map(|l| format!("+{l}\n")).concat();
    for (command, text) in [("cat -n k.pem", numbered), ("git diff", diff)] {
        let (hidden, count) = hide_output(&text, command);
        assert!(!hidden.contains("harbor"), "{hidden}");
        assert_eq!((hidden.lines().count(), count), (text.lines().count(), 1));
    }
}

/// One line, as many commands print it, from a file that the output does not name
#[test]
fn a_setting_with_no_file_named() {
    for (command, line) in [
        ("cat conf/*", "  password: V"),
        ("git blame conf/app.yml", "3f2a91bc (Crew One 2026-12-01 10:00:00 +0530 3)   password: V"),
        ("git blame a.yml", "^3f2a91b conf/a.yml (Crew One 2026-12-01 10:00:00 +0530  3)   password: V"),
        ("diff .env conf/app.yml", ">   password: V"),
        ("git log -p --graph", "| +DB_PASSWORD=V"),
        ("git log -p --graph", "| | -  password: V"),
        ("git diff --word-diff", "{+DB_PASSWORD=V+}"),
        ("git diff --word-diff", "DB_PASSWORD=[-V-]{+V+}"),
        ("grep -rh password .", "  password: V"),
        ("grep -r -A1 user .", "./conf/app.yml-  password: V"),
        ("grep -r password .", "./conf/my app.ini:password = V"),
        ("rg --heading -n password", "3:  password: V"),
        ("rg --heading -n -A1 user", "3-  password: V"),
        ("bat -n config.yml", "   3   password: V"),
        ("docker-compose config", "      password: V"),
        ("terraform output", "db_password = V"),
        ("vault kv get kv/pier", "password    V"),
        ("cat ~/.netrc", "machine pier.example login crew password V"),
        ("cat ~/.netrc", "  password V"),
        ("cat a.xml", "  <password>V</password>"),
        ("env", "PGPASSWORD=V"),
        ("cat .env", "ENCRYPTION_KEY=V"),
        ("cat .env", "APP_KEY=V"),
        ("cat a.yml", "db: {password: V, port: 1}"),
        ("cat run.sh", "curl -H 'x-api-key: V' https://pier.example"),
        ("cat run.sh", "curl -H \"Authorization: Bearer V\" https://pier.example"),
        ("cat run.sh", "curl -u crew:V https://pier.example"),
        ("cat run.sh", "dock --password V --fast"),
        ("cat notes", "x-api-key: V"),
    ] {
        let (out, count) = hide_output(&format!("{}\n", line.replace('V', "harbor-44725x")), command);
        assert_eq!(out, format!("{}\n", line.replace('V', HIDDEN)), "{command}");
        assert_eq!(count, line.matches('V').count(), "{command}: {line}");
    }
}

#[test]
fn a_block_of_yaml() {
    assert_eq!(hide("password: |\n  harbor-4472\nport: 1\n", true), "password: |\n  [hidden]\nport: 1\n");
}

#[test]
fn the_two_files_of_one_patch() {
    let text = "diff --git a/conf/app.yml b/src/pay.py\n--- a/conf/app.yml\n+++ b/src/pay.py\n@@ -1 +1 @@\n-  password: harbor5501\n+token=form1.token\n";
    assert_eq!(hide_output(text, "git diff --no-index conf/app.yml src/pay.py"), (text.replace("harbor5501", HIDDEN), 1));
}

/// The colours go only when something is hidden.
#[test]
fn colours() {
    let text = "\x1b[1mdiff --git a/.env b/.env\x1b[m\n\x1b[1m--- a/.env\x1b[m\n\x1b[1m+++ b/.env\x1b[m\n\x1b[36m@@ -1 +1 @@\x1b[m\n\x1b[31m-db_password=harbor5501\x1b[m\n\x1b[32m+\x1b[m\x1b[32mdb_password=harbor5502\x1b[m\n";
    let plain = "diff --git a/.env b/.env\n--- a/.env\n+++ b/.env\n@@ -1 +1 @@\n-db_password=[hidden]\n+db_password=[hidden]\n";
    assert_eq!(hide_output(text, "git diff --color=always"), (plain.to_string(), 2));
    let text = "\x1b[34;1m\"password\"\x1b[0m\x1b[1;39m:\x1b[0m \x1b[0;32m\"harbor-4472\"\x1b[0m\n";
    assert_eq!(hide_output(text, "jq -C . a.json"), ("\"password\": \"[hidden]\"\n".to_string(), 1));
    let text = "\x1b[32mok\x1b[0m 12 \x1b]8;;https://pier.example\x07link\x1b]8;;\x07\n";
    assert_eq!(hide_output(text, "cargo test"), (text.to_string(), 0));
}

/// `head`, `tail` and `sed` can show a key without one of its marks, or without both.
#[test]
fn a_part_of_a_private_key() {
    let (begin, end) = (concat!("-----BEGIN PRIVATE", " KEY-----\n"), concat!("-----END PRIVATE", " KEY-----\n"));
    let body = "harborAAA1harborAAA1harborAAA1harborAAA1harborAAA1harborAAA1abcd\nharborBBB2harborBBB2harborBBB2harborBBB2harborBBB2harborBBB2abcd\n";
    for (command, text) in [("head -3 k", format!("{begin}{body}")), ("tail -3 k", format!("{body}{end}")), ("sed -n '10,12p' k.pem", body.to_string()), ("tail -4 ~/.ssh/id_rsa", body.to_string())] {
        let (hidden, count) = hide_output(&text, command);
        assert!(!hidden.contains("harbor") && count > 0, "{command}: {hidden}");
        assert_eq!(hidden.lines().count(), text.lines().count(), "{command}");
    }
    let code = format!("if text.starts_with(\"{}\") {{\n    return true;\n}}\n", begin.trim_end());
    assert_eq!(hide(&code, false), code);
}

#[test]
fn many_pairs_in_one_line_are_quick() {
    for line in ["e.token=t.token1,".repeat(60_000), "a_password=".repeat(90_000), "token: a1-".repeat(100_000)] {
        let start = std::time::Instant::now();
        hide_output(&line, "cat .env");
        assert!(start.elapsed().as_secs_f32() < 5.0, "{:?} for {}", start.elapsed(), &line[..12]);
    }
}

/// Code in a JSON file, as in a notebook, and JSON in a text of code
#[test]
fn escaped_quotes() {
    let text = r#"  "source": ["TOKEN = \"harbor-4472\"\n", "x = \"a1b2c3\""],"#;
    assert_eq!(hide(text, true), text.replace("harbor-4472", HIDDEN));
    let text = r#"body = "{\"password\": \"harbor-4472\", \"port\": \"80\", \"token\": \"\"}""#;
    assert_eq!(hide(text, false), text.replace("harbor-4472", HIDDEN));
    assert_eq!(find(text, false)[0].name.as_deref(), Some("password"));
}

/// `--read-all` keeps no text of the code beside the map. Only the user takes that back.
#[test]
fn the_tool_index_keeps_to_read_all() {
    let shop = Shop::new("tool-read-all");
    let kept = |map: &str| shop.0.join(format!("{map}.facts")).exists();
    shop.run(&["index", "shop", "--read-all"]);
    shop.tool("index", json!({}));
    assert!(!kept(store::FILE), "the tool kept text of the code");
    shop.tool("index", json!({ "folders": ["shop"] }));
    assert!(!kept(store::FILE), "the tool kept text of the code");
    // Another map takes the choice of the map that the user works with.
    shop.tool("index", json!({ "map": "other.db", "folders": ["shop"] }));
    assert!(!kept("other.db"), "the tool kept text of the code beside another map");
    // The user takes it back.
    shop.run(&["index"]);
    assert!(kept(store::FILE));
    shop.tool("index", json!({}));
    assert!(kept(store::FILE));
    shop.tool("index", json!({ "map": "third.db", "folders": ["shop"] }));
    assert!(kept("third.db"));
}

/// The first map of all, made by the tool, keeps what it read, as the command does.
#[test]
fn the_first_index_of_the_tool_keeps_what_it_read() {
    let shop = Shop::new("tool-first");
    shop.tool("index", json!({ "folders": ["shop"] }));
    assert!(shop.0.join(format!("{}.facts", store::FILE)).exists());
}
