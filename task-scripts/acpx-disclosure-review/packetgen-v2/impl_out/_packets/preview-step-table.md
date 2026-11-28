Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. For edit tasks, return the Markdown edit
list in the format the task gives. For design tasks, return only the requested
Markdown artifact and use inline code or indented examples inside it. Do not
return placeholder code. Treat the attached excerpts as evidence; lines outside
the excerpts are not available to you. Rust edition 2024, toolchain 1.94.0. No
new dependencies, unsafe, or new production unwrap/expect. Preserve theme styles
and keymaps unless the task explicitly changes them. Do not change gate
authority, workflow state, or release behavior. Change ledger routing only
where the task explicitly owns a reviewed presentation or focus change.

=== REPOSITORY CONTEXT (13 excerpts) ===

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1246-1271 of 3889 (repository grok-build)
````
enum PreviewLineKind {
    Title,
    Badge,
    Section,
    Body,
    Diagnostic,
    Muted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewLine {
    text: String,
    kind: PreviewLineKind,
}

impl PreviewLine {
    fn new(kind: PreviewLineKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }
}

/// Compact read-only preview state for the opening Flows ledger screen.
/// Owns logical unwrapped lines for copy and independent cursor/range/scroll state.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1632-1655 of 3889 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1672-1883 of 3889 (repository grok-build)
````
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

/// A run shows as Cancelled only on concrete saved evidence: it stopped on a cancelled step.
/// Running, waiting and completed runs keep their status (an earlier cancelled attempt or the word
/// "cancel" in `status_detail` is not evidence), and so does a run whose last step did not cancel.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 2166-2181 of 3889 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 2913-3072 of 3889 (repository grok-build)
````
    fn write_custom_run(
        runs_base: &Path,
        run_id: &str,
        live_json: &str,
        flow_json: &str,
        steps_json: &str,
        run_json: Option<&str>,
    ) -> PathBuf {
        let run_dir = runs_base.join(run_id);
        let proj_dir = run_dir.join("projections");
        fs::create_dir_all(&proj_dir).expect("create projections dir");
        fs::write(proj_dir.join("live.json"), live_json).expect("write live.json");
        fs::write(run_dir.join("flow.json"), flow_json).expect("write flow.json");
        fs::write(proj_dir.join("steps.json"), steps_json).expect("write steps.json");
        if let Some(rj) = run_json {
            fs::write(proj_dir.join("run.json"), rj).expect("write run.json");
        }
        run_dir
    }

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

    #[test]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 3206-3399 of 3889 (repository grok-build)
````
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

    /// One run on disk, opened in the ledger with its preview built.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 44-52 of 4815 (repository grok-build)
````
pub(super) struct InlinePreviewLine {
    pub(super) text: String,
    pub(super) cursor: bool,
    pub(super) selected: bool,
}

/// How many step marks a runs-list row shows at most. A workflow with
/// hundreds of nodes would otherwise stretch the marks column past every
/// other column; the run view keeps the full picture.
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 986-1023 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 4718-4814 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 30-135 of 1936 (repository grok-build)
````
pub enum Outcome {
    Ok,
    TimedOut,
    Failed,
    Cancelled,
    Unknown,
}

/// What a node looks like right now, derived from steps + live state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeState {
    NotRun,
    Running,
    Waiting,
    Done(Outcome),
}

impl RunStatus {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "timed_out" => Self::TimedOut,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
            Self::Unknown => "unknown",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Waiting => "◐",
            Self::Completed => "✓",
            Self::Failed => "✗",
            Self::TimedOut => "✗",
            Self::Unknown => "○",
        }
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::Running)
    }
}

impl NodeKind {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "acp" => Self::Acp,
            "action" => Self::Action,
            "compute" => Self::Compute,
            "checkpoint" => Self::Checkpoint,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::Action => "action",
            Self::Compute => "compute",
            Self::Checkpoint => "checkpoint",
            Self::Unknown => "?",
        }
    }
}

impl Outcome {
    pub fn from_str_tolerant(s: &str) -> Self {
        match s {
            "ok" => Self::Ok,
            "timed_out" => Self::TimedOut,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown,
        }
    }
}

