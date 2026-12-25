//! The Response tab of a step that kept no response text of its own. An agent step's reply is
//! in its session's event log, between the step's first and last event.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use super::{InspectorState, TabKind};

/// How deep an event is searched for the agent's text.
const MAX_DEPTH: usize = 6;

impl InspectorState {
    /// Fill an empty Response tab with what the agent said in events `start_seq..=end_seq` of
    /// the log at `events`. A tab that has text keeps it.
    pub fn fill_response_from(&mut self, events: &Path, start_seq: u64, end_seq: u64) {
        let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.kind == TabKind::Response && tab.is_empty_artifact)
        else {
            return;
        };
        if let Some(text) = response_text(events, start_seq, end_seq) {
            tab.text = text;
            tab.is_empty_artifact = false;
        }
    }
}

/// The agent's text in the events numbered `start..=end`. An event's number is its `seq`
/// field, else its line in the file counted from 1. An `end` below `start` means to the end.
fn response_text(events: &Path, start: u64, end: u64) -> Option<String> {
    let file = File::open(events).ok()?;
    let mut reply = Reply::default();
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let Ok(line) = line else {
            break;
        };
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let seq = event.get("seq").and_then(Value::as_u64).unwrap_or(index as u64 + 1);
        if seq < start || (end >= start && end > 0 && seq > end) {
            continue;
        }
        reply.read(&event, 0);
    }
    reply.text()
}

#[derive(Default)]
struct Reply {
    /// Streamed pieces, joined as they came.
    chunks: String,
    /// Whole assistant messages, for a log that has no streamed pieces.
    messages: Vec<String>,
    /// Something other than text came since the last piece, so the next one starts a paragraph.
    broken: bool,
}

impl Reply {
    fn read(&mut self, value: &Value, depth: usize) {
        let Some(object) = value.as_object() else {
            return;
        };
        if let Some(update) = object.get("sessionUpdate").and_then(Value::as_str) {
            if update == "agent_message_chunk" {
                if let Some(text) = content_text(object.get("content")) {
                    if self.broken && !self.chunks.is_empty() && !self.chunks.ends_with("\n\n") {
                        self.chunks.push_str("\n\n");
                    }
                    self.broken = false;
                    self.chunks.push_str(&text);
                }
            } else {
                self.broken = true;
            }
            return;
        }
        if object.get("role").and_then(Value::as_str) == Some("assistant")
            && let Some(text) = content_text(object.get("content"))
        {
            if !text.trim().is_empty() {
                self.messages.push(text.trim().to_string());
            }
            return;
        }
        if depth < MAX_DEPTH {
            for child in object.values().filter(|child| child.is_object()) {
                self.read(child, depth + 1);
            }
        }
    }

    fn text(self) -> Option<String> {
        let chunks = self.chunks.trim();
        if !chunks.is_empty() {
            return Some(chunks.to_string());
        }
        (!self.messages.is_empty()).then(|| self.messages.join("\n\n"))
    }
}

/// The text of a content value: a string, a `{text}` block, or a list of such blocks.
fn content_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(text) => Some(text.clone()),
        Value::Object(block) => block.get("text").and_then(Value::as_str).map(str::to_string),
        Value::Array(blocks) => {
            let text: String = blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect();
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chunk(text: &str) -> String {
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text}
            }}
        })
        .to_string()
    }

    fn write(lines: &[String]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.ndjson");
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        (dir, path)
    }

    #[test]
    fn streamed_pieces_inside_the_steps_events_are_joined() {
        let (_dir, path) = write(&[
            chunk("an earlier step"),
            chunk("Looked at "),
            chunk("the file."),
            chunk("a later step"),
        ]);
        assert_eq!(response_text(&path, 2, 3).as_deref(), Some("Looked at the file."));
        // No end recorded: to the end of the log.
        assert_eq!(
            response_text(&path, 3, 0).as_deref(),
            Some("the file.a later step")
        );
    }

    #[test]
    fn a_tool_call_between_pieces_starts_a_new_paragraph() {
        let tool = json!({"params": {"update": {"sessionUpdate": "tool_call", "title": "Read"}}})
            .to_string();
        let (_dir, path) = write(&[chunk("First."), tool, chunk("Second.")]);
        assert_eq!(response_text(&path, 1, 3).as_deref(), Some("First.\n\nSecond."));
    }

    #[test]
    fn whole_assistant_messages_are_read_when_nothing_was_streamed() {
        let user = json!({"seq": 7, "message": {"role": "user", "content": "do it"}}).to_string();
        let reply = json!({
            "seq": 8,
            "type": "assistant",
            "message": {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "hm"},
                {"type": "text", "text": "Done."}
            ]}
        })
        .to_string();
        let (_dir, path) = write(&[user, reply]);
        assert_eq!(response_text(&path, 7, 8).as_deref(), Some("Done."));
        assert_eq!(response_text(&path, 1, 6), None);
    }

    #[test]
    fn a_missing_log_gives_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(response_text(&dir.path().join("none.ndjson"), 0, 0), None);
    }
}
