# Packet writer, second use: the preview step table

Task: in the /acpx opening preview, the "Executed path" line becomes a table of executed attempts. Source: Sab's four-paragraph ask of 2026-11-28 (quoted in `_bundle/objective.md`); this packet covers the third paragraph only. Base `04f8c309`.

## Prep

- Sab's request 11:11. Bundle build started 11:14:23. Writer call sent 11:15:24.
- Bundle: objective (Sab's words, the table he was shown, six code facts, four coordinator picks, two rules from the first pilot), a generated map of every item in `acpx_modal.rs` and `ledger.rs` with tests, every line that mentions the path, the wrap helpers or the inline preview, 13 source ranges, two landed packets as examples. 18 excerpts, 79.9 KB.
- The code fact that mattered: the narrow pane draws preview lines through `wrap_words`, which collapses runs of spaces, so a padded table would lose its columns there. It is stated in the objective.

## Writer result

`gemini-3.8-flash`, `thought_level=high`, zero tool calls, PASS.

| | |
|---|---|
| Total / first code | 228.0 s / 212.9 s |
| Input / output / thought tokens | 40,167 / 48,655 / 45,031 |
| Returned | 130 lines, 11,669 bytes |
| Account quota change during the call | 1.22% weekly, 1.89% of 5 hours. Not the writer's cost: Sab was using Antigravity on another laptop at the same time, and the runner reads the account's quota before and after |

The returned packet is `preview-step-table.packet.md`, unedited. `preview-step-table-tasks.py` renders it through the existing helper: 13 excerpts, 45.3 KB (dry run, nothing sent).

## Review of the returned packet

Holds:
- All 13 ranges sit on item boundaries from the map.
- The outcome words and glyphs match `bundle.rs` (`✗ failed`, `✗ timed_out`, `⊘ cancelled`, `? unknown`).
- Both tests that assert the arrow-joined path are attached whole, with the fixture helper; so is the ledger's inline-preview test.
- The narrow-pane fix is named: `preview_continuation_lines` calls `wrap_display_line` in place of `wrap_words`.
- It asked one question under QUESTIONS (a column header row) and wrote no "X or Y" in the behaviour contract.

Gaps:
1. Swapping the wrap for every preview line makes questions and diagnostics break mid-word in the narrow pane. The attached inline-preview test asserts `kappa` on a wrapped 71-character line and may fail.
2. The two updated tests are specified as separate `contains` checks (a step name, a glyph), which pass without a table.
3. The new test wants a step with an agent; how `steps.json` records one (`agent.agentName`) is in no attached range.
4. A row wider than the pane is not covered.

`coordinator-answers.md` holds four lines that answer the writer's question and close gaps 1 to 3. With `ANSWERS=1` the tasks file appends them after the writer's text: 46.3 KB.

## Implementer result

Sab, 11:38: "Yes with your four answered". Sent 11:38:25 with `ANSWERS=1` (46.3 KB, 13 excerpts). `gemini-4-neon`, `thought_level=medium`, zero tool calls, PASS.

| | |
|---|---|
| Total / first code | 205.6 s / 97.9 s |
| Input / output / thought tokens | 27,827 / 32,729 / 14,037 |
| Returned | 1,750 lines, 65,698 bytes, 7 edits, no coordinator follow-ups |

- `check_edits.py` on the working tree (no source change since base `04f8c309`): 7 of 7 OLD blocks match exactly once.
- Read, not compiled: the builder pads each column to its widest cell, header included; the header row is Muted; the agent column appears only when a step recorded an agent; trailing spaces are trimmed.
- Answer 2 is followed: the narrow pane uses `wrap_display_line` only for a line containing two spaces, and the `kappa` assertion is kept.
- Answer 4 is followed: both updated tests assert whole rows (`"2  cargo_check  ✗ failed  3m59s"`).
- No `unwrap`, `expect`, `unsafe` or `panic!` in the non-test edits.

## Not run

No build or test. The edit list is not applied.
