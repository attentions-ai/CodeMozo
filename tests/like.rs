//! `like`: the pieces that make up something the code has, in the order to write one like it. The
//! code is invented, in `tests/worlds/like`.

use codemozo::like::{self, Ask, Like, Piece, Work};
use codemozo::{index, store};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

    /// Runs the program, as a person would in the folder of the map
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_codemozo")).arg("like").args(args).current_dir(&self.0).output().unwrap()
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
    index::run(&[code], "", &made.map(), &made.0.join("codemozo.answers.toml"), true, None).unwrap();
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

#[test]
fn a_piece_names_the_parent_that_the_code_defines() {
    let library = "from other import Model\nfrom app.models import Tag\n\n\nclass TagRow(Model):\n    tag: Tag\n";
    let made = made("parent", &[("yard-api/app/rows.py", library)]);
    let list = made.like("tags");
    let parents = &of(&list, Work::Copy, "app/models.py")[0].parents;
    assert_eq!(parents.iter().map(|p| (p.name.as_str(), p.file.as_str(), p.line)).collect::<Vec<_>>(), [("Dated", "app/base.py", 1)]);
    let row = of(&list, Work::Copy, "app/rows.py")[0];
    assert_eq!((names(row), row.parents.len()), (vec!["TagRow"], 0));
}

#[test]
fn a_piece_says_how_its_functions_are_called() {
    let test = "import { VoyageService } from './voyage.service';\n\nexport function check(service: VoyageService) {\n  return service.addRemark('a', { text: 'b' });\n}\n";
    let made = made("calls", &[("voyage-app/src/voyage.spec.ts", test)]);
    let list = made.like("remarks");
    let calls = &of(&list, Work::Copy, "src/voyage.service.ts")[0].calls;
    let said: Vec<_> = calls.iter().map(|c| (c.name.as_str(), c.by.as_str(), c.file.as_str(), c.line, c.text.as_str())).collect();
    let file = "src/voyage.controller.ts";
    assert_eq!(
        said,
        [
            ("addRemark", "VoyageController.createRemark", file, 21, "return this.service.addRemark(slug, body);"),
            ("findRemarks", "VoyageController.listRemarks", file, 16, "return this.service.findRemarks(slug);"),
        ]
    );
}

#[test]
fn an_adjust_piece_has_no_facts() {
    let made = made("facts", &[]);
    for word in ["tags", "remarks"] {
        let list = made.like(word);
        assert!(list.pieces.iter().filter(|p| p.work == Work::Adjust).all(|p| p.parents.is_empty() && p.calls.is_empty()));
    }
}

