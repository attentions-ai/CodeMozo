//! Keeps what looks like a password out of what an assistant reads by itself. A hook of Claude Code
//! or Codex gives it the result of a tool before the model sees it, and it gives the result back
//! with the values hidden. It needs no map, and it runs only where the user put it in.
//!
//! It never stops a tool that reads, and when anything goes wrong it says nothing. It stops one
//! thing: a write that would put `[hidden]` in the place of a value.

use crate::secrets::{HIDDEN, find, hide, hide_count, hide_output, settings};
use serde_json::{Value, json};
use std::io::Read;

/// The first Claude Code that the guard counts on, for the result and for files named with `@`
pub const CLAUDE_FROM: [u32; 3] = [2, 1, 299];

const LOST: &str = "This would put [hidden] in the place of a value. Edit the other lines only, or ask the user to change \
                    this one.";

/// The answer to one hook event, as the JSON that the hook prints
pub fn guard(event: &str) -> Option<String> {
    let event: Value = serde_json::from_str(event).ok()?;
    let answer = match event.get("hook_event_name")?.as_str()? {
        "PostToolUse" => after(&event),
        "PreToolUse" => before(&event),
        _ => None,
    }?;
    Some(answer.to_string())
}

fn after(event: &Value) -> Option<Value> {
    let tool = event.get("tool_name")?.as_str()?;
    let mut result = event.get("tool_response")?.clone();
    let command = event.pointer("/tool_input/command").and_then(Value::as_str).unwrap_or_default();
    let count = match tool {
        "Read" => of_read(&mut result)?,
        // A search in one file does not name it in its lines.
        "Grep" => {
            let named = ["path", "glob"].map(|n| event.pointer(&format!("/tool_input/{n}")).and_then(Value::as_str).unwrap_or_default());
            of_texts(&mut result, &format!("grep -n {}", named.join(" ")))
        }
        // CodeMozo's own answers follow the choice of the map.
        _ if tool.starts_with("mcp__codemozo__") => 0,
        _ if result.get("isImage") == Some(&json!(true)) => 0,
        _ => of_texts(&mut result, command),
    };
    if count == 0 {
        return None;
    }
    let note = match count {
        1 => format!("CodeMozo hid 1 value that looks like a password or a key. The file still has it. Do not write {HIDDEN} into a file."),
        n => format!("CodeMozo hid {n} values that look like passwords or keys. The files still have them. Do not write {HIDDEN} into a file."),
    };
    if event.get("turn_id").is_some() {
        // Codex gives its model the reason in the place of the result.
        // It can look like the error of a script, so the note says that the tool ran.
        let parts = result.get("content").and_then(Value::as_array).into_iter().flatten();
        let parts: Vec<&str> = parts.filter_map(|p| p.get("text")?.as_str()).collect();
        let text = match result.as_str() {
            Some(text) => text.to_string(),
            None if !parts.is_empty() => parts.join("\n"),
            None => result.to_string(),
        };
        return Some(json!({ "decision": "block", "reason": format!("{}\n\n{note} The tool itself ran.", text.trim_end()) }));
    }
    if let Some(older) = older(event) {
        let from = CLAUDE_FROM.map(|n| n.to_string()).join(".");
        return Some(json!({ "systemMessage": format!("CodeMozo's guard hides nothing in Claude Code {older}. It needs {from} or newer.") }));
    }
    Some(json!({ "hookSpecificOutput": { "hookEventName": "PostToolUse", "updatedToolOutput": result, "additionalContext": note } }))
}

/// Hides in what a file read gave, and says how many values
fn of_read(result: &mut Value) -> Option<usize> {
    // A notebook comes in cells.
    if let Some(cells) = result.pointer_mut("/file/cells") {
        return Some(of_texts(cells, ""));
    }
    let path = result.pointer("/file/filePath")?.as_str()?.to_string();
    let first = result.pointer("/file/startLine").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let content = result.pointer_mut("/file/content")?;
    let text = content.as_str()?;
    let (hidden, count) = in_its_file(&path, text, first).unwrap_or_else(|| hide_count(text, settings(&path)));
    *content = json!(hidden);
    Some(count)
}

