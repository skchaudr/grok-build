//! An acpx session event log (`events.ndjson` or `<id>.stream.ndjson`) turned into the events the pager's session handler consumes.

use std::fs;
use std::io;
use std::path::Path;

use agent_client_protocol as acp;
use chrono::DateTime;
use serde_json::{Map, Value, json};

use super::claude_feed::{Event, Fed, chunk};

/// `range` = inclusive `(start_seq, end_seq)` for a flow step; `None` = the whole file.
pub(crate) fn convert(
    events: &Path,
    range: Option<(u64, u64)>,
    session_id: &str,
) -> io::Result<Vec<Fed>> {
    let text = fs::read_to_string(events)?;
    Ok(convert_text(&text, range, session_id))
}

/// Convert raw NDJSON text from an acpx flow bundle `events.ndjson` or bare `<id>.stream.ndjson` into `Fed` events.
pub(crate) fn convert_text(
    text: &str,
    range: Option<(u64, u64)>,
    session_id: &str,
) -> Vec<Fed> {
    let mut state = Builder {
        sid: session_id,
        seq: 0,
        prompt_id: String::new(),
        out: Vec::new(),
    };
    let mut seen_seq = std::collections::HashSet::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };

        // Detect wrapped format (`{"seq":N,"at":"...","direction":"...","message":{...}}`) vs bare format.
        let (line_seq, ts_ms, msg) = if let Some(message) = val.get("message").filter(|m| m.is_object()) {
            let s = val
                .get("seq")
                .and_then(Value::as_u64)
                .unwrap_or((idx + 1) as u64);
            let ts = val
                .get("at")
                .and_then(Value::as_str)
                .and_then(parse_rfc3339_ms);
            (s, ts, message)
        } else {
            // Bare format: skip journal header lines.
            if val.get("schema").and_then(Value::as_str) == Some("acpx.session.journal.v1")
                || val.get("type").and_then(Value::as_str) == Some("segment")
            {
                continue;
            }
            ((idx + 1) as u64, None, &val)
        };

        if let Some((start, end)) = range
            && (line_seq < start || line_seq > end)
        {
            continue;
        }
        // A doubled mirror file repeats each wrapped line with the same seq: keep the first.
        if val.get("message").is_some_and(Value::is_object) && !seen_seq.insert(line_seq) {
            continue;
        }

        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            continue;
        };
        if method.starts_with('_') {
            continue;
        }

        match method {
            "session/prompt" => {
                if let Some(id_val) = msg.get("id") {
                    state.prompt_id = render_id(id_val);
                }
                if let Some(prompts) = msg
                    .get("params")
                    .and_then(|p| p.get("prompt"))
                    .and_then(Value::as_array)
                {
                    for block in prompts {
                        // Older pi-workflows mirror logs write prompt blocks as `{"text": ..}` with no type.
                        if block
                            .get("type")
                            .and_then(Value::as_str)
                            .is_none_or(|t| t == "text")
                            && let Some(t) = block.get("text").and_then(Value::as_str)
                        {
                            let meta = state.meta(ts_ms);
                            state.push(
                                Event::Acp(acp::SessionUpdate::UserMessageChunk(chunk(t))),
                                meta,
                            );
                        }
                    }
                }
            }
            "session/update" => {
                let Some(update_val) = msg.get("params").and_then(|p| pContent_update(p)) else {
                    continue;
                };
                let Ok(update) =
                    serde_json::from_value::<acp::SessionUpdate>(normalize_update(update_val))
                else {
                    continue;
                };
                if is_allowed_update(&update) {
                    let meta = state.meta(ts_ms);
                    state.push(Event::Acp(update), meta);
                }
            }
            _ => {}
        }
    }

    state.out
}

fn pContent_update(params: &Value) -> Option<&Value> {
    params.get("update")
}

/// Title acpx 0.22 stamps on every `tool_call_update` the agent sent without one; it is never a real name.
const ACPX_PLACEHOLDER_TITLE: &str = "tool call";

