//! The slim session list at the left of the chat: `+ New Agent`, then every session grouped by project, one line each.
//! This file owns the list's state, order, scrolling and drawing. [`crate::app::session_sidebar`] builds its rows from the
//! dashboard's and routes input; `dispatch::session_sidebar` opens sessions.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;

use crate::actions::{ActionId, ActionRegistry};
use crate::app::agent::AgentId;
use crate::app::app_view::ActiveView;
use crate::app::roster::RosterEntry;
use crate::key;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::dashboard::animation::SPINNER_DIVISOR;
use crate::views::dashboard::render::{state_color, state_icon};
use crate::views::dashboard::{DashboardRowId, RowState};
use crate::views::shortcuts_bar::{HintItem, PendingHint, ShortcutsBar};

mod folders;
mod status;

/// Columns the list takes beside the chat, its divider included.
pub(crate) const WIDTH: u16 = 36;
/// The chat keeps at least this much; on a narrower terminal the list and the chat take turns.
const MIN_CHAT: u16 = 48;
const SPINNER_FRAME: Duration = Duration::from_millis(130);
/// A shorter list keeps its lines for sessions.
const MIN_HEIGHT_FOR_COUNTS: u16 = 10;
const NEW_AGENT_LABEL: &str = "+ New Agent";

/// What the list asks the dispatcher to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarAction {
    /// Show the chat under the cursor and give it the keyboard, or start a session from `+ New Agent`.
    Open,
    /// Immediately preview/switch to the chat under the cursor while keeping focus in the sidebar.
    Preview,
    /// Return to the chat the list was opened from.
    Back,
    /// Leave the list for the full-screen picker, which searches older sessions.
    Search,
}

/// Where a session runs and whether Grok can interact with it directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ItemSource {
    /// Open in this window or resumable from disk (interactive / viable).
    #[default]
    Local,
    /// Live in another Grok window reachable over its peer socket (interactive / viable).
    PeerWindow,
    /// Plain Claude CLI running in its own terminal (view full transcript read-only).
    ExternalReadOnly,
}

/// Grouping and filter mode cycled by `Ctrl+G` (Codex Command Center style).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SidebarMode {
    /// All sessions grouped by project, viable sessions first.
    #[default]
    ByProject,
    /// Only viable interactive sessions (excludes read-only external terminals), grouped by project.
    Viable,
    /// Only Claude sessions (viable and external read-only clearly labeled), grouped by project.
    Claude,
    /// All sessions in flat chronological order, newest first.
    Recent,
    /// Live / working / needs-you / open sessions only, newest first.
    Active,
}

impl SidebarMode {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::ByProject => Self::Viable,
            Self::Viable => Self::Claude,
            Self::Claude => Self::Recent,
            Self::Recent => Self::Active,
            Self::Active => Self::ByProject,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ByProject => "by Project",
            Self::Viable => "Viable",
            Self::Claude => "Claude",
            Self::Recent => "Recent",
            Self::Active => "Active",
        }
    }

    pub(crate) fn pill_label(self) -> &'static str {
        match self {
            Self::ByProject => "All",
            Self::Viable => "Viable",
            Self::Claude => "Claude",
            Self::Recent => "Recent",
            Self::Active => "Active",
        }
    }

    pub(crate) fn is_grouped(self) -> bool {
        matches!(self, Self::ByProject | Self::Viable | Self::Claude)
    }

    fn matches(self, item: &Item) -> bool {
        match self {
            Self::ByProject | Self::Recent => true,
            Self::Viable => item.is_viable(),
            Self::Claude => item.is_claude(),
            Self::Active => {
                item.is_live()
                    || item.running
                    || item.background
                    || matches!(item.id, DashboardRowId::TopLevel(_))
            }
        }
    }
}

/// One session line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub id: DashboardRowId,
    pub session: Option<String>,
    pub name: String,
    pub state: RowState,
    pub changed: SystemTime,
    pub age: String,
    /// The project's path, `~`-shortened; sessions with the same one share a header.
    pub project: String,
    pub cwd: PathBuf,
    pub conversation: bool,
    /// A turn runs in it now, or waits for the user; reading a saved session in does not count.
    pub running: bool,
    /// Subagents or commands it started still run although its turn ended.
    pub background: bool,
    /// Whether this session is local/resumable, another Grok window, or a read-only external terminal.
    pub source: ItemSource,
    /// Short agent family name ("Claude", "Grok", "Pi", etc.) for filtering and labeling.
    pub agent_kind: String,
}

