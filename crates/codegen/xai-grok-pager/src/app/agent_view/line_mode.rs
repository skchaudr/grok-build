//! Line-by-line chat navigation: keys, painting and footer. The cursor itself lives in `scrollback::state::line_nav`.

use super::{AgentPane, AgentView, ViewSurface, resolve_action};
use crate::actions::{ActionId, ActionRegistry, When};
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::appearance::cache::{TranscriptNavigation, load_transcript_navigation};
use crate::key;
use crate::scrollback::HorizontalLayout;
use crate::scrollback::state::LinePage;
use crate::scrollback::text_selection::apply_selection_highlight;
use crate::theme::Theme;
use crate::views::shortcuts_bar::HintItem;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// Drawn in the empty column left of the text, so the cursor also shows on themes without backgrounds.
const CURSOR_MARK: &str = "\u{258c}";

/// Whether the arrow keys move a line cursor in the chat (`[ui].transcript_navigation`).
pub(super) fn lines_mode() -> bool {
    load_transcript_navigation() == TranscriptNavigation::Lines
}

impl AgentView {
    /// Lines are selected in the chat, so Esc clears them before it does anything else.
    pub(super) fn line_selection_active(&self) -> bool {
        lines_mode()
            && self.active_pane == AgentPane::Scrollback
            && self.scrollback.has_line_selection()
    }

    /// Keys of the line cursor. `None` leaves the key to the rest of the chat's keys, which act on the block under the
    /// cursor.
    pub(super) fn handle_line_mode_key(
        &mut self,
        key: &KeyEvent,
        registry: &ActionRegistry,
    ) -> Option<InputOutcome> {
        if !lines_mode()
            || self.is_minimal_mode()
            || self.block_viewer.is_some()
            || self.line_viewer.is_some()
            || self.scrollback.is_empty()
        {
            return None;
        }
        self.scrollback.sync_line_cursor();
        let selecting = self.scrollback.has_line_selection();

        if key.code == KeyCode::Esc && key.modifiers.is_empty() {
            return self.handle_line_mode_esc();
        }
        if selecting && key!(Enter).matches(key) {
            self.copy_line_selection(false);
            self.scrollback.goto_bottom();
            return Some(InputOutcome::Changed);
        }
        if key!('y').matches(key) {
            if selecting {
                self.copy_line_selection(false);
                return Some(InputOutcome::Changed);
            }
            return resolve_action(Some(ActionId::CopyBlockContent));
        }
        if key!('Y').matches(key) {
            self.copy_line_selection(true);
            return Some(InputOutcome::Changed);
        }

        let page = |view: &mut Self, down: bool, page: LinePage| {
            view.scrollback.page_line_cursor(down, page);
        };
        match (key.code, key.modifiers) {
            (KeyCode::Down, KeyModifiers::SHIFT) => self.scrollback.extend_line_selection(1),
            (KeyCode::Up, KeyModifiers::SHIFT) => self.scrollback.extend_line_selection(-1),
            (KeyCode::Down | KeyCode::Char('j'), KeyModifiers::NONE) => {
                self.scrollback.move_line_cursor(1);
            }
            (KeyCode::Up | KeyCode::Char('k'), KeyModifiers::NONE) => {
                self.scrollback.move_line_cursor(-1);
            }
            (KeyCode::Home, KeyModifiers::NONE) => self.scrollback.line_cursor_to_top(),
            (KeyCode::End, KeyModifiers::NONE) => self.scrollback.line_cursor_to_bottom(),
            (KeyCode::Char('v'), KeyModifiers::NONE) => {
                if !self.scrollback.clear_line_selection() {
                    self.scrollback.start_line_selection();
                }
            }
            (KeyCode::Char('o'), KeyModifiers::NONE) if selecting => {
                self.scrollback.swap_line_selection_ends();
            }
            _ => match registry.lookup_with_mode(key, When::ScrollbackFocused, self.vim_mode)? {
                ActionId::SelectNext => self.scrollback.move_line_cursor(1),
                ActionId::SelectPrev => self.scrollback.move_line_cursor(-1),
                ActionId::PageDown => page(self, true, LinePage::Full),
                ActionId::PageUp => page(self, false, LinePage::Full),
                ActionId::HalfPageDown => page(self, true, LinePage::Half),
                ActionId::HalfPageUp => page(self, false, LinePage::Half),
                ActionId::GotoTop => self.scrollback.line_cursor_to_top(),
                ActionId::GotoBottom => self.scrollback.line_cursor_to_bottom(),
                ActionId::NextResponse => {
                    self.scrollback.line_cursor_to_response(true);
                }
                ActionId::PrevResponse => {
                    self.scrollback.line_cursor_to_response(false);
                }
                _ => return None,
            },
        }
        // The mouse selection and the highlighted link belong to where the cursor was
        self.persistent_text_selection = None;
        self.table_selection_geometry = None;
        self.selection_created_at = None;
        self.highlighted_link_idx = None;
        Some(InputOutcome::Changed)
    }

