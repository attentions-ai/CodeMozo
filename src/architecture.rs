//! How a system is built, worked out from its Docker Compose file: the way that a request takes,
//! and the groups that the other services are in. `codemozo view` draws it.
//!
//! Everything here follows from rules, so the same map always gives the same picture. The main
//! path is a good guess and no fact, so the reader can start it from another entrance.

mod place;
mod route;

use crate::services::main_files;
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};

/// The services of one Compose file
#[derive(Debug, Clone)]
pub struct System {
    /// The Compose file in the map, its repository and its path there
    pub file: i64,
    pub repository: String,
    pub path: String,
    /// How many services the file has. Some of them can share one part.
    pub services: usize,
    /// In the order of their names
    pub parts: Vec<Part>,
    pub uses: Vec<Use>,
}

/// A service, or several that run one image and that nothing calls
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    /// The line under its name, as `PostgreSQL`
    pub say: String,
    pub tile: Tile,
    /// The port that other computers can reach it by. Empty when the number is not known.
    pub port: Option<String>,
    pub runs_once: bool,
    /// The services that it stands for, when it stands for several
    pub members: Vec<String>,
    /// How many services use it
    pub used_by: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tile {
    Language(String),
    Store,
    Queue,
    Plain,
}

/// One part uses another. `from` and `to` are places in `System::parts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    pub from: usize,
    pub to: usize,
    /// Code reads the address. Else only the settings say it.
    pub in_code: bool,
    pub proof: Vec<Proof>,
}

/// A line that shows a use
#[derive(Debug, Clone, PartialEq)]
pub struct Proof {
    /// The service that uses the other one
    pub service: String,
    /// The setting that holds the address. None when the service only waits for the other to start.
    pub setting: Option<String>,
    /// The file in the map, and the line
    pub place: (i64, i64),
    pub read_at: Option<(i64, i64)>,
    /// The line is in a file of settings, which many services can share
    pub from_env: bool,
}

/// Which part goes where, before anything has a place
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The way that a request takes, from the entrance on
    pub main: Vec<usize>,
    pub groups: Vec<Group>,
    /// What nearly everything uses. Its lines are left out.
    pub strip: Vec<usize>,
    /// Data that nearly everything uses. It is in its group, but its lines are left out too.
    pub busy: Vec<usize>,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: String,
    pub look: Look,
    pub parts: Vec<usize>,
    /// Those that are only counted, because the group is large
    pub more: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Data,
    Once,
    Open,
    Used,
    Alone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum End {
    Part(usize),
    /// The group as a whole, by its place in `Plan::groups`
    Group(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub from: End,
    pub to: End,
    /// It stands for the uses of a whole group.
    pub whole: bool,
    /// Code shows each use that it stands for.
    pub in_code: bool,
}

impl Group {
    /// A group has a frame with its title. A part that is alone needs none, but data always says what it is.
    pub fn framed(&self) -> bool {
        self.parts.len() + self.more.len() > 1 || self.look == Look::Data
    }
}

/// A plan with a place for everything
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    /// Every group, and every part that is shown
    pub boxes: Vec<(End, Place)>,
    /// The frame around what nearly everything uses
    pub strip: Option<Place>,
    /// Where the person stands who opens the entrance
    pub person: Place,
    pub lines: Vec<Drawn>,
    /// How many lines of the plan are not drawn, because the picture would be hard to read
    pub left_out: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The way of a line, from corner to corner
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    /// Its place in `Plan::lines`. None for a step of the main path.
    pub line: Option<usize>,
    pub points: Vec<(i32, i32)>,
}

