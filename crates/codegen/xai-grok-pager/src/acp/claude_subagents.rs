//! Translate claude-agent-acp native subagent notifications into the
//! pager's `SubagentSpawned` / `SubagentProgress` / `SubagentFinished` events.
//!
//! The Rust ACP schema (0.10) has no `subagent_spawned` variant, so those
//! notifications would be dropped at decode. This bridge rewrites them to
//! `_x.ai/session/update` before the client parses the stream. Child tool
//! calls already arrive with the child `sessionId` and stay on `session/update`
//! so the existing child-view path streams them.
//!
//! `session/cancel` aimed at a child was a no-op in 0.76.0 (`cancel` only
//! knew root sessions). When the adapter's initialize result advertises the
//! AIR `asyncTasks` capability, the working stop is `_session/async_task/stop`
//! with the parent session and `asyncTaskId` equal to the child session id
//! (that id is the SDK task id). Agents that advertise subagents without
//! `asyncTasks` (pi-acp) keep the raw `session/cancel`. An error reply to the
//! stop is not turned into a cancelled success or `subagent_finished`.
//!
//! No message can reach a child. Read in claude-agent-acp 0.115.1 with Agent SDK
//! 0.3.337: `session/prompt` and `_session/steering` find root sessions only,
//! every message goes out with `parent_tool_use_id: null`, and the SDK's `Query`
//! has no call that names a running subagent. The child's view says so in place
//! of a composer (`ChildHost::Claude` in `app/agent_view/role.rs`).

use std::collections::{HashMap, HashSet};
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Instant;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc;

const CONTROL_TOOLS: &[&str] = &["Agent", "Task"];
/// Marks a `user_message_chunk` as a message from another agent, never the echo of the user's own prompt.
pub(super) const AGENT_MESSAGE_META: &str = "x.ai/agentMessage";

#[derive(Debug)]
struct Child {
    parent_session_id: String,
    title: String,
    /// The text of its newest message, as far as it has arrived.
    said: String,
    tool_calls: u32,
    turns: u32,
    tools_used: Vec<String>,
    saw_message: bool,
    /// Claude `toolResponse.isAsync` / `async_launched`: the child outlives the parent prompt.
    background: bool,
    started: Instant,
}

#[derive(Debug)]
enum PendingStopReply {
    SessionCancel,
    SubagentCancel {
        client_request_id: String,
        child_id: String,
    },
}

/// Connection-local map of Claude child sessions learned from `subagent_spawned`.
#[derive(Debug, Default)]
pub(crate) struct ClaudeSubagentBridge {
    children: HashMap<String, Child>,
    /// `async_launched` seen before `subagent_spawned` for that child.
    pending_background: HashSet<String>,
    stop_seq: u64,
    pending_stop_replies: HashMap<String, PendingStopReply>,
    /// Set when initialize advertises AIR `asyncTasks` (`_session/async_task/stop`).
    async_tasks: bool,
    /// Saved chats being played back, by the id of the `session/load` that asked for each.
    loading: HashMap<String, String>,
    /// The first message to each child, which is its assignment: child session id to message id.
    assignments: HashMap<String, String>,
}

impl ClaudeSubagentBridge {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Inbound agent→client NDJSON line, without the trailing newline.
    /// Returns the lines to feed the ACP client, also without newlines.
    pub(crate) fn translate_inbound(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(mut msg) = serde_json::from_str::<Value>(line) else {
            return vec![line.to_owned()];
        };
        self.note_async_tasks(&msg);
        if msg.get("method").is_none()
            && let Some(id) = json_rpc_id(msg.get("id"))
        {
            self.loading.remove(&id);
        }
        if msg.get("method").is_none()
            && let Some(id) = json_rpc_id(msg.get("id"))
            && let Some(pending) = self.pending_stop_replies.remove(&id)
        {
            return self.finish_stop_reply(pending, &msg);
        }
        if msg.get("method").and_then(Value::as_str) != Some("session/update") {
            return vec![line.to_owned()];
        }
        let Some(params) = msg.get_mut("params").and_then(Value::as_object_mut) else {
            return vec![line.to_owned()];
        };
        let session_id = params
            .get("sessionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let Some(update) = params.get("update").cloned() else {
            return vec![line.to_owned()];
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "subagent_spawned" => self.spawned(&session_id, &update),
            "subagent_state_update" => self.state_update(&session_id, &update),
            "session_message" => self.session_message(&session_id, &update),
            "tool_call" | "tool_call_update"
                if is_control_tool(&update) && !self.is_child(&session_id) =>
            {
                // The Agent row is not a pager tool call. `async_launched` is the
                // background bit the spawn notification does not carry; without it
                // a child that finishes after the parent `end_turn` stays a blocking
                // row and never appends a live completed line.
                match async_launched_child(&update) {
                    Some(child_id) => self.mark_background(&session_id, child_id),
                    None => Vec::new(),
                }
            }
            "tool_call" | "tool_call_update" | "agent_message_chunk"
                if self.is_child(&session_id) =>
            {
                self.note_child_text(&session_id, kind, &update);
                let mut lines = vec![line.to_owned()];
                if let Some(progress) = self.note_child_activity(&session_id, kind, &update) {
                    lines.push(progress);
                }
                lines
            }
            _ => vec![line.to_owned()],
        }
    }

