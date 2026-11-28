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

=== REPOSITORY CONTEXT (10 excerpts) ===

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 55-67 of 4815 (repository grok-build)
````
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2669-2977 of 4815 (repository grok-build)
````
    fn render_sessions(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let indices = self.filtered_session_indices();
        if indices.is_empty() {
            let msg = if !self.session_filter.is_empty() || self.session_active_only {
                "No matching agent turns"
            } else {
                "No agent turns found"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }

        // Row 0 of `area` is the column header row in `theme.gray_dim`
        self.render_session_header(
            buf,
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 1,
            },
            theme,
        );

        let rows_h = area.height.saturating_sub(1) as usize;
        if rows_h == 0 {
            return;
        }

        let selected_pos = self
            .session_selected_id
            .as_ref()
            .and_then(|id| {
                indices
                    .iter()
                    .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
            })
            .unwrap_or(0);

        if selected_pos < self.session_scroll {
            self.session_scroll = selected_pos;
        } else if selected_pos >= self.session_scroll + rows_h {
            self.session_scroll = (selected_pos + 1).saturating_sub(rows_h);
        }
        let max_scroll = indices.len().saturating_sub(rows_h);
        if self.session_scroll > max_scroll {
            self.session_scroll = max_scroll;
        }

        for (line_offset, &sess_idx) in indices
            .iter()
            .skip(self.session_scroll)
            .take(rows_h)
            .enumerate()
        {
            if let Some(sess) = self.sessions.get(sess_idx) {
                let y = area.y.saturating_add(1 + line_offset as u16);
                let row_rect = Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: 1,
                };
                let is_selected =
                    self.session_selected_id.as_deref() == Some(sess.record_id.as_str());
                self.render_session_row(buf, row_rect, sess, is_selected, theme, now_ms);
            }
        }
    }

    fn render_session_header(&self, buf: &mut Buffer, row: Rect, theme: &Theme) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let layout = SessionColumns::for_width(w);
        let style = Style::default().fg(theme.gray_dim);
        let line_str = layout.format_row(" ", "SESSION", "AGENT", "CWD", "MSGS", "TOKENS", "COST", "AGE");
        let line = Line::from(Span::styled(truncate_str(&line_str, w), style));
        buf.set_line(row.x, row.y, &line, row.width);
    }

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

struct SessionColumns {
    width: usize,
    show_agent: bool,
    show_cwd: bool,
    show_msgs: bool,
    show_tokens: bool,
    show_cost: bool,
    show_age: bool,
}

impl SessionColumns {
    const AGENT_W: usize = 12;
    const CWD_W: usize = 14;
    const MSGS_W: usize = 5;
    const TOKENS_W: usize = 7;
    const COST_W: usize = 7;
    const AGE_W: usize = 5;

    fn for_width(width: usize) -> Self {
        // Drop columns from the right as width shrinks:
        // Order from left to right: glyph(2) + title + agent + cwd + msgs + tokens + cost + age
        // Drop from right: age (<56), cost (<110), tokens (<96), msgs (<84), cwd (<70), agent (<54)
        let show_agent = width >= 46;
        let show_cwd = width >= 64;
        let show_msgs = width >= 74;
        let show_tokens = width >= 86;
        let show_cost = width >= 98;
        let show_age = width >= 108;
        Self {
            width,
            show_agent,
            show_cwd,
            show_msgs,
            show_tokens,
            show_cost,
            show_age,
        }
    }

