//! What the chat says about text that is out of view: the question above the screen, and new text below it.

use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::{AgentView, HitArea, ViewSurface};
use crate::appearance::AppearanceConfig;
use crate::key;
use crate::render::line_utils::truncate_str;
use crate::scrollback::{EntryId, HorizontalLayout};
use crate::theme::Theme;
use crate::views::agent::AgentViewLayout;
use crate::views::shortcuts_bar::HintItem;

/// A shorter chat keeps all its rows for the text.
const MIN_HEIGHT_FOR_QUESTION: u16 = 8;

#[derive(Debug, Default)]
pub(crate) struct ScrolledAway {
    /// The row above the chat is taken for the question.
    reserved: bool,
    question: Option<(EntryId, String)>,
    pub(crate) hit_question: HitArea,
    /// The chat's content when its end was last on screen.
    seen: Option<u64>,
    new_activity: bool,
}

fn without_top_row(layout: &mut AgentViewLayout) {
    for area in [&mut layout.scrollback, &mut layout.scrollback_content] {
        area.y += 1;
        area.height = area.height.saturating_sub(1);
    }
}

impl AgentView {
    /// Take the chat's first row for the question when that has scrolled away.
    /// Prompts that stick to the top do this themselves; compact mode turns those off.
    pub(super) fn reserve_question_row(
        &mut self,
        layout: &mut AgentViewLayout,
        appearance: &AppearanceConfig,
    ) {
        self.scrolled_away.question = None;
        let wanted = appearance.prompt.compact
            && appearance.scrollback.display.sticky_headers
            && layout.scrollback_content.height >= MIN_HEIGHT_FOR_QUESTION
            && self.block_viewer.is_none();
        if !wanted {
            self.scrolled_away.reserved = false;
            return;
        }
        self.sync_pending_user_input_marks();
        self.scrollback.set_cwd(Some(self.session.cwd.clone()));
        let content = layout.scrollback_content;
        let _ = self.sync_inline_edit_layout(content.width);
        // Mostly the answer is the last frame's, so the chat is laid out once.
        for _ in 0..2 {
            let reserved = self.scrolled_away.reserved;
            self.scrollback
                .prepare_layout(content.width, content.height - u16::from(reserved));
            let question = self.scrollback.question_above();
            self.scrolled_away.reserved = question.is_some();
            self.scrolled_away.question = question;
            if self.scrolled_away.reserved == reserved {
                break;
            }
        }
        self.keep_question_row(layout);
    }

    /// The same row again, for a layout computed anew in the same frame.
    pub(super) fn keep_question_row(&self, layout: &mut AgentViewLayout) {
        if self.scrolled_away.reserved {
            without_top_row(layout);
        }
    }

    /// Draw the question on the row above `chat`, the drawn chat's area.
    pub(super) fn paint_question_row(&mut self, buf: &mut Buffer, chat: Rect, theme: &Theme) {
        let Some((_, text)) = &self.scrolled_away.question else {
            self.scrolled_away.hit_question.clear();
            return;
        };
        let row = Rect {
            y: chat.y.saturating_sub(1),
            height: 1,
            ..chat
        };
        let config = &self.scrollback.appearance().scrollback.layout;
        let x = HorizontalLayout::new(row, config).selection_area().x + 2 + config.block_pad_left;
        let arrow = crate::glyphs::prompt_arrow();
        let text_x = x + arrow.width() as u16;
        let width = usize::from(row.right().saturating_sub(text_x + 1));
        if width == 0 {
            self.scrolled_away.hit_question.clear();
            return;
        }
        let color = if self.scrolled_away.hit_question.hovered {
            theme.text_primary
        } else {
            theme.text_secondary
        };
        buf.set_string(x, row.y, arrow, Style::new().fg(theme.accent_user));
        buf.set_string(
            text_x,
            row.y,
            truncate_str(text, width),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        );
        self.scrolled_away.hit_question.set(Some(row));
    }

    /// Bring the question on the first row back into view.
    pub(in crate::app) fn go_to_question(&mut self) {
        if let Some((id, _)) = self.scrolled_away.question.take() {
            self.scrollback.jump_to_entry(id);
        }
    }

    /// Note whether text arrived while the chat's end was out of view. Call once the chat is laid out.
    pub(super) fn track_new_activity(&mut self) {
        let content = self.scrollback.content_generation();
        let away = !self.scrollback.is_follow_mode() && self.scrollback.has_content_below();
        let state = &mut self.scrolled_away;
        let seen = *state.seen.get_or_insert(content);
        if away {
            state.new_activity |= seen != content;
        } else {
            state.seen = Some(content);
            state.new_activity = false;
        }
    }

    /// Esc goes back to the latest text: some arrived out of view, and nothing else is waiting for that key.
    fn esc_returns_to_latest(&self) -> bool {
        self.scrolled_away.new_activity
            && self.surface() == ViewSurface::Root
            // There Esc goes back to the list or the workflow.
            && self.trace_return.is_none()
            && !self.in_dashboard_overlay
            && !self.is_minimal_mode()
            && self.scrollback_search.is_none()
            && self.no_esc_consumer_pending()
            && self.no_input_overlay_pending()
            && !(crate::app::esc_cancels_turn() && self.stoppable_activity_running())
    }

    /// Go back to the latest text if that is what Esc does now.
    pub(super) fn esc_to_latest(&mut self) -> bool {
        if !self.esc_returns_to_latest() {
            return false;
        }
        self.scrollback.goto_bottom();
        self.scrolled_away.new_activity = false;
        true
    }

    /// Put `Esc latest` in place of what the footer says about Esc otherwise.
    pub(super) fn add_latest_hint(&self, hints: &mut Vec<HintItem>) {
        if !self.esc_returns_to_latest() {
            return;
        }
        hints.retain(|hint| !hint.keys.iter().any(|key| key.code == KeyCode::Esc));
        hints.insert(0, HintItem::new(key!(Esc), "latest").pinned());
    }

    /// `New activity · ↓ Back to bottom · esc`, centred on row `y`. False when nothing new arrived, or it does not fit.
    pub(super) fn paint_new_activity(
        &mut self,
        buf: &mut Buffer,
        chat: Rect,
        y: u16,
        theme: &Theme,
    ) -> bool {
        if !self.scrolled_away.new_activity {
            return false;
        }
        let news = " New activity";
        let mut back = " \u{b7} \u{2193} Back to bottom".to_owned();
        if self.esc_returns_to_latest() {
            back.push_str(" \u{b7} esc");
        }
        back.push(' ');
        let width = (news.width() + back.width()) as u16;
        if width > chat.width {
            return false;
        }
        let x = chat.x + (chat.width - width) / 2;
        let back_color = if self.hit_follow_indicator.hovered {
            theme.text_primary
        } else {
            theme.gray_bright
        };
        let news_style = Style::new()
            .fg(theme.accent_user)
            .bg(theme.bg_base)
            .add_modifier(Modifier::BOLD);
        buf.set_string(x, y, news, news_style);
        let back_style = Style::new().fg(back_color).bg(theme.bg_base);
        buf.set_string(x + news.width() as u16, y, &back, back_style);
        self.hit_follow_indicator
            .set(Some(Rect::new(x, y, width, 1)));
        true
    }
}