impl NodeState {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::NotRun => "○",
            Self::Running => "●",
            Self::Waiting => "◐",
            Self::Done(Outcome::Ok) => "✓",
            Self::Done(Outcome::Failed) => "✗",
            Self::Done(Outcome::TimedOut) => "✗",
            Self::Done(Outcome::Cancelled) => "⊘",
            Self::Done(Outcome::Unknown) => "?",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 161-187 of 1936 (repository grok-build)
````
pub struct Step {
    pub attempt_id: String,
    pub node_id: String,
    pub kind: NodeKind,
    pub outcome: Outcome,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub prompt_text: Option<String>,
    pub raw_text: Option<String>,
    pub output: Value,
    pub error: Option<String>,
    pub agent_name: Option<String>,
    pub action: Option<ActionReceipt>,
    pub conversation: Option<Conversation>,
    pub stdout: Option<ArtifactRef>,
    pub stderr: Option<ArtifactRef>,
    pub output_artifact: Option<ArtifactRef>,
}

impl Step {
    pub fn duration_ms(&self) -> u64 {
        let diff = self.finished_ms.saturating_sub(self.started_ms);
        if diff <= 0 { 0 } else { diff as u64 }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 590-616 of 1936 (repository grok-build)
````
pub fn fmt_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        let tenths = (ms + 50) / 100;
        let secs = tenths / 10;
        let rem = tenths % 10;
        if secs >= 60 {
            let mins = secs / 60;
            let rem_secs = secs % 60;
            format!("{mins}m{rem_secs:02}s")
        } else {
            format!("{secs}.{rem}s")
        }
    } else if ms < 3_600_000 {
        let total_secs = ms / 1_000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m{secs:02}s")
    } else {
        let total_mins = ms / 60_000;
        let hours = total_mins / 60;
        let mins = total_mins % 60;
        format!("{hours}h{mins:02}m")
    }
}

````

### `crates/codegen/xai-grok-pager/src/acpx/step_digest.rs` lines 170-181 of 1217 (repository grok-build)
````
pub fn effective_outcome(step: &Step) -> Outcome {
    if step.outcome != Outcome::Ok {
        return step.outcome;
    }
    if non_zero_exit_code(step).is_some()
        || step.output.get("ok").and_then(Value::as_bool) == Some(false)
    {
        Outcome::Failed
    } else {
        Outcome::Ok
    }
}
````

=== TASK SPECIFICATION ===

Slice ID: preview-step-table

Ownership:
Files: `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` and `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`.
In `views/acpx_modal.rs`, the worker owns:
- `build_run_preview_lines`: replace the single arrow-delimited executed path line with table rows under the "Executed path" section heading.
- `executed_path_line`: replace with the step table line builder.
- `wrap_display_line`: adjust visibility to `pub(super)` so `ledger.rs` can reuse it for space-preserving wrapping of inline preview continuation lines.
- Unit tests: `failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow` and `running_finished_group_cancelled_retries_and_missing_evidence_summaries` (update existing arrow-joined string assertions to the new table format), plus new tests for table formatting, column alignment, and the empty-run case.
In `views/acpx_modal/ledger.rs`, the worker owns:
- `preview_continuation_lines`: replace whitespace-collapsing `wrap_words(&line.text, wrap_w)` with space-preserving character wrapping `super::wrap_display_line(&line.text, wrap_w)` so column padding inside preview lines is retained in the narrow inline preview.
- Unit tests: verify narrow inline preview table alignment.

Do not edit:
- `format_executed_path` or `executed_count_and_path_with_retry_unknown_empty_and_unrun_rail` in `views/acpx_modal/ledger.rs`; list-row path formatting belongs to the sectioned-list packet.
- Any non-preview continuation line wrapping in `views/acpx_modal/ledger.rs` (in `continuation_lines_for` and `flow_question_lines`); non-preview continuation lines must continue to use `wrap_words`.
- `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` or `crates/codegen/xai-grok-pager/src/acpx/step_digest.rs`; attached read-only for types, helpers, and outcomes.
- Mode routing, help overlays, detail panel, inspector, or gate answering logic.

Goal & Acceptance Sentence:
Replace the scattered dense arrow-joined executed path in the opening run preview with an aligned, neatly organized table of executed steps.
Acceptance sentence: In both the wide side preview and the narrow inline preview of an executed workflow run, the "Executed path" section displays an aligned table of executed steps—one preview line per executed attempt in execution order, with columns for attempt number, step name, result glyph/outcome, duration, and optional agent—preserving column alignment without collapsing whitespace, while a run with no steps retains "No steps executed yet".

Behaviour Contract:
- Heading line: Section heading `PreviewLine::new(PreviewLineKind::Section, "Executed path")`.
- Empty case: If `run.steps` is empty, emit exactly one muted line: `PreviewLine::new(PreviewLineKind::Muted, "No steps executed yet")`.
- Non-empty case: When `!run.steps.is_empty()`, emit one table row per executed attempt in `run.steps` in execution order. Each row is a single `PreviewLine::new(PreviewLineKind::Body, row_str)`. There is no cap on the number of rows (the preview viewport scrolls).
- Columns (left to right, separated by 2 spaces):
  1. Attempt number: 1-based attempt index (`1`, `2`, ...). Padded to the display width of the largest attempt number in the run (`run.steps.len().to_string().width()`).
  2. Step name: `step.node_id`. Left-aligned, padded to the maximum display width of `node_id` across all executed attempts in the run.
  3. Result: Outcome evaluated via `crate::acpx::step_digest::effective_outcome(step)` and glyph from `bundle::NodeState::Done(outcome).glyph()`.
     - When `outcome == bundle::Outcome::Ok`: exactly the glyph `"✓"`.
     - When `outcome != bundle::Outcome::Ok`: the glyph, followed by a space, followed by the lowercase outcome word:
       - `bundle::Outcome::Failed` => `"✗ failed"`
       - `bundle::Outcome::TimedOut` => `"✗ timed_out"`
       - `bundle::Outcome::Cancelled` => `"⊘ cancelled"`
       - `bundle::Outcome::Unknown` => `"? unknown"`
     Left-aligned, padded to the maximum display width of the result string across all executed attempts in the run.
  4. Duration: Formatted duration from `bundle::fmt_duration(step.duration_ms())`. Padded to the maximum display width of the duration string across all executed attempts in the run.
  5. Agent (conditional column): If at least one executed step in `run.steps` has `step.agent_name.is_some()`, an agent column is appended. Steps with an agent show `step.agent_name.as_deref().unwrap()`; steps without an agent have an empty cell. If no step in the run records an agent name, the agent column is omitted entirely.
- Column separation and trimming: Adjacent columns are separated by exactly two spaces (`"  "`). Trailing spaces on each row line are omitted.
- Cursor and Linewise Copy: Each table row is one `PreviewLine`. In visual mode and linewise copy (`y`), copying a line copies exactly that row's text without gutter characters, render wraps, or ANSI codes.
- Wide vs Narrow Rendering:
  - Wide preview (>= 120 columns): Handled by `LedgerPreviewState::render`, which wraps each line by character with `wrap_display_line` and prepends the 2-character gutter (`"  "`, `"▸ "`, or `"▎ "`).
  - Narrow inline preview (< 120 columns): Handled by `LedgerState::preview_continuation_lines`. Replacing `wrap_words(&line.text, wrap_w)` with `super::wrap_display_line(&line.text, wrap_w)` preserves runs of spaces between table columns, keeping the table aligned under the selected ledger row.

Worked Example Table:
A run with 3 executed attempts:
- Attempt 1: `node_id: "cargo_check"`, failed, 12ms duration, agent None.
- Attempt 2: `node_id: "repair_compile"`, ok, 4200ms duration, agent Some("coder").
- Attempt 3: `node_id: "cargo_check"`, ok, 1100ms duration, agent None.

Resulting `PreviewLine` row texts:
```
1  cargo_check     ✗ failed  12ms
2  repair_compile  ✓         4.2s  coder
3  cargo_check     ✓         1.1s
```

Rendered in the wide side preview (with 2-character gutter):
```
  1  cargo_check     ✗ failed  12ms
  2  repair_compile  ✓         4.2s  coder
  3  cargo_check     ✓         1.1s
```

Representation Guidance:
- In `views/acpx_modal.rs`, replace `executed_path_line(run: &Run) -> Option<String>` with a helper `build_executed_step_table_lines(run: &bundle::Run) -> Vec<PreviewLine>`.
- In `build_run_preview_lines`:
  ```rust
  lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
  if run.steps.is_empty() {
      lines.push(PreviewLine::new(
          PreviewLineKind::Muted,
          "No steps executed yet",
      ));
  } else {
      lines.extend(build_executed_step_table_lines(run));
  }
  ```
- Make `wrap_display_line` in `views/acpx_modal.rs` visible as `pub(super) fn wrap_display_line(text: &str, max_width: usize) -> Vec<String>`.
- In `views/acpx_modal/ledger.rs` inside `preview_continuation_lines`:
  Replace `wrap_words(&line.text, wrap_w)` with `super::wrap_display_line(&line.text, wrap_w)`.

Tests:
- Update `failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow` in `views/acpx_modal.rs`:
  Replace `assert!(all.contains("✓ prepare → ✗ cargo_check"));` with assertions matching the table rows, asserting that `all` contains `"prepare"`, `"cargo_check"`, `"✓"`, and `"✗ failed"`.
- Update `running_finished_group_cancelled_retries_and_missing_evidence_summaries` in `views/acpx_modal.rs`:
  Replace `assert!(fin_text.contains("✗ check → ✓ check → ✓ ship"));` with assertions verifying the table rows for attempt 1 (failed `check`), attempt 2 (successful `check`), and attempt 3 (successful `ship`).
- New test `executed_step_table_formatting_and_alignment`:
  Construct a run with multi-step executions having different outcomes, durations, and optional agents. Assert column alignment, 2-space column separators, right-padded step names, outcome glyphs with failure words, and no trailing whitespace on rows lacking agents.
- New test `executed_step_table_empty_run_shows_no_steps_yet`:
  Assert an executed run with an empty `steps` vector emits "Executed path" followed by "No steps executed yet".
- New/updated test in `views/acpx_modal/ledger.rs`:
  Verify `preview_continuation_lines` does not collapse multi-space runs, keeping padded table columns aligned when rendered into a narrow buffer.

Coordinator answers (these settle the writer's question and three points its packet left open):
- Column header: yes. The first line under "Executed path" is one header row, `PreviewLine::new(PreviewLineKind::Muted, ...)`, with the cells `#`, `step`, `result`, `duration`, and `agent` when the agent column is present, padded with the same widths as the attempt rows (each column is as wide as its widest cell, header included). The empty case has no header row.
- Narrow-pane wrapping: in `preview_continuation_lines`, only a preview line whose text contains two consecutive spaces is wrapped with `super::wrap_display_line`; every other preview line keeps `wrap_words`. The existing assertions in `inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls` must pass unchanged.
- Test fixtures: in `steps.json` a step records its agent as `"agent": {"agentName": "<name>"}`.
- The two updated tests assert the complete text of each table row their fixture produces (number, step, result, duration), not separate `contains` checks for a name and a glyph.

Edit list format. The file is Markdown. List the edits in application order;
each edit has exactly this shape:

## Edit <N>: <short purpose>
Path: <repository-relative path>
OLD:
~~~rust
<existing lines copied verbatim from one attached excerpt>
~~~
NEW:
~~~rust
<complete replacement>
~~~

Rules:
- Copy OLD character for character from an attached excerpt, including
  indentation, blank lines and comments. Never retype, reformat, abbreviate or
  elide it. OLD must occur exactly once in the file: include enough lines to be
  unique, normally the whole function, impl item, struct or test.
- Every OLD quotes the original attached source, never the result of an
  earlier edit. No two OLD blocks overlap.
- To insert new code (a field, function or test), quote a nearby existing
  anchor as OLD and give the anchor plus the new code as NEW.
- NEW is complete code with no "...", "unchanged" or elided bodies.
- Prefer replacing whole functions and whole test functions to small fragments.
- Inside the file use only ~~~ fences, never triple backticks.
- Never edit code outside the attached excerpts. If the change needs that, add
  a final "## Coordinator follow-ups" section naming each location and reason.

The coordinator matches each OLD exactly once on the pinned base and stops on
zero or several matches, then applies the edits and runs format, compile and
the targeted tests.

Return exactly:
=== FILE: task-scripts/acpx-disclosure-returns/preview-step-table.edits.md ===
```markdown
<complete Markdown edit list>
```
