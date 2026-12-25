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

/// The right end of a line that has no Status column: the age, unless the state says more.
pub(super) fn short_status(item: &Item) -> String {
    match item.state {
        RowState::NeedsInput => "needs you".to_owned(),
        _ if item.background => format!("bg {}", item.age),
        _ => item.age.clone(),
    }
}

/// ` Needs you 0  Working 2  Ready 5  Inactive 40`, as far as it fits.
pub(super) fn draw_counts(buf: &mut Buffer, row: Rect, theme: &Theme, items: &[Item]) {
    let count =
        |wanted: fn(RowState) -> bool| items.iter().filter(|item| wanted(item.state)).count();
    let counts = [
        (
            "Needs you",
            count(|state| state == RowState::NeedsInput),
            theme.warning,
        ),
        (
            "Working",
            count(|state| state == RowState::Working),
            theme.accent_running,
        ),
        (
            "Ready",
            count(|state| matches!(state, RowState::Idle | RowState::Completed)),
            theme.text_primary,
        ),
        (
            "Inactive",
            count(|state| state == RowState::Inactive),
            theme.text_secondary,
        ),
    ];
    let mut x = row.x + 1;
    for (label, count, color) in counts {
        let number = count.to_string();
        let width = (label.width() + 1 + number.width()) as u16;
        if x + width > row.right() {
            break;
        }
        buf.set_string(x, row.y, label, theme.dim());
        let mut style = theme.dim();
        if count > 0 {
            style = Style::new().fg(color).add_modifier(Modifier::BOLD);
        }
        buf.set_string(x + label.width() as u16 + 1, row.y, &number, style);
        // Beside the chat there is room for one column between counts only.
        x += width + if row.width < MIN_TABLE { 1 } else { 2 };
    }
}
