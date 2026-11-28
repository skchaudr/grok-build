=== FILE: task-scripts/acpx-disclosure-returns/agent-turn-colour.edits.md ===
```markdown
## Edit 1: Add session_record_ids helper to acpx bundle loader
Path: crates/codegen/xai-grok-pager/src/acpx/bundle.rs
OLD:
~~~rust
pub fn flow_path(run_dir: &Path) -> Option<PathBuf> {
    [run_dir.join("manifest.json"), run_dir.join("projections").join("live.json")]
        .iter()
        .find_map(|file| read_json_file(file).and_then(|v| string_field(&v, "flowPath")))
        .map(PathBuf::from)
}
~~~
NEW:
~~~rust
pub fn flow_path(run_dir: &Path) -> Option<PathBuf> {
    [run_dir.join("manifest.json"), run_dir.join("projections").join("live.json")]
        .iter()
        .find_map(|file| read_json_file(file).and_then(|v| string_field(&v, "flowPath")))
        .map(PathBuf::from)
}

pub fn session_record_ids(run_dir: &Path) -> Vec<String> {
    let live = read_json_file(&run_dir.join("projections").join("live.json"));
    let run_proj = read_json_file(&run_dir.join("projections").join("run.json"));
    let mut ids = Vec::new();
    for source in [run_proj.as_ref(), live.as_ref()].into_iter().flatten() {
        if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
            for bval in bindings.values() {
                if let Some(rec_id) = str_field(bval, "acpxRecordId")
                    .or_else(|| str_field(bval, "acpx_record_id"))
                    && !ids.iter().any(|id| id == rec_id)
                {
                    ids.push(rec_id.to_string());
                }
            }
        }
    }
    ids
}
~~~

## Edit 2: Add record_ids field to RowExtra
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
/// Per-run facts the parent loads (cached) so the ledger does no I/O.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowExtra {
    pub rail: Vec<NodeState>,
    pub executed: Option<Vec<(String, Outcome)>>,
    pub agents: String,
    pub stalled: bool,
    pub question: Option<String>,
    pub answers: Option<GateAnswer>,
    pub flow_path: Option<PathBuf>,
}
~~~
NEW:
~~~rust
/// Per-run facts the parent loads (cached) so the ledger does no I/O.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowExtra {
    pub rail: Vec<NodeState>,
    pub executed: Option<Vec<(String, Outcome)>>,
    pub agents: String,
    pub stalled: bool,
    pub question: Option<String>,
    pub answers: Option<GateAnswer>,
    pub flow_path: Option<PathBuf>,
    pub record_ids: Vec<String>,
}
~~~

## Edit 3: Resolve workflow title color in render_session_row and add workflow lookup helpers
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
    fn render_session_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        sess: &SessionSummary,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let layout = SessionColumns::for_width(w);
        let (glyph, glyph_color) = if sess.closed {
            ("○", theme.gray_dim)
        } else {
            ("●", theme.accent_running)
        };

        let cwd_last = last_path_component(&sess.cwd);
        let msgs = sess.messages.to_string();
        let tokens = fmt_tokens(sess.tokens);
        let cost = sess
            .cost_usd
            .map(|c| format!("${c:.2}"))
            .unwrap_or_default();
        let age = fmt_age(now_ms.saturating_sub(sess.last_used_ms));

        let spans = layout.build_spans(
            glyph,
            glyph_color,
            &sess.title,
            &sess.agent,
            cwd_last,
            &msgs,
            &tokens,
            &cost,
            &age,
            base_mod,
            theme,
        );
        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }
}
~~~
NEW:
~~~rust
    fn render_session_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        sess: &SessionSummary,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let layout = SessionColumns::for_width(w);
        let (glyph, glyph_color) = if sess.closed {
            ("○", theme.gray_dim)
        } else {
            ("●", theme.accent_running)
        };
        let title_color = self
            .workflow_for_session(&sess.record_id)
            .map(|flow| Self::workflow_color(flow, theme))
            .unwrap_or(theme.text_primary);

        let cwd_last = last_path_component(&sess.cwd);
        let msgs = sess.messages.to_string();
        let tokens = fmt_tokens(sess.tokens);
        let cost = sess
            .cost_usd
            .map(|c| format!("${c:.2}"))
            .unwrap_or_default();
        let age = fmt_age(now_ms.saturating_sub(sess.last_used_ms));

        let spans = layout.build_spans(
            glyph,
            glyph_color,
            &sess.title,
            title_color,
            &sess.agent,
            cwd_last,
            &msgs,
            &tokens,
            &cost,
            &age,
            base_mod,
            theme,
        );
        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn workflow_for_session(&self, record_id: &str) -> Option<&str> {
        self.runs
            .iter()
            .filter(|r| {
                self.extras
                    .get(&r.run_id)
                    .is_some_and(|extra| extra.record_ids.iter().any(|id| id == record_id))
            })
            .max_by_key(|r| r.started_ms)
            .map(|r| r.flow_name.as_str())
    }

    fn workflow_color(name: &str, theme: &Theme) -> Color {
        let palette = [
            theme.path,
            theme.running,
            theme.accent_model,
            theme.accent_plan,
            theme.accent_skill,
            theme.accent_remember,
        ];
        let mut hash: u64 = 0;
        for &b in name.as_bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(b as u64);
        }
        palette[(hash as usize) % palette.len()]
    }
}
~~~

## Edit 4: Apply title_color to title span in SessionColumns::build_spans
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
    #[allow(clippy::too_many_arguments)]
    fn build_spans(
        &self,
        glyph: &str,
        glyph_color: Color,
        title: &str,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
        base_mod: Modifier,
        theme: &Theme,
    ) -> Vec<Span<'static>> {
        let tw = self.title_width();
        let mut spans = Vec::new();
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.push(Span::styled(
            pad_right(&truncate_str(title, tw), tw),
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(base_mod),
        ));
        let sec_style = Style::default().fg(theme.gray).add_modifier(base_mod);
        if self.show_agent {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W)),
                sec_style,
            ));
        }
        if self.show_cwd {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W)),
                sec_style,
            ));
        }
        if self.show_msgs {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W)),
                sec_style,
            ));
        }
        if self.show_tokens {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W)),
                sec_style,
            ));
        }
        if self.show_cost {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W)),
                sec_style,
            ));
        }
        if self.show_age {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W)),
                sec_style,
            ));
        }
        spans
    }
~~~
NEW:
~~~rust
    #[allow(clippy::too_many_arguments)]
    fn build_spans(
        &self,
        glyph: &str,
        glyph_color: Color,
        title: &str,
        title_color: Color,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
        base_mod: Modifier,
        theme: &Theme,
    ) -> Vec<Span<'static>> {
        let tw = self.title_width();
        let mut spans = Vec::new();
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.push(Span::styled(
            pad_right(&truncate_str(title, tw), tw),
            Style::default().fg(title_color).add_modifier(base_mod),
        ));
        let sec_style = Style::default().fg(theme.gray).add_modifier(base_mod);
        if self.show_agent {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W)),
                sec_style,
            ));
        }
        if self.show_cwd {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W)),
                sec_style,
            ));
        }
        if self.show_msgs {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W)),
                sec_style,
            ));
        }
        if self.show_tokens {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W)),
                sec_style,
            ));
        }
        if self.show_cost {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W)),
                sec_style,
            ));
        }
        if self.show_age {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W)),
                sec_style,
            ));
        }
        spans
    }
~~~

## Edit 5: Add workflow color and conflict resolution tests to ledger.rs
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs
OLD:
~~~rust
    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_named_run("r-old", "ship", "Ship", RunStatus::Completed, 1_000, 1_500),
            make_named_run("r-new", "ship", "Ship", RunStatus::Completed, 2_000, 2_500),
        ]);
        state.set_sessions(vec![make_session("rec-42", "Agent Turn", false, 2_000)]);

        // Collapsed group representative copies /open <rep_id>.
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-new".to_string())
        );

        // Expanded child copies /open <child_id>.
        state.handle_key(&key(KeyCode::Char(' ')));
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-old".to_string())
        );

        // Agent Turns tab still copies the selected record ID.
        state.handle_key(&key(KeyCode::Tab));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("rec-42".to_string())
        );
    }
~~~
NEW:
~~~rust
    fn y_copies_open_command_on_flows_and_record_id_on_sessions() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_named_run("r-old", "ship", "Ship", RunStatus::Completed, 1_000, 1_500),
            make_named_run("r-new", "ship", "Ship", RunStatus::Completed, 2_000, 2_500),
        ]);
        state.set_sessions(vec![make_session("rec-42", "Agent Turn", false, 2_000)]);

        // Collapsed group representative copies /open <rep_id>.
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-new".to_string())
        );

        // Expanded child copies /open <child_id>.
        state.handle_key(&key(KeyCode::Char(' ')));
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("/open r-old".to_string())
        );

        // Agent Turns tab still copies the selected record ID.
        state.handle_key(&key(KeyCode::Tab));
        assert_eq!(
            state.handle_key(&key(KeyCode::Char('y'))),
            LedgerOutcome::Copy("rec-42".to_string())
        );
    }

    #[test]
    fn session_row_title_coloured_by_workflow_from_extras() {
        let mut r1 = make_run("r1", "Deploy Run", RunStatus::Completed, 1_000);
        r1.flow_name = "deploy".to_string();
        let mut r2 = make_run("r2", "Ship Run", RunStatus::Completed, 1_000);
        r2.flow_name = "ship".to_string();

        let extras = HashMap::from([
            (
                "r1".to_string(),
                RowExtra {
                    record_ids: vec!["rec-1".to_string()],
                    ..RowExtra::default()
                },
            ),
            (
                "r2".to_string(),
                RowExtra {
                    record_ids: vec!["rec-2".to_string()],
                    ..RowExtra::default()
                },
            ),
        ]);

        let s1 = make_session("rec-1", "Deploy Turn", false, 1_000);
        let s2 = make_session("rec-2", "Ship Turn", false, 1_000);
        let s3 = make_session("rec-3", "Unbound Turn", false, 1_000);

        let mut state = LedgerState::new();
        state.set_runs(vec![r1, r2]);
        state.set_extras(extras);
        state.set_sessions(vec![s1, s2, s3]);
        state.handle_key(&key(KeyCode::Tab));

        let theme = Theme::default();
        let area = Rect::new(0, 0, 120, 10);
        let mut buf = Buffer::empty(area);
        state.render_sessions(&mut buf, area, &theme, 2_000);

        let title_fg = |title: &str| -> Color {
            for y in 0..buf.area.height {
                let text = row_text(&buf, y);
                if let Some(byte_idx) = text.find(title) {
                    let x = text[..byte_idx].chars().count() as u16;
                    return buf[(x, y)].fg;
                }
            }
            panic!("title {title:?} not found in buffer:\n{}", all_text(&buf));
        };

        assert_eq!(title_fg("Deploy Turn"), theme.accent_remember);
        assert_eq!(title_fg("Ship Turn"), theme.accent_skill);
        assert_eq!(title_fg("Unbound Turn"), theme.text_primary);
    }

    #[test]
    fn session_row_workflow_conflict_latest_started_wins() {
        let mut r_old = make_run("r-old", "Deploy Run", RunStatus::Completed, 6_000);
        r_old.started_ms = 1_000;
        r_old.flow_name = "deploy".to_string();

        let mut r_new = make_run("r-new", "Ship Run", RunStatus::Completed, 7_000);
        r_new.started_ms = 2_000;
        r_new.flow_name = "ship".to_string();

        let extras = HashMap::from([
            (
                "r-old".to_string(),
                RowExtra {
                    record_ids: vec!["rec-shared".to_string()],
                    ..RowExtra::default()
                },
            ),
            (
                "r-new".to_string(),
                RowExtra {
                    record_ids: vec!["rec-shared".to_string()],
                    ..RowExtra::default()
                },
            ),
        ]);

        let mut state = LedgerState::new();
        state.set_runs(vec![r_old, r_new]);
        state.set_extras(extras);
        state.set_sessions(vec![make_session("rec-shared", "Shared Turn", false, 7_000)]);
        state.handle_key(&key(KeyCode::Tab));

        let theme = Theme::default();
        let area = Rect::new(0, 0, 120, 10);
        let mut buf = Buffer::empty(area);
        state.render_sessions(&mut buf, area, &theme, 8_000);

        let mut fg = None;
        for y in 0..buf.area.height {
            let text = row_text(&buf, y);
            if let Some(byte_idx) = text.find("Shared Turn") {
                let x = text[..byte_idx].chars().count() as u16;
                fg = Some(buf[(x, y)].fg);
                break;
            }
        }
        assert_eq!(fg, Some(theme.accent_skill));
    }
~~~

## Edit 6: Populate record_ids in row_extra
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
fn row_extra(summary: &RunSummary) -> RowExtra {
    let Ok(run) = bundle::load_run(&summary.dir) else { return RowExtra::default() };
    let steps = bundle::step_settings(&summary.dir);
    let nodes = bundle::node_settings(&summary.dir);
    // The agent that did the most recent agent step, else the first one the flow declares.
    let agents = run
        .steps
        .iter()
        .rev()
        .filter_map(|step| steps.get(&step.attempt_id))
        .chain(run.flow.nodes.iter().filter_map(|node| nodes.get(&node.id)))
        .map(bundle::AgentSettings::label)
        .find(|label| !label.is_empty())
        .unwrap_or_default();
    RowExtra {
        rail: run.flow.nodes.iter().map(|node| run.node_state(&node.id)).collect(),
        executed: Some(
            run.steps
                .iter()
                .map(|step| (step.node_id.clone(), step.outcome))
                .collect(),
        ),
        agents,
        stalled: false,
        question: (run.summary.status == bundle::RunStatus::Waiting).then(|| run.summary.status_detail.clone()).flatten(),
        answers: parse_gate_answer(&run.input),
        flow_path: bundle::flow_path(&summary.dir),
    }
}
~~~
NEW:
~~~rust
fn row_extra(summary: &RunSummary) -> RowExtra {
    let Ok(run) = bundle::load_run(&summary.dir) else { return RowExtra::default() };
    let steps = bundle::step_settings(&summary.dir);
    let nodes = bundle::node_settings(&summary.dir);
    // The agent that did the most recent agent step, else the first one the flow declares.
    let agents = run
        .steps
        .iter()
        .rev()
        .filter_map(|step| steps.get(&step.attempt_id))
        .chain(run.flow.nodes.iter().filter_map(|node| nodes.get(&node.id)))
        .map(bundle::AgentSettings::label)
        .find(|label| !label.is_empty())
        .unwrap_or_default();
    RowExtra {
        rail: run.flow.nodes.iter().map(|node| run.node_state(&node.id)).collect(),
        executed: Some(
            run.steps
                .iter()
                .map(|step| (step.node_id.clone(), step.outcome))
                .collect(),
        ),
        agents,
        stalled: false,
        question: (run.summary.status == bundle::RunStatus::Waiting).then(|| run.summary.status_detail.clone()).flatten(),
        answers: parse_gate_answer(&run.input),
        flow_path: bundle::flow_path(&summary.dir),
        record_ids: bundle::session_record_ids(&summary.dir),
    }
}
~~~

## Edit 7: Add unit test for reading session record_ids from live projections
Path: crates/codegen/xai-grok-pager/src/views/acpx_modal.rs
OLD:
~~~rust
    #[test]
    fn row_extra_reads_recorded_flow_path_without_requiring_file_to_exist() {
        let fx = write_fixture("completed");
        let missing_path = "/nonexistent/project-alpha/flows/ship.yaml";
        fs::write(
            fx.run_dir.join("manifest.json"),
            format!(r#"{{"flowPath":"{missing_path}"}}"#),
        )
        .expect("write manifest.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.flow_path, Some(PathBuf::from(missing_path)));
    }
}
~~~
NEW:
~~~rust
    #[test]
    fn row_extra_reads_recorded_flow_path_without_requiring_file_to_exist() {
        let fx = write_fixture("completed");
        let missing_path = "/nonexistent/project-alpha/flows/ship.yaml";
        fs::write(
            fx.run_dir.join("manifest.json"),
            format!(r#"{{"flowPath":"{missing_path}"}}"#),
        )
        .expect("write manifest.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.flow_path, Some(PathBuf::from(missing_path)));
    }

    #[test]
    fn row_extra_reads_session_record_ids_from_live_projections() {
        let fx = write_fixture("completed");
        fs::write(
            fx.run_dir.join("projections").join("live.json"),
            r#"{
                "runId": "run-001",
                "flowName": "deploy-flow",
                "runTitle": "Deploy Run",
                "status": "completed",
                "startedAt": "2025-03-02T10:00:00Z",
                "updatedAt": "2025-03-02T10:00:00Z",
                "sessionBindings": {
                    "b1": {
                        "bundleId": "bundle-alpha",
                        "agentName": "agent-one",
                        "acpxRecordId": "rec-100",
                        "acpSessionId": "session-1"
                    }
                }
            }"#,
        )
        .expect("write live.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.record_ids, vec!["rec-100".to_string()]);
    }
}
~~~
```