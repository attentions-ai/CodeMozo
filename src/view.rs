//! Writes the whole map into one web page that works offline.
//!
//! The page holds names, places and reasons, like the map itself. It never holds source code.

use anyhow::Result;
use rusqlite::{Connection, Row, types::FromSql};
use serde_json::{Value, json};

const PAGE: &str = include_str!("view/page.html");
const STYLE: &str = include_str!("view/page.css");
const GRAPH: &str = include_str!("view/graph.js");
const SCRIPT: &str = include_str!("view/page.js");

/// The part of the page that answers questions, for the test that compares it with `codemozo breaks`
pub fn graph_script() -> &'static str {
    GRAPH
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
    }))
}

/// The page, with the style, the code and the map inside it
pub fn page(db: &Connection) -> Result<String> {
    // A name can hold any text, so nothing in the data may end the script that it is in.
    let data = serde_json::to_string(&data(db)?)?.replace('<', "\\u003c");
    let mut page = String::with_capacity(data.len() + 100_000);
    let mut rest = PAGE;
    for (mark, text) in [("{{style}}", STYLE), ("{{data}}", &*data), ("{{graph}}", GRAPH), ("{{script}}", SCRIPT)] {
        let Some((before, after)) = rest.split_once(mark) else { continue };
        page.push_str(before);
        page.push_str(text);
        rest = after;
    }
    page.push_str(rest);
    Ok(page)
}
