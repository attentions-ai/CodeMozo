//! The guard: what an assistant reads by itself reaches its model without what looks like a password.
//! The events have the shapes that Claude Code 2.1.358 sends. All values are invented.

use codemozo::guard::guard;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const NOTE: &str = "CodeMozo hid 1 value that looks like a password or a key. The file still has it. Do not write [hidden] into a file.";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn new(test: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("codemozo-guard-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn put(&self, file: &str, text: &str) -> PathBuf {
        let path = self.0.join(file);
        std::fs::write(&path, text).unwrap();
        path
    }
}

fn answer(event: Value) -> Option<Value> {
    let out = guard(&event.to_string())?;
    assert!(!out.contains("harbor"), "{out}");
    Some(serde_json::from_str(&out).unwrap())
}

fn after(tool: &str, input: Value, response: Value) -> Value {
    json!({ "hook_event_name": "PostToolUse", "tool_name": tool, "tool_input": input, "tool_response": response })
}

/// The new result and the note
fn result(event: Value) -> (Value, String) {
    let out = answer(event).expect("something is hidden");
    let of = &out["hookSpecificOutput"];
    assert_eq!(of["hookEventName"], "PostToolUse");
    (of["updatedToolOutput"].clone(), of["additionalContext"].as_str().unwrap().to_string())
}

fn read(path: &Path, content: &str, start: usize) -> Value {
    let file = json!({ "filePath": path, "content": content, "numLines": content.lines().count(), "startLine": start, "totalLines": 99 });
    after("Read", json!({ "file_path": path }), json!({ "type": "text", "file": file }))
}

fn key() -> String {
    [concat!("-----BEGIN PRIVATE", " KEY-----"), "harborAAA1harborAAA1", "harborBBB2harborBBB2", concat!("-----END PRIVATE", " KEY-----"), "x = 1\n"].join("\n")
}

#[test]
fn a_read() {
    let folder = Folder::new("read");
    let text = "API_KEY = \"harbor-4472\"\n\ndef pay(ship):\n    return ship\n";
    let event = read(&folder.put("pay.py", text), text, 1);
    let mut want = event["tool_response"].clone();
    want["file"]["content"] = json!(text.replace("harbor-4472", "[hidden]"));
    assert_eq!(result(event), (want, NOTE.to_string()));
}

#[test]
fn a_read_of_a_file_of_settings() {
    let folder = Folder::new("env");
    let text = "DB_PASSWORD=harbor-5501\nDB_TOKEN=harbor-5502\n";
    let (new, note) = result(read(&folder.put(".env", text), text, 1));
    assert_eq!(new["file"]["content"], "DB_PASSWORD=[hidden]\nDB_TOKEN=[hidden]\n");
    assert!(note.starts_with("CodeMozo hid 2 values that look like passwords or keys. The files still have them."), "{note}");
}

/// The start of the key is above the part that is read.
#[test]
fn a_read_of_a_part() {
    let folder = Folder::new("part");
    let path = folder.put("k.pem", &key());
    let (new, _) = result(read(&path, "harborBBB2harborBBB2\n", 3));
    assert_eq!(new["file"]["content"].as_str().unwrap().lines().count(), 1);
    // The last line of a part can come without its end.
    result(read(&path, "harborAAA1harborAAA1\nharborBBB2harborBBB2", 2));
    assert_eq!(answer(read(&path, "x = 1\n", 5)), None);
    // Claude Code gives the lines of a file of Windows without their `\r`.
    let path = folder.put("w.pem", &key().replace('\n', "\r\n"));
    result(read(&path, "harborBBB2harborBBB2\n", 3));
}

#[test]
fn a_file_that_changed_since() {
    let folder = Folder::new("changed");
    let path = folder.put("pay.py", "x = 1\n");
    let (new, _) = result(read(&path, "API_KEY = \"harbor-4472\"\n", 1));
    assert_eq!(new["file"]["content"], "API_KEY = \"[hidden]\"\n");
    result(read(&folder.0.join("gone.py"), "API_KEY = \"harbor-4472\"\n", 1));
}

#[test]
fn a_command() {
    let response = json!({ "stdout": "DB_PASSWORD=harbor-5501", "stderr": "TOKEN = \"harbor-6601\"", "interrupted": false, "isImage": false });
    let mut want = response.clone();
    want["stdout"] = json!("DB_PASSWORD=[hidden]");
    want["stderr"] = json!("TOKEN = \"[hidden]\"");
    let (new, note) = result(after("Bash", json!({ "command": "cat .env" }), response));
    assert_eq!(new, want);
    assert!(note.starts_with("CodeMozo hid 2 values"), "{note}");
}

