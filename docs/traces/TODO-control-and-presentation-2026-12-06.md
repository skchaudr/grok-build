# Traces: control, jump, presentation, sidebar chat (2026-12-06)

The 2026-12-06 audit (Claude Opus 5.5) of `grok traces` on main `abd7d379`, checked in an 80×24 Rex window, turned into a list. Each item has the issue word for word, then **Done when:** the evidence that closes it. An item is open until that evidence comes from the installed build.

Sab's goal: an observability tool that can stop, start and steer an agent, or, if the agent is an interactive session he can get to, jumps him to it.

## How it is built (Sab, 2026-12-07)

- One agent on `main`, no worktrees, no parallel workers. It implements everything in sequence, checking with `cargo check` and unit tests only. A fresh read-only reviewer checks the full diff against this list and the `SPEC-batch-*` files, for 2-3 rounds. Then one release build, install on the Mini and sab-air, and one Rex pass. The batch specs are a map of the work, not three build cycles.
- Order: the `traces_modal.rs` split (B15) and the view merge (B8) first, so the rest lands in the surviving view.

## Decisions

- Surviving view: the grok view, gaining the follow deck's "Also live" strip and Tab (Sab).
- Steer an acpx session: `s` queues (`prompt --no-wait`), `S` interrupts (`cancel`, then send) (Sab).
- Jump to a session on another machine: copy the command. Rex is not installed on sab-air and the Mini has no Rex hosts, so `rex -S` cannot reach it (checked 2026-12-07).
- Defaults Sab has not answered, taken from the audit and flagged in the review: steer or stop a session with no acpx owner by typing into its recorded pane (`rex send`, Esc to stop) when the agent is the Claude TUI or the grok pager; every other row is read-only. Keys `J` jump, `x` stop (pressed twice), `s`/`S` steer.

## A. Control and jump

- [ ] **A1. `r` on a live row starts a second writer.** "`r` on a running Claude row resumes that same session in a new grok pager while the original process is still writing to it (`views/traces_modal.rs:1975` only refuses remote rows)." Read in the code, never pressed.
  Done when: a test pins `r` on an Active row never giving `TracesResume`, and on the real screen `r` on a live row jumps (A4) or shows a refusal.
- [ ] **A2. Hooks do not record which pane a session runs in.** "`xai-grok-traces/src/hook.rs` reads no environment variables at all." Hooks inherit `REX_BLOCK`/`REX_SESSION`/`REX_SERVER` (set in this session), Herdr's and tmux's pane variables (`TMUX_PANE`).
  Done when: a hook receipt from a real Claude session in Rex carries its block id, and the row exposes it.
- [ ] **A3. `via_of` misses grok-fork and Rex.** "`via_of` (`live.rs:250`) only knows bb, zed, herdr and cursor. This session runs as `claude > node > grok-fork > zsh > login > rex`, and it gets no label: neither `grok-fork` (a pager with a composer, so it can be steered) nor Rex is recognised."
  Done when: unit test for that chain, and this session's row is labelled on screen.
- [x] **A4. No jump key.** Jump with `rex block focus <block>` (`-S sab-air` for the Air); Herdr and tmux by their own focus commands.
  Done when: from the board and the follow deck, the key focuses the session's Rex block on the Mini, and one on sab-air.
- [ ] **A5. acpx-owned sessions are not recognised.** "Each `~/.acpx/sessions/*.json` has `acp_session_id`, which matches the row's `native_id`."
  Done when: a row started by acpx shows as acpx-owned, with its acpx session name.
- [x] **A6. No stop key.** acpx-owned: `acpx <agent> -s <name> cancel`. In a pane: Esc typed into that pane.
  Done when: stop ends a running turn on a real acpx session and on a real Rex session, and the row shows the turn ended.
- [x] **A7. No steer.** acpx-owned: `acpx <agent> -s <name> prompt --no-wait`; `set-mode`. In a pane: the message typed into it (`rex send`).
  Done when: a steer message reaches a real acpx session and a real Rex session and appears in its trace.
- [ ] **A8. No start.** Start a session from traces (acpx `sessions new` / prompt). Named in the goal, not designed.
  Done when: designed with Sab, then seen working.
- [x] **A9. Rows don't show what you can do with them.** "A small badge per row (`acpx` / `rex` / `read-only`) would tell you which keys will work." Unknown origin (Cursor, Zed, no pane recorded) is read-only, "and the row should say so."
  Done when: each kind is seen on screen with its badge, and keys that cannot work say why instead of doing nothing.

## B. Presentation

- [ ] **B1. Board hint bar cut off.** "The board's bar ends at `y:`."
  Done when: at 80 columns every hint fits or the bar drops the least important ones whole, never mid-hint.
