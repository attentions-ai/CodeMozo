//! The files of a gateway: where nginx, Caddy, Envoy, Kong, HAProxy, Apache and Traefik send the
//! people that they let in, as nginx's `proxy_pass http://bell:7070;`.
//!
//! Each line is read alone, for the few words after which these programs write an address. The
//! world keeps only the files that a gateway of a Compose file gets, so any other `.conf` is no
//! file of the map.

use super::{Config, Route, Spec};
use crate::facts::Line;

pub static SPEC: Spec = Spec { name: "Gateway", claims, read, home: super::folder, largest: super::LARGEST };

/// `nginx.conf`, `rope.conf.template`, `haproxy.cfg`, `Caddyfile.prod`, and any YAML file, which
/// its text tells
fn claims(name: &str) -> bool {
    name.split('.').skip(1).any(|part| matches!(part, "conf" | "cfg" | "yaml" | "yml")) || name.starts_with("Caddyfile") || name.ends_with(".caddy") || name.ends_with(".Caddyfile")
}

/// The programs that are gateways, as the names of their images say it
const GATEWAYS: &[&str] = &["nginx", "openresty", "caddy", "envoy", "kong", "haproxy", "httpd", "apache", "traefik"];

/// Whether an image is one of a gateway, as `nginxinc/nginx-unprivileged:1.27`
pub fn is_gateway(image: &str) -> bool {
    let name = image.rsplit('/').next().unwrap_or(image).to_ascii_lowercase();
    GATEWAYS.iter().any(|gateway| name.contains(gateway))
}

/// The words after which a file of nginx, Caddy, HAProxy or Apache writes where people go
const SENDS: &[&str] = &["proxy_pass", "fastcgi_pass", "uwsgi_pass", "scgi_pass", "grpc_pass", "server", "reverse_proxy", "php_fastcgi", "ProxyPass", "BalancerMember"];
/// The same, for words that say other things too. Only what is surely an address counts there, and
/// what `set` keeps in a variable counts only when somebody is sent to that variable.
const MAY_SEND: &[&str] = &["set", "to"];

fn read(source: &str) -> Config {
    // Which YAML file it is, by a word that only that program has
    let keys: &[&str] = if source.contains("socket_address:") {
        &["address"]
    } else if source.contains("_format_version:") {
        &["url", "host"]
    } else if source.contains("loadBalancer:") {
        &["url", "address"]
    } else {
        &[]
    };
    let mut config = Config::default();
    // The variable of each route that `set` gives
    let mut kept: Vec<Option<&str>> = Vec::new();
    for (at, line) in source.lines().enumerate() {
        let line = without_comment(line);
        let at = at as Line + 1;
        if !keys.is_empty() {
            let line = line.trim_start().trim_start_matches("- ").trim_start();
            if let Some((key, value)) = line.split_once(':').filter(|(key, _)| keys.contains(key)) {
                let value = value.trim().trim_matches(['"', '\'']);
                config.routes.push(Route { by: key.to_string(), to: value.to_string(), line: at, sure: true });
            }
            continue;
        }
        for part in statements(line) {
            let mut words = part.split_whitespace();
            let Some(first) = words.next() else { continue };
            // `upstream deck {` gives a name to some servers, which `proxy_pass http://deck` means.
            if first == "upstream" {
                config.route_names.extend(words.next().map(str::to_string));
                continue;
            }
            let sure = SENDS.contains(&first);
            if !sure && !MAY_SEND.contains(&first) {
                continue;
            }
            // `@api` and `/ring/*` of Caddy say which calls it is about.
            let mut to: Vec<&str> = words.filter(|w| !w.starts_with(['@', '/'])).map(|w| w.trim_matches(['"', '\''])).collect();
            let variable = (first == "set" && !to.is_empty()).then(|| to.remove(0).trim_start_matches('$'));
            // HAProxy gives each server a name first, and what follows an address is how to use it.
            // nginx has no such name, and ends the line with a `;`.
            if first == "server" {
                let place = usize::from(to.len() > 1 && !line.contains(';'));
                to = to.get(place).copied().into_iter().collect();
            }
            for to in to {
                config.routes.push(Route { by: first.to_string(), to: without_way(&variables(to)), line: at, sure });
                kept.resize(config.routes.len() - 1, None);
                kept.push(variable);
            }
        }
    }
    let sent_to: Vec<String> = config.routes.iter().filter(|r| r.sure).filter_map(|r| variable_at(&r.to)).map(str::to_string).collect();
    let mut kept = kept.into_iter();
    config.routes.retain_mut(|route| {
        let Some(variable) = kept.next().flatten() else { return true };
        route.sure = sent_to.iter().any(|v| v == variable);
        route.sure
    });
    if config.routes.is_empty() { Config::default() } else { config }
}