    fn title_width(&self) -> usize {
        let mut fixed = 2; // glyph + space
        if self.show_agent {
            fixed += 1 + Self::AGENT_W;
        }
        if self.show_cwd {
            fixed += 1 + Self::CWD_W;
        }
        if self.show_msgs {
            fixed += 1 + Self::MSGS_W;
        }
        if self.show_tokens {
            fixed += 1 + Self::TOKENS_W;
        }
        if self.show_cost {
            fixed += 1 + Self::COST_W;
        }
        if self.show_age {
            fixed += 1 + Self::AGE_W;
        }
        self.width.saturating_sub(fixed).max(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn format_row(
        &self,
        glyph: &str,
        title: &str,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
    ) -> String {
        let tw = self.title_width();
        let mut out = format!("{} {}", glyph, pad_right(&truncate_str(title, tw), tw));
        if self.show_agent {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W));
        }
        if self.show_cwd {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W));
        }
        if self.show_msgs {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W));
        }
        if self.show_tokens {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W));
        }
        if self.show_cost {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W));
        }
        if self.show_age {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W));
        }
        out
    }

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
}

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3126-3185 of 4815 (repository grok-build)
````
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn make_run(id: &str, title: &str, status: RunStatus, updated_ms: i64) -> RunSummary {
        RunSummary {
            run_id: id.to_string(),
            dir: PathBuf::from(format!("/tmp/runs/{id}")),
            flow_name: format!("flow-{id}"),
            title: title.to_string(),
            status,
            started_ms: updated_ms - 5_000,
            updated_ms,
            finished_ms: matches!(
                status,
                RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut
            )
            .then_some(updated_ms),
            current_node: Some("build_node".to_string()),
            waiting_on: (status == RunStatus::Waiting).then(|| "approve_step".to_string()),
            status_detail: None,
            error: (status == RunStatus::Failed).then(|| "exit code 1".to_string()),
        }
    }

    fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
        SessionSummary {
            record_id: id.to_string(),
            acp_session_id: format!("acp-{id}"),
            name: format!("name-{id}"),
            title: title.to_string(),
            agent: "grok".to_string(),
            cwd: "/workspace/my-repo".to_string(),
            created_ms: last_used_ms - 10_000,
            last_used_ms,
            closed,
            messages: 12,
            tokens: 12_300,
            cost_usd: Some(0.12),
            stream_path: PathBuf::from(format!("/tmp/sessions/{id}.stream.ndjson")),
        }
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        let w = buf.area.width;
        let mut s = String::new();
        for x in 0..w {
            s.push_str(buf[(x, y)].symbol());
        }
        s.trim_end().to_string()
    }

    fn all_text(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 4267-4297 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 1007-1036 of 3889 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` lines 3684-3774 of 3889 (repository grok-build)
````
    fn row_extra_reads_gate_answer_and_handles_missing_or_malformed_gate() {
        let fx = write_fixture("completed");
        let run_json_path = fx.run_dir.join("projections").join("run.json");

        fs::write(
            &run_json_path,
            r#"{"input":{"gate":{"runId":"r1","node":"g","choice":"approve"}}}"#,
        )
        .expect("write run.json");
        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(
            extra.answers,
            Some(GateAnswer {
                run_id: "r1".into(),
                choice: "approve".into(),
            })
        );

        fs::write(&run_json_path, r#"{"input":{"other":1}}"#).expect("write run.json without gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);

        fs::write(&run_json_path, r#"{"input":{"gate":"not-an-object"}}"#)
            .expect("write run.json with string gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);
    }

    #[test]
    fn run_outside_extras_limit_gets_answers_with_empty_rail() {
        let fx = write_fixture("completed");
        fs::write(
            fx.run_dir.join("projections").join("run.json"),
            r#"{"input":{"gate":{"runId":"waiting-run","node":"g","choice":"ship"}}}"#,
        )
        .expect("write old run.json");

        for i in 0..EXTRAS_LIMIT {
            let dir = fx.runs_base.join(format!("newer-{i:03}"));
            let proj = dir.join("projections");
            fs::create_dir_all(&proj).expect("create newer proj");
            let live = format!(
                r#"{{
                    "runId": "newer-{i:03}",
                    "flowName": "deploy-flow",
                    "runTitle": "Newer {i}",
                    "status": "completed",
                    "startedAt": "2025-03-02T10:{:02}:{:02}Z",
                    "updatedAt": "2025-03-02T10:{:02}:{:02}Z"
                }}"#,
                i / 60,
                i % 60,
                i / 60,
                i % 60
            );
            fs::write(proj.join("live.json"), live).expect("write newer live.json");
            fs::write(
                dir.join("flow.json"),
                r#"{"name":"deploy-flow","startAt":"plan","nodes":{"plan":{"nodeType":"acp"}}}"#,
            )
            .expect("write newer flow.json");
        }

        let state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        assert!(!state.extras.contains_key("run-001"));
        assert_eq!(
            state.ledger.answered_choice("waiting-run"),
            Some("ship")
        );
    }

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

````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 627-667 of 1936 (repository grok-build)
````
fn read_json_file(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn string_field(v: &Value, key: &str) -> Option<String> {
    str_field(v, key).map(ToOwned::to_owned)
}

fn u64_field(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

fn i64_field(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(Value::as_i64)
}

fn bool_field(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

fn error_field(v: &Value, key: &str) -> Option<String> {
    let err = v.get(key)?;
    match err {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Object(map) => {
            if let Some(msg) = map.get("message").and_then(Value::as_str) {
                Some(msg.to_owned())
            } else {
                serde_json::to_string(err).ok()
            }
        }
        other => serde_json::to_string(other).ok(),
    }
}

````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 1211-1230 of 1936 (repository grok-build)
````
fn extract_agent_map(
    live: Option<&Value>,
    run_proj: Option<&Value>,
) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for source in [run_proj, live].into_iter().flatten() {
        if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
            for (_, bval) in bindings {
                if let (Some(bundle_id), Some(agent_name)) = (
                    str_field(bval, "bundleId"),
                    str_field(bval, "agentName"),
                ) {
                    map.insert(bundle_id.to_owned(), agent_name.to_owned());
                }
            }
        }
    }
    map
}

````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 1348-1356 of 1936 (repository grok-build)
````
pub fn flow_path(run_dir: &Path) -> Option<PathBuf> {
    [run_dir.join("manifest.json"), run_dir.join("projections").join("live.json")]
        .iter()
        .find_map(|file| read_json_file(file).and_then(|v| string_field(&v, "flowPath")))
        .map(PathBuf::from)
}

/// A waiting run's gate choices: the waiting checkpoint step's output `next` object (`{ "<label>": "<flow file>" }`),
/// as (label, flow file) in key order. Empty when the run is not waiting or the checkpoint declares none.
````

### `crates/codegen/xai-grok-pager-render/src/theme/tokyonight.rs` lines 46-145 of 548 (repository grok-build)
````
pub struct Theme {
    // Backgrounds
    pub bg_base: Color,
    pub bg_light: Color,
    pub bg_dark: Color,
    pub bg_highlight: Color,
    pub bg_hover: Color, // Mouse hover row in dropdowns, between bg_highlight and bg_visual
    pub bg_terminal: Color, // For terminal output blocks (currently unused, using bg_dark instead)

    // Accent colors (for vertical lines)
    pub accent_user: Color,
    pub accent_assistant: Color,
    pub accent_thinking: Color,
    pub accent_tool: Color,
    pub accent_system: Color,
    pub accent_error: Color,
    pub accent_success: Color,
    pub accent_running: Color, // For tools that are currently running
    pub accent_skill: Color,   // For skill invocations (slash command skills)

    // Text colors
    pub text_primary: Color,
    pub text_secondary: Color,

    // Gray scale (dim, medium, bright)
    // Every theme defines these three; they provide a consistent hierarchy for secondary/meta text across all themes
    pub gray_dim: Color,    // Dimmest: meta punctuation (`$`, `(+N/-M)`, etc.)
    pub gray: Color,        // Medium: muted text, comments, collapsed content
    pub gray_bright: Color, // Brightest: tool accents, secondary labels

    // Semantic colors
    pub command: Color, // Yellow for shell commands
    pub path: Color,    // Orange for file paths
    pub running: Color, // Cyan for running indicator
    pub warning: Color, // Yellow/amber for warnings

    // Search
    pub fuzzy_accent: Color, // Highlight color for fuzzy search matches

    // Plan mode
    pub accent_plan: Color, // Golden accent for plan mode indicator

    // Context-window overhead category (context info block)
    pub accent_verify: Color, // Violet accent, distinct from plan gold

    // Remember mode
    pub accent_remember: Color, // Green accent for # remember mode

    // Selection
    pub selection_border: Color,
    pub hover_border: Color,
    pub prompt_border: Color,
    pub prompt_border_active: Color,

    // Prompt info
    pub accent_model: Color, // Model name in prompt info line

    // Scrollbar
    pub scrollbar_bg: Color,
    pub scrollbar_fg: Color,

    // Diff colors
    pub diff_delete_bg: Color,
    pub diff_delete_fg: Color,
    pub diff_insert_bg: Color,
    pub diff_insert_fg: Color,
    pub diff_equal_fg: Color,
    pub diff_gutter_fg: Color,

    // Visual selection / dropdown selection background
    pub bg_visual: Color,

    // Paste elements (chip + preview overlay)
    pub paste_bg: Color,
    pub paste_fg: Color,
    pub paste_dim: Color,

    // Markdown rendering colors, used by md_style.rs for headings, code blocks, inline code, links, etc
    // These default to the corresponding top-level theme colors but can be overridden per-theme to customise markdown appearance independently
    pub md_heading_h1: Color,        // H1 headings
    pub md_heading_h1_mod: Modifier, // H1 extra effects
    pub md_heading_h2: Color,        // H2 headings, task unchecked, tables
    pub md_heading_h2_mod: Modifier, // H2 extra effects
    pub md_heading_h3: Color,        // H3 headings, code language tag
    pub md_heading_h3_mod: Modifier, // H3 extra effects
    pub md_heading_h4: Color,        // H4 headings
    pub md_heading_h4_mod: Modifier, // H4 extra effects
    pub md_heading_h5: Color,        // H5 headings, link titles
    pub md_heading_h5_mod: Modifier, // H5 extra effects
    pub md_heading_h6: Color,        // H6 headings
    pub md_heading_h6_mod: Modifier, // H6 extra effects
    pub md_code: Color,              // Inline code, code block delimiters
    pub md_task_checked: Color,      // Task checked
    pub md_task_unchecked: Color,    // Task unchecked
    pub md_muted: Color,             // List items, rules, links
    pub md_quote: Color,             // Blockquote text and bar, set apart from body text
    pub md_code_bg: Color,           // Code block background
    pub md_text: Color,              // Default body text (plain paragraphs, strong, emphasis)
    pub link_fg: Color,              // Clickable link text color
}
````

=== TASK SPECIFICATION ===

Slice ID: agent-turn-colour

Ownership:
- `crates/codegen/xai-grok-pager/src/acpx/bundle.rs`:
  Add `pub fn session_record_ids(run_dir: &Path) -> Vec<String>` beside `flow_path`.
- `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`:
  Add `pub record_ids: Vec<String>` as the final field of `RowExtra`. Add private helper methods `workflow_for_session` and `workflow_color` to `LedgerState`. In `render_session_row`, look up the workflow name and pass the resolved `title_color` to `SessionColumns::build_spans`. Update `SessionColumns::build_spans` to take `title_color: Color` and apply it to the title span. Add new tests for workflow color mapping and conflict resolution beside `y_copies_open_command_on_flows_and_record_id_on_sessions`.
- `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs`:
  In `row_extra`, add exactly one line `record_ids: bundle::session_record_ids(&summary.dir),` to the `RowExtra { .. }` struct literal. Add unit test `row_extra_reads_session_record_ids_from_live_projections` beside `row_extra_reads_recorded_flow_path_without_requiring_file_to_exist`.
- Do NOT edit:
  Do not edit `load_extras` (it already uses `..RowExtra::default()` for older runs). Do not edit `SessionSummary`, `parse_session_file`, or `list_sessions`: session records on disk are unchanged; bindings arrive via `RowExtra`. Do not edit `Theme` definitions. Do not change glyph glyphs or glyph colors (`accent_running` / `gray_dim`), secondary cell colors (`theme.gray`), row selection highlight (`theme.bg_highlight`), or row selection bold modifier in `render_session_row`: only the title cell foreground color is altered. Do not edit `SessionColumns::format_row` or column width calculations. Do not alter any key handling, tab cycling, or Flows-mode rendering.

Goal, from the operator's request:
"then for agent turns, I think its fine as is but color code each workflow to give some visual distinction"
Acceptance sentence: In the Agent Turns tab of the ACPX modal, each session row's title cell is rendered in a distinct, consistent color determined by the workflow (`flow_name`) of the run that spawned it, visually distinguishing turns from different workflows while preserving all existing glyph state, metadata columns, and selection styles.

Behaviour contract:
1. Finding a turn's workflow:
   - The turn's record ID is `SessionSummary::record_id`.
   - A run records its bindings in `projections/live.json` (and `projections/run.json`) under the `sessionBindings` object. Each binding has `acpxRecordId` (falling back to `acpx_record_id`), matching the session's `record_id`.
   - For the newest `EXTRAS_LIMIT` (80) runs, `row_extra` populates `RowExtra::record_ids` using `bundle::session_record_ids(&summary.dir)`. Older runs and unbound turns have empty `record_ids`.
   - In `LedgerState::workflow_for_session(&self, record_id: &str) -> Option<&str>`: find all runs in `self.runs` where `self.extras.get(&run.run_id)` contains `record_id` in `record_ids`.
   - If no run contains `record_id`, the turn has no known workflow.
   - If multiple runs contain `record_id`, the run started latest wins (`max_by_key(|r| r.started_ms)`).
   - The turn's workflow name is the winning run's `flow_name`.
2. Fixed palette:
   The palette consists of exactly 6 existing `Theme` colors in this fixed order:
   - Index 0: `theme.accent_user`
   - Index 1: `theme.accent_thinking`
   - Index 2: `theme.accent_tool`
   - Index 3: `theme.accent_system`
   - Index 4: `theme.accent_plan`
   - Index 5: `theme.accent_verify`
   None of these are the row's state colors (`accent_running`, `gray_dim`, `accent_error`, `accent_success`, `warning`).
3. Hash function:
   The palette index is computed using a deterministic polynomial rolling hash of the workflow name's bytes:
   ~~~rust
   fn workflow_palette_index(name: &str, palette_len: usize) -> usize {
       let mut hash: u64 = 0;
       for &b in name.as_bytes() {
           hash = hash.wrapping_mul(31).wrapping_add(b as u64);
       }
       (hash as usize) % palette_len
   }
   ~~~
4. Worked example:
   - Workflow `"ship"`: bytes `[115, 104, 105, 112]`, hash `3529276`. `3529276 % 6 = 4`, mapping to palette entry 4 (`theme.accent_plan`).
   - Workflow `"deploy"`: bytes `[100, 101, 112, 108, 111, 121]`, hash `2959634663`. `2959634663 % 6 = 5`, mapping to palette entry 5 (`theme.accent_verify`).
5. Application:
   - When a session has a known workflow, its title cell span in `SessionColumns::build_spans` is styled with the resolved palette color.
   - When a session has no known workflow, its title cell span is styled with `theme.text_primary` (identical to existing behavior).
   - The glyph (`●` in `theme.accent_running` when open, `○` in `theme.gray_dim` when closed), secondary cells (in `theme.gray`), row selection background (`theme.bg_highlight`), and bold modifier remain unchanged.

Representation guidance:
- In `crates/codegen/xai-grok-pager/src/acpx/bundle.rs`:
  Add `pub fn session_record_ids(run_dir: &Path) -> Vec<String>`:
  ~~~rust
  pub fn session_record_ids(run_dir: &Path) -> Vec<String> {
      let live = read_json_file(&run_dir.join("projections/live.json"));
      let run_proj = read_json_file(&run_dir.join("projections/run.json"));
      let mut ids = Vec::new();
      for source in [run_proj.as_ref(), live.as_ref()].into_iter().flatten() {
          if let Some(bindings) = source.get("sessionBindings").and_then(Value::as_object) {
              for (_, bval) in bindings {
                  if let Some(rec_id) = str_field(bval, "acpxRecordId").or_else(|| str_field(bval, "acpx_record_id")) {
                      if !ids.iter().any(|id: &String| id == rec_id) {
                          ids.push(rec_id.to_string());
                      }
                  }
              }
          }
      }
      ids
  }
  ~~~
- In `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`:
  Add `pub record_ids: Vec<String>` as the final field of `RowExtra`:
  ~~~rust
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
  Add helpers to `LedgerState`:
  ~~~rust
  fn workflow_for_session(&self, record_id: &str) -> Option<&str> {
      self.runs
          .iter()
          .filter(|r| {
              self.extras
                  .get(&r.run_id)
                  .map_or(false, |extra| extra.record_ids.iter().any(|id| id == record_id))
          })
          .max_by_key(|r| r.started_ms)
          .map(|r| r.flow_name.as_str())
  }

  fn workflow_color(name: &str, theme: &Theme) -> Color {
      let palette = [
          theme.accent_user,
          theme.accent_thinking,
          theme.accent_tool,
          theme.accent_system,
          theme.accent_plan,
          theme.accent_verify,
      ];
      let mut hash: u64 = 0;
      for &b in name.as_bytes() {
          hash = hash.wrapping_mul(31).wrapping_add(b as u64);
      }
      palette[(hash as usize) % palette.len()]
  }
  ~~~
  In `render_session_row`:
  ~~~rust
  let title_color = self
      .workflow_for_session(&sess.record_id)
      .map(|flow| Self::workflow_color(flow, theme))
      .unwrap_or(theme.text_primary);
  ~~~
  Pass `title_color` to `layout.build_spans(...)`.
  In `SessionColumns::build_spans`: add `title_color: Color` parameter and set the title span style to `.fg(title_color).add_modifier(base_mod)`.
- In `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs`:
  In `row_extra`:
  ~~~rust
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
  ~~~

Tests:
1. `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs`:
   Add unit test `row_extra_reads_session_record_ids_from_live_projections`:
   Write `projections/live.json` containing:
   ~~~json
   {
     "sessionBindings": {
       "b1": {
         "bundleId": "bundle-alpha",
         "agentName": "agent-one",
         "acpxRecordId": "rec-100",
         "acpSessionId": "session-1"
       }
     }
   }
   ~~~
   Call `let extra = row_extra(summary);` and assert `assert_eq!(extra.record_ids, vec!["rec-100".to_string()]);`.
2. `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`:
   Add unit test `session_row_title_coloured_by_workflow_from_extras`:
   Create runs with `make_run("r1", "Deploy Run", RunStatus::Completed, 1_000)` and `make_run("r2", "Ship Run", RunStatus::Completed, 1_000)`. Set `r1.flow_name = "deploy".to_string();` and `r2.flow_name = "ship".to_string();`.
   Create extras mapping `"r1"` to `RowExtra { record_ids: vec!["rec-1".to_string()], ..RowExtra::default() }` and `"r2"` to `RowExtra { record_ids: vec!["rec-2".to_string()], ..RowExtra::default() }`.
   Create sessions `s1 = make_session("rec-1", "Deploy Turn", false, 1_000)`, `s2 = make_session("rec-2", "Ship Turn", false, 1_000)`, and `s3 = make_session("rec-3", "Unbound Turn", false, 1_000)`.
   Call `state.set_runs(...)`, `state.set_extras(...)`, and `state.set_sessions(...)`. Switch to sessions tab.
   Render at 120x10. Assert the exact `Color` of the title cell:
   - For `s1` (`"deploy"`), the title span style foreground is `theme.accent_verify`.
   - For `s2` (`"ship"`), the title span style foreground is `theme.accent_plan`.
   - For `s3` (unbound), the title span style foreground is `theme.text_primary`.
3. `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`:
   Add unit test `session_row_workflow_conflict_latest_started_wins`:
   Create two runs binding `"rec-shared"`:
   - `r_old` with `started_ms: 1_000`, `flow_name: "deploy"`. Extra has `record_ids: vec!["rec-shared".to_string()]`.
   - `r_new` with `started_ms: 2_000`, `flow_name: "ship"`. Extra has `record_ids: vec!["rec-shared".to_string()]`.
   Create session with `record_id: "rec-shared"`.
   Render row and assert that the title span foreground matches `ship` (`theme.accent_plan`), verifying that the run started latest wins.

Existing fixtures from excerpt:
- `make_run` in `ledger.rs` line 3130:
  ~~~rust
  RunSummary {
      run_id: id.to_string(),
      dir: PathBuf::from(format!("/tmp/runs/{id}")),
      flow_name: format!("flow-{id}"),
      title: title.to_string(),
      status,
      started_ms: updated_ms - 5_000,
      updated_ms,
      finished_ms: matches!(status, RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut).then_some(updated_ms),
      current_node: Some("build_node".to_string()),
      waiting_on: (status == RunStatus::Waiting).then(|| "approve_step".to_string()),
      status_detail: None,
      error: (status == RunStatus::Failed).then(|| "exit code 1".to_string()),
  }
  ~~~
- `make_session` in `ledger.rs` line 3151:
  ~~~rust
  SessionSummary {
      record_id: id.to_string(),
      acp_session_id: format!("acp-{id}"),
      name: format!("name-{id}"),
      title: title.to_string(),
      agent: "grok".to_string(),
      cwd: "/workspace/my-repo".to_string(),
      created_ms: last_used_ms - 10_000,
      last_used_ms,
      closed,
      messages: 12,
      tokens: 12_300,
      cost_usd: Some(0.12),
      stream_path: PathBuf::from(format!("/tmp/sessions/{id}.stream.ndjson")),
  }
  ~~~

Existing tests:
No existing test assertions change. Existing session tests (`y_copies_open_command_on_flows_and_record_id_on_sessions`, `order_cycling_on_flows_and_sessions`, `active_only_toggle_filters_runs_and_sessions`) continue to pass unchanged because unbound turns retain `theme.text_primary`.

Coordinator answers (these override the task text above where they differ):
- Palette. The six colours above are not six in the shipped themes: `accent_user` and `accent_system` are the same blue, `accent_thinking` is the same colour as `gray_dim`, and `accent_verify` is the same colour as `accent_running`. Use this palette instead, in this order: index 0 `theme.path`, 1 `theme.running`, 2 `theme.accent_model`, 3 `theme.accent_plan`, 4 `theme.accent_skill`, 5 `theme.accent_remember`. The hash is unchanged, so `"ship"` (index 4) is `theme.accent_skill` and `"deploy"` (index 5) is `theme.accent_remember`; the tests assert those two colours.
- Existing `RowExtra` literals. Eighteen existing test literals in `ledger.rs` list every field. The coordinator adds `record_ids: Vec::new()` to each during integration; do not edit them. Write every new `RowExtra` literal in your tests with `..RowExtra::default()`.
- Reading the title cell in a test. Find the row whose `row_text` contains the session's title, take the column where the title starts, and compare `buf[(x, y)].fg` with the expected colour.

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
=== FILE: task-scripts/acpx-disclosure-returns/agent-turn-colour.edits.md ===
```markdown
<complete Markdown edit list>
```
