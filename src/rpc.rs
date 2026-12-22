//! Links the code to the contracts of gRPC: the `.proto` files that `format/proto` reads.
//!
//! The tools of Protobuf write code from a contract, and that code is kept in the repository. The
//! file they write says which contract it comes from, and the names in it are fixed by the tool: the
//! service `ShipService` becomes the Go types `ShipServiceClient` and `ShipServiceServer`, and the
//! Python classes `ShipServiceStub` and `ShipServiceServicer`. The linker already links the code to
//! those names. This step carries each such link on to the contract:
//!
//! - a function that answers an rpc is linked to the rpc, as a route is to its operation;
//! - a call of an rpc is linked to the function that answers it, in any repository, when exactly
//!   one outside the tests does, and else to the rpc. That function is only likely the one: a
//!   service in a language that is not linked yet may answer the rpc too;
//! - a read of a field of a message, in Go, is linked to the field of the contract.
//!
//! A file whose contract is not found, or not clear, gives no link.

use crate::map::{Link, LinkKind};
use crate::names::{Kind, Names, Step, SymId};
use crate::world::FileId;
use crate::settings::ShapeAt;
use std::collections::BTreeMap;
use crate::fast::HashMap;

const GO_NAMES: &str = "protoc names this after the contract";
const PYTHON_NAMES: &str = "the gRPC tool names this after the contract";
const DESCRIBES: &str = "the contract describes it here";
const ANSWERS: &str = "this function answers the rpc";

/// What a name of the written code stands for in the contract
#[derive(Clone, Copy)]
enum Role {
    /// A function that calls the rpc
    Calls,
    /// A function that a service writes again to answer the rpc
    Answers,
    /// A field of a message, or the function that reads it
    Field,
}

/// A field or rpc of a contract: its shape, and its place among the fields of the shape
type Place = (usize, usize);

/// The name protoc-gen-go gives a field or an rpc: `bell_id` is `BellId`.
fn go_camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' && chars.peek().is_some_and(char::is_ascii_lowercase) {
            up = true;
            continue;
        }
        out.push(if up { c.to_ascii_uppercase() } else { c });
        up = false;
    }
    out
}

fn lower_first(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or(String::new(), |c| c.to_ascii_lowercase().to_string() + chars.as_str())
}

