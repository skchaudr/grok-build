//! The slim session list at the left of the chat: `+ New Agent`, then every session grouped by project, one line each.
//! This file owns the list's state, order, scrolling and drawing. [`crate::app::session_sidebar`] builds its rows from the
//! dashboard's and routes input; `dispatch::session_sidebar` opens sessions.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::app::agent::AgentId;
use crate::app::app_view::ActiveView;
use crate::app::roster::RosterEntry;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::dashboard::animation::SPINNER_DIVISOR;
use crate::views::dashboard::render::{state_color, state_icon};
use crate::views::dashboard::{DashboardRowId, RowState};

/// Columns the list takes beside the chat, its divider included.
pub(crate) const WIDTH: u16 = 32;
/// The chat keeps at least this much; on a narrower terminal the list and the chat take turns.
const MIN_CHAT: u16 = 48;
/// How long the cursor rests on a row before its chat loads.
pub(crate) const LOAD_PAUSE: Duration = Duration::from_millis(180);
const SPINNER_FRAME: Duration = Duration::from_millis(130);
const NEW_AGENT_LABEL: &str = "+ New Agent";

/// What the list asks the dispatcher to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarAction {
    /// Show the chat under the cursor; the keyboard stays in the list.
    Load,
    /// Show it and give it the keyboard, or start a session from `+ New Agent`.
    Open,
    /// Return to the chat the list was opened from.
    Back,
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
}

impl Item {
    fn is_live(&self) -> bool {
        matches!(self.state, RowState::Working | RowState::NeedsInput)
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
}

/// The chat on screen when the list took the keyboard.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Origin {
    pub view: ActiveView,
    /// It was opened from the full-screen dashboard, so Esc in it returns there.
    pub overlay: bool,
}

enum Line {
    Header(usize),
    Row(usize),
}

pub(crate) struct SessionSidebar {
    pub open: bool,
    /// The list has the keyboard.
    pub focused: bool,
    pub origin: Option<Origin>,
    /// The unused home session, set aside while browsing away from the welcome screen so Esc can return to it.
    pub held_home: Option<AgentId>,
    /// When the chat under the cursor loads.
    pub load_at: Option<Instant>,
    /// When the saved sessions are read again; `None` is now.
    pub poll_at: Option<Instant>,
    /// When rows held back by the rebuild throttle are due.
    pub recheck_at: Option<Instant>,
    pub built_at: Option<Instant>,
    /// Saved sessions of every project.
    pub roster: Vec<RosterEntry>,
    pub loaded: bool,
    /// An all-projects catalog was asked of the external agent for this list.
    pub catalog_asked: bool,
    /// Project of each session directory already looked up: a worktree maps to its main repository, others to themselves.
    pub projects: HashMap<PathBuf, String>,
    /// A left press began on the list, so its drag and release are not the chat's.
    pub pressed: bool,
    items: Vec<Item>,
    headers: Vec<String>,
    cursor: Cursor,
    scroll: usize,
    /// Bring the cursor into view at the next draw.
    follow: bool,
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
            load_at: None,
            poll_at: None,
            recheck_at: None,
            built_at: None,
            roster: Vec::new(),
            loaded: false,
            catalog_asked: false,
            projects: HashMap::new(),
            pressed: false,
            items: Vec::new(),
            headers: Vec::new(),
            cursor: Cursor::New,
            scroll: 0,
            follow: false,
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

    /// The list covers the chat, so browsing it loads nothing until a row is opened.
    pub(crate) fn is_alone(&self) -> bool {
        self.alone
    }

    pub(crate) fn contains(&self, column: u16, row: u16) -> bool {
        self.area
            .is_some_and(|area| area.contains(Position::new(column, row)))
    }

