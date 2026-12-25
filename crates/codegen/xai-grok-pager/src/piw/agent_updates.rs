//! Carries the agents a workflow step started (`agent-session` updates) into the mirrored run folder.
//!
//! The server's run view holds only the newest page of a run's updates, so what was seen before is kept in the
//! file and a newer update replaces only the one with the same attempt and key. A finished step keeps its agents.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::client::{PiwClient, RunView};
use crate::acpx::step_agents::AGENTS_FILE;

const UPDATE_TYPE: &str = "agent-session";
const PAGE_SCHEMA: &str = "pi-workflows.run-page.v1";
const PAGE_TIMEOUT: Duration = Duration::from_secs(3);
/// A run keeps at most 1,024 current updates, so this many pages is more than any run has.
const MAX_PAGES: usize = 64;

type TextOf<'a> = &'a dyn Fn(&Value, Option<&str>) -> Option<String>;

/// The agent updates in a run view. Live patches replace `state.updates`, so that list is the current one.
fn updates_of(view: &Value) -> &[Value] {
    view.pointer("/state/updates")
        .or_else(|| view.get("updates"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Merge the view's agent updates into the run folder. Ok(true) when the file changed.
pub(super) fn carry(run_dir: &Path, view: &Value, text_of: TextOf<'_>) -> io::Result<bool> {
    merge(run_dir, updates_of(view), text_of)
}

fn merge(run_dir: &Path, updates: &[Value], text_of: TextOf<'_>) -> io::Result<bool> {
    let fresh: Vec<Value> = updates.iter().filter_map(|update| record(update, text_of)).collect();
    if fresh.is_empty() {
        return Ok(false);
    }
    let path = run_dir.join(AGENTS_FILE);
    let known = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let mut by_key: BTreeMap<(String, String), Value> = BTreeMap::new();
    for entry in known.into_iter().chain(fresh) {
        let id = (text(&entry, "attemptId"), text(&entry, "key"));
        let newer = by_key.get(&id).is_none_or(|old| seq(&entry) >= seq(old));
        if newer {
            by_key.insert(id, entry);
        }
    }
    let entries: Vec<Value> = by_key.into_values().collect();
    let bytes = serde_json::to_vec_pretty(&Value::Array(entries)).map_err(io::Error::other)?;
    super::mirror::write_file_if_changed(&path, &bytes)
}

/// One update as the run folder keeps it. None for other updates, and while its data is still being fetched.
fn record(update: &Value, text_of: TextOf<'_>) -> Option<Value> {
    if update.get("type").and_then(Value::as_str) != Some(UPDATE_TYPE) {
        return None;
    }
    let data = super::mirror::resolve_output_value(update.get("data")?, text_of);
    if !data.is_object() {
        return None;
    }
    let field = |name: &str| data.get(name).cloned().unwrap_or(Value::Null);
    Some(json!({
        "nodeId": text(update, "nodeId"),
        "attemptId": text(update, "attemptId"),
        "key": text(update, "key"),
        "seq": seq(update),
        "at": text(update, "at"),
        "label": field("label"),
        "source": field("source"),
        "sessionId": field("sessionId"),
        "cwd": field("cwd"),
        "transcript": field("transcript"),
        "status": field("status"),
        "line": field("line"),
    }))
}

fn text(value: &Value, name: &str) -> String {
    value.get(name).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn seq(value: &Value) -> u64 {
    value.get("seq").and_then(Value::as_u64).unwrap_or(0)
}

/// Read the updates that are older than the view's page, for a run first opened after they left it.
/// Waits for the server, so only the mirror thread calls it. True when every older page was read.
pub(super) fn read_older(client: &PiwClient, run_id: &str, view: &RunView, run_dir: &Path, text_of: TextOf<'_>) -> bool {
    let first_shown = view.view.get("updateStart").and_then(Value::as_u64).unwrap_or(0);
    let mut cursor = 0;
    for _ in 0..MAX_PAGES {
        if cursor >= first_shown {
            return true;
        }
        let payload = json!({ "kind": "updates", "cursor": cursor });
        let Ok(response) = client.call("view.page", Some(run_id), None, payload, PAGE_TIMEOUT) else {
            return false;
        };
        let Some(page) = response
            .receipt
            .as_ref()
            .filter(|page| response.ok() && page.get("schema").and_then(Value::as_str) == Some(PAGE_SCHEMA))
        else {
            return false;
        };
        let items = page.get("items").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let start = page.get("start").and_then(Value::as_u64).unwrap_or(cursor);
        let next = start + items.len() as u64;
        if next <= cursor || merge(run_dir, items, text_of).is_err() {
            return false;
        }
        cursor = next;
    }
    false
}