#[test]
fn a_search() {
    let response = json!({ "mode": "content", "numFiles": 0, "filenames": [], "content": ".env:1:db_password=harbor-5501\npay.py:1:API_KEY = \"harbor-4472\"", "numLines": 2 });
    let (new, _) = result(after("Grep", json!({ "pattern": "harbor" }), response));
    assert_eq!(new["content"], ".env:1:db_password=[hidden]\npay.py:1:API_KEY = \"[hidden]\"");
    // A search in one file does not name it in its lines.
    let one = |path: &str, line: &str| after("Grep", json!({ "pattern": "a", "path": path }), json!({ "mode": "content", "content": line }));
    assert_eq!(result(one("/x/conf/a.yml", "2:  password: harbor4472")).0["content"], "2:  password: [hidden]");
    assert_eq!(answer(one("/x/a.py", "2:  password = form.password1")), None);
}

#[test]
fn another_server() {
    let response = json!([{ "type": "text", "text": "password: \"harbor-4472\"" }, { "type": "image", "data": "password=\"aGk12345=\"" }]);
    let (new, _) = result(after("mcp__files__read", json!({}), response));
    assert_eq!(new, json!([{ "type": "text", "text": "password: \"[hidden]\"" }, { "type": "image", "data": "password=\"aGk12345=\"" }]));
}

#[test]
fn a_notebook() {
    let cells = |value: &str| json!([{ "cellType": "code", "source": format!("API_KEY = \"{value}\""), "outputs": [{ "text": format!("DB_PASSWORD={value}") }] }]);
    let event = after("Read", json!({}), json!({ "type": "notebook", "file": { "filePath": "/x/a.ipynb", "cells": cells("harbor-4472") } }));
    assert_eq!(result(event).0["file"]["cells"], cells("[hidden]"));
}

#[test]
fn what_is_left_alone() {
    let secret = json!({ "stdout": "DB_PASSWORD=harbor-5501", "stderr": "", "isImage": true });
    assert_eq!(answer(after("Bash", json!({ "command": "cat .env" }), secret)), None, "a picture");
    assert_eq!(answer(after("mcp__codemozo__context", json!({}), json!([{ "type": "text", "text": "password: \"harbor-4472\"" }]))), None, "CodeMozo's own answer");
    assert_eq!(answer(after("Bash", json!({ "command": "ls" }), json!({ "stdout": "pay.py", "stderr": "" }))), None, "nothing to hide");
    assert_eq!(answer(after("Read", json!({}), json!({ "type": "image", "file": { "base64": "aGk=" } }))), None);
    assert_eq!(answer(json!({ "hook_event_name": "SessionStart" })), None);
    assert_eq!(guard("no json"), None);
    assert_eq!(guard(""), None);
}

/// Codex takes no new result. It gives its model the reason instead of the result.
#[test]
fn codex_gets_the_text_as_the_reason() {
    let mut event = after("Bash", json!({ "command": "cat .env" }), json!("A=1\nDB_PASSWORD=harbor-5501\n"));
    event["turn_id"] = json!("t1");
    assert_eq!(answer(event), Some(json!({ "decision": "block", "reason": format!("A=1\nDB_PASSWORD=[hidden]\n\n{NOTE} The tool itself ran.") })));
}

/// A server of the user's answers in parts. The model gets their text, and no JSON around it.
#[test]
fn codex_gets_the_text_of_a_server() {
    let parts = json!({ "content": [{ "type": "text", "text": "A=1" }, { "type": "text", "text": "DB_PASSWORD=harbor-5501" }], "isError": false });
    let mut event = after("mcp__files__read", json!({ "path": ".env" }), parts);
    event["turn_id"] = json!("t1");
    let reason = answer(event).unwrap()["reason"].as_str().unwrap().to_string();
    assert!(reason.starts_with("A=1\nDB_PASSWORD=[hidden]\n\n"), "{reason}");
}

