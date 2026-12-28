//! What looks like a password: found, counted, and hidden when the user asks. All values here are
//! invented. A known shape is put together from two pieces, so that nobody takes it for a real key.

use codemozo::secrets::{HIDDEN, find, hide};
use codemozo::store;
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
const VALUES: [&str; 6] = ["harbor-4471", "harbor-4472", "harbor-4474", KEY, "harbor-4476", "harbor-4477"];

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
