//! `check` after an edit: the uses of what a change breaks that the change did not edit, in
//! every repository. The changes here are invented, in the invented harbor.

use codemozo::change::How;
use codemozo::check::{self, Check};
use codemozo::mcp::Server;
use codemozo::{index, store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of the invented harbor that a test may change, with its map next to it
struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn copy(test: &str) -> Copy {
    let folder = std::env::temp_dir().join(format!("codemozo-check-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor"), &folder.join("code"));
    let at = Copy(folder);
    at.index();
    at
}

impl Copy {
    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn index(&self) {
        index::run(&[self.0.join("code")], "", &self.map(), &self.0.join("codemozo.answers.toml"), true, None).unwrap();
    }

    fn file(&self, repository: &str, path: &str) -> PathBuf {
        self.0.join("code").join(repository).join(path)
    }

    /// The patch that changes `old` to `new` in one file, as `git diff` writes it in its repository
    fn patch(&self, repository: &str, path: &str, old: &str, new: &str) -> String {
        let text = std::fs::read_to_string(self.file(repository, path)).unwrap();
        assert!(text.contains(old), "{path} has no `{old}`");
        let changed = self.0.join("changed");
        std::fs::write(&changed, text.replacen(old, new, 1)).unwrap();
        let out = Command::new("diff")
            .args(["-u", "--label", &format!("a/{path}"), "--label", &format!("b/{path}")])
            .arg(self.file(repository, path))
            .arg(&changed)
            .output()
            .unwrap();
        format!("diff --git a/{path} b/{path}\n{}", String::from_utf8(out.stdout).unwrap())
    }

    /// Writes the change into the working folder, as an assistant does before it asks
    fn apply(&self, repository: &str, path: &str, old: &str, new: &str) {
        let text = std::fs::read_to_string(self.file(repository, path)).unwrap();
        std::fs::write(self.file(repository, path), text.replacen(old, new, 1)).unwrap();
    }

    fn check(&self, patch: &str) -> Check {
        check::check(&store::open(&self.map()).unwrap(), patch, &self.0).unwrap()
    }
}

/// The change of the rope kit: a knot now needs the number of its turns
const KIT: (&str, &str, &str, &str) = ("rope-kit", "knot/knot.go", "func Bowline() Knot {", "func Bowline(turns int) Knot {");
/// The same change in the app that ties the knot, and in the kit's own test
const APP: (&str, &str, &str, &str) = ("rope-app", "main.go", "r.Tie(knot.Bowline())", "r.Tie(knot.Bowline(2))");
const TEST: (&str, &str, &str, &str) = ("rope-kit", "knot/knot_test.go", "k := Bowline()", "k := Bowline(2)");

fn places(check: &Check) -> Vec<String> {
    let mark = |l: &check::Left| format!("{}{}{}", if l.in_change { " touched" } else { "" }, if l.at.is_test { " test" } else { "" }, if l.why.is_some() { " maybe" } else { "" });
    check.left.iter().map(|l| format!("{} {}:{}{}", l.at.repository, l.at.file, l.at.line, mark(l))).collect()
}

#[test]
fn a_use_in_another_repository_that_the_change_leaves_is_listed() {
    let at = copy("left");
    let check = at.check(&at.patch(KIT.0, KIT.1, KIT.2, KIT.3));
    assert_eq!(check.repositories, ["rope-kit"]);
    assert_eq!((check.breaking, check.edited), (1, 0));
    assert_eq!(places(&check), ["rope-app main.go:35", "rope-kit knot/knot_test.go:7 test"]);
    assert_eq!(check.left[0].how, How::Parameters);
    assert_eq!(check.left[0].target.name, "Bowline");
    let text = check.text(false);
    assert!(text.starts_with("CodeMozo check of the change in rope-kit: 1 thing changed so that its uses break. 2 uses are not changed.\n"), "{text}");
    assert!(text.contains("\nfunction Bowline  rope-kit/knot/knot.go:11  PARAMETERS CHANGED\n"), "{text}");
    assert!(text.contains("  in files that the change does not touch\n    rope-app/main.go:35  main\n"), "{text}");
    assert!(text.ends_with("\nIN TESTS\n    rope-kit/knot/knot_test.go:7  TestBowline  uses Bowline\n"), "{text}");
    // The answer is short: an assistant reads it again on every turn after it.
    assert!(text.len() < 500, "{} characters:\n{text}", text.len());
}

#[test]
fn a_change_of_both_sides_leaves_nothing() {
    let at = copy("both");
    // The patches of two repositories, one after the other. `main.go` is a file of many
    // repositories here, and the lines of the patch say which one it is of.
    let patch = [KIT, APP, TEST].map(|(r, p, old, new)| at.patch(r, p, old, new)).concat();
    let check = at.check(&patch);
    assert_eq!(check.repositories, ["rope-app", "rope-kit"]);
    assert_eq!((check.breaking, check.edited), (1, 2));
    assert!(check.left.is_empty() && check.notes.is_empty(), "{:?} {:?}", places(&check), check.notes);
    let text = check.text(false);
    assert_eq!(text, "CodeMozo check of the change in rope-app, rope-kit: 1 thing changed so that its uses break. Both uses are on lines that the change edits. Nothing is left.\n");

    // The same when the working folder has the change already, as after an edit.
    [KIT, APP, TEST].iter().for_each(|(r, p, old, new)| at.apply(r, p, old, new));
    let after = at.check(&patch);
    assert!(after.left.is_empty() && after.notes.is_empty(), "{:?} {:?}", places(&after), after.notes);
    assert_eq!(after.edited, 2);
}

#[test]
fn a_use_in_a_changed_file_of_a_repository_with_no_patch_is_not_called_left() {
    let at = copy("unseen");
    // The assistant changed the kit and the app, and asks with the patch of the kit alone, as
    // `git diff HEAD | codemozo check` in the kit gives it.
    let patch = at.patch(KIT.0, KIT.1, KIT.2, KIT.3);
    let app = at.patch(APP.0, APP.1, APP.2, APP.3);
    [KIT, APP].iter().for_each(|(r, p, old, new)| at.apply(r, p, old, new));
    let check = at.check(&patch);
    // The test of the kit is in the repository of the patch, and the patch leaves it.
    assert_eq!(places(&check), ["rope-kit knot/knot_test.go:7 test"]);
    let unseen: Vec<String> = check.unseen.iter().map(|l| format!("{} {}:{}", l.at.repository, l.at.file, l.at.line)).collect();
    assert_eq!(unseen, ["rope-app main.go:35"]);
    let text = check.text(false);
    assert!(text.starts_with("CodeMozo check of the change in rope-kit: 1 thing changed so that its uses break. 1 use is not changed. 1 use could not be checked.\n"), "{text}");
    let part = "\nNOT SEEN: 1 use is in a file that changed after the map was made, and rope-app gave no patch. It may be done.\n    rope-app/main.go:35  main\n  Give the patch of rope-app too, after this one.\n";
    assert!(text.contains(part), "{text}");
    assert!(!text.contains("does not touch\n    rope-app"), "{text}");

    // With the patch of the app too, the use is done.
    let both = at.check(&(patch + &app));
    assert!(both.unseen.is_empty(), "{}", both.text(false));
    assert_eq!(both.edited, 1);
}

#[test]
fn a_new_name_of_a_route_leaves_its_web_callers_alone() {
    let at = copy("route-name");
    // The caller in the kit of the harbor calls the path, which the new name does not change.
    let check = at.check(&at.patch("berths", "app/routes/berth_routes.py", "def book_berth(", "def reserve_berth("));
    assert_eq!(check.breaking, 1);
    assert!(check.left.is_empty() && check.unseen.is_empty(), "{}", check.text(false));
    assert_eq!(check.text(false), "CodeMozo check of the change in berths: 1 thing changed so that its uses break. No use of it that was read breaks.\n");
}

#[test]
fn a_use_on_another_line_of_a_file_of_the_change_is_still_left() {
    let at = copy("line");
    let other = at.patch(APP.0, APP.1, "r.Pay(3)", "r.Pay(4)");
    let check = at.check(&(at.patch(KIT.0, KIT.1, KIT.2, KIT.3) + &other + &at.patch(TEST.0, TEST.1, TEST.2, TEST.3)));
    assert_eq!(places(&check), ["rope-app main.go:35 touched"]);
    assert_eq!(check.edited, 1);
    let text = check.text(false);
    assert!(text.contains("  in files of the change, on lines that it leaves\n    rope-app/main.go:35  main\n"), "{text}");
}

#[test]
fn a_caller_that_gets_another_type_back_may_break() {
    let at = copy("returns");
    // The knot comes back as a pointer now. The map proves who calls it, and not who reads
    // the part that changed, so the callers are listed as uses that may break.
    let check = at.check(&at.patch(KIT.0, KIT.1, "func Bowline() Knot {", "func Bowline() *Knot {"));
    assert_eq!(check.left.iter().map(|l| l.how).collect::<Vec<_>>(), [How::Returns]);
    assert_eq!(places(&check), ["rope-app main.go:35 maybe"]);
    assert_eq!((check.tests_may, check.not_proven), (1, 0));
    let text = check.text(false);
    assert!(text.starts_with("CodeMozo check of the change in rope-kit: 1 thing changed so that its uses break. 1 use that the change did not edit may break.\n"), "{text}");
    assert!(text.contains("  may break (gets what it gives back), in files that the change does not touch\n    rope-app/main.go:35  main\n"), "{text}");
    assert!(text.ends_with("\nTESTS that may break: 1 place. `codemozo tests` lists them.\n"), "{text}");

    // The app now reads the knot in another way, on the line below the call. The change edits the
    // function of the use, so the use is looked at and not listed.
    let app = at.patch(APP.0, APP.1, "r.Pay(3)", "r.Pay(4)");
    let both = at.check(&(at.patch(KIT.0, KIT.1, "func Bowline() Knot {", "func Bowline() *Knot {") + &app));
    assert!(both.left.is_empty(), "{:?}", places(&both));
    assert_eq!(both.looked_at, 1);
    assert!(both.text(false).contains("\n1 use that may break is in a function that the change edits.\n"), "{}", both.text(false));
}

#[test]
fn a_change_inside_leaves_nothing_to_do() {
    let at = copy("inside");
    let check = at.check(&at.patch(KIT.0, KIT.1, "return Knot{Name: \"bowline\"}", "return Knot{Name: \"Bowline\"}"));
    assert_eq!((check.breaking, check.inside), (0, 1));
    assert!(check.left.is_empty());
    assert_eq!(check.text(false), "CodeMozo check of the change in rope-kit: nothing changed in a way that breaks a use. 1 thing changed only inside.\n");
}

#[test]
fn a_long_list_is_cut_and_says_so() {
    let at = copy("long");
    // A method of the kit gets a new name.
    let check = at.check(&at.patch("rope-kit", "rope.go", "func (s *Spool) Pay(", "func (s *Spool) PayOut("));
    assert!(check.breaking >= 1 && !check.left.is_empty(), "{:?}", places(&check));
    // The places of one file stand on one row. Twelve rows are listed.
    let mut left = Vec::new();
    for file in 0..30 {
        for line in [4, 9] {
            let mut one = check.left[0].clone();
            (one.at.file, one.at.line) = (format!("deck/plank{file:02}.go"), line);
            left.push(one);
        }
    }
    let short = Check { left, ..check };
    let text = short.text(false);
    assert!(text.contains("    rope-app/deck/plank00.go:4, 9\n") && text.contains("plank11.go") && !text.contains("plank12.go"), "{text}");
    assert!(text.contains("\nand 36 places in 18 files more. `all` shows them.\n"), "{text}");
    assert!(short.text(true).contains("plank29.go") && !short.text(true).contains("`all` shows them"));
}

#[test]
fn the_command_and_the_tool_give_the_same_answer() {
    let at = copy("same");
    let patch = at.patch(KIT.0, KIT.1, KIT.2, KIT.3);
    let file = at.0.join("change.patch");
    std::fs::write(&file, &patch).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("check").args(args).arg("--map").arg(at.map()).current_dir(&at.0).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let text = run(&[file.to_str().unwrap()]);
    assert_eq!(text, at.check(&patch).text(false));
    let json: Value = serde_json::from_str(&run(&[file.to_str().unwrap(), "--json"])).unwrap();
    assert_eq!(json["left"][0]["at"]["file"], "main.go");
    assert_eq!(json["left"][0]["how"], "parameters");
    assert_eq!(json["map"]["stale"], false);

    let server = Server::new(at.0.clone(), None);
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "check", "arguments": { "patch": patch } } });
    let reply = server.reply(&call.to_string()).unwrap();
    assert_eq!(reply["result"]["content"][0]["text"].as_str().unwrap(), text);
    let none = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "check", "arguments": {} } });
    assert_eq!(server.reply(&none.to_string()).unwrap()["result"]["isError"], true);
}
