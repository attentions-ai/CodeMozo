//! Reads lists of services in YAML files, such as the one a gateway uses to send calls on.

use crate::facts::Line;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::Marker;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub line: Line,
    pub address: String,
}

/// Keys that hold the address of a service
const ADDRESS: [&str; 7] = ["url", "base_url", "address", "upstream", "target", "host", "uri"];

#[derive(Default)]
struct Reader {
    /// For each open list or map: the key that is waiting for its value. `None` is a list.
    open: Vec<Option<Option<(String, Line)>>>,
    entries: Vec<Entry>,
}

impl Reader {
    fn value_done(&mut self) {
        if let Some(Some(key)) = self.open.last_mut() {
            *key = None;
        }
    }
}

impl MarkedEventReceiver for Reader {
    fn on_event(&mut self, event: Event, mark: Marker) {
        match event {
            Event::MappingStart(..) => self.open.push(Some(None)),
            Event::SequenceStart(..) => self.open.push(None),
            Event::MappingEnd | Event::SequenceEnd => {
                self.open.pop();
                self.value_done();
            }
            Event::Alias(_) => self.value_done(),
            Event::Scalar(text, ..) => {
                let Some(Some(key)) = self.open.last_mut() else { return };
                let Some((name, line)) = key.take() else {
                    *key = Some((text, mark.line() as Line));
                    return;
                };
                if !(text.contains("://") || text.starts_with("${")) {
                    return;
                }
                let above = self.open.iter().rev().nth(1).and_then(|o| o.as_ref()).and_then(|k| k.as_ref());
                let name = match above {
                    Some((above, _)) if ADDRESS.contains(&name.as_str()) => above.clone(),
                    _ => name,
                };
                self.entries.push(Entry { name, line, address: text });
            }
            _ => {}
        }
    }
}

/// Every name with a web address. Empty when the file is something else.
pub fn read(source: &str) -> Vec<Entry> {
    let mut reader = Reader::default();
    match Parser::new_from_str(source).load(&mut reader, true) {
        Ok(()) => reader.entries,
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_shapes() {
        let text = "services:\n  berths:\n    login: no\n    url: http://a/b\n    roles: [x, y]\n  cargo: http://c\nname: x\n";
        let entry = |name: &str, line, address: &str| Entry { name: name.into(), line, address: address.into() };
        assert_eq!(read(text), [entry("berths", 4, "http://a/b"), entry("cargo", 6, "http://c")]);
        assert_eq!(read("a: {{ b }}: ["), []);
    }
}