#[test]
fn the_command_prints_the_list() {
    let made = made("text", &[]);
    let out = made.run(&["remarks"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{text}");
    let (copy, adjust) = text.split_once("\nADJUST").unwrap();
    assert!(copy.contains("\nCOPY"), "{text}");
    assert!(copy.contains("src/remark.entity.ts  the whole file"), "{text}");
    assert!(copy.contains("src/voyage.service.ts:28-36, 38-41  addRemark, findRemarks in VoyageService"), "{text}");
    assert!(copy.contains("called as: return this.service.addRemark(slug, body);  src/voyage.controller.ts:21"), "{text}");
    assert!(adjust.contains("src/voyage.entity.ts:4-14  Voyage"), "{text}");
    let tags = String::from_utf8(made.run(&["tags"]).stdout).unwrap();
    assert!(tags.contains("built on Dated  app/base.py:1"), "{tags}");
    assert!(tags.contains("Left out: 2 files of tests and migrations"), "{tags}");
    assert!(!tags.contains("def list_tags"), "{tags}");
    let code = String::from_utf8(made.run(&["tags", "--code", "--in", "app/routes"]).stdout).unwrap();
    assert!(code.is_empty(), "no class `Tag` is in that folder: {code}");
    let code = String::from_utf8(made.run(&["tags", "--code"]).stdout).unwrap();
    assert!(code.contains("def list_tags"), "{code}");
}

#[test]
fn the_command_prints_json() {
    let made = made("json", &[]);
    let answer: Value = serde_json::from_slice(&made.run(&["remarks", "--json"]).stdout).unwrap();
    assert_eq!(answer["version"], 1);
    assert_eq!(answer["pieces"][0]["work"], "copy");
    assert!(answer["map"].is_object(), "{answer}");
}

#[test]
fn a_word_that_names_nothing_says_so() {
    let made = made("nothing", &[]);
    let out = made.run(&["zebras"]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("no class is named like zebras") && !said.contains("nearest"), "{said}");
    let out = made.run(&["list_tags"]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("The nearest: Tag"), "{said}");
}

#[test]
fn other_repositories_are_named() {
    let made = made(
        "elsewhere",
        &[
            ("label-kit/setup.py", "from setuptools import find_packages, setup\n\nsetup(name=\"label-kit\", version=\"1.0.0\", packages=find_packages())\n"),
            ("label-kit/label_kit/__init__.py", ""),
            ("label-kit/label_kit/labels.py", "class Label:\n    name = 1\n"),
            ("crew-app/requirements.txt", "label-kit\n"),
            ("crew-app/crew/main.py", "from label_kit.labels import Label\n\n\nclass Badge(Label):\n    crew = 2\n"),
        ],
    );
    let list = made.like("labels");
    assert_eq!(list.elsewhere.iter().map(|(r, n)| (r.as_str(), *n)).collect::<Vec<_>>(), [("crew-app", 2)]);
    assert!(list.pieces.iter().all(|p| p.file == "label_kit/labels.py"));
    let text = String::from_utf8(made.run(&["labels"]).stdout).unwrap();
    assert!(text.contains("Also used in crew-app (2 places)"), "{text}");
    // A parent in another repository is named with its repository.
    let badge = made.like("badges");
    assert_eq!(badge.pieces[0].parents[0].file, "label-kit/label_kit/labels.py");
}

/// A long TypeScript class: its first lines, and then methods that have nothing to do with it
fn long_class(head: &str) -> String {
    let methods: String = (0..25).map(|i| format!("  turn{i}() {{\n    return {i};\n  }}\n")).collect();
    format!("import {{ Remark }} from './remark.entity';\n\n{head}\n{methods}}}\n")
}

#[test]
fn a_use_on_the_head_of_a_long_class_is_in_the_list() {
    let made = made(
        "head",
        &[
            ("voyage-app/src/shelf.ts", &long_class("export class Shelf extends Remark {")),
            ("voyage-app/src/deco.ts", &long_class("@Holds(Remark)\nexport class Deco {")),
            ("yard-api/app/long.py", &format!("from app.models import Tag\n\n\nclass Yard(Tag):\n{}", (0..70).map(|i| format!("    x{i} = {i}\n")).collect::<String>())),
        ],
    );
    let heads = |word: &str, file: &str| -> Vec<(String, u32, u32)> {
        let list = made.like(word);
        let pieces = of(&list, Work::Adjust, file).into_iter().flat_map(|p| &p.lines);
        pieces.filter_map(|l| Some((l.name.clone()?, l.first, l.last))).collect()
    };
    assert_eq!(heads("remarks", "src/shelf.ts"), [("Shelf".to_string(), 3, 3)]);
    assert_eq!(heads("remarks", "src/deco.ts"), [("Deco".to_string(), 3, 4)]);
    assert_eq!(heads("tags", "app/long.py"), [("Yard".to_string(), 4, 4)]);
}

#[test]
fn a_file_that_is_not_utf_8_does_not_stop_the_answer() {
    let made = made("latin", &[]);
    let code = made.0.join("code");
    std::fs::write(code.join("yard-api/app/latin.py"), b"# caf\xe9\nfrom app.models import Tag\n\n\ndef serve():\n    return Tag()\n").unwrap();
    index::run(&[code], "", &made.map(), &made.0.join("codemozo.answers.toml"), true, None).unwrap();
    let list = made.like("tags");
    assert!(of(&list, Work::Adjust, "app/latin.py").into_iter().any(|p| names(p) == ["serve"]));
}

#[test]
fn a_file_that_is_not_read_in_full_is_named() {
    let broken = "import { Remark } from './remark.entity';\n\nexport function good() {\n  return new Remark();\n}\n\nexport function bad( {{{\n\nexport function last() {\n  return new Remark();\n}\n";
    let made = made("unclean", &[("voyage-app/src/broken.ts", broken)]);
    let list = made.like("remarks");
    assert_eq!(list.partly_read, ["src/broken.ts"]);
    let text = String::from_utf8(made.run(&["remarks"]).stdout).unwrap();
    assert!(text.contains("Not read in full, look at it yourself: src/broken.ts"), "{text}");
    assert!(made.like("tags").partly_read.is_empty());
}

/// Routers as Django REST framework has them: made on one line, filled on another, and given
/// their address in another file
const ROUTERS: [(&str, &str); 3] = [
    ("dock-api/app/slots.py", "class HarborSlot:\n    pass\n\n\nclass Berth:\n    pass\n"),
    (
        "dock-api/app/routes.py",
        "from app.router import Router\nfrom app.slots import Berth, HarborSlot\n\n\nclass HarborSlotView:\n    model = HarborSlot\n\n\nclass BerthView:\n    model = Berth\n\n\n\
         berth_router = Router()\nberth_router.register(\"\", BerthView)\n\nslot_router = Router()\nslot_router.register(\n    \"\",\n    HarborSlotView,\n)\n\nslot_colours = [\"red\"]\n",
    ),
    ("dock-api/app/urls.py", "from app import routes\n\nberths = routes.berth_router.urls\nslots = routes.slot_router.urls\ncolours = routes.slot_colours\n"),
];

#[test]
fn a_name_with_the_last_word_counts_when_one_statement_ties_it_to_the_feature() {
    let made = made("routers", &ROUTERS);
    let like = made.like("harbor slots");
    let copy = of(&like, Work::Copy, "app/routes.py");
    assert_eq!(copy.iter().flat_map(|p| names(p)).collect::<Vec<_>>(), ["HarborSlotView", "slot_router"]);
    // Where the router gets its address. The other router and the colours are not of the feature.
    let lines: Vec<_> = of(&like, Work::Adjust, "app/urls.py").iter().map(|p| p.lines[0].first).collect();
    assert_eq!(lines, [4]);
}

const SIGNALS: &str = "export const signals = {\n    crew: {\n        added: 'onCrewAdded',\n    },\n    remark: {\n        added: 'onRemarkAdded',\n    },\n};\n\n\
                       export const colours = {\n    remark: 'red',\n    crew: 'blue',\n};\n";

#[test]
fn an_entry_with_the_name_that_the_feature_uses_is_in_the_list() {
    let mailer = "import { colours, signals } from './signals';\nimport { Remark } from './remark.entity';\n\nexport class RemarkMailer {\n    public send(remark: Remark): void {\n        \
                  this.dispatch(signals.remark.added, remark, colours.crew);\n    }\n}\n";
    let made = made("signals", &[("voyage-app/src/signals.ts", SIGNALS), ("voyage-app/src/remark.mailer.ts", mailer)]);
    let like = made.like("remarks");
    // `colours` has an entry with the name too, but the feature does not use that one.
    let found: Vec<_> = of(&like, Work::Adjust, "src/signals.ts").iter().flat_map(|p| names(p)).collect();
    assert_eq!(found, ["signals"]);
}

#[test]
fn an_entry_can_be_asked_for_with_brackets() {
    let more = [
        ("yard-api/app/signals.py", "SIGNALS = {\n    \"crane\": \"crane-made\",\n    \"tag\": \"tag-made\",\n}\n"),
        ("yard-api/app/tag_mail.py", "from app.models import Tag\nfrom app.signals import SIGNALS\n\n\ndef mail_tag(tag: Tag):\n    return SIGNALS[\"tag\"], tag\n"),
    ];
    let like = made("brackets", &more).like("tags");
    assert_eq!(of(&like, Work::Adjust, "app/signals.py").iter().flat_map(|p| names(p)).collect::<Vec<_>>(), ["SIGNALS"]);
}

#[test]
fn a_file_named_with_the_last_words_is_copied_whole() {
    let slot = "class HarborSlot:\n    pass\n";
    let more = [
        ("dock-api/app/slot.py", slot),
        ("dock-api/app/harborslots.py", "from app.slot import HarborSlot\n\n\nclass HarborSlotList:\n    of = HarborSlot\n"),
        // The name says that more than slots can come here.
        ("dock-api/app/forms.py", "from app.slot import HarborSlot\n\n\nclass HarborSlotForm:\n    of = HarborSlot\n"),
    ];
    let like = made("short-file", &more).like("harbor slots");
    let whole: Vec<_> = like.pieces.iter().filter(|p| p.whole).map(|p| p.file.as_str()).collect();
    assert_eq!(whole, ["app/slot.py", "app/harborslots.py"]);
}