/// Bring a logged update back to the ACP shape the agent sent before acpx / grok's pi-workflows mirror reshaped it:
/// - a chunk `content` of `{"text": ..}` with no `"type"` (mirror) gets `"type": "text"`, else serde drops the chunk;
/// - the acpx placeholder title is removed from updates (so the real title survives the merge) and blanked on creates;
/// - a create with no `kind` but a `rawInput.command` is an execute call;
/// - a bare `rawOutput` string with no `content` (mirror) is also given as one ACP text content block, the shape
///   Claude's ACP sends, so Execute and other rows get their output.
fn normalize_update(update: &Value) -> Value {
    let mut update = update.clone();
    let Some(obj) = update.as_object_mut() else {
        return update;
    };
    if let Some(content) = obj.get_mut("content").and_then(Value::as_object_mut)
        && !content.contains_key("type")
        && content.get("text").is_some_and(Value::is_string)
    {
        content.insert("type".into(), json!("text"));
    }
    let kind = obj
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if kind != "tool_call" && kind != "tool_call_update" {
        return update;
    }
    let placeholder = obj
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(|t| t.trim() == ACPX_PLACEHOLDER_TITLE);
    if placeholder {
        if kind == "tool_call" {
            obj.insert("title".into(), json!(""));
        } else {
            obj.remove("title");
        }
    }
    if kind == "tool_call"
        && !obj.contains_key("kind")
        && obj
            .get("rawInput")
            .and_then(|r| r.get("command"))
            .and_then(Value::as_str)
            .is_some_and(|c| !c.trim().is_empty())
    {
        obj.insert("kind".into(), json!("execute"));
    }
    let has_content = obj
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|c| !c.is_empty());
    if !has_content
        && let Some(text) = obj
            .get("rawOutput")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    {
        obj.insert(
            "content".into(),
            json!([{"type": "content", "content": {"type": "text", "text": text}}]),
        );
    }
    update
}

fn is_allowed_update(update: &acp::SessionUpdate) -> bool {
    matches!(
        update,
        acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::ToolCall(_)
            | acp::SessionUpdate::ToolCallUpdate(_)
            | acp::SessionUpdate::Plan(_)
    )
}

fn render_id(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

struct Builder<'a> {
    sid: &'a str,
    seq: usize,
    prompt_id: String,
    out: Vec<Fed>,
}

