//! Says what kind of edit a change makes to the line that declares something, from the text
//! before and after: a new parameter, another type that it gives back, a new value, or nothing
//! that a use can see, as a comment. It reads the two texts and compares their parts. Where the
//! text does not show the kind, it says so, and the caller treats the edit as any change.

/// What changed in a declaration, as far as its text shows
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edit {
    /// Only a comment or spacing
    Same,
    /// A type hint that the language does not check, or a keyword as `var` to `const`
    Hint,
    /// The value of a variable, or the default value of a parameter
    Value,
    /// Only parameters that a caller may leave out were added at the end
    Optional,
    /// The text does not show the kind
    Unknown,
    /// Another type that it gives back, or another type of a field or a column
    Returns,
    /// A parameter that must be given was added, or one was taken out, moved or given another type
    Parameters,
}

/// How the parameters of a language are written
#[derive(Clone, Copy, PartialEq)]
enum Family {
    Python,
    /// TypeScript: `name?: Type = value`
    Script,
    /// JavaScript: the same, and a caller may leave any parameter out
    Loose,
    /// Rust, Kotlin, Swift and Scala: `name: Type`
    NameFirst,
    /// Java, C#, C, C++, Go, PHP, Dart and the rest: the whole text of a parameter is its name
    Other,
}

fn ending(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or("", |(_, end)| end)
}

fn family(path: &str) -> Family {
    match ending(path) {
        "py" | "pyi" => Family::Python,
        "ts" | "tsx" | "mts" | "cts" => Family::Script,
        "js" | "jsx" | "mjs" | "cjs" => Family::Loose,
        "rs" | "kt" | "kts" | "swift" | "scala" => Family::NameFirst,
        _ => Family::Other,
    }
}

/// What starts a comment that goes to the end of the line
fn comment(path: &str) -> Option<&'static str> {
    match ending(path) {
        "py" | "pyi" | "rb" | "sh" | "bash" | "yaml" | "yml" | "toml" | "env" | "r" | "R" | "pl" | "ex" | "exs" | "jl" | "ps1" => Some("#"),
        "sql" | "lua" | "hs" | "elm" => Some("--"),
        "erl" => Some("%"),
        "" | "md" | "json" | "ml" | "txt" => None,
        _ => Some("//"),
    }
}

/// A line without its comment. A mark inside a string stays.
fn without_comment<'a>(line: &'a str, mark: Option<&str>) -> &'a str {
    let Some(mark) = mark else { return line };
    for (at, _) in line.match_indices(mark) {
        let before = &line[..at];
        let quotes = |q: char| before.chars().filter(|c| *c == q).count() % 2 == 0;
        // `http://host` is no comment.
        if quotes('"') && quotes('\'') && quotes('`') && !(mark == "//" && before.ends_with(':')) {
            return before;
        }
    }
    line
}

/// The text of a declaration with no comments, and with one space where there was any
pub fn clean(text: &str, path: &str) -> String {
    let mark = comment(path);
    let words: Vec<&str> = text.lines().flat_map(|line| without_comment(line, mark).split_whitespace()).collect();
    let joined = words.join(" ");
    // Spaces next to a bracket or a comma mean nothing.
    let mut out = String::with_capacity(joined.len());
    let chars: Vec<char> = joined.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let tight = |c: char| matches!(c, '(' | ')' | ',' | '[' | ']');
        if *c == ' ' && (i > 0 && tight(chars[i - 1]) || chars.get(i + 1).is_some_and(|n| tight(*n))) {
            continue;
        }
        out.push(*c);
    }
    // A comma after the last parameter means nothing.
    out.replace(",)", ")").trim_end_matches(',').to_string()
}

/// Whether the brackets of a text are all closed
pub fn closed(text: &str) -> bool {
    let mut depth = 0i32;
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth <= 0
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// What is before the name, inside the brackets after it, and after them
fn parts<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str, &'a str)> {
    for (at, _) in text.match_indices(name) {
        let after = &text[at + name.len()..];
        if text[..at].chars().next_back().is_some_and(is_word) || !after.starts_with('(') {
            continue;
        }
        let mut depth = 0;
        for (i, c) in after.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((&text[..at], &after[1..i], after[i + 1..].trim()));
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    None
}

/// The parts of a text between the commas that are in no bracket
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0, 0, Vec::new());
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            // `->` and `=>` close nothing.
            '>' if !text[..i].ends_with(['-', '=']) => depth -= 1,
            _ if c == at && depth <= 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(text[start..].trim());
    out.retain(|p| !p.is_empty());
    out
}

