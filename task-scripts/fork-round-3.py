"""Build packets for .pi/workflows/fork-round-3.workflow.ts, one or more for each of its parts.

Every packet goes to a builder with no tools: it sees only the prompt and the excerpts listed here.
  python3 ~/repos/pi-workflows/skills/parallel-slices/scripts/slices.py check task-scripts/fork-round-3.py
"""
from pathlib import Path

REPOS = {"grok-build": str(Path(__file__).resolve().parents[1])}

# The commit every line range below was cut from.
BASE = "58961705"

PAGER = "crates/codegen/xai-grok-pager/src"
RENDER = "crates/codegen/xai-grok-pager-render/src"

SYSTEM = """You write Rust for an existing terminal app (ratatui, crossterm, edition 2024).
Use only this packet: the excerpts are the real current source, and you cannot open files or run commands.
Do not use tools. Return only the file asked for, in the format given.
No new dependencies, no unsafe, no unwrap or expect in production code. Match the style of the excerpts.
Call only functions you can see in the excerpts, that the packet names, or that are in std, ratatui or crossterm."""

EDITS = """
# Return format
Return one Markdown edit list. Each edit has exactly this shape:

## Edit <N>
Path: <repository-relative path>
OLD:
~~~rust
<lines copied character for character from an excerpt>
~~~
NEW:
~~~rust
<what replaces them, complete>
~~~

- OLD must occur exactly once in the file, so quote enough lines to be unique. Replace whole functions where you can.
- Every OLD quotes the source as attached, never the result of another edit. No two OLD blocks overlap.
- To insert code, quote a neighbouring line or function as OLD and give it back with the new code in NEW.
- NEW has no "..." and no left-out bodies. Use only ~~~ fences inside, never backtick fences.
- If something outside the excerpts must change too, add a last section "## For the integrator" naming the place and
  the change. Do not guess at code you cannot see.
"""


def src(path, *ranges):
    return [f"grok-build:{path}#L{a}-{b}" for a, b in ranges]


def edits(cid, context, spec):
    out = f"fork-round-3/{cid}.edits.md"
    return {
        "custom_id": cid,
        "context_files": context,
        "output_files": [f"grok-build:{out}"],
        "prompt": f"{spec.strip()}\n{EDITS}\nReturn exactly:\n=== FILE: {out} ===\n```markdown\n<the edit list>\n```",
    }


# ---------------------------------------------------------------- copy

SELECT_API = """
# Shared interface, on `ScrollbackState` (scrollback/state/line_nav.rs)
~~~rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SelectKind { #[default] Lines, Chars }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMotion { Left, Right, WordForward, WordBack, WordEnd, RowStart, FirstText, RowEnd }

/// Where the reader left the chat: the row at the top of the view, and the selected block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPlace { /* private fields */ }

impl ScrollbackState {
    /// Start selecting at the cursor. `from_block` first puts the cursor on the selected block's first text row
    /// that is on screen. If already selecting, changes the kind and keeps both ends.
    pub fn begin_select(&mut self, kind: SelectKind, from_block: bool);
    /// Selecting characters: drop the start and begin again at the cursor.
    pub fn restart_select(&mut self);
    /// `None` when nothing is being selected.
    pub fn select_kind(&self) -> Option<SelectKind>;
    /// Move the free end within the text. Turns a whole-line selection into characters, keeping the first line whole.
    pub fn select_motion(&mut self, motion: SelectMotion);
    /// Move the free end to the first text row of the next or previous block (message or tool call).
    pub fn line_cursor_to_block(&mut self, forward: bool) -> bool;
    /// The columns selected on a screen row counted from the top of the view, relative to where that row's selectable
    /// text starts. `None`: the row is not selected. `Some(None)`: the whole row.
    pub fn selected_cols_on_screen_row(&self, screen_row: u16) -> Option<Option<std::ops::Range<u16>>>;
    /// Column of the free end, relative to where the row's selectable text starts. `None` when selecting lines.
    pub fn select_cursor_col(&self) -> Option<u16>;
    pub fn reading_place(&self) -> Option<ReadingPlace>;
    pub fn restore_reading_place(&mut self, place: ReadingPlace);
}
~~~
Already there and unchanged in name: has_line_selection, clear_line_selection, swap_line_selection_ends,
move_line_cursor, page_line_cursor, line_cursor_to_top, line_cursor_to_bottom, line_cursor_to_response,
selected_lines_text (now honours the columns), whole_lines_text, line_nav_rows.
"""

