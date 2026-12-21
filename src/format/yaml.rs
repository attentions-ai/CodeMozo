//! Reads YAML into a tree that keeps the line of every key and value, for the formats written in
//! YAML. JSON is YAML too, so this reads JSON as well.
//!
//! A value can be written once with an anchor, as `&base`, and named elsewhere, as `*base`. The
//! tree then holds the value in both places, with the lines where it is written. A map takes the
//! keys of the maps that its key `<<` names, except those it says itself.

use crate::facts::Line;
use std::collections::HashMap;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Each key, its line and its value, in the order of the file
    Map(Vec<(String, Line, Node)>),
    List(Vec<Node>),
    /// A single value, as `debug` or `8080`, and its line
    Text(String, Line),
    /// What the tree does not hold, as a value that names itself
    Other,
}

impl Node {
    /// The value of a key of a map
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.entries().iter().find(|(k, ..)| k == key).map(|(_, _, v)| v)
    }

    /// The keys of a map, each with its line and value. Nothing for anything else.
    pub fn entries(&self) -> &[(String, Line, Node)] {
        match self {
            Node::Map(entries) => entries,
            _ => &[],
        }
    }

    /// The items of a list. Nothing for anything else.
    pub fn items(&self) -> &[Node] {
        match self {
            Node::List(items) => items,
            _ => &[],
        }
    }

    pub fn text(&self) -> Option<(&str, Line)> {
        match self {
            Node::Text(text, line) => Some((text, *line)),
            _ => None,
        }
    }
}

enum Open {
    /// The keys so far, the key that waits for its value, and the anchor of the map
    Map(Vec<(String, Line, Node)>, Option<(String, Line)>, usize),
    List(Vec<Node>, usize),
}

/// The most values that the names of anchors may add to one file. A file can be written so that a
/// few lines name each other into more values than a computer holds.
const MOST_NAMED: usize = 200_000;

#[derive(Default)]
struct Builder {
    open: Vec<Open>,
    documents: Vec<Node>,
    /// The value of each anchor that is whole so far, by its number
    anchors: HashMap<usize, Node>,
    /// How many values the names of anchors have added
    named: usize,
}

/// How many values a value holds, itself counted
fn size(node: &Node) -> usize {
    1 + node.items().iter().map(size).sum::<usize>() + node.entries().iter().map(|(.., value)| size(value)).sum::<usize>()
}

/// A map with the keys of the maps that its key `<<` names. What it says itself comes first and wins,
/// and of two maps that it names the first one wins.
fn merged(entries: Vec<(String, Line, Node)>) -> Vec<(String, Line, Node)> {
    if !entries.iter().any(|(key, ..)| key == "<<") {
        return entries;
    }
    let (named, mut own): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(key, ..)| key == "<<");
    for (_, _, from) in named {
        let maps = match from {
            Node::List(items) => items,
            map => vec![map],
        };
        for (key, line, value) in maps.into_iter().flat_map(|map| if let Node::Map(entries) = map { entries } else { Vec::new() }) {
            if !own.iter().any(|(k, ..)| *k == key) {
                own.push((key, line, value));
            }
        }
    }
    own
}

impl Builder {
    /// `anchor` is the number of the value's anchor, or 0 when it has none.
    fn done(&mut self, node: Node, anchor: usize) {
        if anchor > 0 {
            self.anchors.insert(anchor, node.clone());
        }
        match self.open.last_mut() {
            None => self.documents.push(node),
            Some(Open::List(items, _)) => items.push(node),
            Some(Open::Map(entries, key, _)) => match key.take() {
                Some((key, line)) => entries.push((key, line, node)),
                None => {
                    // A key that is a map or a list is kept as no key at all.
                    let (text, line) = node.text().map_or((String::new(), 0), |(t, l)| (t.to_string(), l));
                    *key = Some((text, line));
                }
            },
        }
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, event: Event, mark: Marker) {
        match event {
            Event::MappingStart(anchor, _) => self.open.push(Open::Map(Vec::new(), None, anchor)),
            Event::SequenceStart(anchor, _) => self.open.push(Open::List(Vec::new(), anchor)),
            Event::MappingEnd | Event::SequenceEnd => {
                let (node, anchor) = match self.open.pop() {
                    Some(Open::Map(entries, _, anchor)) => (Node::Map(merged(entries)), anchor),
                    Some(Open::List(items, anchor)) => (Node::List(items), anchor),
                    None => return,
                };
                self.done(node, anchor);
            }
            Event::Scalar(text, _, anchor, _) => self.done(Node::Text(text.to_string(), mark.line() as Line), anchor),
            Event::Alias(anchor) => {
                // An anchor that is not whole yet names itself. That, and more than a file can
                // sensibly hold, is left out.
                let named = self.anchors.get(&anchor).filter(|node| self.named + size(node) <= MOST_NAMED).cloned();
                self.named += named.as_ref().map_or(0, size);
                self.done(named.unwrap_or(Node::Other), 0);
            }
            _ => {}
        }
    }
}