impl Item {
    fn is_live(&self) -> bool {
        matches!(self.state, RowState::Working | RowState::NeedsInput)
    }

    pub(crate) fn is_viable(&self) -> bool {
        !matches!(self.source, ItemSource::ExternalReadOnly)
    }

    pub(crate) fn is_claude(&self) -> bool {
        self.agent_kind.eq_ignore_ascii_case("claude")
    }

    /// A saved session keeps its place in the list when loading it changes its row id.
    fn is_same(&self, id: &DashboardRowId, session: Option<&str>) -> bool {
        self.id == *id || (session.is_some() && self.session.as_deref() == session)
    }
}

#[derive(Debug, Clone, Default)]
enum Cursor {
    #[default]
    New,
    Row {
        id: DashboardRowId,
        session: Option<String>,
    },
    /// The line that stands for a project's other sessions.
    More { project: String },
}

/// The chat on screen when the list took the keyboard.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Origin {
    pub view: ActiveView,
    /// It was opened from the full-screen dashboard, so Esc in it returns there.
    pub overlay: bool,
}

/// A visual row under `+ New Agent`; numbers are positions in the list's items.
enum Line {
    Spacer,
    Header { at: usize, count: usize },
    RowTop(usize),
    RowSub(usize),
    /// `hidden` sessions of the project of item `at` are not shown; 0 once all of them are.
    More {
        at: usize,
        hidden: usize,
    },
}

impl Line {
    fn is_stop(&self) -> bool {
        matches!(self, Line::RowTop(_) | Line::More { .. })
    }
}

pub(crate) struct SessionSidebar {
    pub open: bool,
    /// The list has the keyboard.
    pub focused: bool,
    pub origin: Option<Origin>,
    /// The unused home session, set aside while browsing away from the welcome screen so Esc can return to it.
    pub held_home: Option<AgentId>,
    /// When the saved sessions are read again; `None` is now.
    pub poll_at: Option<Instant>,
    /// When rows held back by the rebuild throttle are due.
    pub recheck_at: Option<Instant>,
    /// When an unloaded saved session under the cursor auto-opens after the user pauses on it.
    pub preview_at: Option<Instant>,
    pub built_at: Option<Instant>,
    /// Saved sessions of every project.
    pub roster: Vec<RosterEntry>,
    pub loaded: bool,
    pub empty_answers: u8,
    /// An all-projects catalog was asked of the external agent for this list.
    pub catalog_asked: bool,
    /// Project of each session directory already looked up: a worktree maps to its main repository, others to themselves.
    pub projects: HashMap<PathBuf, String>,
    /// A left press began on the list, so its drag and release are not the chat's.
    pub pressed: bool,
    /// Full unfiltered items so `Ctrl+G` switches views immediately without waiting for a refresh.
    all_items: Vec<Item>,
    items: Vec<Item>,
    headers: Vec<String>,
    mode: SidebarMode,
    folders: folders::Folders,
    cursor: Cursor,
    hovered: Option<usize>,
    scroll: usize,
    /// Bring the cursor into view at the next draw; while the chat has the keyboard, the open chat's row.
    follow: bool,
    /// The wheel moved the list, so new rows must not pull it back.
    scrolled: bool,
    /// The chat on screen at the last draw.
    shown: Option<AgentId>,
    area: Option<Rect>,
    alone: bool,
    /// (screen row, cursor index) of each line drawn last.
    hits: Vec<(u16, usize)>,
    list_h: usize,
    started: Instant,
    spinner_frame: u64,
}

impl Default for SessionSidebar {
    fn default() -> Self {
        Self {
            open: false,
            focused: false,
            origin: None,
            held_home: None,
            poll_at: None,
            recheck_at: None,
            preview_at: None,
            built_at: None,
            roster: Vec::new(),
            loaded: false,
            empty_answers: 0,
            catalog_asked: false,
            projects: HashMap::new(),
            pressed: false,
            all_items: Vec::new(),
            items: Vec::new(),
            headers: Vec::new(),
            mode: SidebarMode::ByProject,
            folders: folders::Folders::default(),
            cursor: Cursor::New,
            hovered: None,
            scroll: 0,
            follow: true,
            scrolled: false,
            shown: None,
            area: None,
            alone: false,
            hits: Vec::new(),
            list_h: 10,
            started: Instant::now(),
            spinner_frame: 0,
        }
    }
}

