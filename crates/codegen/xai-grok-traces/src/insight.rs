//! Read-only views over the index for the board's inspector and the failed split. No schema of its own.

use rusqlite::params;

use crate::index::{Result, TraceIndex};
use crate::normalize::{Kind, Role};
use crate::query::SessionRow;

/// Why a session is on the failed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    /// The session itself failed: auth, quota, model, crash, or the harness's `StopFailure`.
    Session,
    /// The session's last tool call merely errored.
    LastCall,
}

/// Text in a session's last line that means the session, not one tool, failed.
fn session_failure_text(now: &str) -> bool {
    let t = now.to_lowercase();
    let has = |s: &str| t.contains(s);
    (has("hit your") && has("limit"))
        || [
            "rate limit", "quota", "credit balance", "api error", "authentication", "unauthorized", "401", "403", "invalid api key",
            "overloaded", "crash", "panicked", "segmentation", "killed",
        ]
        .iter()
        .any(|m| has(m))
        || (has("model") && ["not found", "does not exist", "not exist", "unsupported"].iter().any(|m| has(m)))
}

/// `None` for a session that did not fail. Derived from existing columns only (`failed`, the newest receipt, `now`).
pub fn fail_kind(row: &SessionRow) -> Option<FailKind> {
    let stop_failure = matches!(row.last_receipt_event.as_deref(), Some("StopFailure" | "stop_failure"));
    if !row.failed && !stop_failure {
        return None;
    }
    if stop_failure || row.now.as_deref().is_some_and(session_failure_text) {
        Some(FailKind::Session)
    } else {
        Some(FailKind::LastCall)
    }
}

/// One tool call with its timing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CallStat {
    pub line: i64,
    pub call_id: Option<String>,
    pub tool: String,
    pub what: String,
    pub ts: Option<i64>,
    pub duration_ms: Option<i64>,
    pub is_error: bool,
    pub context_tokens: Option<i64>,
}

/// One message of the chat preview: `role` is `user` or `assistant`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    pub role: String,
    pub text: String,
}

/// A file a session read or changed, with how often.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTouch {
    pub path: String,
    pub reads: usize,
    pub edits: usize,
}

const EDIT_TOOLS: [&str; 9] = ["Edit", "MultiEdit", "Write", "NotebookEdit", "edit", "write", "edit_file", "apply_patch", "str_replace"];
const READ_TOOLS: [&str; 3] = ["Read", "read", "read_file"];

