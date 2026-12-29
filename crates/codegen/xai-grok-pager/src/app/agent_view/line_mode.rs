//! Copy mode and line-by-line chat navigation: keys, painting, footer, and replying to the text under the cursor. The
//! cursor itself lives in `scrollback::state::line_nav`.

use super::viewer::{ask_quote_text, quote_source};
use super::{AgentPane, AgentView, ComposerRoute, ViewSurface, resolve_action};
use crate::actions::{ActionId, ActionRegistry, When, chat_letter_without_vim};
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::appearance::cache::{TranscriptNavigation, load_transcript_navigation};
use crate::key;
use crate::scrollback::HorizontalLayout;
use crate::scrollback::block::RenderBlock;
use crate::scrollback::state::{LinePage, SelectKind, SelectMotion, ToolOutputExpansionScope};
use crate::scrollback::text_selection::apply_selection_highlight;
use crate::theme::Theme;
use crate::views::block_viewer::format_blockquote;
use crate::views::shortcuts_bar::HintItem;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

/// Drawn in the empty column left of the text, so the cursor also shows on themes without backgrounds.
const CURSOR_MARK: &str = "\u{258c}";

/// Whether the arrow keys move a line cursor in the chat (`[ui].transcript_navigation`).
pub(super) fn lines_mode() -> bool {
    load_transcript_navigation() == TranscriptNavigation::Lines
}

/// The character a key types. Terminals differ on whether `V` or `{` also carries SHIFT.
fn typed_char(key: &KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Char(c) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => Some(c),
        _ => None,
    }
}

impl AgentView {
    /// The chat has a line cursor: always in lines navigation, and in copy mode in either navigation.
    pub(super) fn line_cursor_shown(&self) -> bool {
        lines_mode() || self.scrollback.in_copy_mode()
    }

    /// The keys in this file are live: there is a chat, and no viewer covers it.
    pub(super) fn chat_keys_apply(&self) -> bool {
        !self.is_minimal_mode()
            && self.block_viewer.is_none()
            && self.line_viewer.is_none()
            && !self.scrollback.is_empty()
    }

    /// Copy mode is on or text is selected in the chat, so Esc ends that before it does anything else.
    pub(super) fn line_selection_active(&self) -> bool {
        self.active_pane == AgentPane::Scrollback
            && (self.scrollback.in_copy_mode() || self.scrollback.has_line_selection())
    }

    /// Keys of copy mode and of the line cursor. `None` leaves the key to the rest of the chat's keys, which act on the
    /// selected block.
    pub(super) fn handle_line_mode_key(
        &mut self,
        key: &KeyEvent,
        registry: &ActionRegistry,
    ) -> Option<InputOutcome> {
        if !self.chat_keys_apply() {
            return None;
        }
        let cursor_shown = self.line_cursor_shown();
        if cursor_shown {
            self.scrollback.sync_line_cursor();
        }
        let copying = self.scrollback.in_copy_mode();
        let typed = typed_char(key);

        if key!('o', CONTROL).matches(key) {
            self.scrollback
                .toggle_tool_output_expansion(ToolOutputExpansionScope::AllTools);
            return Some(InputOutcome::Changed);
        }
        if cursor_shown {
            if key.code == KeyCode::Esc && key.modifiers.is_empty() {
                return self.handle_line_mode_esc();
            }
            if copying && key!(Enter).matches(key) {
                return self.reply_from_chat();
            }
            if key!('y').matches(key) {
                if copying {
                    self.copy_line_selection(false);
                    return Some(InputOutcome::Changed);
                }
                return resolve_action(Some(ActionId::CopyBlockContent));
            }
            if key!('Y').matches(key) {
                self.copy_line_selection(true);
                return Some(InputOutcome::Changed);
            }
        } else {
            match typed {
                Some('{') => return Some(InputOutcome::Action(Action::SelectPrev)),
                Some('}') => return Some(InputOutcome::Action(Action::SelectNext)),
                _ => {}
            }
        }

        let handled = self.handle_select_key(key, typed)
            || (copying && self.handle_copy_motion(key, typed))
            || (cursor_shown && self.handle_line_motion(key, registry));
        if !handled {
            return self.chat_letter(key, typed, registry);
        }
        // The mouse selection and the highlighted link belong to where the cursor was
        self.persistent_text_selection = None;
        self.table_selection_geometry = None;
        self.selection_created_at = None;
        self.highlighted_link_idx = None;
        Some(InputOutcome::Changed)
    }

