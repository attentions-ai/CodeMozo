//! Kustomize: `kustomization.yaml` puts Kubernetes manifests together and can make ConfigMaps and
//! Secrets itself. Each one that `configMapGenerator` or `secretGenerator` makes from `literals`
//! is a named group of settings, as a ConfigMap of a manifest is: a container that takes the group
//! with `envFrom` gets its settings. Kustomize adds a hash to the name of the group and changes
//! every manifest that names it, so the name that the files write is the same on both sides.
//!
//! A group made from files, as `envs` or `files`, names no setting here and is not read. The
//! manifests that `resources` lists are read as the Kubernetes manifests that they are.

use super::yaml::{self, Node};
use super::{Config, Group, Setting, Spec};

pub static SPEC: Spec = Spec { name: "Kustomize", claims, read, home: super::folder, largest: super::LARGEST };

fn claims(name: &str) -> bool {
    matches!(name, "kustomization.yaml" | "kustomization.yml" | "Kustomization")
}

fn read(source: &str) -> Config {
    let mut config = Config::default();
    for document in yaml::read(source) {
        for (list, secret) in [("configMapGenerator", false), ("secretGenerator", true)] {
            for made in document.get(list).map(Node::items).unwrap_or_default() {
                let Some((name, line)) = made.get("name").and_then(Node::text) else { continue };
                let literals: Vec<(&str, crate::facts::Line)> = made.get("literals").map(Node::items).unwrap_or_default().iter().filter_map(Node::text).collect();
                if literals.is_empty() {
                    continue;
                }
                config.groups.push(Group { name: name.to_string(), line });
                for (literal, line) in literals {
                    let Some((key, value)) = literal.split_once('=') else { continue };
                    // The value of a secret is never kept.
                    let value = (!secret).then(|| value.to_string());
                    config.settings.push(Setting { name: key.to_string(), line, value, service: None, group: Some(name.to_string()) });
                }
            }
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_generator_with_literals_is_a_group_of_settings() {
        let text = "apiVersion: kustomize.config.k8s.io/v1beta1\nkind: Kustomization\nresources:\n  - signal-api.yaml\nconfigMapGenerator:\n  - name: signal-tide\n    literals:\n      - SIGNAL_TIDE=high\n      - SIGNAL_URL=http://tide:80/a=b\n  - name: from-file\n    envs:\n      - tide.env\nsecretGenerator:\n  - name: signal-keys\n    literals:\n      - SIGNAL_KEY=abc\n";
        let config = read(text);
        assert_eq!(config.groups, [Group { name: "signal-tide".into(), line: 6 }, Group { name: "signal-keys".into(), line: 14 }]);
        let got: Vec<(String, crate::facts::Line, Option<String>, Option<String>)> = config.settings.into_iter().map(|s| (s.name, s.line, s.value, s.group)).collect();
        let one = |name: &str, line, value: Option<&str>, group: &str| (name.to_string(), line, value.map(str::to_string), Some(group.to_string()));
        assert_eq!(got, [one("SIGNAL_TIDE", 8, Some("high"), "signal-tide"), one("SIGNAL_URL", 9, Some("http://tide:80/a=b"), "signal-tide"), one("SIGNAL_KEY", 16, None, "signal-keys")]);
    }

    #[test]
    fn only_kustomization_files_are_its_own() {
        assert!(claims("kustomization.yaml") && claims("kustomization.yml") && claims("Kustomization") && !claims("deployment.yaml"));
        assert_eq!(read("resources:\n  - a.yaml\n"), Config::default());
    }
}
