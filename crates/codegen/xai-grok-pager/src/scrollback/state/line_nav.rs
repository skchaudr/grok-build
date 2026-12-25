//! Line cursor for the chat: move, select and copy by painted row.
//!
//! A position is an entry plus a row counted from that entry's top, so text arriving above or below never moves it.
//! Every painted row is a stop, blank ones included, which is what lets the view follow one row at a time.
//! The block under the cursor is kept in `ScrollbackState::selected`, so folding, opening, links and turn jumps act on
//! the cursor's block without knowing about lines.

use super::nav::response_anchor_in_range;
use super::verb_group::{truncation_header_label, verb_group_header_label};
use super::*;
use crate::scrollback::text_selection::apply_selection_boundary;
use crate::scrollback::types::{Selectable, derive_selection_text};

/// How far below a prompt the upward scroll starts making room for the pinned header that appears above it.
/// Covers the tallest collapsed header plus its gap rows.
const HEADER_LOOKAHEAD: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LinePos {
    id: EntryId,
    /// Rows below the entry's top. Gap rows after an entry count as its own.
    row: usize,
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
}

impl LineNav {
    /// Drop the cursor so the next sync puts it on the selected block's first line.
    pub(super) fn forget_cursor(&mut self) {
        self.cursor = None;
        self.tail = false;
    }

    pub(super) fn reset(&mut self) {
        self.forget_cursor();
        self.anchor = None;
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

impl ScrollbackState {
    // Queries

    pub fn has_line_selection(&self) -> bool {
        self.line_nav.anchor.is_some()
    }

    /// The rows to paint this frame. Call after [`Self::sync_line_cursor`].
    pub fn line_nav_rows(&self) -> LineNavRows {
        let mut rows = LineNavRows::default();
        let Some((top, _)) = self.viewport_virtual_bounds() else {
            return rows;
        };
        let Some(cursor) = self.cursor_row() else {
            return rows;
        };
        let header = self.line_header_rows(self.scroll_offset);
        let first = top + usize::from(header);
        let end = top + usize::from(self.viewport_height);
        if first >= end {
            return rows;
        }
        let to_screen = |row: usize| (row - top) as u16;
        if (first..end).contains(&cursor) {
            rows.cursor = Some(to_screen(cursor));
        } else {
            rows.cursor = self.cursor_row_in_header();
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
        Some(self.rows_text(from, to, false))
    }

    /// Like [`Self::selected_lines_text`], widened to whole unwrapped lines. Without a selection: the cursor's line.
    pub fn whole_lines_text(&self) -> Option<String> {
        let (from, to) = self
            .selected_rows()
            .or_else(|| self.cursor_row().map(|row| (row, row)))?;
        Some(self.rows_text(from, to, true))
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

        if self.follow_mode {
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

    /// Carry the cursor along when the view moved without it, as a wheel scroll does. A selection is never dragged.
    pub fn keep_line_cursor_on_screen(&mut self) {
        if self.line_nav.anchor.is_some() || self.line_nav.tail {
            return;
        }
        let Some(row) = self.cursor_row() else {
            return;
        };
        let Some((first, last)) = self.visible_line_rows() else {
            return;
        };
        if (first..=last).contains(&row) || self.cursor_row_in_header().is_some() {
            return;
        }
        self.put_cursor_at(row.clamp(first, last));
    }

    /// Put the cursor on a clicked row, counted from the top of the viewport. Rows of a pinned prompt are left to the
    /// block selection the click made.
    pub fn place_line_cursor_at_screen_row(&mut self, screen_row: u16) {
        self.line_nav.anchor = None;
        if screen_row < self.line_header_rows(self.scroll_offset) {
            self.line_nav.forget_cursor();
            return;
        }
        let Some((top, _)) = self.viewport_virtual_bounds() else {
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
        self.sync_line_cursor();
        self.keep_line_cursor_on_screen();
        if self.at_end_for(delta) {
            self.push_past_last_line();
            return;
        }
        let Some(target) = self.measured_target(delta) else {
            return;
        };
        self.hold_position();
        self.put_cursor_at(target);
        self.reveal_line_cursor(delta < 0);
        self.bump_generation();
    }

    /// Start a selection here if there is none, then move its free end.
    pub fn extend_line_selection(&mut self, delta: isize) {
        self.start_line_selection();
        self.move_line_cursor(delta);
    }

    /// Move the cursor and the view together, so the cursor keeps its place on the screen.
    pub fn page_line_cursor(&mut self, down: bool, page: LinePage) {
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
        self.hold_position();
        self.put_cursor_at(target);
        self.scroll_offset = (target - base)
            .saturating_add(self.scroll_offset)
            .saturating_sub(before - base)
            .min(self.max_scroll_offset());
        self.reveal_line_cursor(false);
        self.bump_generation();
    }

    pub fn line_cursor_to_top(&mut self) {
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

    /// The last line. Without a selection this also returns to following new text.
    pub fn line_cursor_to_bottom(&mut self) {
        self.sync_line_cursor();
        if self.line_nav.anchor.is_none() {
            self.goto_bottom();
            self.sync_line_cursor();
            return;
        }
        let range = self.visible_entry_range();
        if range.is_empty() {
            return;
        }
        self.measure_around_entry(range.end - 1, self.last_width);
        if let Some(last) = self.last_line_row() {
            self.put_cursor_at(last);
            self.reveal_line_cursor(false);
        }
        self.bump_generation();
    }

    /// Jump to the top of the nearest answer above or below the cursor.
    pub fn line_cursor_to_response(&mut self, forward: bool) -> bool {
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
            let Some(target) = self.entry_top_scroll_offset(idx) else {
                continue;
            };
            self.snap_to_response(turn_idx, idx, target);
            self.sync_line_cursor();
            return true;
        }
        false
    }

    // Selection

    pub fn start_line_selection(&mut self) {
        self.sync_line_cursor();
        if self.line_nav.anchor.is_none() {
            self.keep_line_cursor_on_screen();
            self.hold_position();
            self.line_nav.anchor = self.line_nav.cursor;
        }
        self.bump_generation();
    }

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
        let Some(row) = self.pos_row(anchor) else {
            return;
        };
        self.line_nav.anchor = self.line_nav.cursor;
        self.put_cursor_at(row);
        self.reveal_line_cursor(false);
        self.bump_generation();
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

    /// Screen row of the cursor when its block is the prompt pinned at the top.
    fn cursor_row_in_header(&self) -> Option<u16> {
        let pos = self.line_nav.cursor?;
        let idx = self.index_of_id(pos.id)?;
        let sticky = compute_sticky_layout(
            self.scroll_offset,
            self.viewport_height,
            &self.pinnable_prompts(),
        );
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
    /// `whole` widens both ends to the full unwrapped line.
    fn rows_text(&self, from: usize, to: usize, whole: bool) -> String {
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
            let part = self.entry_rows_text(idx, from.saturating_sub(top), to - top, whole);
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

    fn entry_rows_text(&self, idx: usize, from: usize, to: usize, whole: bool) -> Option<String> {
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
                    let piece = apply_selection_boundary(
                        derive_selection_text(line),
                        rendered.boundaries.get(i).map(std::sync::Arc::as_ref),
                        true,
                        true,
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