/// What a tool writes for one shape of a contract
#[derive(Default)]
struct Written {
    /// The names that the written file must hold, for the contract to be the one it was written from
    needs: Vec<String>,
    /// A type of the written file, and all that it may hold of the names that start in a given way:
    /// one for each call or field, and nothing more
    whole: Option<(String, &'static str, Vec<String>)>,
    /// Each name that stands for a field or a call, and how
    names: Vec<(String, Place, Role)>,
}

/// The names that a tool gives the things of one shape, in the code it writes. `None` when the
/// file is not of a kind that the tool writes.
fn written(path: &str, shape: &ShapeAt, at: usize) -> Option<Written> {
    let name = &shape.shape.name;
    let mut out = Written::default();
    let fields = shape.shape.fields.iter().enumerate();
    if path.ends_with(".pb.go") {
        let name = name.split('.').map(go_camel).collect::<Vec<_>>().join("_");
        let rpcs: Vec<String> = shape.shape.fields.iter().map(|f| go_camel(&f.name)).collect();
        // An older protoc writes the services into the file of the messages, a newer one into a
        // file of their own.
        if shape.shape.calls && path.ends_with("_grpc.pb.go") {
            out.needs.push(format!("{name}Client"));
            out.needs.extend(rpcs.iter().map(|rpc| format!("{name}Client.{rpc}")));
        }
        if shape.shape.calls {
            for (i, rpc) in rpcs.iter().enumerate() {
                out.names.push((format!("{name}Client.{rpc}"), (at, i), Role::Calls));
                out.names.push((format!("{}Client.{rpc}", lower_first(&name)), (at, i), Role::Calls));
                out.names.push((format!("{name}Server.{rpc}"), (at, i), Role::Answers));
                out.names.push((format!("Unimplemented{name}Server.{rpc}"), (at, i), Role::Answers));
            }
            out.whole = Some((format!("{name}Client"), "", rpcs));
        } else if !path.ends_with("_grpc.pb.go") {
            out.needs.push(name.clone());
            let sets = shape.shape.sets.iter().map(|set| format!("Get{}", go_camel(set)));
            let reads = shape.shape.fields.iter().map(|f| format!("Get{}", go_camel(&f.name)));
            out.whole = Some((name.clone(), "Get", reads.chain(sets).collect()));
            for (i, f) in fields {
                let field = go_camel(&f.name);
                // Every field has a function that reads it.
                out.needs.push(format!("{name}.Get{field}"));
                out.names.push((format!("{name}.{field}"), (at, i), Role::Field));
                out.names.push((format!("{name}.Get{field}"), (at, i), Role::Field));
            }
        }
    } else if path.ends_with("_pb2_grpc.py") {
        if shape.shape.calls {
            out.needs.push(format!("{name}Stub"));
            for (i, f) in fields {
                out.needs.push(format!("{name}Stub.{}", f.name));
                out.names.push((format!("{name}Stub.{}", f.name), (at, i), Role::Calls));
                out.names.push((format!("{name}Servicer.{}", f.name), (at, i), Role::Answers));
            }
            out.whole = Some((format!("{name}Stub"), "", shape.shape.fields.iter().map(|f| f.name.clone()).collect()));
        }
    } else {
        return None;
    }
    Some(out)
}

/// How many folders two paths share from their start
fn shared(a: &str, b: &str) -> usize {
    let folders = |p: &str| p.rsplit_once('/').map_or(Vec::new(), |(dir, _)| dir.split('/').map(str::to_string).collect::<Vec<_>>());
    folders(a).iter().zip(folders(b).iter()).take_while(|(x, y)| x == y).count()
}

pub fn follow(n: &Names, links: &[Link], shapes: &[ShapeAt]) -> Vec<Link> {
    if shapes.is_empty() {
        return Vec::new();
    }
    let configs = &n.world.configs;
    let mut of_config: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (at, shape) in shapes.iter().enumerate() {
        of_config.entry(shape.config).or_default().push(at);
    }
    // The symbols of each file, by their names in it
    let mut quals: HashMap<(FileId, &str), SymId> = HashMap::default();
    let by_tool = |path: &str| path.ends_with(".pb.go") || path.ends_with("_pb2_grpc.py");
    // The names inside each type of those files
    let mut members: HashMap<(FileId, &str), Vec<&str>> = HashMap::default();
    for (id, s) in n.symbols.iter().enumerate().filter(|(_, s)| by_tool(&n.world.files[s.file].path)) {
        quals.entry((s.file, s.qual.as_str())).or_insert(id);
        if let Some((class, member)) = s.qual.rsplit_once('.') {
            members.entry((s.file, class)).or_default().push(member);
        }
    }
    // What each contract says: two that say the same are copies of one contract.
    let says: BTreeMap<usize, Vec<(&String, bool, Vec<(&String, &Option<String>)>)>> = of_config
        .iter()
        .map(|(c, all)| (*c, all.iter().map(|at| &shapes[*at].shape).map(|s| (&s.name, s.calls, s.fields.iter().map(|f| (&f.name, &f.wire)).collect())).collect()))
        .collect();
    // What each name of the written code stands for
    let mut stands: HashMap<SymId, (Place, Role, &'static str)> = HashMap::default();
    let mut is_written = vec![false; n.world.files.len()];
    for (id, file) in n.world.files.iter().enumerate().filter(|(_, f)| by_tool(&f.path)) {
        let python = file.path.ends_with(".py");
        // protoc says the contract in the Go file, and in the Python file of the messages, which
        // is next to the file of the services.
        let from = match python {
            false => file.module.made_from.clone(),
            true => {
                let messages = file.path.replace("_pb2_grpc.py", "_pb2.py");
                n.file_at(file.repo, &messages).and_then(|f| n.world.files[f].module.made_from.clone())
            }
        };
        let Some(from) = from else { continue };
        is_written[id] = true;
        // The contracts with that path that the names of the file fit, each with the names
        let fits = |config: &usize| {
            let path = &configs[*config].path;
            if !(path == &from || path.ends_with(&format!("/{from}"))) {
                return None;
            }
            let mut all = Vec::new();
            for &at in &of_config[config] {
                let made = written(&file.path, &shapes[at], at)?;
                if made.needs.iter().any(|name| !quals.contains_key(&(id, name.as_str()))) {
                    return None;
                }
                // The type holds no call or field that the contract does not have.
                if let Some((class, start, known)) = &made.whole {
                    let inside = members.get(&(id, class.as_str())).map_or(&[][..], Vec::as_slice);
                    if inside.iter().any(|m| *m != "__init__" && m.starts_with(start) && !known.iter().any(|k| k == m)) {
                        return None;
                    }
                }
                all.extend(made.names);
            }
            Some((*config, all)).filter(|(_, all)| !all.is_empty())
        };
        let mut found: Vec<(usize, Vec<(String, Place, Role)>)> = of_config.keys().filter_map(fits).collect();
        // The nearest one: of the same repository, in the folder that shares the most with the file
        if found.iter().any(|(c, _)| configs[*c].repo == file.repo) {
            found.retain(|(c, _)| configs[*c].repo == file.repo);
            let near = |c: usize| shared(&configs[c].path, &file.path);
            let most = found.iter().map(|(c, _)| near(*c)).max().unwrap_or(0);
            found.retain(|(c, _)| near(*c) == most);
        }
        // Several are left: they must be copies of one contract, which say the same.
        let Some((first, _)) = found.first() else { continue };
        if found.iter().any(|(c, _)| says[c] != says[first]) {
            continue;
        }
        // Every copy of the contract, in any repository, stands for the same contract. The links go
        // to one of them, the one highest in its repository, so that all the code meets there.
        let high = |c: &&usize| (configs[**c].path.matches('/').count(), &n.world.repos[configs[**c].repo].name, &configs[**c].path);
        let Some(one) = of_config.keys().filter(|c| says[*c] == says[first]).min_by_key(high) else { continue };
        let names: Vec<(String, Place, Role)> = of_config[one].iter().filter_map(|&at| written(&file.path, &shapes[at], at)).flat_map(|made| made.names).collect();
        let what = if python { PYTHON_NAMES } else { GO_NAMES };
        for (name, place, role) in &names {
            if let Some(&symbol) = quals.get(&(id, name.as_str())) {
                stands.insert(symbol, (*place, *role, what));
            }
        }
    }
    if stands.is_empty() {
        return Vec::new();
    }
    let field_of = |(shape, field): Place| (&shapes[shape], shapes[shape].fields[field], &shapes[shape].shape.fields[field]);
    let steps = |l: &Link, place: Place, what: &'static str| {
        let (shape, _, field) = field_of(place);
        let mut proof = l.proof.clone();
        let made = &n.symbols[l.to];
        proof.push(Step { file: made.file, line: made.line, what });
        proof.push(Step { file: shape.file, line: field.line, what: DESCRIBES });
        proof
    };
    // The code that people write, not the code of the tool
    let ours = |l: &&Link| l.from < n.symbols.len() && l.to < n.symbols.len() && !is_written[n.symbols[l.from].file];
    let mut out = Vec::new();
    // The functions that answer each call, by its name between the services
    let mut answers: HashMap<&str, Vec<(SymId, Vec<Step>)>> = HashMap::default();
    for l in links.iter().filter(ours) {
        let Some(&(place, role, what)) = stands.get(&l.to) else { continue };
        let (_, symbol, field) = field_of(place);
        let function = matches!(n.symbols[l.from].kind, Kind::Function | Kind::Method);
        match role {
            Role::Answers if l.kind == LinkKind::Overrides && function => {
                let proof = steps(l, place, what);
                // A function of a test stands in for the service: it is not where a call goes.
                if let Some(wire) = field.wire.as_ref().filter(|_| !n.world.files[n.symbols[l.from].file].is_test) {
                    answers.entry(wire).or_default().push((l.from, proof.clone()));
                }
                out.push(Link { from: l.from, to: symbol, kind: LinkKind::Contract, line: l.line, likely: l.likely, proof });
            }
            Role::Field if matches!(l.kind, LinkKind::Field | LinkKind::Call) => {
                out.push(Link { from: l.from, to: symbol, kind: LinkKind::Field, line: l.line, likely: l.likely, proof: steps(l, place, what) });
            }
            _ => {}
        }
    }
    for l in links.iter().filter(ours) {
        let Some(&(place, Role::Calls, what)) = stands.get(&l.to) else { continue };
        if !matches!(l.kind, LinkKind::Call | LinkKind::Field) {
            continue;
        }
        let (_, symbol, field) = field_of(place);
        let mut proof = steps(l, place, what);
        let mut likely = l.likely;
        let to = match field.wire.as_deref().and_then(|wire| answers.get(wire)).map(Vec::as_slice) {
            Some([(function, how)]) => {
                proof.extend(how.first().map(|s| Step { what: ANSWERS, ..s.clone() }));
                // A service in a language that is not linked yet may answer the rpc too, so the
                // one function that is known is only likely the one that the call reaches.
                likely = true;
                *function
            }
            _ => symbol,
        };
        out.push(Link { from: l.from, to, kind: LinkKind::Web, line: l.line, likely, proof });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_names() {
        for (name, go) in [("bell_id", "BellId"), ("id", "Id"), ("GetShip", "GetShip"), ("getShip", "GetShip"), ("rope_2", "Rope_2"), ("a_b_c", "ABC")] {
            assert_eq!(go_camel(name), go);
        }
        assert_eq!(lower_first("BellService"), "bellService");
        assert_eq!(shared("src/bell/pb/bell.pb.go", "src/bell/proto/bell.proto"), 2);
    }
}
