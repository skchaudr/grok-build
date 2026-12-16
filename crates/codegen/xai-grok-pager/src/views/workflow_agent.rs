//! Agent handoff for a selected workflow definition or run step.
//!
//! Builds a short draft prompt (identity + context + the operator's question) for the agent
//! composer, and resolves the worker session to replay for a step. Pure: the integrator routes
//! the result and owns all I/O. Nothing here sends anything.

use std::path::Path;

use crate::acpx::bundle::{NodeKind, Outcome, Run, RunStatus, Step};
use crate::views::acpx_modal::ReplayRequest;

const REDACTED: &str = "[redacted]";
/// Longest free-text detail (error, status) carried into the draft.
const DETAIL_MAX_CHARS: usize = 240;
const NAME_MAX_CHARS: usize = 120;
const DEFAULT_QUESTION: &str = "What happened here, and what should I do next?";

/// Draft prompt for handing the selected workflow (and optionally a run and one of its steps) to
/// an agent. The question comes last so the operator can edit it in the composer before sending.
///
/// Carries identity and status only: step prompts, raw output and transcripts are never included,
/// and free-text details are clipped and scrubbed of secret-looking values.
pub fn agent_prompt(
    workflow: &str,
    source: Option<&Path>,
    run: Option<&Run>,
    step: Option<usize>,
    question: &str,
) -> String {
    let mut lines: Vec<String> = Vec::new();

    let name = one_line(workflow, NAME_MAX_CHARS);
    let name = match (name.is_empty(), run) {
        (false, _) => name,
        (true, Some(run)) if !run.summary.flow_name.trim().is_empty() => {
            one_line(&run.summary.flow_name, NAME_MAX_CHARS)
        }
        _ => "(unnamed workflow)".to_string(),
    };
    lines.push(format!("Workflow: {name}"));
    match source {
        Some(path) => lines.push(format!("Definition: {}", path.display())),
        None => lines.push("Definition: source file not resolved".to_string()),
    }

    match run {
        Some(run) => {
            push_run(&mut lines, run);
            if let Some(idx) = step {
                match run.steps.get(idx) {
                    Some(s) => push_step(&mut lines, s, idx, run.steps.len()),
                    None => lines.push(format!(
                        "Step: #{} not found (run has {} steps)",
                        idx + 1,
                        run.steps.len()
                    )),
                }
            }
        }
        None => {
            if let Some(idx) = step {
                lines.push(format!("Step: #{} of the definition", idx + 1));
            }
        }
    }

    let hint = match (run.is_some(), source.is_some()) {
        (true, _) => {
            "Transcripts and step output are not included; read them from the run directory if you need them."
        }
        (false, true) => "Read the definition file before answering.",
        (false, false) => "Locate the workflow definition before answering.",
    };

    let question = question.trim();
    let question = if question.is_empty() {
        DEFAULT_QUESTION
    } else {
        question
    };

    format!("{}\n\n{hint}\n\nQuestion:\n{question}", lines.join("\n"))
}

/// Replay request for the worker session that ran `step`, limited to that step's event range.
/// `None` when the step is out of range, had no conversation, or its session has no event log.
pub fn replay(run: &Run, step: usize) -> Option<ReplayRequest> {
    let s = run.steps.get(step)?;
    let conv = s.conversation.as_ref()?;
    let events_path = run.session_events_path(&conv.session_id)?;
    Some(ReplayRequest {
        events_path: events_path.to_path_buf(),
        range: Some((conv.event_start_seq, conv.event_end_seq)),
        session_id: conv.session_id.clone(),
        title: format!("{} › {}", run.summary.title, s.node_id),
    })
}

fn push_run(lines: &mut Vec<String>, run: &Run) {
    let summary = &run.summary;
    let title = one_line(&summary.title, NAME_MAX_CHARS);
    if title.is_empty() {
        lines.push(format!(
            "Run: {} ({})",
            summary.run_id,
            status_label(summary.status)
        ));
    } else {
        lines.push(format!(
            "Run: {title} ({}, {})",
            summary.run_id,
            status_label(summary.status)
        ));
    }
    lines.push(format!("Run directory: {}", summary.dir.display()));
    if let Some(node) = summary
        .current_node
        .as_deref()
        .filter(|n| !n.trim().is_empty())
    {
        lines.push(format!("Current node: {}", one_line(node, NAME_MAX_CHARS)));
    }
    if let Some(waiting) = summary
        .waiting_on
        .as_deref()
        .filter(|w| !w.trim().is_empty())
    {
        lines.push(format!("Waiting on: {}", one_line(waiting, NAME_MAX_CHARS)));
    }
    if let Some(detail) = summary
        .status_detail
        .as_deref()
        .filter(|d| !d.trim().is_empty())
    {
        lines.push(format!(
            "Status detail: {}",
            one_line(detail, DETAIL_MAX_CHARS)
        ));
    }
    if let Some(error) = summary.error.as_deref().filter(|e| !e.trim().is_empty()) {
        lines.push(format!("Run error: {}", one_line(error, DETAIL_MAX_CHARS)));
    }
}

