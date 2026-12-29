//! What the list says about states in words: the counts on its top line, and the Status and Updated columns it has
//! room for when it takes the whole width.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::Item;
use crate::theme::Theme;
use crate::views::dashboard::RowState;

/// `Needs you`, `Ready, bg` and the like.
const STATUS_WIDTH: u16 = 10;
const UPDATED_WIDTH: u16 = 8;
/// Narrower than this, the columns would leave too little of a title.
const MIN_TABLE: u16 = 40;

/// Where the columns start, for a row whose last column is a margin.
#[derive(Debug, Clone, Copy)]
pub(super) struct Columns {
    pub status: u16,
    /// Exclusive right edge of the Updated column.
    pub updated_end: u16,
}

impl Columns {
    /// `None` when the list has only room for a title and an age.
    pub(super) fn of(row: Rect) -> Option<Self> {
        if row.width < MIN_TABLE {
            return None;
        }
        let updated_end = row.right() - 1;
        Some(Self {
            status: updated_end - UPDATED_WIDTH - STATUS_WIDTH,
            updated_end,
        })
    }

    pub(super) fn draw_titles(self, buf: &mut Buffer, row: Rect, theme: &Theme) {
        let style = theme.dim();
        buf.set_string(row.x + 3, row.y, "Task", style);
        buf.set_string(self.status, row.y, "Status", style);
        let updated = "Updated";
        buf.set_string(
            self.updated_end - updated.len() as u16,
            row.y,
            updated,
            style,
        );
    }
}

pub(super) fn status_word(item: &Item) -> &'static str {
    match item.state {
        RowState::NeedsInput => "Needs you",
        RowState::Working => "Working",
        RowState::Idle | RowState::Completed if item.background => "Ready, bg",
        RowState::Idle | RowState::Completed => "Ready",
        RowState::Inactive => "Inactive",
        RowState::Failed => "Failed",
        RowState::Blocked => "Blocked",
    }
}

/// Second line of a 2-row session card: `Ready · 7m`, `Working · now`, `Inactive · 3h`.
pub(super) fn subtitle(item: &Item) -> String {
    let word = status_word(item);
    if item.age.is_empty() {
        word.to_owned()
    } else {
        format!("{word} · {}", item.age)
    }
}

/// Compact top counts (`All 15  Needs you 0  Working 2`) with right padding so text never touches the divider.
pub(super) fn draw_counts(buf: &mut Buffer, row: Rect, theme: &Theme, items: &[Item]) {
    let count =
        |wanted: fn(RowState) -> bool| items.iter().filter(|item| wanted(item.state)).count();
    let total = items.len();
    let needs = count(|state| state == RowState::NeedsInput);
    let working = count(|state| state == RowState::Working);

    let max_x = row.right().saturating_sub(1);
    let mut x = row.x + 1;

    let all_label = format!(" All {total} ");
    let all_w = all_label.width() as u16;
    if x + all_w <= max_x {
        buf.set_string(
            x,
            row.y,
            &all_label,
            Style::new()
                .fg(theme.text_primary)
                .bg(theme.bg_highlight)
                .add_modifier(Modifier::BOLD),
        );
        x += all_w + 2;
    }

    let mut pairs: Vec<(&str, usize, ratatui::style::Color)> = vec![("Needs you", needs, theme.warning)];
    if working > 0 {
        pairs.push(("Working", working, theme.accent_running));
    }
    for (label, value, color) in pairs {
        let number = value.to_string();
        let width = (label.width() + 1 + number.width()) as u16;
        if x + width > max_x {
            break;
        }
        buf.set_string(x, row.y, label, theme.dim());
        let style = if value > 0 {
            Style::new().fg(color).add_modifier(Modifier::BOLD)
        } else {
            theme.dim()
        };
        buf.set_string(x + label.width() as u16 + 1, row.y, &number, style);
        x += width + 2;
    }
}
