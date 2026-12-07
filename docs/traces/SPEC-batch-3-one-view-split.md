# Batch 3: one view per session, `traces_modal.rs` split, tailing

Rough overview, 2026-12-07, Claude Opus 5.5. Starts after gate 2. One Opus worker: it touches every traces file, so it runs alone. Items from `TODO-control-and-presentation-2026-12-06.md`: B8 (closes B5, B6, B7), B14, B15. A8 joins only if designed by then.

## Open before it starts (Sab)

Which view survives B8. Today:

| | Follow deck (`traces_modal/deck.rs`) | grok view (Claude/Pi/Codex replay as an `AgentView`) |
|---|---|---|
| Has | "Also live" strip, Tab to the next live agent, compact rows | thinking steps, block viewer and quoting, F3 panel (and Ask/Steer after batch 2) |
| Tool name | `Bash` | `Run` |
| Time | `10:30 PM` | `22:31` |

The likely shape: the grok view stays (it carries the panel, quoting and Ask), and gains the deck's strip and Tab; the deck goes. Sab decides.

## Order

1. **B15 split first**, pure moves, no behaviour change. `views/traces_modal.rs` (9,375 lines) along its existing seams, as of `adf7ee2c`:
   - state and `TracesModalState` methods (`:462-2232`, `:2480-2947`, `:3701-3822`)
   - live list and fold worker (`:2232-2480`, `render_live*` `:2947-3241`)
   - trajectory and body helpers (`:3241-3700`)
   - keys and mouse (`:3822-4256`)
   - render: ledger, rows, status, shortcuts (`:4256-`)
   - resume (`:400-460`)
   - tests, moved beside the code they test

   Done when it builds and every existing traces test passes with no test edited.
2. **B8 merge** into the chosen view; one tool naming (B5), one time format following the user's 12/24-hour setting (B6), thinking shown or folded the same way (B7). Board Enter, `f` and the strip all open that one view.
3. **B14** if gate 1 reproduced it: returning to the view resumes tailing when it was at the tail.

## Gate 3 (lead)

1. Main compiles; tests pass. One release build; install on the Mini and sab-air.
2. Full pass at 80×24 and full width, captured: board → view → back, on a live local row, a live sab-air row, an ended row; every key in `?` tried once on a test session; F3 pages; jump/stop/steer still work.
3. Todo file: every item closed with its evidence, or left open with the reason.