    /// First Esc clears the selected lines, the next one leaves the chat for the prompt.
    fn handle_line_mode_esc(&mut self) -> Option<InputOutcome> {
        if self.scrollback.clear_line_selection() {
            return Some(InputOutcome::Changed);
        }
        if self.esc_to_latest() {
            return Some(InputOutcome::Changed);
        }
        self.line_mode_esc_leaves()
            .then_some(InputOutcome::Action(Action::FocusPrompt))
    }

    /// Esc goes to the prompt unless something else is waiting for it: a mouse selection, a card, or a running turn
    /// that Esc is set to cancel.
    fn line_mode_esc_leaves(&self) -> bool {
        self.no_esc_consumer_pending()
            && self.no_input_overlay_pending()
            && !(crate::app::esc_cancels_turn() && self.stoppable_activity_running())
    }

    /// Selected lines do not outlive the chat's turn with the keyboard.
    pub(super) fn leave_line_mode_for(&mut self, target: AgentPane) {
        if target != AgentPane::Scrollback {
            self.scrollback.clear_line_selection();
        }
    }

    fn copy_line_selection(&mut self, whole_lines: bool) {
        let text = if whole_lines {
            self.scrollback.whole_lines_text()
        } else {
            self.scrollback.selected_lines_text()
        };
        self.scrollback.clear_line_selection();
        match text.filter(|text| !text.trim().is_empty()) {
            Some(text) => {
                self.copy_to_clipboard(&text);
            }
            None => self.show_toast("No text on these lines"),
        }
    }

    /// Move the line cursor to a row clicked in the chat.
    pub(in crate::app) fn place_line_cursor_at_click(&mut self, screen_row: u16) {
        let area = self.pane_areas.scrollback;
        if lines_mode() && screen_row >= area.y && screen_row < area.y + area.height {
            self.scrollback
                .place_line_cursor_at_screen_row(screen_row - area.y);
        }
    }

    /// The link `o` / `O` starts from: the nearest one below or above the cursor's line.
    pub(super) fn first_link_from_line_cursor(&self, forward: bool) -> Option<usize> {
        if !lines_mode() || self.active_pane != AgentPane::Scrollback {
            return None;
        }
        let cursor = self.pane_areas.scrollback.y + self.scrollback.line_nav_rows().cursor?;
        let row = |link: &crate::scrollback::VisibleLink| link.rects.first().map(|rect| rect.y);
        let links = self.visible_link_map.links();
        if forward {
            links
                .iter()
                .position(|l| row(l).is_some_and(|y| y >= cursor))
        } else {
            links
                .iter()
                .rposition(|l| row(l).is_some_and(|y| y <= cursor))
        }
    }

    /// Bring the cursor up to date with this frame's layout. Call before the chat is drawn.
    pub(super) fn prepare_line_cursor(&mut self) {
        self.scrollback.sync_line_cursor();
        self.scrollback.keep_line_cursor_on_screen();
    }