impl SessionSidebar {
    pub(crate) fn fits_beside_chat(width: u16) -> bool {
        width >= WIDTH + MIN_CHAT
    }

    /// Divide the screen into (list, chat). `None` for a part that is not drawn this frame.
    pub(crate) fn split(&mut self, screen: Rect, visible: bool) -> (Option<Rect>, Option<Rect>) {
        self.alone = false;
        self.area = None;
        if visible && Self::fits_beside_chat(screen.width) {
            let list = Rect { width: WIDTH, ..screen };
            let chat = Rect {
                x: screen.x + WIDTH,
                width: screen.width - WIDTH,
                ..screen
            };
            self.area = Some(list);
            return (Some(list), Some(chat));
        }
        if visible && self.focused {
            self.alone = true;
            self.area = Some(screen);
            return (Some(screen), None);
        }
        (None, Some(screen))
    }

    pub(crate) fn contains(&self, column: u16, row: u16) -> bool {
        self.area
            .is_some_and(|area| area.contains(Position::new(column, row)))
    }

    /// True when a click at `(column, row)` landed on the `by Project ^g` filter badge in the header row.
    pub(crate) fn hits_mode_toggle(&self, column: u16, row: u16) -> bool {
        self.area.is_some_and(|area| {
            row == area.y
                && column >= area.x + NEW_AGENT_LABEL.len() as u16 + 2
                && column < area.right().saturating_sub(1)
        })
    }

    /// Update hovered stop index (from mouse motion). Returns whether the hovered row changed.
    pub(crate) fn set_hovered(&mut self, index: Option<usize>) -> bool {
        if self.hovered == index {
            return false;
        }
        self.hovered = index;
        true
    }

    /// Cycle grouping/filter mode (`by Project` → `Viable` → `Claude` → `Recent` → `Active`).
    pub(crate) fn cycle_mode(&mut self) {
        self.mode = self.mode.next();
        self.rebuild_visible_items(false);
        self.follow = true;
        self.scrolled = false;
    }

    /// Replace the rows. Newest first, by project and within one; while the list has the keyboard, rows already in it
    /// keep their places so none moves under the cursor.
    /// Returns whether anything on screen changed, and whether a session stopped working (its saved age is then stale).
    pub(crate) fn set_items(&mut self, items: Vec<Item>) -> (bool, bool) {
        let stopped = self.all_items.iter().any(|old| {
            old.is_live()
                && items
                    .iter()
                    .any(|new| new.is_same(&old.id, old.session.as_deref()) && !new.is_live())
        });
        self.all_items = items;
        let changed = self.rebuild_visible_items(self.focused);
        (changed, stopped)
    }

