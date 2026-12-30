//! Writes the whole map into one web page that works offline.
//!
//! The page holds names, places and reasons, like the map itself. It never holds source code.

use crate::architecture::{End, Picture, Plan, System, Tile, MOST_WORK, draw_with, not_drawn, entrances, plan, systems};
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::{Connection, Row, types::FromSql};
use serde_json::{Value, json};
use std::path::Path;

const PAGE: &str = include_str!("view/page.html");
const STYLE: &str = include_str!("view/page.css");
const GRAPH: &str = include_str!("view/graph.js");
const ARCHITECTURE: &str = include_str!("view/architecture.js");
const ARCHITECTURE_STYLE: &str = include_str!("view/architecture.css");
const SCRIPT: &str = include_str!("view/page.js");
const UNPACK: &str = include_str!("view/unpack.js");

/// The part of the page that answers questions, for the test that compares it with `codemozo breaks`
pub fn graph_script() -> &'static str {
    GRAPH
}

/// The Architecture tab. Most of it needs no browser, so a test can run it.
pub fn architecture_script() -> &'static str {
    ARCHITECTURE
}

/// What unpacks the data of the page. Node.js can run it too.
pub fn unpack_script() -> &'static str {
    UNPACK
}

/// The most Compose files that the page draws
const MOST_SYSTEMS: usize = 20;
/// How much work all pictures of the page may take together, so that a page with many still comes soon
const PAGE_WORK: usize = 300_000_000;

/// Every system with its parts, the proof of each use, and one picture for each part that it can start from
fn architecture(db: &Connection) -> Result<Value> {
    let all = systems(db)?;
    let count: usize = all.iter().take(MOST_SYSTEMS).map(|system| entrances(system).len()).sum();
    let work = (PAGE_WORK / count.max(1)).min(MOST_WORK);
    let one = |system: &System| {
        let parts: Vec<Value> = system.parts.iter().map(|p| {
            let (tile, language) = match &p.tile {
                Tile::Store => ("store", None),
                Tile::Queue => ("queue", None),
                Tile::Plain => ("plain", None),
                Tile::Language(language) => ("language", Some(language)),
            };
            json!({ "name": p.name, "say": p.say, "tile": tile, "language": language, "port": p.port, "members": p.members, "usedBy": p.used_by })
        }).collect();
        let uses: Vec<Value> = system.uses.iter().map(|u| {
            let proof = u.proof.iter().map(|p| json!({
                "service": p.service, "setting": p.setting, "file": p.place.0, "line": p.place.1,
                "readFile": p.read_at.map(|r| r.0), "readLine": p.read_at.map(|r| r.1),
            }));
            json!({ "from": u.from, "to": u.to, "inCode": u.in_code, "proof": proof.collect::<Vec<_>>() })
        }).collect();
        let pictures = entrances(system).into_iter().map(|start| {
            let plan = plan(system, start);
            picture(system, &plan, &draw_with(&plan, work))
        });
        json!({ "file": system.file, "services": system.services, "parts": parts, "uses": uses, "pictures": pictures.collect::<Vec<_>>() })
    };
    let drawn: Vec<Value> = all[..all.len().min(MOST_SYSTEMS)].par_iter().map(one).collect();
    Ok(json!({ "count": all.len(), "systems": drawn }))
}

/// A box is `[1 for a group or 0 for a part, its number, x, y, width, height]`.
fn picture(system: &System, plan: &Plan, picture: &Picture) -> Value {
    let boxes = picture.boxes.iter().map(|(end, b)| match end {
        End::Part(p) => json!([0, p, b.x, b.y, b.w, b.h]),
        End::Group(g) => json!([1, g, b.x, b.y, b.w, b.h]),
    });
    let groups = plan.groups.iter().map(|g| json!({ "title": g.title, "look": format!("{:?}", g.look), "parts": g.parts, "more": g.more, "framed": g.framed() }));
    // A line without a number is a step of the main path, and these come in its order.
    let mut steps = plan.main.windows(2).map(|w| system.uses.iter().any(|u| u.in_code && [u.from, u.to] == *w));
    let lines = picture.lines.iter().map(|l| {
        let in_code = l.line.map_or_else(|| steps.next().unwrap_or(false), |l| plan.lines[l].in_code);
        json!({ "main": l.line.is_none(), "whole": l.line.is_some_and(|l| plan.lines[l].whole), "inCode": in_code, "points": l.points })
    });
    let (person, strip) = (picture.person, picture.strip.map(|b| [b.x, b.y, b.w, b.h]));
    json!({
        "width": picture.width, "height": picture.height, "main": plan.main, "stripParts": plan.strip, "busy": plan.busy,
        "boxes": boxes.collect::<Vec<_>>(), "groups": groups.collect::<Vec<_>>(), "lines": lines.collect::<Vec<_>>(),
        "person": [person.x, person.y, person.w, person.h], "strip": strip, "leftOut": not_drawn(system, plan, picture),
    })
}

/// One column of a table. Columns are much smaller than a list of rows with names.
fn column<T: FromSql>(db: &Connection, sql: &str) -> Result<Vec<T>> {
    let read = |r: &Row| r.get(0);
    Ok(db.prepare(sql)?.query_map([], read)?.collect::<rusqlite::Result<_>>()?)
}

