# Objective: Agent Turns rows are coloured by workflow

You are writing the task packet (not the implementation) for the change below. Facts as of 7249d314 on main; the source is unchanged since 04f8c309.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

Your packet covers only the fourth paragraph. The rename, the sectioned list and the preview table are separate packets. Do not include them.

## What the code and the data show

- The Agent Turns tab lists one row per saved agent session record (`SessionSummary`, from `~/.acpx/sessions/<record id>.json`). `LedgerState::render_session_row` in views/acpx_modal/ledger.rs draws a row through `SessionColumns::build_spans`.
- A `SessionSummary` holds no workflow name and no run id. Nothing in the ledger connects a turn to a run today.
- The connection exists on disk. A run's `projections/live.json` (and `projections/run.json`) has an object `sessionBindings`; each binding has `bundleId`, `agentName`, `acpxRecordId` and `acpSessionId`. `acpxRecordId` is the same string as the record's `acpx_record_id`, which `parse_session_file` reads into `SessionSummary::record_id`. Checked on one machine on 2026-11-28: 30 bindings across 17 runs, and every one of the 30 names an existing record.
- acpx/bundle.rs reads `sessionBindings` only in `extract_agent_map`, and only `bundleId` and `agentName`. It does not read `acpxRecordId`. `SessionRef` has no record id.
- Per-run facts reach the ledger through `RowExtra`: `row_extra` in views/acpx_modal.rs loads the run with `bundle::load_run` for the newest `EXTRAS_LIMIT` (80) runs, cached by `updated_ms`, and `load_extras` hands the map to `LedgerState::set_extras`. The ledger does no I/O. A run's workflow name is `RunSummary::flow_name`.
- A turn from a one-shot worker, or from a run older than the newest 80, has no binding the ledger can see.
- A session row already uses colour for state: the glyph is `theme.accent_running` when the record is open and `theme.gray_dim` when closed, and the selected row is bold on `theme.bg_highlight`.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. A turn's workflow is the `flow_name` of the run whose bindings name the turn's record id. When two runs name the same record, the run started latest wins.
2. The colour is a function of the workflow name alone, so the same workflow has the same colour on every row and on every launch. It is picked from a fixed palette of existing `Theme` colours by a hash of the name's bytes written out in the packet (no randomly seeded hasher). The palette has at least six colours and contains none of the colours the row uses for state (`accent_running`, `gray_dim`, `accent_error`, `accent_success`, `warning`).
3. The colour is applied to the row's title cell. The glyph, the other cells, the bold and the highlight background of the selected row stay as they are.
4. A turn with no known workflow is drawn exactly as today.
5. `RowExtra` gains one field, added at the end, carrying the run's record ids. Another packet written against the same base also adds to `RowExtra`; keep the edit to that struct and to the `RowExtra { .. }` literal in `row_extra` to the one added line each.

## Rules for this packet, from the earlier runs

- Every existing test that asserts text or style this change alters, or that builds a struct literal this change adds a field to without `..Default::default()`, is in your source list, whole, so the worker edits it instead of leaving it to the coordinator.
- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
- The new tests assert the complete expected value (the exact `Color` of a named cell), not that some colour is present.
- A fixture detail the worker needs and the excerpts show (how a test writes `live.json`, how a `SessionSummary` is built) is quoted in the task text.
