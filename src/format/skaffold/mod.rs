//! Skaffold: the images it builds, and the folder of the code that each is built from. A
//! Kubernetes manifest that runs one of these images runs that code. Each image is a service that
//! is built from its `context`, or from the folder of its Dockerfile when that is inside it.

use super::yaml::{self, Node};
use super::{Config, Place, Service, Spec};

pub static SPEC: Spec = Spec { name: "Skaffold", claims, read, home: super::folder, largest: super::LARGEST };

/// `skaffold.yaml`, and `skaffold-local.yaml` or `skaffold.local.yaml`
fn claims(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".yaml").or_else(|| name.strip_suffix(".yml")) else { return false };
    stem == "skaffold" || stem.starts_with("skaffold-") || stem.starts_with("skaffold.")
}

fn read(source: &str) -> Config {
    let mut config = Config::default();
    for document in yaml::read(source) {
        let version = document.get("apiVersion").and_then(Node::text);
        if !version.is_some_and(|(v, _)| v.starts_with("skaffold/")) {
            continue;
        }
        // The build of the file, and the build of each profile
        let profiles = document.get("profiles").map(Node::items).unwrap_or_default();
        let builds = document.get("build").into_iter().chain(profiles.iter().filter_map(|p| p.get("build")));
        for artifact in builds.flat_map(|b| b.get("artifacts").map(Node::items).unwrap_or_default()) {
            let Some((image, line)) = artifact.get("image").and_then(Node::text) else { continue };
            let (context, at) = artifact.get("context").and_then(Node::text).unwrap_or((".", line));
            let dockerfile = artifact.get("docker").and_then(|d| d.get("dockerfile")).and_then(Node::text).map_or("", |(d, _)| d);
            let folder = match dockerfile.rsplit_once('/') {
                Some((folder, _)) if !folder.is_empty() => format!("{context}/{folder}"),
                _ => context.to_string(),
            };
            let same = |s: &Service| s.name == image && s.build.as_ref().is_some_and(|b| b.path == folder);
            if !config.services.iter().any(same) {
                let build = Some(Place::new(&folder, at));
                config.services.push(Service { name: image.to_string(), line, build, image: Some((image.to_string(), line)), ..Default::default() });
            }
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_image_and_its_folder() {
        let text = "\
apiVersion: skaffold/v3
kind: Config
build:
  artifacts:
  - image: frontend
    context: src/frontend
  - image: cart
    context: src/cart
    docker:
      dockerfile: app/Dockerfile
profiles:
- name: debug
  build:
    artifacts:
    - image: frontend
      context: src/frontend
";
        let found: Vec<(String, String, u32)> = read(text)
            .services
            .into_iter()
            .map(|s| { let b = s.build.unwrap(); (s.name, b.path, b.line as u32) })
            .collect();
        assert_eq!(found, [("frontend".into(), "src/frontend".into(), 6), ("cart".into(), "src/cart/app".into(), 8)]);
    }

    #[test]
    fn the_names_of_the_files() {
        for name in ["skaffold.yaml", "skaffold.yml", "skaffold-local.yaml", "skaffold.prod.yaml"] {
            assert!(claims(name), "{name}");
        }
        for name in ["skaffolding.yaml", "skaffold.json", "app.yaml"] {
            assert!(!claims(name), "{name}");
        }
        assert_eq!(read("apiVersion: v1\nkind: Config\nbuild:\n  artifacts:\n  - image: x\n"), Config::default());
    }
}