/// An older Claude Code does not take the new result, so nobody may think that something is hidden.
#[test]
fn an_older_program_is_told_so() {
    let folder = Folder::new("older");
    let event = |version: &str| {
        let record = folder.put("s.jsonl", &format!("{{\"type\":\"x\"}}\n{{\"version\":\"{version}\",\"type\":\"user\"}}\n"));
        let mut event = after("Bash", json!({ "command": "cat .env" }), json!({ "stdout": "DB_PASSWORD=harbor-5501", "stderr": "" }));
        event["transcript_path"] = json!(record);
        event
    };
    let told = "CodeMozo's guard hides nothing in Claude Code 2.1.63. It needs 2.1.299 or newer.";
    assert_eq!(answer(event("2.1.63")), Some(json!({ "systemMessage": told })));
    result(event("2.1.299"));
    result(event("3.0.0"));
}

// ---------- before a write ----------

fn before(tool: &str, input: Value) -> Option<Value> {
    answer(json!({ "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input }))
}

fn stopped(answer: Option<Value>) {
    let of = &answer.expect("it is stopped")["hookSpecificOutput"];
    assert_eq!((&of["hookEventName"], &of["permissionDecision"]), (&json!("PreToolUse"), &json!("deny")));
    assert_eq!(
        of["permissionDecisionReason"],
        "This would put [hidden] in the place of a value. Edit the other lines only, or ask the user to change this one."
    );
}

#[test]
fn a_write_that_would_lose_a_password_is_stopped() {
    let folder = Folder::new("write");
    let path = folder.put("pay.py", "API_KEY = \"harbor-4472\"\n");
    stopped(before("Write", json!({ "file_path": path, "content": "API_KEY = \"[hidden]\"\nx = 1\n" })));
    stopped(before("Edit", json!({ "file_path": path, "old_string": "x = 1", "new_string": "API_KEY = \"[hidden]\"" })));
    let edits = json!([{ "old_string": "a", "new_string": "b" }, { "old_string": "x = 1", "new_string": "[hidden]" }]);
    stopped(before("MultiEdit", json!({ "file_path": path, "edits": edits })));
    stopped(before("apply_patch", json!({ "command": "*** Begin Patch\n*** Update File: pay.py\n@@\n-x = 1\n+API_KEY = \"[hidden]\"\n*** End Patch" })));
}

/// It is not the number that counts: a file can have the word itself.
#[test]
fn a_file_that_has_the_word_itself() {
    let folder = Folder::new("word");
    let text = "HIDDEN = \"[hidden]\"\nAPI_KEY = \"harbor-4472\"\n";
    let path = folder.put("pay.py", text);
    stopped(before("Write", json!({ "file_path": path, "content": "API_KEY = \"[hidden]\"\n" })));
    stopped(before("Edit", json!({ "file_path": path, "old_string": "HIDDEN = \"[hidden]\"", "new_string": "API_KEY = \"[hidden]\"" })));
    assert_eq!(before("Edit", json!({ "file_path": path, "old_string": "x", "new_string": "HIDDEN = \"[hidden]\"\ny = 1" })), None);
    let key = folder.put("k.pem", &key());
    stopped(before("Write", json!({ "file_path": key, "content": concat!("-----BEGIN PRIVATE", " KEY-----\n[hidden]\n") })));
    let book = json!({ "notebook_path": folder.0.join("a.ipynb"), "new_source": "API_KEY = \"[hidden]\"" });
    stopped(before("NotebookEdit", book));
}

/// The guard never says "allow": that is for the user and for the program's own rules.
#[test]
fn every_other_write_gets_no_answer() {
    let folder = Folder::new("other");
    let path = folder.put("test.py", "assert out == \"[hidden]\"\n");
    assert_eq!(before("Write", json!({ "file_path": path, "content": "assert out == \"[hidden]\"  # so\n" })), None);
    assert_eq!(before("Edit", json!({ "file_path": path, "old_string": "\"[hidden]\"", "new_string": "'[hidden]'" })), None);
    assert_eq!(before("Write", json!({ "file_path": folder.0.join("new.py"), "content": "x = 1\n" })), None);
    assert_eq!(before("apply_patch", json!({ "command": "@@\n-a [hidden]\n+b [hidden]\n" })), None);
    assert_eq!(before("Bash", json!({ "command": "echo [hidden]" })), None);
    // A text about the guard
    assert_eq!(before("Write", json!({ "file_path": folder.0.join("new.md"), "content": "The answer shows [hidden] there.\n" })), None);
    assert_eq!(before("Edit", json!({ "file_path": path, "old_string": "a", "new_string": "It says `[hidden]`, and no more." })), None);
}