COPY_CURSOR = edits(
    "copy-cursor",
    src(f"{PAGER}/scrollback/state/line_nav.rs", (1, 170), (171, 420), (421, 640), (665, 841))
    + src(f"{PAGER}/scrollback/state/layout.rs", (548, 605))
    + src(f"{PAGER}/scrollback/types.rs", (318, 470), (676, 706))
    + src(f"{PAGER}/scrollback/text_selection.rs", (905, 916), (1126, 1230)),
    f"""
# Goal
The chat's keyboard selection picks whole rows today. Give it a column, so it can start and stop in the middle of a
line and run across messages and tool calls, as a mouse selection does. Another packet writes the keys against the
interface below, so its names and signatures are fixed.

You own {PAGER}/scrollback/state/line_nav.rs and nothing else.
{SELECT_API}
# Behaviour
- Add `col: u16` to `LinePos` and `kind: SelectKind` to `LineNav`. A column counts display cells from the start of the
  row's selectable text, and always sits on the first cell of a character. Everything that builds a `LinePos` sets it:
  0 for a new place, and a kept wish column for up and down (below).
- Up, down, page, turn and block moves work as today and extend the selection. In `Chars`, moving up or down keeps the
  column you started from, as vi does, even across a shorter row. Keep that wish column in `LineNav`; every
  `select_motion` resets it. A column past the end of a row means its last character.
- `Left` and `Right` move one character and stop at the row's ends. `WordForward`, `WordBack` and `WordEnd` follow vi's
  w, b and e: runs of letters, digits and `_` are words, runs of other visible characters are words too, and they carry
  on to the next or previous row with text. `RowStart` is column 0, `FirstText` the first character that is not a space,
  `RowEnd` the last character.
- Rows whose `selectable` is `Selectable::None`, and rows of a folded group's header, have no columns: treat them as
  empty text. A word motion skips them.
- Both ends are part of the selection. In `Chars` the first row runs from its column to its end, the last row from 0 to
  its column (that character included), rows between are whole, and one row runs between the two columns.
- `selected_lines_text` returns exactly those characters. Reuse `rows_text` and `entry_rows_text`: pass the first and
  last row's column limits down, and slice with `crate::scrollback::types::slice_display_cols` before
  `apply_selection_boundary`, whose two flags are true only when the row's start, or its end, is included.
  Whole rows keep today's text byte for byte, soft wraps still join, and `whole_lines_text` still ignores columns.
- A row's painted text for columns and motions: its selectable spans' content, from `line.content` and
  `line.selectable`. Where `selection_text` overrides a row and differs from what is painted, copy the whole override
  as soon as any part of the row is selected.
- `begin_select(_, true)` forgets the old cursor, syncs, then keeps it on screen before it sets the anchor, so a long
  block whose top is above the view starts at the first row you can see.
- `select_motion` on a `Lines` selection sets the kind to `Chars`. The start keeps its whole line: put the anchor's
  column at 0 when the cursor is at or below it, else at the end of its row.
- `swap_line_selection_ends` swaps columns too. Re-wrapping at a new width keeps the row and clamps the column.
- `line_cursor_to_block` finds the next or previous entry that is not hidden and is selectable, puts the cursor on its
  first text row, and reveals it with `reveal_line_cursor`. The view moves only when that row is off screen. It returns
  false at the ends.
- `line_cursor_to_response` snaps the view to the answer today. While selecting, it must move the cursor to the
  answer's first row and use `reveal_line_cursor` instead. Without a selection leave it as it is.
- `reading_place` uses `viewport_top_anchor_point` (which is `None` at the end of the chat, so the end stays the end)
  plus the selected entry's id. `restore_reading_place` finds both entries by id, calls
  `repin_viewport_top_to_entry`, stops following, sets `selected`, and does nothing when the entry is gone.
- Every public method that changes something calls `bump_generation`, like its neighbours.
- A selection must survive text arriving below it. `sync_line_cursor` clears the anchor only while following, and
  starting a selection already stops following; keep it that way.
""",
)