/// Images that hold data, by the last part of their name, and what people call them
const STORES: &[(&str, &str)] = &[
    ("postgres", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("mariadb", "MariaDB"),
    ("mongo", "MongoDB"),
    ("redis", "Redis"),
    ("valkey", "Valkey"),
    ("memcached", "Memcached"),
    ("clickhouse", "ClickHouse"),
    ("clickhouse-server", "ClickHouse"),
    ("elasticsearch", "Elasticsearch"),
    ("opensearch", "OpenSearch"),
    ("minio", "MinIO"),
    ("seaweedfs", "SeaweedFS"),
    ("postgresql", "PostgreSQL"),
    ("pgvector", "PostgreSQL"),
    ("postgis", "PostgreSQL"),
    ("timescaledb", "TimescaleDB"),
    ("timescaledb-ha", "TimescaleDB"),
    ("mongodb", "MongoDB"),
    ("redis-stack", "Redis"),
    ("redis-stack-server", "Redis"),
    ("cassandra", "Cassandra"),
    ("neo4j", "Neo4j"),
    ("couchdb", "CouchDB"),
    ("influxdb", "InfluxDB"),
    ("qdrant", "Qdrant"),
    ("weaviate", "Weaviate"),
    ("milvus", "Milvus"),
    ("meilisearch", "Meilisearch"),
    ("typesense", "Typesense"),
    ("solr", "Solr"),
    ("etcd", "etcd"),
    ("mssql/server", "SQL Server"),
    ("azure-sql-edge", "SQL Server"),
];

/// People name their own image of a database after it, as `harbor/ropes-postgres`.
const OWN_IMAGES: &[&str] = &["postgres", "mysql", "mariadb", "redis", "mongo", "kafka", "rabbitmq"];

/// Images that pass messages on
const QUEUES: &[(&str, &str)] = &[("kafka", "Kafka"), ("cp-kafka", "Kafka"), ("redpanda", "Redpanda"), ("rabbitmq", "RabbitMQ"), ("nats", "NATS"), ("pulsar", "Pulsar")];

/// The most parts of the main path, the most that a group shows, and the most entrances to choose from
const LONGEST_PATH: usize = 4;
const MOST_SHOWN: usize = 6;
const MOST_ENTRANCES: usize = 8;

/// The fewest services with one image that become one part
const FEWEST_ALIKE: usize = 3;

/// The fewest users of a part that nearly everything uses
const FEWEST_USERS: usize = 5;

/// A system with this many uses or fewer has room for all of them.
const FEW_USES: usize = 10;

/// The most crossings: one for this many lines
const LINES_FOR_A_CROSSING: usize = 3;

fn last_of(image: &str) -> &str {
    image.rsplit('/').next().unwrap_or(image)
}

/// The tile of a known database or queue, and its name
fn known(image: &str) -> Option<(Tile, &'static str)> {
    let find = |all: &[(&str, &'static str)], image: &str| all.iter().find(|(name, _)| image == *name || image.strip_suffix(name).is_some_and(|start| start.ends_with('/'))).map(|(_, say)| *say);
    let of = |image: &str| find(STORES, image).map(|say| (Tile::Store, say)).or_else(|| find(QUEUES, image).map(|say| (Tile::Queue, say)));
    let own = || last_of(image).rsplit_once('-').map(|(_, end)| end).filter(|end| OWN_IMAGES.contains(end));
    of(image).or_else(|| of(own()?))
}

/// The language of a file of code, by its name, for the tile of a service
fn language(kind: &str, path: &str) -> Option<String> {
    let known = crate::lang::Lang::ALL.iter().any(|l| l.spec().name == kind);
    match kind {
        // Scripts and queries are beside the code of a service, and never what it is written in.
        "Bash" | "SQL" | "PowerShell" => None,
        "TypeScript and JavaScript" => {
            let end = path.rsplit('.').next().unwrap_or_default();
            Some(if matches!(end, "ts" | "tsx" | "mts" | "cts") { "TypeScript" } else { "JavaScript" }.to_string())
        }
        _ => known.then(|| kind.to_string()),
    }
}

/// A row of the table `service`, with its name and file
struct Row {
    /// Its symbol, and the one that it has in the override file
    symbols: Vec<i64>,
    name: String,
    file: i64,
    image: String,
    base: String,
    home: Option<(i64, String)>,
    recipe: Option<String>,
    runs_once: bool,
    port: Option<String>,
    is_part: bool,
}

impl Row {
    /// Adds what the override file says about the same service.
    fn take(&mut self, over: Row) {
        self.symbols.extend(over.symbols);
        if !over.image.is_empty() {
            self.image = over.image;
        }
        if over.home.is_some() || over.recipe.is_some() {
            (self.base, self.home, self.recipe) = (over.base, over.home, over.recipe);
        }
        self.runs_once |= over.runs_once;
        self.port = self.port.take().or(over.port);
    }
}

/// Every Compose file with two services or more: first those with the usual name, then the larger
/// ones.
pub fn systems(db: &Connection) -> Result<Vec<System>> {
    let mut rows: BTreeMap<i64, Vec<Row>> = BTreeMap::new();
    let mut read = db.prepare(
        "SELECT s.symbol, y.name, y.file, s.image, s.base, s.home_repository, s.home_path, s.recipe, s.runs_once, s.port, s.is_part
         FROM service s JOIN symbol y ON y.id = s.symbol ORDER BY y.name, s.symbol",
    )?;
    let all = read.query_map([], |r| {
        let home = r.get::<_, Option<i64>>(5)?.zip(r.get(6)?);
        Ok(Row { symbols: vec![r.get(0)?], name: r.get(1)?, file: r.get(2)?, image: r.get(3)?, base: r.get(4)?, home, recipe: r.get(7)?, runs_once: r.get(8)?, port: r.get(9)?, is_part: r.get(10)? })
    })?;
    for row in all {
        let row = row?;
        rows.entry(row.file).or_default().push(row);
    }
    let mut place: BTreeMap<i64, (i64, String, String)> = BTreeMap::new();
    for file in rows.keys() {
        let sql = "SELECT r.id, r.name, f.path FROM file f JOIN repository r ON r.id = f.repository WHERE f.id = ?";
        place.insert(*file, db.query_row(sql, [file], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?);
    }
    // Docker reads an override file with the main one beside it, so the two are one system.
    let file_at: BTreeMap<(i64, &str), i64> = place.iter().map(|(file, (repo, _, path))| ((*repo, path.as_str()), *file)).collect();
    for (file, (repo, _, path)) in &place {
        let main = main_files(path).into_iter().flatten().find_map(|path| file_at.get(&(*repo, path.as_str())).copied());
        let Some((main, over)) = main.and_then(|main| Some((main, rows.remove(file)?))) else { continue };
        let all = rows.entry(main).or_default();
        for row in over {
            match all.iter_mut().find(|r| r.name == row.name) {
                Some(old) => old.take(row),
                None => all.push(row),
            }
        }
        all.sort_by(|a, b| a.name.cmp(&b.name));
    }
    rows.retain(|_, rows| rows.len() > 1);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // The code files of each repository, in the order of their paths, for the language of a folder
    let mut code: BTreeMap<i64, Vec<(String, String)>> = BTreeMap::new();
    let mut read = db.prepare("SELECT repository, path, kind FROM file WHERE NOT is_test ORDER BY repository, path")?;
    let all = read.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    for file in all {
        let (repo, path, kind): (i64, String, String) = file?;
        if let Some(language) = language(&kind, &path) {
            code.entry(repo).or_default().push((path, language));
        }
    }
    let mut proofs: BTreeMap<(i64, i64), Vec<Proof>> = BTreeMap::new();
    let mut read = db.prepare(
        "SELECT u.from_symbol, u.to_symbol, y.name, u.setting, u.file, u.line, u.read_file, u.read_line,
         f.path LIKE '%.env' OR f.path LIKE '%.env.%'
         FROM service_use u JOIN symbol y ON y.id = u.from_symbol JOIN file f ON f.id = u.file ORDER BY 1, 2, u.setting, u.file, u.line",
    )?;
    let all = read.query_map([], |r| {
        let read_at = r.get::<_, Option<i64>>(6)?.zip(r.get(7)?);
        Ok(((r.get(0)?, r.get(1)?), Proof { service: r.get(2)?, setting: r.get(3)?, place: (r.get(4)?, r.get(5)?), read_at, from_env: r.get(8)? }))
    })?;
    for proof in all {
        let (pair, proof) = proof?;
        proofs.entry(pair).or_default().push(proof);
    }
    // A file whose services others are made from holds parts, and is no system of its own.
    let of_parts: BTreeSet<i64> = rows.iter().filter(|(_, rows)| rows.iter().filter(|r| r.is_part).count() * 2 > rows.len()).map(|(file, _)| *file).collect();
    let mut out = Vec::new();
    for (file, rows) in rows {
        let (repo, repository, path) = place[&file].clone();
        let language = |home: &(i64, String)| {
            // A folder that holds the Compose file too is the whole system, and not one service.
            let holds = |path: &str| home.1.is_empty() || path.strip_prefix(home.1.as_str()).is_some_and(|rest| rest.starts_with('/'));
            if home.0 == repo && holds(&path) {
                return None;
            }
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, language) in code.get(&home.0)?.iter().filter(|(path, _)| holds(path)) {
                *count.entry(language).or_default() += 1;
            }
            count.into_iter().max_by_key(|(name, n)| (*n, std::cmp::Reverse(*name))).map(|(name, _)| name.to_string())
        };
        out.push(system(file, repository, path.clone(), &rows, &proofs, language));
    }
    let usual = |s: &System| matches!(last_of(&s.path), "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml");
    // The usual name says which file is the system, but not when another one is far larger.
    let mut largest: BTreeMap<String, usize> = BTreeMap::new();
    for s in out.iter().filter(|s| !of_parts.contains(&s.file)) {
        let most = largest.entry(s.repository.clone()).or_default();
        *most = s.services.max(*most);
    }
    let first = |s: &System| usual(s) && s.services * 3 >= largest.get(&s.repository).copied().unwrap_or(0);
    out.sort_by_cached_key(|s| (of_parts.contains(&s.file), !first(s), std::cmp::Reverse(s.services), s.path.matches('/').count(), s.repository.clone(), s.path.clone()));
    Ok(out)
}

fn system(file: i64, repository: String, path: String, rows: &[Row], proofs: &BTreeMap<(i64, i64), Vec<Proof>>, language: impl Fn(&(i64, String)) -> Option<String>) -> System {
    let at: BTreeMap<i64, usize> = rows.iter().enumerate().flat_map(|(i, r)| r.symbols.iter().map(move |s| (*s, i))).collect();
    let mut pairs: BTreeMap<(usize, usize), Vec<Proof>> = BTreeMap::new();
    for ((from, to), proof) in proofs {
        let (Some(from), Some(to)) = (at.get(from), at.get(to)) else { continue };
        // One file of settings for all services names the others to a database too, which reads
        // none of them.
        let is_data = known(&rows[*from].image).or_else(|| known(&rows[*from].base)).is_some();
        let own = proof.iter().filter(|p| !is_data || !p.from_env).cloned().collect::<Vec<_>>();
        if !own.is_empty() {
            pairs.entry((*from, *to)).or_default().extend(own);
        }
    }
    let called: BTreeSet<usize> = pairs.keys().map(|(_, to)| *to).collect();
    // Services that run one image and that nothing calls, as the workers of a queue
    let mut alike: BTreeMap<(bool, &str), Vec<usize>> = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let plain = !called.contains(&i) && row.port.is_none() && !row.runs_once && known(&row.image).or_else(|| known(&row.base)).is_none();
        let same = if row.image.is_empty() { row.recipe.as_deref().map(|r| (false, r)) } else { Some((true, row.image.as_str())) };
        if let Some(same) = same.filter(|_| plain) {
            alike.entry(same).or_default().push(i);
        }
    }
    alike.retain(|_, all| all.len() >= FEWEST_ALIKE);
    // The first service of each part, with the others that it stands for
    let mut cards: Vec<(String, usize, Vec<usize>, bool)> = Vec::new();
    let taken: BTreeSet<usize> = alike.values().flatten().copied().collect();
    for ((is_image, same), all) in &alike {
        let name = if *is_image { last_of(same).to_string() } else { shared_start(all.iter().map(|i| rows[*i].name.as_str())) };
        cards.push((format!("{name} ×{}", all.len()), all[0], all.clone(), *is_image));
    }
    cards.extend((0..rows.len()).filter(|i| !taken.contains(i)).map(|i| (rows[i].name.clone(), i, vec![i], false)));
    cards.sort();
    let mut part_of = vec![0; rows.len()];
    for (part, (_, _, all, _)) in cards.iter().enumerate() {
        all.iter().for_each(|i| part_of[*i] = part);
    }
    let mut users = vec![0; cards.len()];
    let mut uses: BTreeMap<(usize, usize), Vec<Proof>> = BTreeMap::new();
    for ((from, to), proof) in pairs {
        users[part_of[to]] += 1;
        uses.entry((part_of[from], part_of[to])).or_default().extend(proof);
    }
    let parts = cards
        .into_iter()
        .zip(users)
        .map(|((name, first, all, is_image), used_by)| {
            let row = &rows[first];
            let written = row.home.as_ref().and_then(&language);
            let (tile, say) = match (known(&row.image).or_else(|| known(&row.base)), written) {
                (Some((tile, say)), _) => (tile, say.to_string()),
                (None, Some(language)) => (Tile::Language(language.clone()), language),
                (None, None) if row.home.is_some() => (Tile::Plain, "built here".to_string()),
                (None, None) if row.image.is_empty() => (Tile::Plain, "a service".to_string()),
                (None, None) => (Tile::Plain, format!("image {}", last_of(&row.image))),
            };
            let (say, members) = match all.len() {
                1 => (say, Vec::new()),
                n => (format!("{n} services, one {}", if is_image { "image" } else { "build" }), all.iter().map(|i| rows[*i].name.clone()).collect()),
            };
            Part { name, say, tile, port: row.port.clone(), runs_once: row.runs_once, members, used_by }
        })
        .collect();
    let uses = uses.into_iter().map(|((from, to), proof)| Use { from, to, in_code: proof.iter().any(|p| p.read_at.is_some()), proof }).collect();
    System { file, repository, path, services: rows.len(), parts, uses }
}

/// What several names start with, as `harbor` for `harbor-bell` and `harbor-desk`
fn shared_start<'a>(mut names: impl Iterator<Item = &'a str>) -> String {
    let first = names.next().unwrap_or_default();
    let mut end = first.len();
    for name in names {
        let same = first.char_indices().zip(name.chars()).find(|((_, a), b)| a != b).map_or(first.len().min(name.len()), |((i, _), _)| i);
        end = end.min(same);
    }
    let start = first[..end].trim_end_matches(['-', '_', '.']);
    if start.is_empty() { "one build".to_string() } else { start.to_string() }
}

/// What the rules ask about a system
struct Ways {
    /// The parts that each part uses, and that use it. Jobs that run once are in neither.
    out: Vec<Vec<usize>>,
    into: Vec<Vec<usize>>,
    strip: Vec<usize>,
    busy: Vec<usize>,
    data: Vec<usize>,
    /// The parts that a path can go through
    free: Vec<usize>,
}

impl Ways {
    fn of(system: &System) -> Ways {
        let parts = &system.parts;
        let count = parts.len();
        let (mut out, mut into) = (vec![Vec::new(); count], vec![Vec::new(); count]);
        for u in system.uses.iter().filter(|u| u.from != u.to && !parts[u.from].runs_once && !parts[u.to].runs_once) {
            out[u.from].push(u.to);
            into[u.to].push(u.from);
        }
        let is_data = |p: usize| matches!(parts[p].tile, Tile::Store | Tile::Queue);
        let (busy, mut strip): (Vec<usize>, Vec<usize>) = (0..count).filter(|p| into[*p].len() >= FEWEST_USERS && into[*p].len() * 3 > count).partition(|p| is_data(*p));
        // One that keeps its data in several stores is the middle of the system, and no helper.
        strip.retain(|p| out[*p].iter().filter(|to| is_data(**to)).count() < 2);
        let data: Vec<usize> = (0..count).filter(|p| is_data(*p)).collect();
        let can_lead = |strip: &[usize]| -> Vec<usize> { (0..count).filter(|p| !strip.contains(p) && !is_data(*p) && !parts[*p].runs_once).collect() };
        let mut free = can_lead(&strip);
        // Where everything uses everything, no part stands out, and one of them must lead the path.
        if free.is_empty() {
            strip.clear();
            free = can_lead(&strip);
        }
        Ways { out, into, strip, busy, data, free }
    }

    /// The parts that a part uses and that get a line
    fn seen(&self, part: usize) -> Vec<usize> {
        self.out[part].iter().copied().filter(|p| !self.strip.contains(p) && !self.busy.contains(p)).collect()
    }

    /// How many parts can be reached from this one, itself counted
    fn reach(&self, part: usize) -> usize {
        let mut all = BTreeSet::from([part]);
        let mut next = vec![part];
        while let Some(p) = next.pop() {
            next.extend(self.seen(p).into_iter().filter(|q| all.insert(*q)));
        }
        all.len()
    }

    /// How much a part uses. What nearly everything uses says nothing about one part, but data does.
    fn rich(&self, part: usize) -> usize {
        self.out[part].iter().filter(|p| !self.strip.contains(p)).count()
    }

    /// The one with the most by `weigh`, and the first of these in the order of their names
    fn most<K: Ord>(&self, parts: impl Iterator<Item = usize>, weigh: impl Fn(usize) -> K) -> Option<usize> {
        parts.max_by_key(|p| (weigh(*p), std::cmp::Reverse(*p)))
    }
}

/// Where the main path can start, the best one first
pub fn entrances(system: &System) -> Vec<usize> {
    let ways = Ways::of(system);
    let mut open: Vec<usize> = ways.free.iter().copied().filter(|p| system.parts[*p].port.is_some()).collect();
    let weigh = |p: usize| (ways.reach(p), ways.seen(p).len(), ways.into[p].len());
    open.sort_by_cached_key(|p| (std::cmp::Reverse(weigh(*p)), *p));
    open.truncate(MOST_ENTRANCES);
    if open.is_empty() {
        let uncalled = ways.free.iter().copied().filter(|p| ways.into[*p].is_empty());
        open.extend(ways.most(uncalled, weigh).or(ways.free.first().copied()).or((!system.parts.is_empty()).then_some(0)));
    }
    open
}

/// The main path from `start`, the groups, and the lines between them
pub fn plan(system: &System, start: usize) -> Plan {
    let parts = &system.parts;
    let ways = Ways::of(system);
    let mut main = vec![start];
    while main.len() < LONGEST_PATH {
        let last = main[main.len() - 1];
        // A part that an earlier one uses too is a helper of both, and not the next step.
        let earlier = |p: usize| main[..main.len() - 1].iter().any(|m| ways.out[*m].contains(&p));
        let next = ways.out[last].iter().copied().filter(|p| ways.free.contains(p) && !main.contains(p) && ways.rich(*p) >= 2 && !earlier(*p));
        let Some(next) = ways.most(next, |p| (ways.rich(p), ways.reach(p))) else { break };
        main.push(next);
    }
    let mut left: Vec<usize> = (0..parts.len()).filter(|p| !main.contains(p) && !ways.strip.contains(p)).collect();
    let mut groups: Vec<Group> = Vec::new();
    let mut add = |title: String, look: Look, left: &mut Vec<usize>, fits: &dyn Fn(usize) -> bool| {
        let mut all: Vec<usize> = left.iter().copied().filter(|p| fits(*p)).collect();
        if all.is_empty() {
            return;
        }
        left.retain(|p| !all.contains(p));
        all.sort_by_key(|p| (std::cmp::Reverse(ways.out[*p].len()), *p));
        let more = if all.len() > MOST_SHOWN { all.split_off(MOST_SHOWN - 1) } else { Vec::new() };
        groups.push(Group { title, look, parts: all, more });
    };
    let name = |p: usize| parts[p].name.as_str();
    add("Data and messages".into(), Look::Data, &mut left, &|p| ways.data.contains(&p));
    add("Runs once at the start".into(), Look::Once, &mut left, &|p| parts[p].runs_once);
    add("Also open to people".into(), Look::Open, &mut left, &|p| parts[p].port.is_some());
    let users = |p: usize| main.iter().copied().filter(|m| ways.into[p].contains(m)).collect::<Vec<_>>();
    for same in left.iter().map(|p| users(*p)).filter(|u| !u.is_empty()).collect::<BTreeSet<_>>() {
        let title = match same.as_slice() {
            [one] => format!("Used by {}", name(*one)),
            [_, _] if main.len() == 2 => "Used by both of them".to_string(),
            [one, two] => format!("Used by {} and {}", name(*one), name(*two)),
            more => format!("Used by {} on the main path", more.len()),
        };
        add(title, Look::Used, &mut left, &|p| users(p) == same);
    }
    add("No caller found".into(), Look::Alone, &mut left, &|p| parts[p].used_by == 0);
    add("Used only at the start".into(), Look::Used, &mut left, &|p| ways.into[p].is_empty());
    for same in left.iter().map(|p| ways.into[*p].clone()).collect::<BTreeSet<_>>() {
        let title = if let [one] = same.as_slice() { format!("Used by {}", name(*one)) } else { "Further in".to_string() };
        add(title, Look::Used, &mut left, &|p| ways.into[p] == same);
    }
    let lines = lines(system, &ways, &main, &groups);
    Plan { main, groups, strip: ways.strip, busy: ways.busy, lines }
}

/// The lines that are always there: all from the main path, then one for each part that has none
fn lines(system: &System, ways: &Ways, main: &[usize], groups: &[Group]) -> Vec<Line> {
    let mut home = vec![None; system.parts.len()];
    for (g, group) in groups.iter().enumerate() {
        group.parts.iter().chain(&group.more).for_each(|p| home[*p] = Some(g));
    }
    let size = |g: usize| groups[g].parts.len() + groups[g].more.len();
    // A part that is only counted has no box of its own, so its line ends at its group.
    let end = |p: usize| match home[p] {
        Some(g) if groups[g].more.contains(&p) => End::Group(g),
        _ => End::Part(p),
    };
    let in_code: BTreeSet<(usize, usize)> = system.uses.iter().filter(|u| u.in_code).map(|u| (u.from, u.to)).collect();
    let mut out: Vec<Line> = Vec::new();
    let mut has = BTreeSet::new();
    for pair in main.windows(2) {
        has.extend(pair);
    }
    for &from in main {
        let mut by: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for to in ways.seen(from) {
            match home[to] {
                Some(g) => by.entry(g).or_default().push(to),
                // Back along the main path, or past the next step
                None if !main.windows(2).any(|w| w == [from, to]) => {
                    out.push(Line { from: End::Part(from), to: End::Part(to), whole: false, in_code: in_code.contains(&(from, to)) });
                }
                None => {}
            }
        }
        for (g, to) in by {
            has.extend(to.iter().copied());
            if to.len() == size(g) && to.len() > 1 {
                out.push(Line { from: End::Part(from), to: End::Group(g), whole: true, in_code: to.iter().all(|t| in_code.contains(&(from, *t))) });
            } else {
                out.extend(to.into_iter().map(|t| Line { from: End::Part(from), to: end(t), whole: false, in_code: in_code.contains(&(from, t)) }));
            }
        }
    }
    // All the parts of a group use the same one.
    for (g, group) in groups.iter().enumerate().filter(|(g, _)| size(*g) > 1) {
        let all: Vec<usize> = group.parts.iter().chain(&group.more).copied().collect();
        for to in ways.seen(all[0]) {
            if home[to] == Some(g) || !all.iter().all(|p| ways.out[*p].contains(&to)) {
                continue;
            }
            has.insert(to);
            has.extend(&all);
            out.push(Line { from: End::Group(g), to: end(to), whole: true, in_code: all.iter().all(|p| in_code.contains(&(*p, to))) });
        }
    }
    for p in 0..system.parts.len() {
        if main.contains(&p) || ways.strip.contains(&p) || ways.busy.contains(&p) || system.parts[p].runs_once || has.contains(&p) {
            continue;
        }
        let users = ways.into[p].iter().copied().filter(|u| !ways.strip.contains(u));
        let user = ways.most(users, |u| (main.contains(&u), has.contains(&u), ways.seen(u).len()));
        let (from, to) = match user {
            Some(user) => (user, p),
            None => match ways.most(ways.seen(p).into_iter(), |u| (main.contains(&u), ways.into[u].len())) {
                Some(used) => (p, used),
                None => continue,
            },
        };
        has.insert(p);
        out.push(Line { from: end(from), to: end(to), whole: false, in_code: in_code.contains(&(from, to)) });
    }
    if system.uses.len() <= FEW_USES {
        let shown = |line: &Line, from: usize, to: usize| {
            let holds = |e: End, p: usize| e == End::Part(p) || matches!((e, home[p]), (End::Group(g), Some(h)) if g == h);
            holds(line.from, from) && holds(line.to, to)
        };
        let hidden = |p: usize| ways.strip.contains(&p) || ways.busy.contains(&p) || system.parts[p].runs_once;
        for u in &system.uses {
            let step = main.windows(2).any(|w| w == [u.from, u.to]);
            if !step && !hidden(u.from) && !hidden(u.to) && !out.iter().any(|l| shown(l, u.from, u.to)) {
                out.push(Line { from: end(u.from), to: end(u.to), whole: false, in_code: u.in_code });
            }
        }
    }
    // A line inside a group to the group itself shows nothing.
    let inside = |a: End, b: End| match (a, b) {
        (End::Group(g), End::Part(p)) | (End::Part(p), End::Group(g)) => home[p] == Some(g),
        _ => a == b,
    };
    let mut seen = BTreeSet::new();
    out.retain(|l| !inside(l.from, l.to) && seen.insert((l.from, l.to)));
    out
}

/// Whether a line of a plan shows that one part uses another
fn shows(plan: &Plan, line: &Line, from: usize, to: usize) -> bool {
    let holds = |end: End, part: usize, all: bool| match end {
        End::Part(p) => p == part,
        // A line to a group is for all of its parts, or only for those that have no box of their own.
        End::Group(g) => plan.groups[g].more.contains(&part) || all && plan.groups[g].parts.contains(&part),
    };
    let from_part = matches!(line.from, End::Part(_));
    holds(line.from, from, line.whole) && holds(line.to, to, line.whole && from_part)
}

/// How many uses have no line in a picture. Those of the strip and of the busy parts are not in it,
/// because the picture says there how many use them.
pub fn not_drawn(system: &System, plan: &Plan, picture: &Picture) -> usize {
    let lines: Vec<&Line> = picture.lines.iter().filter_map(|l| Some(&plan.lines[l.line?])).collect();
    let is_drawn = |from: usize, to: usize| plan.main.windows(2).any(|w| w == [from, to]) || lines.iter().any(|l| shows(plan, l, from, to));
    let told = |to: usize| plan.strip.contains(&to) || plan.busy.contains(&to);
    system.uses.iter().filter(|u| !told(u.to) && !is_drawn(u.from, u.to)).count()
}

/// How much work one picture may take: cells of the grid that are looked at. An ordinary system
/// stays far below it.
pub const MOST_WORK: usize = 20_000_000;

/// Gives everything in a plan its place. The same plan always gives the same picture.
pub fn draw(plan: &Plan) -> Picture {
    draw_with(plan, MOST_WORK)
}

/// The same with less work, for a page with many pictures. It counts work and not time, so that
/// the picture is the same on every computer.
pub fn draw_with(plan: &Plan, work: usize) -> Picture {
    let homes = place::Homes::of(plan);
    let mut all = place::seats(plan);
    // What one way to place the boxes takes, about
    let mut one = 1;
    if let Some(first) = all.first() {
        one = route::cells(&place::boxes(plan, first)) * plan.lines.len().max(1);
        all.truncate((work / one).max(1));
    }
    // Each of them has enough for all of its lines, as long as the system is not very large.
    let share = (one * route::LOOK).max(work / all.len().max(1)).min(work);
    let one = |seats: &Vec<place::Seat>| {
        let mut picture = try_to_draw(plan, &homes, &place::boxes(plan, seats), share);
        leave_out(&mut picture);
        let long: u32 = picture.lines.iter().flat_map(|l| l.points.windows(2)).map(|w| w[0].0.abs_diff(w[1].0) + w[0].1.abs_diff(w[1].1)).sum();
        (picture.left_out * 6000 + crossings(&picture) * 300 + long as usize, picture)
    };
    // The first of the best ones wins, also when they are drawn at the same time.
    let tries: Vec<(usize, Picture)> = all.par_iter().map(one).collect();
    let best = tries.into_iter().min_by_key(|(bad, _)| *bad).map(|(_, picture)| picture);
    let mut best = best.unwrap_or_else(|| try_to_draw(plan, &homes, &place::boxes(plan, &[]), share));
    frame(plan, &mut best);
    best
}

/// The picture for one way to place the boxes, with every line that finds a way
fn try_to_draw(plan: &Plan, homes: &place::Homes, boxes: &place::Boxes, work: usize) -> Picture {
    let person = Place { x: 30, y: boxes.middle - 40, w: 60, h: 90 };
    let mut board = route::Board::new(plan, boxes, homes, person, work);
    let steps = boxes.main.windows(2).map(|w| Drawn { line: None, points: vec![(w[0].x + w[0].w, boxes.middle), (w[1].x, boxes.middle)] });
    let mut lines: Vec<Drawn> = steps.collect();
    // First the lines of the main path, and of each part the short ones first, so that the long ones can follow them
    let mut order: Vec<usize> = (0..plan.lines.len()).collect();
    order.sort_by_key(|l| {
        let line = &plan.lines[*l];
        let far = match (homes.place(boxes, line.from), homes.place(boxes, line.to)) {
            (Some(a), Some(b)) => a.x.abs_diff(b.x) + a.y.abs_diff(b.y),
            _ => 0,
        };
        (!matches!(line.from, End::Part(p) if plan.main.contains(&p)), line.from, far, *l)
    });
    let mut left_out = 0;
    for line in order {
        match board.join(line) {
            Some(points) => lines.push(Drawn { line: Some(line), points }),
            None => left_out += 1,
        }
    }
    let main = plan.main.iter().zip(&boxes.main).map(|(p, b)| (End::Part(*p), *b));
    let groups = boxes.groups.iter().enumerate().map(|(g, b)| (End::Group(g), *b));
    let cards = plan.groups.iter().zip(&boxes.cards).flat_map(|(group, cards)| group.parts.iter().zip(cards).map(|(p, b)| (End::Part(*p), *b)));
    Picture { width: 0, height: 0, boxes: main.chain(groups).chain(cards).collect(), strip: None, person, lines, left_out }
}

/// Each place where two lines cross, with every two that do. Lines that share their way there count once.
fn crossing_places(picture: &Picture) -> BTreeMap<(i32, i32), BTreeSet<(usize, usize)>> {
    let ways = || picture.lines.iter().enumerate().flat_map(|(at, l)| l.points.windows(2).map(move |w| (at, w[0], w[1])));
    let down: Vec<_> = ways().filter(|(_, c, d)| c.0 == d.0 && c.1 != d.1).collect();
    let mut out: BTreeMap<(i32, i32), BTreeSet<(usize, usize)>> = BTreeMap::new();
    for (one, a, b) in ways().filter(|(_, a, b)| a.1 == b.1 && a.0 != b.0) {
        for (other, c, d) in &down {
            // At a corner or an end two lines of one part go apart. Lines of two parts never meet there.
            let inside = |v: i32, p: i32, q: i32| p.min(q) < v && v < p.max(q);
            if one != *other && inside(c.0, a.0, b.0) && inside(a.1, c.1, d.1) {
                out.entry((c.0, a.1)).or_default().insert((one, *other));
            }
        }
    }
    out
}

/// How many times lines cross
pub fn crossings(picture: &Picture) -> usize {
    crossing_places(picture).len()
}

/// Takes lines away while too many cross. First the one without which the fewest crossings are left,
/// and never a step of the main path.
fn leave_out(picture: &mut Picture) {
    let mut places = crossing_places(picture);
    let mut gone = BTreeSet::new();
    while places.len() * LINES_FOR_A_CROSSING > picture.lines.len() - gone.len() {
        let mut of = vec![(0usize, 0usize); picture.lines.len()];
        for pairs in places.values() {
            let lines: BTreeSet<usize> = pairs.iter().flat_map(|(a, b)| [*a, *b]).collect();
            for line in &lines {
                of[*line].1 += 1;
                // With only two lines here, the crossing goes when one of them goes.
                of[*line].0 += usize::from(lines.len() == 2);
            }
        }
        let worst = (0..of.len()).filter(|l| picture.lines[*l].line.is_some() && of[*l].1 > 0).max_by_key(|l| (of[*l], *l));
        let Some(worst) = worst else { break };
        gone.insert(worst);
        places.retain(|_, pairs| {
            pairs.retain(|(a, b)| *a != worst && *b != worst);
            !pairs.is_empty()
        });
    }
    let mut at = 0..;
    picture.lines.retain(|_| at.next().is_some_and(|at| !gone.contains(&at)));
    picture.left_out += gone.len();
}

/// Puts what nearly everything uses below the rest, and makes the picture as large as what is in it
fn frame(plan: &Plan, picture: &mut Picture) {
    const EDGE: i32 = 30;
    const CARD: Place = Place { x: 14, y: 30, w: 216, h: 40 };
    let points = || picture.lines.iter().flat_map(|l| l.points.iter().copied());
    let solid = || picture.boxes.iter().map(|(_, b)| *b).chain([picture.person]);
    let right = solid().map(|b| b.x + b.w).chain(points().map(|p| p.0)).max().unwrap_or(0);
    let top = solid().map(|b| b.y).chain(points().map(|p| p.1)).min().unwrap_or(0);
    let bottom = solid().map(|b| b.y + b.h).chain(points().map(|p| p.1)).max().unwrap_or(0);
    let up = top - EDGE / 2;
    // The lines of a part that is clicked go around the right side of its box.
    picture.width = right + EDGE + 10;
    picture.height = bottom - up + EDGE / 2;
    let (across, down) = (CARD.w + CARD.x, CARD.h + 10);
    if !plan.strip.is_empty() {
        picture.width = picture.width.max(2 * EDGE + CARD.x + across);
        let in_a_row = (picture.width - 2 * EDGE - CARD.x) / across;
        let count = i32::try_from(plan.strip.len()).unwrap_or(0);
        let rows = (count + in_a_row - 1) / in_a_row;
        let strip = Place { x: EDGE, y: bottom + 20, w: picture.width - 2 * EDGE, h: CARD.y + rows * down };
        for (i, part) in (0..count).zip(&plan.strip) {
            let place = Place { x: strip.x + CARD.x + i % in_a_row * across, y: strip.y + CARD.y + i / in_a_row * down, w: CARD.w, h: CARD.h };
            picture.boxes.push((End::Part(*part), place));
        }
        picture.height = strip.y + strip.h - up + EDGE / 2;
        picture.strip = Some(strip);
    }
    picture.boxes.iter_mut().for_each(|(_, b)| b.y -= up);
    picture.person.y -= up;
    picture.strip.iter_mut().for_each(|b| b.y -= up);
    picture.lines.iter_mut().flat_map(|l| &mut l.points).for_each(|p| p.1 -= up);
}
