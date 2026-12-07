# Batch 2: jump, stop, steer, badges; Ask and Steer in the panel

Rough overview, 2026-12-07, Claude Opus 5.5. Starts after gate 1. Items from `TODO-control-and-presentation-2026-12-06.md`. Every action goes through batch 1's `xai_grok_traces::control`; no screen builds its own command.

## Open before it starts (Sab)

1. Steering an interactive session with no acpx owner by typing into its pane (`rex send`), and stopping it by sending Esc.
2. Keys `J` jump, `x` stop, `s` steer. All three look free on the board and the deck; W2 checks them against the follow view's own keys (`traces_follow.rs` `key`) first.
3. Steer on acpx while a turn runs: `prompt --no-wait` queues the message for after the turn. Interrupt-and-send is `cancel` then `prompt`. Which one `s` does, or both (`s` queues, `S` interrupts).
4. What jump means for a session on sab-air when Sab sits at the Mini: focus the Air's Rex block over `rex -S`, or show the command.

## W2: keys on the board and the deck

Items: A4, A6, A7, A9, and A1's final form.

- **A4 `J`** runs `control::jump`. A1's refusal becomes "jump instead": `r` on a live row with a pane jumps.
- **A6 `x`** runs `control::stop` after a confirm on the status line (`x again stops <title>`), like `r r` today. The row's state changes when the harness reports the turn ended; until then the status line says the stop was sent, not that it worked.
- **A7 `s`** opens a one-line input on the status line; Enter sends via `control::steer`. The sent message then shows in the trace like any prompt.
- **A9 Badges.** Each row shows its owner: `acpx`, `rex`, `herdr`, `tmux`, `read-only`. A key that cannot work on a row says why (`read-only: started from Cursor`) instead of doing nothing. Badge also in the deck header.
- New `Action`s: `TracesJump`, `TracesStop`, `TracesSteer { text }` (names are W2's choice), dispatched off the UI thread; result reported on the status line.
- **Checks:** unit tests for key → action per owner kind; snapshots of badges and the steer input at 80 and 160 columns.

## W3: Ask and Steer in the F3 panel

Items: C1, C2.

- **C1 Ask** as written in `SPEC-traces-agent.md` rev 5 (New code 2-3 and Behaviour), on top of batch 1's row-on-the-view. One Ask session per backend, transcript path sent with each question, answer painted in the panel.
- **C2 Steer.** The same panel input switches between Ask and Steer (e.g. Tab inside the input, shown in its label: `ask ›` / `steer ›`). Steer sends to the observed agent through `control::steer` using the action W2 adds. On a read-only row Steer is shown disabled with the reason.
- Asking, steering and workflow control stay apart (handoff 004): Ask never reaches the observed agent; Steer never reaches the Ask session.
- **Checks:** `cargo test -p xai-grok-pager -- side_panel`; snapshots of Ask empty, Ask answering, Steer, Steer disabled.

## W1

Fixes from gate 1 only. If acpx needs per-agent handling the raw `--agent` form cannot give, it goes in `control`.

## Gate 2 (lead)

Test sessions only: an acpx session in `/tmp` running something slow (`sleep 120` through its shell), and a Claude session in a test Rex window doing the same. Never a working session.

1. Main compiles; tests pass. One release build; install on the Mini and sab-air.
2. On the Mini, then on sab-air, for the acpx session and the Rex session:
   - `J` focuses the Rex block (the acpx session: shows its acpx name, no pane to jump to).
   - `x` ends the running turn; the row shows it ended.
   - `s` message reaches the agent and appears in its trace.
   - a Cursor or unknown row shows `read-only` and each key says why.
3. In the grok view of each session, F3: Ask answers a question about it; Steer reaches it.
4. Captures pasted; todo file updated.