COPY_KEYS = edits(
    "copy-keys",
    src(f"{PAGER}/app/agent_view/line_mode.rs", (1, 302))
    + src(f"{PAGER}/app/agent_view/panes.rs", (17, 118))
    + src(f"{PAGER}/app/agent_view/viewer.rs", (985, 1035), (1176, 1240))
    + src(f"{PAGER}/app/agent_view/render.rs", (1026, 1062), (2300, 2326), (2468, 2482))
    + src(f"{PAGER}/app/dispatch/transcript.rs", (14, 58))
    + src(f"{PAGER}/views/block_viewer/selection.rs", (46, 68))
    + src("crates/codegen/xai-grok-shared/src/ui_config.rs", (88, 118))
    + src(f"{RENDER}/appearance/cache.rs", (1072, 1100))
    + src(f"{PAGER}/settings/defs.rs", (1937, 1955)),
    f"""
# Goal
In the chat, the keys move by whole block. The moment `v` or `V` is pressed, the same keys select text the way a mouse
does, across messages. `Enter` always replies. `Tab` never opens the message viewer.

You own {PAGER}/app/agent_view/line_mode.rs, and the lines you need in panes.rs, viewer.rs, render.rs, ui_config.rs,
cache.rs and settings/defs.rs. Another packet writes this interface; call it, do not define it:
{SELECT_API}
Import `SelectKind`, `SelectMotion` and `ReadingPlace` from `crate::scrollback::state`, next to `LinePage`. Say in
"For the integrator" that state/mod.rs must re-export them.

# Block navigation is the default
Make `TranscriptNavigation::Blocks` the default in ui_config.rs, in the thread local in cache.rs, and in the setting's
`default` and description. The `lines` choice stays and keeps working.
Add `pub(super) fn line_cursor_shown(&self) -> bool` to `AgentView`: true when `lines_mode()` or when
`self.scrollback.has_line_selection()`. Use it in place of `lines_mode()` in the two render.rs excerpts, in
`line_selection_active` and in `first_link_from_line_cursor`, so a selection is painted, hinted and cleared by Esc in
block navigation too. A click with the mouse still places the line cursor only in `lines_mode()`.

# Keys while nothing is selected, in block navigation
- `v`: `begin_select(SelectKind::Chars, true)`. `V` (arrives as `Char('V')`, with or without SHIFT):
  `begin_select(SelectKind::Lines, true)`.
- `{{` and `}}`: `Action::SelectPrev` and `Action::SelectNext`, returned as `InputOutcome::Action`.
- `Enter`: reply, below. Every other key falls through (`None`) to the block keys as they are today: j/k, J/K, gg/G,
  h/l and e to fold, E, y, Y, pages, links. In `lines_mode()` the same `v`, `V`, `{{`, `}}` and `Enter` apply, with
  `begin_select(_, false)` so the selection starts at the line cursor, and `line_cursor_to_block` for the braces.

# Keys while selecting, in either navigation
- `j` `k` Down Up: `move_line_cursor`. `h` `l` Left Right: `Left`, `Right`. `w` `b` `e`: `WordForward`, `WordBack`,
  `WordEnd`. `0` Home: `RowStart`. `^`: `FirstText`. `$` End: `RowEnd`.
- `{{` `}}`: `line_cursor_to_block`. `J` `K`: `line_cursor_to_response`. Pages, half pages and top and bottom as the
  registry arm does today. The registry gives J/K/gg/G only through `lookup_with_mode`, so keep that arm.
- `o` swaps ends. `v`: from `Lines` changes to `Chars`; from `Chars` calls `restart_select`, which is how the start is
  put in the middle of a line. `V`: changes to `Lines`; pressed again in `Lines`, clears the selection.
- `y` copies and clears, `Y` copies whole lines and clears, both as `copy_line_selection` does. `Esc` clears.
- `Enter` replies with the selection and clears it. It no longer copies and no longer goes to the bottom.
- `Tab` falls through to the pane switch.
- Shift with Up or Down still starts and extends a whole-line selection.

# Enter replies
Write `fn reply_from_chat(&mut self) -> Option<InputOutcome>`:
- The text is `selected_lines_text()` while selecting, else the selected block's copy text, found the way
  `dispatch_copy_block_content` finds it. Blank text: `show_toast("No text to reply to")` and `Some(Changed)`.
- Quote it with `crate::views::block_viewer::selection::format_blockquote`, clear the selection, move to the prompt
  with `self.set_active_pane(AgentPane::Prompt, false)`, and only if that returned true call `insert_quoted_reply`.
  The draft is kept and nothing is sent. A second reply adds a second quote below, which that function already does.
- These keep Enter as it is today, so return `None` for them when nothing is selected: a highlighted link
  (`highlighted_link_target`), a selected row that opens a subagent (`try_open_child_from_selected_row` handles it later
  in `handle_scrollback_key`), a selected group header (`is_selected_group_header`), and a view opened from Traces
  (`self.trace_return.is_some()`). Move the call so it runs after those checks in `handle_scrollback_key` rather than
  copying their conditions: replace the point where `ActionId::OpenBlockViewer` would be resolved, only for a plain
  `Enter`. `Ctrl-F` still opens the message viewer.
- In a view opened from Traces, `v` already opens the timings before this code runs. Leave that alone; `V` selects.

# Tab returns to where you were
- `focus_scrollback` no longer reopens the viewer: it moves focus and then restores the saved place. Delete
  `reopen_block_viewer_after_reply` and its call. If the `block_viewer_reply_return` field becomes useless, name it in
  "For the integrator" with the tests in viewer_tests.rs that expect the reopening (around lines 825 to 941).
- Add a field `reading_place: Option<ReadingPlace>` to `AgentView` (its struct is outside the excerpts: name it for the
  integrator, starting as `None`). `leave_line_mode_for` saves `self.scrollback.reading_place()` when the active pane is
  the chat and the target is another pane. `focus_scrollback` takes it and calls `restore_reading_place`. With nothing
  saved, the chat stays where it is, which is the end the first time.

# Painting and footer
- `paint_line_cursor` paints with `selected_cols_on_screen_row`: `Some(None)` is the whole row as today, `Some(Some(r))`
  only cells `screen_x + selectable_cols.start + r.start` up to `r.end`, clipped to the row's selectable end. In `Chars`
  also draw the free end as one cell in the theme's cursor look: `theme.selection_border_visible()` as background and
  `theme.canvas()` as ink. The left bar and the row's hover band are drawn only for `Lines`.
- Footer while selecting: "move" (Up/Down), "word" (w/b), "other end" (o), "reply" (Enter), "copy" (y),
  "copy whole lines" (Y), "clear" (Esc). Not selecting: add "select text" (v), "select lines" (V) and "reply" (Enter) to
  the chat's own hints, and drop its hint for opening the block on Enter. The hint row today calls `line_mode_hints`
  only in lines mode, so change that condition.
""",
)