/// Every document of the file. Nothing when it is not YAML.
pub fn read(source: &str) -> Vec<Node> {
    let mut builder = Builder::default();
    if Parser::new_from_str(source).load(&mut builder, true).is_ok() {
        return builder.documents;
    }
    // The parser wants the bracket that closes a list or a map to stand further in than the key
    // that it belongs to. People, and the tools that these files are for, do not.
    let Some(moved) = closers_moved_in(source) else { return Vec::new() };
    let mut builder = Builder::default();
    match Parser::new_from_str(&moved).load(&mut builder, true) {
        Ok(()) => builder.documents,
        Err(_) => Vec::new(),
    }
}

/// The text with each line that only closes a list or a map in brackets, as `]`, moved in as far
/// as the line above it. The lines keep their numbers. Nothing when there is no such line.
fn closers_moved_in(source: &str) -> Option<String> {
    let mut out = String::with_capacity(source.len() + 64);
    let (mut above, mut any) = (0, false);
    for line in source.split_inclusive('\n') {
        let text = line.trim_start_matches(' ');
        let indent = line.len() - text.len();
        if matches!(text.trim_end(), "]" | "}" | "]," | "},") && indent < above {
            out.extend(std::iter::repeat_n(' ', above - indent));
            any = true;
        } else if !text.trim().is_empty() {
            above = indent;
        }
        out.push_str(line);
    }
    any.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_in_brackets_can_close_under_its_key() {
        let text = "services:\n  rope:\n    healthcheck:\n      test: [\n          \"CMD\",\n          \"true\",\n      ]\n    image: rope\n";
        let documents = read(text);
        let rope = documents[0].get("services").and_then(|s| s.get("rope")).unwrap();
        assert_eq!(rope.get("healthcheck").and_then(|h| h.get("test")).map(|t| t.items().len()), Some(2));
        assert_eq!(rope.get("image").and_then(Node::text), Some(("rope", 8)));
        // A file that is broken in another way still holds nothing.
        assert!(read("a: [1, 2\nb: }\n").is_empty());
    }

    #[test]
    fn keeps_the_lines() {
        let text = "services:\n  rope:\n    ports: [80, 81]\n    image: rope\n---\nkind: Deployment\n";
        let documents = read(text);
        assert_eq!(documents.len(), 2);
        let rope = documents[0].get("services").and_then(|s| s.get("rope")).unwrap();
        assert_eq!(rope.get("image").and_then(Node::text), Some(("rope", 4)));
        assert_eq!(rope.get("ports").map(|p| p.items().len()), Some(2));
        assert_eq!(rope.entries()[0].1, 3);
        assert_eq!(documents[1].get("kind").and_then(Node::text), Some(("Deployment", 6)));
    }

    #[test]
    fn json_is_yaml() {
        let documents = read("{\n  \"Logging\": {\n    \"Level\": \"Debug\"\n  }\n}\n");
        assert_eq!(documents[0].get("Logging").and_then(|l| l.get("Level")).and_then(Node::text), Some(("Debug", 3)));
    }

    #[test]
    fn not_yaml() {
        assert_eq!(read("a: {{ b }}: ["), []);
    }

    #[test]
    fn a_name_for_an_anchor_gives_what_the_anchor_holds() {
        let text = "tools: &tools\n  - ./tools:/tools\nbase: &base\n  image: lamp\n  volumes: *tools\nlamp:\n  <<: *base\n  image: lantern\n  port: 80\n";
        let lamp = read(text)[0].get("lamp").cloned().unwrap();
        // What the map says itself comes first and wins. The rest keeps the line where it is written.
        let keys: Vec<(&str, Line)> = lamp.entries().iter().map(|(k, line, _)| (&**k, *line)).collect();
        assert_eq!(keys, [("image", 8), ("port", 9), ("volumes", 5)]);
        assert_eq!(lamp.get("image").and_then(Node::text), Some(("lantern", 8)));
        assert_eq!(lamp.get("volumes").map(|v| v.items()[0].text()), Some(Some(("./tools:/tools", 2))));
    }

    #[test]
    fn of_a_list_of_anchors_the_first_one_wins() {
        let text = "a: &a {x: 1}\nb: &b {x: 2, y: 2}\nc:\n  <<: [*a, *b]\n";
        let c = read(text)[0].get("c").cloned().unwrap();
        assert_eq!(c.get("x").and_then(Node::text).map(|t| t.0), Some("1"));
        assert_eq!(c.get("y").and_then(Node::text).map(|t| t.0), Some("2"));
    }

    #[test]
    fn anchors_that_grow_without_end_are_cut() {
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for i in 1..12 {
            text += &format!("a{i}: &a{i} [*a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}]\n", p = i - 1);
        }
        // Ten times ten, twelve times over, would be more items than a computer holds.
        fn count(node: &Node) -> usize {
            1 + node.items().iter().map(count).sum::<usize>() + node.entries().iter().map(|(.., v)| count(v)).sum::<usize>()
        }
        let total: usize = read(&text).iter().map(count).sum();
        assert!(total < 2 * MOST_NAMED, "{total}");
    }
}