    /// Replace the rows. Newest first, by project and within one; while the list has the keyboard, rows already in it
    /// keep their places so none moves under the cursor.
    /// Returns whether anything on screen changed, and whether a session stopped working (its saved age is then stale).
    pub(crate) fn set_items(&mut self, items: Vec<Item>) -> (bool, bool) {
        let old_cursor = self.cursor_index();
        let ranks: Vec<usize> = items
            .iter()
            .map(|item| {
                if !self.focused {
                    return usize::MAX;
                }
                self.items
                    .iter()
                    .position(|old| old.is_same(&item.id, item.session.as_deref()))
                    .unwrap_or(usize::MAX)
            })
            .collect();
        let mut groups: HashMap<String, (usize, SystemTime)> = HashMap::new();
        for (item, rank) in items.iter().zip(&ranks) {
            let best = groups
                .entry(item.project.clone())
                .or_insert((*rank, item.changed));
            best.0 = best.0.min(*rank);
            best.1 = best.1.max(item.changed);
        }
        let mut keyed: Vec<_> = items
            .into_iter()
            .zip(ranks)
            .map(|(item, rank)| {
                let (group_rank, group_changed) = groups
                    .get(&item.project)
                    .copied()
                    .unwrap_or((rank, item.changed));
                let key = (
                    group_rank,
                    std::cmp::Reverse(group_changed),
                    item.project.clone(),
                    rank,
                    std::cmp::Reverse(item.changed),
                );
                (key, item)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let items: Vec<Item> = keyed.into_iter().map(|(_, item)| item).collect();

        let stopped = self.items.iter().any(|old| {
            old.is_live()
                && items
                    .iter()
                    .any(|new| new.is_same(&old.id, old.session.as_deref()) && !new.is_live())
        });
        let changed = items != self.items;
        if changed {
            self.headers = headers(&items);
            self.items = items;
        }
        if let Cursor::Row { id, session } = &self.cursor {
            let index = self
                .items
                .iter()
                .position(|item| item.is_same(id, session.as_deref()))
                .map_or(old_cursor.min(self.items.len()), |i| i + 1);
            self.set_cursor_index(index);
        }
        (changed, stopped)
    }

    /// 0 is `+ New Agent`, then the sessions from 1.
    fn cursor_index(&self) -> usize {
        match &self.cursor {
            Cursor::New => 0,
            Cursor::Row { id, session } => self
                .items
                .iter()
                .position(|item| item.is_same(id, session.as_deref()))
                .map_or(0, |i| i + 1),
        }
    }

    pub(crate) fn set_cursor_index(&mut self, index: usize) {
        self.cursor = match index.checked_sub(1).and_then(|i| self.items.get(i)) {
            Some(item) => Cursor::Row {
                id: item.id.clone(),
                session: item.session.clone(),
            },
            None => Cursor::New,
        };
    }

    /// Put the cursor on the open chat's row, or on `+ New Agent` when it has none.
    pub(crate) fn select_agent(&mut self, agent: Option<AgentId>) {
        let index = agent
            .and_then(|id| {
                self.items
                    .iter()
                    .position(|item| item.id == DashboardRowId::TopLevel(id))
            })
            .map_or(0, |i| i + 1);
        self.set_cursor_index(index);
        self.follow = true;
    }

    /// Move the cursor by `delta` rows, stopping at both ends.
    pub(crate) fn step(&mut self, delta: isize) {
        let index = self
            .cursor_index()
            .saturating_add_signed(delta)
            .min(self.items.len());
        self.set_cursor_index(index);
        self.follow = true;
    }

    pub(crate) fn page(&self) -> isize {
        self.list_h.saturating_sub(1).max(1) as isize
    }

    pub(crate) fn scroll_by(&mut self, delta: isize) {
        self.scroll = self.scroll.saturating_add_signed(delta);
        self.follow = false;
    }

    /// The session under the cursor; `None` on `+ New Agent`.
    pub(crate) fn selected(&self) -> Option<&Item> {
        self.cursor_index()
            .checked_sub(1)
            .and_then(|i| self.items.get(i))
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
        let cursor = self.cursor_index();

        // `+ New Agent` stays in place while the sessions scroll under it.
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
        self.paint_highlight(buf, row, theme, cursor == 0, false);
        self.hits.push((row.y, 0));

        if self.items.is_empty() {
            let text = if self.loaded {
                "No sessions yet"
            } else {
                "Loading sessions…"
            };
            let width = usize::from(row.width) - 1;
            buf.set_stringn(row.x + 1, row.y + 1, text, width, theme.dim());
            return;
        }

        let mut lines = Vec::with_capacity(self.items.len() * 2);
        let mut project: Option<&str> = None;
        for (i, item) in self.items.iter().enumerate() {
            if project != Some(item.project.as_str()) {
                project = Some(item.project.as_str());
                lines.push(Line::Header(i));
            }
            lines.push(Line::Row(i));
        }
        self.list_h = usize::from(area.height - 1);
        if self.follow {
            self.follow = false;
            let at = lines
                .iter()
                .position(|line| matches!(line, Line::Row(i) if i + 1 == cursor))
                .unwrap_or(0);
            // A project's first row brings its header along.
            let has_header = at > 0 && matches!(lines.get(at - 1), Some(Line::Header(_)));
            let top = if has_header && self.list_h > 1 { at - 1 } else { at };
            if top < self.scroll {
                self.scroll = top;
            } else if at >= self.scroll + self.list_h {
                self.scroll = at + 1 - self.list_h;
            }
        }
        self.scroll = self.scroll.min(lines.len().saturating_sub(self.list_h));

        for (offset, line) in lines.iter().skip(self.scroll).take(self.list_h).enumerate() {
            let row = Rect {
                y: area.y + 1 + offset as u16,
                ..row
            };
            match line {
                Line::Header(i) => {
                    let name = self.headers.get(*i).map_or("", String::as_str);
                    let name = truncate_str(name, usize::from(row.width) - 2);
                    let style = theme.muted().add_modifier(Modifier::BOLD);
                    buf.set_string(row.x + 1, row.y, name, style);
                }
                Line::Row(i) => {
                    let Some(item) = self.items.get(*i) else {
                        continue;
                    };
                    let is_open = open.is_some_and(|id| item.id == DashboardRowId::TopLevel(id));
                    self.paint_item(buf, row, theme, item, is_open);
                    self.paint_highlight(buf, row, theme, cursor == i + 1, is_open);
                    self.hits.push((row.y, i + 1));
                }
            }
        }
    }

    /// ` ◆ name                    3h `
    fn paint_item(&self, buf: &mut Buffer, row: Rect, theme: &Theme, item: &Item, is_open: bool) {
        let mark = state_icon(item.state, self.spinner_frame * SPINNER_DIVISOR);
        let mark_style = Style::new().fg(state_color(item.state, theme));
        buf.set_string(row.x + 1, row.y, mark, mark_style);
        let age_x = row.right().saturating_sub(item.age.width() as u16 + 1);
        buf.set_string(age_x, row.y, &item.age, theme.dim());
        let color = match item.state {
            RowState::NeedsInput => theme.warning,
            RowState::Working => theme.text_primary,
            _ if is_open => theme.text_primary,
            _ => theme.text_secondary,
        };
        let mut style = Style::new().fg(color);
        if is_open || item.state == RowState::NeedsInput {
            style = style.add_modifier(Modifier::BOLD);
        }
        let name_x = row.x + 3;
        let name_w = usize::from(age_x.saturating_sub(name_x + 1));
        buf.set_string(name_x, row.y, truncate_str(&item.name, name_w), style);
    }

    /// The cursor shows only while the list has the keyboard; the open chat's row is always marked.
    fn paint_highlight(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        cursor: bool,
        is_open: bool,
    ) {
        let cursor = cursor && self.focused;
        if cursor || (is_open && !self.focused) {
            buf.set_style(row, theme.selection_overlay());
        } else if is_open {
            buf.set_style(row, theme.hover_overlay());
        }
        if cursor {
            let bar = crate::glyphs::selection_bar();
            buf.set_string(row.x, row.y, bar, Style::new().fg(theme.accent_user));
        }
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
pub(crate) fn load_persisted_open() -> bool {
    let Ok(text) = std::fs::read_to_string(config_path()) else {
        return false;
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return false;
    };
    doc.get("dashboard")
        .and_then(|table| table.get("sidebar"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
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