# ---------------------------------------------------------------- scroll

SCROLL = edits(
    "scroll-glide",
    src(f"{PAGER}/scrollback/state/nav.rs", (330, 560), (582, 760))
    + src(f"{PAGER}/scrollback/state/selection.rs", (98, 185))
    + src(f"{PAGER}/scrollback/state/mod.rs", (184, 235), (474, 548))
    + src(f"{PAGER}/scrollback/state/layout.rs", (366, 390))
    + src(f"{PAGER}/app/dispatch/router.rs", (594, 660)),
    f"""
# Goal
Moving through a long chat is jarring: the view jumps to the top of each block. It must stay still while the target is on
screen, and glide when it is not.

You own {PAGER}/scrollback/state/nav.rs, selection.rs and mod.rs. Do not touch line_nav.rs.

# Behaviour
- `select_next` and `select_prev` on a block that is only partly on screen: if the current block still has rows past the
  edge in the direction of travel, scroll towards them by up to three rows and keep the block selected. Only when its
  edge is on screen does the next press select the neighbour. So a message taller than the view is read through instead
  of skipped. At the last block, going down keeps today's follow behaviour.
- `ensure_selected_visible` moves the view the least it can. A block that fits is shown whole. One that does not fit
  shows its first rows when entered from above and its last rows when entered from below: use the `NavDirection` it is
  given, which is ignored today. Keep the pinned prompt header maths and drop the minimum page fraction for these moves.
- Glide: add to `ScrollbackState` a private `glide: Option<Glide>`, where `Glide` holds how many rows of painted offset
  are left, signed. A jump sets `scroll_offset` to its final value at once, so every other calculation stays right, and
  records the distance. Only the painted offset lags.
  - `pub fn painted_scroll_offset(&self) -> usize` is `scroll_offset` minus what is left, clamped to
    `0..=max_scroll_offset()`.
  - `tick` takes off a third of what is left, at least one row, returns true while a glide runs, and clears it at zero.
    `needs_animation` is true while one runs.
  - A distance over two view heights starts at two, so a long jump is still quick. A new jump during a glide starts
    from the painted offset. Following new text, a resize and any change in `last_width` cancel it.
  - Glide on: block moves, turn and response jumps, pages, half pages, `goto_top` and `goto_bottom` asked for by a key.
    Not on: `scroll_up` and `scroll_down` of up to three rows, which are the wheel and must stay immediate.
- `scroll_offset` is read by the painter and by mouse hit tests, which you cannot see. List in "For the integrator" that
  the chat's painter, its selection model and its scrollbar must read `painted_scroll_offset()`, and nothing else.
- New text arriving while scrolled up must not move the view. If the excerpts show a path where it does, fix it;
  otherwise say so.
- `gg` and `G` already reach `goto_top` and `goto_bottom` through `Action::GotoTop` and `Action::GotoBottom` in the
  router. In a transcript opened from Traces `gg` did nothing while Home worked. The cause is outside these excerpts:
  tell the integrator to look at the two-key `g` handling before the trace view's own keys, for Vim mode on and off.
- Put tests beside the code for: a tall block read through row by row, the view staying still when the target shows,
  and a glide ending exactly on `scroll_offset`.
""",
)

