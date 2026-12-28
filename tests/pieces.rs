//! `pieces`: a file cut into its statements, with the lines that belong to each.

use codemozo::pieces::{Cut, Kind, Statement, cut};

fn read(path: &str, source: &str) -> Cut {
    cut(path, source).unwrap()
}

/// Statements as kind, name, first line and last line
fn rows(statements: &[Statement]) -> Vec<(Kind, Option<&str>, u32, u32)> {
    statements.iter().map(|s| (s.kind, s.name.as_deref(), s.first, s.last)).collect()
}

#[test]
fn a_decorator_belongs_to_what_it_marks() {
    let py = read("a.py", "@router.get(\"/\")\ndef list_tags():\n    return []\n");
    assert_eq!(rows(&py.statements), [(Kind::Function, Some("list_tags"), 1, 3)]);

    let ts = read(
        "a.ts",
        "@Controller('voyages')\nexport class Voyages {\n  @Post(':id/remarks')\n  @Log()\n  async add(id: string) {\n    return id;\n  }\n\n  @Column() name: string;\n}\n",
    );
    assert_eq!(rows(&ts.statements), [(Kind::Class, Some("Voyages"), 1, 10)]);
    assert_eq!(rows(&ts.statements[0].members), [(Kind::Function, Some("add"), 3, 7), (Kind::Field, Some("name"), 9, 9)]);

    let module = read("m.ts", "import { A } from './a';\n\n@Module({\n  providers: [A],\n})\nexport class Harbor {}\n");
    assert_eq!(rows(&module.statements), [(Kind::Import, None, 1, 1), (Kind::Class, Some("Harbor"), 3, 6)]);
}

#[test]
fn a_comment_above_belongs_to_what_follows() {
    let py = read("a.py", "# About the file\n\n# Lists the tags\n# of a ship\ndef list_tags():\n    return []\n");
    assert_eq!(rows(&py.statements), [(Kind::Function, Some("list_tags"), 3, 6)]);

    let ts = read("a.ts", "// About the file\n\n/** A remark */\nexport class Remark {\n  id: number; // its number\n  text: string;\n}\n");
    assert_eq!(rows(&ts.statements), [(Kind::Class, Some("Remark"), 3, 7)]);
    // A comment after a statement on the same line belongs to that statement.
    assert_eq!(rows(&ts.statements[0].members), [(Kind::Field, Some("id"), 5, 5), (Kind::Field, Some("text"), 6, 6)]);
}

#[test]
fn a_comment_on_the_first_line_of_a_class_is_not_of_its_first_member() {
    let ts = read("a.ts", "export class Head { // the head\n  first: Remark;\n}\n");
    assert_eq!(rows(&ts.statements[0].members), [(Kind::Field, Some("first"), 2, 2)]);
    let py = read("a.py", "class Head:  # the head\n    first = 1\n\n\nclass Next:\n    # Its number\n    second = 2\n");
    assert_eq!(rows(&py.statements[0].members), [(Kind::Field, Some("first"), 2, 2)]);
    assert_eq!(rows(&py.statements[1].members), [(Kind::Field, Some("second"), 6, 7)]);
}

#[test]
fn an_import_over_many_lines_is_one_statement() {
    let py = read("a.py", "import os\nfrom app.models import (\n    Ship,\n    Tag,\n)\n\nrouter = make()\nrouter.add(Tag)\n");
    assert_eq!(rows(&py.statements), [(Kind::Import, None, 1, 1), (Kind::Import, None, 2, 5), (Kind::Field, Some("router"), 7, 7), (Kind::Other, None, 8, 8)]);

    let ts = read("a.ts", "import {\n  Ship,\n  Remark,\n} from './ship';\nexport * from './crew';\nconst limit = 5;\n");
    assert_eq!(rows(&ts.statements), [(Kind::Import, None, 1, 4), (Kind::Import, None, 5, 5), (Kind::Field, Some("limit"), 6, 6)]);
}

#[test]
fn a_class_gives_its_members() {
    let ts = read(
        "a.ts",
        "class Voyages {\n  private limit = 5;\n  constructor(private readonly ships: Ships) {}\n  add() {\n    return 1;\n  }\n  get size(): number { return 2; }\n}\n",
    );
    let names = [
        (Kind::Field, Some("limit"), 2, 2),
        (Kind::Function, Some("constructor"), 3, 3),
        (Kind::Function, Some("add"), 4, 6),
        (Kind::Function, Some("size"), 7, 7),
    ];
    assert_eq!(rows(&ts.statements[0].members), names);

    let py = read("a.py", "class Tag(Dated):\n    \"\"\"A tag\"\"\"\n    name: str = \"\"\n\n    @property\n    def short(self):\n        return self.name[:3]\n");
    let members: Vec<_> = py.statements[0].members.iter().filter(|m| m.name.is_some()).cloned().collect();
    assert_eq!(rows(&members), [(Kind::Field, Some("name"), 3, 3), (Kind::Function, Some("short"), 5, 7)]);
}

#[test]
fn an_exported_class_keeps_its_name() {
    for source in ["export class Remark {}\n", "export default class Remark {}\n", "export abstract class Remark {}\n", "export interface Remark { id: number }\n", "export enum Remark { A }\n", "export type Remark = string;\n"] {
        assert_eq!(rows(&read("a.ts", source).statements), [(Kind::Class, Some("Remark"), 1, 1)], "{source}");
    }
    assert_eq!(rows(&read("a.tsx", "export function Remark() {\n  return <b>x</b>;\n}\n").statements), [(Kind::Function, Some("Remark"), 1, 3)]);
}

#[test]
fn line_ends_do_not_change_the_lines() {
    for (path, source) in [
        ("a.py", "import os\n\n# A tag\n@dated\nclass Tag:\n    name = 1\n\n    def short(self):\n        return 2\n"),
        ("a.ts", "import { A } from './a';\n\n// A remark\n@Entity()\nexport class Remark {\n  id: number;\n\n  short() {\n    return 2;\n  }\n}\n"),
    ] {
        let plain = format!("{:?}", read(path, source).statements);
        assert_eq!(format!("{:?}", read(path, &source.replace('\n', "\r\n")).statements), plain);
        assert_eq!(format!("{:?}", read(path, source.trim_end()).statements), plain);
    }
}

#[test]
fn a_file_with_an_error_is_cut_as_far_as_it_goes() {
    let py = read("a.py", "class Tag:\n    name = 1\n\nx = = 3\n\ndef list_tags():\n    return []\n");
    let ts = read("a.ts", "class Tag {\n  name = 1;\n}\n\nconst = = 3;\n\nfunction list_tags() {\n  return [];\n}\n");
    for found in [py, ts] {
        assert!(!found.clean);
        let names: Vec<_> = found.statements.iter().filter(|s| matches!(s.kind, Kind::Class | Kind::Function)).filter_map(|s| s.name.as_deref()).collect();
        assert_eq!(names, ["Tag", "list_tags"]);
    }
    assert!(read("b.py", "x = 3\n").clean);
}

#[test]
fn another_language_is_said_to_be_unread() {
    assert!(cut("ship.go", "package ship\n").is_none());
}
