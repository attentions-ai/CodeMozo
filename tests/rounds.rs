//! The map must not depend on how many times the linker reads the code.

use codemozo::ask::Answers;
use codemozo::{link, world};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// A folder of invented code that is removed at the end
struct Code(PathBuf);

impl Drop for Code {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(test: &str, file: &str, text: &str) -> Code {
    let folder = std::env::temp_dir().join(format!("codemozo-rounds-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("harbor")).unwrap();
    std::fs::write(folder.join("harbor").join(file), text).unwrap();
    Code(folder)
}

/// Every link of the map that reading the code `rounds` times gives, as `from -> to kind line`
fn links(code: &Code, rounds: usize) -> BTreeSet<String> {
    let world = world::load(&[code.0.clone()], "").unwrap();
    let answers = Answers::load(&code.0.join("no.answers")).unwrap();
    let map = link::link_in(&world, &answers, rounds).unwrap();
    let name = |s: usize| map.symbols[s].qual.clone();
    map.links.iter().map(|l| format!("{} -> {} {} {}", name(l.from), name(l.to), l.kind.as_str(), l.line)).collect()
}

/// The whole map that `rounds` rounds give, as text. With `quick`, a later round reads only the
/// files that can give something else.
fn map(folder: &std::path::Path, rounds: usize, quick: bool) -> String {
    let world = world::load(&[folder.to_path_buf()], "").unwrap();
    let answers = Answers::load(&folder.join("no.answers")).unwrap();
    let map = link::link_as(&world, &answers, rounds, quick).unwrap();
    format!("{:?}\n{:?}\n{:?}", map.links, map.unresolved, map.aliases)
}

/// Two functions that hand their parameter to each other. Each is called with 14 classes of its
/// own, which is more than a value can be at once.
fn two_that_pass_to_each_other() -> String {
    let mut text = String::new();
    for kind in ["Crane", "Tug"] {
        for i in 0..14 {
            text += &format!("class {kind}{i}:\n    def work(self):\n        return {i}\n\n\n");
        }
    }
    text += "def load(machine):\n    tow(machine)\n    return machine.work()\n\n\n";
    text += "def tow(machine):\n    load(machine)\n    return machine.work()\n\n\n";
    for i in 0..14 {
        text += &format!("load(Crane{i}())\n");
    }
    for i in 0..14 {
        text += &format!("tow(Tug{i}())\n");
    }
    text
}

#[test]
fn one_more_round_gives_the_same_map() {
    let code = write("same", "yard.py", &two_that_pass_to_each_other());
    let six = links(&code, 6);
    let seven = links(&code, 7);
    let only_six: Vec<_> = six.difference(&seven).take(4).collect();
    let only_seven: Vec<_> = seven.difference(&six).take(4).collect();
    assert!(six == seven, "6 rounds give {only_six:?}, and 7 rounds give {only_seven:?}");
}

#[test]
fn what_the_callers_of_a_function_pass_is_kept() {
    let code = write("kept", "yard.py", &two_that_pass_to_each_other());
    let found = links(&code, 6);
    // `load` is called with cranes, so the first that it can be is a crane.
    assert!(found.iter().any(|l| l.starts_with("load -> Crane0.work call")), "{found:?}");
    assert!(found.iter().any(|l| l.starts_with("tow -> Tug0.work call")), "{found:?}");
}

#[test]
fn reading_only_what_can_change_gives_the_same_map() {
    let harbor = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/harbor");
    for rounds in [2, 3, 6, 9] {
        assert!(map(&harbor, rounds, true) == map(&harbor, rounds, false), "the maps of harbor differ with {rounds} rounds");
    }
    let code = write("quick", "yard.py", &two_that_pass_to_each_other());
    for rounds in [2, 3, 6, 9] {
        assert!(map(&code.0, rounds, true) == map(&code.0, rounds, false), "the maps of the yard differ with {rounds} rounds");
    }
}
