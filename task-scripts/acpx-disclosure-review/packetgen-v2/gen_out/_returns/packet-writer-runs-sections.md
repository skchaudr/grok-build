=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/runs-sections.packet.md ===
```markdown
SLICE_ID:
runs-sections

SOURCE_RANGES:
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L268-283
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L53-67
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L68-92
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L240-303
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L587-696
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L835-985
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1042-1086
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1639-1781
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1782-2033
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2619-2668
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3030-3059
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3122-3185
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3624-3677

SPEC:
Ownership:
Edit only `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`:
- Structs and Enums: `FlowOrder` (add default order variant for sections), `LedgerState::new` (initialize to new default order).
- List Building: `build_flow_entries`, `build_flow_rows`, `push_visible_flow_item`, `append_continuations`, `continuation_lines_for`.
- Rendering: `render_tab_row`, `build_summary_spans`, `render_flows` (support section run header and unselected continuation styling).
- Tests: update `render_at_120x14_shows_tabs_needs_you_question_rail_and_count` and add new section-order tests beside it.
Do NOT edit:
- `render_flow_row`: keep it intact for `FlowOrder::Grouped` so the existing grouped order continues to draw as it does today without rewriting its rail/inline path layout.
- `views/acpx_modal.rs` or `acpx/bundle.rs`: read-only references; do not rename `LedgerTab::Flows`.
- Preview table or Agent Turns colors: owned by separate downstream packets.

Goal:
On the opening `/acpx` screen, rename the "Flows" tab to "Runs" without counts or noisy section headers, and present runs as a clean, scrollable list where each workflow run occupies its own indented section of up to 8 lines.
Acceptance sentence: In a 66-column terminal, every workflow run renders as an indented section with a 1-line header (status glyph, workflow name, right-aligned state and age) followed by up to 7 indented metadata lines, newest started run first, matching mock.txt.

Behaviour Contract:
1. Tab Header Row (`render_tab_row`):
   - Left tab label: `" Runs "` (no count).
   - Separator: `"│"`.
   - Right tab label: `" Agent Turns {sess_count} "` remains unchanged.
   - The `N needs you` and running counts are removed from the tab row (`build_summary_spans` returns empty spans or is dropped from tab candidates in default view).
2. Order & Grouping (`FlowOrder` & `build_flow_entries`):
   - The default order (`FlowOrder::Sections`) lists every run individually as its own section, newest started run first (`rb.started_ms.cmp(&ra.started_ms).then_with(|| ra.run_id.cmp(&rb.run_id))`).
   - In default order, do not emit section headers (`Waiting for input`, `Running`, `Recent outcomes`), and do not fold repeated finished runs or repeated waiting runs into groups.
   - The existing `FlowOrder::Grouped` remains reachable via sort cycling (`s`) and preserves its folding and headers.
3. Section Header Line:
   - Contains only: status glyph (`run.status.glyph()`), 1 space, workflow name (`run.flow_name`), followed by right-aligned state word (`flow_state_text`) and age (`fmt_age(now_ms.saturating_sub(run.updated_ms))`).
   - No rail marks, step count labels, executed paths, or questions appear on the header line.
   - Selected run header keeps `theme.bg_highlight`.
4. Section Indented Lines (`FlowListRow::Continuation`):
   - Every run displays its indented section lines whether selected or not.
   - Format: 4-space indent (`"    "`), 8-character label column left-aligned (`pad_right(label, 8)`), 1 space, followed by the value. Total prefix before value is 13 characters (`format!("    {:<8} {}", label, value)`).
   - A value exceeding the row width is truncated with `…`; it does not wrap.
   - Unselected continuation rows do NOT receive `theme.bg_highlight`.
   - Up to seven lines in this exact order, omitting any line whose value is absent:
     1. `asks` (unanswered question for waiting run) OR `error` (for failed/cancelled run: error or status detail) OR `answered` (recorded choice).
     2. `title` (only when `run.title != run.flow_name`).
     3. `at` (waiting/current node if present, plus `"{ran} of {total} steps run"` from `RowExtra.rail`; or simply `"{ran} of {total} steps run"` if no node).
     4. `agent` (from `RowExtra.agents`).
     5. `started` (formatted start timestamp, e.g. `Nov 21 22:16 · ran {fmt_duration(dur)}`).
     6. `flow` (file name from `RowExtra.flow_path` via `last_path_component`).
     7. `run` (`run.run_id`).
   - Cut to at most 7 continuation lines per section.
5. Narrow Preview Hook:
   - In panes narrower than 120 columns, if the modal provides inline preview lines for the selected run, append those preview continuation lines directly after the section's lines.
6. Scrolling:
   - Scrolling adjusts `flow_scroll` so the full selected section (`sel_v..sel_end`) remains visible when its height fits `list_height`.

Worked Example (66-column pane, mock.txt):
```text
 Runs │ Agent Turns                                               
✓ land                                                     done 6d
    title    land: slugify
    at       2 of 2 steps run
    started  Nov 21 22:16 · ran 0s
    flow     land.flow.ts
    run      2026-11-22T061652552Z-land-f352a9f0
◐ ship                                                  waiting 6d
    asks     accept
    title    ship: slugify
    at       accept · 4 of 6 steps run
    agent    grok-build
    started  Nov 21 22:15 · ran 1m
    flow     ship.flow.ts
    run      2026-11-22T061534918Z-ship-17ee39a2
✗ ship                                                   failed 6d
    error    Failed in review: Interrupted
    title    ship: slugify
    at       review · 2 of 6 steps run
    agent    grok-build
    started  Nov 21 14:48 · ran 50s
    flow     ship.flow.ts
    run      2026-11-21T224844905Z-ship-aecf1ec5