    /// Outbound client→agent NDJSON line, without the trailing newline.
    pub(crate) fn translate_outbound(&mut self, line: &str) -> String {
        let line = line.trim();
        if line.is_empty() {
            return String::new();
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            return line.to_owned();
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let session_id = msg
            .pointer("/params/sessionId")
            .and_then(Value::as_str)
            .unwrap_or("");
        if method == "session/load"
            && let Some(id) = json_rpc_id(msg.get("id"))
        {
            self.loading.insert(id, session_id.to_owned());
        }
        if self.async_tasks
            && method == "session/cancel"
            && let Some(parent_session_id) = self
                .children
                .get(session_id)
                .map(|child| child.parent_session_id.clone())
        {
            return self.async_task_stop_outbound(
                &parent_session_id,
                session_id,
                PendingStopReply::SessionCancel,
            );
        }
        if self.async_tasks && method == "_x.ai/subagent/cancel" {
            let subagent_id = msg
                .pointer("/params/subagentId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(parent_session_id) = self
                .children
                .get(subagent_id)
                .map(|child| child.parent_session_id.clone())
            else {
                return line.to_owned();
            };
            let client_request_id = json_rpc_id(msg.get("id")).unwrap_or_default();
            return self.async_task_stop_outbound(
                &parent_session_id,
                subagent_id,
                PendingStopReply::SubagentCancel {
                    client_request_id,
                    child_id: subagent_id.to_owned(),
                },
            );
        }
        line.to_owned()
    }

    fn async_task_stop_outbound(
        &mut self,
        parent_session_id: &str,
        async_task_id: &str,
        reply: PendingStopReply,
    ) -> String {
        self.stop_seq += 1;
        let stop_id = format!("grok-child-stop-{}", self.stop_seq);
        self.pending_stop_replies.insert(stop_id.clone(), reply);
        json!({
            "jsonrpc": "2.0",
            "id": stop_id,
            "method": "_session/async_task/stop",
            "params": {
                "sessionId": parent_session_id,
                "asyncTaskId": async_task_id,
            }
        })
        .to_string()
    }

    fn note_async_tasks(&mut self, msg: &Value) {
        if msg.get("method").is_some() {
            return;
        }
        let Some(caps) = msg
            .pointer("/result/_meta/jetbrains/air/capabilities")
            .and_then(Value::as_array)
        else {
            return;
        };
        if caps.iter().any(|cap| cap.as_str() == Some("asyncTasks")) {
            self.async_tasks = true;
        }
    }

    fn finish_stop_reply(&mut self, pending: PendingStopReply, msg: &Value) -> Vec<String> {
        if let Some(error) = jsonrpc_error(msg) {
            return self.forward_stop_error(pending, error);
        }
        match pending {
            PendingStopReply::SessionCancel => Vec::new(),
            PendingStopReply::SubagentCancel {
                client_request_id,
                child_id,
            } => {
                let mut lines = Vec::new();
                if !client_request_id.is_empty() {
                    lines.push(
                        json!({
                            "jsonrpc": "2.0",
                            "id": client_request_id,
                            "result": {
                                "result": {
                                    "subagentId": child_id,
                                    "cancelled": true,
                                    "outcome": {"kind": "cancelled"},
                                },
                                "error": null,
                            }
                        })
                        .to_string(),
                    );
                }
                let parent = self
                    .children
                    .get(&child_id)
                    .map(|child| child.parent_session_id.clone())
                    .unwrap_or_default();
                lines.extend(self.finished(
                    &parent,
                    &json!({
                        "subagentSessionId": child_id,
                        "state": "cancelled",
                    }),
                    "cancelled",
                ));
                lines
            }
        }
    }

    /// A failed stop leaves the child in the map. Dashboard cancels are
    /// answered with the agent's error so the pager keeps the row running.
    /// `session/cancel` is a notification and has no client id to answer.
    fn forward_stop_error(&self, pending: PendingStopReply, error: &Value) -> Vec<String> {
        match pending {
            PendingStopReply::SessionCancel => Vec::new(),
            PendingStopReply::SubagentCancel {
                client_request_id, ..
            } => {
                if client_request_id.is_empty() {
                    return Vec::new();
                }
                vec![
                    json!({
                        "jsonrpc": "2.0",
                        "id": client_request_id,
                        "error": error,
                    })
                    .to_string(),
                ]
            }
        }
    }

    fn is_child(&self, session_id: &str) -> bool {
        self.children.contains_key(session_id)
    }

    /// Keep the newest message of a child, to tell whether its report says anything else.
    fn note_child_text(&mut self, session_id: &str, kind: &str, update: &Value) {
        let Some(child) = self.children.get_mut(session_id) else {
            return;
        };
        match kind {
            "tool_call" => child.said.clear(),
            "agent_message_chunk" => {
                if let Some(text) = update.pointer("/content/text").and_then(Value::as_str) {
                    child.said.push_str(text);
                }
            }
            _ => {}
        }
    }

    /// A message between Claude's own agents, reported once to each side. ACP has no such update, so each side
    /// gets one the pager draws: the sender a sent message, the recipient a prompt that names the sender.
    fn session_message(&mut self, session_id: &str, update: &Value) -> Vec<String> {
        let (Some(message_id), Some(sender), Some(recipient)) = (
            non_empty(update.get("messageId")),
            non_empty(update.get("senderSessionId")),
            non_empty(update.get("recipientSessionId")),
        ) else {
            return Vec::new();
        };
        let text = message_text(update);
        if text.is_empty() {
            return Vec::new();
        }
        let is_sender = session_id == sender;
        // The recipient's copy has an id of its own, which the sender's side names too.
        let received_id = if is_sender {
            match non_empty(update.get("recipientMessageId")) {
                Some(id) => id,
                None => return Vec::new(),
            }
        } else if session_id == recipient {
            message_id
        } else {
            return Vec::new();
        };
        let is_report = self
            .children
            .get(sender)
            .is_some_and(|child| child.parent_session_id == recipient);
        let is_assignment = !is_report
            && self
                .assignments
                .entry(recipient.to_owned())
                .or_insert_with(|| received_id.to_owned())
                == received_id;

        if is_sender {
            if is_assignment {
                return Vec::new();
            }
            let sent = json!({
                "sessionUpdate": "tool_call",
                "toolCallId": format!("message-{message_id}"),
                "title": "send_subagent_message",
                "status": "completed",
                "rawInput": { "subagent_id": recipient, "text": text },
            });
            return vec![session_update(session_id, sent)];
        }
        let received = if is_assignment {
            text
        } else {
            let from_parent = self
                .children
                .get(recipient)
                .is_some_and(|child| child.parent_session_id == sender);
            let child = self.children.get(sender);
            let name = match child {
                _ if from_parent => "The main agent",
                Some(child) => child.title.as_str(),
                None => "Another agent",
            };
            let repeats =
                is_report && child.is_some_and(|child| child.said.trim().ends_with(text.trim()));
            if repeats {
                format!("{name} sent its report, which is in its own chat.")
            } else {
                format!("{name} sent a message:\n\n{text}")
            }
        };
        let mut chunk = json!({
            "sessionUpdate": "user_message_chunk",
            "content": { "type": "text", "text": received },
        });
        if !is_assignment {
            chunk["_meta"] = json!({ AGENT_MESSAGE_META: true });
        }
        vec![session_update(session_id, chunk)]
    }

    fn spawned(&mut self, parent_session_id: &str, update: &Value) -> Vec<String> {
        let Some(child_id) = update.get("subagentSessionId").and_then(Value::as_str) else {
            return Vec::new();
        };
        let name = non_empty(update.get("name"));
        let task = non_empty(update.get("task"));
        let description = task.or(name).unwrap_or("Delegated task").to_owned();
        let background = self.pending_background.remove(child_id);
        self.children.insert(
            child_id.to_owned(),
            Child {
                parent_session_id: parent_session_id.to_owned(),
                title: name.unwrap_or(&description).to_owned(),
                said: String::new(),
                tool_calls: 0,
                turns: 0,
                tools_used: Vec::new(),
                saw_message: false,
                background,
                started: Instant::now(),
            },
        );
        let mut body = json!({
            "sessionUpdate": "subagent_spawned",
            "subagent_id": child_id,
            "parent_session_id": parent_session_id,
            "child_session_id": child_id,
            "subagent_type": "general-purpose",
            "description": description,
        });
        if let Some(name) = name {
            body.as_object_mut()
                .expect("spawn object")
                .insert("persona".into(), Value::String(name.to_owned()));
        }
        if background {
            body.as_object_mut()
                .expect("spawn object")
                .insert("run_in_background".into(), Value::Bool(true));
        }
        vec![ext_session_update(parent_session_id, body)]
    }

    /// Tell the pager this child is background. A child that is not registered yet
    /// is remembered so the following spawn carries `run_in_background`.
    fn mark_background(&mut self, parent_session_id: &str, child_id: &str) -> Vec<String> {
        let Some(child) = self.children.get_mut(child_id) else {
            self.pending_background.insert(child_id.to_owned());
            return Vec::new();
        };
        if child.background {
            return Vec::new();
        }
        child.background = true;
        let turns = child.turns;
        let tool_calls = child.tool_calls;
        let tools_used = child.tools_used.clone();
        let duration_ms = child.started.elapsed().as_millis() as u64;
        let parent = if parent_session_id.is_empty() {
            child.parent_session_id.clone()
        } else {
            parent_session_id.to_owned()
        };
        vec![ext_session_update(
            &parent,
            json!({
                "sessionUpdate": "subagent_progress",
                "subagent_id": child_id,
                "parent_session_id": parent,
                "child_session_id": child_id,
                "duration_ms": duration_ms,
                "turn_count": turns,
                "tool_call_count": tool_calls,
                "tokens_used": 0,
                "context_window_tokens": 0,
                "context_usage_pct": 0,
                "tools_used": tools_used,
                "error_count": 0,
                "run_in_background": true,
            }),
        )]
    }

    fn state_update(&mut self, parent_session_id: &str, update: &Value) -> Vec<String> {
        let state = update.get("state").and_then(Value::as_str).unwrap_or("");
        match state {
            "completed" | "failed" | "cancelled" => self.finished(parent_session_id, update, state),
            "running" | "" => Vec::new(),
            _ => Vec::new(),
        }
    }

    fn finished(&mut self, parent_session_id: &str, update: &Value, state: &str) -> Vec<String> {
        let Some(child_id) = update.get("subagentSessionId").and_then(Value::as_str) else {
            return Vec::new();
        };
        let Some(child) = self.children.get(child_id) else {
            return Vec::new();
        };
        let status = finish_status(state);
        let tool_calls = child.tool_calls;
        let turns = child.turns;
        let elapsed = child.started.elapsed();
        // A chat being played back starts and ends its subagents within a moment; 0 is a row that names no time.
        let duration_ms = self
            .loading
            .values()
            .find_map(|session| super::claude_replay::subagent_duration_ms(session, child_id))
            .unwrap_or(if self.loading.is_empty() || elapsed.as_secs() > 0 {
                elapsed.as_millis() as u64
            } else {
                0
            });
        let parent = child.parent_session_id.as_str();
        let line = ext_session_update(
            parent,
            json!({
                "sessionUpdate": "subagent_finished",
                "subagent_id": child_id,
                "child_session_id": child_id,
                "status": status,
                "tool_calls": tool_calls,
                "turns": turns,
                "duration_ms": duration_ms,
                "tokens_used": 0,
            }),
        );
        self.children.remove(child_id);
        vec![line]
    }

    fn note_child_activity(
        &mut self,
        child_id: &str,
        kind: &str,
        update: &Value,
    ) -> Option<String> {
        let child = self.children.get_mut(child_id)?;
        let mut changed = false;
        if kind == "tool_call" {
            child.tool_calls = child.tool_calls.saturating_add(1);
            if let Some(title) = update.get("title").and_then(Value::as_str) {
                let title = title.trim();
                if !title.is_empty() && !child.tools_used.iter().any(|t| t == title) {
                    child.tools_used.push(title.to_owned());
                }
            }
            changed = true;
        } else if kind == "agent_message_chunk" && !child.saw_message {
            child.saw_message = true;
            child.turns = child.turns.saturating_add(1);
            changed = true;
        }
        if !changed {
            return None;
        }
        let parent = child.parent_session_id.clone();
        let tool_calls = child.tool_calls;
        let turns = child.turns;
        let tools_used = child.tools_used.clone();
        let duration_ms = child.started.elapsed().as_millis() as u64;
        Some(ext_session_update(
            &parent,
            json!({
                "sessionUpdate": "subagent_progress",
                "subagent_id": child_id,
                "parent_session_id": parent,
                "child_session_id": child_id,
                "duration_ms": duration_ms,
                "turn_count": turns,
                "tool_call_count": tool_calls,
                "tokens_used": 0,
                "context_window_tokens": 0,
                "context_usage_pct": 0,
                "tools_used": tools_used,
                "error_count": 0,
            }),
        ))
    }
}

fn ext_session_update(session_id: &str, update: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": "_x.ai/session/update",
        "params": {
            "sessionId": session_id,
            "update": update,
        }
    })
    .to_string()
}

