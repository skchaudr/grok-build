//! The agent sessions of one run, for the sessions list: one row for each session its steps ran
//! in, with the agent and the model of that session. Steps that shared a session on one model
//! are one row. Read from the run folder alone, without its trace.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::acpx::bundle::{self, AgentSettings};

/// A row's title names this many of its steps; the rest are counted.
const STEPS_NAMED: usize = 3;

/// One agent session of a run.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct StepSession {
    /// Unique within the run, and the same on every read.
    pub key: String,
    /// The id its event log is replayed under.
    pub session_id: String,
    /// The agent's own id for the session, when the run recorded it; it matches an acpx record.
    pub acp_session_id: String,
    pub agent: String,
    pub model: String,
    /// The steps that ran in it, in order.
    pub steps: Vec<String>,
    pub events: PathBuf,
    /// Whether `events` was on disk when the run was read.
    pub has_events: bool,
    pub started_ms: i64,
    pub last_used_ms: i64,
    /// The session of the step that is running, if the run is live.
    pub running: bool,
    handle: String,
}

impl StepSession {
    fn add_step(&mut self, node: String) {
        if !self.steps.contains(&node) {
            self.steps.push(node);
        }
    }

    /// `Hub Build · review`: the run and the steps this session did.
    pub(super) fn title(&self, run_title: &str, rows_in_run: usize) -> String {
        if !self.steps.is_empty() {
            let mut steps = self
                .steps
                .iter()
                .take(STEPS_NAMED)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            if self.steps.len() > STEPS_NAMED {
                steps.push_str(&format!(" +{}", self.steps.len() - STEPS_NAMED));
            }
            format!("{run_title} \u{00B7} {steps}")
        } else if rows_in_run > 1 {
            format!("{run_title} \u{00B7} {}", self.session_id)
        } else {
            run_title.to_string()
        }
    }
}

/// What one run adds to the sessions list.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct RunSessions {
    pub rows: Vec<StepSession>,
    /// The acpx records the run bound its sessions to.
    pub records: Vec<String>,
}

/// An event log the run folder names or holds.
struct Log {
    id: String,
    handle: String,
    agent: String,
    events: PathBuf,
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

fn fill(slot: &mut String, value: String) {
    if slot.is_empty() {
        *slot = value;
    }
}

/// A time in milliseconds; 0 when the key is missing or is not a time.
fn ts_ms(value: &Value, key: &str) -> i64 {
    let Some(at) = value.get(key) else {
        return 0;
    };
    at.as_str()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.timestamp_millis())
        .or_else(|| at.as_i64())
        .unwrap_or(0)
}

/// Whether an agent runs this step: None when the flow file does not know the step.
fn agent_node(
    flow: Option<&Value>,
    asked: &std::collections::HashMap<String, AgentSettings>,
    node: &str,
) -> Option<bool> {
    let entry = flow?.get("nodes")?.get(node)?;
    let acp = entry.get("nodeType").and_then(Value::as_str) == Some("acp");
    let named = asked.get(node).is_some_and(|wanted| wanted.agent.is_some() || wanted.model.is_some());
    Some(acp || named)
}

/// The logs the manifest names, then those in `sessions/` it does not name.
fn logs(dir: &Path, manifest: Option<&Value>) -> Vec<Log> {
    let mut out: Vec<Log> = Vec::new();
    let named = manifest.and_then(|manifest| manifest.get("sessions")).and_then(Value::as_array);
    for session in named.into_iter().flatten() {
        let Some(id) = text(session, "id") else {
            continue;
        };
        let events = match text(session, "eventsPath") {
            Some(path) => dir.join(path),
            None => dir.join("sessions").join(&id).join("events.ndjson"),
        };
        out.push(Log {
            id,
            handle: text(session, "handle").unwrap_or_default(),
            agent: text(session, "agentName").unwrap_or_default(),
            events,
        });
    }
    for (id, events) in super::run_session_logs(dir) {
        if !out.iter().any(|log| log.id == id || log.events == events) {
            out.push(Log { id, handle: String::new(), agent: String::new(), events });
        }
    }
    out
}

