=== FILE: task-scripts/acpx-disclosure-returns/preview-step-table.edits.md ===
```markdown
## Edit 1: Make wrap_display_line visible to ledger submodule
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 || text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut cur_w = 0usize;
    for ch in text.chars() {
        let mut utf8 = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8);
        let w = ch_str.width();
        if cur_w > 0 && cur_w + w > max_width {
            out.push(std::mem::take(&mut current));
            cur_w = 0;
        }
        current.push(ch);
        cur_w += w;
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}
~~~
NEW:
~~~rust
pub(super) fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 || text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut cur_w = 0usize;
    for ch in text.chars() {
        let mut utf8 = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8);
        let w = ch_str.width();
        if cur_w > 0 && cur_w + w > max_width {
            out.push(std::mem::take(&mut current));
            cur_w = 0;
        }
        current.push(ch);
        cur_w += w;
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}
~~~

## Edit 2: Emit executed step table rows in build_run_preview_lines
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
fn build_run_preview_lines(
    summary: &RunSummary,
    run: Option<&Run>,
    finished_group: bool,
    answered: Option<&str>,
    stalled: bool,
    extra_question: Option<&str>,
) -> Vec<PreviewLine> {
    let title = if !summary.title.trim().is_empty() {
        summary.title.trim()
    } else {
        summary.flow_name.trim()
    };

    let cancelled = run.is_some_and(is_run_cancelled);

    let status_label = if let Some(choice) = answered {
        format!("Answered: {choice}")
    } else if cancelled {
        "Cancelled".to_string()
    } else {
        match summary.status {
            bundle::RunStatus::Waiting => "Waiting for input".to_string(),
            bundle::RunStatus::Running => {
                if stalled {
                    "Running (stalled)".to_string()
                } else {
                    "Running".to_string()
                }
            }
            bundle::RunStatus::Completed => "Completed".to_string(),
            bundle::RunStatus::Failed => "Failed".to_string(),
            bundle::RunStatus::TimedOut => "Timed out".to_string(),
            bundle::RunStatus::Unknown => "Unknown".to_string(),
        }
    };

    let mut lines = vec![PreviewLine::new(
        PreviewLineKind::Title,
        format!("{title} · {status_label}"),
    )];
    if finished_group {
        lines.push(PreviewLine::new(
            PreviewLineKind::Badge,
            "Latest run in finished group (Space to expand)",
        ));
    }

    let Some(run) = run else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Run details unavailable on disk.",
        ));
        return lines;
    };

    if let Some(choice) = answered {
        lines.push(PreviewLine::new(
            PreviewLineKind::Body,
            format!("Recorded answer: {choice}"),
        ));
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Continuation recorded; no input requested.",
        ));
    } else if cancelled {
        if let Some(step) = run.steps.iter().rev().find(|s| {
            crate::acpx::step_digest::effective_outcome(s) == bundle::Outcome::Cancelled
        }) {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                format!("Cancelled at {}", step.attempt_id),
            ));
            for diag in step_diagnostic_lines(step) {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        } else {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                "Run was cancelled.",
            ));
        }
    } else {
        match run.summary.status {
            bundle::RunStatus::Waiting => {
                if let Some(question) = waiting_step_question(run, extra_question) {
                    let q_lines = non_empty_trimmed_lines(&question, 4);
                    if let Some((first, rest)) = q_lines.split_first() {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Body,
                            format!("Question: {first}"),
                        ));
                        for cont in rest {
                            lines.push(PreviewLine::new(PreviewLineKind::Body, cont.clone()));
                        }
                    } else {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Muted,
                            "Question: no saved gate question recorded",
                        ));
                    }
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Question: no saved gate question recorded",
                    ));
                }

                let choices = bundle::gate_choices(run);
                if choices.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Choices: none recorded",
                    ));
                } else {
                    let labels: Vec<&str> = choices.iter().map(|(label, _)| label.as_str()).collect();
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Choices: {}", labels.join(", ")),
                    ));
                }
            }
            bundle::RunStatus::Running => {
                if let Some(node) = run
                    .summary
                    .current_node
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Current step: {node}"),
                    ));
                } else if let Some(last) = run.steps.last() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Latest step: {}", last.node_id),
                    ));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Current step: not yet recorded",
                    ));
                }
                if stalled {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Badge,
                        "Stalled: no recent progress recorded",
                    ));
                }
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Muted, detail));
                }
            }
            bundle::RunStatus::Failed | bundle::RunStatus::TimedOut => {
                append_failure_evidence(&mut lines, run);
            }
            bundle::RunStatus::Completed => {
                let result_lines = completed_result_lines(run);
                if result_lines.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Result: no saved result recorded",
                    ));
                } else {
                    lines.push(PreviewLine::new(PreviewLineKind::Section, "Result"));
                    for line in result_lines {
                        lines.push(PreviewLine::new(PreviewLineKind::Body, line));
                    }
                }
            }
            bundle::RunStatus::Unknown => {
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Body, detail));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "No status evidence recorded.",
                    ));
                }
            }
        }
    }

    lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
    if let Some(path) = executed_path_line(run) {
        lines.push(PreviewLine::new(PreviewLineKind::Body, path));
    } else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "No steps executed yet",
        ));
    }

    lines
}
~~~
NEW:
~~~rust
fn build_run_preview_lines(
    summary: &RunSummary,
    run: Option<&Run>,
    finished_group: bool,
    answered: Option<&str>,
    stalled: bool,
    extra_question: Option<&str>,
) -> Vec<PreviewLine> {
    let title = if !summary.title.trim().is_empty() {
        summary.title.trim()
    } else {
        summary.flow_name.trim()
    };

    let cancelled = run.is_some_and(is_run_cancelled);

    let status_label = if let Some(choice) = answered {
        format!("Answered: {choice}")
    } else if cancelled {
        "Cancelled".to_string()
    } else {
        match summary.status {
            bundle::RunStatus::Waiting => "Waiting for input".to_string(),
            bundle::RunStatus::Running => {
                if stalled {
                    "Running (stalled)".to_string()
                } else {
                    "Running".to_string()
                }
            }
            bundle::RunStatus::Completed => "Completed".to_string(),
            bundle::RunStatus::Failed => "Failed".to_string(),
            bundle::RunStatus::TimedOut => "Timed out".to_string(),
            bundle::RunStatus::Unknown => "Unknown".to_string(),
        }
    };

    let mut lines = vec![PreviewLine::new(
        PreviewLineKind::Title,
        format!("{title} · {status_label}"),
    )];
    if finished_group {
        lines.push(PreviewLine::new(
            PreviewLineKind::Badge,
            "Latest run in finished group (Space to expand)",
        ));
    }

    let Some(run) = run else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Run details unavailable on disk.",
        ));
        return lines;
    };

    if let Some(choice) = answered {
        lines.push(PreviewLine::new(
            PreviewLineKind::Body,
            format!("Recorded answer: {choice}"),
        ));
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Continuation recorded; no input requested.",
        ));
    } else if cancelled {
        if let Some(step) = run.steps.iter().rev().find(|s| {
            crate::acpx::step_digest::effective_outcome(s) == bundle::Outcome::Cancelled
        }) {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                format!("Cancelled at {}", step.attempt_id),
            ));
            for diag in step_diagnostic_lines(step) {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        } else {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                "Run was cancelled.",
            ));
        }
    } else {
        match run.summary.status {
            bundle::RunStatus::Waiting => {
                if let Some(question) = waiting_step_question(run, extra_question) {
                    let q_lines = non_empty_trimmed_lines(&question, 4);
                    if let Some((first, rest)) = q_lines.split_first() {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Body,
                            format!("Question: {first}"),
                        ));
                        for cont in rest {
                            lines.push(PreviewLine::new(PreviewLineKind::Body, cont.clone()));
                        }
                    } else {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Muted,
                            "Question: no saved gate question recorded",
                        ));
                    }
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Question: no saved gate question recorded",
                    ));
                }

                let choices = bundle::gate_choices(run);
                if choices.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Choices: none recorded",
                    ));
                } else {
                    let labels: Vec<&str> = choices.iter().map(|(label, _)| label.as_str()).collect();
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Choices: {}", labels.join(", ")),
                    ));
                }
            }
            bundle::RunStatus::Running => {
                if let Some(node) = run
                    .summary
                    .current_node
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Current step: {node}"),
                    ));
                } else if let Some(last) = run.steps.last() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Latest step: {}", last.node_id),
                    ));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Current step: not yet recorded",
                    ));
                }
                if stalled {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Badge,
                        "Stalled: no recent progress recorded",
                    ));
                }
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Muted, detail));
                }
            }
            bundle::RunStatus::Failed | bundle::RunStatus::TimedOut => {
                append_failure_evidence(&mut lines, run);
            }
            bundle::RunStatus::Completed => {
                let result_lines = completed_result_lines(run);
                if result_lines.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Result: no saved result recorded",
                    ));
                } else {
                    lines.push(PreviewLine::new(PreviewLineKind::Section, "Result"));
                    for line in result_lines {
                        lines.push(PreviewLine::new(PreviewLineKind::Body, line));
                    }
                }
            }
            bundle::RunStatus::Unknown => {
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Body, detail));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "No status evidence recorded.",
                    ));
                }
            }
        }
    }

    lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
    if run.steps.is_empty() {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "No steps executed yet",
        ));
    } else {
        lines.extend(build_executed_step_table_lines(run));
    }

    lines
}
~~~

## Edit 3: Replace executed_path_line with aligned step table builder
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
fn executed_path_line(run: &Run) -> Option<String> {
    if run.steps.is_empty() {
        return None;
    }
    let parts: Vec<String> = run
        .steps
        .iter()
        .map(|step| {
            let outcome = crate::acpx::step_digest::effective_outcome(step);
            let glyph = bundle::NodeState::Done(outcome).glyph();
            format!("{glyph} {}", step.node_id)
        })
        .collect();
    Some(parts.join(" → "))
}
~~~
NEW:
~~~rust
fn step_result_label(outcome: bundle::Outcome) -> String {
    let glyph = bundle::NodeState::Done(outcome).glyph();
    match outcome {
        bundle::Outcome::Ok => glyph.to_string(),
        bundle::Outcome::Failed => format!("{glyph} failed"),
        bundle::Outcome::TimedOut => format!("{glyph} timed_out"),
        bundle::Outcome::Cancelled => format!("{glyph} cancelled"),
        bundle::Outcome::Unknown => format!("{glyph} unknown"),
    }
}

fn pad_table_cell(text: &str, width: usize) -> String {
    let pad = width.saturating_sub(text.width());
    if pad == 0 {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(pad))
    }
}

fn format_step_table_row(
    num: &str,
    step: &str,
    result: &str,
    duration: &str,
    agent: Option<&str>,
    widths: (usize, usize, usize, usize),
) -> String {
    let (num_w, step_w, result_w, duration_w) = widths;
    let mut row = format!(
        "{}  {}  {}  {}",
        pad_table_cell(num, num_w),
        pad_table_cell(step, step_w),
        pad_table_cell(result, result_w),
        pad_table_cell(duration, duration_w),
    );
    if let Some(agent_name) = agent.filter(|s| !s.is_empty()) {
        row.push_str("  ");
        row.push_str(agent_name);
    }
    row.trim_end().to_string()
}

fn build_executed_step_table_lines(run: &Run) -> Vec<PreviewLine> {
    if run.steps.is_empty() {
        return Vec::new();
    }
    let has_agent = run.steps.iter().any(|step| step.agent_name.is_some());
    let rows: Vec<(String, &str, String, String, Option<&str>)> = run
        .steps
        .iter()
        .enumerate()
        .map(|(idx, step)| {
            let num = (idx + 1).to_string();
            let outcome = crate::acpx::step_digest::effective_outcome(step);
            let result = step_result_label(outcome);
            let duration = bundle::fmt_duration(step.duration_ms());
            let agent = step.agent_name.as_deref();
            (num, step.node_id.as_str(), result, duration, agent)
        })
        .collect();

    let num_w = rows
        .iter()
        .map(|(num, ..)| num.width())
        .fold("#".width(), usize::max);
    let step_w = rows
        .iter()
        .map(|(_, step, ..)| step.width())
        .fold("step".width(), usize::max);
    let result_w = rows
        .iter()
        .map(|(_, _, result, ..)| result.width())
        .fold("result".width(), usize::max);
    let duration_w = rows
        .iter()
        .map(|(_, _, _, duration, _)| duration.width())
        .fold("duration".width(), usize::max);
    let widths = (num_w, step_w, result_w, duration_w);

    let mut lines = Vec::with_capacity(rows.len() + 1);
    let header = format_step_table_row(
        "#",
        "step",
        "result",
        "duration",
        has_agent.then_some("agent"),
        widths,
    );
    lines.push(PreviewLine::new(PreviewLineKind::Muted, header));

    for (num, step, result, duration, agent) in rows {
        let row_text = format_step_table_row(
            &num,
            step,
            &result,
            &duration,
            if has_agent { agent } else { None },
            widths,
        );
        lines.push(PreviewLine::new(PreviewLineKind::Body, row_text));
    }
    lines
}
~~~

## Edit 4: Update failed_cargo_check_preview test for table rows
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
    #[test]
    fn failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let exact_err = "error[E0308]: mismatched types in acpx_modal opening preview diagnostic line";
        let exact_loc = "  --> crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:42:9";
        let stderr = format!("Compiling xai-grok-pager v0.1.0\n{exact_err}\n{exact_loc}\n   |\nerror: aborting due to 1 previous error");

        let live_json = r#"{
            "runId": "run-fail",
            "flowName": "beta8-merge",
            "runTitle": "beta8-merge",
            "status": "failed",
            "startedAt": "2025-03-01T10:00:00Z",
            "updatedAt": "2025-03-01T10:05:00Z",
            "currentNode": "cargo_check"
        }"#;
        let flow_json = r#"{
            "name": "beta8-merge",
            "startAt": "prepare",
            "nodes": {
                "prepare": { "nodeType": "action" },
                "cargo_check": { "nodeType": "action" },
                "never_ran": { "nodeType": "action" }
            },
            "edges": [
                { "from": "prepare", "to": "cargo_check" },
                { "from": "cargo_check", "to": "never_ran" }
            ]
        }"#;
        let steps_json = serde_json::json!([
            {
                "attemptId": "prepare#1",
                "nodeId": "prepare",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:00Z",
                "finishedAt": "2025-03-01T10:01:00Z",
                "output": "ok"
            },
            {
                "attemptId": "cargo_check#1",
                "nodeId": "cargo_check",
                "nodeType": "action",
                "outcome": "failed",
                "startedAt": "2025-03-01T10:01:01Z",
                "finishedAt": "2025-03-01T10:05:00Z",
                "output": { "stderr": stderr },
                "trace": {
                    "action": {
                        "actionType": "shell",
                        "command": "cargo",
                        "args": ["check"],
                        "exitCode": 101,
                        "durationMs": 4200
                    }
                }
            }
        ])
        .to_string();
        write_custom_run(&runs_base, "run-fail", live_json, flow_json, &steps_json, None);

        let mut state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));

        // Wide layout renders side preview and hides unrun nodes.
        let wide = Rect::new(0, 0, 140, 30);
        let mut wide_buf = Buffer::empty(wide);
        render_acpx_modal(&mut wide_buf, wide, &mut state, false);
        let wide_text = buffer_text(&wide_buf);
        assert!(wide_text.contains("beta8-merge · Failed"));
        assert!(wide_text.contains("cargo_check#1 (exit 101)"));
        assert!(!wide_text.contains("never_ran"));
        assert!(state.detail_rect.is_some());

        // Focus preview with Tab, verify wants_esc and footer shortcuts.
        assert_eq!(state.handle_key(&key(KeyCode::Tab)), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_focused());
        assert!(state.wants_esc());
        let shortcuts = state.active_shortcut_labels();
        assert!(shortcuts.contains(&"Esc list"));

        // Move to exact diagnostic line (line 2: 0=title, 1=Failed at..., 2=exact_err).
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_err.to_string())
        );

        // Visual range across two exact diagnostic lines.
        assert_eq!(state.handle_key(&key(KeyCode::Char('v'))), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_visual());
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(format!("{exact_err}\n{exact_loc}"))
        );

        // Y copies all logical lines without render wraps or indentation.
        match state.handle_key(&key(KeyCode::Char('Y'))) {
            AcpxOutcome::Copy(all) => {
                assert!(all.contains(exact_err));
                assert!(all.contains(exact_loc));
                assert!(all.contains("✓ prepare → ✗ cargo_check"));
                assert!(!all.contains("never_ran"));
            }
            other => panic!("expected Copy, got {other:?}"),
        }

        // First Esc clears visual range while staying focused; second Esc returns to list.
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_focused());
        assert!(!state.ledger_preview.is_visual());
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), AcpxOutcome::Changed);
        assert!(!state.ledger_preview.is_focused());
        assert!(!state.wants_esc());

        // Narrow layout wraps for display but copies the exact same unwrapped diagnostic line.
        let narrow = Rect::new(0, 0, 72, 26);
        let mut narrow_buf = Buffer::empty(narrow);
        render_acpx_modal(&mut narrow_buf, narrow, &mut state, false);
        assert!(state.detail_rect.is_none());
        assert_eq!(state.handle_key(&key(KeyCode::Tab)), AcpxOutcome::Changed);
        render_acpx_modal(&mut narrow_buf, narrow, &mut state, false);
        // The preview cursor stays where it was left (on the `-->` line after the range above).
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_loc.to_string())
        );
        state.handle_key(&key(KeyCode::Char('k')));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_err.to_string())
        );
    }
~~~
NEW:
~~~rust
    #[test]
    fn failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let exact_err = "error[E0308]: mismatched types in acpx_modal opening preview diagnostic line";
        let exact_loc = "  --> crates/codegen/xai-grok-pager/src/views/acpx_modal.rs:42:9";
        let stderr = format!("Compiling xai-grok-pager v0.1.0\n{exact_err}\n{exact_loc}\n   |\nerror: aborting due to 1 previous error");

        let live_json = r#"{
            "runId": "run-fail",
            "flowName": "beta8-merge",
            "runTitle": "beta8-merge",
            "status": "failed",
            "startedAt": "2025-03-01T10:00:00Z",
            "updatedAt": "2025-03-01T10:05:00Z",
            "currentNode": "cargo_check"
        }"#;
        let flow_json = r#"{
            "name": "beta8-merge",
            "startAt": "prepare",
            "nodes": {
                "prepare": { "nodeType": "action" },
                "cargo_check": { "nodeType": "action" },
                "never_ran": { "nodeType": "action" }
            },
            "edges": [
                { "from": "prepare", "to": "cargo_check" },
                { "from": "cargo_check", "to": "never_ran" }
            ]
        }"#;
        let steps_json = serde_json::json!([
            {
                "attemptId": "prepare#1",
                "nodeId": "prepare",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:00Z",
                "finishedAt": "2025-03-01T10:01:00Z",
                "output": "ok"
            },
            {
                "attemptId": "cargo_check#1",
                "nodeId": "cargo_check",
                "nodeType": "action",
                "outcome": "failed",
                "startedAt": "2025-03-01T10:01:01Z",
                "finishedAt": "2025-03-01T10:05:00Z",
                "output": { "stderr": stderr },
                "trace": {
                    "action": {
                        "actionType": "shell",
                        "command": "cargo",
                        "args": ["check"],
                        "exitCode": 101,
                        "durationMs": 4200
                    }
                }
            }
        ])
        .to_string();
        write_custom_run(&runs_base, "run-fail", live_json, flow_json, &steps_json, None);

        let mut state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));

        // Wide layout renders side preview and hides unrun nodes.
        let wide = Rect::new(0, 0, 140, 30);
        let mut wide_buf = Buffer::empty(wide);
        render_acpx_modal(&mut wide_buf, wide, &mut state, false);
        let wide_text = buffer_text(&wide_buf);
        assert!(wide_text.contains("beta8-merge · Failed"));
        assert!(wide_text.contains("cargo_check#1 (exit 101)"));
        assert!(!wide_text.contains("never_ran"));
        assert!(state.detail_rect.is_some());

        // Focus preview with Tab, verify wants_esc and footer shortcuts.
        assert_eq!(state.handle_key(&key(KeyCode::Tab)), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_focused());
        assert!(state.wants_esc());
        let shortcuts = state.active_shortcut_labels();
        assert!(shortcuts.contains(&"Esc list"));

        // Move to exact diagnostic line (line 2: 0=title, 1=Failed at..., 2=exact_err).
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_err.to_string())
        );

        // Visual range across two exact diagnostic lines.
        assert_eq!(state.handle_key(&key(KeyCode::Char('v'))), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_visual());
        assert_eq!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Changed);
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(format!("{exact_err}\n{exact_loc}"))
        );

        // Y copies all logical lines without render wraps or indentation.
        match state.handle_key(&key(KeyCode::Char('Y'))) {
            AcpxOutcome::Copy(all) => {
                assert!(all.contains(exact_err));
                assert!(all.contains(exact_loc));
                assert!(all.contains("#  step         result    duration"));
                assert!(all.contains("1  prepare      ✓         1m00s"));
                assert!(all.contains("2  cargo_check  ✗ failed  3m59s"));
                assert!(!all.contains("never_ran"));
            }
            other => panic!("expected Copy, got {other:?}"),
        }

        // First Esc clears visual range while staying focused; second Esc returns to list.
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), AcpxOutcome::Changed);
        assert!(state.ledger_preview.is_focused());
        assert!(!state.ledger_preview.is_visual());
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), AcpxOutcome::Changed);
        assert!(!state.ledger_preview.is_focused());
        assert!(!state.wants_esc());

        // Narrow layout wraps for display but copies the exact same unwrapped diagnostic line.
        let narrow = Rect::new(0, 0, 72, 26);
        let mut narrow_buf = Buffer::empty(narrow);
        render_acpx_modal(&mut narrow_buf, narrow, &mut state, false);
        assert!(state.detail_rect.is_none());
        assert_eq!(state.handle_key(&key(KeyCode::Tab)), AcpxOutcome::Changed);
        render_acpx_modal(&mut narrow_buf, narrow, &mut state, false);
        // The preview cursor stays where it was left (on the `-->` line after the range above).
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_loc.to_string())
        );
        state.handle_key(&key(KeyCode::Char('k')));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            AcpxOutcome::Copy(exact_err.to_string())
        );
    }
~~~

## Edit 5: Update retries summary test and add step table unit tests
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
    fn running_finished_group_cancelled_retries_and_missing_evidence_summaries() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let flow_json = r#"{
            "name": "mixed-talk",
            "startAt": "check",
            "nodes": {
                "check": { "nodeType": "action" },
                "ship": { "nodeType": "action" },
                "unrun": { "nodeType": "action" }
            },
            "edges": [
                { "from": "check", "to": "ship" },
                { "from": "ship", "to": "unrun" }
            ]
        }"#;

        // Running run
        write_custom_run(
            &runs_base,
            "run-live",
            r#"{
                "runId": "run-live",
                "flowName": "live-flow",
                "runTitle": "Live Build",
                "status": "running",
                "startedAt": "2025-03-01T10:10:00Z",
                "updatedAt": "2025-03-01T10:11:00Z",
                "currentNode": "ship"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:10:00Z",
                "finishedAt": "2025-03-01T10:10:30Z",
                "output": "ok"
            }]"#,
            None,
        );

        // Two finished runs in same flow (forms a finished group) with retries in recorded order.
        write_custom_run(
            &runs_base,
            "fin-new",
            r#"{
                "runId": "fin-new",
                "flowName": "mixed-talk",
                "runTitle": "Mixed Talk Latest",
                "status": "completed",
                "startedAt": "2025-03-01T10:05:00Z",
                "updatedAt": "2025-03-01T10:06:00Z",
                "finishedAt": "2025-03-01T10:06:00Z"
            }"#,
            flow_json,
            r#"[
                {
                    "attemptId": "check#1",
                    "nodeId": "check",
                    "nodeType": "action",
                    "outcome": "failed",
                    "startedAt": "2025-03-01T10:05:00Z",
                    "finishedAt": "2025-03-01T10:05:10Z",
                    "output": {}
                },
                {
                    "attemptId": "check#2",
                    "nodeId": "check",
                    "nodeType": "action",
                    "outcome": "ok",
                    "startedAt": "2025-03-01T10:05:11Z",
                    "finishedAt": "2025-03-01T10:05:20Z",
                    "output": { "passed": true }
                },
                {
                    "attemptId": "ship#1",
                    "nodeId": "ship",
                    "nodeType": "action",
                    "outcome": "ok",
                    "startedAt": "2025-03-01T10:05:21Z",
                    "finishedAt": "2025-03-01T10:06:00Z",
                    "output": { "passed": true }
                }
            ]"#,
            None,
        );
        write_custom_run(
            &runs_base,
            "fin-old",
            r#"{
                "runId": "fin-old",
                "flowName": "mixed-talk",
                "runTitle": "Mixed Talk Older",
                "status": "completed",
                "startedAt": "2025-03-01T09:00:00Z",
                "updatedAt": "2025-03-01T09:01:00Z",
                "finishedAt": "2025-03-01T09:01:00Z"
            }"#,
            flow_json,
            r#"[]"#,
            None,
        );

        // Cancelled run
        write_custom_run(
            &runs_base,
            "run-cancel",
            r#"{
                "runId": "run-cancel",
                "flowName": "cancel-flow",
                "runTitle": "Cancelled Run",
                "status": "failed",
                "startedAt": "2025-03-01T08:00:00Z",
                "updatedAt": "2025-03-01T08:01:00Z"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "cancelled",
                "startedAt": "2025-03-01T08:00:00Z",
                "finishedAt": "2025-03-01T08:01:00Z",
                "output": {}
            }]"#,
            None,
        );

        // Missing diagnostic failure
        write_custom_run(
            &runs_base,
            "run-nodata",
            r#"{
                "runId": "run-nodata",
                "flowName": "empty-fail",
                "runTitle": "Empty Failure",
                "status": "failed",
                "startedAt": "2025-03-01T07:00:00Z",
                "updatedAt": "2025-03-01T07:01:00Z"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "failed",
                "startedAt": "2025-03-01T07:00:00Z",
                "finishedAt": "2025-03-01T07:01:00Z",
                "output": {}
            }]"#,
            None,
        );

        let mut state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));

        // 1. Running run first
        assert_eq!(
            state.ledger.selected_run().map(|r| r.run_id.as_str()),
            Some("run-live")
        );
        let live_text = state.ledger_preview.lines_text().join("\n");
        assert!(live_text.contains("Current step: ship"));

        // 2. Finished group representative next
        state.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(
            state.ledger.selected_run().map(|r| r.run_id.as_str()),
            Some("fin-new")
        );
        let fin_text = state.ledger_preview.lines_text().join("\n");
        assert!(fin_text.contains("Latest run in finished group"));
        assert!(fin_text.contains("passed: true"));
        assert!(!fin_text.contains('{'));
        assert!(fin_text.contains("✗ check → ✓ check → ✓ ship"));
        assert!(!fin_text.contains("unrun"));

        // 3. Cancelled run stays cancelled
        state.handle_key(&key(KeyCode::Char('j')));
        let cancel_text = state.ledger_preview.lines_text().join("\n");
        assert!(cancel_text.contains("Cancelled"));
        assert!(cancel_text.contains("Cancelled at check#1"));

        // 4. Missing diagnostic stated plainly
        state.handle_key(&key(KeyCode::Char('j')));
        let nodata_text = state.ledger_preview.lines_text().join("\n");
        assert!(nodata_text.contains("no saved diagnostic recorded"));
    }
~~~
NEW:
~~~rust
    fn running_finished_group_cancelled_retries_and_missing_evidence_summaries() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let flow_json = r#"{
            "name": "mixed-talk",
            "startAt": "check",
            "nodes": {
                "check": { "nodeType": "action" },
                "ship": { "nodeType": "action" },
                "unrun": { "nodeType": "action" }
            },
            "edges": [
                { "from": "check", "to": "ship" },
                { "from": "ship", "to": "unrun" }
            ]
        }"#;

        // Running run
        write_custom_run(
            &runs_base,
            "run-live",
            r#"{
                "runId": "run-live",
                "flowName": "live-flow",
                "runTitle": "Live Build",
                "status": "running",
                "startedAt": "2025-03-01T10:10:00Z",
                "updatedAt": "2025-03-01T10:11:00Z",
                "currentNode": "ship"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:10:00Z",
                "finishedAt": "2025-03-01T10:10:30Z",
                "output": "ok"
            }]"#,
            None,
        );

        // Two finished runs in same flow (forms a finished group) with retries in recorded order.
        write_custom_run(
            &runs_base,
            "fin-new",
            r#"{
                "runId": "fin-new",
                "flowName": "mixed-talk",
                "runTitle": "Mixed Talk Latest",
                "status": "completed",
                "startedAt": "2025-03-01T10:05:00Z",
                "updatedAt": "2025-03-01T10:06:00Z",
                "finishedAt": "2025-03-01T10:06:00Z"
            }"#,
            flow_json,
            r#"[
                {
                    "attemptId": "check#1",
                    "nodeId": "check",
                    "nodeType": "action",
                    "outcome": "failed",
                    "startedAt": "2025-03-01T10:05:00Z",
                    "finishedAt": "2025-03-01T10:05:10Z",
                    "output": {}
                },
                {
                    "attemptId": "check#2",
                    "nodeId": "check",
                    "nodeType": "action",
                    "outcome": "ok",
                    "startedAt": "2025-03-01T10:05:11Z",
                    "finishedAt": "2025-03-01T10:05:20Z",
                    "output": { "passed": true }
                },
                {
                    "attemptId": "ship#1",
                    "nodeId": "ship",
                    "nodeType": "action",
                    "outcome": "ok",
                    "startedAt": "2025-03-01T10:05:21Z",
                    "finishedAt": "2025-03-01T10:06:00Z",
                    "output": { "passed": true }
                }
            ]"#,
            None,
        );
        write_custom_run(
            &runs_base,
            "fin-old",
            r#"{
                "runId": "fin-old",
                "flowName": "mixed-talk",
                "runTitle": "Mixed Talk Older",
                "status": "completed",
                "startedAt": "2025-03-01T09:00:00Z",
                "updatedAt": "2025-03-01T09:01:00Z",
                "finishedAt": "2025-03-01T09:01:00Z"
            }"#,
            flow_json,
            r#"[]"#,
            None,
        );

        // Cancelled run
        write_custom_run(
            &runs_base,
            "run-cancel",
            r#"{
                "runId": "run-cancel",
                "flowName": "cancel-flow",
                "runTitle": "Cancelled Run",
                "status": "failed",
                "startedAt": "2025-03-01T08:00:00Z",
                "updatedAt": "2025-03-01T08:01:00Z"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "cancelled",
                "startedAt": "2025-03-01T08:00:00Z",
                "finishedAt": "2025-03-01T08:01:00Z",
                "output": {}
            }]"#,
            None,
        );

        // Missing diagnostic failure
        write_custom_run(
            &runs_base,
            "run-nodata",
            r#"{
                "runId": "run-nodata",
                "flowName": "empty-fail",
                "runTitle": "Empty Failure",
                "status": "failed",
                "startedAt": "2025-03-01T07:00:00Z",
                "updatedAt": "2025-03-01T07:01:00Z"
            }"#,
            flow_json,
            r#"[{
                "attemptId": "check#1",
                "nodeId": "check",
                "nodeType": "action",
                "outcome": "failed",
                "startedAt": "2025-03-01T07:00:00Z",
                "finishedAt": "2025-03-01T07:01:00Z",
                "output": {}
            }]"#,
            None,
        );

        let mut state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));

        // 1. Running run first
        assert_eq!(
            state.ledger.selected_run().map(|r| r.run_id.as_str()),
            Some("run-live")
        );
        let live_text = state.ledger_preview.lines_text().join("\n");
        assert!(live_text.contains("Current step: ship"));

        // 2. Finished group representative next
        state.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(
            state.ledger.selected_run().map(|r| r.run_id.as_str()),
            Some("fin-new")
        );
        let fin_text = state.ledger_preview.lines_text().join("\n");
        assert!(fin_text.contains("Latest run in finished group"));
        assert!(fin_text.contains("passed: true"));
        assert!(!fin_text.contains('{'));
        assert!(fin_text.contains("#  step   result    duration"));
        assert!(fin_text.contains("1  check  ✗ failed  10.0s"));
        assert!(fin_text.contains("2  check  ✓         9.0s"));
        assert!(fin_text.contains("3  ship   ✓         39.0s"));
        assert!(!fin_text.contains("unrun"));

        // 3. Cancelled run stays cancelled
        state.handle_key(&key(KeyCode::Char('j')));
        let cancel_text = state.ledger_preview.lines_text().join("\n");
        assert!(cancel_text.contains("Cancelled"));
        assert!(cancel_text.contains("Cancelled at check#1"));

        // 4. Missing diagnostic stated plainly
        state.handle_key(&key(KeyCode::Char('j')));
        let nodata_text = state.ledger_preview.lines_text().join("\n");
        assert!(nodata_text.contains("no saved diagnostic recorded"));
    }

    #[test]
    fn executed_step_table_formatting_and_alignment() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let flow_json = r#"{
            "name": "repair-flow",
            "startAt": "cargo_check",
            "nodes": {
                "cargo_check": { "nodeType": "action" },
                "repair_compile": { "nodeType": "acp" },
                "verify": { "nodeType": "acp" }
            },
            "edges": [
                { "from": "cargo_check", "to": "repair_compile" },
                { "from": "repair_compile", "to": "verify" }
            ]
        }"#;
        let steps_json = r#"[
            {
                "attemptId": "cargo_check#1",
                "nodeId": "cargo_check",
                "nodeType": "action",
                "outcome": "failed",
                "startedAt": "2025-03-01T10:00:00Z",
                "finishedAt": "2025-03-01T10:00:00Z",
                "output": {}
            },
            {
                "attemptId": "repair_compile#1",
                "nodeId": "repair_compile",
                "nodeType": "acp",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:01Z",
                "finishedAt": "2025-03-01T10:00:05Z",
                "agent": { "agentName": "coder" },
                "output": "fixed"
            },
            {
                "attemptId": "verify#1",
                "nodeId": "verify",
                "nodeType": "acp",
                "outcome": "timed_out",
                "startedAt": "2025-03-01T10:00:06Z",
                "finishedAt": "2025-03-01T10:01:06Z",
                "agent": { "agentName": "qa" },
                "output": {}
            },
            {
                "attemptId": "cargo_check#2",
                "nodeId": "cargo_check",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:01:07Z",
                "finishedAt": "2025-03-01T10:01:08Z",
                "output": "ok"
            }
        ]"#;
        write_custom_run(
            &runs_base,
            "run-table",
            r#"{
                "runId": "run-table",
                "flowName": "repair-flow",
                "runTitle": "Repair Flow",
                "status": "completed",
                "startedAt": "2025-03-01T10:00:00Z",
                "updatedAt": "2025-03-01T10:01:08Z",
                "finishedAt": "2025-03-01T10:01:08Z"
            }"#,
            flow_json,
            steps_json,
            None,
        );

        let state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));
        let lines = state.ledger_preview.lines_text();
        let path_idx = lines
            .iter()
            .position(|line| line == "Executed path")
            .expect("Executed path heading");
        let table_lines = &lines[path_idx + 1..];

        assert_eq!(
            table_lines,
            &[
                "#  step            result       duration  agent",
                "1  cargo_check     ✗ failed     0ms",
                "2  repair_compile  ✓            4.0s      coder",
                "3  verify          ✗ timed_out  1m00s     qa",
                "4  cargo_check     ✓            1.0s",
            ]
        );
        for row in table_lines {
            assert!(!row.ends_with(' '), "trailing whitespace in row: {row:?}");
        }
    }

    #[test]
    fn executed_step_table_empty_run_shows_no_steps_yet() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");

        let flow_json = r#"{
            "name": "empty-flow",
            "startAt": "init",
            "nodes": {
                "init": { "nodeType": "action" }
            },
            "edges": []
        }"#;
        write_custom_run(
            &runs_base,
            "run-empty",
            r#"{
                "runId": "run-empty",
                "flowName": "empty-flow",
                "runTitle": "Empty Run",
                "status": "running",
                "startedAt": "2025-03-01T10:00:00Z",
                "updatedAt": "2025-03-01T10:00:05Z"
            }"#,
            flow_json,
            r#"[]"#,
            None,
        );

        let state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));
        let lines = state.ledger_preview.lines_text();
        let path_idx = lines
            .iter()
            .position(|line| line == "Executed path")
            .expect("Executed path heading");
        assert_eq!(&lines[path_idx + 1..], &["No steps executed yet"]);
    }
~~~

## Edit 6: Preserve table column spacing in narrow inline preview wrapping
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
    fn preview_continuation_lines(
        &self,
        indent: usize,
        lines: &[InlinePreviewLine],
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        if self.last_render_width == 0 {
            return Vec::new();
        }
        let marker_w = 2;
        let wrap_w = self
            .last_render_width
            .saturating_sub(indent + marker_w)
            .max(1);
        let mut out = Vec::new();
        for line in lines {
            let style = ContinuationStyle::Preview {
                cursor: line.cursor,
                selected: line.selected,
            };
            let wrapped = if line.text.trim().is_empty() {
                vec![String::new()]
            } else {
                wrap_words(&line.text, wrap_w)
            };
            for (i, seg) in wrapped.into_iter().enumerate() {
                let prefix = if i == 0 && line.cursor {
                    "▸ "
                } else if line.selected {
                    "▎ "
                } else {
                    "  "
                };
                out.push((indent, prefix, seg, style));
            }
        }
        out
    }
~~~
NEW:
~~~rust
    fn preview_continuation_lines(
        &self,
        indent: usize,
        lines: &[InlinePreviewLine],
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        if self.last_render_width == 0 {
            return Vec::new();
        }
        let marker_w = 2;
        let wrap_w = self
            .last_render_width
            .saturating_sub(indent + marker_w)
            .max(1);
        let mut out = Vec::new();
        for line in lines {
            let style = ContinuationStyle::Preview {
                cursor: line.cursor,
                selected: line.selected,
            };
            let wrapped = if line.text.trim().is_empty() {
                vec![String::new()]
            } else if line.text.contains("  ") {
                super::wrap_display_line(&line.text, wrap_w)
            } else {
                wrap_words(&line.text, wrap_w)
            };
            for (i, seg) in wrapped.into_iter().enumerate() {
                let prefix = if i == 0 && line.cursor {
                    "▸ "
                } else if line.selected {
                    "▎ "
                } else {
                    "  "
                };
                out.push((indent, prefix, seg, style));
            }
        }
        out
    }
~~~

## Edit 7: Add narrow inline preview table alignment test
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
    fn inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls() {
        let mut state = LedgerState::new();
        let wait = make_named_run("r-wait", "ship", "Ship Gate", RunStatus::Waiting, 1_000, 2_000);
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Done(Outcome::Ok), NodeState::Waiting],
                executed: Some(vec![
                    ("plan".to_string(), Outcome::Ok),
                    ("cargo_check".to_string(), Outcome::Ok),
                ]),
                question: Some("Ship to prod now?".to_string()),
                ..RowExtra::default()
            },
        );
        state.set_extras(extras);
        state.set_runs(vec![wait]);

        // Supply inline preview with question, path, focused wrapped cursor line, and selected line.
        let long_cursor = "Diagnostic line alpha beta gamma delta epsilon zeta eta theta iota kappa";
        state.set_inline_preview(Some(vec![
            InlinePreviewLine {
                text: "Ship to prod now?".to_string(),
                cursor: false,
                selected: false,
            },
            InlinePreviewLine {
                text: long_cursor.to_string(),
                cursor: true,
                selected: false,
            },
            InlinePreviewLine {
                text: "✓ plan → ✓ cargo_check".to_string(),
                cursor: false,
                selected: true,
            },
        ]));

        let mut buf = Buffer::empty(Rect::new(0, 0, 56, 14));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 10_000);
        let text = all_text(&buf);
        // Question and executed path appear only once (not duplicated on the run row).
        assert_eq!(text.matches("Ship to prod now?").count(), 1, "{text}");
        assert_eq!(text.matches("cargo_check").count(), 1, "{text}");
        // Focused cursor marker and wrapped words are visible.
        assert!(text.contains("▸ Diagnostic"), "{text}");
        assert!(text.contains("kappa"), "{text}");
        assert!(text.contains("▎ ✓ plan"), "{text}");

        // Tall preview exceeding viewport scrolls focused cursor into view; clearing cursor
        // keeps the selected row reachable.
        let mut tall: Vec<InlinePreviewLine> = (0..12)
            .map(|i| InlinePreviewLine {
                text: format!("preview-line-{i:02}"),
                cursor: i == 11,
                selected: false,
            })
            .collect();
        state.set_inline_preview(Some(tall.clone()));
        let mut small_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        let small_area = small_buf.area;
        state.render(&mut small_buf, small_area, &Theme::default(), 10_000);
        let focused_text = all_text(&small_buf);
        assert!(focused_text.contains("▸ preview-line-11"), "{focused_text}");

        // Unfocus preview cursor -> selected row returns into view even though preview is tall.
        tall[11].cursor = false;
        state.set_inline_preview(Some(tall));
        let mut unfocused_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        state.render(&mut unfocused_buf, small_area, &Theme::default(), 10_000);
        let unfocused_text = all_text(&unfocused_buf);
        assert!(unfocused_text.contains("Ship Gate"), "{unfocused_text}");

        // Inline preview supplied for a selected waiting group renders below the group row
        // without resolving a member.
        let mut g_state = LedgerState::new();
        g_state.set_runs(vec![
            make_named_run("g1", "ship", "Ship 1", RunStatus::Waiting, 1_000, 1_000),
            make_named_run("g2", "ship", "Ship 2", RunStatus::Waiting, 2_000, 2_000),
        ]);
        g_state.set_inline_preview(Some(vec![InlinePreviewLine {
            text: "2 separate gates; Space reveals them".to_string(),
            cursor: true,
            selected: false,
        }]));
        let mut g_buf = Buffer::empty(Rect::new(0, 0, 72, 10));
        let g_area = g_buf.area;
        g_state.render(&mut g_buf, g_area, &Theme::default(), 10_000);
        let g_text = all_text(&g_buf);
        assert!(g_state.selected_run().is_none());
        assert_eq!(g_state.selected_waiting_group(), Some(("ship", 2)));
        assert!(g_text.contains("2 waiting"), "{g_text}");
        assert!(g_text.contains("▸ 2 separate gates; Space reveals them"), "{g_text}");
    }
}
~~~
NEW:
~~~rust
    fn inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls() {
        let mut state = LedgerState::new();
        let wait = make_named_run("r-wait", "ship", "Ship Gate", RunStatus::Waiting, 1_000, 2_000);
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Done(Outcome::Ok), NodeState::Waiting],
                executed: Some(vec![
                    ("plan".to_string(), Outcome::Ok),
                    ("cargo_check".to_string(), Outcome::Ok),
                ]),
                question: Some("Ship to prod now?".to_string()),
                ..RowExtra::default()
            },
        );
        state.set_extras(extras);
        state.set_runs(vec![wait]);

        // Supply inline preview with question, path, focused wrapped cursor line, and selected line.
        let long_cursor = "Diagnostic line alpha beta gamma delta epsilon zeta eta theta iota kappa";
        state.set_inline_preview(Some(vec![
            InlinePreviewLine {
                text: "Ship to prod now?".to_string(),
                cursor: false,
                selected: false,
            },
            InlinePreviewLine {
                text: long_cursor.to_string(),
                cursor: true,
                selected: false,
            },
            InlinePreviewLine {
                text: "✓ plan → ✓ cargo_check".to_string(),
                cursor: false,
                selected: true,
            },
        ]));

        let mut buf = Buffer::empty(Rect::new(0, 0, 56, 14));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 10_000);
        let text = all_text(&buf);
        // Question and executed path appear only once (not duplicated on the run row).
        assert_eq!(text.matches("Ship to prod now?").count(), 1, "{text}");
        assert_eq!(text.matches("cargo_check").count(), 1, "{text}");
        // Focused cursor marker and wrapped words are visible.
        assert!(text.contains("▸ Diagnostic"), "{text}");
        assert!(text.contains("kappa"), "{text}");
        assert!(text.contains("▎ ✓ plan"), "{text}");

        // Tall preview exceeding viewport scrolls focused cursor into view; clearing cursor
        // keeps the selected row reachable.
        let mut tall: Vec<InlinePreviewLine> = (0..12)
            .map(|i| InlinePreviewLine {
                text: format!("preview-line-{i:02}"),
                cursor: i == 11,
                selected: false,
            })
            .collect();
        state.set_inline_preview(Some(tall.clone()));
        let mut small_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        let small_area = small_buf.area;
        state.render(&mut small_buf, small_area, &Theme::default(), 10_000);
        let focused_text = all_text(&small_buf);
        assert!(focused_text.contains("▸ preview-line-11"), "{focused_text}");

        // Unfocus preview cursor -> selected row returns into view even though preview is tall.
        tall[11].cursor = false;
        state.set_inline_preview(Some(tall));
        let mut unfocused_buf = Buffer::empty(Rect::new(0, 0, 60, 6));
        state.render(&mut unfocused_buf, small_area, &Theme::default(), 10_000);
        let unfocused_text = all_text(&unfocused_buf);
        assert!(unfocused_text.contains("Ship Gate"), "{unfocused_text}");

        // Inline preview supplied for a selected waiting group renders below the group row
        // without resolving a member.
        let mut g_state = LedgerState::new();
        g_state.set_runs(vec![
            make_named_run("g1", "ship", "Ship 1", RunStatus::Waiting, 1_000, 1_000),
            make_named_run("g2", "ship", "Ship 2", RunStatus::Waiting, 2_000, 2_000),
        ]);
        g_state.set_inline_preview(Some(vec![InlinePreviewLine {
            text: "2 separate gates; Space reveals them".to_string(),
            cursor: true,
            selected: false,
        }]));
        let mut g_buf = Buffer::empty(Rect::new(0, 0, 72, 10));
        let g_area = g_buf.area;
        g_state.render(&mut g_buf, g_area, &Theme::default(), 10_000);
        let g_text = all_text(&g_buf);
        assert!(g_state.selected_run().is_none());
        assert_eq!(g_state.selected_waiting_group(), Some(("ship", 2)));
        assert!(g_text.contains("2 waiting"), "{g_text}");
        assert!(g_text.contains("▸ 2 separate gates; Space reveals them"), "{g_text}");
    }

    #[test]
    fn inline_preview_preserves_table_column_alignment() {
        let mut state = LedgerState::new();
        let run = make_named_run("r-table", "ship", "Ship Table", RunStatus::Completed, 1_000, 2_000);
        state.set_runs(vec![run]);
        state.set_inline_preview(Some(vec![
            InlinePreviewLine {
                text: "#  step            result    duration  agent".to_string(),
                cursor: false,
                selected: false,
            },
            InlinePreviewLine {
                text: "1  cargo_check     ✗ failed  12ms".to_string(),
                cursor: false,
                selected: false,
            },
            InlinePreviewLine {
                text: "2  repair_compile  ✓         4.2s      coder".to_string(),
                cursor: true,
                selected: false,
            },
        ]));

        let mut buf = Buffer::empty(Rect::new(0, 0, 72, 10));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 10_000);
        let text = all_text(&buf);
        assert!(text.contains("#  step            result    duration  agent"), "{text}");
        assert!(text.contains("1  cargo_check     ✗ failed  12ms"), "{text}");
        assert!(text.contains("▸ 2  repair_compile  ✓         4.2s      coder"), "{text}");
    }
}
~~~
```