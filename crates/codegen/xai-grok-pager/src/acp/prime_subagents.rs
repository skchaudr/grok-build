use std::collections::HashMap;
use std::time::Instant;

use serde_json::{Map, Value, json};

const PRIME_META_KEY: &str = "ai.primeintellect.prime-agent";
const DEFAULT_DESCRIPTION: &str = "Delegated task";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpstreamStatus {
    Running,
    Terminal(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lifecycle {
    Running,
    Finished,
}

#[derive(Debug)]
struct ChildState {
    attempt: u64,
    attempt_id: String,
    child_session_id: String,
    lifecycle: Lifecycle,
    started: Instant,
    tokens_used: u64,
}

#[derive(Debug, Default)]
pub(crate) struct PrimeSubagentBridge {
    children: HashMap<(String, String), ChildState>,
}

impl PrimeSubagentBridge {
    pub(crate) fn translate(&mut self, message: &Value) -> Vec<Value> {
        let Some(root_session_id) = extract_root_session_id(message) else {
            return Vec::new();
        };
        let Some(subagents) = extract_subagents(message) else {
            return Vec::new();
        };

        let mut emitted = Vec::new();
        for entry in subagents {
            let Some(record) = parse_record(entry) else {
                continue;
            };
            self.apply_record(root_session_id, record, &mut emitted);
        }
        emitted
    }

    fn apply_record(
        &mut self,
        root_session_id: &str,
        record: SubagentRecord<'_>,
        emitted: &mut Vec<Value>,
    ) {
        let key = (root_session_id.to_owned(), record.raw_id.to_owned());

        match self.children.get_mut(&key) {
            None => {
                let attempt = 1;
                let attempt_id = format_attempt_id(root_session_id, record.raw_id, attempt);
                let child_session_id = record.raw_id.to_owned();
                let tokens_used = record.tokens_used.unwrap_or(0);
                let started = Instant::now();

                emitted.push(build_spawn_notification(
                    root_session_id,
                    record.raw_id,
                    &child_session_id,
                    &attempt_id,
                    record.persona,
                    record.description,
                ));

                let lifecycle = match record.status {
                    UpstreamStatus::Running => Lifecycle::Running,
                    UpstreamStatus::Terminal(terminal_status) => {
                        emitted.push(build_finish_notification(
                            root_session_id,
                            record.raw_id,
                            &child_session_id,
                            &attempt_id,
                            terminal_status,
                            0,
                            tokens_used,
                        ));
                        Lifecycle::Finished
                    }
                };

                self.children.insert(
                    key,
                    ChildState {
                        attempt,
                        attempt_id,
                        child_session_id,
                        lifecycle,
                        started,
                        tokens_used,
                    },
                );
            }
            Some(state) => match (state.lifecycle, record.status) {
                (Lifecycle::Running, UpstreamStatus::Running) => {
                    if let Some(tokens) = record.tokens_used {
                        state.tokens_used = tokens;
                    }
                }
                (Lifecycle::Running, UpstreamStatus::Terminal(terminal_status)) => {
                    if let Some(tokens) = record.tokens_used {
                        state.tokens_used = tokens;
                    }
                    let duration_ms = state.started.elapsed().as_millis() as u64;
                    emitted.push(build_finish_notification(
                        root_session_id,
                        record.raw_id,
                        &state.child_session_id,
                        &state.attempt_id,
                        terminal_status,
                        duration_ms,
                        state.tokens_used,
                    ));
                    state.lifecycle = Lifecycle::Finished;
                }
                (Lifecycle::Finished, UpstreamStatus::Terminal(_)) => {}
                (Lifecycle::Finished, UpstreamStatus::Running) => {
                    state.attempt += 1;
                    state.attempt_id =
                        format_attempt_id(root_session_id, record.raw_id, state.attempt);
                    state.child_session_id = record.raw_id.to_owned();
                    state.started = Instant::now();
                    state.tokens_used = record.tokens_used.unwrap_or(0);
                    state.lifecycle = Lifecycle::Running;

                    emitted.push(build_spawn_notification(
                        root_session_id,
                        record.raw_id,
                        &state.child_session_id,
                        &state.attempt_id,
                        record.persona,
                        record.description,
                    ));
                }
            },
        }
    }
}

struct SubagentRecord<'a> {
    raw_id: &'a str,
    persona: Option<&'a str>,
    description: &'a str,
    status: UpstreamStatus,
    tokens_used: Option<u64>,
}

fn extract_root_session_id(message: &Value) -> Option<&str> {
    if message.get("method").and_then(Value::as_str) != Some("session/update") {
        return None;
    }
    non_empty_raw(message.get("params")?.get("sessionId"))
}

fn extract_subagents(message: &Value) -> Option<&[Value]> {
    message
        .get("params")?
        .get("update")?
        .get("_meta")?
        .get(PRIME_META_KEY)?
        .get("subagents")?
        .as_array()
        .map(Vec::as_slice)
}

fn parse_record(value: &Value) -> Option<SubagentRecord<'_>> {
    let obj = value.as_object()?;
    let raw_id = non_empty_raw(obj.get("id"))?;
    let status = parse_status(obj.get("status")?.as_str()?)?;
    let persona =
        non_empty_trimmed(obj.get("sessionName")).or_else(|| non_empty_trimmed(obj.get("name")));
    let description = non_empty_trimmed(obj.get("task"))
        .or_else(|| non_empty_trimmed(obj.get("description")))
        .or(persona)
        .unwrap_or(DEFAULT_DESCRIPTION);
    let tokens_used = parse_tokens(obj);

    Some(SubagentRecord {
        raw_id,
        persona,
        description,
        status,
        tokens_used,
    })
}

