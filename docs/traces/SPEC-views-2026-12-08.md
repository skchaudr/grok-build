# Traces views: what we found, what we know, what we lack (2026-12-08)

Planning record. Nothing in it is built. Every screen fact below was read off the running pager
(`grok-fork traces`, build 17af9710, 150 columns) on 2026-12-08 unless it says otherwise.

## 1. Agreed direction

- **Three surfaces, each with its own job.**
  - **Home**: pick and keep an eye on sessions, live first.
  - **Deck**: watch the work. One row per call with its time, duration and outcome. Errors stand out and `e`
    jumps between them. Subagents are a tree you can follow into. The other live sessions sit alongside.
  - **Grok's view**: read the conversation, with messages, full tool blocks and thinking.
- **Only the vocabulary is shared.** The deck and grok's view use the same tool names and time format
  (B5–B7). Their shapes stay different.
- **The deck is the stats view.** It covers performance, system impact and project impact. It is a navigable
  popup: ←/→ moves through the traces one after another.
- **Panels toggle.** Max, split and min should be expressible as on/off toggles.
- **A views popup with themes** (Sab, 2026-12-08). One popup switches views on and off: compact or not, which home
  panels show, the Also live strip. It also cycles the theme, previewed live as you cycle. The choices are saved to
  `config.toml`. Today the only way to change theme inside traces is grok's Agent Dashboard box behind the
  `[Dashboard]` button. Parts: the settings modal's registry and `preview_theme_inner` (section 8).
- **Selected-session screens** (the abtop idea Sab liked): the selection decides whose data shows. One key
  per screen swaps what the lower area shows for that session: timeline, chat, and later hooks.
- **Hooks per call** come by progressive disclosure, folded under the call and opened on demand. Make room
  for every harness's hooks; not every harness has to be perfect for this to be a win. It can be its own view
  to dig into, or a popup sub-trace view.
- **The Also live idea stays; its execution gets fixed.** It should read as its own panel, show up to 3
  sessions, take focus, and scroll or move down to reveal more.
- **Ask, the librarian**: tell it to use the `grok-traces` CLI with the session id, not a raw transcript path.
  Its sessions already save and resume as grok sessions.
- **Don't copy wholesale** (abtop, grok's dashboard). Where an idea is borrowed, it is fitted to what traces
  is for.
- **Removing is not fixing.** A weak piece is improved, not taken out.

## 2. Findings, home page

1. **Live misses sessions that wait at their prompt.** abtop on sab-air listed 11 open Claude sessions, 10 of
   them `Wait`. Traces shows 2 sab-air sessions as running and lists the rest under Today as ended (◇), for
   example "Workspace map docs for Water & Stone … 10m".
2. **The counts disagree.** The header says "5 running" and the section says "Running 4"; the header counts a
   subagent.
3. **Noise.**
   - Of the 21 rows in Today, 9 are "-" title-generator sessions (Claude, folder `T`, 2–7s each) plus echo test
     runs.
   - Projects shows four rows of "(no prompt) · model-picker-scratch · 0 calls · 11 events".