impl TraceIndex {
    /// The last `n` user and assistant messages, oldest first.
    pub fn chat_tail(&self, session_id: &str, n: usize) -> Result<Vec<ChatLine>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT * FROM (SELECT e.role, e.preview, e.line_number FROM trace_events e
             WHERE e.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND e.kind = {} AND e.role IN ({}, {}) AND e.noise = 0 AND e.preview <> ''
             ORDER BY e.line_number DESC LIMIT ?2) ORDER BY 3",
            Kind::Message.code(),
            Role::User.code(),
            Role::Assistant.code()
        ))?;
        let rows = stmt.query_map(params![session_id, n as i64], |r| {
            let role: i64 = r.get(0)?;
            Ok(ChatLine {
                role: Role::from_code(role).map_or("assistant", Role::as_str).to_string(),
                text: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Files the session's read and edit tools named (their compact argument), most edited first.
    pub fn file_touches(&self, session_id: &str) -> Result<Vec<FileTouch>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT ti.name, e.detail FROM trace_events e JOIN trace_names ti ON ti.id = e.title_id
             WHERE e.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND e.kind = {} AND e.role = {} AND e.detail IS NOT NULL AND e.detail <> ''
             ORDER BY e.line_number LIMIT 20000",
            Kind::Tool.code(),
            Role::Tool.code()
        ))?;
        let rows = stmt.query_map([session_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut by_path: std::collections::HashMap<String, FileTouch> = std::collections::HashMap::new();
        for row in rows {
            let (tool, detail) = row?;
            let edit = EDIT_TOOLS.contains(&tool.as_str());
            if !edit && !READ_TOOLS.contains(&tool.as_str()) {
                continue;
            }
            let path = detail.split_whitespace().next().unwrap_or("").to_string();
            if path.is_empty() {
                continue;
            }
            let t = by_path.entry(path.clone()).or_insert_with(|| FileTouch { path, ..Default::default() });
            if edit {
                t.edits += 1;
            } else {
                t.reads += 1;
            }
        }
        let mut out: Vec<FileTouch> = by_path.into_values().collect();
        out.sort_by(|a, b| b.edits.cmp(&a.edits).then(b.reads.cmp(&a.reads)).then(a.path.cmp(&b.path)));
        Ok(out)
    }

    /// The newest `limit` tool calls of a session, oldest first. Duration and error come from the call or its paired result.
    pub fn call_stats(&self, session_id: &str, limit: usize) -> Result<Vec<CallStat>> {
        let sql = format!(
            "SELECT * FROM (SELECT e.line_number, u.call_id, ti.name, COALESCE(NULLIF(e.detail, ''), e.preview), e.timestamp,
               COALESCE(u.duration_ms, (SELECT r.duration_ms FROM trace_event_usage r WHERE r.sk = e.sk AND u.call_id IS NOT NULL
                  AND r.call_id = u.call_id AND r.line_number <> e.line_number AND r.duration_ms IS NOT NULL LIMIT 1)),
               e.is_error,
               u.context_tokens
             FROM trace_events e JOIN trace_names ti ON ti.id = e.title_id
             LEFT JOIN trace_event_usage u ON u.sk = e.sk AND u.line_number = e.line_number
             WHERE e.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND e.kind = {} AND e.role = {}
             ORDER BY e.line_number DESC LIMIT ?2) ORDER BY 1",
            Kind::Tool.code(),
            Role::Tool.code()
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(params![session_id, limit as i64], |r| {
            Ok(CallStat {
                line: r.get(0)?,
                call_id: r.get(1)?,
                tool: r.get(2)?,
                what: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                ts: r.get(4)?,
                duration_ms: r.get(5)?,
                is_error: r.get(6)?,
                context_tokens: r.get(7)?,
            })
        })?;
        let mut calls = dedupe_calls(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        // A result row carries no id of its own: each call takes the first unclaimed result after it.
        if let Some(first) = calls.first().map(|c| c.line) {
            let mut stmt = self.conn().prepare(&format!(
                "SELECT e.line_number, e.is_error FROM trace_events e
                 WHERE e.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND e.role = {} AND e.line_number > ?2 ORDER BY e.line_number",
                Role::ToolResult.code()
            ))?;
            let results: Vec<(i64, bool)> =
                stmt.query_map(params![session_id, first], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            let mut next = 0;
            for c in &mut calls {
                while next < results.len() && results[next].0 <= c.line {
                    next += 1;
                }
                if let Some((_, err)) = results.get(next) {
                    c.is_error |= *err;
                    next += 1;
                }
            }
        }
        Ok(calls)
    }

    /// `(line, context tokens)` for every event that recorded a prompt size, in order. Works on ended sessions.
    pub fn context_curve(&self, session_id: &str) -> Result<Vec<(i64, i64)>> {
        let mut stmt = self.conn().prepare(
            "SELECT u.line_number, u.context_tokens FROM trace_event_usage u
             WHERE u.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND u.context_tokens IS NOT NULL ORDER BY u.line_number",
        )?;
        let rows = stmt.query_map([session_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Claude's `api-request-blob` lines repeat the assistant's tool_use: one call per id, the first line, filled from the repeat.
fn dedupe_calls(all: Vec<CallStat>) -> Vec<CallStat> {
    let mut calls: Vec<CallStat> = Vec::with_capacity(all.len());
    for c in all {
        match c.call_id.as_ref().and_then(|id| calls.iter_mut().find(|k| k.call_id.as_ref() == Some(id))) {
            Some(k) => {
                k.duration_ms = k.duration_ms.or(c.duration_ms);
                k.context_tokens = k.context_tokens.or(c.context_tokens);
                k.is_error |= c.is_error;
            }
            None => calls.push(c),
        }
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_tool_use_is_one_call() {
        let call = |line, id: Option<&str>, ms| CallStat { line, call_id: id.map(str::to_string), duration_ms: ms, ..Default::default() };
        let out = dedupe_calls(vec![call(23, Some("a"), None), call(24, None, None), call(28, Some("a"), Some(40)), call(30, None, None)]);
        assert_eq!(out.iter().map(|c| c.line).collect::<Vec<_>>(), [23, 24, 30]);
        assert_eq!(out[0].duration_ms, Some(40));
    }

    fn failed(now: &str, receipt: Option<&str>) -> SessionRow {
        SessionRow { failed: true, now: Some(now.into()), last_receipt_event: receipt.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn a_limit_message_is_a_session_failure() {
        assert_eq!(fail_kind(&failed("You've hit your Fable limit", None)), Some(FailKind::Session));
        assert_eq!(fail_kind(&failed("API Error: 401 invalid", None)), Some(FailKind::Session));
    }

    #[test]
    fn stop_failure_is_a_session_failure_even_when_not_flagged() {
        let r = SessionRow { last_receipt_event: Some("StopFailure".into()), ..Default::default() };
        assert_eq!(fail_kind(&r), Some(FailKind::Session));
    }

    #[test]
    fn a_plain_tool_error_is_the_last_call() {
        assert_eq!(fail_kind(&failed("Bash: cargo build", Some("PostToolUseFailure"))), Some(FailKind::LastCall));
        assert_eq!(fail_kind(&SessionRow::default()), None);
    }
}
