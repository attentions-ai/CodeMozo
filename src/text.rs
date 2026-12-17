//! Text that the code says only in part, such as the address of a web call.

use crate::facts::Line;
use crate::names::SymId;
use crate::world::{FileId, RepoId};

/// Where a router or an app is made
pub type Site = (FileId, Line);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Piece {
    Known(String),
    /// A value that is not in the code, by the name it has there
    Unknown(Unknown),
    /// What callers give to this parameter. `object` is set for a constructor: the class that is made.
    Param { function: SymId, object: Option<SymId>, name: String },
    /// The app itself, as in `TestClient(app)`
    App(Site),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Unknown {
    pub repo: RepoId,
    /// Empty when it has no name
    pub name: String,
    /// The value of a setting when nothing else sets it
    pub default: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Text(pub Vec<Piece>);

/// Longer text is a message or a query, never an address.
const LONGEST: usize = 400;
const MOST_PIECES: usize = 24;
const MOST_TEXTS: usize = 8;

impl Text {
    pub fn known(text: &str) -> Text {
        Text(vec![Piece::Known(text.to_string())])
    }

    pub fn unknown(repo: RepoId, name: &str) -> Text {
        Text(vec![Piece::Unknown(Unknown { repo, name: name.to_string(), default: None })])
    }

    pub fn as_known(&self) -> Option<String> {
        self.0.iter().map(|p| if let Piece::Known(t) = p { Some(t.as_str()) } else { None }).collect()
    }

    /// It is only what a caller gives, so it may be no text at all.
    pub fn is_param(&self) -> bool {
        !self.0.is_empty() && self.0.iter().all(|p| matches!(p, Piece::Param { .. }))
    }

    pub fn add(&mut self, piece: Piece) {
        match (self.0.last_mut(), piece) {
            (_, Piece::Known(t)) if t.is_empty() => {}
            (Some(Piece::Known(old)), Piece::Known(more)) => old.push_str(&more),
            (_, piece) => self.0.push(piece),
        }
    }

    pub fn then(mut self, more: &Text) -> Text {
        for piece in &more.0 {
            self.add(piece.clone());
        }
        self
    }

    pub fn fits(&self) -> bool {
        let length: usize = self.0.iter().map(|p| if let Piece::Known(t) = p { t.len() } else { 1 }).sum();
        length <= LONGEST && self.0.len() <= MOST_PIECES
    }

    /// Takes characters off the start, the end or both.
    pub fn trim(mut self, chars: &str, start: bool, end: bool) -> Text {
        if start && let Some(Piece::Known(t)) = self.0.first_mut() {
            *t = t.trim_start_matches(|c| chars.contains(c)).to_string();
        }
        if end && let Some(Piece::Known(t)) = self.0.last_mut() {
            *t = t.trim_end_matches(|c| chars.contains(c)).to_string();
        }
        self.0.retain(|p| !matches!(p, Piece::Known(t) if t.is_empty()));
        self
    }

    /// Puts other text in the place of some pieces. One piece can be several things.
    pub fn fill(&self, mut with: impl FnMut(&Piece) -> Option<Vec<Text>>) -> Vec<Text> {
        let mut out = vec![Text::default()];
        for piece in &self.0 {
            match with(piece).filter(|all| !all.is_empty()) {
                None => out.iter_mut().for_each(|t| t.add(piece.clone())),
                Some(all) => {
                    let mut more: Vec<Text> = Vec::new();
                    for text in out.iter().flat_map(|t| all.iter().map(|new| t.clone().then(new))) {
                        if more.len() < MOST_TEXTS && text.fits() && !more.contains(&text) {
                            more.push(text);
                        }
                    }
                    out = more;
                }
            }
        }
        out
    }

    /// Pieces that fill exactly one part of a path, as in `/ships/{name}/sail`. What they hold does
    /// not matter for finding the route. The first piece is never one: it can be the address.
    pub fn is_path_part(&self, i: usize) -> bool {
        let before = i > 0 && matches!(&self.0[i - 1], Piece::Known(t) if t.ends_with('/') && !t.ends_with("://"));
        let after = match self.0.get(i + 1) {
            None => true,
            Some(Piece::Known(t)) => t.starts_with(['/', '?']),
            Some(_) => false,
        };
        before && after
    }
}

/// Small words of a name: `BerthServiceClient` and `berths_url` both give `berth`.
/// Words that say nothing about which service it is are left out.
pub fn words(name: &str) -> Vec<String> {
    const EMPTY: [&str; 42] = [
        "service", "svc", "api", "client", "url", "uri", "base", "http", "https", "host", "address", "endpoint", "app",
        "server", "internal", "external", "public", "private", "the", "get", "default", "config", "setting", "v1", "v2",
        "v3", "web", "backend", "prod", "dev", "staging", "com", "org", "net", "local", "route", "async", "self",
        "webhook", "token", "health", "callback",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut last_small = false;
    let mut done = |word: &mut String| {
        let mut w = std::mem::take(word).to_lowercase();
        if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") {
            w.pop();
        }
        if w.len() > 1 && !EMPTY.contains(&w.as_str()) && !out.contains(&w) {
            out.push(w);
        }
    };
    for c in name.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && last_small) {
            done(&mut word);
        }
        if c.is_alphanumeric() {
            word.push(c);
        }
        last_small = c.is_lowercase() || c.is_numeric();
    }
    done(&mut word);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_names() {
        assert_eq!(words("BerthServiceClient"), ["berth"]);
        assert_eq!(words("front_door_url"), ["front", "door"]);
        assert_eq!(words("CARGO-desk"), ["cargo", "desk"]);
        assert_eq!(words("base_url"), Vec::<String>::new());
    }

    #[test]
    fn path_parts() {
        let part = |name: &str| Piece::Unknown(Unknown { repo: 0, name: name.into(), default: None });
        let known = |t: &str| Piece::Known(t.into());
        let text = Text(vec![part("url"), known("/ships/"), part("id"), known("/sail"), part("rest")]);
        assert!(!text.is_path_part(0) && text.is_path_part(2) && !text.is_path_part(4));
    }

    #[test]
    fn filling() {
        let param = Piece::Param { function: 1, object: None, name: "path".into() };
        let text = Text(vec![Piece::Known("/a".into()), param]);
        let filled = text.fill(|p| matches!(p, Piece::Param { .. }).then(|| vec![Text::known("/b"), Text::known("/c")]));
        assert_eq!(filled, [Text::known("/a/b"), Text::known("/a/c")]);
    }
}
