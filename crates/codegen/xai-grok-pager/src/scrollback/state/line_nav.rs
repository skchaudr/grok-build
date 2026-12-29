//! Line cursor for the chat: move, select and copy by painted row.
//!
//! A position is an entry plus a row counted from that entry's top, so text arriving above or below never moves it.
//! In copy mode it also has a column, counted in display cells from the start of the row's selectable text.
//! Every painted row is a stop, blank ones included, which is what lets the view follow one row at a time.
//! The block under the cursor is kept in `ScrollbackState::selected`, so folding, opening, links and turn jumps act on
//! the cursor's block without knowing about lines.

use super::nav::response_anchor_in_range;
use super::verb_group::{truncation_header_label, verb_group_header_label};
use super::*;
use crate::scrollback::text_selection::apply_selection_boundary;
use crate::scrollback::types::{
    BlockLine, Selectable, derive_selection_text, grapheme_cells_at, painted_selectable_region,
    slice_display_cols,
};

/// How far below a prompt the upward scroll starts making room for the pinned header that appears above it.
/// Covers the tallest collapsed header plus its gap rows.
const HEADER_LOOKAHEAD: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LinePos {
    id: EntryId,
    /// Rows below the entry's top. Gap rows after an entry count as its own.
    row: usize,
    /// First cell of a character, from the start of the row's selectable text. Read it through
    /// `ScrollbackState::pos_point`, which holds it inside a row that got shorter.
    col: u16,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LineNav {
    cursor: Option<LinePos>,
    /// The end of the selection that stays put.
    anchor: Option<LinePos>,
    /// The selected entry when the cursor was last placed. A different one means something else moved the selection.
    block: Option<EntryId>,
    /// The cursor sits on the last line and stays there while the chat follows new text.
    tail: bool,
    /// Width the rows were counted at.
    width: u16,
    /// What the selection picks. Only means something while there is an anchor.
    kind: SelectKind,
    /// Copy mode is on.
    copying: bool,
    /// The column up and down try to return to after crossing a shorter row.
    wish: Option<u16>,
}

impl LineNav {
    /// Drop the cursor so the next sync puts it on the selected block's first line.
    pub(super) fn forget_cursor(&mut self) {
        self.cursor = None;
        self.tail = false;
        self.wish = None;
    }

    pub(super) fn reset(&mut self) {
        self.forget_cursor();
        self.anchor = None;
        self.copying = false;
    }
}

/// What to paint, as rows counted from the top of the viewport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineNavRows {
    pub cursor: Option<u16>,
    /// First and last selected row on screen.
    pub selection: Option<(u16, u16)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePage {
    Full,
    Half,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SelectKind {
    #[default]
    Lines,
    Chars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMotion {
    Left,
    Right,
    WordForward,
    WordBack,
    WordEnd,
    RowStart,
    FirstText,
    RowEnd,
}

/// Where the reader left the chat: the row at the top of the view, the selected block, and in copy mode the cursor's
/// line and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingPlace {
    /// Entry at the top of the view and the rows of it scrolled past.
    top: (EntryId, usize),
    selected: Option<EntryId>,
    cursor: Option<LinePos>,
    /// Width the cursor's row was counted at.
    width: u16,
}

/// Column limits of a run of rows. The default takes every row whole.
#[derive(Debug, Clone, Copy, Default)]
struct EndCols {
    /// Where the first row starts.
    first: u16,
    /// Where the last row stops, exclusive. `None`: at its end.
    last: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Space,
    Word,
    Other,
}

/// One visible character of a row.
#[derive(Debug, Clone)]
struct RowChar {
    cells: std::ops::Range<u16>,
    class: CharClass,
}

fn row_chars(text: &str) -> Vec<RowChar> {
    let mut chars = Vec::new();
    let mut col = 0;
    while let Some(cells) = grapheme_cells_at(text, col) {
        let class = match slice_display_cols(text, cells.start, cells.end).chars().next() {
            Some(c) if c.is_whitespace() => CharClass::Space,
            Some(c) if c.is_alphanumeric() || c == '_' => CharClass::Word,
            _ => CharClass::Other,
        };
        col = cells.end;
        chars.push(RowChar { cells, class });
    }
    chars
}

/// The text columns are counted in. Padding at the end of a fully selectable row is never copied, so it has no columns.
fn painted_row_text(line: &BlockLine) -> String {
    let text = painted_selectable_region(line);
    if matches!(line.selectable, Selectable::All) {
        text.trim_end().to_string()
    } else {
        text
    }
}

/// The copied text of a row between two columns, and whether that takes in the row's start and its end.
fn row_piece(line: &BlockLine, start: u16, end: Option<u16>) -> (String, bool, bool) {
    let copied = derive_selection_text(line);
    if start == 0 && end.is_none() {
        return (copied, true, true);
    }
    let painted = painted_row_text(line);
    if line.selection_text.is_some() && copied.trim_end() != painted.trim_end() {
        return (copied, true, true);
    }
    // The space painted before code is never copied
    let pad = u16::from(painted != copied && painted.strip_prefix(' ') == Some(copied.as_str()));
    let width = row_chars(&painted).last().map_or(0, |c| c.cells.end);
    let from_start = start <= pad;
    let to_end = end.is_none_or(|end| end >= width);
    if from_start && to_end {
        return (copied, true, true);
    }
    let text = slice_display_cols(&painted, start.max(pad), end.unwrap_or(width));
    (text, from_start, to_end)
}

/// Column a word motion stops at in a row, coming from `col`, or entering the row when `col` is `None`.
fn word_stop(chars: &[RowChar], motion: SelectMotion, col: Option<u16>) -> Option<u16> {
    let class_at = |i: usize| chars.get(i).map(|c| c.class);
    // A word's edge is where the character next to it is of another class
    let neighbour = |i: usize| {
        if motion == SelectMotion::WordEnd {
            class_at(i + 1)
        } else {
            i.checked_sub(1).and_then(class_at)
        }
    };
    let mut stops = chars
        .iter()
        .enumerate()
        .filter(|(i, c)| c.class != CharClass::Space && neighbour(*i) != Some(c.class))
        .map(|(_, c)| c.cells.start);
    if motion == SelectMotion::WordBack {
        stops.rfind(|&stop| col.is_none_or(|col| stop < col))
    } else {
        stops.find(|&stop| col.is_none_or(|col| stop > col))
    }
}

impl ScrollbackState {
    // Queries

    pub fn has_line_selection(&self) -> bool {
        self.line_nav.anchor.is_some()
    }

    /// The rows to paint this frame. Call after [`Self::sync_line_cursor`].
    pub fn line_nav_rows(&self) -> LineNavRows {
        let mut rows = LineNavRows::default();
        let Some(top) = self.painted_top_row() else {
            return rows;
        };
        let Some(cursor) = self.cursor_row() else {
            return rows;
        };
        let painted = self.painted_scroll_offset();
        let header = self.line_header_rows(painted);
        let first = top + usize::from(header);
        let end = top + usize::from(self.viewport_height);
        if first >= end {
            return rows;
        }
        let to_screen = |row: usize| (row - top) as u16;
        if (first..end).contains(&cursor) {
            rows.cursor = Some(to_screen(cursor));
        } else {
            rows.cursor = self.cursor_row_in_header(painted);
        }
        if let Some((from, to)) = self.selected_rows() {
            let from = from.max(first);
            let to = to.min(end - 1);
            if from <= to {
                rows.selection = Some((to_screen(from), to_screen(to)));
            }
        }
        rows
    }

    /// The selected rows' real text, or `None` without a selection.
    pub fn selected_lines_text(&self) -> Option<String> {
        let (from, to) = self.selected_rows()?;
        Some(self.rows_text(from, to, false, self.selected_end_cols()))
    }

    /// Like [`Self::selected_lines_text`], widened to whole unwrapped lines. Without a selection: the cursor's line.
    pub fn whole_lines_text(&self) -> Option<String> {
        let (from, to) = self
            .selected_rows()
            .or_else(|| self.cursor_row().map(|row| (row, row)))?;
        Some(self.rows_text(from, to, true, EndCols::default()))
    }

    pub fn in_copy_mode(&self) -> bool {
        self.line_nav.copying
    }

    /// `None` when nothing is being selected.
    pub fn select_kind(&self) -> Option<SelectKind> {
        self.line_nav.anchor.map(|_| self.line_nav.kind)
    }

    /// The columns selected on a screen row counted from the top of the view, relative to where that row's selectable
    /// text starts. `None`: the row is not selected. `Some(None)`: the whole row.
    pub fn selected_cols_on_screen_row(
        &self,
        screen_row: u16,
    ) -> Option<Option<std::ops::Range<u16>>> {
        let (first, last) = self.line_nav_rows().selection?;
        if !(first..=last).contains(&screen_row) {
            return None;
        }
        if self.line_nav.kind == SelectKind::Lines {
            return Some(None);
        }
        let row = self.painted_top_row()? + usize::from(screen_row);
        let (from, to) = self.selected_rows()?;
        if row != from && row != to {
            return Some(None);
        }
        let cols = self.selected_end_cols();
        let start = if row == from { cols.first } else { 0 };
        let end = cols.last.filter(|_| row == to);
        if start == 0 && end.is_none() {
            return Some(None);
        }
        let end = end.unwrap_or_else(|| {
            row_chars(&self.row_text(row))
                .last()
                .map_or(0, |c| c.cells.end)
        });
        Some(Some(start..end))
    }

    /// Column of the cursor, relative to where the row's selectable text starts. `None` outside copy mode and while
    /// selecting lines.
    pub fn select_cursor_col(&self) -> Option<u16> {
        if !self.line_nav.copying || self.select_kind() == Some(SelectKind::Lines) {
            return None;
        }
        self.cursor_point().map(|(_, col)| col)
    }

    /// Where the reader is, or `None` while the chat follows new text.
    pub fn reading_place(&self) -> Option<ReadingPlace> {
        if self.follow_mode {
            return None;
        }
        let (idx, rows) = match self.viewport_top_anchor_point() {
            Some(top) => top,
            // The very top of the chat has no anchor point of its own
            None if self.scroll_offset == 0 => (self.visible_entry_range().start, 0),
            None => return None,
        };
        Some(ReadingPlace {
            top: (self.entry_id_at(idx)?, rows),
            selected: self.selected.and_then(|i| self.entry_id_at(i)),
            cursor: self.line_nav.cursor.filter(|_| self.line_nav.copying),
            width: self.line_nav.width,
        })
    }

    // Placement

    /// Bring the cursor in line with everything that can move under it: another block was selected, the text grew,
    /// shrank or re-wrapped, or the chat is following new text.
    pub fn sync_line_cursor(&mut self) {
        if self.entries.is_empty() || self.viewport_height == 0 || self.last_width == 0 {
            self.line_nav.reset();
            return;
        }
        self.ensure_layout_cache(self.last_width);
        self.rewrap_line_positions();

        if self.follow_mode {
            self.line_nav.anchor = None;
        }
        let gone = |pos: Option<LinePos>| pos.is_some_and(|p| self.index_of_id(p.id).is_none());
        if gone(self.line_nav.anchor) {
            self.line_nav.anchor = None;
        }
        let lost = self.line_nav.cursor.is_none() || self.cursor_row().is_none();
        let selected = self.selected.filter(|&i| i < self.entries.len());
        let block = selected.and_then(|i| self.entry_id_at(i));
        let block_changed = block.is_some() && block != self.line_nav.block;

        if self.line_nav.copying && !lost {
            // Copy mode's cursor stays put; taking note of the block keeps it from jumping there later
            if block_changed {
                self.line_nav.block = block;
            }
            self.line_nav.tail = false;
            return;
        }

        if self.follow_mode && !self.line_nav.copying {
            let on_last_block = selected.is_none()
                || selected == self.find_last_selectable_in_range(self.visible_entry_range());
            let tail = self.line_nav.tail;
            if (tail && !block_changed) || (on_last_block && (tail || lost || block_changed)) {
                if let Some(last) = self.last_line_row() {
                    self.line_nav.cursor = self.pos_at_row(last);
                }
                self.line_nav.block = block;
                self.line_nav.tail = true;
                return;
            }
        }
        self.line_nav.tail = false;
        if !lost && !block_changed {
            return;
        }
        let row = match selected {
            Some(idx) if self.visible_entry_range().contains(&idx) => {
                self.measure_lines(idx, idx);
                self.entry_top_row(idx)
                    .map(|top| top + self.text_row_bounds(idx).0)
            }
            _ => self.last_visible_line_row(),
        };
        if let Some(row) = row {
            self.put_cursor_at(row);
        }
    }

    /// Carry the cursor along when the view moved without it, as a wheel scroll does. A selection is never dragged,
    /// nor is copy mode's cursor.
    pub fn keep_line_cursor_on_screen(&mut self) {
        if self.line_nav.anchor.is_some() || self.line_nav.tail || self.line_nav.copying {
            return;
        }
        let Some(row) = self.cursor_row() else {
            return;
        };
        let Some((first, last)) = self.visible_line_rows() else {
            return;
        };
        if (first..=last).contains(&row)
            || self.cursor_row_in_header(self.scroll_offset).is_some()
        {
            return;
        }
        self.put_cursor_at(row.clamp(first, last));
    }

    /// Put the cursor on a clicked row, counted from the top of the viewport. Rows of a pinned prompt are left to the
    /// block selection the click made.
    pub fn place_line_cursor_at_screen_row(&mut self, screen_row: u16) {
        self.line_nav.anchor = None;
        if screen_row < self.line_header_rows(self.painted_scroll_offset()) {
            self.line_nav.forget_cursor();
            return;
        }
        let Some(top) = self.painted_top_row() else {
            return;
        };
        let Some(last) = self.last_line_row() else {
            return;
        };
        self.put_cursor_at((top + usize::from(screen_row)).min(last));
    }

    /// Put the cursor `row` rows below the top of entry `idx`.
    pub(super) fn place_line_cursor_in_entry(&mut self, idx: usize, row: usize) {
        if let Some(top) = self.entry_top_row(idx) {
            self.put_cursor_at(top + row);
        }
    }

    // Movement

    /// Move by `delta` rows. The view follows only when the cursor would leave it.
    /// Moving down from the last line scrolls the rest into view and then follows new text, as a scroll does.
    pub fn move_line_cursor(&mut self, delta: isize) {
        self.glide_through(|s| s.move_line_cursor_at_once(delta));
    }

    fn move_line_cursor_at_once(&mut self, delta: isize) {
        self.sync_line_cursor();
        self.keep_line_cursor_on_screen();
        if self.at_end_for(delta) {
            self.push_past_last_line();
            return;
        }
        let Some(target) = self.measured_target(delta) else {
            return;
        };
        let wish = self.wish_col();
        self.hold_position();
        self.put_cursor_at(target);
        self.return_to_wish_col(wish);
        self.reveal_line_cursor(delta < 0);
        self.bump_generation();
    }

    /// Move the cursor and the view together, so the cursor keeps its place on the screen.
    pub fn page_line_cursor(&mut self, down: bool, page: LinePage) {
        self.glide_through(|s| s.page_line_cursor_at_once(down, page));
    }

    fn page_line_cursor_at_once(&mut self, down: bool, page: LinePage) {
        self.sync_line_cursor();
        self.keep_line_cursor_on_screen();
        let rows = match page {
            LinePage::Full => self.page_scroll_rows(),
            LinePage::Half => (self.viewport_height / 2).max(1),
        };
        let delta = if down {
            rows as isize
        } else {
            -(rows as isize)
        };
        if self.at_end_for(delta) {
            self.push_past_last_line();
            return;
        }
        let Some(target) = self.measured_target(delta) else {
            return;
        };
        let (Some(before), Some((top, _))) = (self.cursor_row(), self.viewport_virtual_bounds())
        else {
            return;
        };
        let base = top - self.scroll_offset;
        let wish = self.wish_col();
        self.hold_position();
        self.put_cursor_at(target);
        self.return_to_wish_col(wish);
        self.scroll_offset = (target - base)
            .saturating_add(self.scroll_offset)
            .saturating_sub(before - base)
            .min(self.max_scroll_offset());
        self.reveal_line_cursor(false);
        self.bump_generation();
    }

    pub fn line_cursor_to_top(&mut self) {
        self.glide_through(Self::line_cursor_to_top_at_once);
    }

    fn line_cursor_to_top_at_once(&mut self) {
        self.sync_line_cursor();
        let range = self.visible_entry_range();
        if range.is_empty() {
            return;
        }
        self.hold_position();
        self.scroll_offset = 0;
        self.measure_lines(range.start, range.start);
        if let Some(first) = self.first_line_row() {
            self.put_cursor_at(first);
        }
        self.bump_generation();
    }

    /// The last line. Without a selection, and outside copy mode, this also returns to following new text.
    pub fn line_cursor_to_bottom(&mut self) {
        self.glide_through(Self::line_cursor_to_bottom_at_once);
    }

    fn line_cursor_to_bottom_at_once(&mut self) {
        self.sync_line_cursor();
        if self.line_nav.anchor.is_none() && !self.line_nav.copying {
            self.goto_bottom();
            self.sync_line_cursor();
            return;
        }
        let range = self.visible_entry_range();
        if range.is_empty() {
            return;
        }
        self.hold_position();
        self.measure_around_entry(range.end - 1, self.last_width);
        if let Some(last) = self.last_line_row() {
            self.put_cursor_at(last);
            self.reveal_line_cursor(false);
        }
        self.bump_generation();
    }

    /// Jump to the top of the nearest answer above or below the cursor.
    pub fn line_cursor_to_response(&mut self, forward: bool) -> bool {
        let mut moved = false;
        self.glide_through(|s| moved = s.line_cursor_to_response_at_once(forward));
        moved
    }

    fn line_cursor_to_response_at_once(&mut self, forward: bool) -> bool {
        self.sync_line_cursor();
        let Some(here) = self.cursor_row() else {
            return false;
        };
        let count = self.turns.len();
        for step in 0..count {
            let turn_idx = if forward { step } else { count - 1 - step };
            let Some(range) = self.turns.get(turn_idx).map(Turn::range) else {
                continue;
            };
            let Some(idx) = response_anchor_in_range(&self.entries, range) else {
                continue;
            };
            if !self.visible_entry_range().contains(&idx) || self.is_entry_hidden(idx) {
                continue;
            }
            let Some(top) = self.entry_top_row(idx) else {
                continue;
            };
            let first = top + self.text_row_bounds(idx).0;
            if (forward && first <= here) || (!forward && first >= here) {
                continue;
            }
            if self.line_nav.copying {
                self.put_cursor_on_entry_text(idx);
                return true;
            }
            let Some(target) = self.entry_top_scroll_offset(idx) else {
                continue;
            };
            self.snap_to_response(turn_idx, idx, target);
            self.sync_line_cursor();
            return true;
        }
        false
    }

    /// Move the cursor to the first text row of the next or previous block (message or tool call).
    /// Returns false when there is none.
    pub fn line_cursor_to_block(&mut self, forward: bool) -> bool {
        self.sync_line_cursor();
        let Some(here) = self
            .cursor_row()
            .and_then(|row| self.entry_at_line_row(row))
        else {
            return false;
        };
        let range = self.visible_entry_range();
        let is_stop = |i: &usize| {
            !self.is_entry_hidden(*i)
                && self.find_last_selectable_in_range(*i..*i + 1) == Some(*i)
        };
        let found = if forward {
            (here + 1..range.end).find(is_stop)
        } else {
            (range.start..here).rev().find(is_stop)
        };
        let Some(idx) = found else {
            return false;
        };
        self.glide_through(|s| s.put_cursor_on_entry_text(idx));
        true
    }

    // Copy mode

    /// Copy mode: a text cursor in the chat, with nothing selected yet. `from_block` puts the cursor on the selected
    /// block's first text row that is on screen; otherwise it stays on the line it is on.
    pub fn enter_copy_mode(&mut self, from_block: bool) {
        self.line_nav.copying = false;
        self.line_nav.anchor = None;
        self.sync_line_cursor();
        self.hold_position();
        if from_block {
            self.line_nav.forget_cursor();
            self.sync_line_cursor();
        }
        self.keep_line_cursor_on_screen();
        if let Some(row) = self.cursor_row() {
            // Also selects the cursor's block, which following new text does not do
            self.put_cursor_at(row);
            self.line_nav.copying = true;
        }
        self.bump_generation();
    }

    /// Drops the selection and the cursor's column. Returns whether copy mode was on.
    pub fn leave_copy_mode(&mut self) -> bool {
        self.clear_line_selection();
        let was_on = std::mem::take(&mut self.line_nav.copying);
        self.line_nav.wish = None;
        if let Some(cursor) = self.line_nav.cursor.as_mut() {
            cursor.col = 0;
        }
        if was_on {
            self.bump_generation();
        }
        was_on
    }

    /// In copy mode, start selecting at the cursor. If already selecting, change the kind and keep both ends.
    pub fn begin_select(&mut self, kind: SelectKind) {
        if !self.line_nav.copying {
            return;
        }
        self.sync_line_cursor();
        if self.line_nav.anchor.is_none() {
            self.hold_position();
            self.line_nav.anchor = self.line_nav.cursor;
        }
        self.line_nav.kind = kind;
        self.bump_generation();
    }

    /// Move the cursor within the text. While selecting it is the free end, and a whole-line selection turns into
    /// characters, keeping the first line whole.
    pub fn select_motion(&mut self, motion: SelectMotion) {
        if self.line_nav.copying {
            self.glide_through(|s| s.select_motion_at_once(motion));
        }
    }

    fn select_motion_at_once(&mut self, motion: SelectMotion) {
        self.sync_line_cursor();
        let Some(target) = self.motion_target(motion) else {
            return;
        };
        let Some(row) = self.pos_row(target) else {
            return;
        };
        self.hold_position();
        self.put_cursor_at(row);
        self.set_cursor_col(target.col);
        if self.select_kind() == Some(SelectKind::Lines) {
            self.line_nav.kind = SelectKind::Chars;
            if let Some(anchor_row) = self.line_nav.anchor.and_then(|pos| self.pos_row(pos)) {
                let col = if row >= anchor_row {
                    0
                } else {
                    self.snap_col(anchor_row, u16::MAX)
                };
                if let Some(anchor) = self.line_nav.anchor.as_mut() {
                    anchor.col = col;
                }
            }
        }
        self.show_line_cursor();
        self.bump_generation();
    }

    /// Go back to a place saved by [`Self::reading_place`]. Whatever is gone from the chat is skipped.
    pub fn restore_reading_place(&mut self, place: ReadingPlace) {
        if self.last_width != 0 {
            self.ensure_layout_cache(self.last_width);
        }
        let (top, rows) = place.top;
        if let Some(idx) = self.index_of_id(top) {
            self.hold_position();
            self.measure_lines(idx, idx);
            self.repin_viewport_top_to_entry(idx, rows);
        }
        if let Some(idx) = place.selected.and_then(|id| self.index_of_id(id)) {
            self.hold_position();
            self.selected = Some(idx);
            self.sync_current_turn();
        }
        if let Some(mut pos) = place.cursor
            && let Some(idx) = self.index_of_id(pos.id)
        {
            let (old, new) = (place.width, self.last_width);
            if old != new && old != 0 && new != 0 {
                pos = self.rewrapped(pos, self.entry_area_width(old), self.entry_area_width(new));
            }
            self.measure_lines(idx, idx);
            if let Some(row) = self.pos_row(pos) {
                self.hold_position();
                self.put_cursor_at(row);
                self.set_cursor_col(pos.col);
                self.line_nav.anchor = None;
                self.line_nav.copying = true;
                self.show_line_cursor();
            }
        }
        self.bump_generation();
    }

    // Selection

    /// Returns whether there was a selection.
    pub fn clear_line_selection(&mut self) -> bool {
        let had = self.line_nav.anchor.take().is_some();
        if had {
            self.bump_generation();
        }
        had
    }

    /// Continue the selection from its other end.
    pub fn swap_line_selection_ends(&mut self) {
        self.sync_line_cursor();
        let Some(anchor) = self.line_nav.anchor else {
            return;
        };
        let Some((row, col)) = self.pos_point(anchor) else {
            return;
        };
        self.line_nav.anchor = self.line_nav.cursor;
        self.put_cursor_at(row);
        self.set_cursor_col(col);
        self.glide_through(|s| s.show_line_cursor());
    }

    // Internals

    fn entry_id_at(&self, idx: usize) -> Option<EntryId> {
        self.entries.get_index(idx).map(|(id, _)| *id)
    }

    /// The user took hold of the cursor: stop following new text.
    fn hold_position(&mut self) {
        self.follow_mode = false;
        self.line_nav.tail = false;
    }

    fn put_cursor_at(&mut self, row: usize) {
        let Some(pos) = self.pos_at_row(row) else {
            return;
        };
        self.line_nav.cursor = Some(pos);
        self.line_nav.tail = false;
        self.line_nav.width = self.last_width;
        self.line_nav.wish = None;
        self.line_nav.block = Some(pos.id);
        self.selected = self.index_of_id(pos.id);
        self.sync_current_turn();
    }

    fn entry_top_row(&self, idx: usize) -> Option<usize> {
        self.layout_cache.as_ref()?.virtual_y.get(idx).copied()
    }

    /// The entry that owns a row. Rows are never given to an entry hidden inside a group.
    fn entry_at_line_row(&self, row: usize) -> Option<usize> {
        let start = self.visible_entry_range().start;
        let mut idx = self.entry_at_virtual_row(row)?;
        while idx > start && self.is_entry_hidden(idx) {
            idx -= 1;
        }
        Some(idx)
    }

    fn pos_at_row(&self, row: usize) -> Option<LinePos> {
        let idx = self.entry_at_line_row(row)?;
        let top = self.entry_top_row(idx)?;
        Some(LinePos {
            id: self.entry_id_at(idx)?,
            row: row.saturating_sub(top),
            col: 0,
        })
    }

    /// Row of `pos` in the whole transcript, held inside its entry when the entry got shorter.
    /// A position inside a folded group resolves to the group's header row.
    fn pos_row(&self, pos: LinePos) -> Option<usize> {
        let range = self.visible_entry_range();
        let idx = self.index_of_id(pos.id).filter(|i| range.contains(i))?;
        if self.is_entry_hidden(idx) {
            let shown = (range.start..idx)
                .rev()
                .find(|&i| !self.is_entry_hidden(i))
                .or_else(|| (idx..range.end).find(|&i| !self.is_entry_hidden(i)))?;
            return self.entry_top_row(shown);
        }
        let top = self.entry_top_row(idx)?;
        let end = (idx + 1..range.end)
            .find(|&i| !self.is_entry_hidden(i))
            .and_then(|i| self.entry_top_row(i))
            .unwrap_or_else(|| {
                top + usize::from(self.get_cached_entry_height(idx).unwrap_or(1).max(1))
            });
        Some((top + pos.row).min(end.saturating_sub(1).max(top)))
    }

    fn cursor_row(&self) -> Option<usize> {
        self.pos_row(self.line_nav.cursor?)
    }

    /// Row and column of `pos`, both held inside the text that is there now.
    fn pos_point(&self, pos: LinePos) -> Option<(usize, u16)> {
        let row = self.pos_row(pos)?;
        Some((row, self.snap_col(row, pos.col)))
    }

    fn cursor_point(&self) -> Option<(usize, u16)> {
        self.pos_point(self.line_nav.cursor?)
    }

    /// The painted text of a row. Empty for padding, gaps, borders and a folded group's header.
    fn row_text(&self, row: usize) -> String {
        let text = || {
            let idx = self.entry_at_line_row(row)?;
            let in_entry = row.checked_sub(self.entry_top_row(idx)?)?;
            self.with_entry_lines(idx, |rendered, content_top| {
                let line = in_entry.checked_sub(content_top)?;
                rendered.output.lines.get(line).map(painted_row_text)
            })
            .flatten()
        };
        text().unwrap_or_default()
    }

    /// First cell of the character at `col`, or of the row's last character when `col` is past its end.
    fn snap_col(&self, row: usize, col: u16) -> u16 {
        let text = self.row_text(row);
        match grapheme_cells_at(&text, col) {
            Some(cells) => cells.start,
            None => row_chars(&text).last().map_or(0, |c| c.cells.start),
        }
    }

    fn set_cursor_col(&mut self, col: u16) {
        let Some(row) = self.cursor_row() else {
            return;
        };
        let col = self.snap_col(row, col);
        if let Some(cursor) = self.line_nav.cursor.as_mut() {
            cursor.col = col;
        }
    }

    /// The column up and down should keep. `None` outside copy mode, where there are no columns.
    fn wish_col(&self) -> Option<u16> {
        if !self.line_nav.copying {
            return None;
        }
        self.line_nav
            .wish
            .or_else(|| self.cursor_point().map(|(_, col)| col))
    }

    fn return_to_wish_col(&mut self, wish: Option<u16>) {
        if let Some(col) = wish {
            self.set_cursor_col(col);
            self.line_nav.wish = wish;
        }
    }

    /// Where the selection starts on its first row and stops on its last.
    fn selected_end_cols(&self) -> EndCols {
        if self.select_kind() != Some(SelectKind::Chars) {
            return EndCols::default();
        }
        let anchor = self.line_nav.anchor.and_then(|pos| self.pos_point(pos));
        let (Some(anchor), Some(cursor)) = (anchor, self.cursor_point()) else {
            return EndCols::default();
        };
        let (_, first) = anchor.min(cursor);
        let (last_row, last) = anchor.max(cursor);
        let end = grapheme_cells_at(&self.row_text(last_row), last).map_or(last, |cells| cells.end);
        EndCols {
            first,
            last: Some(end),
        }
    }

    /// Where `motion` takes the cursor. A word motion without a word left goes to the edge of its row.
    fn motion_target(&mut self, motion: SelectMotion) -> Option<LinePos> {
        let (row, col) = self.cursor_point()?;
        let here = self.pos_at_row(row)?;
        let chars = row_chars(&self.row_text(row));
        let last = chars.last().map_or(0, |c| c.cells.start);
        let mut starts = chars.iter().map(|c| c.cells.start);
        let col = match motion {
            SelectMotion::Left => starts.rfind(|&start| start < col).unwrap_or(col),
            SelectMotion::Right => starts.find(|&start| start > col).unwrap_or(col),
            SelectMotion::RowStart => 0,
            SelectMotion::FirstText => chars
                .iter()
                .find(|c| c.class != CharClass::Space)
                .map_or(0, |c| c.cells.start),
            SelectMotion::RowEnd => last,
            SelectMotion::WordForward | SelectMotion::WordBack | SelectMotion::WordEnd => {
                match word_stop(&chars, motion, Some(col)) {
                    Some(stop) => stop,
                    None => {
                        if let Some(pos) = self.word_stop_beyond(here, motion) {
                            return Some(pos);
                        }
                        if motion == SelectMotion::WordBack {
                            0
                        } else {
                            last
                        }
                    }
                }
            }
        };
        Some(LinePos { col, ..here })
    }

    /// Where a word motion stops in the nearest row with text after `from`, or before it for `WordBack`.
    fn word_stop_beyond(&mut self, from: LinePos, motion: SelectMotion) -> Option<LinePos> {
        let down = motion != SelectMotion::WordBack;
        let range = self.visible_entry_range();
        let mut idx = self.index_of_id(from.id)?;
        // Only the entry the motion starts in has rows to leave out
        let mut bound = Some(from.row);
        while range.contains(&idx) {
            if !self.is_entry_hidden(idx) {
                let hit = self
                    .with_entry_lines(idx, |rendered, content_top| {
                        let lines = &rendered.output.lines;
                        let stop_at = |i: usize| {
                            let row = content_top + i;
                            let beyond =
                                bound.is_none_or(|b| if down { row > b } else { row < b });
                            if !beyond {
                                return None;
                            }
                            let chars = row_chars(&painted_row_text(lines.get(i)?));
                            word_stop(&chars, motion, None).map(|col| (row, col))
                        };
                        if down {
                            (0..lines.len()).find_map(stop_at)
                        } else {
                            (0..lines.len()).rev().find_map(stop_at)
                        }
                    })
                    .flatten();
                if let Some((row, col)) = hit {
                    self.measure_lines(idx, idx);
                    let id = self.entry_id_at(idx)?;
                    return Some(LinePos { id, row, col });
                }
            }
            bound = None;
            idx = if down { idx + 1 } else { idx.checked_sub(1)? };
        }
        None
    }

    /// Put the cursor on the first text row of entry `idx`. The view moves only when that row is off screen.
    fn put_cursor_on_entry_text(&mut self, idx: usize) {
        self.hold_position();
        self.measure_lines(idx, idx);
        if let Some(top) = self.entry_top_row(idx) {
            self.put_cursor_at(top + self.text_row_bounds(idx).0);
            self.show_line_cursor();
        }
        self.bump_generation();
    }

    /// Scroll to the cursor if it is off screen. Entries that come into view above it get their exact heights here,
    /// so the next frame's measuring cannot push the cursor out again.
    fn show_line_cursor(&mut self) {
        for _ in 0..4 {
            let Some(row) = self.cursor_row() else {
                return;
            };
            let shown = self
                .visible_line_rows()
                .is_some_and(|(first, last)| (first..=last).contains(&row));
            if !shown {
                self.reveal_line_cursor(false);
            }
            let Some((top, _)) = self.viewport_virtual_bounds() else {
                return;
            };
            let (Some(a), Some(b)) = (self.entry_at_line_row(top), self.entry_at_line_row(row))
            else {
                return;
            };
            if !self.measure_lines(a.min(b), a.max(b)) {
                return;
            }
        }
    }

    fn selected_rows(&self) -> Option<(usize, usize)> {
        let anchor = self.pos_row(self.line_nav.anchor?)?;
        let cursor = self.cursor_row()?;
        Some((anchor.min(cursor), anchor.max(cursor)))
    }

    /// Keep positions on the same text after the terminal's width changed.
    fn rewrap_line_positions(&mut self) {
        let (old, new) = (self.line_nav.width, self.last_width);
        if old == new {
            return;
        }
        self.line_nav.width = new;
        if old == 0 {
            return;
        }
        let (old, new) = (self.entry_area_width(old), self.entry_area_width(new));
        self.line_nav.cursor = self.line_nav.cursor.map(|p| self.rewrapped(p, old, new));
        self.line_nav.anchor = self.line_nav.anchor.map(|p| self.rewrapped(p, old, new));
    }

    fn rewrapped(&self, pos: LinePos, old: u16, new: u16) -> LinePos {
        let Some(entry) = self
            .index_of_id(pos.id)
            .and_then(|i| self.entries.get_index(i))
            .map(|(_, entry)| entry)
        else {
            return pos;
        };
        let theme = Theme::current();
        let renderer = EntryRenderer::new(entry, &theme)
            .with_appearance_ref(&self.appearance)
            .with_cwd(self.cwd());
        let row = u16::try_from(pos.row).unwrap_or(u16::MAX);
        let line = renderer.logical_line_of_rendered_row(old, row);
        LinePos {
            id: pos.id,
            row: usize::from(renderer.rendered_row_of_logical_line(new, line)),
            // Held inside the new row by `pos_point`
            col: pos.col,
        }
    }

    /// First and last row of an entry that carry its text, leaving out padding.
    fn text_row_bounds(&self, idx: usize) -> (usize, usize) {
        let last_row = usize::from(self.get_cached_entry_height(idx).unwrap_or(1)).max(1) - 1;
        self.with_entry_lines(idx, |lines, content_top| {
            let shown = |line: &&crate::scrollback::types::BlockLine| {
                !matches!(line.selectable, Selectable::None)
            };
            let first = lines
                .output
                .lines
                .iter()
                .position(|l| shown(&l))
                .unwrap_or(0);
            let last = lines
                .output
                .lines
                .iter()
                .rposition(|l| shown(&l))
                .unwrap_or(0);
            (
                (content_top + first).min(last_row),
                (content_top + last).min(last_row),
            )
        })
        .unwrap_or((0, last_row))
    }

    /// Run `f` on an entry's wrapped lines and the row the first of them is painted on.
    /// `None` for a row that stands for a folded group: it has no lines of its own.
    fn with_entry_lines<R>(
        &self,
        idx: usize,
        f: impl FnOnce(&crate::scrollback::types::RenderedBlockOutput, usize) -> R,
    ) -> Option<R> {
        let info = *self.layout_cache.as_ref()?.entries.get(idx)?;
        if info.height == 0 || (info.is_group_header() && !info.is_expanded_verb_header()) {
            return None;
        }
        let (_, entry) = self.entries.get_index(idx)?;
        let theme = Theme::current();
        // Fills the entry's render cache at the width it is painted at
        let _ = EntryRenderer::new(entry, &theme)
            .with_appearance_ref(&self.appearance)
            .with_cwd(self.cwd())
            .logical_line_start_rows(self.entry_area_width(self.last_width));
        let content_top = usize::from(info.is_expanded_verb_header())
            + usize::from(entry.block.has_vpad_for(&self.appearance));
        let lines = entry.cached_rendered_output_ref();
        Some(f(&lines, content_top))
    }

    fn first_line_row(&self) -> Option<usize> {
        let mut range = self.visible_entry_range();
        let idx = range.find(|&i| !self.is_entry_hidden(i))?;
        Some(self.entry_top_row(idx)? + self.text_row_bounds(idx).0)
    }

    fn last_line_row(&self) -> Option<usize> {
        let idx = self
            .visible_entry_range()
            .rev()
            .find(|&i| !self.is_entry_hidden(i))?;
        Some(self.entry_top_row(idx)? + self.text_row_bounds(idx).1)
    }

    /// First and last cursor rows that are on screen and not under a pinned prompt.
    fn visible_line_rows(&self) -> Option<(usize, usize)> {
        let (top, bottom) = self.viewport_virtual_bounds()?;
        let last = (bottom.checked_sub(1)?).min(self.last_line_row()?);
        let first = (top + usize::from(self.line_header_rows(self.scroll_offset))).min(last);
        Some((first, last))
    }

    fn last_visible_line_row(&self) -> Option<usize> {
        self.visible_line_rows().map(|(_, last)| last)
    }

    fn at_end_for(&self, delta: isize) -> bool {
        delta > 0
            && self
                .cursor_row()
                .zip(self.last_line_row())
                .is_some_and(|(row, last)| row >= last)
    }

    fn push_past_last_line(&mut self) {
        if self.line_nav.copying {
            // Nothing below to go to, but a wheel scroll may have left the cursor off screen
            self.hold_position();
            self.show_line_cursor();
            self.bump_generation();
            return;
        }
        if self.line_nav.anchor.is_some() || self.follow_mode {
            return;
        }
        self.scroll_down(1);
        if self.follow_mode {
            self.line_nav.tail = true;
            self.sync_line_cursor();
        }
    }

    /// Give `[start, end]` exact heights without moving what is on screen. Returns whether any was still a guess.
    fn measure_lines(&mut self, start: usize, end: usize) -> bool {
        let guessed = self.layout_cache.as_ref().is_some_and(|cache| {
            (start..=end).any(|i| {
                cache.measured.get(i) == Some(&false)
                    && cache.entries.get(i).is_some_and(|info| {
                        info.height != 0
                            && (!info.is_group_header() || info.is_expanded_verb_header())
                    })
            })
        });
        if !guessed {
            return false;
        }
        let top = self.viewport_top_anchor_point();
        self.measure_span_and_rebuild(start, end, self.last_width);
        if let Some((idx, rows)) = top {
            self.repin_viewport_top_to_entry(idx, rows);
        }
        true
    }

    /// The row `delta` rows from the cursor, with every entry in between at its exact height.
    fn measured_target(&mut self, delta: isize) -> Option<usize> {
        let mut target = None;
        for _ in 0..4 {
            let row = self.cursor_row()?;
            let first = self.first_line_row()?;
            let last = self.last_line_row()?.max(first);
            let to = row.saturating_add_signed(delta).clamp(first, last);
            target = Some(to);
            let a = self.entry_at_line_row(row)?;
            let b = self.entry_at_line_row(to)?;
            if !self.measure_lines(a.min(b), a.max(b)) {
                break;
            }
        }
        target
    }

    /// Prompts that can be pinned over the text, or none when pinning is off.
    fn pinnable_prompts(&self) -> Vec<PromptDescriptor> {
        if !self.appearance.scrollback.display.sticky_headers
            || self.appearance.prompt.compact
            || self.suppress_sticky_headers
        {
            return Vec::new();
        }
        let Some(cache) = self.layout_cache.as_ref() else {
            return Vec::new();
        };
        self.build_relative_prompt_descriptors(cache, &self.visible_entry_range())
    }

    fn line_header_rows(&self, scroll: usize) -> u16 {
        compute_sticky_layout(scroll, self.viewport_height, &self.pinnable_prompts())
            .header_screen_rows()
    }

    /// Row of the whole transcript painted at the top of the view, which lags behind the view while it glides.
    fn painted_top_row(&self) -> Option<usize> {
        let (top, _) = self.viewport_virtual_bounds()?;
        Some(top - self.scroll_offset + self.painted_scroll_offset())
    }

    /// Screen row of the cursor when its block is the prompt pinned at the top of a view scrolled to `scroll`.
    fn cursor_row_in_header(&self, scroll: usize) -> Option<u16> {
        let pos = self.line_nav.cursor?;
        let idx = self.index_of_id(pos.id)?;
        let sticky =
            compute_sticky_layout(scroll, self.viewport_height, &self.pinnable_prompts());
        let (y, height, pushed) = sticky.header_entry_area(idx)?;
        if pushed {
            return None;
        }
        let row = u16::try_from(pos.row).unwrap_or(u16::MAX);
        Some(y + row.min(height.saturating_sub(1)))
    }

    /// Scroll just far enough to show the cursor below any pinned prompt.
    ///
    /// Crossing a prompt upwards makes the previous turn's header appear above it, which would cover the cursor and
    /// force a jump of the header's height. `moving_up` starts that scroll early, one row per step, instead.
    fn reveal_line_cursor(&mut self, moving_up: bool) {
        let (Some(row), Some((top, _))) = (self.cursor_row(), self.viewport_virtual_bounds())
        else {
            return;
        };
        let height = usize::from(self.viewport_height);
        let rel = row.saturating_sub(top - self.scroll_offset);
        if Some(row) == self.first_line_row() {
            self.scroll_offset = 0;
        }
        let lowest = (rel + 1).saturating_sub(height);
        if self.scroll_offset < lowest {
            self.scroll_offset = lowest.min(self.max_scroll_offset());
        }

        let prompts = self.pinnable_prompts();
        let viewport_height = self.viewport_height;
        let highest_for = |row: usize| {
            let mut scroll = row;
            while scroll > 0
                && scroll
                    + usize::from(
                        compute_sticky_layout(scroll, viewport_height, &prompts)
                            .header_screen_rows(),
                    )
                    > row
            {
                scroll -= 1;
            }
            scroll
        };
        let highest = highest_for(rel);
        if !moving_up || prompts.is_empty() {
            self.scroll_offset = self.scroll_offset.min(highest.max(lowest));
            return;
        }
        // Far from the top edge no header can reach the cursor
        if rel >= self.scroll_offset + 2 * HEADER_LOOKAHEAD {
            return;
        }
        let eased = (0..=HEADER_LOOKAHEAD.min(height / 2).min(rel))
            .map(|k| highest_for(rel - k) + k)
            .min()
            .unwrap_or(highest)
            .max(lowest);
        if self.scroll_offset > eased {
            let one_up = self.scroll_offset - 1;
            self.scroll_offset = if one_up <= highest {
                one_up.max(eased)
            } else {
                eased
            };
        }
    }

    // Copy

    /// Text of the rows `[from, to]`. Padding, gaps, borders and bullets add nothing; soft wraps are undone.
    /// `whole` widens both ends to the full unwrapped line. `cols` cuts the first and the last row.
    fn rows_text(&self, from: usize, to: usize, whole: bool, cols: EndCols) -> String {
        let mut out = String::new();
        let (Some(start), Some(end)) = (self.entry_at_line_row(from), self.entry_at_line_row(to))
        else {
            return out;
        };
        let mut previous_end = None;
        for idx in start..=end {
            if self.is_entry_hidden(idx) {
                continue;
            }
            let Some(top) = self.entry_top_row(idx) else {
                continue;
            };
            let entry_cols = EndCols {
                first: if idx == start { cols.first } else { 0 },
                last: cols.last.filter(|_| idx == end),
            };
            let part =
                self.entry_rows_text(idx, from.saturating_sub(top), to - top, whole, entry_cols);
            let Some(part) = part else {
                continue;
            };
            if let Some(previous_end) = previous_end {
                // Blocks set apart by a gap stay apart; rows of one dense run stay together
                out.push_str(if top > previous_end { "\n\n" } else { "\n" });
            }
            out.push_str(&part);
            previous_end = Some(top + usize::from(self.get_cached_entry_height(idx).unwrap_or(1)));
        }
        out
    }

    fn entry_rows_text(
        &self,
        idx: usize,
        from: usize,
        to: usize,
        whole: bool,
        cols: EndCols,
    ) -> Option<String> {
        let info = *self.layout_cache.as_ref()?.entries.get(idx)?;
        let header = (info.is_group_header() && from == 0)
            .then(|| self.group_header_text(idx))
            .flatten();
        let body = self
            .with_entry_lines(idx, |rendered, content_top| {
                let lines = &rendered.output.lines;
                let mut first = from.saturating_sub(content_top);
                let mut last = to
                    .checked_sub(content_top)?
                    .min(lines.len().checked_sub(1)?);
                if first > last {
                    return None;
                }
                if whole {
                    while first > 0 && lines[first].joiner.is_some() {
                        first -= 1;
                    }
                    while lines.get(last + 1).is_some_and(|l| l.joiner.is_some()) {
                        last += 1;
                    }
                }
                let mut text: Option<String> = None;
                for i in first..=last {
                    let line = &lines[i];
                    if matches!(line.selectable, Selectable::None) {
                        continue;
                    }
                    let row = content_top + i;
                    let start = if row == from { cols.first } else { 0 };
                    let end = cols.last.filter(|_| row == to);
                    let (piece, from_start, to_end) = row_piece(line, start, end);
                    let piece = apply_selection_boundary(
                        piece,
                        rendered.boundaries.get(i).map(std::sync::Arc::as_ref),
                        from_start,
                        to_end,
                    );
                    match text.as_mut() {
                        Some(text) => {
                            text.push_str(line.joiner.as_deref().unwrap_or("\n"));
                            text.push_str(&piece);
                        }
                        None => text = Some(piece),
                    }
                }
                text
            })
            .flatten();
        match (header, body) {
            (Some(header), Some(body)) => Some(format!("{header}\n{body}")),
            (header, body) => header.or(body),
        }
    }

    /// The label a folded group shows, such as "Read 3 files".
    fn group_header_text(&self, idx: usize) -> Option<String> {
        let info = *self.layout_cache.as_ref()?.entries.get(idx)?;
        let span = self.span_at(idx)?;
        let entries: Vec<&ScrollbackEntry> = self
            .entries
            .get_range(span.range.clone())?
            .values()
            .collect();
        let show_thinking = crate::appearance::cache::load_show_thinking_blocks();
        let theme = Theme::current();
        if info.verb_group_header {
            let label = verb_group_header_label(
                &entries,
                idx.checked_sub(span.range.start)?,
                entries.len(),
                show_thinking,
                &theme,
            );
            return Some(label.text);
        }
        let groups::GroupKind::Truncation { hidden, .. } = span.kind else {
            return None;
        };
        truncation_header_label(
            &entries,
            0..entries.len(),
            (!span.expanded).then_some(hidden),
            show_thinking,
            &theme,
        )
        .map(|label| label.text)
    }
}