```

Representation Guidance:
- `FlowOrder`: Add variant `Sections` as default. `FlowOrder::label` returns `"sections"`. `FlowOrder::next` cycles `Sections -> Grouped -> Recent -> Name -> Sections`. In `LedgerState::new`, set `flow_order: FlowOrder::Sections`.
- `build_flow_entries`: When `self.flow_order == FlowOrder::Sections`, push every matching run as `FlowGroupKind::Single` and sort by `rb.started_ms.cmp(&ra.started_ms).then_with(|| ra.run_id.cmp(&rb.run_id))`.
- `build_flow_rows`: When `self.flow_order == FlowOrder::Sections`, iterate entries without section headers or blanks, pushing visual rows and section continuation lines for every run.
- `continuation_lines_for`: Accept a boolean or check order; in `FlowOrder::Sections`, generate the up to 7 metadata continuation lines for any run index. For the selected run in narrow view, append any `inline_preview` lines after them.
- `render_flows`: When rendering `FlowListRow::Run` in `FlowOrder::Sections`, render the section header (glyph + `flow_name` on left, state word + age on right) and apply highlight only if selected. When rendering `FlowListRow::Continuation`, do not apply `bg_highlight` unless the parent run is selected or the continuation style specifies preview selection.

Tests:
1. Update existing test `render_at_120x14_shows_tabs_needs_you_question_rail_and_count`:
   - Replace assertions checking for `"Flows 3"` and `"1 needs you · 1 running"` with `" Runs "`.
   - Check that `row_text(&buf, 0)` contains `"Runs"` and `"Agent Turns"`.
2. Add new unit test `render_section_order_rows_match_acceptance_target`:
   - Construct runs matching the mock runs (waiting `ship`, failed `ship`, completed `land`).
   - Populate `RowExtra` with questions, errors, flow paths, agents, and rail states.
   - Render at 66x14 and assert complete row strings with `row_text(&buf, y)`:
     - `assert_eq!(row_text(&buf, 1), "✓ land                                                     done 6d");`
     - `assert_eq!(row_text(&buf, 2), "    title    land: slugify");`
     - `assert_eq!(row_text(&buf, 3), "    at       2 of 2 steps run");`
     - `assert_eq!(row_text(&buf, 4), "    started  Nov 21 22:16 · ran 0s");`
     - `assert_eq!(row_text(&buf, 5), "    flow     land.flow.ts");`
     - `assert_eq!(row_text(&buf, 6), "    run      2026-11-22T061652552Z-land-f352a9f0");`

Coordinator Follow-ups (do not attach these tests to this slice):
The following tests in `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` rely on the legacy `FlowOrder::Grouped` section headers and will be updated by the coordinator with `state.flow_order = FlowOrder::Grouped;` at their start:
- `grouped_order_and_navigation_skips_headers_and_clamps`
- `stalled_running_run_is_placed_under_finished_with_stalled_at`
- `answered_gate_counts_only_unanswered_and_moves_answered_to_finished`
- `finished_group_folds_expands_navigates_and_keeps_pending_individual`
- `finished_group_tie_breaks_representative_and_order_by_run_id`
- `stalled_running_and_answered_waiting_same_flow_name_stay_individual`
- `unanswered_waiting_run_remains_in_needs_you_and_reverts_when_answer_removed`
- `waiting_groups_fold_ship_and_mixed_talk_expand_navigate_and_survive_refresh`
- `waiting_groups_separate_by_source_root_and_recorded_flow_path`
- `five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes`

RANGE_NOTES:
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L268-283 covers `RunSummary` struct definition and fields used for section metadata.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L53-67 covers `RowExtra` and `RAIL_MARKS_CAP` providing rail, question, flow_path, and agent data.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L68-92 covers `FlowOrder` enum and its `label` / `next` implementations.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L240-303 covers `LedgerState` fields, `Default`, and `LedgerState::new` initialization.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L587-696 covers `build_flow_entries` sorting and grouping logic across flow orders.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L835-985 covers `build_flow_rows` and continuation line dispatch helpers.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1042-1086 covers `continuation_lines_for` which generates continuation lines for runs.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1639-1781 covers `render_tab_row`, `build_summary_spans`, and `build_filter_spans`.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1782-2033 covers `render_flows` loop, scroll clamping, and row style dispatch.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2619-2668 covers `flow_state_text` providing status strings and colors for header lines.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3030-3059 covers formatting helpers `pad_right`, `pad_left`, and `last_path_component`.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3122-3185 covers test fixtures `make_run`, `row_text`, and `all_text`.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3624-3677 covers existing test `render_at_120x14_shows_tabs_needs_you_question_rail_and_count` to be updated.

QUESTIONS:
- In mock.txt line 1, no order indicator `[sections]` appears on the tab row header at 66 columns; confirm whether `order_spans` should be suppressed in `FlowOrder::Sections` or if it was dropped solely due to width budget priority.
- In mock.txt line 1, `Agent Turns` does not show a count (` Runs │ Agent Turns `); confirm whether `sess_count` is dropped from `Agent Turns` or retained when sessions are present.

REMAINING_SLICES:
runs-grouped-tests-fixup: updates existing grouped-order test cases in `views/acpx_modal/ledger.rs` to set `FlowOrder::Grouped`; depends on runs-sections.
runs-preview-table: replaces executed path preview with a long structured execution table in `views/acpx_modal.rs` preview builders and tests; depends on runs-sections.
runs-agent-turns-colors: adds workflow color-coding to agent turns rows in `views/acpx_modal/ledger.rs` `render_session_row`; depends on runs-sections.
```