    fn rebuild_visible_items(&mut self, keep_order: bool) -> bool {
        let old_cursor = self.cursor_index();
        let now = SystemTime::now();
        let recency = |item: &Item| if item.running { now } else { item.changed };
        let filtered: Vec<Item> = self
            .all_items
            .iter()
            .filter(|item| self.mode.matches(item))
            .cloned()
            .collect();
        let ranks: Vec<usize> = filtered
            .iter()
            .map(|item| {
                if !keep_order {
                    return usize::MAX;
                }
                self.items
                    .iter()
                    .position(|old| old.is_same(&item.id, item.session.as_deref()))
                    .unwrap_or(usize::MAX)
            })
            .collect();

        let items: Vec<Item> = if self.mode.is_grouped() {
            let mut groups: HashMap<String, (usize, bool, SystemTime)> = HashMap::new();
            for (item, rank) in filtered.iter().zip(&ranks) {
                let best = groups.entry(item.project.clone()).or_insert((
                    *rank,
                    item.is_viable(),
                    recency(item),
                ));
                best.0 = best.0.min(*rank);
                best.1 |= item.is_viable();
                best.2 = best.2.max(recency(item));
            }
            let mut keyed: Vec<_> = filtered
                .into_iter()
                .zip(ranks)
                .map(|(item, rank)| {
                    let (group_rank, group_has_viable, group_changed) = groups
                        .get(&item.project)
                        .copied()
                        .unwrap_or((rank, item.is_viable(), recency(&item)));
                    // Within each project group, viable interactive sessions always sort above
                    // read-only external terminals so resumable chats aren't buried behind them.
                    let key = (
                        group_rank,
                        !group_has_viable,
                        std::cmp::Reverse(group_changed),
                        item.project.clone(),
                        rank,
                        !item.is_viable(),
                        std::cmp::Reverse(recency(&item)),
                    );
                    (key, item)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            keyed.into_iter().map(|(_, item)| item).collect()
        } else {
            let mut keyed: Vec<_> = filtered
                .into_iter()
                .zip(ranks)
                .map(|(item, rank)| {
                    let key = (
                        rank,
                        std::cmp::Reverse(recency(&item)),
                        !item.is_viable(),
                        item.project.clone(),
                    );
                    (key, item)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            keyed.into_iter().map(|(_, item)| item).collect()
        };

        let changed = items != self.items;
        if changed {
            self.headers = headers(&items);
            self.items = items;
            // Rows that arrive above it must not push the marked one out of view.
            self.follow |= !self.scrolled;
        }
        if !matches!(self.cursor, Cursor::New) {
            // Its line may be gone; the one that took its place is the nearest.
            let index = match self.cursor_index() {
                0 => old_cursor.min(self.stops()),
                index => index,
            };
            self.set_cursor_index(index);
        }
        changed
    }

    /// How many stops the cursor can rest on, besides `+ New Agent`.
    fn stops(&self) -> usize {
        self.lines().iter().filter(|line| line.is_stop()).count()
    }

    /// 0 is `+ New Agent`, then the stops from 1, spacers/headers/sub-rows left out.
    fn cursor_index(&self) -> usize {
        if matches!(self.cursor, Cursor::New) {
            return 0;
        }
        self.lines()
            .iter()
            .filter(|line| line.is_stop())
            .position(|line| self.is_cursor_line(line))
            .map_or(0, |i| i + 1)
    }

    pub(crate) fn set_cursor_index(&mut self, index: usize) {
        let line = index
            .checked_sub(1)
            .and_then(|i| self.lines().into_iter().filter(Line::is_stop).nth(i));
        self.cursor = match line {
            Some(Line::RowTop(i)) => self.items.get(i).map_or(Cursor::New, row_cursor),
            Some(Line::More { at, .. }) => {
                self.items.get(at).map_or(Cursor::New, |item| Cursor::More {
                    project: item.project.clone(),
                })
            }
            Some(Line::Spacer | Line::Header { .. } | Line::RowSub(_)) | None => Cursor::New,
        };
    }

    /// Put the cursor on the open chat's row, or on `+ New Agent` when it has none.
    pub(crate) fn select_agent(&mut self, agent: Option<AgentId>) {
        self.cursor = agent
            .and_then(|id| {
                self.items
                    .iter()
                    .find(|item| item.id == DashboardRowId::TopLevel(id))
            })
            .map_or(Cursor::New, row_cursor);
        self.follow = true;
        self.scrolled = false;
    }

    /// Put the cursor on the session `delta` rows away from the open chat's, wrapping at the ends.
    /// Without a row for the open chat it takes the first one, or the last when going back.
    /// False, with the cursor where it was, when there is no other session.
    pub(crate) fn select_beside(&mut self, open: Option<AgentId>, delta: isize) -> bool {
        let before = self.cursor.clone();
        let mut rows = Vec::new();
        for index in 0..=self.stops() {
            self.set_cursor_index(index);
            if matches!(self.cursor, Cursor::Row { .. }) {
                rows.push(self.cursor.clone());
            }
        }
        self.cursor = before;
        let at = open.and_then(|open| {
            rows.iter().position(
                |row| matches!(row, Cursor::Row { id, .. } if *id == DashboardRowId::TopLevel(open)),
            )
        });
        let next = match at {
            Some(at) => (at as isize + delta).rem_euclid(rows.len() as isize) as usize,
            None if delta < 0 => rows.len().saturating_sub(1),
            None => 0,
        };
        if at == Some(next) {
            return false;
        }
        let Some(cursor) = rows.into_iter().nth(next) else {
            return false;
        };
        self.cursor = cursor;
        self.follow = true;
        self.scrolled = false;
        true
    }

    /// Move the cursor by `delta` rows, stopping at both ends.
    pub(crate) fn step(&mut self, delta: isize) {
        let index = self
            .cursor_index()
            .saturating_add_signed(delta)
            .min(self.stops());
        self.set_cursor_index(index);
        self.follow = true;
        self.scrolled = false;
    }

    pub(crate) fn page(&self) -> isize {
        self.list_h.saturating_sub(1).max(1) as isize
    }

    pub(crate) fn scroll_by(&mut self, delta: isize) {
        self.scroll = self.scroll.saturating_add_signed(delta);
        self.follow = false;
        self.scrolled = true;
    }

    /// The session under the cursor; `None` on `+ New Agent` and on the line for a project's other sessions.
    pub(crate) fn selected(&self) -> Option<&Item> {
        let Cursor::Row { id, session } = &self.cursor else {
            return None;
        };
        self.items
            .iter()
            .find(|item| item.is_same(id, session.as_deref()))
    }

    /// Cursor index of the line at screen row `y`, as drawn last.
    pub(crate) fn hit(&self, y: u16) -> Option<usize> {
        self.hits
            .iter()
            .find(|(row, _)| *row == y)
            .map(|(_, index)| *index)
    }

    pub(crate) fn has_working(&self) -> bool {
        self.items.iter().any(|item| item.state == RowState::Working)
    }

    /// Advance the running marks; true when they changed.
    pub(crate) fn advance_spinner(&mut self) -> bool {
        let frame = (self.started.elapsed().as_millis() / SPINNER_FRAME.as_millis()) as u64;
        let changed = frame != self.spinner_frame;
        self.spinner_frame = frame;
        changed && self.has_working()
    }

    pub(crate) fn draw(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        theme: &Theme,
        open: Option<AgentId>,
    ) {
        self.hits.clear();
        if area.width < 16 || area.height < 2 {
            return;
        }
        buf.set_style(area, Style::new().fg(theme.text_primary).bg(theme.bg_base));
        let border = if self.focused {
            theme.prompt_border_active
        } else {
            theme.panel_border_fg()
        };
        let edge = area.right() - 1;
        for y in area.top()..area.bottom() {
            buf.set_string(edge, y, "│", Style::new().fg(border));
        }
        if open != self.shown {
            self.shown = open;
            self.scrolled = false;
            self.follow = true;
        }

        // `+ New Agent` on the left and the active `Ctrl+G` filter badge (`by Project ^g`) on the right.
        let row = Rect {
            width: area.width - 1,
            height: 1,
            ..area
        };
        buf.set_string(
            row.x + 1,
            row.y,
            NEW_AGENT_LABEL,
            Style::new()
                .fg(theme.accent_user)
                .add_modifier(Modifier::BOLD),
        );
        let mode_label = self.mode.label();
        let mode_key = " ^g";
        let mode_total_w = (mode_label.width() + mode_key.width()) as u16;
        let left_end = row.x + 1 + NEW_AGENT_LABEL.width() as u16 + 1;
        if row.right().saturating_sub(1) >= left_end + mode_total_w {
            let mode_x = row.right() - 1 - mode_total_w;
            let mode_style = if self.mode == SidebarMode::ByProject {
                theme.muted()
            } else {
                Style::new()
                    .fg(theme.accent_user)
                    .add_modifier(Modifier::BOLD)
            };
            buf.set_string(mode_x, row.y, mode_label, mode_style);
            buf.set_string(mode_x + mode_label.width() as u16, row.y, mode_key, theme.dim());
        }
        self.paint_highlight(
            buf,
            row,
            theme,
            matches!(self.cursor, Cursor::New),
            false,
            self.hovered == Some(0),
        );
        self.hits.push((row.y, 0));

        let columns = self.alone.then(|| status::Columns::of(row)).flatten();
        let mut head = 1;
        if area.height >= MIN_HEIGHT_FOR_COUNTS && (!self.all_items.is_empty() || self.loaded) {
            let counts = Rect { y: row.y + head, ..row };
            status::draw_counts(buf, counts, theme, self.mode, &self.items);
            head += 1;
            if let Some(columns) = columns {
                columns.draw_titles(buf, Rect { y: row.y + head, ..row }, theme);
                head += 1;
            }
            // Subtle divider between the sticky header and scrollable groups (Codex style).
            if row.width >= 4 && area.height > head + 1 {
                let rule = "─".repeat(usize::from(row.width - 2));
                buf.set_string(
                    row.x + 1,
                    row.y + head,
                    rule,
                    Style::new().fg(theme.panel_border_fg()),
                );
                head += 1;
            }
        }

        if self.items.is_empty() {
            let text = if !self.loaded {
                "Loading sessions…"
            } else if !self.all_items.is_empty() {
                "No matches (^g to switch)"
            } else {
                "No sessions yet"
            };
            let width = usize::from(row.width).saturating_sub(2);
            if area.y + head < area.bottom() {
                buf.set_stringn(row.x + 1, area.y + head, text, width, theme.dim());
            }
            return;
        }

        let lines = self.lines();
        self.hold_shown_rows(&lines);
        let list_h = usize::from(area.height.saturating_sub(head));
        self.follow |= list_h != self.list_h && !self.scrolled;
        self.list_h = list_h;
        if std::mem::take(&mut self.follow) && self.list_h > 0 {
            let at = lines
                .iter()
                .position(|line| {
                    line.is_stop()
                        && if self.focused {
                            self.is_cursor_line(line)
                        } else {
                            self.is_open_line(line, open)
                        }
                })
                .unwrap_or(0);
            // Keep both lines of a 2-row card in view, and bring its group header along when it's first.
            let bottom = if matches!(lines.get(at), Some(Line::RowTop(_)))
                && matches!(lines.get(at + 1), Some(Line::RowSub(_)))
            {
                at + 1
            } else {
                at
            };
            let has_header = at > 0 && matches!(lines.get(at - 1), Some(Line::Header { .. }));
            let top = if has_header && self.list_h > 2 { at - 1 } else { at };
            if top < self.scroll {
                self.scroll = top;
            } else if bottom >= self.scroll + self.list_h {
                self.scroll = bottom + 1 - self.list_h;
            }
        }
        self.scroll = self.scroll.min(lines.len().saturating_sub(self.list_h));

        let mut stop = lines.iter().take(self.scroll).filter(|line| line.is_stop()).count();
        for (offset, line) in lines.iter().skip(self.scroll).take(self.list_h).enumerate() {
            let row = Rect {
                y: area.y + head + offset as u16,
                ..row
            };
            if line.is_stop() {
                stop += 1;
                self.hits.push((row.y, stop));
            } else if matches!(line, Line::RowSub(_)) && stop > 0 {
                // Clicking the second line of a card selects the same session.
                self.hits.push((row.y, stop));
            }
            let is_cursor = self.is_cursor_line(line);
            match line {
                Line::Spacer => {}
                Line::Header { at, count } => {
                    let name = self.headers.get(*at).map_or("", String::as_str);
                    let count_str = format!("  {count}");
                    let max_name = usize::from(row.width).saturating_sub(3 + count_str.width());
                    let name = truncate_str(name, max_name);
                    let style = theme.muted().add_modifier(Modifier::BOLD);
                    buf.set_string(row.x + 1, row.y, &name, style);
                    buf.set_string(
                        row.x + 1 + name.width() as u16,
                        row.y,
                        count_str,
                        theme.dim(),
                    );
                }
                Line::RowTop(i) => {
                    let Some(item) = self.items.get(*i) else {
                        continue;
                    };
                    let is_open = self.is_open_line(line, open);
                    let is_hovered = self.hovered == Some(stop);
                    self.paint_item_top(buf, row, theme, item, is_open, columns);
                    self.paint_highlight(buf, row, theme, is_cursor, is_open, is_hovered);
                }
                Line::RowSub(i) => {
                    let Some(item) = self.items.get(*i) else {
                        continue;
                    };
                    let is_open = self.is_open_line(line, open);
                    let is_hovered = stop > 0 && self.hovered == Some(stop);
                    let project_label = self.headers.get(*i).map(String::as_str);
                    self.paint_item_sub(buf, row, theme, item, is_open, project_label);
                    self.paint_highlight(buf, row, theme, is_cursor, is_open, is_hovered);
                }
                Line::More { hidden, .. } => {
                    let text = match hidden {
                        0 => "show fewer".to_owned(),
                        hidden => format!("{hidden} more"),
                    };
                    let is_hovered = self.hovered == Some(stop);
                    buf.set_string(row.x + 4, row.y, text, theme.dim());
                    self.paint_highlight(buf, row, theme, is_cursor, false, is_hovered);
                }
            }
        }
    }

    /// The list's own keys, over the chat's row of hints while the list has the keyboard.
    pub(crate) fn draw_footer(
        &self,
        row: Rect,
        buf: &mut Buffer,
        registry: &ActionRegistry,
        pending: Option<PendingHint>,
    ) {
        if row.is_empty() {
            return;
        }
        let enter = match self.more_hint() {
            Some(hint) => hint,
            None if self.selected().is_some() => "focus chat",
            None => "new agent",
        };
        let mut hints = vec![
            HintItem::paired(key!(Up), key!(Down), "preview"),
            HintItem::new(key!('g', CONTROL), "filter"),
            HintItem::paired(key!(Enter), key!(Right), enter),
            HintItem::new(key!(Esc), "back"),
            HintItem::new(key!('/'), "search"),
        ];
        if let Some(toggle) = registry.key_for(ActionId::ToggleSessionSidebar) {
            hints.push(HintItem::new(toggle, "close"));
        }
        if self.mode.is_grouped() && (self.selected().is_some() || self.more_hint().is_some()) {
            hints.push(HintItem::new(key!(' '), "all/fewer"));
        }
        hints.push(HintItem::paired(key!(PageUp), key!(PageDown), "page"));
        ShortcutsBar::new(&hints)
            .with_pending(pending)
            .render(row, buf);
    }

    /// The keys a chat's footer names: switch to the session above or below, and go to the list.
    pub(crate) fn chat_hints(registry: &ActionRegistry) -> Vec<HintItem> {
        let mut hints = vec![HintItem::paired(
            crate::key!('[', CONTROL),
            crate::key!(']', CONTROL),
            "prev/next session",
        )];
        if let Some(toggle) = registry.key_for(ActionId::ToggleSessionSidebar) {
            hints.push(HintItem::new(toggle, "sessions"));
        }
        hints
    }

    /// The key that opens the list, at the right end of the row of hints while the list is closed.
    /// Drawn only over blank cells, so it never covers another hint.
    pub(crate) fn draw_closed_hint(row: Rect, buf: &mut Buffer, registry: &ActionRegistry) {
        const HINT_WIDTH: u16 = 13;
        const MIN_ROW: u16 = 40;
        if row.is_empty() || row.width < MIN_ROW {
            return;
        }
        let Some(toggle) = registry.key_for(ActionId::ToggleSessionSidebar) else {
            return;
        };
        let area = Rect {
            x: row.right() - HINT_WIDTH,
            y: row.y,
            width: HINT_WIDTH,
            height: 1,
        };
        let blank = area
            .positions()
            .all(|at| buf.cell(at).is_some_and(|cell| cell.symbol() == " "));
        if !blank {
            return;
        }
        let hints = [HintItem::new(toggle, "sessions")];
        ShortcutsBar::new(&hints).render(area, buf);
    }

    /// Line 1 of a 2-row session card: distinct colored state/source icon + title.
    fn paint_item_top(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        item: &Item,
        is_open: bool,
        columns: Option<status::Columns>,
    ) {
        let (mark, mark_color) = match item.state {
            RowState::NeedsInput => ("◉", theme.warning),
            RowState::Working => (
                state_icon(RowState::Working, self.spinner_frame * SPINNER_DIVISOR),
                theme.accent_running,
            ),
            RowState::Failed => ("✕", theme.accent_error),
            RowState::Blocked => ("⊘", theme.warning),
            _ => match item.source {
                ItemSource::ExternalReadOnly => ("◫", theme.gray),
                ItemSource::PeerWindow => ("◈", theme.link_fg),
                ItemSource::Local => match item.state {
                    RowState::Idle | RowState::Completed => ("●", theme.link_fg),
                    RowState::Inactive => ("○", theme.accent_success),
                    state => (
                        state_icon(state, self.spinner_frame * SPINNER_DIVISOR),
                        state_color(state, theme),
                    ),
                },
            },
        };
        buf.set_string(row.x + 2, row.y, mark, Style::new().fg(mark_color));
        let name_end = if let Some(columns) = columns {
            let aside_style = match item.state {
                RowState::NeedsInput => Style::new().fg(theme.warning),
                _ => theme.dim(),
            };
            buf.set_string(columns.status, row.y, status::status_word(item), aside_style);
            let age_x = columns.updated_end.saturating_sub(item.age.width() as u16);
            buf.set_string(age_x, row.y, &item.age, theme.dim());
            columns.status
        } else {
            // Keep 1 column of breathing room before the vertical border.
            row.right().saturating_sub(1)
        };
        let color = match item.state {
            RowState::NeedsInput => theme.warning,
            RowState::Working => theme.text_primary,
            _ if is_open => theme.text_primary,
            _ if matches!(item.source, ItemSource::ExternalReadOnly) => theme.gray,
            RowState::Idle | RowState::Completed => theme.text_primary,
            _ => theme.text_secondary,
        };
        let mut style = Style::new().fg(color);
        if is_open || item.state == RowState::NeedsInput {
            style = style.add_modifier(Modifier::BOLD);
        }
        let name_x = row.x + 4;
        let name_w = usize::from(name_end.saturating_sub(name_x));
        buf.set_string(name_x, row.y, truncate_str(&item.name, name_w), style);
    }

    /// Line 2 of a 2-row session card: indented status, source/read-only label, and age.
    fn paint_item_sub(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        item: &Item,
        is_open: bool,
        project_label: Option<&str>,
    ) {
        let text = status::subtitle(item, self.mode, project_label);
        let style = match item.state {
            RowState::NeedsInput => Style::new().fg(theme.warning),
            RowState::Working => Style::new().fg(theme.accent_running),
            _ if matches!(item.source, ItemSource::ExternalReadOnly) => theme.dim(),
            _ if is_open => Style::new().fg(theme.text_secondary),
            _ => theme.dim(),
        };
        let sub_x = row.x + 4;
        let max_w = usize::from(row.right().saturating_sub(sub_x + 1));
        buf.set_string(sub_x, row.y, truncate_str(&text, max_w), style);
    }

    /// The cursor shows only while the list has the keyboard; the open chat's row is always marked.
    fn paint_highlight(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        cursor: bool,
        is_open: bool,
        hovered: bool,
    ) {
        let cursor = cursor && self.focused;
        if cursor || (is_open && !self.focused) {
            buf.set_style(row, theme.selection_overlay());
        } else if is_open || hovered {
            buf.set_style(row, theme.hover_overlay());
        }
        // The open chat keeps its mark while the keyboard is in the chat, or on another row.
        if cursor || is_open {
            let bar = crate::glyphs::selection_bar();
            let color = if cursor || !self.focused {
                theme.accent_user
            } else {
                theme.gray
            };
            buf.set_string(row.x, row.y, bar, Style::new().fg(color));
        }
    }
}

fn row_cursor(item: &Item) -> Cursor {
    Cursor::Row {
        id: item.id.clone(),
        session: item.session.clone(),
    }
}

/// The last part of a project's path.
fn base_name(project: &str) -> &str {
    project
        .split('/')
        .filter(|part| !part.is_empty())
        .next_back()
        .unwrap_or(project)
}

/// Each row's project name: the directory's own name, with its parent when two projects share it.
fn headers(items: &[Item]) -> Vec<String> {
    let mut sharing: HashMap<&str, HashSet<&str>> = HashMap::new();
    for item in items {
        sharing
            .entry(base_name(&item.project))
            .or_default()
            .insert(item.project.as_str());
    }
    items
        .iter()
        .map(|item| {
            let name = base_name(&item.project);
            if sharing.get(name).is_none_or(|projects| projects.len() < 2) {
                return name.to_owned();
            }
            let mut parts = item.project.split('/').filter(|part| !part.is_empty()).rev();
            match parts.nth(1) {
                Some(parent) => format!("{parent}/{name}"),
                None => name.to_owned(),
            }
        })
        .collect()
}

/// Whether the list was open when the pager last ran: `[dashboard] sidebar` in `~/.grok/config.toml`.
/// Open unless the file says otherwise.
pub(crate) fn load_persisted_open() -> bool {
    let Ok(text) = std::fs::read_to_string(config_path()) else {
        return true;
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return true;
    };
    doc.get("dashboard")
        .and_then(|table| table.get("sidebar"))
        .and_then(|value| value.as_bool())
        .unwrap_or(true)
}

/// Blocking; leaves a config file it cannot parse untouched.
pub(crate) fn persist_open(open: bool) -> std::io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let Some(mut doc) = crate::config_toml_edit::read_config_document_for_edit(&path) else {
        return Err(std::io::Error::other("config.toml does not parse"));
    };
    let entry = doc.entry("dashboard").or_insert(toml_edit::table());
    let Some(table) = entry.as_table_mut() else {
        return Err(std::io::Error::other("[dashboard] is not a table"));
    };
    table.insert("sidebar", toml_edit::value(open));
    xai_grok_config::fs_atomic::write_user_file_atomically(&path, &doc.to_string(), None)?;
    Ok(())
}

fn config_path() -> PathBuf {
    xai_grok_shell::util::grok_home::grok_home().join(xai_grok_config::USER_CONFIG_FILENAME)
}
