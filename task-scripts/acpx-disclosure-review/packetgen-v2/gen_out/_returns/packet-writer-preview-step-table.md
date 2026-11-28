=== FILE: task-scripts/acpx-disclosure-review/packetgen-v2/preview-step-table.packet.md ===
```markdown
SLICE_ID:
preview-step-table

SOURCE_RANGES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1246-1271
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1632-1655
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1672-1883
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L2166-2181
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L2913-3072
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L3206-3399
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L44-52
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L986-1023
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L4718-4814
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L30-135
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L161-187
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L590-616
grok:crates/codegen/xai-grok-pager/src/acpx/step_digest.rs#L170-181

SPEC:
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

RANGE_NOTES:
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1246-1271: covers PreviewLineKind, PreviewLine struct, and PreviewLine::new for building table lines.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1632-1655: covers wrap_display_line to make it pub(super) for space-preserving wrapping in ledger.rs.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L1672-1883: covers build_run_preview_lines where the "Executed path" section is constructed.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L2166-2181: covers executed_path_line to replace it with the executed step table line builder.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L2913-3072: covers write_custom_run helper and existing test failed_cargo_check_preview_copies_exact_multiline_diagnostic_wide_and_narrow which asserts the old arrow path.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal.rs#L3206-3399: covers running_finished_group_cancelled_retries_and_missing_evidence_summaries test asserting the old arrow path.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L44-52: covers InlinePreviewLine struct definition.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L986-1023: covers preview_continuation_lines to replace wrap_words with space-preserving wrapping.
grok:crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs#L4718-4814: covers inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls test for inline preview wrapping and cursor rendering.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L30-135: covers Outcome, NodeState, NodeState::glyph, and Outcome::from_str_tolerant.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L161-187: covers Step struct and Step::duration_ms.
grok:crates/codegen/xai-grok-pager/src/acpx/bundle.rs#L590-616: covers fmt_duration helper for formatting step durations.
grok:crates/codegen/xai-grok-pager/src/acpx/step_digest.rs#L170-181: covers effective_outcome helper to determine step success/failure.

QUESTIONS:
- Confirm whether a column header line (e.g. `#  step  result  duration  agent`) should precede the attempt rows under "Executed path", or whether attempt rows begin immediately under "Executed path" as specified in Decision 1 ("One table row per executed attempt, in executed order, one preview line per row, under one heading line").
```