# ---------------------------------------------------------------- glass

GLASS = edits(
    "glass",
    src(f"{RENDER}/theme/glass.rs", (1, 156))
    + src(f"{RENDER}/theme/tokyonight.rs", (341, 395))
    + src(f"{PAGER}/scrollback/blocks/user.rs", (249, 296))
    + src(f"{PAGER}/scrollback/scrollback_pane.rs", (755, 790), (996, 1025))
    + src(f"{PAGER}/app/agent_view/render.rs", (2618, 2638))
    + src(f"{PAGER}/views/permission_view.rs", (748, 760))
    + src("docs/custom/THEMES.md", (61, 73)),
    f"""
# Goal
With glass on, the page is see-through but the band behind the user's messages, tool panels and code blocks are still
solid blocks. Make them see-through too. The prompt box already uses `bg_base`, so it needs no change.

You own {RENDER}/theme/glass.rs and the small edits below. Nothing changes while glass is off.

# Changes
1. `glass.rs`: `Page` also keeps `bg_light`, `bg_dark` and `md_code_bg`. `apply` stores them and sets all three to
   `Color::Reset` with the page colours; `solid` puts all of them back, so popups stay opaque. `bg_visual`, `bg_hover`
   and `bg_highlight` keep their colours: selections, hover and dividers must stay visible. Update the module comment.
2. Places that use one of these slots as ink, or need a visible fill, must not end up with `Reset`:
   - render.rs, the `╌` line under the last entry: `fg(theme.panel_border_fg())` when `bg_light` is `Reset`.
   - permission_view.rs, the caret: ink is `theme.canvas()` when `bg_light` is `Reset`.
   - scrollback_pane.rs, the highlight of a selected collapsed row: `theme.bg_hover` when `bg_dark` is `Reset`.
   `Theme::row_hover_bg` already falls back to `bg_hover`; leave it.
3. A user's message loses its band (`prompt_band_color_for` returns `None` for `Reset`). It keeps its accent pointer.
   Make its text bold in that case, so turns still stand out: in `prompt_styles`, treat `theme.bg_light == Color::Reset`
   like `terminal_native` for the BOLD modifier only.
4. THEMES.md: say which slots glass clears and which it keeps.

# Tests
In glass.rs, if a tests module can be added there: with a theme whose slots are all RGB, a cleared palette passed to
`solid()` returns every original colour. Serialize tests that flip `set_enabled` with a local `Mutex`, and restore it.

For the integrator: name the question cards and footers in `app/agent_view/render.rs` that fill with `bg_light` or
`bg_dark`. They sit on the page, so they become see-through as well; check their text is readable over a busy window.
""",
)

