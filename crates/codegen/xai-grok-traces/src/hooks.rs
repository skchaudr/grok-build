//! The hooks that ran around one tool call, read on demand. No schema of its own.
//!
//! Claude writes each hook run into its transcript as an `attachment` line (`hookName`, `toolUseID`, `exitCode`,
//! `stdout`, `stderr`, `durationMs`; the numbers are strings). Grok's `hook_execution` batches (`runs[].status`) sit in
//! its session lines. Pi, dpi and the rest give only receipts: the call's start and end with the end's duration.
//! A harness with none of these gives no runs.

use rusqlite::params;
use serde_json::Value;

use crate::index::{Result, TraceIndex};

/// Attachment lines read after a call before giving up on finding its hooks.
const WINDOW: i64 = 40;
/// Output kept per hook run.
const OUTPUT_CHARS: usize = 8 * 1024;

/// One hook run (or, for a receipt-only harness, one end receipt).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HookRun {
    pub name: String,
    /// `PreToolUse`, `PostToolUse`, `tool_execution_end`…
    pub event: String,
    pub ok: bool,
    pub ms: Option<i64>,
    pub exit_code: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    /// The command the hook ran, when the harness records it.
    pub command: String,
}

/// `(runs, total ms, any failed)`.
pub fn hook_summary(runs: &[HookRun]) -> (usize, i64, bool) {
    (runs.len(), runs.iter().filter_map(|r| r.ms).sum(), runs.iter().any(|r| !r.ok))
}

fn clip(s: &str) -> String {
    s.chars().take(OUTPUT_CHARS).collect()
}

/// A number that Claude writes as a string (`"39"`) or as a number.
fn num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// The run an `attachment` line records for `call_id`, when it is a hook's.
pub(crate) fn claude_attachment(raw: &str, call_id: &str) -> Option<HookRun> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let a = v.get("attachment")?;
    let kind = a["type"].as_str()?;
    if !kind.starts_with("hook_") || a["toolUseID"].as_str() != Some(call_id) {
        return None;
    }
    let exit_code = num(&a["exitCode"]);
    Some(HookRun {
        name: a["hookName"].as_str().or_else(|| a["command"].as_str()).unwrap_or("hook").to_string(),
        event: a["hookEvent"].as_str().unwrap_or_default().to_string(),
        ok: kind == "hook_success" && exit_code.unwrap_or(0) == 0,
        ms: num(&a["durationMs"]),
        exit_code,
        stdout: clip(a["stdout"].as_str().unwrap_or_default()),
        stderr: clip(a["stderr"].as_str().unwrap_or_default()),
        command: a["command"].as_str().unwrap_or_default().to_string(),
    })
}

/// The runs of one `hook_execution` batch for `tool` (grok): `{event_name, tool_name, runs:[{name, status:{status, elapsed_ms}}]}`.
pub(crate) fn grok_batch(raw: &str, tool: &str) -> Vec<HookRun> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    // The batch may sit under a wrapper (`update`, `params`); find the object that has `runs`.
    fn find<'a>(v: &'a Value) -> Option<&'a Value> {
        if v.get("runs").is_some_and(Value::is_array) && v.get("event_name").is_some() {
            return Some(v);
        }
        v.as_object()?.values().find_map(find)
    }
    let Some(b) = find(&v) else { return Vec::new() };
    if !b["tool_name"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(tool)) {
        return Vec::new();
    }
    let event = b["event_name"].as_str().unwrap_or_default();
    b["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let status = &r["status"];
            let word = status["status"].as_str().or_else(|| status.as_str()).unwrap_or_default();
            HookRun {
                name: r["name"].as_str().unwrap_or("hook").to_string(),
                event: event.to_string(),
                ok: matches!(word, "success" | "completed" | "ok" | "blocked"),
                ms: num(&status["elapsed_ms"]).or_else(|| num(&r["elapsed_ms"])),
                stderr: if word == "failed" { clip(status["error"].as_str().unwrap_or_default()) } else { String::new() },
                ..Default::default()
            }
        })
        .collect()
}

impl TraceIndex {
    /// The hooks around one call of `session_id`: `call_id` and `call_line` locate it, `tool` pairs grok's batches.
    /// Reads at most [`WINDOW`] lines after the call, so call it for rows being looked at, not for a whole session.
    pub fn hook_runs(&self, session_id: &str, call_id: Option<&str>, call_line: i64, tool: &str) -> Result<Vec<HookRun>> {
        let source: Option<String> = self
            .conn()
            .query_row("SELECT source_id FROM trace_sessions WHERE id = ?1", [session_id], |r| r.get(0))
            .ok();
        let source = source.as_deref().unwrap_or_default();
        let mut out = Vec::new();
        match source {
            "claude" if call_line >= 0 => {
                let Some(call_id) = call_id else { return Ok(out) };
                for line in self.noise_lines(session_id, "attachment", call_line)? {
                    if let Some(raw) = self.raw_line(session_id, line)?
                        && let Some(run) = claude_attachment(&raw, call_id)
                    {
                        out.push(run);
                    }
                }
            }
            "grok" if call_line >= 0 => {
                for line in self.noise_lines(session_id, "hook_execution", call_line)? {
                    if let Some(raw) = self.raw_line(session_id, line)? {
                        out.extend(grok_batch(&raw, tool));
                    }
                }
            }
            "claude" | "grok" | "codex" => {}
            _ => {
                let Some(call_id) = call_id else { return Ok(out) };
                for r in self.call_receipts(session_id, call_id)? {
                    // Only the end carries a duration; the start has nothing a reader needs.
                    if r.duration_ms.is_some() {
                        out.push(HookRun { name: r.tool.clone().unwrap_or_else(|| r.event.clone()), event: r.event, ok: r.is_error != Some(true), ms: r.duration_ms, ..Default::default() });
                    }
                }
            }
        }
        Ok(out)
    }