fn session_update(session_id: &str, update: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session_id,
            "update": update,
        }
    })
    .to_string()
}

/// The text blocks of a `session_message`.
fn message_text(update: &Value) -> String {
    update
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn non_empty(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Claude's Agent tool update for a background task: `isAsync` or `status: async_launched`.
fn async_launched_child(update: &Value) -> Option<&str> {
    let response = update.pointer("/_meta/claudeCode/toolResponse")?;
    let is_async = response.get("isAsync").and_then(Value::as_bool) == Some(true)
        || response.get("status").and_then(Value::as_str) == Some("async_launched");
    if !is_async {
        return None;
    }
    response.get("agentId").and_then(Value::as_str)
}

fn is_control_tool(update: &Value) -> bool {
    update
        .pointer("/_meta/claudeCode/toolName")
        .and_then(Value::as_str)
        .is_some_and(|name| CONTROL_TOOLS.iter().any(|tool| *tool == name))
}

fn finish_status(state: &str) -> &'static str {
    match state {
        "completed" => "completed",
        "failed" => "failed",
        "cancelled" => "cancelled",
        _ => "cancelled",
    }
}

fn jsonrpc_error(msg: &Value) -> Option<&Value> {
    match msg.get("error") {
        Some(error) if !error.is_null() => Some(error),
        _ => None,
    }
}

fn json_rpc_id(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// True when `--agent-cmd` is a Claude ACP adapter (0.76.0 or the 0.16.2 fallback).
pub(crate) fn command_is_claude_acp(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("claude-agent-acp")
        || lower.contains("claude-code-acp")
        || lower.contains("claude-acp")
}

/// AIR capability object the 0.76.0 adapter reads from `clientCapabilities._meta`.
pub(crate) fn native_subagent_capability_meta() -> Value {
    json!({
        "air": {
            "version": 1,
            "capabilities": ["nativeSubagentSessions"]
        }
    })
}

pub(crate) type SubagentBridgeGate = Arc<AtomicBool>;

pub(crate) fn subagent_bridge_gate() -> SubagentBridgeGate {
    Arc::new(AtomicBool::new(false))
}

/// Merge `clientCapabilities.subagents: {}` into an initialize request line.
pub(crate) fn patch_initialize_client_subagents_line(line: &str) -> Option<String> {
    let Ok(mut msg) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    if msg.get("method").and_then(Value::as_str) != Some("initialize") {
        return None;
    }
    let Some(params) = msg.get_mut("params").and_then(Value::as_object_mut) else {
        return None;
    };
    let caps = params
        .entry("clientCapabilities")
        .or_insert_with(|| json!({}));
    if !caps.is_object() {
        *caps = json!({});
    }
    caps.as_object_mut()
        .expect("clientCapabilities object")
        .insert("subagents".into(), json!({}));
    serde_json::to_string(&msg).ok()
}

/// True when an initialize *response* advertises `agentCapabilities.sessionCapabilities.subagents`.
pub(crate) fn agent_initialize_result_advertises_subagents(line: &str) -> bool {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    if !msg.get("result").is_some() {
        return false;
    }
    msg.pointer("/result/agentCapabilities/sessionCapabilities/subagents")
        .is_some()
}

pub(crate) struct ByteChanRead {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    current: Vec<u8>,
    pos: usize,
}

impl AsyncRead for ByteChanRead {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.pos >= this.current.len() {
            match this.rx.poll_recv(cx) {
                Poll::Ready(Some(bytes)) => {
                    this.current = bytes;
                    this.pos = 0;
                }
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
        let n = (this.current.len() - this.pos).min(buf.remaining());
        if n == 0 {
            return Poll::Ready(Ok(()));
        }
        buf.put_slice(&this.current[this.pos..this.pos + n]);
        this.pos += n;
        Poll::Ready(Ok(()))
    }
}

pub(crate) struct LineChanWrite {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    buf: Vec<u8>,
}

impl AsyncWrite for LineChanWrite {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.buf.extend_from_slice(data);
        while let Some(i) = this.buf.iter().position(|b| *b == b'\n') {
            let mut line: Vec<u8> = this.buf.drain(..=i).collect();
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if this.tx.send(line).is_err() {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "claude subagent bridge closed",
                )));
            }
        }
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if !this.buf.is_empty() {
            let line = std::mem::take(&mut this.buf);
            let _ = this.tx.send(line);
        }
        Poll::Ready(Ok(()))
    }
}

