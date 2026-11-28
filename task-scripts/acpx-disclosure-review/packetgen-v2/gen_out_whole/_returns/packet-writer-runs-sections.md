=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/runs-sections.packet.md ===
```markdown
SLICE_ID:
runs-sections

SOURCE_RANGES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L18-67
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L68-92
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L115-139
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L147-239
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L240-303
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L434-462
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L587-696
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L697-776
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L835-985
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1042-1086
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1202-1257
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1547-1584
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1639-1781
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1782-2033
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2064-2119
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2120-2459
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2575-2668
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3030-3121
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3126-3185
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3624-3677
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L268-283

SPEC:
Ownership:
- File: `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`.
- The worker owns and may edit:
  - `FlowOrder` enum and its `impl FlowOrder` (`label`, `next`)
  - `LedgerState` initialization in `new()`
  - `FlowListRow` and `ContinuationStyle` variants if needed
  - `build_flow_entries`, `build_flow_rows`, `continuation_lines_for`
  - `render_tab_row`, `build_summary_spans`
  - `render_flows`, `render_flow_row`
  - Existing test `render_at_120x14_shows_tabs_needs_you_question_rail_and_count` and new test additions in `mod tests`.
- Do not edit `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` (`LedgerTab::Flows` variant name is kept; preview and inspector dispatch stay intact).
- Do not edit `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` (`RunSummary` is read-only).
- Do not edit session rendering or session selection logic (`render_sessions`, `SessionColumns`, etc.).
- Do not edit tests that fail only because the default order changed; list them in the coordinator follow-ups.

Goal:
In the operator's terms (2026-11-28):
"Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details. The key point is providing nested infomation, indented, you know... Right now Flows 75, 10 needs you, the section counts, the step rails, and the preview all ask for attention at once. The 75 runs can stay available as history. The opening screen doesn't need to announce the size of the archive."
Acceptance sentence:
`mock.txt` is the list as it must read in his 66-column pane, generated from real runs. Every run is a section: one header line, then up to seven indented `label value` lines. The run started most recently is first.

Behaviour contract:
1. Tab row:
   - The opening tab label reads `" Runs "` (length 6), with no run count (replaces `" Flows {flow_count} "`).
   - The tab separator is `"│"`.
   - The Agent Turns label text is unchanged (`" Agent Turns {sess_count} "`).
   - The summary counts (`"N needs you"` and `"N running"`) leave the tab row completely (`build_summary_spans` returns an empty `Vec`).
2. Order:
   - The new default order is `FlowOrder::Sections`. It orders every matching run newest started first:
     `b.started_ms.cmp(&a.started_ms).then_with(|| b.updated_ms.cmp(&a.updated_ms)).then_with(|| a.run_id.cmp(&b.run_id))`.
   - In `FlowOrder::Sections`, there are no `Waiting for input`, `Running`, or `Recent outcomes` section header rows (`FlowListRow::Header`), no blank spacer rows, and no folding of repeated runs into groups (`FlowGroupKind::Single` for all matching runs).
   - The existing grouped order (`FlowOrder::Grouped`) remains reachable via the sort key (`s`) and preserves its headers, folding, and single-line layout.
3. Section header line (one line per run):
   - Left: status glyph (`run.status.glyph()`, or `"⊘"` if stalled), followed by a single space, then `run.flow_name`.
   - Right: state text (e.g. `"done"`, `"waiting"`, `"failed"`, `"running"`) and age (`fmt_age(now_ms.saturating_sub(run.updated_ms))`), separated by one space, right-aligned to the width of the row.
   - No rail marks, executed count, inline executed path, or question appears on the section header line.
4. Indented lines (up to seven lines per section):
   - Emitted in this strict order:
     1. `asks` (question of an unanswered waiting run from `extra.question` or `run.waiting_on`), or `error` (for a failed or cancelled run: `run.error` or `run.status_detail`), or `answered` (the recorded choice from `self.answered` / `answered_choice`);
     2. `title` (emitted only when `run.title != run.flow_name`);
     3. `at` (waiting or current node from `run.waiting_on` or `run.current_node`, followed by ` · ` and `{ran} of {total} steps run` computed from `extra.rail`, or just `{ran} of {total} steps run` if no node is known);
     4. `agent` (from `extra.agents`, when non-empty);
     5. `started` (formatted start date/time and duration: `{start_time} · ran {fmt_duration(dur_ms)}`, e.g. `Nov 21 22:15 · ran 1m`);
     6. `flow` (file name of `extra.flow_path`, via `last_path_component` or `Path::file_name`);
     7. `run` (the full `run.run_id`).
   - Each indented line is omitted when its value is absent.
   - Indented lines are cut to at most seven lines per run.
   - Column layout: exactly four spaces indent (`    `), followed by an 8-character-wide label column (`pad_right(label, 8)`), then one space, then the value. (Value column starts at index 13, matching mock.txt).
   - Values exceeding available line width (`row.width.saturating_sub(13)`) are cut with `'…'` (`\u{2026}`); values never wrap.
5. Selection and narrow inline preview:
   - Every run displays its indented section lines, whether selected or not.
   - The selected run's header line retains today's selection highlight (`theme.bg_highlight`).
   - In a pane narrower than 120 columns (`self.last_render_width < 120`), if `self.inline_preview` is present for the selected run, its preview continuation lines follow directly after the section's indented lines.
6. Scrolling:
   - Selection scrolling keeps the entire selected section in view when the section height (header + indented lines) fits within `list_height`.

Worked example in a 66-column pane (waiting, failed, done):
```
 Runs │ Agent Turns                                               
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
✓ land                                                     done 6d
    title    land: slugify
    at       2 of 2 steps run
    started  Nov 21 22:16 · ran 0s
    flow     land.flow.ts
    run      2026-11-22T061652552Z-land-f352a9f0
