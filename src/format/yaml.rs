//! Reads YAML into a tree that keeps the line of every key and value, for the formats written in
//! YAML. JSON is YAML too, so this reads JSON as well.

use crate::facts::Line;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Each key, its line and its value, in the order of the file
    Map(Vec<(String, Line, Node)>),
    List(Vec<Node>),
    /// A single value, as `debug` or `8080`, and its line
    Text(String, Line),
    /// What the tree does not follow, as a reference to an anchor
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
    Map(Vec<(String, Line, Node)>, Option<(String, Line)>),
    List(Vec<Node>),
}

#[derive(Default)]
struct Builder {
    open: Vec<Open>,
    documents: Vec<Node>,
}

impl Builder {
    fn done(&mut self, node: Node) {
        match self.open.last_mut() {
            None => self.documents.push(node),
            Some(Open::List(items)) => items.push(node),
            Some(Open::Map(entries, key)) => match key.take() {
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
            Event::MappingStart(..) => self.open.push(Open::Map(Vec::new(), None)),
            Event::SequenceStart(..) => self.open.push(Open::List(Vec::new())),
            Event::MappingEnd | Event::SequenceEnd => {
                let node = match self.open.pop() {
                    Some(Open::Map(entries, _)) => Node::Map(entries),
                    Some(Open::List(items)) => Node::List(items),
                    None => return,
                };
                self.done(node);
            }
            Event::Scalar(text, ..) => self.done(Node::Text(text.to_string(), mark.line() as Line)),
            Event::Alias(_) => self.done(Node::Other),
            _ => {}
        }
    }
}

/// Every document of the file. Nothing when it is not YAML.
pub fn read(source: &str) -> Vec<Node> {
    let mut builder = Builder::default();
    match Parser::new_from_str(source).load(&mut builder, true) {
        Ok(()) => builder.documents,
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