# ---------------------------------------------------------------- chat

CHAT_MODEL = edits(
    "chat-model",
    src(f"{PAGER}/acp/model_state.rs", (96, 125), (326, 373), (655, 730), (796, 925), (975, 1000), (1194, 1212)),
    f"""
# Goal
In `gb pi`, picking a model with `/model` fails with "Method not found". pi-acp sends both `models` and `configOptions`.
`models_or_config_option` returns the explicit `models` untouched, so `model_config_id` stays `None` and
`model_switch_wire` sends `session/set_model`, which pi-acp does not have. pi-acp does accept the config option.

You own {PAGER}/acp/model_state.rs.

# Changes
- When explicit `models` are present and `configOptions` has a select option of the model category that lists the same
  model ids, keep the explicit names, order and metadata, and add what the config-option path adds: the
  `MODEL_CONFIG_ID_META` id, and the thought-level and config-option metadata when present. `model_switch_wire` then
  sends the config option request. Order of ids does not matter; compare them as sets.
- When the lists differ, or there is no such option, behave exactly as today: `explicit_models_win_over_the_config_option`
  and `explicit_catalog_ignores_config_option_update` must still pass unchanged.
- Correct the field comment that says pi-acp keeps `set_model`.

# Tests
Beside the existing ones: same ids in both gives a config-option switch and keeps the explicit names; different ids gives
`set_model`.
""",
)

CHAT_MARKER = edits(
    "chat-marker",
    src(f"{PAGER}/app/turn_completion.rs", (335, 368), (575, 695))
    + src(f"{PAGER}/app/agent_view/queue.rs", (343, 348))
    + src(f"{PAGER}/app/acp_handler/queue.rs", (451, 493)),
    f"""
# Goal
A subagent's chat sometimes shows "Worked for ..." twice for one turn. Two signals end a child's turn: `prompt_complete`,
whose prompt id is optional, and `TurnCompleted`, which always has one. When the nameless one comes first, the named one
can be taken for another prompt's ending (`other_prompt`) and adds a second marker.

You own `finalize_child_view_turn` in {PAGER}/app/turn_completion.rs.

# Behaviour
- One turn writes one marker, whichever signal comes first and whether or not the first had an id.
- A nameless ending is remembered: `unidentified_child_turn_closed_ms` and `unidentified_child_turn_closed_prompt`
  already hold its start and prompt. When a named ending arrives while no turn runs in the child and it is the first
  named ending since that nameless close, it is the same turn: record its id in `ended_child_prompt_ids`, clear the two
  fields, write no marker, return false.
- A named ending for a really different, earlier prompt while another one runs still writes its own marker, as today.
- Two real turns that end one after the other still give two markers.
- Do not compare text or elapsed times to decide, and do not change `push_end_marker_block`: the main chat uses it too.

# Tests
Put them in a new `#[cfg(test)] mod child_marker_tests` only if every constructor you need is in the excerpts. Otherwise
list the four cases above in "For the integrator".
""",
)