/// The place of the `=` that gives a value, in no bracket
fn value_at(text: &str) -> Option<usize> {
    let mut depth = 0;
    let bytes = text.as_bytes();
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '=' if depth <= 0 => {
                let before = if i > 0 { bytes[i - 1] } else { b' ' };
                let after = bytes.get(i + 1).copied().unwrap_or(b' ');
                if !matches!(before, b'=' | b'!' | b'<' | b'>' | b':') && !matches!(after, b'=' | b'>') {
                    return Some(i);
                }
                // `:=` of Go and of Makefiles gives a value too.
                if before == b':' {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

struct Parameter<'a> {
    /// What a caller knows it by: its name, or its whole text where the name cannot be told
    name: &'a str,
    /// Its type, as far as it is written
    kind: &'a str,
    /// Its default value
    value: Option<&'a str>,
    /// A caller may leave it out
    optional: bool,
}

fn parameter(text: &str, family: Family) -> Parameter<'_> {
    let (left, value) = match value_at(text) {
        Some(at) => (text[..at].trim().trim_end_matches(':').trim(), Some(text[at + 1..].trim())),
        None => (text, None),
    };
    // `*ships` of Python, `...ships` of JavaScript and `ships ...Ship` of Go take any number. The
    // dots inside a type hint, as `Callable[..., None]`, do not.
    let rest = left.starts_with('*') || left.starts_with("...") || (family == Family::Other && left.contains("..."));
    let (name, kind) = match family {
        Family::Other => (left, ""),
        _ => match split(left, ':')[..] {
            [name, ..] if left.contains(':') => (name, left[left.find(':').unwrap_or(0) + 1..].trim()),
            _ => (left, ""),
        },
    };
    let asked = name.ends_with('?');
    // JavaScript gives `undefined` for a parameter that a caller leaves out.
    Parameter { name: name.trim_end_matches('?').trim(), kind, value, optional: value.is_some() || rest || asked || family == Family::Loose }
}

/// What a change of the parameters is
fn parameters(old: &str, new: &str, family: Family) -> Edit {
    let read = |text| split(text, ',').into_iter().map(|p| parameter(p, family)).collect::<Vec<_>>();
    let (old, new) = (read(old), read(new));
    let same = |a: &Parameter, b: &Parameter| a.name == b.name && a.optional == b.optional;
    if old.len() == new.len() {
        let pairs = || old.iter().zip(&new);
        if pairs().all(|(a, b)| a.name == b.name) {
            // A default value was taken away, so a caller that left the parameter out breaks.
            if pairs().any(|(a, b)| a.optional && !b.optional) {
                return Edit::Parameters;
            }
            // Another type of a parameter. Python does not check it. Elsewhere the text does
            // not show whether what a caller passes still fits.
            if pairs().any(|(a, b)| a.kind != b.kind) && family != Family::Python {
                return Edit::Unknown;
            }
            if pairs().any(|(a, b)| !a.optional && b.optional) {
                return Edit::Optional;
            }
            return if pairs().any(|(a, b)| a.value != b.value) { Edit::Value } else { Edit::Hint };
        }
        let names = |all: &[Parameter]| {
            let mut names: Vec<String> = all.iter().map(|p| p.name.to_string()).collect();
            names.sort();
            names
        };
        // The same parameters in another order
        if names(&old) == names(&new) {
            return Edit::Parameters;
        }
        // A new name of a parameter. JavaScript and TypeScript pass by place only. In other
        // languages a caller may pass by name, or the text may be a new type.
        let renamed = pairs().all(|(a, b)| a.kind == b.kind && a.optional == b.optional && a.value == b.value);
        return if renamed && matches!(family, Family::Script | Family::Loose) { Edit::Hint } else { Edit::Unknown };
    }
    let kept = old.len() < new.len() && old.iter().zip(&new).all(|(a, b)| same(a, b) && (a.kind == b.kind || family == Family::Python));
    if kept && new[old.len()..].iter().all(|p| p.optional) {
        return Edit::Optional;
    }
    Edit::Parameters
}

/// What is written after the parameters, without the mark that opens the body
fn gives(tail: &str) -> &str {
    tail.trim_end_matches(['{', ':', ';']).trim()
}

/// What changed between two texts of the declaration of `name`, a symbol of this kind in a file
/// at this path. Each text is the whole declaration: for a function, up to the end of its
/// parameters and of the line.
pub fn compare(old: &str, new: &str, name: &str, kind: &str, path: &str) -> Edit {
    let (old, new) = (clean(old, path), clean(new, path));
    if old == new {
        return Edit::Same;
    }
    let family = family(path);
    match kind {
        "function" | "method" => {
            let (Some((old_head, old_in, old_tail)), Some((new_head, new_in, new_tail))) = (parts(&old, name), parts(&new, name)) else {
                return Edit::Unknown;
            };
            // What is before the name: whether it waits, who may see it, and in some languages
            // the type that it gives back.
            if old_head != new_head {
                return Edit::Unknown;
            }
            let inside = if old_in == new_in { Edit::Same } else { parameters(old_in, new_in, family) };
            let (old_gives, new_gives) = (gives(old_tail), gives(new_tail));
            let after = match () {
                _ if old_gives == new_gives => Edit::Same,
                // The body of a function that is one expression
                _ if old_gives.starts_with('=') || new_gives.starts_with('=') => Edit::Value,
                // Python does not check the type that a function says it gives back.
                _ if family == Family::Python => Edit::Hint,
                _ if old_gives.contains('{') || new_gives.contains('{') => Edit::Unknown,
                _ => Edit::Returns,
            };
            inside.max(after)
        }
        "class" | "module" => Edit::Unknown,
        // The line of a column is its name and its type.
        "column" => Edit::Returns,
        _ => {
            let (Some(old_at), Some(new_at)) = (value_at(&old), value_at(&new)) else { return Edit::Unknown };
            let (old_left, old_value) = (old[..old_at].trim(), old[old_at + 1..].trim());
            let (new_left, new_value) = (new[..new_at].trim(), new[new_at + 1..].trim());
            let value = if old_value == new_value { Edit::Hint } else { Edit::Value };
            if old_left == new_left {
                return value;
            }
            const KEYWORDS: [&str; 12] = ["var", "let", "const", "val", "final", "static", "readonly", "export", "pub", "mut", "local", "my"];
            let plain = |left: &str| left.split(' ').filter(|w| !KEYWORDS.contains(w)).collect::<Vec<_>>().join(" ").trim_end_matches(':').to_string();
            if plain(old_left) == plain(new_left) || family == Family::Python {
                return value;
            }
            Edit::Returns
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, compare};

    fn function(old: &str, new: &str, path: &str) -> Edit {
        compare(old, new, "moor", "function", path)
    }

    #[test]
    fn a_comment_or_spacing_changes_nothing() {
        assert_eq!(function("def moor(ship, rope):", "def moor(ship,  rope):  # with a rope", "a.py"), Edit::Same);
        assert_eq!(function("function moor(ship) {", "function moor( ship ) { // tie it", "a.js"), Edit::Same);
        assert_eq!(function("def moor(\n    ship,\n    rope,\n):", "def moor(ship, rope):", "a.py"), Edit::Same);
        // A mark inside a string is no comment.
        assert_eq!(function("def moor(ship, mark=\"#\"):", "def moor(ship, mark=\"# \"):", "a.py"), Edit::Value);
    }

    #[test]
    fn a_type_hint_of_python_is_not_checked() {
        assert_eq!(function("def moor(ship, rope):", "def moor(ship: Ship, rope: str) -> bool:", "a.py"), Edit::Hint);
        assert_eq!(function("def moor(ship) -> bool:", "def moor(ship) -> Knot:", "a.py"), Edit::Hint);
        assert_eq!(function("def moor(ship, tie):", "def moor(ship: Ship, tie: Callable[..., None]) -> bytes:", "a.py"), Edit::Hint);
        assert_eq!(function("function moor(ship): boolean {", "function moor(ship): Knot {", "a.ts"), Edit::Returns);
        // TypeScript checks the type of a parameter.
        // TypeScript checks the type of a parameter, but the text does not show whether what a
        // caller passes still fits.
        assert_eq!(function("function moor(ship: Ship) {", "function moor(ship: Boat) {", "a.ts"), Edit::Unknown);
        assert_eq!(function("func moor(ship Ship) error {", "func moor(ship Boat) error {", "a.go"), Edit::Unknown);
    }

    #[test]
    fn a_parameter_that_must_be_given_breaks_and_one_with_a_default_does_not() {
        assert_eq!(function("def moor(ship):", "def moor(ship, rope):", "a.py"), Edit::Parameters);
        assert_eq!(function("def moor(ship):", "def moor(ship, rope=None):", "a.py"), Edit::Optional);
        assert_eq!(function("def moor(ship):", "def moor(ship, *ropes, tight: bool = False):", "a.py"), Edit::Optional);
        assert_eq!(function("def moor(ship, rope):", "def moor(ship):", "a.py"), Edit::Parameters);
        assert_eq!(function("def moor(ship, rope):", "def moor(rope, ship):", "a.py"), Edit::Parameters);
        assert_eq!(function("def moor(ship, rope=1):", "def moor(ship, rope=2):", "a.py"), Edit::Value);
        // A default value that is taken away breaks, and one that is given does not.
        assert_eq!(function("def moor(ship, rope=1):", "def moor(ship, rope):", "a.py"), Edit::Parameters);
        assert_eq!(function("def moor(ship, rope):", "def moor(ship, rope=None):", "a.py"), Edit::Optional);
        // A new name of a parameter: Python may pass it by name, JavaScript passes by place.
        assert_eq!(function("def moor(ship, rope):", "def moor(ship, line):", "a.py"), Edit::Unknown);
        assert_eq!(function("function moor(ship, rope) {", "function moor(ship, line) {", "a.js"), Edit::Hint);
        // JavaScript lets a caller leave any parameter out.
        assert_eq!(function("function moor(ship) {", "function moor(ship, rope) {", "a.js"), Edit::Optional);
        assert_eq!(function("function moor(ship: Ship) {", "function moor(ship: Ship, rope?: Rope) {", "a.ts"), Edit::Optional);
        assert_eq!(function("function moor(ship: Ship) {", "function moor(ship: Ship, rope: Rope) {", "a.ts"), Edit::Parameters);
        assert_eq!(function("export function moor(ship) {", "export function moor(ship, ...ropes) {", "a.js"), Edit::Optional);
        assert_eq!(function("public void moor(Ship ship) {", "public void moor(Ship ship, Rope rope) {", "A.java"), Edit::Parameters);
        assert_eq!(function("func moor(ship Ship) error {", "func moor(ship Ship, rope Rope) error {", "a.go"), Edit::Parameters);
        assert_eq!(function("fn moor(ship: &Ship) -> Knot {", "fn moor(ship: &Ship, rope: Rope) -> Knot {", "a.rs"), Edit::Parameters);
        assert_eq!(compare("public void Moor(Ship ship)", "public void Moor(Ship ship, int turns = 2)", "Moor", "method", "A.cs"), Edit::Optional);
    }

    #[test]
    fn what_it_gives_back_is_read_after_the_parameters() {
        assert_eq!(function("function moor(ship: Ship): Knot {", "function moor(ship: Ship): Knot[] {", "a.ts"), Edit::Returns);
        assert_eq!(function("func moor(ship Ship) error {", "func moor(ship Ship) (Knot, error) {", "a.go"), Edit::Returns);
        assert_eq!(function("fn moor(ship: &Ship) -> Knot {", "fn moor(ship: &Ship) -> Option<Knot> {", "a.rs"), Edit::Returns);
        // What is before the name may be the type, or who may see it: the text does not say.
        assert_eq!(function("public Knot moor(Ship ship) {", "public Rope moor(Ship ship) {", "A.java"), Edit::Unknown);
        assert_eq!(function("def moor(ship):", "async def moor(ship):", "a.py"), Edit::Unknown);
    }

    #[test]
    fn a_variable_has_a_keyword_a_type_and_a_value() {
        let variable = |old: &str, new: &str, path: &str| compare(old, new, "LINES", "variable", path);
        assert_eq!(variable("var LINES = 4;", "const LINES = 4;", "a.js"), Edit::Hint);
        assert_eq!(variable("LINES = 4", "LINES: int = 4", "a.py"), Edit::Hint);
        assert_eq!(variable("LINES = 4", "LINES = 5", "a.py"), Edit::Value);
        assert_eq!(variable("const LINES: number = 4;", "const LINES: string = \"4\";", "a.ts"), Edit::Returns);
        assert_eq!(variable("LINES", "LINES: int", "a.py"), Edit::Unknown);
        assert_eq!(compare("depth INT,", "depth BIGINT,", "depth", "column", "a.sql"), Edit::Returns);
        assert_eq!(compare("class Ship(Hull):", "class Ship(Hull, Deck):", "Ship", "class", "a.py"), Edit::Unknown);
    }
}
