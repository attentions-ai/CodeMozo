//! `like`: the pieces that make up something the code has, in the order to write one like it. The
//! code is invented, in `tests/worlds/like`.

use codemozo::like::{self, Ask, Like, Piece, Work};
use codemozo::{index, store};
use std::path::{Path, PathBuf};

struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Made {
    fn map(&self) -> PathBuf {
        self.0.join(store::FILE)
    }

    fn like(&self, word: &str) -> Like {
        self.ask(&Ask { word, repository: None, inside: None, code: false })
    }

    fn ask(&self, ask: &Ask) -> Like {
        like::like(&store::open(&self.map()).unwrap(), ask).unwrap()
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

/// A copy of the invented repositories, with more files when a test needs them, and its map
fn made(test: &str, more: &[(&str, &str)]) -> Made {
    let folder = std::env::temp_dir().join(format!("codemozo-like-list-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let code = folder.join("code");
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worlds/like"), &code);
    for (path, text) in more {
        std::fs::create_dir_all(code.join(path).parent().unwrap()).unwrap();
        std::fs::write(code.join(path), text).unwrap();
    }
    let made = Made(folder);
    index::run(&[code], "", &made.map(), &made.0.join("codemozo.answers.toml"), true).unwrap();
    made
}

/// The pieces of one kind in one file
fn of<'l>(like: &'l Like, work: Work, file: &str) -> Vec<&'l Piece> {
    like.pieces.iter().filter(|p| p.work == work && p.file == file).collect()
}

fn names(piece: &Piece) -> Vec<&str> {
    piece.lines.iter().map(|l| l.name.as_deref().unwrap_or("-")).collect()
}

#[test]
fn a_file_of_the_feature_alone_is_copied_whole() {
    let made = made("whole", &[]);
    for (word, file, last) in [("tags", "app/routes/tags.py", 22), ("remarks", "src/remark.entity.ts", 11), ("remarks", "src/dto/create-remark.ts", 3)] {
        let list = made.like(word);
        let [piece] = of(&list, Work::Copy, file)[..] else { panic!("{file}") };
        assert!(piece.whole);
        assert_eq!((piece.lines[0].first, piece.lines[0].last), (1, last));
        assert!(of(&list, Work::Adjust, file).is_empty());
    }
}

#[test]
fn parts_in_a_shared_file_are_copied_inside_it() {
    let made = made("shared", &[]);
    let list = made.like("tags");
    let [copy] = of(&list, Work::Copy, "app/models.py")[..] else { panic!() };
    assert_eq!((names(copy), copy.whole, copy.inside.as_deref()), (vec!["Tag", "TagIn"], false, None));
    assert_eq!((copy.lines[0].first, copy.lines[0].last), (4, 5));
    let [adjust] = of(&list, Work::Adjust, "app/models.py")[..] else { panic!() };
    assert_eq!(names(adjust), ["Ship"]);
}

#[test]
fn a_long_class_is_cut_into_its_members() {
    let made = made("long", &[]);
    let list = made.like("remarks");
    let file = "src/voyage.service.ts";
    let [copy] = of(&list, Work::Copy, file)[..] else { panic!() };
    assert_eq!((names(copy), copy.inside.as_deref()), (vec!["addRemark", "findRemarks"], Some("VoyageService")));
    // The comment above a method comes with it.
    assert_eq!((copy.lines[0].first, copy.lines[0].last), (28, 36));
    let inside: Vec<_> = of(&list, Work::Adjust, file).into_iter().filter(|p| p.inside.is_some()).flat_map(names).collect();
    assert_eq!(inside, ["constructor", "create"]);
    // What is left at the top of the file is the imports that name the feature.
    let top: Vec<_> = of(&list, Work::Adjust, file).into_iter().filter(|p| p.inside.is_none()).map(|p| p.lines[0].last).collect();
    assert_eq!(top, [2, 3]);
}

#[test]
fn a_class_of_60_lines_stays_whole_and_one_of_61_is_cut() {
    let service = |lines: usize| {
        let more: String = (0..lines - 4).map(|i| format!("    x{i} = {i}\n")).collect();
        format!("from app.models import Tag\n\n\nclass Yard:\n{more}\n    def add_tag(self):\n        return Tag()\n")
    };
    let made = made("60", &[("yard-api/app/whole.py", &service(60)), ("yard-api/app/parts.py", &service(61))]);
    let list = made.like("tags");
    let [whole] = of(&list, Work::Adjust, "app/whole.py").into_iter().filter(|p| p.lines[0].name.is_some()).collect::<Vec<_>>()[..] else { panic!() };
    assert_eq!((names(whole), whole.lines[0].last - whole.lines[0].first + 1), (vec!["Yard"], 60));
    assert!(of(&list, Work::Copy, "app/whole.py").is_empty());
    let [cut] = of(&list, Work::Copy, "app/parts.py")[..] else { panic!() };
    assert_eq!((names(cut), cut.inside.as_deref()), (vec!["add_tag"], Some("Yard")));
}

#[test]
fn a_piece_comes_after_what_it_uses() {
    let made = made("order", &[]);
    let list = made.like("remarks");
    let at = |file: &str| list.pieces.iter().position(|p| p.work == Work::Copy && p.file == file).unwrap();
    assert!(at("src/remark.entity.ts") < at("src/voyage.service.ts"));
    assert!(at("src/dto/create-remark.ts") < at("src/voyage.service.ts"));
    let controller = list.pieces.iter().position(|p| p.file == "src/voyage.controller.ts").unwrap();
    assert!(at("src/voyage.service.ts") < controller);
    let kinds: Vec<_> = list.pieces.iter().map(|p| p.work == Work::Adjust).collect();
    assert!(kinds.is_sorted(), "a copy comes after an adjust");
    assert_eq!(list.pieces.iter().map(|p| p.number).collect::<Vec<_>>(), (1..=list.pieces.len()).collect::<Vec<_>>());
}

#[test]
fn the_list_is_the_same_each_time() {
    let made = made("same", &[]);
    let one = serde_json::to_string(&made.like("remarks")).unwrap();
    for _ in 0..5 {
        assert_eq!(serde_json::to_string(&made.like("remarks")).unwrap(), one);
    }
}

#[test]
fn the_code_is_only_there_when_asked_for() {
    let made = made("code", &[]);
    assert!(made.like("remarks").pieces.iter().all(|p| p.code.is_none()));
    let list = made.ask(&Ask { word: "remarks", repository: None, inside: None, code: true });
    assert!(list.pieces.iter().all(|p| p.code.is_some()));
    let entity = of(&list, Work::Copy, "src/remark.entity.ts")[0].code.as_deref().unwrap();
    assert!(entity.starts_with("import { Column"), "{entity}");
    let service = of(&list, Work::Copy, "src/voyage.service.ts")[0].code.as_deref().unwrap();
    assert!(service.starts_with("  /** Puts a remark") && service.contains("\n\n  async findRemarks"), "{service}");
    let tags = made.ask(&Ask { word: "tags", repository: None, inside: None, code: true });
    let ship = of(&tags, Work::Adjust, "app/models.py")[0].code.as_deref().unwrap();
    assert_eq!(ship, "class Ship(Dated):\n    name: str = \"\"\n    tags: list[Tag] = []\n");
}

#[test]
fn a_file_of_another_language_is_named_and_not_cut() {
    let page = "import { Remark } from './remark.entity';\n\nexport function show() {\n  return new Remark();\n}\n";
    let made = made("other", &[("voyage-app/src/page.js", page)]);
    let list = made.like("remarks");
    assert_eq!(list.not_cut, ["src/page.js"]);
    assert!(list.pieces.iter().all(|p| p.file != "src/page.js"));
}

#[test]
fn a_use_in_a_part_that_cannot_be_read_names_its_file() {
    let broken = "from app.models import Tag\n\n\ndef paint(:\n    return Tag()\n\n\ndef report():\n    return Tag()\n";
    let made = made("broken", &[("yard-api/app/report.py", broken)]);
    let list = made.like("tags");
    let read: Vec<_> = of(&list, Work::Adjust, "app/report.py").into_iter().flat_map(names).collect();
    assert!(read.contains(&"report") || list.not_cut.contains(&"app/report.py".to_string()), "{read:?} {:?}", list.not_cut);
}