/// The variable that says the host, as `up` in `http://$up:80`
fn variable_at(to: &str) -> Option<&str> {
    let host = to.split_once("://").map_or(to, |(_, host)| host).strip_prefix('$')?;
    let host = host.strip_prefix('{').unwrap_or(host);
    Some(&host[..host.find(|c: char| !is_in_name(c)).unwrap_or(host.len())])
}

fn is_in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The address without the way that nginx puts behind it: `http://bell$request_uri` goes to `bell`.
/// These variables always begin with a `/`.
fn without_way(to: &str) -> String {
    let start = ["$request_uri", "$document_uri", "$uri"].iter().filter_map(|way| to.find(way).filter(|at| !to[at + way.len()..].starts_with(is_in_name))).min();
    start.map_or(to.to_string(), |at| format!("{}/", &to[..at]))
}

/// The line without its comment, which starts with a `#` after a space
fn without_comment(line: &str) -> &str {
    let start = line.char_indices().find(|(i, c)| *c == '#' && (*i == 0 || line[..*i].ends_with(char::is_whitespace)));
    start.map_or(line, |(i, _)| &line[..i])
}

/// `location / { proxy_pass http://bell; }` is two statements. The brackets of a variable, as
/// `${BELL}` and `{$BELL}`, have no space at their side.
fn statements(line: &str) -> impl Iterator<Item = &str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in line.char_indices() {
        let ends = match c {
            ';' => true,
            '{' => line[i + 1..].chars().next().is_none_or(char::is_whitespace),
            '}' => line[..i].chars().next_back().is_none_or(|c| c.is_whitespace() || c == ';'),
            _ => false,
        };
        if ends {
            parts.push(&line[start..i]);
            start = i + 1;
        }
    }
    parts.push(&line[start..]);
    parts.into_iter()
}

/// Caddy's `{$BELL:bell}` and `{env.BELL}` in the way that other files write them, `${BELL:-bell}`
fn variables(word: &str) -> String {
    let mut out = String::new();
    let mut rest = word;
    while let Some((before, name, after)) = rest.split_once('{').and_then(|(before, inside)| {
        let (name, after) = inside.split_once('}')?;
        Some((before, name, after))
    }) {
        out.push_str(before);
        match name.strip_prefix('$').or_else(|| name.strip_prefix("env.")) {
            Some(name) => out += &format!("${{{}}}", name.replacen(':', ":-", 1)),
            None => out += &format!("{{{name}}}"),
        }
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_and_images() {
        for name in ["nginx.conf", "rope.conf.template", "haproxy.cfg", "Caddyfile", "Caddyfile.prod", "kong.yml"] {
            assert!(claims(name), "{name}");
        }
        for name in ["conf", "nginx.md", "conf.py", "app.config"] {
            assert!(!claims(name), "{name}");
        }
        for image in ["nginx", "nginxinc/nginx-unprivileged:1.27", "envoyproxy/envoy", "ghcr.io/harbor/caddy"] {
            assert!(is_gateway(image), "{image}");
        }
        assert!(!is_gateway("nginx/unit-of-harbor") && !is_gateway("harbor/desk"));
    }

    #[test]
    fn odd_text_is_read() {
        for text in ["", "server", "server {", "proxy_pass ;", "{{{$}}}", "reverse_proxy {$", "é#é { ü }", "set $a {", "upstream"] {
            read(text);
        }
        assert_eq!(read("server_name bell;\nlisten 80;\n"), Config::default());
        assert_eq!(variables("{$BELL:bell}:80{env.X}{http}"), "${BELL:-bell}:80${X}{http}");
    }
}