```

Representation guidance:
- `FlowOrder`: add variant `Sections`. Order variants: `Sections`, `Grouped`, `Recent`, `Name`.
  - `label(self) -> &'static str`: `Sections => "sections"`, `Grouped => "grouped"`, `Recent => "recent"`, `Name => "name"`.
  - `next(self) -> Self`: `Sections => Grouped`, `Grouped => Recent`, `Recent => Name`, `Name => Sections`.
- `LedgerState::new`: set `flow_order: FlowOrder::Sections`.
- `build_flow_entries`: if `self.flow_order == FlowOrder::Sections`, do not build `waiting_grouped` or `finished_grouped` entries. Every matching run is pushed as `FlowGroupKind::Single`. Sort entries by:
  `self.runs[b.rep_idx].started_ms.cmp(&self.runs[a.rep_idx].started_ms).then_with(|| self.runs[b.rep_idx].updated_ms.cmp(&self.runs[a.rep_idx].updated_ms)).then_with(|| self.runs[a.rep_idx].run_id.cmp(&self.runs[b.rep_idx].run_id))`.
- `build_flow_rows`: in `FlowOrder::Sections`, iterate over all visible items, push each `FlowListRow::Run`, and append its section continuation lines. Do not emit `FlowListRow::Header` or `FlowListRow::Blank`.
- `continuation_lines_for`: for `FlowOrder::Sections`, return the up to 7 indented lines for any run index (selected or unselected). For the selected run in a narrow pane (`last_render_width < 120`), append `preview_continuation_lines` after the section lines. For `FlowOrder::Grouped`, keep existing selected-only continuation behaviour.
- `render_flow_row`: branch on `self.flow_order`. If `FlowOrder::Sections`, draw the simplified header line (status glyph + `flow_name` on left, state word + age right-aligned). If `FlowOrder::Grouped`, retain the full row format with rail marks and executed count.
- `render_tab_row`: change `left_flows` from `format!(" Flows {flow_count} ")` to `" Runs "`. `build_summary_spans` returns `Vec::new()`.

Tests:
- Modify `render_at_120x14_shows_tabs_needs_you_question_rail_and_count`:
  Set `state.flow_order = FlowOrder::Grouped;` at the beginning of the test so it continues to verify grouped order headers, question, and rail. In line 3664, change `assert!(r0.contains("Flows 3"))` to `assert!(r0.contains("Runs"))`, and remove `assert!(r0.contains("1 needs you · 1 running"))` since summary counts are removed from the tab row.
