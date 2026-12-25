//! The agents a workflow step started for itself, as the run folder records them.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;

use super::bundle::{NodeKind, Run, RunStatus, parse_ts};
use crate::views::traces_modal::fmt_age;

/// Relative to the run folder.
pub const AGENTS_FILE: &str = "projections/agents.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Running,
    Completed,
    Failed,
    /// Its step ended without saying how the agent did.
    Stopped,
}

impl AgentStatus {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Completed => "✓",
            Self::Failed => "✗",
            Self::Stopped => "⊘",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepAgent {
    pub node_id: String,
    pub attempt_id: String,
    /// Names the agent within its attempt.
    pub key: String,
    pub label: String,
    /// The program that writes the transcript, as the traces index names it.
    pub source: String,
    pub session_id: String,
    pub cwd: Option<String>,
    pub transcript: PathBuf,
    pub status: AgentStatus,
    /// The last thing it said.
    pub line: String,
    /// When its last update was recorded.
    pub at_ms: Option<i64>,
}

impl StepAgent {
    /// When it last wrote: its transcript's own time, else its last update's.
    pub fn last_wrote_ms(&self) -> Option<i64> {
        std::fs::metadata(&self.transcript)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_millis() as i64)
            .or(self.at_ms)
    }

    /// "now", "12s ago", "3m ago"; empty when nothing says when.
    pub fn age(&self, now_ms: i64) -> String {
        match self.last_wrote_ms().map(|at| fmt_age(now_ms.saturating_sub(at))) {
            Some(age) if age == "now" => age,
            Some(age) => format!("{age} ago"),
            None => String::new(),
        }
    }
}

fn parse(value: &Value) -> Option<StepAgent> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let key = text("key");
    let label = Some(text("label")).filter(|label| !label.trim().is_empty()).unwrap_or_else(|| key.clone());
    Some(StepAgent {
        node_id: Some(text("nodeId")).filter(|id| !id.is_empty())?,
        attempt_id: text("attemptId"),
        key,
        label,
        source: Some(text("source")).filter(|source| !source.is_empty()).unwrap_or_else(|| "claude".to_string()),
        session_id: text("sessionId"),
        cwd: Some(text("cwd")).filter(|cwd| !cwd.is_empty()),
        transcript: PathBuf::from(text("transcript")),
        status: match text("status").as_str() {
            "completed" => AgentStatus::Completed,
            "failed" => AgentStatus::Failed,
            _ => AgentStatus::Running,
        },
        line: text("line"),
        at_ms: parse_ts(&text("at")),
    })
}

/// Every agent the run's steps started. Empty for a run that started none.
pub fn load(run: &Run) -> Vec<StepAgent> {
    let Some(entries) = std::fs::read(run.summary.dir.join(AGENTS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.as_array().cloned())
    else {
        return Vec::new();
    };
    let mut agents: Vec<StepAgent> = entries.iter().filter_map(parse).collect();
    for agent in &mut agents {
        // An agent does not outlive its step.
        let over = !matches!(run.summary.status, RunStatus::Running | RunStatus::Waiting)
            || run.steps.iter().any(|step| step.attempt_id == agent.attempt_id && step.finished_ms > 0);
        if over && agent.status == AgentStatus::Running {
            agent.status = AgentStatus::Stopped;
        }
    }
    agents
}

/// The agents of one finished attempt.
pub fn of_attempt(agents: &[StepAgent], attempt_id: &str) -> Vec<StepAgent> {
    agents.iter().filter(|agent| agent.attempt_id == attempt_id).cloned().collect()
}

/// The agents of a node's attempt that has no step record yet.
pub fn of_live_node(agents: &[StepAgent], run: &Run, node_id: &str) -> Vec<StepAgent> {
    let mut live: Vec<StepAgent> = agents
        .iter()
        .filter(|agent| agent.node_id == node_id)
        .filter(|agent| !run.steps.iter().any(|step| step.attempt_id == agent.attempt_id))
        .cloned()
        .collect();
    // An attempt that was cut off leaves no step record either: the newest attempt is the running one.
    let newest = live.iter().max_by_key(|agent| agent.at_ms).map(|agent| agent.attempt_id.clone());
    live.retain(|agent| Some(&agent.attempt_id) == newest.as_ref());
    live
}

/// Changes whenever the drawn list would.
pub fn stamp(agents: &[StepAgent], now_ms: i64) -> Vec<String> {
    agents
        .iter()
        .map(|agent| {
            format!("{} {} {} {} {}", agent.attempt_id, agent.key, agent.status.glyph(), agent.age(now_ms), agent.line)
        })
        .collect()
}

/// A step of this kind runs code: with no agents of its own it has nothing to read as a conversation.
pub fn runs_code(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Action | NodeKind::Compute)
}