4. **Failed (76) means "the last event was an error"**, not "the session failed" (`xai-grok-traces/src/index.rs:388`:
   an error stands until any non-noise event follows). Real failures ("You've hit your Fable limit", a model
   that doesn't exist) sit beside sessions whose last workflow call errored.
5. **The five tabs are one list with one row design.**
   - Live groups by state and day.
   - Longest sorts by duration.
   - Failed filters.
   - Projects groups by folder.
   - Harness groups by harness.

   The index can tell sessions apart (state, harness, project, durations, context, errors), but the home page
   shows all of it as the same two-line row.
6. **The rows are crammed.** Title, then a summary line, then host · harness · launcher · project · duration ·
   age pushed to the right edge.
7. **Smaller problems:**
   - subagents show as raw ids (`829ee7ed-f1d1-4673-…`);
   - the hint bar has 11 entries (they are fine under `?`).
8. **What works:** the one-line summary of how each session ended is the most useful text on the page.

## 3. Findings, grok's view and the side panel

1. **Also live** sits under the conversation's frame with only a "▾ Also live 4 ───" rule, in the home page's
   row style, so it doesn't read as a separate panel. Each row redraws with its session's current call every
   poll. The subagent row changed on every capture ("grep: mod restore" → "grep: ^pub enum Action" → …).
   - Code: `render_live_strip` (`views/traces_modal.rs:2868`), `deck::render_strip`, height from `deck::bands`.
2. **The header still says `[Dashboard]`** inside a trace view.
3. **The F3 Traces page already draws one row per call with its duration**, with ✗ and the error on failure
   ("◆ Bash  Cancel the turn with Ctrl+C  0.6s"). It is the closest working thing to the deck's row.
4. **The `?` help box lists the trace view keys clearly** (Esc, Tab, Shift+j, x, s, ?, F3, y, Enter, j/k,
   Shift+l/h, Ctrl+x).

## 4. Findings, the deck

1. **It is unreachable for the harnesses Sab uses.**
   - `grok_action` (`views/traces_modal/board.rs:482`) sends grok, Claude, Pi, dpi and Codex rows to grok's view.
   - `follow_row` (`board.rs:473`) and `open` (`board.rs:492`) give the deck only to rows with no `grok_action`,
     in practice Cursor, OMP and bb.
   - None of those was running, so the deck could not be seen at all. This is a regression from e1bd1a26
     (2026-12-07), which was committed and installed without anyone looking at the deck or the strip on
     screen.
2. **The collapsed call row says almost nothing.** `traces_follow.rs:814-861` draws "◆ Bash  <first line of
   the command, muted grey, truncated>  <duration>". The muting was chosen to match grok's collapsed rows. The
   result is a column of Bash Bash Bash.
3. **Highlighting exists but only when a call is opened** (`l`): `call_rows` (`traces_follow.rs:1038`) runs
   syntect, and `language` (`traces_follow.rs:1027`) maps tool names to `python` or `sh` only.

## 5. The deck row Sab wants

- The actual command is the row, highlighted with grok's rendering, with the duration on the right.
- Multi-line scripts keep their lines, one command per line, each highlighted, up to a cap and then
  "… +N lines". They are not condensed together.
- Python, shell scripts and diffs render cleanly, the way grok's view shows them.
- The tool name steps back. "Bash" can be a filter, not a label on every row.

**Existing parts:**
- **Shell:** `highlight_bash_command` (`views/tasks_pane.rs:32`), used by grok's bash block (`execute.rs:173`).
- **Syntect per tool:** `call_rows` and `highlight` (`traces_follow.rs:1038-1067`).
- **Diffs:** `render_diff_hunks_highlighted(hunks, path, theme, width, config)` (`scrollback/blocks/tool/edit.rs:164`)
  is a public free function, so the deck can call it given `DiffHunk`s.

## 6. abtop, read from its source and screens (for reference, not to copy)

- **The selection drives one lower area** (`ui/sessions.rs:532`).
  - Its screens: file audit (`f`), else timeline (`l`), else chat by default when the session has messages.
    With no chat it falls back to a compact timeline.
  - At 120 columns or more, children and subagents sit to the left.
  - With the timeline on, the lower area takes 2/3 of the height and the table shrinks.
- **Timeline row** (`ui/sessions.rs:1100-1240`):
  - a pulsing ● while the call runs;
  - the tool name in the tool's colour;
  - 20 characters of the argument;
  - a bar scaled to the session's longest call, then the duration, with `*` on the longest.

  The header reads "48 calls, 1m29s, 1 running, thinking 4s". A made-up Think row grows while the model
  generates.
- **The `v` popup** lists every panel with on/off and toggles each by key (1–7: context, quota, tokens,
  projects, ports, sessions, MCP; `T` tree; `l` timeline; `f` file audit), plus `t` to cycle the theme.
  The choices persist in its config.
- **Narrow screens** (under 100 columns) show one panel at a time, with Work/Usage/System tabs and `+`/`-` to
  maximize and restore.
- **Scope:** only running processes (11 on sab-air), no history.

## 7. Data we have (measured in `~/.grok/traces/traces.sqlite`, mini)

- **A duration per call** (`trace_event_usage.duration_ms`):
  - Pi: 14,042 of 14,184 calls.
  - Claude: 25,167 of 67,493.
  - dpi: 3,043 of 3,274.
  - omp: 2,898 of 4,180.
  - Grok: none there; its 236 durations are in the `trace_receipts` hook receipts.
- **Context per call** (`trace_event_usage.context_tokens`) for Claude, Pi, omp and dpi. That gives a context
  curve for any session, ended ones included.
- **Hook runs per call:**
  - **Claude:** transcripts record every hook run as an `attachment` line with `hookName`, `toolUseID`,
    `exitCode`, `stdout`, `stderr` and `durationMs`. The index keeps these lines (176,764) but marks them noise
    (`classify.rs:120`). It keeps the line numbers, not the fields, so the fold can read them when opened.
  - **Grok:** `updates.jsonl` saves `hook_execution` batches with the event (`pre_tool_use`, `post_tool_use`,
    `stop`, …), `tool_name`, and each run's name, status (success/failed with its error) and `elapsed_ms`.
    These batches carry no call id (as far as one session showed), so a batch is matched to its call by
    position. `scrollback/blocks/tool/hook.rs` already renders them as "✓ hook-name (12ms)".
  - **Pi:** its hook events reach traces as receipts with call ids and durations (section 9, fact 5).
  - **Codex:** hooks on in its config, no receipts, no session since 2026-11-03.
- **Each session's harness PID and terminal pane** are stored, so CPU and memory for live sessions can be
  sampled. Nothing samples them today.

## 8. Reusable parts in the pager

- **Settings modal** (`views/settings_modal`): tabs, sections, and a registry of settings that save to
  `config.toml`. Theme has a live preview (`preview_theme_inner`, `app/dispatch/settings/setters.rs:1725`).
  A Traces tab could hold theme, compact (today `c` at `board.rs:409`, unsaved), which home panels show, and
  the strip.
- **`deck::bands`**: a priority height split between two areas. It is the start of panel toggling.
- **Deck plumbing**: loads one session's events at a time, tails a live one, folds calls (`l`/`h`), jumps
  errors (`e`), follows subagents (`f`/`p`).

## 9. What we lack

**Decisions (Sab's):**
1. **What the stats, system impact and project impact view actually shows.** Nobody has defined it. Candidates
   from section 7: per-call duration bars, a context curve, errors, hook time per call, CPU and memory for live
   sessions.
2. **The home page.**
   - Which panels exist and what each shows, beyond today's five tabs on one row design.
   - How sessions are told apart on screen: state, harness, project, failure kind.
3. **The deck's keys**: `f` to the deck for every running session with Enter staying grok's view, or another
   split.
4. **Where the hook fold lives**: under each call in the deck, a popup sub-trace view, or both.
5. **Failed**: rename it, split it into real failures and a last call that errored, or drop it.

**Facts, checked 2026-12-08 (code and index):**
1. **Waiting already works, in the wrong place.**
   - `grok live` (`live_cmd.rs`, `live_list.rs`) uses `live::fold_all` (`xai-grok-traces/src/live.rs:1022`): harness PID
     alive, then the last hook boundary (Claude Stop/StopFailure/idle_prompt, Pi agent_end, Codex/grok Stop, Cursor
     stop) gives `LiveState::Prompt`, "your turn". abtop does the same thing from the PID plus the transcript (no
     pending tool, no unanswered prompt → Wait).
   - The home board does not use that fold. `board.rs:96` `running()` is `Status::Active`, which
     `query.rs:217` sets from a receipt in the last 2 minutes whose event is not terminal, or a file written in the
     last 5 minutes. `Stop` and `agent_end` are in `TERMINAL_EVENTS` (`query.rs:20`), so a session that finished
     its turn and waits leaves Running within 5 minutes and shows ◇ under Today.
   - So: Live = the fold's rows (running, tool, waiting, compacting) where PID and hooks exist; "recently active"
     (today's rule) for the rest.
2. **The Edit→diff helper exists:** `xai_grok_pager_diff::diff_hunks_from_strings(old, new, start_line)`
   (`xai-grok-pager-diff/src/lib.rs:173`), feeding `render_diff_hunks_highlighted`.
3. **Grok hook calls carry ids in the receipts, not in the batches.**
   - `trace_receipts`: grok PreToolUse 291 and PostToolUse 237, all with `tool_use_id`; PostToolUse has `duration_ms`.
   - `updates.jsonl` `hook_execution` (5,321 tool batches in 116 sessions): keys are only `event_name`, `tool_name`,
     `runs`, `_meta.eventId`, `_meta.agentTimestampMs`. Per-hook timings pair to calls by order and tool name.
4. **The text box is grok's Agent Dashboard.** The trace view is a normal agent view whose composer is hidden
   (`role.rs:91`), but its header keeps grok's `[Dashboard]` button (`acp/mod.rs:130` lets a host rename it). That
   opens the dashboard, whose input starts agents and runs slash commands. Which key or click Sab used is not
   confirmed on screen.
5. **Pi hooks reach traces.** `trace_receipts` has 17,524 Pi receipts: `tool_execution_start`/`_end` 4,444 each,
   all with the call id, 4,427 with a duration, plus turn_end, agent_start/end, session_start/shutdown. dpi 2,958,
   Claude 51,092 (21,091 with duration), Cursor 110. Codex has hooks on in `~/.codex/config.toml` but no receipts
   and no session since 2026-11-03. (The earlier "Pi: none" looked in Pi's transcript only and was wrong.)
6. **The deck is unchanged since e1bd1a26.** That commit only rerouted Enter and `f`; nothing later touched
   `traces_follow.rs` or `follow.rs`. Seen on 2026-12-08 in a local build with `f` routed to it (`follow_row`,
   `board.rs:473`, uncommitted), on this Claude session, 80 columns:
   - **Rows:** the assistant's text in full white with its time on the right; each call as "◆ Bash  <the call's
     description>  <duration>". For Claude the deck shows Bash's `description` ("Check build progress"), not the
     command. Tool name and description are grey (rgb 108); the selected row turns white.
   - **Errors:** the row turns red and the error replaces the duration ("✗ Exit code 1"). `e` jumps to it.
   - **Running call:** "… 2s", counting up.
   - **`l` on Bash:** the command, a "── result ──" rule, then the output. Readable.
   - **`l` on Edit (failed or not):** the raw transcript JSON line ("parentUuid", "isSidechain", "message" …,
     "+95 rows"). No diff.
   - **Moving the selection pauses the tail:** "paused · N new · G live".
   - **Keys (`?`):** Esc, Tab, Shift+j, x, s, v (grok's view), f/p (subagent/parent), l/h, e, Shift+g, Enter, o,
     j/k, PgUp/PgDn, g/G.
   - **On a running Pi session** (second local build, `f` for any local row):
     - Pi rows show the real command, because Pi calls carry no description: "◆ bash  git log --oneline -15 && echo
       '--- p…", "◆ grep  <pattern>", "◆ find  <glob>", "◆ read  <path>". One line, cut at the width, all grey.
     - Subagent calls interleave into the parent's stream, each prefixed "↳ 1 dccae078-a28f-4eb3…" (number in teal,
       raw id in grey), which takes about 25 of 80 columns. A subagent's task shows as "› Task: … +41 lines".
     - Also live shows here: a "▾ Also live 4 ──" rule, then the two subagents (raw ids), this Claude session with
       its current call, and the other Pi session. The status glyphs animate every poll. Blank rows sit between the
       stream and the strip.
   - The home page's Running list missed this Pi session while it waited at its prompt (PID 22942 alive, last
     event agent_end); `grok live` showed it as "your turn". dpi sessions listed as "your turn" for days are
     persistent agents, not stale rows.

**Known open flaws from earlier passes:**
1. **The permission card refusal.** Steer refuses while a permission card is up and drops the typed text. Sab:
   the refusal should not come at all, or steer should not be advertised.
2. **Ask's design.** It was handed a raw transcript path and answered wrong and slowly. Fix: the `grok-traces`
   CLI, the session id, and a named model.