impl Builder<'_> {
    fn meta(&mut self, ts: Option<i64>) -> Map<String, Value> {
        self.seq += 1;
        let mut m = Map::new();
        m.insert("isReplay".into(), json!(true));
        m.insert("eventId".into(), json!(format!("{}-{}", self.sid, self.seq)));
        if !self.prompt_id.is_empty() {
            m.insert("promptId".into(), json!(self.prompt_id));
        }
        if let Some(ts) = ts {
            m.insert("agentTimestampMs".into(), json!(ts));
        }
        m
    }

    fn push(&mut self, event: Event, meta: Map<String, Value>) {
        self.out.push(Fed { event, meta });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk_text(c: &acp::ContentChunk) -> Option<&str> {
        match &c.content {
            acp::ContentBlock::Text(t) => Some(t.text.as_str()),
            _ => None,
        }
    }

    #[test]
    fn prompt_emits_user_message_chunk_and_sets_prompt_id() {
        let input = r#"{"seq": 1, "at": "2026-11-18T19:12:15.658Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 2, "method": "session/prompt", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "prompt": [{"type": "text", "text": "A directory has 3 entries."}]}}}"#;
        let feds = convert_text(input, None, "sess-1");
        assert_eq!(feds.len(), 1);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::UserMessageChunk(c))
                if chunk_text(c) == Some("A directory has 3 entries.")
        ));
        assert_eq!(
            feds[0].meta.get("promptId").and_then(Value::as_str),
            Some("2")
        );
    }

    #[test]
    fn agent_message_and_thought_chunks_forwarded_in_order() {
        let input = concat!(
            r#"{"seq": 1, "at": "2026-11-18T19:12:16.100Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking..."}}}}}"#,
            "\n",
            r#"{"seq": 2, "at": "2026-11-18T19:12:16.438Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "{"}, "messageId": "msg_01"}}}}"#,
            "\n",
            r#"{"seq": 3, "at": "2026-11-18T19:12:16.500Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "\"route\":\"small\"}"}}}}}"#,
        );
        let feds = convert_text(input, None, "sess-2");
        assert_eq!(feds.len(), 3);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::AgentThoughtChunk(c)) if chunk_text(c) == Some("thinking...")
        ));
        assert!(matches!(
            &feds[1].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("{")
        ));
        assert!(matches!(
            &feds[2].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("\"route\":\"small\"}")
        ));
    }

    #[test]
    fn tool_call_and_tool_call_update_forwarded() {
        let input = concat!(
            r#"{"seq": 28, "at": "2026-11-18T19:12:20.421Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "update": {"_meta": {"claudeCode": {"toolName": "Bash"}}, "toolCallId": "toolu_018xNPGJzRNHztQxHUoXbWPq", "sessionUpdate": "tool_call", "rawInput": {}, "status": "pending", "title": "Terminal", "kind": "execute", "content": []}}}}"#,
            "\n",
            r#"{"seq": 34, "at": "2026-11-18T19:12:22.094Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "update": {"_meta": {"claudeCode": {"toolName": "Bash"}}, "toolCallId": "toolu_018xNPGJzRNHztQxHUoXbWPq", "sessionUpdate": "tool_call_update", "status": "completed", "rawOutput": "total 16", "content": [{"type": "content", "content": {"type": "text", "text": "```console\ntotal 16"}}]}}}}"#,
        );
        let feds = convert_text(input, None, "sess-3");
        assert_eq!(feds.len(), 2);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::ToolCall(tc)) if tc.title == "Terminal"
        ));
        assert!(matches!(
            &feds[1].event,
            Event::Acp(acp::SessionUpdate::ToolCallUpdate(tcu))
                if tcu.fields.status == Some(acp::ToolCallStatus::Completed)
        ));
    }

    /// Tool records from a pi-workflows mirror `events.ndjson` (shared with the acpx runs view tests).
    const MIRROR_TOOL_EVENTS: &str =
        include_str!("../views/acpx_modal/fixtures/claude_tool_calls.ndjson");

    #[test]
    fn mirror_message_chunk_without_type_is_forwarded() {
        // Real mirror line: the content has `text` but no `"type"`.
        let input = r#"{"seq":1707,"at":"2026-12-10T12:02:22.597Z","direction":"inbound","message":{"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Start with issue 1 (Esc) and 3 (dedupe)."}}}}}"#;
        let feds = convert_text(input, None, "s");
        assert_eq!(feds.len(), 1);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c))
                if chunk_text(c) == Some("Start with issue 1 (Esc) and 3 (dedupe).")
        ));
    }

    #[test]
    fn doubled_mirror_lines_are_replayed_once() {
        // Real session file of a run two groks mirrored at once: seqs 1-4 each written twice.
        let text = include_str!("../piw/fixtures/doubled_session_events.ndjson");
        let feds = convert_text(text, None, "s");
        let prompts = feds
            .iter()
            .filter(|f| matches!(f.event, Event::Acp(acp::SessionUpdate::UserMessageChunk(_))))
            .count();
        let messages = feds
            .iter()
            .filter(|f| matches!(f.event, Event::Acp(acp::SessionUpdate::AgentMessageChunk(_))))
            .count();
        assert_eq!((prompts, messages), (3, 3), "three steps: one prompt and one reply each");
    }

    #[test]
    fn placeholder_title_is_dropped_and_bare_raw_output_becomes_content() {
        let feds = convert_text(MIRROR_TOOL_EVENTS, Some((1701, 1703)), "s");
        assert_eq!(feds.len(), 3);
        let Event::Acp(acp::SessionUpdate::ToolCallUpdate(done)) = &feds[2].event else {
            panic!("expected the completing update");
        };
        assert_eq!(done.fields.title, None, "\"tool call\" must not reach the tracker");
        let text = match done.fields.content.as_deref() {
            Some([acp::ToolCallContent::Content(acp::Content {
                content: acp::ContentBlock::Text(t),
                ..
            })]) => t.text.clone(),
            other => panic!("expected one text block, got {other:?}"),
        };
        assert!(text.starts_with("(eval):1: no matches found"), "{text:?}");
        // The first update's real title (the command) is untouched.
        let Event::Acp(acp::SessionUpdate::ToolCallUpdate(first)) = &feds[1].event else {
            panic!("expected the first update");
        };
        assert!(first.fields.title.as_deref().unwrap().starts_with("git status --short"));
    }

    #[test]
    fn placeholder_create_with_a_command_becomes_an_execute_call() {
        let feds = convert_text(MIRROR_TOOL_EVENTS, Some((1642, 1642)), "s");
        let Event::Acp(acp::SessionUpdate::ToolCall(tc)) = &feds[0].event else {
            panic!("expected a create");
        };
        assert_eq!(tc.title, "");
        assert_eq!(tc.kind, acp::ToolKind::Execute);
    }

    #[test]
    fn non_transcript_session_updates_are_dropped() {
        let input = concat!(
            r#"{"seq": 2, "at": "2026-11-18T19:12:15.697Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "update": {"sessionUpdate": "available_commands_update", "availableCommands": [{"name": "deep-research", "description": "Deep research harness", "input": null}]}}}}"#,
            "\n",
            r#"{"seq": 4, "at": "2026-11-18T19:12:16.434Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "update": {"sessionUpdate": "usage_update", "used": 19398, "size": 200000}}}}"#,
            "\n",
            r#"{"seq": 16, "at": "2026-11-18T19:12:17.008Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "update": {"sessionUpdate": "session_info_update", "title": "Directory size classification", "updatedAt": "2026-11-18T19:12:16.999Z"}}}}"#,
            "\n",
            r#"{"seq": 17, "at": "2026-11-18T19:12:18.801Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": 1}}}"#,
            "\n",
            r#"{"seq": 19, "at": "2026-11-18T19:12:19.035Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 1, "method": "session/resume", "params": {"sessionId": "00000000-0000-4000-8000-000000000000", "cwd": "/tmp"}}}"#,
            "\n",
            r#"{"seq": 15, "at": "2026-11-18T19:12:17.002Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "id": 2, "result": {"stopReason": "end_turn"}}}"#,
        );
        let feds = convert_text(input, None, "sess-4");
        assert!(feds.is_empty());
    }

    #[test]
    fn underscore_methods_like_auth_status_update_are_dropped() {
        let input = concat!(
            r#"{"seq": 1, "at": "2026-11-18T19:12:15.000Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "_auth/status_update", "params": {"account": "secret@example.com"}}}"#,
            "\n",
            r#"{"seq": 2, "at": "2026-11-18T19:12:15.100Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "_custom/internal", "params": {}}}"#,
            "\n",
            r#"{"seq": 3, "at": "2026-11-18T19:12:15.200Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "visible"}}}}}"#,
        );
        let feds = convert_text(input, None, "sess-5");
        assert_eq!(feds.len(), 1);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("visible")
        ));
    }

    #[test]
    fn range_filters_inclusively_on_seq() {
        let input = concat!(
            r#"{"seq": 1, "at": "2026-11-18T19:12:15.000Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 1, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "first"}]}}}"#,
            "\n",
            r#"{"seq": 5, "at": "2026-11-18T19:12:16.000Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "second"}}}}}"#,
            "\n",
            r#"{"seq": 16, "at": "2026-11-18T19:12:17.000Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "third"}}}}}"#,
            "\n",
            r#"{"seq": 17, "at": "2026-11-18T19:12:18.000Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 2, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "fourth"}]}}}"#,
        );
        let feds = convert_text(input, Some((5, 16)), "sess-6");
        assert_eq!(feds.len(), 2);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("second")
        ));
        assert!(matches!(
            &feds[1].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("third")
        ));
    }

    #[test]
    fn bare_stream_format_skips_journal_header_and_uses_line_numbers_for_range() {
        let input = concat!(
            r#"{"schema":"acpx.session.journal.v1","type":"segment","segment":1}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":"req-9","method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"bare prompt"}]}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"bare reply"}}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"out of range"}}}}"#,
        );
        let all = convert_text(input, None, "bare-sid");
        assert_eq!(all.len(), 3);
        assert!(matches!(
            &all[0].event,
            Event::Acp(acp::SessionUpdate::UserMessageChunk(c)) if chunk_text(c) == Some("bare prompt")
        ));
        assert!(matches!(
            &all[1].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("bare reply")
        ));
        assert_eq!(
            all[1].meta.get("promptId").and_then(Value::as_str),
            Some("req-9")
        );
        assert!(all[0].meta.get("agentTimestampMs").is_none());

        // 1-based line numbers: line 2 is prompt, line 3 is first reply, line 4 is second reply.
        let ranged = convert_text(input, Some((2, 3)), "bare-sid");
        assert_eq!(ranged.len(), 2);
    }

    #[test]
    fn meta_contains_is_replay_unique_event_ids_prompt_id_and_timestamp() {
        let input = concat!(
            r#"{"seq": 1, "at": "2026-11-18T19:12:15.658Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 7, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "hello"}]}}}"#,
            "\n",
            r#"{"seq": 2, "at": "2026-11-18T19:12:16.438Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "world"}}}}}"#,
        );
        let feds = convert_text(input, None, "my-session");
        assert_eq!(feds.len(), 2);

        assert_eq!(feds[0].meta.get("isReplay"), Some(&json!(true)));
        assert_eq!(feds[1].meta.get("isReplay"), Some(&json!(true)));

        assert_eq!(feds[0].meta.get("eventId"), Some(&json!("my-session-1")));
        assert_eq!(feds[1].meta.get("eventId"), Some(&json!("my-session-2")));

        assert_eq!(feds[0].meta.get("promptId"), Some(&json!("7")));
        assert_eq!(feds[1].meta.get("promptId"), Some(&json!("7")));

        let ts0 = feds[0]
            .meta
            .get("agentTimestampMs")
            .and_then(Value::as_i64);
        let ts1 = feds[1]
            .meta
            .get("agentTimestampMs")
            .and_then(Value::as_i64);
        assert!(ts0.is_some());
        assert!(ts1.is_some());
        assert_eq!(ts1.unwrap_or(0) - ts0.unwrap_or(0), 780);
    }

    #[test]
    fn unparseable_and_blank_lines_in_the_middle_are_skipped() {
        let input = concat!(
            "\n",
            r#"{"seq": 1, "at": "2026-11-18T19:12:15.000Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 1, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "before"}]}}}"#,
            "\n",
            "   not valid json {{{",
            "\n",
            r#"{"seq": 2, "at": "2026-11-18T19:12:15.500Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "not_a_known_variant"}}}}"#,
            "\n",
            r#"{"seq": 3, "at": "2026-11-18T19:12:16.000Z", "direction": "inbound", "message": {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "after"}}}}}"#,
            "\n",
        );
        let feds = convert_text(input, None, "sess-9");
        assert_eq!(feds.len(), 2);
        assert!(matches!(
            &feds[0].event,
            Event::Acp(acp::SessionUpdate::UserMessageChunk(c)) if chunk_text(c) == Some("before")
        ));
        assert!(matches!(
            &feds[1].event,
            Event::Acp(acp::SessionUpdate::AgentMessageChunk(c)) if chunk_text(c) == Some("after")
        ));
    }

    #[test]
    fn convert_reads_from_file() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            let path = dir.path().join("events.ndjson");
            let content = r#"{"seq": 1, "at": "2026-11-18T19:12:15.658Z", "direction": "outbound", "message": {"jsonrpc": "2.0", "id": 1, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "from disk"}]}}}"#;
            assert!(fs::write(&path, content).is_ok());
            let res = convert(&path, None, "disk-sid");
            assert!(res.is_ok());
            if let Ok(feds) = res {
                assert_eq!(feds.len(), 1);
                assert!(matches!(
                    &feds[0].event,
                    Event::Acp(acp::SessionUpdate::UserMessageChunk(c)) if chunk_text(c) == Some("from disk")
                ));
            }
        }
    }
}