fn parse_status(raw: &str) -> Option<UpstreamStatus> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "running" => Some(UpstreamStatus::Running),
        "completed" | "done" => Some(UpstreamStatus::Terminal("completed")),
        "error" | "failed" => Some(UpstreamStatus::Terminal("failed")),
        "cancelled" | "canceled" => Some(UpstreamStatus::Terminal("cancelled")),
        _ => None,
    }
}

fn parse_tokens(obj: &Map<String, Value>) -> Option<u64> {
    obj.get("tokenCount")
        .or_else(|| obj.get("tokensUsed"))
        .or_else(|| obj.get("tokens_used"))
        .and_then(Value::as_u64)
}

fn non_empty_raw(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
}

fn non_empty_trimmed(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn format_attempt_id(root_session_id: &str, raw_id: &str, attempt: u64) -> String {
    format!("{root_session_id}:{raw_id}:attempt-{attempt}")
}

fn build_spawn_notification(
    parent_session_id: &str,
    subagent_id: &str,
    child_session_id: &str,
    attempt_id: &str,
    persona: Option<&str>,
    description: &str,
) -> Value {
    let mut body = json!({
        "sessionUpdate": "subagent_spawned",
        "subagent_id": subagent_id,
        "parent_session_id": parent_session_id,
        "child_session_id": child_session_id,
        "attempt_id": attempt_id,
        "subagent_type": "general-purpose",
        "description": description,
        "run_in_background": true,
    });
    if let Some(name) = persona {
        body.as_object_mut()
            .expect("spawn object")
            .insert("persona".into(), Value::String(name.to_owned()));
    }
    ext_session_update(parent_session_id, body)
}

fn build_finish_notification(
    parent_session_id: &str,
    subagent_id: &str,
    child_session_id: &str,
    attempt_id: &str,
    status: &str,
    duration_ms: u64,
    tokens_used: u64,
) -> Value {
    ext_session_update(
        parent_session_id,
        json!({
            "sessionUpdate": "subagent_finished",
            "subagent_id": subagent_id,
            "child_session_id": child_session_id,
            "attempt_id": attempt_id,
            "status": status,
            "tool_calls": 0u64,
            "turns": 0u64,
            "duration_ms": duration_ms,
            "tokens_used": tokens_used,
        }),
    )
}

fn ext_session_update(session_id: &str, update: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "_x.ai/session/update",
        "params": {
            "sessionId": session_id,
            "update": update,
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::PrimeSubagentBridge;

    fn prime_update(session_id: &str, subagents: Value) -> Value {
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session_id,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "_meta": {
                        "ai.primeintellect.prime-agent": {
                            "subagents": subagents
                        }
                    }
                }
            }
        })
    }

    #[test]
    fn replay_dedups_snapshots_and_ignores_absent_children() {
        let mut bridge = PrimeSubagentBridge::default();
        let running = prime_update(
            "root-1",
            json!([
                {
                    "id": "sub-deadbeef",
                    "sessionName": "read docs",
                    "status": "running",
                    "model": "openai-codex/gpt-6.2-sol",
                    "tokenCount": 50
                }
            ]),
        );

        let first = bridge.translate(&running);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0]["jsonrpc"], "2.0");
        assert_eq!(first[0]["method"], "_x.ai/session/update");
        assert_eq!(first[0]["params"]["sessionId"], "root-1");
        let spawn = &first[0]["params"]["update"];
        assert_eq!(spawn["sessionUpdate"], "subagent_spawned");
        assert_eq!(spawn["subagent_id"], "sub-deadbeef");
        assert_eq!(spawn["parent_session_id"], "root-1");
        assert_eq!(spawn["child_session_id"], "sub-deadbeef");
        assert_eq!(spawn["subagent_type"], "general-purpose");
        assert_eq!(spawn["persona"], "read docs");
        assert_eq!(spawn["description"], "read docs");
        assert_eq!(spawn["run_in_background"], true);
        let attempt_id = spawn["attempt_id"]
            .as_str()
            .expect("attempt_id string")
            .to_owned();
        assert!(!attempt_id.is_empty());

        // Replaying the same running snapshot emits nothing.
        assert!(bridge.translate(&running).is_empty());

        // Absence from a later snapshot is not disappearance.
        assert!(
            bridge
                .translate(&prime_update("root-1", json!([])))
                .is_empty()
        );

        // Terminal transition emits finish with matching stable IDs.
        let completed = prime_update(
            "root-1",
            json!([
                {
                    "id": "sub-deadbeef",
                    "sessionName": "read docs",
                    "status": "completed",
                    "tokenCount": 75
                }
            ]),
        );
        let finished = bridge.translate(&completed);
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0]["params"]["sessionId"], "root-1");
        let fin = &finished[0]["params"]["update"];
        assert_eq!(fin["sessionUpdate"], "subagent_finished");
        assert_eq!(fin["subagent_id"], "sub-deadbeef");
        assert_eq!(fin["child_session_id"], "sub-deadbeef");
        assert_eq!(fin["attempt_id"], attempt_id);
        assert_eq!(fin["status"], "completed");
        assert_eq!(fin["tool_calls"], 0);
        assert_eq!(fin["turns"], 0);
        assert_eq!(fin["tokens_used"], 75);
        assert!(fin["duration_ms"].as_u64().is_some());

        // Replaying terminal snapshot (including alias) emits nothing.
        assert!(bridge.translate(&completed).is_empty());
        let done_alias = prime_update(
            "root-1",
            json!([
                {
                    "id": "sub-deadbeef",
                    "status": "done"
                }
            ]),
        );
        assert!(bridge.translate(&done_alias).is_empty());
    }

    #[test]
    fn multiple_roots_are_isolated_and_use_optional_session_id() {
        let mut bridge = PrimeSubagentBridge::default();

        let root_a_spawn = bridge.translate(&prime_update(
            "root-a",
            json!([
                {
                    "id": "sub-shared",
                    "sessionId": "child-sess-a",
                    "sessionName": "alpha",
                    "status": "running"
                }
            ]),
        ));
        let root_b_spawn = bridge.translate(&prime_update(
            "root-b",
            json!([
                {
                    "id": "sub-shared",
                    "status": "running"
                }
            ]),
        ));

        assert_eq!(root_a_spawn.len(), 1);
        assert_eq!(root_b_spawn.len(), 1);
        assert_eq!(root_a_spawn[0]["params"]["sessionId"], "root-a");
        assert_eq!(
            root_a_spawn[0]["params"]["update"]["subagent_id"],
            "sub-shared"
        );
        assert_eq!(
            root_a_spawn[0]["params"]["update"]["child_session_id"],
            "sub-shared"
        );
        assert_eq!(root_b_spawn[0]["params"]["sessionId"], "root-b");
        assert_eq!(
            root_b_spawn[0]["params"]["update"]["subagent_id"],
            "sub-shared"
        );
        assert_eq!(
            root_b_spawn[0]["params"]["update"]["child_session_id"],
            "sub-shared"
        );
        assert_eq!(
            root_b_spawn[0]["params"]["update"]["description"],
            "Delegated task"
        );
        assert!(root_b_spawn[0]["params"]["update"].get("persona").is_none());

        // Finishing root-a keeps stable child_session_id even if sessionId is omitted on finish.
        let root_a_finish = bridge.translate(&prime_update(
            "root-a",
            json!([
                {
                    "id": "sub-shared",
                    "status": "done"
                }
            ]),
        ));
        assert_eq!(root_a_finish.len(), 1);
        assert_eq!(root_a_finish[0]["params"]["update"]["status"], "completed");
        assert_eq!(
            root_a_finish[0]["params"]["update"]["child_session_id"],
            "sub-shared"
        );
        assert_eq!(
            root_a_finish[0]["params"]["update"]["attempt_id"],
            root_a_spawn[0]["params"]["update"]["attempt_id"]
        );

        // root-b is unaffected and finishes independently with failed -> error.
        let root_b_finish = bridge.translate(&prime_update(
            "root-b",
            json!([
                {
                    "id": "sub-shared",
                    "status": "failed"
                }
            ]),
        ));
        assert_eq!(root_b_finish.len(), 1);
        assert_eq!(root_b_finish[0]["params"]["sessionId"], "root-b");
        assert_eq!(root_b_finish[0]["params"]["update"]["status"], "failed");
        assert_eq!(
            root_b_finish[0]["params"]["update"]["child_session_id"],
            "sub-shared"
        );
    }

    #[test]
    fn terminal_first_seen_emits_spawn_then_finish() {
        let mut bridge = PrimeSubagentBridge::default();
        let out = bridge.translate(&prime_update(
            "root-term",
            json!([
                {
                    "id": "sub-fast",
                    "sessionId": "sess-fast",
                    "sessionName": "quick check",
                    "status": "cancelled",
                    "tokenCount": 12
                }
            ]),
        ));

        assert_eq!(out.len(), 2);
        let spawn = &out[0]["params"]["update"];
        let finish = &out[1]["params"]["update"];

        assert_eq!(spawn["sessionUpdate"], "subagent_spawned");
        assert_eq!(spawn["subagent_id"], "sub-fast");
        assert_eq!(spawn["child_session_id"], "sub-fast");
        assert_eq!(spawn["persona"], "quick check");
        assert_eq!(spawn["run_in_background"], true);

        assert_eq!(finish["sessionUpdate"], "subagent_finished");
        assert_eq!(finish["subagent_id"], "sub-fast");
        assert_eq!(finish["child_session_id"], "sub-fast");
        assert_eq!(finish["attempt_id"], spawn["attempt_id"]);
        assert_eq!(finish["status"], "cancelled");
        assert_eq!(finish["tokens_used"], 12);
        assert_eq!(finish["duration_ms"], 0);

        // Replaying the terminal-first snapshot emits nothing.
        let replay = bridge.translate(&prime_update(
            "root-term",
            json!([
                {
                    "id": "sub-fast",
                    "status": "cancelled"
                }
            ]),
        ));
        assert!(replay.is_empty());
    }

    #[test]
    fn running_after_terminal_starts_repeat_attempt() {
        let mut bridge = PrimeSubagentBridge::default();

        let attempt1 = bridge.translate(&prime_update(
            "root-retry",
            json!([
                {
                    "id": "sub-1",
                    "sessionId": "sess-1",
                    "sessionName": "first try",
                    "status": "error",
                    "tokenCount": 20
                }
            ]),
        ));
        assert_eq!(attempt1.len(), 2);
        let attempt1_id = attempt1[0]["params"]["update"]["attempt_id"]
            .as_str()
            .expect("attempt 1 id")
            .to_owned();
        assert_eq!(attempt1[1]["params"]["update"]["status"], "failed");
        assert_eq!(attempt1[1]["params"]["update"]["attempt_id"], attempt1_id);

        // Running after terminal begins a new attempt with a distinct attempt_id.
        let attempt2_spawn = bridge.translate(&prime_update(
            "root-retry",
            json!([
                {
                    "id": "sub-1",
                    "sessionId": "sess-2",
                    "sessionName": "second try",
                    "status": "running",
                    "tokenCount": 5
                }
            ]),
        ));
        assert_eq!(attempt2_spawn.len(), 1);
        let spawn2 = &attempt2_spawn[0]["params"]["update"];
        let attempt2_id = spawn2["attempt_id"]
            .as_str()
            .expect("attempt 2 id")
            .to_owned();
        assert_ne!(attempt2_id, attempt1_id);
        assert_eq!(spawn2["subagent_id"], "sub-1");
        assert_eq!(spawn2["child_session_id"], "sub-1");
        assert_eq!(spawn2["persona"], "second try");

        // Duplicate running snapshot within attempt 2 is ignored.
        assert!(
            bridge
                .translate(&prime_update(
                    "root-retry",
                    json!([{ "id": "sub-1", "status": "running", "tokenCount": 30 }])
                ))
                .is_empty()
        );

        // Finishing attempt 2 preserves attempt 2 IDs and updated token count.
        let attempt2_finish = bridge.translate(&prime_update(
            "root-retry",
            json!([
                {
                    "id": "sub-1",
                    "status": "completed"
                }
            ]),
        ));
        assert_eq!(attempt2_finish.len(), 1);
        let fin2 = &attempt2_finish[0]["params"]["update"];
        assert_eq!(fin2["attempt_id"], attempt2_id);
        assert_eq!(fin2["child_session_id"], "sub-1");
        assert_eq!(fin2["status"], "completed");
        assert_eq!(fin2["tokens_used"], 30);
    }

    #[test]
    fn ignores_wrong_metadata_ordinary_notifications_and_invalid_records() {
        let mut bridge = PrimeSubagentBridge::default();

        // Ordinary notification without _meta.
        assert!(
            bridge
                .translate(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "root-1",
                        "update": { "sessionUpdate": "agent_message_chunk", "text": "hello" }
                    }
                }))
                .is_empty()
        );

        // Wrong _meta namespace.
        assert!(
            bridge
                .translate(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "root-1",
                        "update": {
                            "_meta": {
                                "other.vendor": {
                                    "subagents": [{ "id": "sub-1", "status": "running" }]
                                }
                            }
                        }
                    }
                }))
                .is_empty()
        );

        // Wrong method.
        assert!(
            bridge
                .translate(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/prompt",
                    "params": {
                        "sessionId": "root-1",
                        "update": {
                            "_meta": {
                                "ai.primeintellect.prime-agent": {
                                    "subagents": [{ "id": "sub-1", "status": "running" }]
                                }
                            }
                        }
                    }
                }))
                .is_empty()
        );

        // Missing or blank root sessionId.
        assert!(
            bridge
                .translate(&prime_update(
                    "   ",
                    json!([{ "id": "sub-1", "status": "running" }])
                ))
                .is_empty()
        );

        // Non-array subagents.
        assert!(
            bridge
                .translate(&prime_update("root-1", json!({ "id": "sub-1" })))
                .is_empty()
        );

        // Mix of invalid records and one valid record.
        let out = bridge.translate(&prime_update(
            "root-1",
            json!([
                "not-an-object",
                { "status": "running" },
                { "id": "   ", "status": "running" },
                { "id": "sub-bad-status", "status": "pending" },
                { "id": "sub-no-status" },
                { "id": "sub-valid", "status": "running", "sessionName": "ok" }
            ]),
        ));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["params"]["update"]["subagent_id"], "sub-valid");
    }
}