    /// The chat's letters mean the same with Vim mode on or off. `None` leaves the key to the caller.
    fn chat_letter(
        &self,
        key: &KeyEvent,
        typed: Option<char>,
        registry: &ActionRegistry,
    ) -> Option<InputOutcome> {
        typed.filter(char::is_ascii_alphabetic)?;
        registry
            .lookup_with_mode(key, When::ScrollbackFocused, true)
            .filter(|id| chat_letter_without_vim(*id))
            .and_then(|id| resolve_action(Some(id)))
    }

    /// Keys that turn copy mode on, start or change a selection, or step by block.
    fn handle_select_key(&mut self, key: &KeyEvent, typed: Option<char>) -> bool {
        match (key.code, key.modifiers) {
            (KeyCode::Down, KeyModifiers::SHIFT) => {
                self.start_whole_line_selection();
                self.scrollback.move_line_cursor(1);
                return true;
            }
            (KeyCode::Up, KeyModifiers::SHIFT) => {
                self.start_whole_line_selection();
                self.scrollback.move_line_cursor(-1);
                return true;
            }
            _ => {}
        }
        let copying = self.scrollback.in_copy_mode();
        match typed {
            Some('v') if copying => self.toggle_select(SelectKind::Chars),
            Some('v') => self.scrollback.enter_copy_mode(!lines_mode()),
            Some('V') if copying => self.toggle_select(SelectKind::Lines),
            Some('V') => self.start_whole_line_selection(),
            Some('o') if self.scrollback.has_line_selection() => {
                self.scrollback.swap_line_selection_ends();
            }
            Some('{') => {
                self.scrollback.line_cursor_to_block(false);
            }
            Some('}') => {
                self.scrollback.line_cursor_to_block(true);
            }
            _ => return false,
        }
        true
    }

    /// Select whole lines, turning copy mode on first. A selection already there keeps both ends.
    fn start_whole_line_selection(&mut self) {
        if !self.scrollback.in_copy_mode() {
            self.scrollback.enter_copy_mode(!lines_mode());
        }
        self.scrollback.begin_select(SelectKind::Lines);
    }

    /// The key of the kind already selected clears the selection; the other key changes its kind.
    fn toggle_select(&mut self, kind: SelectKind) {
        if self.scrollback.select_kind() == Some(kind) {
            self.scrollback.clear_line_selection();
        } else {
            self.scrollback.begin_select(kind);
        }
    }

    /// Copy mode's motions within the text.
    fn handle_copy_motion(&mut self, key: &KeyEvent, typed: Option<char>) -> bool {
        let motion = match (key.code, key.modifiers) {
            (KeyCode::Left, KeyModifiers::NONE) => SelectMotion::Left,
            (KeyCode::Right, KeyModifiers::NONE) => SelectMotion::Right,
            (KeyCode::Home, KeyModifiers::NONE) => SelectMotion::RowStart,
            (KeyCode::End, KeyModifiers::NONE) => SelectMotion::RowEnd,
            _ => match typed {
                Some('h') => SelectMotion::Left,
                Some('l') => SelectMotion::Right,
                Some('w') => SelectMotion::WordForward,
                Some('b') => SelectMotion::WordBack,
                Some('e') => SelectMotion::WordEnd,
                Some('0') => SelectMotion::RowStart,
                Some('^') => SelectMotion::FirstText,
                Some('$') => SelectMotion::RowEnd,
                Some('J') => {
                    self.scrollback.line_cursor_to_response(true);
                    return true;
                }
                Some('K') => {
                    self.scrollback.line_cursor_to_response(false);
                    return true;
                }
                _ => return false,
            },
        };
        self.scrollback.select_motion(motion);
        true
    }

