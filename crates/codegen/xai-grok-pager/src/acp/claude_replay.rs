//! How long a Claude subagent ran, read from its own transcript.
//!
//! A saved chat is played back within a moment, so the clock says nothing about the subagents in it.

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use super::claude_feed::ts_of;

/// Milliseconds between the first and the last line of a subagent's transcript. `session_id` is the chat it belongs to.
pub(crate) fn subagent_duration_ms(session_id: &str, child_id: &str) -> Option<u64> {
    let is_name = |id: &str| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    };
    if !is_name(session_id) || !is_name(child_id) {
        return None;
    }
    let projects = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| xai_dirs::home_dir().map(|home| home.join(".claude")))?
        .join("projects");
    let transcript = fs::read_dir(projects)
        .ok()?
        .flatten()
        .map(|project| {
            project
                .path()
                .join(session_id)
                .join("subagents")
                .join(format!("agent-{child_id}.jsonl"))
        })
        .find(|path| path.is_file())?;
    let text = fs::read_to_string(transcript).ok()?;
    let time = |line: &str| ts_of(&serde_json::from_str::<Value>(line).ok()?);
    let first = text.lines().find_map(time)?;
    let last = text.lines().rev().find_map(time)?;
    u64::try_from(last - first).ok()
}
