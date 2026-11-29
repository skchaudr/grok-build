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

## Agent Turns colour and Runs list (2026-11-28, 11:41 to 12:05 PST)

Sab's go for the remaining parts: "Why not/" then "Continue". A section is taken to be one run (the coordinator's reading of "all the metadata for that workflow run").

### Writer calls (`gemini-3.8-flash`, `thought_level=high`, zero tool calls each)

| Call | Sent | Result | Time | Tokens in / out | Lines |
|---|---|---|---|---|---|
| Agent Turns, attempt 1 | 11:47:32 | timed out at 360 s, still reasoning | 360 s | not recorded | 0 |
| Agent Turns, attempt 2 (720 s timeout) | 11:53 | pass | 272.1 s | see `gen_out/_returns` | 251 |
| Runs list, told to split | 11:47:32 | pass | 299.1 s | 54,501 / 40,079 | 152 |
| Runs list, whole change | 11:52 | pass | 338.9 s | 54,536 / 41,304 | 172 |

### The size limit was a guess

The first Runs objective said a worker returns at most about 1,500 lines. That was not checked. The 18 recorded Neon runs all passed; the largest returned 4,974, 3,095, 2,808 and 2,337 lines (553 s, 494 s, 389 s, 340 s), and the two largest edit `ledger.rs`. Nothing in the record limits a return's size. The 360 s is the `--timeout` value the coordinator passed, not a property of the runner or the model; at about 6 to 9 lines a second a larger return needs a larger value, and the three largest past runs were sent with one. The objective was corrected and the writer resent. Both returns are kept: `runs-sections.split.packet.md` and `runs-sections.whole.packet.md`.

### Review: Runs list

Both packets describe the whole change; they differ in where the section header is drawn (split: in `render_flows`, leaving `render_flow_row` alone; whole: a branch in `render_flow_row`).

- Both add `FlowOrder::Sections` as the default and keep the grouped order under the sort key.
- Whole names the source of each value and the stalled glyph, attaches `flow_question_lines`, and lists four new tests. Split lists one new test, with exact `assert_eq!` rows.
- Their follow-up lists of existing tests differ (ten and nine names, seven shared). Neither is verified; the failing set is known only after a test run. Neither mentions tests in `views/acpx_modal.rs`.
- Both removed the "needs you" summary in every order while attaching only one of the five tests that assert it.
- Both took the `started` date from the mock as a literal; nothing in the ledger formats a local time, and a literal date fails in another time zone.
- Both asked about the mock's first row, which left out the Agent Turns count and the order label by mistake.

`runs-sections.answers.md` settles these: the label and the count stay, the summary leaves the tab row only in the new order, a `fmt_started` helper, exact rows in the first test, and existing tests left to the coordinator.

### Review: Agent Turns colour

- The hash, its worked example (`ship` 4, `deploy` 5), the helper names in `bundle.rs` and the join through `RowExtra` check out.
- The palette does not: in the shipped themes `accent_user` equals `accent_system`, `accent_thinking` equals `gray_dim`, and `accent_verify` equals `accent_running`. The writer saw the `Theme` struct, not its values. This is the gap a read allowance would have closed.
- Its question is answered by a count: 18 existing `RowExtra` literals in `ledger.rs` tests list every field.

`agent-turn-colour.answers.md` replaces the palette (`path`, `running`, `accent_model`, `accent_plan`, `accent_skill`, `accent_remember`), leaves the 18 literals to the coordinator, and says how a test reads the title cell.

### Implementer prompts (dry-rendered, not sent)

`packet-tasks.py` renders a packet unchanged, with `PACKET` naming it and `ANSWERS` naming the answers file. Dry renders are in `impl_dry/`.

## Neon implementer calls and integration (2026-11-28, 12:25 to 12:50 PST)

Sab's go: "Yes with your four answered" (preview table), then "Yes" to sending the other two.

