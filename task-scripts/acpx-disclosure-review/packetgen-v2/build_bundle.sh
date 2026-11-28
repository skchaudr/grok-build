#!/bin/sh
# Builds the two generated context files for the preview-table packet-writer run.
# Run from the repository root. Output is committed beside this script.
set -eu
OUT=task-scripts/acpx-disclosure-review/packetgen-v2/_bundle
SRC=crates/codegen/xai-grok-pager/src
VIEWS=$SRC/views
HEAD_SHA=$(git rev-parse --short HEAD)
ITEMS='^\s*(pub(\((crate|super)\))? )?(fn|struct|enum|impl|const|static|mod) |^\s*#\[cfg\(test\)\]'
MENTIONS='Executed path|executed_path_line|format_executed_path| → |wrap_words\(|wrap_display_line\(|preview_continuation_lines|InlinePreviewLine|inline_lines\(|set_inline_preview'

cat > "$OUT/objective.md" <<OBJ
# Objective: the run preview shows executed steps as a table

You are writing the task packet (not the implementation) for the change below. Facts as of $HEAD_SHA on main.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

Your packet covers only the third paragraph: the preview's executed path becomes a table. The rename, the sectioned list and the Agent Turns colours are separate packets, written later. Do not include them.

## The table the operator was shown and did not change

\`\`\`
  #  step            result
  1  cargo_check     ✗ failed
  2  repair_compile  ✓
  3  cargo_check     ✓
\`\`\`

He was also offered a duration or agent column and has not answered.

## What the code shows

- The preview is a list of \`PreviewLine\` values built by \`build_run_preview_lines\` in views/acpx_modal.rs. Its last section is the heading line "Executed path" followed by one Body line from \`executed_path_line\`, which joins every executed attempt as "<glyph> <node_id>" with " → ". On a run with many attempts that single line wraps into several rows of mixed glyphs and names; this is the "scattered dense path".
- The same lines are shown in two places. In a pane at least \`PREVIEW_MIN_WIDTH\` (120) columns wide they render in the side preview (\`LedgerPreviewState::render\`), which wraps each line by character with \`wrap_display_line\` and keeps runs of spaces. In a narrower pane they are handed to the ledger as \`InlinePreviewLine\` values and drawn under the selected row by \`LedgerState::preview_continuation_lines\` in views/acpx_modal/ledger.rs, which wraps each line with \`wrap_words\`. \`wrap_words\` splits on whitespace and rejoins with single spaces, so any column padding inside a preview line is lost in the narrow pane. The operator's pane is the narrow one.
- Each preview line is one unit for the cursor, the visual range and linewise copy (packet 3b's contract, reused by the preview). One table row per line means \`y\` copies one row.
- Each executed attempt is a \`bundle::Step\` in \`run.steps\`, in executed order, with \`node_id\`, \`kind\`, \`started_ms\`, \`finished_ms\`, \`duration_ms()\` and \`agent_name\`. The preview already takes the shown result from \`step_digest::effective_outcome(step)\`. \`bundle::fmt_duration\` formats a duration.
- Two tests in views/acpx_modal.rs assert the arrow-joined text (the lines containing \`"✓ prepare → ✗ cargo_check"\` and \`"✗ check → ✓ check → ✓ ship"\`). Tests near the end of views/acpx_modal/ledger.rs build \`InlinePreviewLine\` values directly, one with the text "✓ plan → ✓ cargo_check".
- views/acpx_modal/ledger.rs has its own \`format_executed_path\`, used by the list rows. It belongs to the sectioned-list packet and is not part of this one.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. One table row per executed attempt, in executed order, one preview line per row, under one heading line. No cap on the number of rows; the preview already scrolls.
2. Columns, left to right: attempt number, step name (\`node_id\`), result (the existing glyph, then the outcome's word when the attempt did not succeed), duration, and the agent name when the step recorded one. Columns are padded to the widest cell by display width.
3. The table must stay aligned in the narrow inline preview as well as the wide side preview. Whatever the worker changes in the ledger to achieve that must leave the wrapping of every non-preview continuation line as it is.
4. A run with no executed steps keeps the existing "No steps executed yet" line.

## Rules for this packet, from the earlier runs

- Every existing test that asserts text this change removes, or that exercises behaviour this change alters, is in your source list, whole, so the worker edits it instead of leaving it to the coordinator.
- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
OBJ

{
  echo "# Repository map (line numbers at HEAD $HEAD_SHA)"
  echo
  echo "File sizes in lines:"
  wc -l "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" "$SRC/acpx/bundle.rs" "$SRC/acpx/step_digest.rs" | sed "s#$SRC/#  #"
  echo
  echo "## views/acpx_modal.rs: every item, tests included (line: text)"
  rg -n "$ITEMS" "$VIEWS/acpx_modal.rs" | sed 's/^/  /'
  echo
  echo "## views/acpx_modal/ledger.rs: every item, tests included (line: text)"
  rg -n "$ITEMS" "$VIEWS/acpx_modal/ledger.rs" | sed 's/^/  /'
  echo
  echo "## acpx/bundle.rs: items up to the tests (line: text)"
  rg -n "$ITEMS" "$SRC/acpx/bundle.rs" | awk '/cfg\(test\)/{exit} {print "  "$0}'
  echo
  echo "## Every line that mentions the executed path, the two wrap helpers or the inline preview (file:line: text)"
  rg -n "$MENTIONS" "$VIEWS/acpx_modal.rs" "$VIEWS/acpx_modal/ledger.rs" | sed "s#$VIEWS/#  views/#" | cut -c1-170
} > "$OUT/repo-map.md"
wc -c "$OUT/objective.md" "$OUT/repo-map.md"