/// Hides in a part of a file as the whole file says, for a private key that starts above the part.
/// None when the file no longer has these lines.
fn in_its_file(path: &str, part: &str, first: usize) -> Option<(String, usize)> {
    let whole = String::from_utf8_lossy(&std::fs::read(path).ok()?).replace("\r\n", "\n");
    let cut = |text: &str| -> String {
        let lines: String = text.split_inclusive('\n').skip(first - 1).take(part.split_inclusive('\n').count()).collect();
        // The part can come without the end of its last line.
        if part.ends_with('\n') { lines } else { lines.strip_suffix('\n').unwrap_or(&lines).to_string() }
    };
    if cut(&whole) != part {
        return None;
    }
    let hidden = cut(&hide_count(&whole, settings(path)).0);
    let count = (hidden != part).then(|| hide_count(part, settings(path)).1.max(1)).unwrap_or(0);
    Some((hidden, count))
}

/// Hides in every text of a result, whatever its shape, and says how many values
fn of_texts(result: &mut Value, command: &str) -> usize {
    match result {
        Value::String(text) => {
            let (hidden, count) = hide_output(text, command);
            *text = hidden;
            count
        }
        Value::Array(all) => all.iter_mut().map(|v| of_texts(v, command)).sum(),
        Value::Object(all) if all.get("type").is_some_and(|t| t == "image" || t == "audio") => 0,
        Value::Object(all) => all.values_mut().map(|v| of_texts(v, command)).sum(),
        _ => 0,
    }
}

/// The version of the Claude Code that sent the event, when it is too old. The record of the session says it.
fn older(event: &Value) -> Option<String> {
    let mut start = Vec::new();
    std::fs::File::open(event.get("transcript_path")?.as_str()?).ok()?.take(1 << 16).read_to_end(&mut start).ok()?;
    let start = String::from_utf8_lossy(&start);
    let version = start.split_once("\"version\":\"")?.1.split('"').next()?;
    is_older(version).then(|| version.to_string())
}

/// Whether a version as `2.1.63` is before [`CLAUDE_FROM`]
pub fn is_older(version: &str) -> bool {
    let numbers: Vec<u32> = version.split('.').map_while(|n| n.parse().ok()).collect();
    numbers.len() == 3 && numbers[..] < CLAUDE_FROM[..]
}

/// Stops a write that has [`HIDDEN`] where a value belongs
fn before(event: &Value) -> Option<Value> {
    let input = event.get("tool_input")?;
    let text = |of: &Value, name: &str| of.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut path = text(input, "file_path");
    let mut replaced = text(input, "old_string");
    let new = match event.get("tool_name")?.as_str()? {
        "Write" => text(input, "content"),
        "Edit" => text(input, "new_string"),
        "MultiEdit" => {
            let of = |name: &str| Some(input.get("edits")?.as_array()?.iter().map(|e| text(e, name)).collect::<Vec<_>>().join("\n"));
            replaced = of("old_string")?;
            of("new_string")?
        }
        "NotebookEdit" => text(input, "new_source"),
        "apply_patch" => {
            let patch = text(input, "command");
            let file = patch.lines().find_map(|l| l.strip_prefix("*** Update File: ")).unwrap_or_default();
            path = std::path::Path::new(&text(event, "cwd")).join(file).to_string_lossy().into_owned();
            let old: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix(['-', ' '])).map(str::trim).collect();
            patch.lines().filter_map(|l| l.strip_prefix('+')).filter(|l| !old.contains(&l.trim())).collect::<Vec<_>>().join("\n")
        }
        _ => return None,
    };
    if !new.contains(HIDDEN) {
        return None;
    }
    let old = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let shown = hide(&old, settings(&path));
    let has = |text: &str, line: &str| text.lines().any(|l| l.trim() == line);
    // With a value in its place, the line would have a password. The word alone can be there already.
    let alone = |line: &str| line.trim_matches(['"', '\'', ',', ';']) == HIDDEN && !replaced.contains(HIDDEN);
    let of_a_value = |line: &str| alone(line) || !find(&line.replace(HIDDEN, "harbor-44725x"), settings(&path)).is_empty();
    let loses = new.lines().map(str::trim).filter(|l| l.contains(HIDDEN)).any(|l| !has(&old, l) && (has(&shown, l) || of_a_value(l)));
    loses.then(|| json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": LOST } }))
}