| Edit list | Time | Tokens in / out | Lines | Edits | OLD matches |
|---|---|---|---|---|---|
| `preview-step-table` | 205.6 s | 27,827 / see usage.json | 1,750 | 7 | 7 of 7 once |
| `agent-turn-colour` | 127.9 s | 26,896 / 17,586 | 674 | 7 | 7 of 7 once |
| `runs-sections` (whole packet, 900 s timeout) | 310.0 s | 37,828 / 46,969 | 2,553 | 10 | 10 of 10 once |

Zero tool calls in each. The 24 OLD blocks do not overlap across the three lists; `apply_edits.py` applied them in one pass.

Coordinator changes after applying:

- Three compile errors in Neon's new tests, one character each: a key passed by value (`runs-sections`), and `&&str == &str` twice (`preview-step-table`).
- `record_ids: Vec::new()` added to 26 existing `RowExtra` literals that list every field.
- Grouped order selected in 22 existing tests (20 in `ledger.rs`, 2 in `acpx_modal.rs`). The two packets' lists named ten and nine. Two tests build a second state; the sort-key test gained one press and a check of the new order; one modal test needed Home after the sort key.

Test runs (`cargo test --release -p xai-grok-pager acpx`, logs `test-cycle-1..5.log`): compile errors; 238 pass 22 fail; 255 pass 5 fail; 259 pass 1 fail; 260 pass. Every new test Neon wrote passed from the first run that compiled.

Source commit `ef18bbdf`. Install log: `install.log`.

A watcher that matched `error: ` fired early on the Runs-list call, because the streamed code contained that text. The call was not touched. Watch the process or the `^  PASS|FAIL` line only.

## Installed and checked on the real screen (2026-11-28, 12:50 to 13:00 PST)

`scripts/install-fork.sh` at `ef18bbdf`, checksums match on both Macs (`install.log`). `/acpx` in a fresh `grok-fork` process on the Mini, 80 columns:

- Runs: tab reads `Runs`, `[sections]`, one section per run with indented fields, preview table under the selected section.
- Agent Turns: `ship` turns blue, `fix` turns gold, `live` turn orange (read from an HTML capture). Most of the 30 turns are `ship`.
- Defect: the list opened at 25 of 75. At one second it held 28 runs with the cursor on the newest; mirrored runs then loaded above it and the cursor stayed on its run.

Fix `e64e25ca` (coordinator, not from a packet): in the sections order a cursor resting on the newest run follows the newest run in `set_runs`; a moved cursor stays. One new test; 261 pass (`test-cycle-6.log`). Reinstalled (`install-2.log`); a fresh process opens at 1 of 75 (`screen-runs-80col.txt`).

Seen on that screen and not changed: the footer still offers `Space group` in the sections order, where nothing folds; a selected run with a long result fills the pane with its preview, so one run is visible.

## Smoke test: the writer's model with read access (2026-11-29, 04:18 to 04:21 PST)

Sab: "Can we do a quick smoke test doing this?" One call, `smoke-tools/run.sh`: the runner's own `acpx` command with `--cwd` set to the repository, `--approve-reads --non-interactive-permissions deny` in place of `--deny-all --no-fs`, `--no-terminal` kept. `gemini-3.8-flash`, `thought_level=high`. Prompt (`smoke-tools/prompt.md`): where two theme colours are assigned in two themes, with path, line and RGB value.

| | |
|---|---|
| Time | 132 s, `end_turn`, exit 0 |
| Tokens | 71,237 in / 12,137 out / 8,607 thought; 520,452 cached read |
| Tool calls | 18: 8 `run_command` (`git ls-files`, `git grep`), 7 `read_file`, 3 `update_steps`; all completed |
| Answer | 7 of 7 cited lines match the source (`smoke-tools/answer.md`) |

- `--sandbox` did not stop it reading the repository.
- `thought_level` is set the same way as in the runner (`exec --config-option thought_level=high`); the config update confirms `high`.
- No permission request and no `fs/` or `terminal/` request reached `acpx`. `agy` ran its shell commands and file reads itself. So `--approve-reads`, `--no-terminal` and the deny policy had nothing to decide, and `acpx` is not what keeps such a call read-only.
- Not tested: whether `--sandbox` stops a write. The working tree was unchanged after the call.
