//! `requirements.txt` of Python: the packages that the code asks for, one a line, each with the
//! version it asks for, as `harbor-kit==1.2.0`. A line that names another file, a folder or an
//! address, as `-r base.txt` or `-e ../kit`, names no version and is not read.

use super::{Config, Need, Spec};
use crate::facts::Line;

pub static SPEC: Spec = Spec { name: "requirements.txt", claims, read, home: super::folder, largest: super::LARGEST };

/// `requirements.txt`, `requirements-dev.txt`, `requirements_test.txt`
fn claims(name: &str) -> bool {
    name.starts_with("requirements") && name.ends_with(".txt")
}

fn read(source: &str) -> Config {
    let mut needs = Vec::new();
    for (at, line) in source.lines().enumerate() {
        // A `#` starts a comment at the start of a line or after a space.
        let line = match line.find(" #") {
            Some(end) => &line[..end],
            None => line,
        };
        if let Some((name, version)) = asked(line) {
            needs.push(Need { name, version, line: at as Line + 1, locked: false });
        }
    }
    Config { needs, ..Config::default() }
}

/// The package and the version that one requirement asks for, as `harbor-kit` and `>=1.2,<2` for
/// `harbor-kit[fast] >=1.2,<2 ; python_version > "3.9"`. The version is as the file writes it,
/// without spaces, and empty when any version will do.
pub fn asked(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c))).unwrap_or(text.len());
    let (name, mut rest) = (&text[..end], text[end..].trim_start());
    if name.is_empty() || text.starts_with(['-', '#', '.', '/']) || rest.starts_with("://") {
        return None;
    }
    if rest.starts_with('[') {
        rest = rest.split_once(']')?.1.trim_start();
    }
    // What comes after `;` says where the line counts, and `--hash` what the file must be.
    let rest = rest.split(';').next().unwrap_or(rest);
    let rest = rest.split(" --").next().unwrap_or(rest).trim_end_matches('\\');
    let version: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
    // Only a comparison of versions is a version: `@ https://...` names a file.
    let plain = version.is_empty() || version.starts_with(['=', '<', '>', '~', '!']);
    plain.then(|| (name.to_string(), version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_names_a_package_and_the_version_it_asks_for() {
        let text = "# tools\nharbor-kit==1.2.0\nrope_kit >= 2.0, < 3  # the ropes\n-r base.txt\n-e ../kit\nrequests\nknot[fast]~=1.4 ; python_version > \"3.9\"\ntide @ https://example.com/tide.whl\nhttps://example.com/x.whl\nsail==2.1 --hash=sha256:abc \\\n";
        let got: Vec<(String, String, Line)> = read(text).needs.into_iter().map(|n| (n.name, n.version, n.line)).collect();
        let one = |name: &str, version: &str, line| (name.to_string(), version.to_string(), line);
        assert_eq!(got, [one("harbor-kit", "==1.2.0", 2), one("rope_kit", ">=2.0,<3", 3), one("requests", "", 6), one("knot", "~=1.4", 7), one("sail", "==2.1", 10)]);
    }

    #[test]
    fn only_requirements_files_are_its_own() {
        assert!(claims("requirements.txt") && claims("requirements-dev.txt") && !claims("notes.txt") && !claims("requirements.in"));
    }
}
