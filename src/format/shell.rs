//! A line of the shell, as a Dockerfile's `RUN` or a Compose `command:` holds: the programs that it
//! starts and the words given to each. It is read with the grammar of the shell.

use tree_sitter::{Node, Parser};

/// Each program that a line of the shell starts, as the words written. A word that the line does
/// not give whole, as one with a variable, is empty.
pub fn programs(text: &str) -> Vec<Vec<String>> {
    let mut parser = Parser::new();
    let language = tree_sitter::Language::new(tree_sitter_bash::LANGUAGE);
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(text, None)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    commands(tree.root_node(), text, &mut out);
    out
}

fn commands(node: Node, text: &str, out: &mut Vec<Vec<String>>) {
    if node.kind() == "command" {
        let mut words = Vec::new();
        let mut cursor = node.walk();
        let mut more = cursor.goto_first_child();
        while more {
            if matches!(cursor.field_name(), Some("name" | "argument")) {
                words.push(word(cursor.node(), text));
            }
            more = cursor.goto_next_sibling();
        }
        if !words.is_empty() {
            out.push(words);
        }
        return;
    }
    for child in node.named_children(&mut node.walk()) {
        commands(child, text, out);
    }
}

/// The text of a word when the line gives it whole: `app/main.py`, `"app/main.py"`, `'two words'`
fn word(node: Node, text: &str) -> String {
    let raw = node.utf8_text(text.as_bytes()).unwrap_or_default();
    match node.kind() {
        "command_name" => node.named_child(0).map(|n| word(n, text)).unwrap_or_default(),
        "word" | "number" if !raw.contains(['$', '`', '*', '?']) => raw.replace('\\', ""),
        "raw_string" => raw.trim_matches('\'').to_string(),
        "string" => {
            let whole = node.named_children(&mut node.walk()).all(|c| c.kind() == "string_content");
            if whole { raw.trim_matches('"').to_string() } else { String::new() }
        }
        "concatenation" => {
            let parts: Vec<String> = node.named_children(&mut node.walk()).map(|c| word(c, text)).collect();
            if parts.iter().any(String::is_empty) { String::new() } else { parts.concat() }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_program_of_a_line_and_its_words() {
        let got = programs("exec python -u \"app/main.py\" --port $PORT && LOG=1 ./tools/start.sh 'two words'; node b.js");
        assert_eq!(got, [
            vec!["exec", "python", "-u", "app/main.py", "--port", ""],
            vec!["./tools/start.sh", "two words"],
            vec!["node", "b.js"],
        ]);
    }

    #[test]
    fn a_program_inside_a_test_or_a_loop_is_found() {
        let got = programs("if [ -f x ]; then python a.py; fi\nfor f in *.py; do python \"$f\"; done");
        assert_eq!(got, [vec!["python", "a.py"], vec!["python", ""]]);
    }

    #[test]
    fn a_line_broken_with_a_backslash_is_one_line() {
        assert_eq!(programs("pip install a \\\n  && python b.py"), [vec!["pip", "install", "a"], vec!["python", "b.py"]]);
    }
}