/// The sessions of the run in `dir`. Empty when no agent ran in it and it holds no event log.
pub(super) fn load(dir: &Path) -> RunSessions {
    let asked = bundle::node_settings(dir);
    let ran = bundle::step_settings(dir);
    let flow = read_json(&dir.join("flow.json"));
    let projections = dir.join("projections");
    let mut rows: Vec<StepSession> = Vec::new();
    // The row of the last step, while that step has not finished.
    let mut running: Option<usize> = None;

    let steps = read_json(&projections.join("steps.json"));
    let steps = steps
        .as_ref()
        .and_then(|steps| steps.as_array().or_else(|| steps.get("steps").and_then(Value::as_array)));
    for step in steps.into_iter().flatten() {
        running = None;
        let Some(attempt) = text(step, "attemptId") else {
            continue;
        };
        let node = text(step, "nodeId").unwrap_or_else(|| attempt.clone());
        let conversation = step
            .get("trace")
            .and_then(|trace| trace.get("conversation"))
            .and_then(|conversation| text(conversation, "sessionId"));
        let settings = ran.get(&attempt).cloned().unwrap_or_default();
        // A shell step has no agent, no session and no conversation.
        if conversation.is_none()
            && settings == AgentSettings::default()
            && agent_node(flow.as_ref(), &asked, &node) != Some(true)
        {
            continue;
        }
        let wanted = asked.get(&node).cloned().unwrap_or_default();
        let agent = settings.agent.or(wanted.agent).unwrap_or_default();
        let model = settings.model.or(wanted.model).unwrap_or_default();
        let handle = settings.handle.or(wanted.handle).unwrap_or_default();
        let acp = settings.acp_session_id.unwrap_or_default();
        let session_id = conversation
            .or_else(|| some(&acp))
            .or_else(|| some(&handle))
            .unwrap_or(attempt);
        let started = ts_ms(step, "startedAt");
        let finished = ts_ms(step, "finishedAt");
        let found = rows.iter().position(|row| row.session_id == session_id && row.model == model);
        let at = match found {
            Some(at) => at,
            None => {
                rows.push(StepSession {
                    session_id,
                    model,
                    started_ms: started,
                    ..StepSession::default()
                });
                rows.len() - 1
            }
        };
        let row = &mut rows[at];
        row.add_step(node);
        fill(&mut row.agent, agent);
        fill(&mut row.acp_session_id, acp);
        fill(&mut row.handle, handle);
        row.last_used_ms = row.last_used_ms.max(finished).max(started);
        if finished == 0 {
            running = Some(at);
        }
    }

    // A running step is often not in steps.json yet; the flow file says who it asked for.
    let live = read_json(&projections.join("live.json"));
    let current = live.as_ref().and_then(|live| text(live, "currentNode"));
    let mut no_agent_runs = false;
    if running.is_none()
        && let Some(node) = current
    {
        match agent_node(flow.as_ref(), &asked, &node) {
            Some(true) => {
                let wanted = asked.get(&node).cloned().unwrap_or_default();
                let model = wanted.model.unwrap_or_default();
                let handle = wanted.handle.unwrap_or_default();
                let found = rows.iter().rposition(|row| {
                    row.steps.contains(&node)
                        || (row.model == model
                            && !handle.is_empty()
                            && (row.handle == handle || row.session_id == handle))
                });
                let at = found.unwrap_or_else(|| {
                    rows.push(StepSession {
                        session_id: if handle.is_empty() { node.clone() } else { handle.clone() },
                        agent: wanted.agent.unwrap_or_default(),
                        model,
                        handle,
                        ..StepSession::default()
                    });
                    rows.len() - 1
                });
                rows[at].add_step(node);
                running = Some(at);
            }
            Some(false) => no_agent_runs = true,
            None => {}
        }
    }

    let manifest = read_json(&dir.join("manifest.json"));
    let logs = logs(dir, manifest.as_ref());
    let mut claimed = vec![false; logs.len()];
    for row in &mut rows {
        let found = logs.iter().position(|log| {
            log.id == row.session_id
                || (!row.acp_session_id.is_empty() && log.id == row.acp_session_id)
                || (!row.handle.is_empty() && (log.handle == row.handle || log.id == row.handle))
        });
        match found {
            Some(at) => {
                claimed[at] = true;
                row.events = logs[at].events.clone();
                fill(&mut row.agent, logs[at].agent.clone());
            }
            None => {
                row.events = dir.join("sessions").join(&row.session_id).join("events.ndjson");
            }
        }
    }
    // A log no step is known for is still a session of the run.
    for (log, _) in logs.into_iter().zip(claimed).filter(|(_, claimed)| !claimed) {
        if log.events.is_file() {
            rows.push(StepSession {
                session_id: log.id,
                agent: log.agent,
                handle: log.handle,
                events: log.events,
                ..StepSession::default()
            });
        }
    }

    // Nothing says which step runs: the session used last is the one.
    if running.is_none() && !no_agent_runs {
        running = rows
            .iter()
            .enumerate()
            .max_by_key(|(_, row)| row.last_used_ms)
            .map(|(at, _)| at);
    }
    if let Some(at) = running {
        rows[at].running = true;
    }

    let ids: Vec<String> = rows.iter().map(|row| row.session_id.clone()).collect();
    for row in &mut rows {
        let shared = ids.iter().filter(|id| **id == row.session_id).count() > 1;
        row.key = if shared {
            format!("{}:{}", row.session_id, row.model)
        } else {
            row.session_id.clone()
        };
        row.has_events = row.events.is_file();
    }
    RunSessions { rows, records: bundle::session_record_ids(dir) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn agent_step(attempt: &str, node: &str, handle: &str, model: &str) -> Value {
        serde_json::json!({
            "attemptId": attempt,
            "nodeId": node,
            "nodeType": "acp",
            "outcome": "ok",
            "startedAt": "2025-03-01T10:00:00Z",
            "finishedAt": "2025-03-01T10:00:30Z",
            "session": {
                "agentName": "claude",
                "handle": handle,
                "requestedSettings": { "model": model }
            }
        })
    }

    #[test]
    fn steps_that_shared_a_session_are_one_row_and_a_shell_step_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("projections")).unwrap();
        let steps = serde_json::json!([
            agent_step("scout#1", "scout", "work", "sonnet"),
            agent_step("apply#1", "apply", "work", "sonnet"),
            {
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:31Z",
                "finishedAt": "2025-03-01T10:00:40Z"
            },
            agent_step("build#1", "build", "build", "fable"),
        ]);
        fs::write(dir.join("projections").join("steps.json"), steps.to_string()).unwrap();

        let found = load(dir);
        let rows: Vec<(&str, &str, &str, Vec<&str>)> = found
            .rows
            .iter()
            .map(|row| {
                (
                    row.key.as_str(),
                    row.agent.as_str(),
                    row.model.as_str(),
                    row.steps.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("work", "claude", "sonnet", vec!["scout", "apply"]),
                ("build", "claude", "fable", vec!["build"]),
            ]
        );
        assert_eq!(found.rows[0].title("Hub Build", 2), "Hub Build \u{00B7} scout, apply");
        // Every step has finished, so the one used last would be the live one.
        assert_eq!(found.rows.iter().filter(|row| row.running).count(), 1);
        assert!(found.rows.iter().all(|row| !row.has_events));
    }

    #[test]
    fn a_session_two_models_ran_in_is_a_row_for_each_with_its_own_key() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("projections")).unwrap();
        let steps = serde_json::json!([
            agent_step("build#1", "build", "main", "fable"),
            agent_step("review#1", "review", "main", "opus"),
        ]);
        fs::write(dir.join("projections").join("steps.json"), steps.to_string()).unwrap();
        let found = load(dir);
        let keys: Vec<&str> = found.rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, vec!["main:fable", "main:opus"]);
    }
}