- [ ] **B2. Follow-deck hint bar cut off.** "The follow deck loses `e:error`, `G:tail` and `Esc:back`, so the way out isn't shown."
  Done when: `Esc:back` is visible at 80 columns.
- [x] **B3. No help screen.** "There's no `?` help screen."
  Done when: `?` lists every key of the current screen on the board, the deck and the grok view.
- [ ] **B4. Follow header shortens the title.** "The follow header shortens the title to 'Grok traces obser…' because the right-hand details always win the space."
  Done when: at 80 columns the title gets the room first and the details shorten.
- [ ] **B5. Tool name differs between views.** "The tool is called `Bash` in one and `Run` in the other."
- [ ] **B6. Time format differs between views.** "Times show as `10:30 PM` in one and `22:31` in the other."
- [ ] **B7. Thinking shown in one view only.** "Thinking steps appear only in the grok view."
- [ ] **B8. Two views doing one job.** The follow deck and the grok view show the same session. "Two views doing one job is the bigger issue." Merge them; which one survives is Sab's call. B5–B7 close with it.
- [x] **B9. F3 Traces page does not find the viewed session.** In the grok view of a live Claude session: "waiting for this session in the trac…"
- [ ] **B10. F3 Session page shows the wrong model and status.** "model 'Claude Opus 4.6' (it's opus-5-5) and status `idle` while it was running."
- [ ] **B11. F3 Agents page shows 0 subagents** for the viewed session.
- [ ] **B12. F3 Flows page shows unrelated state.** "a 14-day-old `mixed-talk` gate."
- [ ] **B13. F3 footer offers a chat that is not there.** "Its footer says `Esc chat`, but there is no chat in that view."
  Done when (B9–B13): the panel on a viewed session shows that session's own data, seen on screen with this session.
- [ ] **B14. Follow deck may not resume tailing.** "After leaving the grok view, the deck showed the same earlier rows instead of the tail. I saw this once and didn't investigate."
  Done when: reproduced and fixed, or not reproduced in three tries and closed as such.
- [ ] **B15. One huge file.** "`traces_modal.rs` is 9,375 lines, so every traces change lands in it." Split along its existing seams.
  Done when: the split builds and every existing traces test passes unchanged.

## C. Sidebar chat

- [x] **C1. Ask is not built.** `docs/traces/SPEC-traces-agent.md` rev 5 (2026-11-11) says "Nothing built"; "the panel's `Page` enum has Session, Traces, Agents, Recent and Flows, with no Ask." Ask is a side agent that answers questions about a trace.
  Done when: a question typed in the panel about a live trace gets an answer in the panel, without leaving the trace.
- [ ] **C2. No Steer input in the panel.** "A Steer input that sends through acpx or into the session's pane." Handoff 004 keeps asking, steering and workflow control apart. Builds on A6/A7.
  Done when: a message typed in the panel's Steer input reaches the observed agent.

## D. Housekeeping

- [ ] **D1.** "`~/repos/grok-build-acpx-src` is a stale clone from Nov 26 with the same remote; `~/repos/grok-build` is the current main." Remove or archive it, Sab's call.

## Rex pass, 2026-12-07 (build 17af9710, grok-traces at 80 columns)

Throwaway Claude (Haiku) in a Rex pane, `/tmp/traces-throwaway`; grok traces in a second window.

- A7 steer, idle: `s` on the board, the line read `steer Ready:`, Enter; Claude replied `steered`; traces said `sent to Ready`.
- A7 steer, mid-turn: during a six-call Bash turn, `s` + "Also run: echo STEERED as a seventh call."; Claude ran it
  as the seventh call in the same turn.
- A7 steer from grok's view: `s` there, the reply `viewsteer` showed in the view live.
- Permission card: with Claude's "Do you want to create note.txt?" up, `s` + Enter was refused with "it waits on a
  permission card: Enter would answer it · J jumps to it"; the card was untouched. Flaw: the line opens and drops
  the typed text at Enter; the refusal should come at `s`.
- A6 stop: `x` said "x again stops Ready's running turn", the second `x` said "stopped Ready"; Claude showed
  "Rejected write to note.txt".
- A4 jump: with the traces window active, `J` in grok's view made the throwaway's window active.
- A9: rows carry the `rex` badge.
- B3: `?` lists all 21 keys in the box at 80x26; two descriptions end in "…"; Esc closes the help, not traces.
- B9: F3 Traces page beside the view lists the throwaway's calls and messages.
- C1 Ask: the answer streamed with its tool calls, but was wrong (said the seventh command was `uname`) and took 39s
  reading the raw transcript.
- Not exercised: C2 (the panel's Ctrl+T steer), acpx-owned sessions, herdr and tmux panes, a remote (sab-air) row.
