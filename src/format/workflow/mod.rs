//! Workflows of GitHub Actions, in `.github/workflows`: the checks and tasks that run for a
//! repository. Each step with `run:` holds lines of the shell, as `python tools/trim.py`. They run
//! at the top of the repository, or in the folder that `working-directory` gives, on the step or
//! in the `defaults` of the job or of the file.

use super::yaml::{self, Node};
use super::{Command, Config, Spec};

pub static SPEC: Spec = Spec { name: "GitHub workflow", claims, read, home: super::folder, largest: super::LARGEST };

fn claims(name: &str) -> bool {
    name.ends_with(".yml") || name.ends_with(".yaml")
}

/// A file is a workflow when it has `jobs`, and a job of it has `steps`.
fn read(source: &str) -> Config {
    let mut config = Config::default();
    for file in yaml::read(source) {
        let dir_of = |node: &Node| node.get("defaults").and_then(|d| d.get("run")).and_then(|r| r.get("working-directory")).and_then(Node::text).map(|(d, _)| d.to_string());
        let shell_of = |node: &Node| node.get("defaults").and_then(|d| d.get("run")).and_then(|r| r.get("shell")).and_then(Node::text).map(|(s, _)| s.to_string());
        for (job, _, body) in file.get("jobs").map(Node::entries).unwrap_or_default() {
            for (at, step) in body.get("steps").map(Node::items).unwrap_or_default().iter().enumerate() {
                let Some((_, line, Node::Text(lines, _))) = step.entries().iter().find(|(key, ..)| key == "run") else { continue };
                // Only the lines of a shell of Unix are read. A step can hold lines of Python too.
                let shell = step.get("shell").and_then(Node::text).map(|(s, _)| s.to_string()).or_else(|| shell_of(body)).or_else(|| shell_of(&file));
                if shell.is_some_and(|s| !matches!(s.split_whitespace().next(), Some("bash" | "sh"))) {
                    continue;
                }
                let dir = step.get("working-directory").and_then(Node::text).map(|(d, _)| d.to_string()).or_else(|| dir_of(body)).or_else(|| dir_of(&file));
                let name = step.get("name").and_then(Node::text).map_or((at + 1).to_string(), |(name, _)| name.to_string());
                let programs = super::shell::programs(&plain(lines));
                if !programs.is_empty() {
                    let dir = Some(dir.unwrap_or_default());
                    config.commands.push(Command { name: format!("{job}.{name}"), line: *line, programs, dir, ..Command::default() });
                }
            }
        }
    }
    config
}

/// The lines with each `${{ ... }}` of GitHub as a name that the shell does not know
fn plain(lines: &str) -> String {
    let mut out = String::new();
    let mut rest = lines;
    while let Some(at) = rest.find("${{") {
        out.push_str(&rest[..at]);
        out.push_str("$GITHUB");
        rest = rest[at..].find("}}").map_or("", |end| &rest[at + end + 2..]);
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(source: &str) -> Vec<(String, u32, Option<String>, Vec<String>)> {
        read(source).commands.into_iter().map(|c| (c.name, c.line, c.dir, c.programs.iter().map(|p| p.join(" ")).collect())).collect()
    }

    #[test]
    fn each_step_that_runs_lines_of_the_shell() {
        let text = "on: push\ndefaults:\n  run:\n    working-directory: app\njobs:\n  check:\n    steps:\n      - uses: actions/checkout@v4\n      - name: Trim\n        working-directory: tools\n        run: |\n          python trim.py\n          ./start.sh ${{ github.sha }}\n      - run: python main.py\n      - shell: python\n        run: print(1)\n";
        let got = commands(text);
        let one = |name: &str, line, dir: &str, programs: &[&str]| (name.to_string(), line, Some(dir.to_string()), programs.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        assert_eq!(got, [one("check.Trim", 11, "tools", &["python trim.py", "./start.sh "]), one("check.3", 14, "app", &["python main.py"])]);
    }

    #[test]
    fn a_file_of_yaml_that_is_no_workflow_holds_nothing() {
        assert_eq!(read("services:\n  rope:\n    image: rope\njobs: none\n"), Config::default());
    }
}