/// Everything that the page needs, as JSON
pub fn data(db: &Connection) -> Result<Value> {
    let numbers = |sql: &str| column::<i64>(db, sql);
    let texts = |sql: &str| column::<String>(db, sql);
    let reasons = texts("SELECT reason FROM proof UNION SELECT reason FROM unresolved ORDER BY 1")?;
    let reason = |text: &String| reasons.binary_search(text).unwrap_or_default();
    let proof: Vec<usize> = texts("SELECT reason FROM proof ORDER BY link, step")?.iter().map(reason).collect();
    let unclear: Vec<usize> = texts("SELECT reason FROM unresolved ORDER BY id")?.iter().map(reason).collect();
    let maybe = db
        .prepare("SELECT unresolved, symbol FROM unresolved_target ORDER BY 1, 2")?
        .query_map([], |r| Ok([r.get(0)?, r.get(1)?]))?
        .collect::<rusqlite::Result<Vec<[i64; 2]>>>()?;
    let aliases = db
        .prepare("SELECT symbol, name FROM alias ORDER BY 1, 2")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    // What each file was read as, as `Python` or `Docker Compose`: a short list, and a number for each file
    let file_kinds = texts("SELECT DISTINCT kind FROM file ORDER BY 1")?;
    let file_kind: Vec<usize> =
        texts("SELECT kind FROM file ORDER BY id")?.iter().map(|k| file_kinds.binary_search(k).unwrap_or_default()).collect();
    let mut questions = Vec::new();
    let mut read = db.prepare(
        "SELECT q.id, q.repository, q.name, (SELECT COUNT(*) FROM question_use u WHERE u.question = q.id)
         FROM question q ORDER BY q.id",
    )?;
    let rows = read.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    for row in rows {
        let (id, repo, name, uses): (i64, i64, String, i64) = row?;
        let choices = texts(&format!("SELECT answer FROM question_choice WHERE question = {id} ORDER BY rowid"))?;
        questions.push(json!({ "repo": repo, "name": name, "uses": uses, "choices": choices }));
    }
    Ok(json!({
        "repos": texts("SELECT name FROM repository ORDER BY id")?,
        "files": {
            "repo": numbers("SELECT repository FROM file ORDER BY id")?,
            "path": texts("SELECT path FROM file ORDER BY id")?,
            "test": numbers("SELECT is_test FROM file ORDER BY id")?,
            "kind": file_kind,
        },
        "fileKinds": file_kinds,
        "aliases": aliases,
        "symbols": {
            "file": numbers("SELECT file FROM symbol ORDER BY id")?,
            "name": texts("SELECT name FROM symbol ORDER BY id")?,
            "kind": texts("SELECT kind FROM symbol ORDER BY id")?,
            "line": numbers("SELECT line FROM symbol ORDER BY id")?,
            "parent": numbers("SELECT IFNULL(parent, -1) FROM symbol ORDER BY id")?,
            "test": numbers("SELECT symbol FROM test_symbol ORDER BY symbol")?,
        },
        "links": {
            "from": numbers("SELECT from_symbol FROM link ORDER BY id")?,
            "to": numbers("SELECT to_symbol FROM link ORDER BY id")?,
            "kind": texts("SELECT kind FROM link ORDER BY id")?,
            "line": numbers("SELECT line FROM link ORDER BY id")?,
            "likely": numbers("SELECT sureness = 'likely' FROM link ORDER BY id")?,
            "steps": numbers("SELECT (SELECT COUNT(*) FROM proof p WHERE p.link = l.id) FROM link l ORDER BY l.id")?,
        },
        "proof": {
            "file": numbers("SELECT file FROM proof ORDER BY link, step")?,
            "line": numbers("SELECT line FROM proof ORDER BY link, step")?,
            "reason": proof,
        },
        "unclear": {
            "from": numbers("SELECT from_symbol FROM unresolved ORDER BY id")?,
            "line": numbers("SELECT line FROM unresolved ORDER BY id")?,
            "name": texts("SELECT name FROM unresolved ORDER BY id")?,
            "reason": unclear,
        },
        "reasons": reasons,
        "maybe": maybe,
        "questions": questions,
        "architecture": architecture(db)?,
    }))
}

/// Whether a file is a page that CodeMozo made, of this version or an older one
pub fn is_page(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.contains("<title>CodeMozo</title>") && text.contains("id=\"data\">"))
}

/// Bytes as text, as the browser's `atob` reads it
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three.iter().fold(0u32, |all, b| all << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { char::from(LETTERS[(all >> (18 - 6 * i)) as usize & 63]) } else { '=' });
        }
    }
    out
}

/// The page, with the style, the code and the map inside it
pub fn page(db: &Connection) -> Result<String> {
    // As text, the map of a large project is hundreds of megabytes. Base64 also holds nothing that
    // could end the script that the data is in, whatever the names in the map are.
    let data = base64(&miniz_oxide::deflate::compress_to_vec_zlib(&serde_json::to_vec(&data(db)?)?, 6));
    let mut page = String::with_capacity(data.len() + 100_000);
    let mut rest = PAGE;
    for (mark, text) in [
        ("{{style}}", STYLE),
        ("{{architecture-style}}", ARCHITECTURE_STYLE),
        ("{{data}}", &*data),
        ("{{unpack}}", UNPACK),
        ("{{graph}}", GRAPH),
        ("{{architecture}}", ARCHITECTURE),
        ("{{script}}", SCRIPT),
    ] {
        let Some((before, after)) = rest.split_once(mark) else { continue };
        page.push_str(before);
        page.push_str(text);
        rest = after;
    }
    page.push_str(rest);
    Ok(page)
}
