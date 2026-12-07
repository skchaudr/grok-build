# Batch 1: pane and owner data, safe `r`, hint bars, panel on the viewed session

Rough overview, 2026-12-07, Claude Opus 5.5. Items are from `TODO-control-and-presentation-2026-12-06.md`; their wording and "Done when" lines are there. Paths under `crates/codegen/`. Line numbers are from main `adf7ee2c`; re-check before editing.

Batch 1 changes nothing that drives an agent. It lays the data and the shared control module, fixes the one harmful key, and fixes what is on screen today.

## W1: data and control module (`xai-grok-traces`)

Items: A2, A3, A5, plus the control module batch 2 wires up.

- **A2 Pane.** `hook.rs` reads the hook process's environment, which the harness passes down: `REX_SERVER`, `REX_SESSION`, `REX_BLOCK`; Herdr's pane variables (check their names in herdr itself); `TMUX`, `TMUX_PANE`. Stored on the receipt beside `harness_chain` (`receipts.rs:102`), folded onto `trace_sessions` like `via` (`receipts.rs:139-143`: never clobbers with nothing). New `SessionRow` field, e.g. `pane: Option<Pane>`.
- **A3 Launch origin.** `via_of` (`live.rs:250`) learns `grok-fork` (and `grok-fork-prime`) and `rex`. Unit test with this session's chain `claude>node>grok-fork>zsh>login>rex`. Decide the label when the chain has both: the nearest wins today, so this one reads `grok-fork`.
- **A5 acpx owner.** Read `~/.acpx/sessions/*.json` (`schema: acpx.session.v1`), match `acp_session_id` to the row's `native_id`, and keep `name`, `agent_command`, `cwd` and `closed`. Read at scan time, not per frame.
- **Schema.** `SCHEMA_VERSION` 10 → 11 (`index.rs:34`). The remote query in `remote.rs` gains the new columns. sab-air needs the new `grok-traces` before its rows carry them; a newer index on one machine is never touched by an older binary (`index.rs:735`).
- **`SessionRow` literals.** W1 owns the new field and fixes every place that writes the struct out in full, including the pager (`views/traces_modal.rs`, `traces_follow.rs`, `traces_modal/*.rs`, `side_panel/{mod,recent}.rs`, `app/dispatch/standalone_traces.rs`) and the crate's tests. Nothing else in those files.
- **Control module** (`xai_grok_traces::control`, new). One place that turns a row into what can be done to it:
  - `owner_of(&SessionRow) -> Owner`, where `Owner` is `Acpx { name, agent_command, cwd }`, `Pane(Rex | Herdr | Tmux)` or `ReadOnly { why }`. acpx wins over a pane.
  - `jump`, `stop` and `steer(text)` return the argv to run, so they are unit-tested without running anything; a thin `run` executes it. For a row on another machine they return the ssh form or `ReadOnly` (decide in the gate 2 question below).
  - acpx by its raw command: `acpx --agent <agent_command> --cwd <cwd> -s <name> cancel | prompt --no-wait <text>`. Rex: `rex [-S server] block focus <block>`, `rex [-S server] send -b <block> <text>`, Esc as the stop key. tmux: `select-pane`/`switch-client`, `send-keys`.
  - Nothing is run against a real session in batch 1.
- **Checks:** `cargo test -p xai-grok-traces`, `cargo check -p xai-grok-pager`.

## W2: board and follow deck

Items: A1, B1, B2, B3, B4. Files: `xai-grok-pager/src/views/traces_modal/board.rs`, `deck.rs`, `views/shortcuts_bar.rs`, and `resume`/`copy_resume` in `views/traces_modal.rs` (`:1975-2010`) only.

- **A1.** `r` on a row whose status is Active does not resume. Until batch 2 brings the jump key, it shows a status line naming where the session runs (its `via`/pane when W1's field lands, else "running; resuming would start a second writer"). `y` (copy the resume command) is unchanged. Test: `r` and `r r` on an Active row never give `TracesResume`.
- **B1, B2. Hint bars.** At 80 columns a bar never ends mid-hint. Either `ShortcutsBar` drops whole hints from the end when they do not fit, or each screen lists hints by priority (`Esc back` first on the deck). Prefer the `ShortcutsBar` fix: every screen gets it.
- **B3. `?` help.** `?` on the board and the deck draws every key of that screen, from the same list the bar uses, so they cannot drift. Esc or `?` closes it. The grok view's `?` is checked at the gate and goes to batch 3 if missing.
- **B4. Header title.** `render_header` (`deck.rs:259`) gives the title its room first; the right side drops `N other live`, then the project, then the model.
- New `Action`s and router entries for the whole effort go through W2 (batch 2 adds jump/stop/steer).
- **Checks:** `cargo test -p xai-grok-pager -- traces_modal shortcuts`; snapshot tests at 80 and 160 columns for board, deck and help.

## W3: F3 panel shows the session on screen

Items: B9–B13. Files: `xai-grok-pager/src/views/side_panel/*`, `app/agent_view/side_panel.rs`, `app/dispatch/standalone_traces.rs` (outside W1's literal fixes), `app/agent_view/session.rs` (`clear_trace_content`).

- **Keep the row on the trace view.** This is New code 1 of `SPEC-traces-agent.md` rev 5, needed by C1 too: `open_feed_in`/`open_live_in` store the `SessionRow` and the local path they read on the `AgentView`; `clear_trace_content` clears them.
- **B9 Traces page** finds the viewed session by that row, not by the pager agent's own session id.
- **B10 Session page** reads model, status, started, cwd and tokens from the row (and the live feed for status) when the view is a trace. Today it shows "Claude Opus 4.6" and `idle` for a running opus-5-5 session.
- **B11 Agents page** lists the row's subagents (`shown_children` or an index query), not the pager's tracker.
- **B12 Flows page** shows nothing, or only runs tied to that session, on a trace view.
- **B13 Footer** says `Esc back` on a trace view; `Esc chat` only where a composer exists (`side_panel/mod.rs:498-499`).
- **Checks:** `cargo test -p xai-grok-pager -- side_panel`; snapshots of each page on a trace view.

## Gate 1 (lead)

1. Main compiles; all three workers' tests pass on main.
2. One release build; `scripts/install-fork.sh` on the Mini and sab-air (sab-air also gets the new `grok-traces`; its hooks pick it up).
3. Rex window at 80×24 and at full width; capture and paste each:
   - board and deck hint bars whole; `?` on both; deck header title.
   - `r` on a live row refuses; `y` still copies.
   - a new Claude session started in a test Rex window: its row carries the block id and the `via` label.
   - a test acpx session in `/tmp`: its row is matched to its acpx record.
   - grok view of a live Claude session with F3 open: every page shows that session.
   - B14: three tries at deck → `v` → Esc; tail resumes or not.
4. Update the todo file; anything not seen stays open.

## Not in batch 1

Any key that changes an agent. The Ask page. The view merge and the file split.
