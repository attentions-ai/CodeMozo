//! Kubernetes manifests: the programs that a cluster runs, and the settings it gives them. A
//! workload, as a Deployment, runs containers. Each container is a service that runs an image,
//! with the settings of its `env`, and all the settings of each ConfigMap or Secret that its
//! `envFrom` names. A Secret's values are never kept, only the names of its settings.
//!
//! Which code a container runs is not in the manifest: its image is only a name. The core finds
//! the code from a file that builds an image of that name, as Docker Compose or Skaffold.
//!
//! Manifests have any name, so every YAML file that no other format reads is looked at, and a file
//! that holds no manifest holds nothing.

use super::yaml::{self, Node};
use super::{Config, Group, Setting, Spec};
use crate::facts::Line;

pub static SPEC: Spec = Spec { name: "Kubernetes", claims, read, home: super::folder, largest: super::LARGEST };

fn claims(name: &str) -> bool {
    name.ends_with(".yaml") || name.ends_with(".yml")
}

/// The kinds that run containers, and where the spec of their pods is
const WORKLOADS: &[(&str, &[&str])] = &[
    ("Deployment", &["spec", "template", "spec"]),
    ("StatefulSet", &["spec", "template", "spec"]),
    ("DaemonSet", &["spec", "template", "spec"]),
    ("ReplicaSet", &["spec", "template", "spec"]),
    ("ReplicationController", &["spec", "template", "spec"]),
    ("Job", &["spec", "template", "spec"]),
    ("CronJob", &["spec", "jobTemplate", "spec", "template", "spec"]),
    ("Pod", &["spec"]),
];

fn read(source: &str) -> Config {
    let mut config = Config::default();
    for document in yaml::read(source) {
        let (Some((kind, _)), Some(_)) = (document.get("kind").and_then(Node::text), document.get("apiVersion")) else { continue };
        let Some((name, line)) = document.get("metadata").and_then(|m| m.get("name")).and_then(Node::text) else { continue };
        match kind {
            "ConfigMap" | "Secret" => group(&document, kind, name, line, &mut config),
            _ => {
                let Some((_, path)) = WORKLOADS.iter().find(|(k, _)| *k == kind) else { continue };
                let Some(pod) = path.iter().try_fold(&document, |node, key| node.get(key)) else { continue };
                workload(pod, name, &mut config);
            }
        }
    }
    config
}

/// A ConfigMap or a Secret: a named group of settings
fn group(document: &Node, kind: &str, name: &str, line: Line, config: &mut Config) {
    config.groups.push(Group { name: name.to_string(), line });
    for part in ["data", "stringData"] {
        for (key, line, value) in document.get(part).map(Node::entries).unwrap_or_default() {
            let value = match (kind, value) {
                ("ConfigMap", Node::Text(text, _)) => Some(text.clone()),
                _ => None,
            };
            let group = Some(name.to_string());
            config.settings.push(Setting { name: key.clone(), line: *line, value, service: None, group });
        }
    }
}

/// The containers of a workload's pods, each a service: the workload's name when it has one
/// container, and `workload.container` when it has more
fn workload(pod: &Node, workload: &str, config: &mut Config) {
    let containers: Vec<&Node> = ["initContainers", "containers"].iter().filter_map(|k| pod.get(k)).flat_map(Node::items).collect();
    for container in &containers {
        let Some((own, line)) = container.get("name").and_then(Node::text) else { continue };
        let name = if containers.len() == 1 { workload.to_string() } else { format!("{workload}.{own}") };
        let image = container.get("image").and_then(Node::text).map(|(image, line)| (image.to_string(), line));
        let mut takes = Vec::new();
        for from in container.get("envFrom").map(Node::items).unwrap_or_default() {
            for reference in ["configMapRef", "secretRef"] {
                if let Some((group, line)) = from.get(reference).and_then(|r| r.get("name")).and_then(Node::text) {
                    takes.push((group.to_string(), line));
                }
            }
        }
        config.services.push(super::Service { name: name.clone(), line, image, takes, ..Default::default() });
        for setting in container.get("env").map(Node::items).unwrap_or_default() {
            let Some((key, line)) = setting.get("name").and_then(Node::text) else { continue };
            let value = setting.get("value").and_then(Node::text).map(|(v, _)| v.to_string());
            config.settings.push(Setting { name: key.to_string(), line, value, service: Some(name.clone()), group: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "\
apiVersion: apps/v1
kind: Deployment
metadata:
  name: signal-api
spec:
  template:
    spec:
      containers:
        - name: api
          image: ghcr.io/harbor/signal-api:1.2
          env:
            - name: LOG_LEVEL
              value: debug
            - name: DB_PASSWORD
              valueFrom:
                secretKeyRef: { name: signal-secrets, key: password }
          envFrom:
            - configMapRef:
                name: signal-config
---
apiVersion: v1
kind: ConfigMap
metadata:
  name: signal-config
data:
  BEACON_COLOR: amber
---
apiVersion: v1
kind: Secret
metadata:
  name: signal-secrets
stringData:
  password: very-secret
";

    #[test]
    fn a_workload_runs_an_image_with_its_settings() {
        let config = read(MANIFEST);
        let service = &config.services[0];
        assert_eq!((service.name.as_str(), service.line), ("signal-api", 9));
        assert_eq!(service.image, Some(("ghcr.io/harbor/signal-api:1.2".to_string(), 10)));
        assert_eq!(service.takes, [("signal-config".to_string(), 19)]);
        let all: Vec<(&str, Line, Option<&str>, Option<&str>, Option<&str>)> = config
            .settings
            .iter()
            .map(|s| (s.name.as_str(), s.line, s.value.as_deref(), s.service.as_deref(), s.group.as_deref()))
            .collect();
        assert_eq!(
            all,
            [
                ("LOG_LEVEL", 12, Some("debug"), Some("signal-api"), None),
                ("DB_PASSWORD", 14, None, Some("signal-api"), None),
                ("BEACON_COLOR", 26, Some("amber"), None, Some("signal-config")),
                ("password", 33, None, None, Some("signal-secrets")),
            ]
        );
        let groups: Vec<&str> = config.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(groups, ["signal-config", "signal-secrets"]);
    }

    #[test]
    fn other_yaml_holds_nothing() {
        for text in ["name: build\non: push\n", "apiVersion: v1\nkind: Service\nmetadata:\n  name: x\n", "{{ .Values.x }}: [\n"] {
            assert_eq!(read(text), Config::default(), "{text}");
        }
    }

    #[test]
    fn a_cron_job_and_many_containers() {
        let text = "apiVersion: batch/v1\nkind: CronJob\nmetadata:\n  name: tide\nspec:\n  jobTemplate:\n    spec:\n      template:\n        spec:\n          initContainers:\n            - name: wait\n              image: busybox\n          containers:\n            - name: run\n              image: tide-job\n";
        let names: Vec<String> = read(text).services.into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["tide.wait", "tide.run"]);
    }
}