    /// Paint the cursor's row and the selected lines over the drawn chat.
    pub(super) fn paint_line_cursor(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let rows = self.scrollback.line_nav_rows();
        let config = &self.scrollback.appearance().scrollback.layout;
        let frame = HorizontalLayout::new(area, config).selection_area();
        let right = (frame.x + frame.width).min(area.x + area.width);

        if let Some(row) = rows.cursor.filter(|&row| row < area.height) {
            let y = area.y + row;
            let background = theme.row_hover_bg();
            for x in frame.x..right {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(background);
                }
            }
            if let Some(cell) = buf.cell_mut((frame.x, y)) {
                cell.set_symbol(CURSOR_MARK);
                cell.set_fg(theme.selection_border_visible());
            }
        }

        let Some((first, last)) = rows.selection else {
            return;
        };
        let first = area.y + first;
        let last = (area.y + last).min((area.y + area.height).saturating_sub(1));
        // Rows without text still get one cell, so the selection reads as unbroken
        let text_x = frame.x + 2 + config.block_pad_left;
        let mut has_text = vec![false; usize::from(last.saturating_sub(first)) + 1];
        let lines = self
            .last_scrollback_selection_model
            .ranges
            .iter()
            .flat_map(|range| &range.lines)
            .filter(|line| (first..=last).contains(&line.screen_y));
        for line in lines {
            let start = line.screen_x.saturating_add(line.selectable_cols.start);
            let end = line
                .screen_x
                .saturating_add(line.selectable_cols.end)
                .min(right);
            for x in start..end {
                if let Some(cell) = buf.cell_mut((x, line.screen_y)) {
                    apply_selection_highlight(theme, cell);
                }
            }
            has_text[usize::from(line.screen_y - first)] |= start < end;
        }
        for (y, has_text) in (first..=last).zip(has_text) {
            if !has_text
                && text_x < right
                && let Some(cell) = buf.cell_mut((text_x, y))
            {
                apply_selection_highlight(theme, cell);
            }
        }
    }

    /// Footer for the line cursor, built from the chat's own hints. Keys that lines mode gives another meaning are
    /// replaced; the rest act on the block under the cursor and stay.
    pub(super) fn line_mode_hints(
        &self,
        hints: Vec<HintItem>,
        can_copy_block: bool,
        esc_owned_before_agent: bool,
    ) -> Vec<HintItem> {
        let esc_cancels = self.esc_would_cancel_turn(esc_owned_before_agent);
        if self.scrollback.has_line_selection() {
            let mut own = vec![
                HintItem::paired(key!(Up), key!(Down), "extend").pinned(),
                HintItem::new(key!('y'), "copy").pinned(),
                HintItem::new(key!('Y'), "copy whole lines"),
                HintItem::new(key!(Enter), "copy, go to latest"),
                HintItem::new(key!('o'), "other end"),
                HintItem::new(key!(Esc), "clear").pinned(),
            ];
            own.extend(hints.into_iter().filter(|hint| {
                hint.keys
                    .iter()
                    .any(|key| key.modifiers.contains(KeyModifiers::CONTROL))
            }));
            return own;
        }
        let mut own = vec![
            HintItem::paired(key!(Up), key!(Down), "line").pinned(),
            HintItem::new(key!('v'), "select lines").pinned(),
        ];
        let replaced = [key!('j'), key!('k'), key!('v'), key!('y'), key!('Y')];
        own.extend(
            hints
                .into_iter()
                .filter(|hint| !hint.keys.iter().any(|key| replaced.contains(key))),
        );
        if can_copy_block {
            own.push(HintItem::new(key!('y'), "copy block"));
        }
        own.push(HintItem::new(key!('Y'), "copy line"));
        if self.surface() == ViewSurface::Root
            && !esc_owned_before_agent
            && !esc_cancels
            && self.line_mode_esc_leaves()
        {
            own.push(HintItem::new(key!(Esc), "prompt"));
        }
        own
    }
}