/// Split the Claude adapter's stdio so subagent lines are rewritten before the ACP client sees them.
pub(crate) fn spawn_stdio_bridge(
    stdin: ChildStdin,
    stdout: ChildStdout,
    translate: SubagentBridgeGate,
    patch_initialize_subagents: bool,
) -> (ByteChanRead, LineChanWrite) {
    let state = std::rc::Rc::new(std::cell::RefCell::new(ClaudeSubagentBridge::new()));
    let pi = std::rc::Rc::new(std::cell::RefCell::new(
        super::pi_bridge::PiBridge::default(),
    ));
    let inbound_pi = pi.clone();
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let inbound_state = state.clone();
    let translate_in = translate.clone();
    tokio::task::spawn_local(async move {
        use tokio::io::AsyncBufReadExt;
        let mut reader = tokio::io::BufReader::new(stdout);
        let mut line_bytes = Vec::new();
        loop {
            line_bytes.clear();
            match reader.read_until(b'\n', &mut line_bytes).await {
                Ok(0) => break,
                Ok(_) => {
                    let raw = String::from_utf8_lossy(&line_bytes);
                    let raw = raw.trim_end_matches(['\n', '\r']);
                    let rewritten = inbound_pi.borrow_mut().rewrite_inbound(raw);
                    let raw = rewritten.as_deref().unwrap_or(raw);
                    if agent_initialize_result_advertises_subagents(raw) {
                        translate_in.store(true, Ordering::Release);
                    }
                    let translated = if translate_in.load(Ordering::Acquire) {
                        inbound_state.borrow_mut().translate_inbound(raw)
                    } else if raw.is_empty() {
                        Vec::new()
                    } else {
                        vec![raw.to_owned()]
                    };
                    for out in translated {
                        let mut bytes = out.into_bytes();
                        bytes.push(b'\n');
                        if in_tx.send(bytes).is_err() {
                            return;
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "claude subagent bridge stdout closed");
                    break;
                }
            }
        }
    });
    let outbound_state = state;
    let translate_out = translate;
    tokio::task::spawn_local(async move {
        use tokio::io::AsyncWriteExt;
        let mut writer = stdin;
        while let Some(line) = out_rx.recv().await {
            let text = String::from_utf8_lossy(&line);
            let mut raw = text.trim_end_matches(['\n', '\r']).to_owned();
            if patch_initialize_subagents
                && let Some(patched) = patch_initialize_client_subagents_line(&raw)
            {
                raw = patched;
            }
            pi.borrow_mut().note_outbound(&raw);
            let out = if translate_out.load(Ordering::Acquire) {
                outbound_state.borrow_mut().translate_outbound(&raw)
            } else {
                raw
            };
            if out.is_empty() {
                continue;
            }
            if writer.write_all(out.as_bytes()).await.is_err()
                || writer.write_all(b"\n").await.is_err()
            {
                break;
            }
            let _ = writer.flush().await;
        }
    });
    (
        ByteChanRead {
            rx: in_rx,
            current: Vec::new(),
            pos: 0,
        },
        LineChanWrite {
            tx: out_tx,
            buf: Vec::new(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARENT: &str = "12311b0f-d327-4e2b-b13f-c0fc60457f4a";
    const CHILD: &str = "a974a7cffae9d40a3";

    fn spawned_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{PARENT}","update":{{"sessionUpdate":"subagent_spawned","subagentSessionId":"{CHILD}","name":"Reply with pong","task":"Reply with the single word pong and nothing else.","capabilities":{{}}}}}}}}"#
        )
    }

    fn child_message_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{CHILD}","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"pong"}},"_meta":{{"claudeCode":{{"parentToolUseId":"toolu_01G38uAbC4mrCM8Mg6MEse7Q"}}}},"messageId":"msg_011Cfz347PdbYFHbry4AsSVr"}}}}}}"#
        )
    }

    fn child_tool_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{CHILD}","update":{{"sessionUpdate":"tool_call","toolCallId":"toolu_child_read","title":"Read pong","kind":"read","status":"pending","_meta":{{"claudeCode":{{"parentToolUseId":"toolu_01G38uAbC4mrCM8Mg6MEse7Q","toolName":"Read"}}}}}}}}}}"#
        )
    }

    fn finished_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{PARENT}","update":{{"sessionUpdate":"subagent_state_update","subagentSessionId":"{CHILD}","state":"completed"}}}}}}"#
        )
    }

    fn running_state_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{PARENT}","update":{{"sessionUpdate":"subagent_state_update","subagentSessionId":"{CHILD}","state":"running"}}}}}}"#
        )
    }

    fn control_tool_line() -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{PARENT}","update":{{"sessionUpdate":"tool_call_update","toolCallId":"toolu_01G38uAbC4mrCM8Mg6MEse7Q","_meta":{{"claudeCode":{{"toolName":"Agent"}}}}}}}}}}"#
        )
    }

    fn update_of(line: &str) -> Value {
        serde_json::from_str::<Value>(line).unwrap()["params"]["update"].clone()
    }

    #[test]
    fn patch_initialize_injects_subagents_capability() {
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"terminal":false}}}"#;
        let patched = patch_initialize_client_subagents_line(line).expect("initialize line");
        let v: Value = serde_json::from_str(&patched).unwrap();
        assert_eq!(
            v.pointer("/params/clientCapabilities/subagents"),
            Some(&json!({}))
        );
    }

    #[test]
    fn invalid_utf8_stdout_line_does_not_break_inbound_translation() {
        let mut bridge = ClaudeSubagentBridge::new();
        let bytes = [0xff, b'o', b'k'];
        let raw = String::from_utf8_lossy(&bytes);
        let out = bridge.translate_inbound(&raw);
        assert_eq!(out, vec![raw.to_string()]);
    }

    #[test]
    fn command_match_is_claude_adapters_only() {
        assert!(command_is_claude_acp(
            "env CLAUDE_CODE_EXECUTABLE=/usr/bin/claude node /opt/claude-agent-acp/dist/index.js"
        ));
        assert!(command_is_claude_acp("claude-acp"));
        assert!(command_is_claude_acp("/home/u/.local/bin/claude-code-acp"));
        assert!(!command_is_claude_acp("pi-acp"));
        assert!(!command_is_claude_acp("cursor-agent acp"));
        assert!(!command_is_claude_acp(""));
    }

    #[test]
    fn trace_events_become_spawned_progress_finished() {
        let mut bridge = ClaudeSubagentBridge::new();
        let spawned = bridge.translate_inbound(&spawned_line());
        assert_eq!(spawned.len(), 1);
        let spawned_update = update_of(&spawned[0]);
        assert_eq!(spawned_update["sessionUpdate"], "subagent_spawned");
        assert_eq!(spawned_update["subagent_id"], CHILD);
        assert_eq!(spawned_update["child_session_id"], CHILD);
        assert_eq!(spawned_update["parent_session_id"], PARENT);
        assert_eq!(spawned_update["subagent_type"], "general-purpose");
        assert_eq!(spawned_update["persona"], "Reply with pong");
        assert_eq!(
            spawned_update["description"],
            "Reply with the single word pong and nothing else."
        );
        assert!(spawned[0].contains("\"method\":\"_x.ai/session/update\""));

        assert!(bridge.translate_inbound(&control_tool_line()).is_empty());

        let message = bridge.translate_inbound(&child_message_line());
        assert_eq!(message.len(), 2, "child text stays, plus a progress tick");
        assert!(message[0].contains("\"method\":\"session/update\""));
        assert!(message[0].contains("\"sessionId\":\"a974a7cffae9d40a3\""));
        let progress = update_of(&message[1]);
        assert_eq!(progress["sessionUpdate"], "subagent_progress");
        assert_eq!(progress["child_session_id"], CHILD);
        assert_eq!(progress["turn_count"], 1);
        assert_eq!(progress["tool_call_count"], 0);

        let tool = bridge.translate_inbound(&child_tool_line());
        assert_eq!(tool.len(), 2);
        assert!(tool[0].contains("\"toolCallId\":\"toolu_child_read\""));
        let progress = update_of(&tool[1]);
        assert_eq!(progress["sessionUpdate"], "subagent_progress");
        assert_eq!(progress["tool_call_count"], 1);
        assert_eq!(progress["tools_used"][0], "Read pong");

        let finished = bridge.translate_inbound(&finished_line());
        assert_eq!(finished.len(), 1);
        let finished_update = update_of(&finished[0]);
        assert_eq!(finished_update["sessionUpdate"], "subagent_finished");
        assert_eq!(finished_update["status"], "completed");
        assert_eq!(finished_update["tool_calls"], 1);
        assert_eq!(finished_update["turns"], 1);
        assert_eq!(finished_update["child_session_id"], CHILD);
    }

    #[test]
    fn running_state_update_does_not_finish_child() {
        let mut bridge = ClaudeSubagentBridge::new();
        bridge.translate_inbound(&spawned_line());
        assert!(bridge.translate_inbound(&running_state_line()).is_empty());

        let message = bridge.translate_inbound(&child_message_line());
        assert_eq!(message.len(), 2, "child still streams after running tick");

        let finished = bridge.translate_inbound(&finished_line());
        assert_eq!(finished.len(), 1);
        let finished_update = update_of(&finished[0]);
        assert_eq!(finished_update["sessionUpdate"], "subagent_finished");
        assert_eq!(finished_update["status"], "completed");

        assert!(
            bridge.translate_inbound(&finished_line()).is_empty(),
            "second terminal update is ignored"
        );
    }

    fn initialize_advertising_async_tasks() -> String {
        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"subagents":{}}},"_meta":{"jetbrains":{"air":{"version":1,"capabilities":["nativeSubagentSessions","asyncTasks"]}}}}}"#.to_owned()
    }

    fn initialize_without_async_tasks() -> String {
        r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"subagents":{}}}}}"#.to_owned()
    }

    #[test]
    fn child_cancel_without_async_tasks_passes_session_cancel_through() {
        let mut bridge = ClaudeSubagentBridge::new();
        let init = bridge.translate_inbound(&initialize_without_async_tasks());
        assert_eq!(init.len(), 1, "initialize result still reaches the client");
        bridge.translate_inbound(&spawned_line());

        let cancel = format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":"{CHILD}"}}}}"#
        );
        let kept: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(kept["method"], "session/cancel");
        assert_eq!(kept["params"]["sessionId"], CHILD);
        assert!(kept.pointer("/params/asyncTaskId").is_none());
    }

    #[test]
    fn dashboard_cancel_without_async_tasks_passes_subagent_cancel_through() {
        let mut bridge = ClaudeSubagentBridge::new();
        bridge.translate_inbound(&initialize_without_async_tasks());
        bridge.translate_inbound(&spawned_line());

        let cancel = format!(
            r#"{{"jsonrpc":"2.0","id":42,"method":"_x.ai/subagent/cancel","params":{{"sessionId":"{PARENT}","subagentId":"{CHILD}"}}}}"#
        );
        let kept: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(kept["method"], "_x.ai/subagent/cancel");
        assert_eq!(kept["id"], 42);
        assert_eq!(kept["params"]["subagentId"], CHILD);
    }

    #[test]
    fn async_task_stop_error_does_not_synthesize_cancelled_success() {
        let mut bridge = ClaudeSubagentBridge::new();
        let init = bridge.translate_inbound(&initialize_advertising_async_tasks());
        assert_eq!(init.len(), 1, "initialize result still reaches the client");
        bridge.translate_inbound(&spawned_line());

        let cancel = format!(
            r#"{{"jsonrpc":"2.0","id":42,"method":"_x.ai/subagent/cancel","params":{{"sessionId":"{PARENT}","subagentId":"{CHILD}"}}}}"#
        );
        let stopped: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(stopped["method"], "_session/async_task/stop");
        let stop_id = stopped["id"].as_str().expect("stop id").to_owned();

        let lines = bridge.translate_inbound(
            &json!({
                "jsonrpc": "2.0",
                "id": stop_id,
                "error": {"code": -32601, "message": "Method not found"}
            })
            .to_string(),
        );
        let blob = lines.join("\n");
        assert!(
            !blob.contains("subagent_finished"),
            "error stop must not finish the child: {blob}"
        );
        assert!(
            !blob.contains("\"cancelled\":true"),
            "error stop must not report cancelled: {blob}"
        );
        assert_eq!(
            lines.len(),
            1,
            "client should see the stop error, got {lines:?}"
        );
        let err: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(err["id"], "42");
        assert_eq!(err["error"]["code"], -32601);
        assert!(err.get("result").is_none());

        let finished = bridge.translate_inbound(&finished_line());
        assert_eq!(finished.len(), 1, "child stays live after a failed stop");
        assert_eq!(update_of(&finished[0])["status"], "completed");
    }

    #[test]
    fn session_cancel_stop_error_does_not_finish_child() {
        let mut bridge = ClaudeSubagentBridge::new();
        bridge.translate_inbound(&initialize_advertising_async_tasks());
        bridge.translate_inbound(&spawned_line());
        let cancel = format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":"{CHILD}"}}}}"#
        );
        let stopped: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(stopped["method"], "_session/async_task/stop");
        let stop_id = stopped["id"].as_str().expect("stop id").to_owned();
        let lines = bridge.translate_inbound(
            &json!({
                "jsonrpc": "2.0",
                "id": stop_id,
                "error": {"code": -32601, "message": "Method not found"}
            })
            .to_string(),
        );
        assert!(
            lines.is_empty(),
            "session/cancel has no client id to answer: {lines:?}"
        );
        let finished = bridge.translate_inbound(&finished_line());
        assert_eq!(finished.len(), 1, "child stays live after a failed stop");
        assert_eq!(update_of(&finished[0])["status"], "completed");
    }

    #[test]
    fn child_cancel_becomes_async_task_stop_and_prompt_stays() {
        let mut bridge = ClaudeSubagentBridge::new();
        bridge.translate_inbound(&initialize_advertising_async_tasks());
        bridge.translate_inbound(&spawned_line());
        let prompt = format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"session/prompt","params":{{"sessionId":"{CHILD}","prompt":[{{"type":"text","text":"also say ping"}}]}}}}"#
        );
        let steered = bridge.translate_outbound(&prompt);
        let steered: Value = serde_json::from_str(&steered).unwrap();
        assert_eq!(steered["method"], "session/prompt");
        assert_eq!(steered["params"]["sessionId"], CHILD);
        assert_eq!(steered["id"], 7);

        let cancel = format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":"{CHILD}"}}}}"#
        );
        let stopped: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(stopped["method"], "_session/async_task/stop");
        assert_eq!(stopped["params"]["sessionId"], PARENT);
        assert_eq!(stopped["params"]["asyncTaskId"], CHILD);
        let stop_id = stopped["id"].as_str().expect("stop id").to_owned();
        assert!(
            bridge
                .translate_inbound(
                    &json!({"jsonrpc":"2.0","id":stop_id,"result":{"stopped":true}}).to_string()
                )
                .is_empty(),
            "adapter stop responses must not reach the client"
        );

        let parent_cancel = format!(
            r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":"{PARENT}"}}}}"#
        );
        let kept = bridge.translate_outbound(&parent_cancel);
        assert!(kept.contains("\"method\":\"session/cancel\""));
        assert!(kept.contains(PARENT));
    }

    #[test]
    fn dashboard_subagent_cancel_becomes_stop_and_finishes() {
        let mut bridge = ClaudeSubagentBridge::new();
        bridge.translate_inbound(&initialize_advertising_async_tasks());
        bridge.translate_inbound(&spawned_line());
        let cancel = format!(
            r#"{{"jsonrpc":"2.0","id":42,"method":"_x.ai/subagent/cancel","params":{{"sessionId":"{PARENT}","subagentId":"{CHILD}"}}}}"#
        );
        let stopped: Value = serde_json::from_str(&bridge.translate_outbound(&cancel)).unwrap();
        assert_eq!(stopped["method"], "_session/async_task/stop");
        assert_eq!(stopped["params"]["sessionId"], PARENT);
        assert_eq!(stopped["params"]["asyncTaskId"], CHILD);
        let stop_id = stopped["id"].as_str().expect("stop id").to_owned();

        let lines = bridge.translate_inbound(
            &json!({"jsonrpc":"2.0","id":stop_id,"result":{"stopped":true}}).to_string(),
        );
        assert_eq!(lines.len(), 2, "cancelled finish plus ext response");
        let ext: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(ext["id"].as_str(), Some("42"));
        assert_eq!(ext["result"]["result"]["subagentId"], CHILD);
        assert_eq!(ext["result"]["result"]["outcome"]["kind"], "cancelled");
        let finished_update = update_of(&lines[1]);
        assert_eq!(finished_update["sessionUpdate"], "subagent_finished");
        assert_eq!(finished_update["status"], "cancelled");
        assert_eq!(finished_update["child_session_id"], CHILD);
    }
}
