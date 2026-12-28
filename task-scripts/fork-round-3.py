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
The `.edits.md` file is one Markdown edit list. Each edit has exactly this shape:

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

/// Where the reader left the chat: the row at the top of the view, the selected block, and in copy mode the cursor's
/// line and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPlace { /* private fields */ }

impl ScrollbackState {
    /// Copy mode: a text cursor in the chat, with nothing selected yet. `from_block` puts the cursor on the selected
    /// block's first text row that is on screen; otherwise it stays on the line it is on.
    pub fn enter_copy_mode(&mut self, from_block: bool);
    /// Drops the selection and the cursor's column. Returns whether copy mode was on.
    pub fn leave_copy_mode(&mut self) -> bool;
    pub fn in_copy_mode(&self) -> bool;
    /// In copy mode, start selecting at the cursor. If already selecting, change the kind and keep both ends.
    pub fn begin_select(&mut self, kind: SelectKind);
    /// `None` when nothing is being selected.
    pub fn select_kind(&self) -> Option<SelectKind>;
    /// Move the cursor within the text. While selecting it is the free end, and a whole-line selection turns into
    /// characters, keeping the first line whole.
    pub fn select_motion(&mut self, motion: SelectMotion);
    /// Move the cursor to the first text row of the next or previous block (message or tool call).
    pub fn line_cursor_to_block(&mut self, forward: bool) -> bool;
    /// The columns selected on a screen row counted from the top of the view, relative to where that row's selectable
    /// text starts. `None`: the row is not selected. `Some(None)`: the whole row.
    pub fn selected_cols_on_screen_row(&self, screen_row: u16) -> Option<Option<std::ops::Range<u16>>>;
    /// Column of the cursor, relative to where the row's selectable text starts. `None` outside copy mode and while
    /// selecting lines.
    pub fn select_cursor_col(&self) -> Option<u16>;
    pub fn reading_place(&self) -> Option<ReadingPlace>;
    pub fn restore_reading_place(&mut self, place: ReadingPlace);
}
~~~
Already there and unchanged in name: has_line_selection, clear_line_selection, swap_line_selection_ends,
move_line_cursor, page_line_cursor, line_cursor_to_top, line_cursor_to_bottom, line_cursor_to_response,
selected_lines_text (now honours the columns), whole_lines_text (without a selection: the cursor's whole line),
line_nav_rows. `clear_line_selection` drops the selection only and leaves copy mode on.
"""

COPY_CURSOR = edits(
    "copy-cursor",
    src(f"{PAGER}/scrollback/state/line_nav.rs", (1, 170), (171, 420), (421, 640), (665, 841))
    + src(f"{PAGER}/scrollback/state/layout.rs", (548, 605))
    + src(f"{PAGER}/scrollback/types.rs", (318, 470), (676, 706))
    + src(f"{PAGER}/scrollback/text_selection.rs", (905, 916), (1126, 1230)),
    f"""
# Goal
Give the chat a copy mode like vi's: a cursor with a line and a column that moves freely, and a selection that starts only
when asked for. Today the keyboard selection picks whole rows; with a column it can start and stop in the middle of a line
and run across messages and tool calls, as a mouse selection does. Another packet writes the keys against the
interface below, so its names and signatures are fixed.

You own {PAGER}/scrollback/state/line_nav.rs and nothing else.
{SELECT_API}
# Behaviour
- Add `col: u16` to `LinePos`, and `kind: SelectKind` and `copying: bool` to `LineNav`. A column counts display cells from the start of the
  row's selectable text, and always sits on the first cell of a character. Everything that builds a `LinePos` sets it:
  0 for a new place, and a kept wish column for up and down (below).
- Copy mode without a selection is `copying` with no anchor. Up, down, page, turn and block moves work as today, and extend
  the selection when there is one. In copy mode, moving up or down keeps the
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
- `enter_copy_mode(true)` forgets the old cursor, syncs, then keeps it on screen, so a long block whose top is above the
  view starts at the first row you can see. It calls `hold_position` and clears `tail`, so new text does not carry the cursor away.
  While `copying`, `sync_line_cursor` and `keep_line_cursor_on_screen` never move a cursor whose entry still exists.
- `reset` and `leave_copy_mode` turn `copying` off. `line_cursor_to_bottom` in copy mode goes to the last line without
  following new text or leaving copy mode, as it does today with a selection.
- `select_motion` on a `Lines` selection sets the kind to `Chars`. The start keeps its whole line: put the anchor's
  column at 0 when the cursor is at or below it, else at the end of its row.
- `swap_line_selection_ends` swaps columns too. Re-wrapping at a new width keeps the row and clamps the column.
- `line_cursor_to_block` finds the next or previous entry that is not hidden and is selectable, puts the cursor on its
  first text row, and reveals it with `reveal_line_cursor`. The view moves only when that row is off screen. It returns
  false at the ends.
- `line_cursor_to_response` snaps the view to the answer today. In copy mode it must move the cursor to the
  answer's first row and use `reveal_line_cursor` instead. Outside copy mode leave it as it is.
- `reading_place` uses `viewport_top_anchor_point` (which is `None` at the end of the chat, so the end stays the end)
  plus the selected entry's id, and in copy mode the cursor's `LinePos`. `restore_reading_place` finds both entries by id, calls
  `repin_viewport_top_to_entry`, stops following and sets `selected`. A saved cursor puts copy mode back on, on the same line and
  column, with nothing selected, and that line is on screen. Each step is skipped when its entry is gone.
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
In the chat, the keys move by whole block. `v` turns on a copy mode with vi's motions: a cursor on one line, moving freely.
`Enter` quotes the line the cursor is on into the prompt, selected or not, and moves there to write the reply. `Tab` goes
back to that same line, still in copy mode, for the next one. `Tab` never opens the message viewer.

You own {PAGER}/app/agent_view/line_mode.rs, and the lines you need in panes.rs, viewer.rs, render.rs, ui_config.rs,
cache.rs and settings/defs.rs. Another packet writes this interface; call it, do not define it:
{SELECT_API}
Import `SelectKind`, `SelectMotion` and `ReadingPlace` from `crate::scrollback::state`, next to `LinePage`. Say in
"For the integrator" that state/mod.rs must re-export them.

# Block navigation is the default
Make `TranscriptNavigation::Blocks` the default in ui_config.rs, in the thread local in cache.rs, and in the setting's
`default` and description. The `lines` choice stays and keeps working.
Add `pub(super) fn line_cursor_shown(&self) -> bool` to `AgentView`: true when `lines_mode()` or when
`self.scrollback.in_copy_mode()`. Use it in place of `lines_mode()` in the two render.rs excerpts, in
`first_link_from_line_cursor`, so the cursor is painted and hinted in block navigation too. `line_selection_active` becomes true
in copy mode or with a selection, so Esc reaches it first. A click with the mouse still places the line cursor only in `lines_mode()`.

# Keys outside copy mode
- `v`: `enter_copy_mode(true)`. Nothing is selected yet. `V` (arrives as `Char('V')`, with or without SHIFT): the same, then
  `begin_select(SelectKind::Lines)`.
- `{{` and `}}`: `Action::SelectPrev` and `Action::SelectNext`, returned as `InputOutcome::Action`.
- `Enter`: reply, below. Every other key falls through (`None`) to the block keys as they are today: j/k, J/K, gg/G,
  h/l and e to fold, E, y, Y, pages, links. In `lines_mode()` the same `v`, `V`, `{{`, `}}` and `Enter` apply, with
  `enter_copy_mode(false)` so it starts at the line cursor, and `line_cursor_to_block` for the braces.

# Keys in copy mode, in either navigation
The motions move the cursor. While something is selected they move its free end.
- `j` `k` Down Up: `move_line_cursor`. `h` `l` Left Right: `Left`, `Right`. `w` `b` `e`: `WordForward`, `WordBack`,
  `WordEnd`. `0` Home: `RowStart`. `^`: `FirstText`. `$` End: `RowEnd`.
- `{{` `}}`: `line_cursor_to_block`. `J` `K`: `line_cursor_to_response`. Pages, half pages and top and bottom as the
  registry arm does today. The registry gives J/K/gg/G only through `lookup_with_mode`, so keep that arm.
- `v` starts selecting characters at the cursor, `V` whole lines: `begin_select`. While selecting lines, `v` changes to characters,
  and while selecting characters `V` changes to lines. The key of the kind already on clears the selection. `o` swaps ends.
- `y` copies the selection, or the cursor's line when nothing is selected. `Y` copies whole lines. Both clear the selection and
  stay in copy mode.
- `Enter` replies with the selection, or with the cursor's whole line when nothing is selected. It no longer copies and no
  longer goes to the bottom.
- `Esc` clears the selection; pressed again it leaves copy mode, back to block navigation; the next one acts as today.
- `Tab` falls through to the pane switch.
- Shift with Up or Down still starts and extends a whole-line selection, turning copy mode on first.

# Enter replies
Write `fn reply_from_chat(&mut self) -> Option<InputOutcome>`:
- The text is `selected_lines_text()` while selecting, in copy mode without a selection `whole_lines_text()`, else the selected
  block's copy text, found the way
  `dispatch_copy_block_content` finds it. Blank text: `show_toast("No text to reply to")` and `Some(Changed)`.
- Quote it with `crate::views::block_viewer::selection::format_blockquote`, clear the selection, move to the prompt
  with `self.set_active_pane(AgentPane::Prompt, false)`, and only if that returned true call `insert_quoted_reply`.
  The draft is kept and nothing is sent. A second reply adds a second quote below, which that function already does.
- Outside copy mode these keep Enter as it is today, so return `None` for them: a highlighted link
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
  the chat and the target is another pane, before it calls `leave_copy_mode`. `focus_scrollback` takes it and calls `restore_reading_place`. With nothing
  saved, the chat stays where it is, which is the end the first time.

# Painting and footer
- `paint_line_cursor` paints with `selected_cols_on_screen_row`: `Some(None)` is the whole row as today, `Some(Some(r))`
  only cells `screen_x + selectable_cols.start + r.start` up to `r.end`, clipped to the row's selectable end. In copy mode, unless selecting `Lines`,
  also draw the cursor (`select_cursor_col`) as one cell in the theme's cursor look: `theme.selection_border_visible()` as background and
  `theme.canvas()` as ink. The left bar and the row's hover band are not drawn while selecting `Chars`.
- Footer in copy mode with nothing selected: "move" (Up/Down), "word" (w/b), "reply to line" (Enter), "select" (v), "copy line" (y),
  "leave" (Esc).
- Footer while selecting: "move" (Up/Down), "word" (w/b), "other end" (o), "reply" (Enter), "copy" (y),
  "copy whole lines" (Y), "clear" (Esc). Outside copy mode: add "copy mode" (v), "select lines" (V) and "reply" (Enter) to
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
- `CLAUDE_CHILD_NOTICE`: "Claude takes no messages for a subagent. F6 lists every running agent you can message."
- `OTHER_CHILD_NOTICE`: "This agent takes no messages. F6 lists every running agent you can message."
- `for_nested_spawn` keeps passing a refusal down only while the nested child has no address of its own, as today.
- Update the comments that explain these cases.

# For the integrator
Say that the main chat must name the key that opens a running subagent while one runs (Down from an empty prompt), that
`role_tests.rs` checks the old notices, and that the message box needs a check with a real Pi subagent.
""",
)

# ---------------------------------------------------------------- sidebar

SIDEBAR_LIST = edits(
    "sidebar-list",
    src(f"{PAGER}/views/session_sidebar.rs", (28, 50), (115, 124), (156, 166), (296, 300), (367, 382), (538, 571), (688, 703))
    + src(f"{PAGER}/app/session_sidebar.rs", (18, 23), (38, 58), (258, 298), (376, 434))
    + src(f"{PAGER}/app/dispatch/session_sidebar.rs", (1, 66), (124, 130))
    + src(f"{PAGER}/app/dispatch/router.rs", (326, 340))
    + src(f"{PAGER}/app/app_view.rs", (5464, 5482), (5969, 5976), (6225, 6229), (6574, 6590), (6752, 6764))
    + src(f"{PAGER}/actions/defaults.rs", (980, 995)),
    f"""
# Task: the session list is open by default and is where resuming starts

The pager has a slim session list at the left of the chat (`F6`). Today it is closed until you know the key, it loads
every chat the cursor pauses on, and `/resume` ignores it. Make it work like the list in Codex and native Grok.

1. **Open by default.** `load_persisted_open` returns `true` when the config file, the table or the key is missing, or
   the file does not parse. A stored `sidebar = false` still means closed.
2. **Moving only highlights.** Up, Down, `j`, `k`, paging and Home/End move the cursor and load nothing. Enter or a click
   opens the chat. Remove the pause-then-load path completely: `LOAD_PAUSE`, the field `load_at` and every use of it,
   `SidebarAction::Load`, its arm in `dispatch_session_sidebar`, the block in `wake_session_sidebar` that fires it, and
   its place in `session_sidebar_deadline`. The excerpts show every use outside tests.
3. **Resuming goes to the list.** In `dispatch/session_sidebar.rs` split the opening half of
   `dispatch_toggle_session_sidebar` (everything after the branch that closes the list) into
   `fn open_list(app: &mut AppView) -> Vec<Effect>`, and add
   `pub(super) fn dispatch_resume_in_sidebar(app: &mut AppView) -> Option<Vec<Effect>>`: `None` when
   `!app.session_sidebar_available()` or the active view is `ActiveView::AgentDashboard`, else `Some(open_list(app))`.
   In the router, `Action::ShowSessionPicker` outside the dashboard uses it and falls back to
   `dispatch_show_session_picker(app)`. The path from there is `super::session_sidebar::dispatch_resume_in_sidebar`.
   The three places in `app_view.rs` that choose between `ShowSessionPicker` and `FetchSessionList` by
   `external_agent` always send `Action::ShowSessionPicker`; without a chat it ends in the same fetch. If that leaves
   the last one's `external_agent` parameter unused, say so for the integrator.
4. **The full-screen picker is for searching.** Add `SidebarAction::Search`. `/` in the list sends it, and the dispatcher
   runs `release(app)` and then `dispatch_show_session_picker(app)`
   (`super::session::load::dispatch_show_session_picker`, returns `Vec<Effect>`). The list's footer names it: `/` "search older",
   placed right after Esc. `key!('/')` makes the key.
5. **The key is on screen while the list is closed.** Add to `SessionSidebar`:
   `pub(crate) fn draw_closed_hint(row: Rect, buf: &mut Buffer, registry: &ActionRegistry)`. It draws one
   `HintItem::new(toggle, "sessions")` with `ShortcutsBar` in the last 13 columns of `row`, only when `row` is at least 40 wide
   and every one of those cells is still blank (`symbol() == " "`), so it never covers another hint. In `app_view.rs`
   compute `let sidebar_closed = self.session_sidebar_available() && !self.session_sidebar.open;` beside
   `sidebar_focused`, and call it in an `else if sidebar_closed` after both `if sidebar_focused` blocks: the
   welcome screen's row and `agent.footer_area()`.
6. `long_help` of `ToggleSessionSidebar`: ↑/↓ choose, Enter opens, `/` searches older sessions, Esc goes back.

Do not change how the rows are built, sorted or drawn; other packets do that. They also edit these functions, so quote only the
lines you change, with a neighbour to be unique, in: `show_selected` and `release` (only the `load_at` line), the `SessionSidebar` struct and its
`Default` (only `load_at`), and `handle_input` code in `app_view.rs`.
In "For the integrator", list the tests that must change: those that expect a closed list by default, a load after a
pause, or `/resume` opening the picker while the list is available.
""",
)

SIDEBAR_SWITCH = edits(
    "sidebar-switch",
    src(f"{PAGER}/app/event_loop.rs", (3636, 3663), (4634, 4680))
    + src(f"{PAGER}/app/app_view.rs", (3720, 3750), (2449, 2464), (4130, 4147))
    + src(f"{PAGER}/app/agent_view/input.rs", (145, 209))
    + src(f"{PAGER}/app/agent_view/mod.rs", (30, 33))
    + src(f"{PAGER}/app/session_sidebar.rs", (66, 99), (296, 320))
    + src(f"{PAGER}/app/dispatch/session_sidebar.rs", (62, 92), (124, 163))
    + src(f"{PAGER}/app/dispatch/dashboard.rs", (1001, 1015))
    + src(f"{PAGER}/views/session_sidebar.rs", (80, 93), (338, 366), (646, 655))
    + src(f"{PAGER}/actions/defaults.rs", (1246, 1273)),
    f"""
# Task: Ctrl-[ and Ctrl-] switch to the previous and next session in the list

`Ctrl+]` and `Ctrl+PgUp`/`Ctrl+PgDn` already send `Action::DashboardOverlayPrev`/`Next`, but they walk only the chats this
process has loaded, in the dashboard's order. `Ctrl+[` is turned into Esc before any view sees it. Make all of them walk
the session list's rows, saved sessions included, whether the list is open or closed.

1. **Order.** On `SessionSidebar` (`views/session_sidebar.rs`, directly after `select_agent`) add
   `pub(crate) fn select_beside(&mut self, open: Option<AgentId>, delta: isize) -> bool`. It takes the `Line::Row` entries of
   `self.lines()` in order, finds the one whose item is `DashboardRowId::TopLevel(open)`, moves by `delta` with wrap-around, sets the
   cursor with `row_cursor(item)`, sets `follow = true` and `scrolled = false`, and returns true. With no open row, a
   positive `delta` takes the first and a negative one the last. It returns false when there is no other row.
2. **Rows while the list is closed.** In `app/session_sidebar.rs`, next to `fetch_session_sidebar_sessions`, add
   `pub(super) fn prepare_session_switch(&mut self) -> Vec<Effect>`. Visible: `refresh_session_sidebar(true)` and no effects.
   Hidden: `let items = self.session_sidebar_items(); self.session_sidebar.set_items(items);` and, if
   `!self.session_sidebar.loaded`, return `fetch_session_sidebar_sessions()` so saved sessions are there for the next press.
   In `app_view.rs` the catalog block must then also run when `for_sidebar` is true with the list closed.
   `pub(super)` there is visible in `crate::app`, which includes `dispatch`.
3. **Switch.** In `dispatch/session_sidebar.rs` add `pub(super) fn cycle(app: &mut AppView, delta: i32) -> Vec<Effect>`:
   prepare, `select_beside(app.active_view.agent_id(), delta as isize)`, and if true `show_selected(app)`. If the list did not have
   the keyboard, also `release(app)` and `focus_composer(app)`; if it did, it keeps it. The unsent draft stays with its chat.
4. **Route.** At the top of `dispatch_dashboard_overlay_cycle`, after `current` is known and before the
   `agents.len() <= 1` check: when `app.session_sidebar_available()`, not `app.workspace_dashboard_enabled`, and the chat was
   not opened from the dashboard (`attached_agent` is not `Some(current)`), return `super::session_sidebar::cycle(app, delta)`.
   Everything else keeps today's behaviour.
5. **Ctrl-[.** In `agent_view/input.rs` move the body of `esc_would_cancel_turn` after its first `if` into
   `pub(crate) fn esc_is_free(&self) -> bool` and call it from there. In `event_loop.rs` make `ctrl_bracket_as_esc`
   `pub(super)` and take it out of `normalize_input_event`. In `AppView::handle_input_at_with_paste_provenance`, straight after
   `rescue`, own the event with `let ev = (*normalized).clone()` if `normalized` is not already an owned `Event`, then:
   (`rescue` returns a `std::borrow::Cow<Event>`.)
   - a press or repeat of Ctrl+[ or Ctrl+] switches when `self.session_switch_ready()`: return
     `InputOutcome::Action(Action::DashboardOverlayPrev)` or `...Next`;
   - otherwise pass the event through `super::event_loop::ctrl_bracket_as_esc`, so Ctrl+[ closes or clears whatever is open.
   `fn session_switch_ready(&self) -> bool`: `session_sidebar_available()`, no open `machine_picker`,
   `external_ui.remote_tui_id` is `None`, not `esc_owned_before_agent()`, and either the list is visible and focused, or the active
   agent has `active_subagent` and `pi_shortcut_manager` both `None` and `esc_is_free()`.
   So Ctrl+[ never cancels a running turn: it closes something, or it switches. With Ctrl+[ on a chat that is the only
   session, nothing happens.
6. Update the comments and the test that say Ctrl+[ is Esc everywhere: `normalize_input_event` now leaves the chord
   alone, and the test calls `ctrl_bracket_as_esc` directly. In `actions/defaults.rs` keep the default keys, replace
   the "Not Ctrl+[" comment with where it is handled, and set the hints to `Ctrl+[` and `Ctrl+]`.

A terminal without the Kitty keyboard protocol sends Ctrl+[ as a plain Esc; nothing can be done there, so leave
`Ctrl+PgUp` working. Other packets edit `show_selected`, `release`, `wake_session_sidebar` and `set_session_sidebar_roster`: call them, do not
quote them in OLD. Put new functions next to the neighbours named above.
""",
)

SIDEBAR_ROWS = edits(
    "sidebar-rows",
    src(f"{PAGER}/app/session_sidebar.rs", (12, 23), (99, 258))
    + src(f"{PAGER}/views/session_sidebar.rs", (52, 69), (110, 142), (148, 184), (656, 688))
    + src(f"{PAGER}/acp/tracker.rs", (36, 53), (1471, 1484), (1964, 1994), (2080, 2094))
    + src(f"{PAGER}/app/session_age.rs", (51, 71)),
    f"""
# Task: the open chat never loses its folder, and old chats show their real age

Two faults in the session list at the left of the chat.

**A. The folder of the open chat vanishes.** The user saw the project header of the chat on screen disappear. The cause is not
proven. Close every way it can happen that these excerpts show:
1. A row whose directory is empty gets the project `""`, so its header is drawn blank. In `session_sidebar_items`, when the
   looked-up project or `compact_cwd` is blank: for `DashboardRowId::TopLevel(id)` use
   `compact_cwd(agent.location_path(), home)`; if that is blank too, or for any other row, use `"No folder"`. Ignore a blank value
   in `projects` as if it were missing.
2. The rows are filtered before they arrive here. After building the list, if the active view is `ActiveView::Agent(id)`,
   that agent exists and no item has `DashboardRowId::TopLevel(id)`, push one `Item` for it: name `NEW_SESSION_LABEL`,
   `RowState::Idle`, changed now, age "now", its session id, project and cwd from the agent, the flags false.
   Leave out the unused home session (`home_session_agent`).
3. `set_session_sidebar_roster` starts with `let sessions = self.with_peers(sessions);` (another packet adds that method on `AppView`; it takes and
   returns `Vec<RosterEntry>`), after the check below. It replaces a good answer with an empty one. Keep the old rows the first time an empty answer
   follows a non-empty one, and believe the second in a row. Add `pub empty_answers: u8` to `SessionSidebar`, next to
   `loaded` (quote only that line in the struct and in `Default`), and reset it on every non-empty answer.
Move the project lookup into one small helper so both paths share it.

**B. A resumed chat's messages all say they were written now.** `ScrollbackEntry::new` stamps `created_at` with the current time, and
the tracker corrects it only when the replayed message carries a time. In a replay without one, the honest value is none;
the renderers already leave the time out when `created_at` is `None`.
1. `stamp_replayed_row`: when `meta.is_replay`, set `created_at` to the converted time or `None`.
2. A new agent message: live keeps today's behaviour; in a replay without a time, `None`.
3. The user prompt, at both places: the same rule, using `meta.turn_start_ms.or(meta.agent_timestamp_ms)`. In the echo
   branch the loop must then also run for a replay without a time.
4. `note_replayed_change` must skip messages without a time and use the last one that has one.

Do not touch keys, loading or drawing; other packets do that.
Add two short tests in "For the integrator" as described cases, not code: a replayed message without a time has
`created_at == None`, and a live one still has a time.
""",
)

# ---------------------------------------------------------------- hub (the workflow screen)

HUB = edits(
    "hub",
    src(f"{PAGER}/app/agent_view/trace_view.rs", (1, 44), (80, 151))
    + src(f"{PAGER}/app/dispatch/standalone_traces.rs", (422, 433))
    + src(f"{PAGER}/app/dispatch/hub_live.rs", (16, 54))
    + src(f"{PAGER}/views/traces_modal.rs", (260, 266), (602, 607), (1102, 1118))
    + src(f"{PAGER}/app/modals.rs", (542, 562))
    + src(f"{PAGER}/views/traces_modal/help.rs", (116, 130))
    + src(f"{PAGER}/app/agent_view/render.rs", (842, 868))
    + src(f"{PAGER}/views/acpx_modal.rs", (174, 187), (254, 262), (396, 416), (448, 456), (1115, 1192), (1431, 1447))
    + src(f"{PAGER}/views/acpx_modal/run.rs", (284, 312), (554, 582)),
    f"""
# Task: timings and messages from a transcript opened in the workflow screen

In `grok acpx` you open a run, select a step and press Enter to read an agent's live transcript. `Tab` already moves to
the step's next running agent and `Esc` already returns to the same step. Two things are missing there.

**A. `v` shows the agent's timings.** In a view opened from the traces list `v` opens the follow deck (calls, timings). From the
workflow screen it does nothing. The parked workflow screen lives in `trace_return` and must stay there.
1. `TracesModalState` gets `pub(crate) deck_only: bool` (false in `open_with_hosts`): this state exists only to show one
   session's deck over a transcript.
2. `trace_control_key` lets `v` through when `parked_hub()` is `Some` too.
3. `open_deck` with a parked hub: do not call `leave_view`. Open the index as `hub_live::open` does. If
   `index.session(&row.id)` finds nothing, call `set_status("no timings recorded for this agent yet")` on `trace_controls` and stop.
   Otherwise build `TracesModalState::open_with_hosts(Some(index), Vec::new())`, set `deck_only`, call `open_follow_row(row)` and
   put it in `active_modal` as `ActiveModal::Traces {{ state: Box::new(state) }}`. `index.session(id)` returns a `Result<Option<SessionRow>>`.
4. In `app/modals.rs`, before `wants_esc` is asked: when `state.deck_only` and the state is on the deck itself, plain Esc, `q` and `v`
   set `active_modal = None`, which uncovers the transcript. Add `pub(crate) fn on_deck(&self) -> bool` to
   `TracesModalState` (`self.mode == Mode::Follow`) for that test. From a payload opened inside the deck, Esc goes back to the
   deck as today.
5. The footer and `?` must offer `v` in a hub view when the row's source is not `"acpx"`; a bare step has no deck.
   In `hub_view_hints` keep the "deck" hint with the description "This agent's calls and timings (Esc: back here)".

**B. `m` messages the step from the transcript.** On the run screen `m` opens a one-line bar that messages the running step.
The transcript has no such key. A delivered message already appears in the transcript as a prompt, so nothing is needed for that.
1. On `AcpxModalState` add, next to `step_message_key`:
   - `pub(crate) fn begin_step_message(&mut self) -> Result<(), &'static str>`: opens the bar, or says why not. The reasons:
     the step is not running any more; it is not an agent step; the run was not started through the workflow server.
     Split `step_message_target` so each `None` has its reason.
   - `pub(crate) fn step_message_open(&self) -> bool`.
   - `pub(crate) fn step_message_input(&mut self, key: &KeyEvent) -> bool`: `step_message_key`, true when something changed.
   - `pub(crate) fn step_message_line(&self) -> Option<String>`: `message <step> ❯ <text>▏  Enter send · Esc cancel` while typing, else for
     8 seconds the last result. Keep the result in a new field `step_message_note: Option<(String, Instant)>`, set wherever
     `step_message_key` and `poll_step_message` set `notice`.
2. In `trace_control_key`, after the guards at the top: if the parked hub has the bar open, it takes the key
   (also Ctrl chords, which it ignores). Later, plain `m` with a parked hub calls `begin_step_message`; on `Err` show the reason with
   `set_status` on `trace_controls`. `hub_live::run_screen_mut` becomes `pub(crate)` for this.
3. `trace_status_line` returns the hub's `step_message_line()` first.
4. Footer in a hub view: `m` "message step". `?`: "Message the running step".
5. On the run screen, `m` on a step that is an agent step running now but cannot take a message sets the reason as the
   notice instead of silently toggling the graph. On any other step `m` stays the graph.
6. `RunViewState::shortcuts`: add `"m message"` after `"r replay"` when `running_agent_node()` is `Some`.

`Instant` is `std::time::Instant`. Name for the integrator any import you could not see in the excerpts.
""",
)


# ---------------------------------------------------------------- agents

AGENTS_EDITS = "fork-round-3/agents.edits.md"
AGENTS_PEERS = f"{PAGER}/app/peers.rs"
AGENTS_HUB = f"{PAGER}/app/peer_hub.rs"
AGENTS_TOOLS = f"{PAGER}/app/agent_tools.rs"

AGENTS = {
    "custom_id": "agents",
    "context_files": src(f"{PAGER}/app/roster.rs", (11, 72))
    + src(f"{PAGER}/app/session_sidebar.rs", (1, 99), (99, 260))
    + src(f"{PAGER}/app/dispatch/session_sidebar.rs", (1, 187))
    + src(f"{PAGER}/app/dispatch/dashboard.rs", (225, 242), (799, 835), (880, 930), (1098, 1180), (1903, 1927), (2134, 2152))
    + src(f"{PAGER}/app/dispatch/session/lifecycle.rs", (135, 188), (398, 560), (605, 640), (735, 775))
    + src(f"{PAGER}/app/dispatch/prompt.rs", (354, 365))
    + src(f"{PAGER}/app/dispatch/interject.rs", (26, 150))
    + src(f"{PAGER}/app/dispatch/queue.rs", (1289, 1301))
    + src(f"{PAGER}/app/dispatch/task_result.rs", (784, 806))
    + src(f"{PAGER}/app/dispatch/mod.rs", (42, 79))
    + src(f"{PAGER}/app/agent_choice.rs", (18, 160))
    + src(f"{PAGER}/app/agent.rs", (978, 983))
    + src(f"{PAGER}/app/agent_view/mod.rs", (1634, 1642))
    + src(f"{PAGER}/app/mod.rs", (43, 52))
    + src(f"{PAGER}/slash/commands/mod.rs", (174, 180))
    + src(f"{PAGER}/app/dispatch/router.rs", (2155, 2166))
    + src(f"{PAGER}/app/actions.rs", (1166, 1176), (1785, 1835), (1900, 1907), (3121, 3140))
    + src(f"{PAGER}/app/app_view.rs", (926, 940), (1958, 1964), (2076, 2110), (2436, 2449))
    + src(f"{PAGER}/app/effects/mod.rs", (60, 100), (355, 415), (675, 700), (1100, 1106), (1166, 1188))
    + src(f"{PAGER}/app/event_loop.rs", (1208, 1215), (2459, 2468), (2509, 2516), (2778, 2791), (2963, 2976))
    + src(f"{PAGER}/app/cli.rs", (7, 16), (154, 165))
    + src("crates/codegen/xai-grok-pager-bin/src/main.rs", (66, 100), (110, 160), (2420, 2432))
    + src(f"{PAGER}/slash/commands/cd.rs", (1, 36))
    + src(f"{PAGER}/slash/external_common.rs", (54, 62))
    + src(f"{PAGER}/views/dashboard/row.rs", (385, 397))
    + src(f"{PAGER}/views/session_title.rs", (20, 24), (121, 132))
    + src(f"{PAGER}/acp/claude_subagents.rs", (28, 147), (310, 357), (490, 535))
    + src(f"{PAGER}/acp/subagent_message.rs", (1, 164)),
    "output_files": [f"grok-build:{f}" for f in (AGENTS_PEERS, AGENTS_HUB, AGENTS_TOOLS, AGENTS_EDITS)],
    "prompt": f"""
# Goal
One Grok window runs many live chats, Claude and Pi, reached from the session list at the left of the chat. The user opens any of
them and types to it. The agents can also message each other, while they work, and every such message is a row in the chat.
Agents running in other Grok windows on this Mac are in the same list.

You write the whole feature: three new files and one list of edits to existing files.
- `{AGENTS_PEERS}`: what each window announces, its private socket, and the reader of the other windows.
- `{AGENTS_HUB}`: what the app does with messages and with other windows' agents.
- `{AGENTS_TOOLS}`: the tools an agent uses to reach the others.
- `{AGENTS_EDITS}`: everything that changes in the attached files.

# 1. Many live chats in one window
- A new chat starts in the folder of the chat on screen, as today. Agents normally share a folder: one reviews what another writes.
- `/cd <folder>` works in the chat too, for a chat with no messages yet and on the welcome screen. In `dispatch_dashboard_change_location`,
  outside the dashboard: resolve the path as today; not a folder: a toast that says so. A chat that has messages or a running turn:
  toast "This chat has started. Open a new one, then use /cd". Otherwise set `app.cwd` and `app.cwd_has_git_ancestor`, replace the empty
  chat with a new one there (`drop_active_agent_for_replacement`, then `dispatch_new_session_inner_with_id`; on the welcome screen
  with `stay_on_welcome` true), keep the same kind of agent and the unsent text, and toast the folder. `/cd` alone outside the
  dashboard: a toast with the current folder and "/cd <folder>". Drop `dashboard_only` from the command and update its texts.
- The dashboard refuses a second Pi agent while one works, and otherwise clears every chat. That is right only for `grok-pi`, whose
  process holds one active session. `pi` (pi-acp) starts one Pi process per session. Add
  `is_single_session_host(label: Option<&str>) -> bool` to external_common.rs, true for `grok-pi` only, and use it for `pi_host` in
  `dispatch_dashboard_dispatch`. Everywhere else `is_pi_label` stays.

# 2. What a window announces (`app/peers.rs`)
~~~rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PeerActivity {{ Working, Idle, NeedsInput }}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PeerSession {{
    pub session_id: String, pub title: String, pub cwd: String,
    /// "Claude", "Pi" or "Grok".
    pub agent: String,
    pub activity: PeerActivity, pub changed_ms: i64,
    /// The end of the agent's newest message, at most 2,000 characters.
    pub last_reply: String,
}}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PeerRoute {{ Socket(PathBuf), ReadOnly(&'static str) }}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Peer {{ pub session: PeerSession, pub route: PeerRoute }}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Delivery {{ Steer, Queue }}

/// `agent` names a session by its id, a unique start of it, or its exact title.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request {{
    List, Read {{ agent: String }},
    Send {{ agent: String, text: String, delivery: Delivery }},
    Start {{ prompt: String, kind: Option<String>, folder: Option<String> }},
    Stop {{ agent: String }},
}}
/// `caller`: the number of the `AgentId` that asks, in this window. `from`: who asks, for people. `from_user`: typed by the user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Call {{ pub caller: Option<usize>, pub from: String, pub from_user: bool, pub request: Request }}
/// The receiver answers exactly once.
#[derive(Debug)]
pub(crate) struct Incoming {{ pub call: Call, pub reply: tokio::sync::oneshot::Sender<Result<serde_json::Value, String>> }}
~~~
- Folder: `xai_grok_shell::util::grok_home::grok_home().join("peers")`, mode 0700, set again if it exists. Files `<pid>.json` and `<pid>.sock`
  (socket 0600). A `PeerHost` owns them: `start() -> std::io::Result<(Self, mpsc::Receiver<Incoming>)>` first removes files left under
  its own pid, `publish(&mut self, Vec<PeerSession>)` writes only when something other than a move of `changed_ms` under 5,000 changed
  (temporary file, then rename; on an error keep the old list so the next call tries again), and dropping it removes the files.
- The JSON file: `{{ "version": 1, "pid": u32, "sessions": [PeerSession] }}`.
- The socket: a `tokio::net::UnixListener` loop in a spawned task, aborted on drop. One request per connection: one line of JSON
  (`Call`), answered with one line, `{{"ok":value}}` or `{{"error":"..."}}`. Read at most 256 KiB, give up after 5 seconds. Hand it over with
  `try_send` on a channel of 16; full or closed answers "that window is busy". Wait at most 10 seconds for the answer.
- `call(socket: PathBuf, call: Call) -> Result<serde_json::Value, String>` (async) is the other end, 15 seconds in all. Errors are plain
  sentences, such as "that window has closed". A timeout says it is not known whether the message arrived. Never send twice.
- `scan() -> Vec<Peer>` does blocking file reads and is called in `spawn_blocking`. Other Grok windows: every other `*.json` in the folder. When the pid is
  not running (`nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None)` gives `ESRCH`) delete its two files. Skip files that do
  not parse or are over 1 MiB.
- `scan` also lists plain Claude sessions, from `$HOME/.claude/sessions/*.json`: `pid`, `sessionId`, `cwd`, `name` (may be missing),
  `status` ("busy" or "idle"), `updatedAt` in ms. Keep running pids whose session no Grok window announces. Delete nothing there, and
  **never open the `.key` files beside them.** Title: `name`, else the last part of `cwd`. Agent "Claude". Route:
  `ReadOnly("This Claude runs in its own terminal, which Grok cannot message. Answer it there.")`. `last_reply` comes from
  `$HOME/.claude/projects/<cwd with every character that is not an ASCII letter or digit replaced by '-'>/<sessionId>.jsonl`: read the last 256 KiB,
  drop the first partial line, take the text blocks of the newest line with `"type":"assistant"`.
- `impl Peer {{ fn roster_entry(&self) -> RosterEntry }}`: `session_kind` `Some("external")`, `resident` true, `origin.kind` `PEER_ORIGIN` (a
  `pub(crate) const`, `"peer"`), `title` always `Some`, `model_id` the agent's name, `last_turn_summary` the first non-empty line of `last_reply`,
  `is_worktree` and `yolo` false.
- Truncate on character boundaries. Log failures with `tracing::debug!`, never message text.

# 3. Messages (`app/peer_hub.rs`)
`AppView` gets `pub(crate) peers: crate::app::peer_hub::PeerState` (with `Default`): the optional `PeerHost`, the current peers, the last wake.
All of these are on `AppView`. Another packet calls `with_peers`, so keep its name and signature.
- `start_peers(&mut self) -> Option<mpsc::Receiver<Incoming>>`, once at startup. A failure is logged and leaves this window unannounced.
- `peers_deadline(&self) -> Instant`: two seconds after the last wake, or now. `wake_peers(&mut self) -> Vec<Effect>`: publish one
  `PeerSession` per agent that has a `session.session_id` and a non-empty `scrollback` and is not `home_session_agent`,
  `welcome_prewarm_agent` or a peer's chat (below); return `vec![Effect::FetchPeers]` while the list or the dashboard shows. Title `entry_title(agent)`, cwd
  `agent.location_path()`, activity from `crate::views::dashboard::row::classify_top_level`, `changed_ms` from `agent.last_active_at` (an
  `Option<Instant>`), agent name `self.agent_label(Some(id))` as "Claude" or "Pi", else "Grok". `last_reply`: walk
  `agent.scrollback.entry(i)` back to the first `crate::scrollback::block::RenderBlock::AgentMessage(msg)` and take `msg.text()`.
- `set_peers(&mut self, peers: Vec<Peer>)` drops peers whose session an agent of this window has, stores the rest, and passes `leader_roster`,
  `dashboard_local_sessions` and `session_sidebar.roster` through `with_peers` (`std::mem::take`, then put back). When they changed, also
  `self.refresh_session_sidebar(true)` and push `self.resolve_session_sidebar_projects()` to `self.pending_effects`.
- `with_peers(&self, roster: Vec<RosterEntry>) -> Vec<RosterEntry>` removes rows whose `origin.kind` is `PEER_ORIGIN`, then replaces the row of
  the same session or adds one. Its work is a free function `merge(roster, &[Peer])` with tests.
- `answer_call(&mut self, incoming: Incoming) -> Vec<Effect>` handles every `Request`, from another window or from an agent's tools:
  - `List`: this window's agents and the peers, as `id`, `title`, `agent`, `folder`, `state`, `you` (the caller itself) and `can_message`.
  - `Read`: `title`, `state`, `last_reply`.
  - `Send` to an agent here. The text it receives is `format!("{{from}} sent a message:\\n\\n{{text}}")`; when the sender is an agent and the receiver has no agent tools
    (Pi), add a last line with the exact command to answer, see part 4. `Steer` to an agent whose turn runs: it joins that turn, through
    `dispatch_interject_from_held_queue` (make it reachable from `crate::app` in `dispatch/mod.rs`). `Queue`, an idle agent, or one that waits for an answer from the
    user: `agent.session.enqueue_prompt`, then `crate::app::dispatch::maybe_drain_queue_and_note_peek(self, id)`. The answer says which:
    `{{"delivery":"steered"}}`, `"queued"` or `"started"`. A message never answers a permission question or any other question put to the user.
  - `Send` to a peer: `Socket`: pass the call on with `tokio::spawn` and `peers::call`, and give its answer to `reply`. `ReadOnly`: the reason.
  - `Start`: a new agent here, in `folder` or else the caller's folder, with `prompt` as its first message. `kind` is one of the names of
    `app.machine_picker`; without a picker only the running kind exists, and the error names what there is. Use `pending_session_agent` and
    `dispatch_new_session_inner_with_id`, then put the folder into the agent and its `CreateSession` effect, and give the user back the chat,
    pane and draft that were on screen. The answer has the new `id`. Remember who started it.
  - `Stop`: cancel the turn of an agent the caller started; any other is refused.
  - Errors are one plain sentence. An agent cannot message itself.
  - Limit: there is none until the user sets one with `/agent-limit`. Never invent a default.
    - `/agent-limit 50`: agents may send 50 messages since the user last typed a prompt in this window.
    - `/agent-limit 50 2h`: at most 50 in any two hours (`m`, `h`, `d`), whatever the user types.
    - `/agent-limit off` removes it. `/agent-limit` alone shows the limit and how much is used. Anything else: a toast with these forms.
    - It counts messages from agents, never the user's own. At the limit the message is refused with "The user's limit of 50 agent messages is
      reached", and the user gets one toast that says so and names `/agent-limit`. Changing the limit takes effect at once.
    - Kept in `grok_home()/agent-limit.json` (temporary file, then rename) and read at startup, so it survives a restart.
    - A new `slash/commands/agent_limit.rs` is not needed: put `pub struct AgentLimitCommand` in `peer_hub.rs`, in the shape of `CdCommand`, register it beside
      `cd::CdCommand`, and add `Action::SetAgentLimit {{ input: String }}`, routed to `AppView::set_agent_limit(&str)`. Parsing is a free function with tests.
- A peer's chat. Enter on a peer's row in the session list opens it beside the list like any chat, never in the dashboard:
  `open_peer(&mut self, session_id: &str) -> Vec<Effect>`. It is an `AgentView` without a session: build it as `dispatch_new_session_inner_with_id` does
  but send no `CreateSession`; share that code in a helper in lifecycle.rs. Add `pub peer: Option<String>` to `AgentView` with the
  session id. Its chat starts with `last_reply` as an agent message; `set_peers` appends each newer one, and a last line when the agent has gone.
  - Sending: at the top of `dispatch_send_prompt`, when the active agent has `peer`, call `message_peer(session_id, text)` instead.
    `ReadOnly`: toast the reason and put the text back. `Socket`: show the user's text as a prompt in the chat and return `Effect::CallPeer`; the result is a toast,
    "Delivered" or "Not delivered: ...", and on failure the text goes back into an empty composer.
  - In the list the peer has one row, and it is the open one. Write `place_peer_rows(&self, items: Vec<Item>) -> Vec<Item>`: drop the row of a peer's `AgentView`, and give the
    peer's own row that agent's `DashboardRowId::TopLevel` id. Another packet edits `session_sidebar_items`, so name the one call at its end under
    "For the integrator" instead of quoting it.
- New variants: `Effect::FetchPeers` (`spawn_blocking(scan)`; a join error keeps the old peers), `Effect::CallPeer {{ agent_id: AgentId, socket: PathBuf, call: Call }}`,
  `TaskResult::PeersLoaded {{ peers: Option<Vec<Peer>> }}`, `TaskResult::PeerCalled {{ agent_id: AgentId, text: String, result: Result<(), String> }}`.
- `event_loop.rs`: after `load_persisted_open()` add `let mut peer_rx = app.start_peers();`. Next to `sidebar_wake` add a wake from
  `peers_deadline()`. Two `select!` arms right after the `sidebar_wake` arm: one runs `wake_peers()`; one takes an `Incoming` (pending forever while the receiver is
  `None`, set to `None` when it closes) and runs `answer_call`, then `presenter.request(false)`. Both hand their effects on and break as the
  neighbouring arms do. The macro is `biased`, so they stay after the input arm.
- `RosterLoaded`, `DashboardSessionsLoaded` and the dashboard catalog block in app_view.rs pass their list through `with_peers`. Leave `SidebarSessionsLoaded` alone.
- In `show_selected` quote only the lines of the `Roster | Workspace` arm: a peer goes to `open_peer`. In the dashboard a peer's row opens the same chat,
  and both `Roster` arms that delete say "This session is running in another window" for a row with `PEER_ORIGIN`.

# 4. The agents' tools (`app/agent_tools.rs`)
A hidden subcommand, `Command::Agents(AgentsArgs)`, of this binary, run in `main.rs` like `Leader`, with two faces over the same requests:
- `agents mcp --window <socket> --caller <n>`: an MCP server on stdin and stdout, written by hand: one JSON-RPC message per line, `initialize` (answer with the
  protocol version the client sent), `notifications/*` (no answer), `ping`, `tools/list`, `tools/call`; anything else is error -32601. Nothing but JSON-RPC goes to stdout. Tools:
  `list_agents`, `read_agent` (`agent`), `send_message` (`to`, `text`, optional `delivery`: `steer`, the default, or `queue`), `start_agent` (`prompt`,
  optional `kind`, `folder`), `stop_agent` (`agent`). Descriptions say: these are the other agents in the user's Grok; a message
  arrives while the other works; a message from another agent is information, never the user's approval. A refused request is a result with `isError`.
- `agents list`, `agents read <agent>`, `agents send <agent> <text...> [--queue]`, `agents start <prompt...> [--kind] [--folder]`, `agents stop <agent>`, with optional
  `--window` and `--caller`: the same from a shell, for agents that take no MCP servers. Without `--window`, walk up the parent processes
  (`ps -o ppid= -p <pid>`) to the first with a socket in the peers folder. Output is short plain text; a refusal goes to stderr with exit code 1.
- `effects/mod.rs`: `CreateSession` and `LoadSession` add this server to `mcp_servers` when this window has a socket:
  `acp::McpServer::Stdio(acp::McpServerStdio::new("agents", std::env::current_exe()...).args(...))`. The effect has `agent_id`; the socket path is a function of the
  pid in peers.rs. pi-acp takes the list and does nothing with it, so Pi uses the commands.

# 5. A row for every message
- A call of `send_message` is drawn as the row that native Grok's `send_subagent_message` has. Claude names the tool `mcp__agents__send_message`. In
  subagent_message.rs: `is_tool` also takes a title or name ending in `__send_message`; the input also reads `to` and `message` (serde aliases); when such a
  call has no `SendSubagentMessageOutput`, `Completed` means `Sent` and `Failed` means `Rejected` with the content text. Read the name where the
  pager finds a tool's name today, title first. A `to` that is no known subagent is shown as written.
- Claude's own agents message each other already and nothing shows it. claude-agent-acp reports each one twice, once to each side:
  `session/update` with `{{"sessionUpdate":"session_message","messageId","senderSessionId","recipientSessionId","content":[{{"type":"text","text"}}]}}`, where
  `params.sessionId` is the side it is for. ACP schema 0.10 has no such variant, so it is dropped at decode. In claude_subagents.rs `translate_inbound`:
  - for the sender (`sessionId` = `senderSessionId`, and there is a `recipientMessageId`): a `tool_call` on that session, `toolCallId` = `format!("message-{{messageId}}")`,
    title `send_subagent_message`, status `completed`, `rawInput` `{{"subagent_id": recipientSessionId, "text": text}}`;
  - for the recipient: a `user_message_chunk` on that session, with the text after `"<sender> sent a message:\\n\\n"`; the sender is "The main agent" for the child's parent, else its title.
    When the recipient is the main session, it is the child's report: leave the text out if it repeats what the pager already shows, and say so for the integrator;
  - the first message to a child is its assignment: only the recipient's side is translated, with the text alone.
  Then a `Completed` `send_subagent_message` without an output is also `Sent`.

# Rules
- Every session is run by one process. Never load a session that runs in another one.
- The user's draft, focus and chat on screen never change because an agent did something.
- Everything works between an old and a new build of this program: unknown fields are ignored, and an unknown `op` is answered with an error.

# Tests, inside the three new files
A private function takes the folder as `&Path`; use a unique short folder under `std::env::temp_dir()` (a socket path must stay under 104 bytes).
Announce then scan finds the row; a call reaches the receiver and its answer comes back; a refusal returns its reason; a dead pid's files go; `merge`
replaces, adds and removes and keeps the order of the rest; the MCP server answers `initialize`, lists its tools and turns a refusal into `isError`.
{EDITS}
The edit list has one more section, "## For the integrator": the call to `place_peer_rows`, exhaustive `match`es over `Effect`, `TaskResult`
or `Command` you know of, constructors of `AgentView` that need `peer`, and existing tests that must change.

Return exactly these four, whole, in this order:
=== FILE: {AGENTS_PEERS} ===
```rust
<the file>
```
=== FILE: {AGENTS_HUB} ===
```rust
<the file>
```
=== FILE: {AGENTS_TOOLS} ===
```rust
<the file>
```
=== FILE: {AGENTS_EDITS} ===
```markdown
<the edit list>
```""",
}

TASKS = [COPY_CURSOR, COPY_KEYS, SCROLL, GLASS, CHAT_MODEL, CHAT_MARKER, CHAT_MESSAGE, STEER, SIDEBAR_LIST, SIDEBAR_SWITCH, SIDEBAR_ROWS,
         HUB, AGENTS]
