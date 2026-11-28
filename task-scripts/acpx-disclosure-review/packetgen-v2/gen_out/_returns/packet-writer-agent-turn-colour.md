=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/agent-turn-colour.packet.md ===
```markdown
SLICE_ID:
agent-turn-colour

SOURCE_RANGES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L55-67
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2669-2977
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3126-3185
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L4267-4297
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1007-1036
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L3684-3774
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L627-667
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L1211-1230
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L1348-1356
grok:crates/codegen/xai-grok-pager-render/src/theme/tokyonight.rs#L46-145

SPEC:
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

RANGE_NOTES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L55-67: `RowExtra` struct definition and doc comment; worker adds `pub record_ids: Vec<String>` as the final field.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2669-2977: `render_sessions`, `render_session_header`, `render_session_row`, `SessionColumns`, and `build_spans`; worker adds `workflow_color` and `workflow_for_session`, calls them in `render_session_row`, and threads `title_color` into `build_spans`.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3126-3185: Test helpers `key`, `make_run`, `make_session`, `row_text`, and `all_text`; read-only helpers used by new ledger tests.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L4267-4297: Test `y_copies_open_command_on_flows_and_record_id_on_sessions`; anchor for inserting new session row color and conflict resolution tests.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1007-1036: `row_extra` function; worker adds the single line `record_ids: bundle::session_record_ids(&summary.dir),` to the `RowExtra` struct literal.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L3684-3774: `row_extra` tests; anchor for inserting `row_extra_reads_session_record_ids_from_live_projections`.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L627-667: Read-only JSON helpers `read_json_file` and `str_field` used by `session_record_ids`.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L1211-1230: `extract_agent_map`; read-only reference showing how `sessionBindings` is inspected from projections.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L1348-1356: `pub fn flow_path`; anchor for inserting `pub fn session_record_ids(run_dir: &Path) -> Vec<String>`.
grok:crates/codegen/xai-grok-pager-render/src/theme/tokyonight.rs#L46-145: `Theme` struct definition; read-only reference showing the six existing palette color fields.

QUESTIONS:
1. Do any existing tests in `ledger.rs` (between lines 3186 and 4469, e.g. `probe_title_state_age_render_at_live_width` or `set_extras_before_set_runs_matches_reverse_and_latest_started_wins`) construct `RowExtra` struct literals without `..Default::default()` or `..RowExtra::default()`? If so, does the coordinator prefer updating them with `record_ids: Vec::new()` during integration, or should those test ranges be attached to this slice?
```