    /// Motions of the line cursor by line, page and response.
    fn handle_line_motion(&mut self, key: &KeyEvent, registry: &ActionRegistry) -> bool {
        match (key.code, key.modifiers) {
            (KeyCode::Down | KeyCode::Char('j'), KeyModifiers::NONE) => {
                self.scrollback.move_line_cursor(1);
            }
            (KeyCode::Up | KeyCode::Char('k'), KeyModifiers::NONE) => {
                self.scrollback.move_line_cursor(-1);
            }
            (KeyCode::Home, KeyModifiers::NONE) => self.scrollback.line_cursor_to_top(),
            (KeyCode::End, KeyModifiers::NONE) => self.scrollback.line_cursor_to_bottom(),
            _ => match registry.lookup_with_mode(key, When::ScrollbackFocused, true) {
                Some(ActionId::SelectNext) => self.scrollback.move_line_cursor(1),
                Some(ActionId::SelectPrev) => self.scrollback.move_line_cursor(-1),
                Some(ActionId::PageDown) => {
                    self.scrollback.page_line_cursor(true, LinePage::Full);
                }
                Some(ActionId::PageUp) => {
                    self.scrollback.page_line_cursor(false, LinePage::Full);
                }
                Some(ActionId::HalfPageDown) => {
                    self.scrollback.page_line_cursor(true, LinePage::Half);
                }
                Some(ActionId::HalfPageUp) => {
                    self.scrollback.page_line_cursor(false, LinePage::Half);
                }
                Some(ActionId::GotoTop) => self.scrollback.line_cursor_to_top(),
                Some(ActionId::GotoBottom) => self.scrollback.line_cursor_to_bottom(),
                Some(ActionId::NextResponse) => {
                    self.scrollback.line_cursor_to_response(true);
                }
                Some(ActionId::PrevResponse) => {
                    self.scrollback.line_cursor_to_response(false);
                }
                _ => return false,
            },
        }
        true
    }

