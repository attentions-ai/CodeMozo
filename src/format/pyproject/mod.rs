//! `pyproject.toml` of Python: the package that the folder is, with its version, and the packages
//! that it asks for, each with the version it asks for. Both the standard tables (`[project]`,
//! `[dependency-groups]`) and Poetry's (`[tool.poetry]`) are read.

use super::{Config, Need, Package, Spec};
use crate::facts::Line;
use toml::de::{DeTable, DeValue};

pub static SPEC: Spec = Spec { name: "pyproject.toml", claims, read, home: super::folder, largest: super::LARGEST };

fn claims(name: &str) -> bool {
    name == "pyproject.toml"
}

fn read(source: &str) -> Config {
    let Ok(root) = DeTable::parse(source) else { return Config::default() };
    let root = root.into_inner();
    let line = |start: usize| source[..start.min(source.len())].matches('\n').count() as Line + 1;
    let table = |keys: &[&str]| {
        let mut at = &root;
        for key in keys {
            at = at.get(*key)?.get_ref().as_table()?;
        }
        Some(at)
    };
    let mut needs = Vec::new();
    // `dependencies = ["harbor-kit>=1.2"]`
    let mut listed = |list: &DeValue| {
        for item in list.as_array().into_iter().flat_map(|a| a.iter()) {
            if let Some((name, version)) = item.get_ref().as_str().and_then(super::requirements::asked) {
                needs.push(Need { name, version, line: line(item.span().start), locked: false });
            }
        }
    };
    if let Some(list) = table(&["project"]).and_then(|p| p.get("dependencies")) {
        listed(list.get_ref());
    }
    for groups in [table(&["project", "optional-dependencies"]), table(&["dependency-groups"])].into_iter().flatten() {
        groups.iter().for_each(|(_, list)| listed(list.get_ref()));
    }
    // Poetry: `harbor-kit = "^1.2"` and `harbor-kit = { version = "^1.2", extras = ["fast"] }`
    let mut poetry = |deps: &DeTable| {
        for (name, value) in deps.iter().filter(|(name, _)| name.get_ref().as_ref() != "python") {
            let version = match value.get_ref() {
                DeValue::String(text) => Some(text.to_string()),
                DeValue::Table(parts) => parts.get("version").and_then(|v| v.get_ref().as_str()).map(str::to_string),
                _ => None,
            };
            // A package taken from a folder or an address has no version here.
            let Some(version) = version else { continue };
            let version: String = version.chars().filter(|c| !c.is_whitespace()).collect();
            needs.push(Need { name: name.get_ref().to_string(), version, line: line(name.span().start), locked: false });
        }
    };
    if let Some(deps) = table(&["tool", "poetry", "dependencies"]) {
        poetry(deps);
    }
    for (_, group) in table(&["tool", "poetry", "group"]).into_iter().flat_map(|g| g.iter()) {
        if let Some(deps) = group.get_ref().as_table().and_then(|g| g.get("dependencies")).and_then(|d| d.get_ref().as_table()) {
            poetry(deps);
        }
    }
    let package = [table(&["project"]), table(&["tool", "poetry"])].into_iter().flatten().find_map(|about| {
        let (key, name) = about.get_key_value("name")?;
        let version = about.get("version").and_then(|v| v.get_ref().as_str()).map(str::to_string);
        Some(Package { name: name.get_ref().as_str()?.to_string(), version, line: line(key.span().start), private: false })
    });
    needs.sort_by_key(|n| n.line);
    Config { package, needs, ..Config::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_and_what_it_asks_for() {
        let text = "[project]\nname = \"rope-app\"\nversion = \"0.3.0\"\ndependencies = [\n    \"harbor-kit>=1.2\",\n    \"requests\",\n]\n\n[project.optional-dependencies]\ndev = [\"knot==2.0\"]\n\n[dependency-groups]\ntest = [\"tide~=1.1\"]\n";
        let config = read(text);
        assert_eq!(config.package, Some(Package { name: "rope-app".into(), version: Some("0.3.0".into()), line: 2, private: false }));
        let got: Vec<(String, String, Line)> = config.needs.into_iter().map(|n| (n.name, n.version, n.line)).collect();
        let one = |name: &str, version: &str, line| (name.to_string(), version.to_string(), line);
        assert_eq!(got, [one("harbor-kit", ">=1.2", 5), one("requests", "", 6), one("knot", "==2.0", 10), one("tide", "~=1.1", 13)]);
    }

    #[test]
    fn poetry_names_each_package_as_a_key() {
        let text = "[tool.poetry]\nname = \"rope-app\"\nversion = \"0.3.0\"\n\n[tool.poetry.dependencies]\npython = \"^3.11\"\nharbor-kit = \"^1.2\"\nknot = { version = \">=2, <3\", extras = [\"fast\"] }\ntide = { path = \"../tide\" }\n\n[tool.poetry.group.dev.dependencies]\nsail = \"*\"\n";
        let config = read(text);
        assert_eq!(config.package.map(|p| (p.name, p.version, p.line)), Some(("rope-app".into(), Some("0.3.0".into()), 2)));
        let got: Vec<(String, String, Line)> = config.needs.into_iter().map(|n| (n.name, n.version, n.line)).collect();
        let one = |name: &str, version: &str, line| (name.to_string(), version.to_string(), line);
        assert_eq!(got, [one("harbor-kit", "^1.2", 7), one("knot", ">=2,<3", 8), one("sail", "*", 12)]);
    }

    #[test]
    fn a_file_of_tool_settings_alone_holds_nothing() {
        assert_eq!(read("[tool.ruff]\nline-length = 100\n"), Config::default());
        assert_eq!(read("not toml ["), Config::default());
    }
}
