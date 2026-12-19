//! Docker Compose: the services it runs, the folder that each is built from, and the settings that
//! it gives each one, in `environment` or in the files of `env_file`.

use super::yaml::{self, Node};
use super::{Config, Place, Service, Setting, Spec};
use crate::facts::Line;

pub static SPEC: Spec = Spec { name: "Docker Compose", claims, read, home: super::folder, largest: super::LARGEST };

/// `docker-compose.yml`, `docker-compose.prod.yaml`, `compose.yaml` and `compose.override.yml`
fn claims(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".yml").or_else(|| name.strip_suffix(".yaml")) else { return false };
    let after = |start: &str| stem.strip_prefix(start).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    after("compose") || after("docker-compose") || stem.starts_with("docker-compose-")
}

fn read(source: &str) -> Config {
    let mut config = Config::default();
    for document in yaml::read(source) {
        let Some(services) = document.get("services") else { continue };
        for (name, line, service) in services.entries() {
            config.services.push(Service {
                name: name.clone(),
                line: *line,
                build: build(service),
                env_files: env_files(service.get("env_file")),
                image: service.get("image").and_then(Node::text).map(|(image, line)| (image.to_string(), line)),
                takes: Vec::new(),
            });
            let environment = service.entries().iter().find(|(k, ..)| k == "environment");
            for (setting, line, value) in environment.map(|(_, _, e)| settings(e)).unwrap_or_default() {
                config.settings.push(Setting { name: setting, line, value, service: Some(name.clone()), group: None });
            }
        }
    }
    config
}

/// The folder of the code that a service runs: `build: ../lantern-app`, or `build:` with a
/// `context:`, which is the file's own folder when it is left out. A `dockerfile:` in a folder of
/// the context runs the code of that folder, as `context: .` with `dockerfile: backend/Dockerfile`:
/// the rest of the context is only there to be copied from.
fn build(service: &Node) -> Option<Place> {
    let (_, line, build) = service.entries().iter().find(|(k, ..)| k == "build")?;
    match build {
        Node::Text(path, line) => Some(Place::new(path, *line)),
        Node::Map(_) => {
            let (context, line) = build.get("context").and_then(Node::text).unwrap_or((".", *line));
            let dockerfile = build.get("dockerfile").and_then(Node::text).map_or("", |(d, _)| d);
            match dockerfile.rsplit_once('/') {
                Some((folder, _)) if !folder.is_empty() => Some(Place::new(&format!("{context}/{folder}"), line)),
                _ => Some(Place::new(context, line)),
            }
        }
        _ => None,
    }
}

/// `env_file: lantern.env`, a list of them, or a list of `path:` entries
fn env_files(files: Option<&Node>) -> Vec<Place> {
    let one = |n: &Node| n.text().or_else(|| n.get("path").and_then(Node::text)).map(|(p, l)| Place::new(p, l));
    match files {
        Some(Node::List(items)) => items.iter().filter_map(one).collect(),
        Some(file) => one(file).into_iter().collect(),
        None => Vec::new(),
    }
}

/// `KEY: value` in a map, or `KEY=value` in a list. A setting without a value takes the one of
/// the machine that runs Compose.
fn settings(environment: &Node) -> Vec<(String, Line, Option<String>)> {
    let value = |v: &str| (!matches!(v, "" | "~" | "null")).then(|| v.to_string());
    match environment {
        Node::Map(entries) => entries.iter().map(|(k, line, v)| (k.clone(), *line, v.text().and_then(|(t, _)| value(t)))).collect(),
        Node::List(items) => items
            .iter()
            .filter_map(Node::text)
            .map(|(text, line)| match text.split_once('=') {
                Some((k, v)) => (k.to_string(), line, value(v)),
                None => (text.to_string(), line, None),
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_and_their_settings() {
        let text = "\
services:
  lantern-app:
    build: ../lantern-app
    env_file:
      - lantern.env
    environment:
      SIGNAL_URL: http://signal-api:8000
      LOG_LEVEL:
  signal-api:
    build:
      context: ../signal-api
    environment:
      - PORT=8000
      - DEBUG
  cache:
    image: redis
";
        let config = read(text);
        let services: Vec<(&str, Line, Option<&str>)> =
            config.services.iter().map(|s| (s.name.as_str(), s.line, s.build.as_ref().map(|b| b.path.as_str()))).collect();
        assert_eq!(services, [("lantern-app", 2, Some("../lantern-app")), ("signal-api", 9, Some("../signal-api")), ("cache", 15, None)]);
        assert_eq!(config.services[0].env_files, [Place::new("lantern.env", 5)]);
        let settings: Vec<(&str, Line, Option<&str>, &str)> = config
            .settings
            .iter()
            .map(|s| (s.name.as_str(), s.line, s.value.as_deref(), s.service.as_deref().unwrap_or_default()))
            .collect();
        assert_eq!(
            settings,
            [
                ("SIGNAL_URL", 7, Some("http://signal-api:8000"), "lantern-app"),
                ("LOG_LEVEL", 8, None, "lantern-app"),
                ("PORT", 13, Some("8000"), "signal-api"),
                ("DEBUG", 14, None, "signal-api"),
            ]
        );
    }

    #[test]
    fn a_dockerfile_in_a_folder_runs_that_folder() {
        let text = "services:\n  api:\n    build:\n      context: .\n      dockerfile: backend/Dockerfile\n  web:\n    build:\n      dockerfile: Dockerfile.web\n";
        let built: Vec<String> = read(text).services.iter().filter_map(|s| s.build.as_ref().map(|b| b.path.clone())).collect();
        assert_eq!(built, ["./backend", "."]);
    }

    #[test]
    fn claims_only_its_own_files() {
        for name in ["docker-compose.yml", "docker-compose.prod.yaml", "docker-compose-dev.yml", "compose.yaml", "compose.override.yml"] {
            assert!(claims(name), "{name}");
        }
        for name in ["composer.json", "compose.py", "decompose.yml", "composer.yml", "services.yaml"] {
            assert!(!claims(name), "{name}");
        }
    }
}