- Add new tests in `mod tests`:
  1. `runs_sections_renders_mock_layout_at_66_columns`: construct runs and extras matching `mock.txt`, call `render(&mut buf, Rect::new(0, 0, 66, 30), &theme, now_ms)`, and assert complete lines with `row_text(&buf, y)` for row 0 (`" Runs │ Agent Turns "`), section headers (`"✓ land"`, `"◐ ship"`, `"✗ ship"`), and indented lines (`title`, `at`, `started`, `flow`, `run`, `asks`, `error`).
  2. `runs_sections_omits_title_when_matching_flow_name_and_omits_empty_fields`: verify that when `run.title == run.flow_name`, no `title` indented line is rendered, and runs with missing `agent` or `error` omit those rows without gaps.
  3. `runs_sections_truncates_long_value_with_ellipsis`: verify that an error or question exceeding line width ends with `…` and does not wrap into additional lines.
  4. `runs_sections_sort_key_toggles_to_grouped_order`: verify that pressing `s` transitions `flow_order` from `Sections` to `Grouped`, revealing `Waiting for input` and `Recent outcomes` headers.

Coordinator follow-ups:
The following existing tests fail only because the default order changed to `Sections`. The coordinator fixes each by adding one line at the start of the test selecting the grouped order (`state.flow_order = FlowOrder::Grouped;` or pressing `s`):
- `grouped_order_and_navigation_skips_headers_and_clamps`
- `stalled_running_run_is_placed_under_finished_with_stalled_at`
- `order_cycling_on_flows_and_sessions`
- `finished_group_folds_expands_navigates_and_keeps_pending_individual`
- `stalled_running_and_answered_waiting_same_flow_name_stay_individual`
- `waiting_groups_fold_ship_and_mixed_talk_expand_navigate_and_survive_refresh`
- `waiting_groups_separate_by_source_root_and_recorded_flow_path`
- `five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes`
- `inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls`

RANGE_NOTES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L18-67 covers LedgerTab, RowExtra, and RAIL_MARKS_CAP data structs used by run rendering.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L68-92 covers FlowOrder enum and impl to add Sections variant, label, and next order cycling.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L115-139 covers SectionKind enum and colors used by grouped order headers.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L147-239 covers FlowSelection, FlowGroupKind, VisibleFlowItem, ContinuationStyle, and FlowListRow definitions.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L240-303 covers LedgerState struct and new() to initialize flow_order to FlowOrder::Sections.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L434-462 covers LedgerState::shortcuts displaying active keyboard shortcuts.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L587-696 covers build_flow_entries to sort newest started first and bypass group folding in Sections order.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L697-776 covers expand_entry, visible_flow_items, and has_any_flow_group.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L835-985 covers build_flow_rows and push_visible_flow_item to emit section continuation lines for every run in Sections order.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1042-1086 covers continuation_lines_for to produce up to 7 indented section metadata lines.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1202-1257 covers move_selection run-to-run navigation across visible items.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1547-1584 covers LedgerState::render layout dispatch.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1639-1781 covers render_tab_row, build_summary_spans, and build_filter_spans to update Runs label and remove tab counts.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L1782-2033 covers render_flows and render_section_header handling continuation styling and scroll clamping.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2064-2119 covers flow_row_base_flex_budget and can_show_inline_path helpers.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2120-2459 covers render_flow_row to draw the single-line header row under Sections order while preserving grouped format.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L2575-2668 covers flow_question_lines and flow_state_text extracting question, choice, error, and status.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3030-3121 covers pad_right, last_path_component, and executed path formatting helpers.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3126-3185 covers test fixture helpers make_run, row_text, and all_text.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L3624-3677 covers test render_at_120x14_shows_tabs_needs_you_question_rail_and_count.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L268-283 covers RunSummary struct definition and field access.

QUESTIONS:
1. In mock.txt row 0, no `[sections]` or `[grouped]` order badge appears at width 66. Should `[sections]` be rendered on the right when pane width permits, or should the order badge be omitted entirely while on the default `Sections` order?
2. Decision 1 specifies "The Agent Turns label is unchanged", but mock.txt shows ` Runs │ Agent Turns ` without a count. If `sessions` is non-empty, does Agent Turns keep its count ` Agent Turns {sess_count} `, or should the count be omitted on both tabs?

REMAINING_SLICES:
none
```