    /// Enter in the chat: quote the selection, copy mode's line, or the selected block into the prompt, and go there to
    /// write the reply. Nothing is sent. `None` leaves Enter to what it does on a group header or in a view opened from
    /// Traces.
    pub(super) fn reply_from_chat(&mut self) -> Option<InputOutcome> {
        if !self.chat_keys_apply() {
            return None;
        }
        let copying = self.scrollback.in_copy_mode();
        if !copying && !self.enter_replies_to_block() {
            return None;
        }
        let text = if self.scrollback.has_line_selection() {
            self.scrollback.selected_lines_text()
        } else if copying {
            self.scrollback.whole_lines_text()
        } else {
            self.selected_block_text()
        };
        let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
            self.show_toast("No text to reply to");
            return Some(InputOutcome::Changed);
        };
        let quoted = format_blockquote(&text);
        self.scrollback.clear_line_selection();
        // A Traces view has no composer: its quotes go to the side panel's Ask line, as from the viewer
        if self.trace_return.is_some() {
            let from = self
                .scrollback
                .selected()
                .and_then(|idx| self.scrollback.entry(idx))
                .map(|entry| quote_source(&entry.block));
            self.side_panel
                .ask_quote(&ask_quote_text(from.as_deref(), &quoted));
            return Some(InputOutcome::Changed);
        }
        if self.composer_route() == ComposerRoute::Hidden {
            self.show_toast(
                self.no_messages_notice()
                    .unwrap_or("This agent takes no messages"),
            );
            return Some(InputOutcome::Changed);
        }
        if self.set_active_pane(AgentPane::Prompt, false) {
            self.insert_quoted_reply(&quoted);
        }
        Some(InputOutcome::Changed)
    }

    /// Outside copy mode Enter opens a group header or a subagent's row, and the viewer where there is no composer.
    fn enter_replies_to_block(&self) -> bool {
        self.trace_return.is_none()
            && !self.scrollback.is_selected_group_header()
            && self.selected_child_session().is_none()
            && self.composer_route() != ComposerRoute::Hidden
    }

    /// The text `y` copies for the selected block.
    fn selected_block_text(&self) -> Option<String> {
        let idx = self.scrollback.selected()?;
        if self.scrollback.entry_content_hidden_by_group(idx) {
            return None;
        }
        let entry = self.scrollback.entry(idx)?;
        if let RenderBlock::BgTask(block) = &entry.block {
            return self
                .session
                .bg_tasks
                .get(&block.task_id)
                .map(|task| task.stdout.clone());
        }
        entry.block.copy_text(entry.raw)
    }

    /// First Esc clears the selection, the next one leaves copy mode. After that, in lines navigation, Esc leaves the
    /// chat for the prompt.
    fn handle_line_mode_esc(&mut self) -> Option<InputOutcome> {
        if self.scrollback.clear_line_selection() || self.scrollback.leave_copy_mode() {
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

    /// Copy mode does not outlive the chat's turn with the keyboard. Where the reader was is kept for the way back.
    pub(super) fn leave_line_mode_for(&mut self, target: AgentPane) {
        if target == AgentPane::Scrollback {
            return;
        }
        if self.active_pane == AgentPane::Scrollback {
            self.reading_place = self.scrollback.reading_place();
        }
        self.scrollback.clear_line_selection();
        self.scrollback.leave_copy_mode();
    }

    /// Copy the selection, or the cursor's whole line when nothing is selected. Copy mode stays on.
    fn copy_line_selection(&mut self, whole_lines: bool) {
        let text = if whole_lines || !self.scrollback.has_line_selection() {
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
        if !self.line_cursor_shown() || self.active_pane != AgentPane::Scrollback {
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

    /// Paint the cursor's row, the selected text and copy mode's text cursor over the drawn chat.
    pub(super) fn paint_line_cursor(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let rows = self.scrollback.line_nav_rows();
        let config = &self.scrollback.appearance().scrollback.layout;
        let frame = HorizontalLayout::new(area, config).selection_area();
        let right = (frame.x + frame.width).min(area.x + area.width);
        let text_x = frame.x + 2 + config.block_pad_left;
        let kind = self.scrollback.select_kind();
        let cursor_row = rows.cursor.filter(|&row| row < area.height);

        if kind != Some(SelectKind::Chars)
            && let Some(row) = cursor_row
        {
            let y = area.y + row;
            if !crate::theme::glass::enabled() {
                let background = theme.row_hover_bg();
                for x in frame.x..right {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_bg(background);
                    }
                }
            }
            if let Some(cell) = buf.cell_mut((frame.x, y)) {
                cell.set_symbol(CURSOR_MARK);
                cell.set_fg(theme.selection_border_visible());
                if crate::theme::glass::enabled() {
                    cell.modifier.insert(Modifier::BOLD);
                }
            }
        }

        if let Some((first, last)) = rows.selection {
            let first = area.y + first;
            let last = (area.y + last).min((area.y + area.height).saturating_sub(1));
            self.paint_selected_rows(buf, theme, area.y, (first, last), text_x, right);
        }

        if self.scrollback.in_copy_mode()
            && kind != Some(SelectKind::Lines)
            && let Some(row) = cursor_row
            && let Some(col) = self.scrollback.select_cursor_col()
        {
            let y = area.y + row;
            let row_text_x = self
                .last_scrollback_selection_model
                .ranges
                .iter()
                .flat_map(|range| &range.lines)
                .find(|line| line.screen_y == y)
                .map_or(text_x, |line| {
                    line.screen_x.saturating_add(line.selectable_cols.start)
                });
            let x = row_text_x.saturating_add(col);
            if x < right
                && let Some(cell) = buf.cell_mut((x, y))
            {
                // A selection may be drawn reversed, which would swap the cursor's two colours
                cell.modifier.remove(Modifier::REVERSED);
                cell.set_bg(theme.selection_border_visible());
                cell.set_fg(theme.canvas());
            }
        }
    }

    /// Highlight the selected text on screen rows `first..=last`. `top` is the screen row where the chat starts.
    fn paint_selected_rows(
        &self,
        buf: &mut Buffer,
        theme: &Theme,
        top: u16,
        (first, last): (u16, u16),
        text_x: u16,
        right: u16,
    ) {
        // Rows without text still get one cell, so the selection reads as unbroken
        let mut has_text = vec![false; usize::from(last.saturating_sub(first)) + 1];
        let lines = self
            .last_scrollback_selection_model
            .ranges
            .iter()
            .flat_map(|range| &range.lines)
            .filter(|line| (first..=last).contains(&line.screen_y));
        for line in lines {
            let text_start = line.screen_x.saturating_add(line.selectable_cols.start);
            let text_end = line
                .screen_x
                .saturating_add(line.selectable_cols.end)
                .min(right);
            has_text[usize::from(line.screen_y - first)] |= text_start < text_end;
            let Some(cols) = self
                .scrollback
                .selected_cols_on_screen_row(line.screen_y.saturating_sub(top))
            else {
                continue;
            };
            let (start, end) = match cols {
                None => (text_start, text_end),
                Some(cols) => (
                    text_start.saturating_add(cols.start),
                    text_start.saturating_add(cols.end).min(text_end),
                ),
            };
            for x in start..end {
                if let Some(cell) = buf.cell_mut((x, line.screen_y)) {
                    apply_selection_highlight(theme, cell);
                }
            }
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

    /// Footer of the chat. Copy mode has its own keys; otherwise these are the chat's hints, with the keys that this
    /// file gives another meaning replaced.
    pub(super) fn line_mode_hints(
        &self,
        hints: Vec<HintItem>,
        can_copy_block: bool,
        esc_owned_before_agent: bool,
    ) -> Vec<HintItem> {
        let selecting = self.scrollback.has_line_selection();
        if selecting || self.scrollback.in_copy_mode() {
            let mut own = vec![
                HintItem::paired(key!(Up), key!(Down), "move").pinned(),
                HintItem::paired(key!('w'), key!('b'), "word"),
            ];
            if selecting {
                own.extend([
                    HintItem::new(key!('o'), "other end"),
                    HintItem::new(key!(Enter), "reply").pinned(),
                    HintItem::new(key!('y'), "copy").pinned(),
                    HintItem::new(key!('Y'), "copy whole lines"),
                    HintItem::new(key!(Esc), "clear").pinned(),
                ]);
            } else {
                own.extend([
                    HintItem::new(key!(Enter), "reply to line").pinned(),
                    HintItem::new(key!('v'), "select").pinned(),
                    HintItem::new(key!('y'), "copy line"),
                    HintItem::new(key!(Esc), "leave").pinned(),
                ]);
            }
            own.extend(hints.into_iter().filter(|hint| {
                hint.keys
                    .iter()
                    .any(|key| key.modifiers.contains(KeyModifiers::CONTROL))
            }));
            return own;
        }
        let lines = lines_mode();
        // In a view opened from Traces `v` opens the timings, and Enter keeps its own meaning there too
        let from_traces = self.trace_return.is_some();
        let enter_replies = self.highlighted_link_idx.is_none() && self.enter_replies_to_block();

        let mut own = Vec::new();
        let mut replaced = vec![key!('V')];
        if lines {
            own.push(HintItem::paired(key!(Up), key!(Down), "line").pinned());
            replaced.extend([key!('j'), key!('k'), key!('y'), key!('Y')]);
        }
        if !from_traces {
            replaced.push(key!('v'));
        }
        if enter_replies {
            replaced.push(key!(Enter));
        }
        own.extend(
            hints
                .into_iter()
                .filter(|hint| !hint.keys.iter().any(|key| replaced.contains(key))),
        );
        if enter_replies {
            own.push(HintItem::new(key!(Enter), "reply").pinned());
        } else if self.selected_child_session().is_some() {
            own.push(HintItem::new(key!(Enter), "open subagent").pinned());
        }
        if !from_traces {
            own.push(HintItem::new(key!('v'), "copy mode").pinned());
        }
        own.push(HintItem::new(key!('V'), "select lines"));
        own.push(HintItem::new(key!('E'), "fold all"));
        own.push(HintItem::new(key!('o', CONTROL), "open all tool calls"));
        if !lines {
            return own;
        }
        if can_copy_block {
            own.push(HintItem::new(key!('y'), "copy block"));
        }
        own.push(HintItem::new(key!('Y'), "copy line"));
        if self.surface() == ViewSurface::Root
            && !esc_owned_before_agent
            && !self.esc_would_cancel_turn(esc_owned_before_agent)
            && self.line_mode_esc_leaves()
        {
            own.push(HintItem::new(key!(Esc), "prompt"));
        }
        own
    }
}
