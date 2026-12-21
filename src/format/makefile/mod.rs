//! Makefiles: the tasks of a project. Each line of a task, under `name:` and after a tab, is a
//! line of the shell that runs in the folder of the file, as `python tools/trim.py`. A name that
//! the file gives a plain value, as `PYTHON ?= python3`, is that value in `$(PYTHON)`.

use super::{Command, Config, Spec};
use crate::facts::Line;
use std::collections::HashMap;

pub static SPEC: Spec = Spec { name: "Makefile", claims, read, home: super::folder, largest: super::LARGEST };

/// `Makefile`, `makefile`, `GNUmakefile`, and the files that they take in, as `tools.mk`
fn claims(name: &str) -> bool {
    matches!(name, "Makefile" | "makefile" | "GNUmakefile") || name.ends_with(".mk")
}

fn read(source: &str) -> Config {
    // Each line with the lines that go on after a backslash, and the number of its first line
    let mut lines: Vec<(Line, String)> = Vec::new();
    let mut open = false;
    for (i, text) in source.lines().enumerate() {
        let (text, goes_on) = text.strip_suffix('\\').map_or((text, false), |t| (t, true));
        match lines.last_mut().filter(|_| open) {
            Some((_, line)) => *line += &format!(" {}", text.trim_start()),
            None => lines.push((i as Line + 1, text.to_string())),
        }
        open = goes_on;
    }
    let mut values: HashMap<String, String> = HashMap::new();
    let mut commands = Vec::new();
    let mut task: Option<String> = None;
    for (line, text) in lines {
        if let Some(recipe) = text.strip_prefix('\t') {
            // `@` hides the line, `-` goes on after a failure, `+` always runs: none is the program.
            let shell = filled(recipe.trim_start_matches(['@', '-', '+', ' ']), &values);
            let programs = super::shell::programs(&shell);
            if let Some(name) = task.clone().filter(|_| !programs.is_empty()) {
                commands.push(Command { name, line, programs, ..Command::default() });
            }
            continue;
        }
        let plain = text.split('#').next().unwrap_or_default().trim_end();
        if plain.trim().is_empty() {
            continue;
        }
        // `NAME = value`, `NAME := value`, `NAME ?= value`
        if let Some((name, value)) = plain.split_once('=')
            && let name = name.trim_end_matches([':', '?', '+', '!', ' '])
            && !name.is_empty()
            && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            let value = filled(value.trim(), &values);
            match value.contains('$') || plain[..plain.find('=').unwrap_or(0)].ends_with('+') {
                true => values.remove(name),
                false => values.insert(name.to_string(), value),
            };
            task = None;
            continue;
        }
        // `name: what it needs`. A task with a name made of other names, as `$(OUT)/%.o`, is kept
        // out: its lines run for files that the file does not write down.
        task = plain.split_once(':').map(|(names, _)| names.trim()).filter(|n| !n.is_empty() && !n.contains(['$', '%'])).map(|n| n.split_whitespace().next().unwrap_or(n).to_string());
    }
    Config { commands, ..Config::default() }
}

/// The text with the value of each `$(NAME)` and `${NAME}` that the file gives one, and `$$` as
/// the `$` that the shell gets. A name with no value stays, and the shell reads it as unknown.
fn filled(text: &str, values: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let close = match after.chars().next() {
            Some('(') => ')',
            Some('{') => '}',
            Some('$') => {
                out.push('$');
                rest = &after[1..];
                continue;
            }
            // `$@`, `$<` and the like are names that only make knows.
            _ => {
                out.push_str("$(make)");
                rest = after.get(1..).unwrap_or_default();
                continue;
            }
        };
        let Some(end) = after.find(close) else { break };
        match values.get(after[1..end].trim()) {
            Some(value) => out.push_str(value),
            None => out.push_str("$(make)"),
        }
        rest = &after[end + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(source: &str) -> Vec<(String, Line, Vec<String>)> {
        read(source).commands.into_iter().map(|c| (c.name, c.line, c.programs.iter().map(|p| p.join(" ")).collect())).collect()
    }

    #[test]
    fn each_line_of_a_task_with_the_values_of_the_file() {
        let text = "PY ?= python3\nDIR := tools # where they are\n\nall: tidy\n\ntidy: $(DIR)/trim.py\n\t@$(PY) $(DIR)/trim.py --all\n\t-rm -f out.txt; $(PY) \\\n\t\tapp/main.py\n";
        let one = |name: &str, line, programs: &[&str]| (name.to_string(), line, programs.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        assert_eq!(commands(text), [one("tidy", 7, &["python3 tools/trim.py --all"]), one("tidy", 8, &["rm -f out.txt", "python3 app/main.py"])]);
    }

    #[test]
    fn a_name_with_no_plain_value_is_unknown() {
        let text = "OUT = $(shell pwd)/out\nPY = python3\nPY += -u\n%.o: %.c\n\tcc $<\nrun:\n\t$(PY) a.py && $(OUT)/b.sh $@ && echo $$HOME\n";
        assert_eq!(commands(text), [("run".to_string(), 7, vec![" a.py".to_string(), " ".to_string(), "echo ".to_string()])]);
    }

    #[test]
    fn which_files_are_makefiles() {
        assert!(claims("Makefile") && claims("GNUmakefile") && claims("tools.mk") && !claims("Makefile.am") && !claims("make.py"));
    }
}