fn push_step(lines: &mut Vec<String>, step: &Step, idx: usize, total: usize) {
    let mut facts = vec![
        kind_label(step.kind).to_string(),
        outcome_label(step.outcome).to_string(),
    ];
    if !step.attempt_id.trim().is_empty() {
        facts.push(format!(
            "attempt {}",
            one_line(&step.attempt_id, NAME_MAX_CHARS)
        ));
    }
    if let Some(agent) = step.agent_name.as_deref().filter(|a| !a.trim().is_empty()) {
        facts.push(format!("agent {}", one_line(agent, NAME_MAX_CHARS)));
    }
    if let Some(duration) = duration_label(step.started_ms, step.finished_ms) {
        facts.push(duration);
    }
    lines.push(format!(
        "Step: #{} of {total}, {} ({})",
        idx + 1,
        one_line(&step.node_id, NAME_MAX_CHARS),
        facts.join(", ")
    ));
    if let Some(conv) = step.conversation.as_ref() {
        lines.push(format!(
            "Worker session: {} (events {}-{})",
            conv.session_id, conv.event_start_seq, conv.event_end_seq
        ));
    }
    if let Some(error) = step.error.as_deref().filter(|e| !e.trim().is_empty()) {
        lines.push(format!("Step error: {}", one_line(error, DETAIL_MAX_CHARS)));
    }
}

fn status_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Running => "running",
        RunStatus::Waiting => "waiting",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::TimedOut => "timed out",
        RunStatus::Unknown => "status unknown",
    }
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Acp => "acp",
        NodeKind::Action => "action",
        NodeKind::Compute => "compute",
        NodeKind::Checkpoint => "checkpoint",
        NodeKind::Unknown => "unknown kind",
    }
}

fn outcome_label(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Ok => "ok",
        Outcome::TimedOut => "timed out",
        Outcome::Failed => "failed",
        Outcome::Cancelled => "cancelled",
        Outcome::Unknown => "outcome unknown",
    }
}

fn duration_label(started_ms: i64, finished_ms: i64) -> Option<String> {
    if started_ms <= 0 || finished_ms < started_ms {
        return None;
    }
    let ms = finished_ms - started_ms;
    Some(if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1_000.0)
    } else {
        format!("{}m{:02}s", ms / 60_000, (ms % 60_000) / 1_000)
    })
}

/// Collapse to one line, scrub secret-looking values, and clip to `max_chars`.
fn one_line(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut redact_next = false;
    for word in text.split_whitespace() {
        let scrubbed = scrub_word(word, &mut redact_next);
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&scrubbed);
    }
    if out.chars().count() > max_chars {
        let mut clipped: String = out.chars().take(max_chars.saturating_sub(1)).collect();
        clipped.push('…');
        return clipped;
    }
    out
}

fn scrub_word(word: &str, redact_next: &mut bool) -> String {
    let lower = word.to_ascii_lowercase();
    let is_scheme = lower == "bearer" || lower == "basic";
    if *redact_next {
        // "Authorization: Bearer <value>": the scheme is not the secret, the word after it is.
        if !is_scheme {
            *redact_next = false;
            return REDACTED.to_string();
        }
        return word.to_string();
    }
    if lower == "bearer" {
        *redact_next = true;
        return word.to_string();
    }
    if word.contains("://") && word.contains('@') {
        return REDACTED.to_string();
    }
    if let Some(pos) = word.find(|c| c == '=' || c == ':') {
        // ASCII lowercasing keeps byte offsets aligned with `word`.
        if is_secret_key(&lower[..pos]) {
            let value = word[pos + 1..].trim_matches(is_wrapper);
            if value.is_empty() {
                *redact_next = true;
                return word.to_string();
            }
            return format!("{}{REDACTED}", &word[..=pos]);
        }
    }
    if looks_like_secret(word.trim_matches(is_wrapper)) {
        return REDACTED.to_string();
    }
    word.to_string()
}

fn is_wrapper(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
    )
}

fn is_secret_key(key: &str) -> bool {
    const KEYS: [&str; 12] = [
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "authorization",
        "credential",
        "private_key",
        "access_key",
        "cookie",
    ];
    KEYS.iter().any(|k| key.contains(k))
}

fn looks_like_secret(bare: &str) -> bool {
    const PREFIXES: [&str; 11] = [
        "sk-",
        "xai-",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "eyJ",
    ];
    if bare.len() >= 16 && PREFIXES.iter().any(|p| bare.starts_with(p)) {
        return true;
    }
    // Long opaque blobs; 40+ spares UUIDs and ordinary identifiers.
    bare.len() >= 40
        && bare
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '='))
        && bare.chars().any(|c| c.is_ascii_digit())
        && bare.chars().any(|c| c.is_ascii_alphabetic())
}
