//! What the list says about states in words: the counts on its top line, and the Status and Updated columns it has
//! room for when it takes the whole width.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::{Item, ItemSource, SidebarMode};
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
    if matches!(item.source, ItemSource::ExternalReadOnly) {
        return match item.state {
            RowState::Working => "Read-only · busy",
            RowState::NeedsInput => "Read-only · ask",
            _ => "Read-only",
        };
    }
    match item.state {
        RowState::NeedsInput => "Needs you",
        RowState::Working => "Working",
        RowState::Idle | RowState::Completed if item.background => "Ready, bg",
        RowState::Idle | RowState::Completed => "Ready",
        RowState::Inactive => "Resumable",
        RowState::Failed => "Failed",
        RowState::Blocked => "Blocked",
    }
}

/// Second line of a 2-row session card:
/// - Viable local: `Ready · 7m`, `Resumable · 2h`, `Working · now`
/// - Viable other window: `Window · Ready · 2m`
/// - Read-only external terminal: `Read-only · Claude · 7m`
/// In flat modes (`Recent` / `Active`), appends the short project name (`· grok-build`).
pub(super) fn subtitle(item: &Item, mode: SidebarMode, project_label: Option<&str>) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(4);
    match item.source {
        ItemSource::ExternalReadOnly => {
            parts.push(status_word(item));
            if !item.agent_kind.is_empty() {
                parts.push(&item.agent_kind);
            }
        }
        ItemSource::PeerWindow => {
            parts.push("Window");
            parts.push(status_word(item));
        }
        ItemSource::Local => {
            parts.push(status_word(item));
        }
    }
    if !item.age.is_empty() {
        parts.push(&item.age);
    }
    if !mode.is_grouped()
        && let Some(project) = project_label
        && !project.is_empty()
    {
        parts.push(project);
    }
    parts.join(" · ")
}

/// Compact top counts (`All 15  Needs you 0  Viable 10`) with right padding so text never touches the divider.
pub(super) fn draw_counts(
    buf: &mut Buffer,
    row: Rect,
    theme: &Theme,
    mode: SidebarMode,
    items: &[Item],
) {
    let count =
        |wanted: fn(RowState) -> bool| items.iter().filter(|item| wanted(item.state)).count();
    let total = items.len();
    let needs = count(|state| state == RowState::NeedsInput);
    let working = count(|state| state == RowState::Working);
    let viable = items.iter().filter(|item| item.is_viable()).count();

    let max_x = row.right().saturating_sub(1);
    let mut x = row.x + 1;

    let pill_label = format!(" {} {total} ", mode.pill_label());
    let pill_w = pill_label.width() as u16;
    if x + pill_w <= max_x {
        buf.set_string(
            x,
            row.y,
            &pill_label,
            Style::new()
                .fg(theme.text_primary)
                .bg(theme.bg_highlight)
                .add_modifier(Modifier::BOLD),
        );
        x += pill_w + 2;
    }

    let mut pairs: Vec<(&str, usize, ratatui::style::Color)> =
        vec![("Needs you", needs, theme.warning)];
    if working > 0 {
        pairs.push(("Working", working, theme.accent_running));
    } else if mode == SidebarMode::ByProject && viable < total {
        pairs.push(("Viable", viable, theme.accent_success));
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