CHAT_MESSAGE = edits(
    "chat-message",
    src(f"{PAGER}/app/dispatch/interject.rs", (1, 146))
    + src(f"{PAGER}/app/acp_handler/mod.rs", (1516, 1560))
    + src(f"{PAGER}/app/dispatch/task_result.rs", (2277, 2317))
    + src(f"{PAGER}/app/dispatch/queue.rs", (55, 79), (140, 175))
    + src(f"{PAGER}/app/dispatch/prompt.rs", (1800, 1822))
    + src(f"{PAGER}/app/app_view.rs", (3314, 3421)),
    f"""
# Goal
In `gb fork`, a second message steered in while an earlier one still waits disappears: `dispatch_interject_on_inner` paints
nothing when `has_earlier_steer`, and shows only a toast. A sent message must always be on screen: waiting, sent, or
refused.

You own `dispatch_interject_on_inner` in {PAGER}/app/dispatch/interject.rs, `handle_interjection` in
{PAGER}/app/acp_handler/mod.rs and the `InterjectFailed` arm in {PAGER}/app/dispatch/task_result.rs.

# Changes
- With an earlier steer waiting, add the message to the list above the prompt at once: call
  `app.push_optimistic_prompt_echo(session_id, &interjection_id, &text, "steer")`, then copy `shared_prompt_queue` into
  `agent.shared_queue`, as `push_server_queue_echo` does. `apply_queue_changed` already replaces such an echo with the
  agent's own row by id, or by kind and text. The `agent` borrow must end before `app` is used. Draw syncs the pane.
- The order in the chat stays as it is: the message is painted in the chat when the agent reports it delivered.
- `handle_interjection`: when a delivered message has an echo with its id, remove the echo from
  `optimistic_prompt_echoes`, `shared_prompt_queues` and `agent.shared_queue`, then paint the row, so it is never in both
  places and never stays behind as waiting.
- `InterjectFailed`: remove the same echo. The text already goes back to the local queue. Replace the toast with
  "Message not sent: <error>. It is back in the queue."
- The toast on sending says "Message waiting" when an earlier one waits, and stays "Interjection sent" otherwise.
- Use one small helper for the three removals, beside `retire_optimistic_echo` in dispatch/queue.rs, and give the full
  path at each call.
""",
)

# ---------------------------------------------------------------- steer

STEER = edits(
    "steer",
    src(f"{PAGER}/app/agent_view/role.rs", (14, 145), (180, 207))
    + src(f"{PAGER}/app/agent_view/subagent_messages.rs", (83, 185), (346, 373)),
    f"""
# Goal
Open a subagent and message it directly, in its own chat box. Where the agent offers no way in, the view says so and
names the way to message other running agents instead. Nothing is ever passed on by the main agent.

You own {PAGER}/app/agent_view/role.rs.

# What is known
- Pi and Grok children have a route and a message box today: `ChildMessageRoute::ChildSession` and `Address`.
- Claude children have none. claude-agent-acp 0.115.1 accepts `session/prompt` and `_session/steering` for root sessions
  only, and the Agent SDK's `Query` has no call that names a running subagent.

# Changes
- A Claude child that comes with an `agent_address` takes messages over it, like any other agent, so a later adapter
  works without another change here. Without one it stays `Refused`.
- `CLAUDE_CHILD_NOTICE`: "Claude takes no messages for a subagent. Ctrl+\\\\ lists every running agent you can message."
- `OTHER_CHILD_NOTICE`: "This agent takes no messages. Ctrl+\\\\ lists every running agent you can message."
  In Rust source each of these has one escaped backslash: `Ctrl+\\\\`.
- `for_nested_spawn` keeps passing a refusal down only while the nested child has no address of its own, as today.
- Update the comments that explain these cases.

# For the integrator
Say that the main chat must name the key that opens a running subagent while one runs (Down from an empty prompt), that
`role_tests.rs` checks the old notices, and that the message box needs a check with a real Pi subagent.
""",
)

TASKS = [COPY_CURSOR, COPY_KEYS, SCROLL, GLASS, CHAT_MODEL, CHAT_MARKER, CHAT_MESSAGE, STEER]