    /// Up to [`WINDOW`] lines of record type `event_type` at or after `from`, oldest first.
    fn noise_lines(&self, session_id: &str, event_type: &str, from: i64) -> Result<Vec<i64>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT e.line_number FROM trace_events e JOIN trace_names ty ON ty.id = e.type_id
             WHERE e.sk = (SELECT sk FROM trace_sessions WHERE id = ?1) AND ty.name = ?2 AND e.line_number >= ?3
             ORDER BY e.line_number LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![session_id, event_type, from, WINDOW], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_attachment_is_a_run_for_its_call_only() {
        let raw = r#"{"type":"attachment","attachment":{"type":"hook_success","hookName":"PreToolUse:Bash","hookEvent":"PreToolUse","toolUseID":"t1","exitCode":"0","stdout":"ok","stderr":"","durationMs":"39","command":"rtk"}}"#;
        let run = claude_attachment(raw, "t1").expect("run");
        assert_eq!((run.name.as_str(), run.ms, run.ok, run.exit_code), ("PreToolUse:Bash", Some(39), true, Some(0)));
        assert_eq!(run.stdout, "ok");
        assert_eq!(claude_attachment(raw, "t2"), None);
        assert_eq!(claude_attachment(r#"{"type":"attachment","attachment":{"type":"file","toolUseID":"t1"}}"#, "t1"), None);
    }

    #[test]
    fn a_failed_claude_hook_is_not_ok() {
        let raw = r#"{"attachment":{"type":"hook_non_blocking_error","hookName":"h","toolUseID":"t1","exitCode":"2","stderr":"boom","durationMs":7}}"#;
        let run = claude_attachment(raw, "t1").expect("run");
        assert!(!run.ok);
        assert_eq!((run.exit_code, run.ms, run.stderr.as_str()), (Some(2), Some(7), "boom"));
        assert_eq!(hook_summary(&[run]), (1, 7, true));
    }

    #[test]
    fn a_grok_batch_pairs_by_tool_and_reads_each_run() {
        let raw = r#"{"update":{"event_name":"post_tool_use","tool_name":"Bash","runs":[{"name":"fmt","status":{"status":"success","elapsed_ms":12}},{"name":"lint","status":{"status":"failed","elapsed_ms":40}}]}}"#;
        let runs = grok_batch(raw, "bash");
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].ok, runs[0].ms), (true, Some(12)));
        assert_eq!((runs[1].ok, runs[1].ms), (false, Some(40)));
        assert!(grok_batch(raw, "Edit").is_empty());
        assert!(grok_batch("not json", "Bash").is_empty());
    }

    /// A Claude transcript with one Bash call and two hook attachments for it, one for another call, scanned into a tempdir index.
    fn claude_index() -> (tempfile::TempDir, TraceIndex, String) {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("claude/-w");
        std::fs::create_dir_all(&proj).unwrap();
        let lines = [
            r#"{"type":"user","timestamp":"2026-10-01T00:00:01Z","cwd":"/w","message":{"role":"user","content":"run it"}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:02Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"attachment","timestamp":"2026-10-01T00:00:02Z","attachment":{"type":"hook_success","hookName":"PreToolUse:Bash","hookEvent":"PreToolUse","toolUseID":"t1","exitCode":"0","stdout":"fine","stderr":"","durationMs":"12","command":"rtk"}}"#,
            r#"{"type":"attachment","timestamp":"2026-10-01T00:00:02Z","attachment":{"type":"hook_non_blocking_error","hookName":"PostToolUse:Bash","hookEvent":"PostToolUse","toolUseID":"t1","exitCode":"1","stdout":"","stderr":"no good","durationMs":"30","command":"lint"}}"#,
            r#"{"type":"attachment","timestamp":"2026-10-01T00:00:02Z","attachment":{"type":"hook_success","hookName":"PreToolUse:Edit","hookEvent":"PreToolUse","toolUseID":"other","exitCode":"0","durationMs":"5"}}"#,
            r#"{"type":"user","timestamp":"2026-10-01T00:00:03Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"a"}]}}"#,
        ];
        std::fs::write(proj.join("11111111-2222-3333-4444-555555555555.jsonl"), lines.join("\n") + "\n").unwrap();
        let roots = [crate::Root { id: "claude-projects".into(), source: "claude".into(), path: tmp.path().join("claude"), format: crate::Format::Jsonl, file_name: None }];
        let mut index = TraceIndex::open(&tmp.path().join("idx/t.sqlite")).unwrap();
        index.scan(&roots).unwrap();
        let id = index.list_sessions(&Default::default()).unwrap().remove(0).id;
        (tmp, index, id)
    }

    #[test]
    fn hook_runs_read_a_calls_attachments_from_the_transcript() {
        let (_tmp, index, id) = claude_index();
        let call = index.list_events(&id, &Default::default()).unwrap().into_iter().find(|e| e.kind == "tool" && e.role.as_deref() == Some("tool")).expect("call");
        let runs = index.hook_runs(&id, Some("t1"), call.line, "Bash").unwrap();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!((runs[0].name.as_str(), runs[0].ok, runs[0].ms), ("PreToolUse:Bash", true, Some(12)));
        assert_eq!((runs[1].ok, runs[1].stderr.as_str()), (false, "no good"));
        assert_eq!(hook_summary(&runs), (2, 42, true));
        assert!(index.hook_runs(&id, Some("nope"), call.line, "Bash").unwrap().is_empty());
        assert!(index.hook_runs("missing", Some("t1"), 0, "Bash").unwrap().is_empty());
    }
}
