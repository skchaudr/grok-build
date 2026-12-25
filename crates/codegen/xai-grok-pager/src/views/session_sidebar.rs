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
pub(crate) const WIDTH: u16 = 32;
/// The chat keeps at least this much; on a narrower terminal the list and the chat take turns.
const MIN_CHAT: u16 = 48;
/// How long the cursor rests on a row before its chat loads.
pub(crate) const LOAD_PAUSE: Duration = Duration::from_millis(180);
const SPINNER_FRAME: Duration = Duration::from_millis(130);
/// A shorter list keeps its lines for sessions.
const MIN_HEIGHT_FOR_COUNTS: u16 = 10;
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
    /// A turn runs in it now, or waits for the user; reading a saved session in does not count.
    pub running: bool,
    /// Subagents or commands it started still run although its turn ended.
    pub background: bool,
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

/// A line under `+ New Agent`; the numbers are positions in the list's items.
enum Line {
    Header(usize),
    Row(usize),
    /// `hidden` sessions of the project of item `at` are not shown; 0 once all of them are.
    More {
        at: usize,
        hidden: usize,
    },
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
    folders: folders::Folders,
    cursor: Cursor,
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
            folders: folders::Folders::default(),
            cursor: Cursor::New,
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
        // A running session is the newest there is, however long ago its turn began; its project must not sink
        // below others meanwhile.
        let now = SystemTime::now();
        let recency = |item: &Item| if item.running { now } else { item.changed };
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
                .or_insert((*rank, recency(item)));
            best.0 = best.0.min(*rank);
            best.1 = best.1.max(recency(item));
        }
        let mut keyed: Vec<_> = items
            .into_iter()
            .zip(ranks)
            .map(|(item, rank)| {
                let (group_rank, group_changed) = groups
                    .get(&item.project)
                    .copied()
                    .unwrap_or((rank, recency(&item)));
                let key = (
                    group_rank,
                    std::cmp::Reverse(group_changed),
                    item.project.clone(),
                    rank,
                    std::cmp::Reverse(recency(&item)),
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
        (changed, stopped)
    }

    /// How many lines the cursor can rest on, besides `+ New Agent`.
    fn stops(&self) -> usize {
        self.lines()
            .iter()
            .filter(|line| !matches!(line, Line::Header(_)))
            .count()
    }

    /// 0 is `+ New Agent`, then the lines from 1, project headers left out.
    fn cursor_index(&self) -> usize {
        if matches!(self.cursor, Cursor::New) {
            return 0;
        }
        self.lines()
            .iter()
            .filter(|line| !matches!(line, Line::Header(_)))
            .position(|line| self.is_cursor_line(line))
            .map_or(0, |i| i + 1)
    }

    pub(crate) fn set_cursor_index(&mut self, index: usize) {
        let line = index.checked_sub(1).and_then(|i| {
            self.lines()
                .into_iter()
                .filter(|line| !matches!(line, Line::Header(_)))
                .nth(i)
        });
        self.cursor = match line {
            Some(Line::Row(i)) => self.items.get(i).map_or(Cursor::New, row_cursor),
            Some(Line::More { at, .. }) => {
                self.items.get(at).map_or(Cursor::New, |item| Cursor::More {
                    project: item.project.clone(),
                })
            }
            Some(Line::Header(_)) | None => Cursor::New,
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
        self.paint_highlight(buf, row, theme, matches!(self.cursor, Cursor::New), false);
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

        let columns = self.alone.then(|| status::Columns::of(row)).flatten();
        let mut head = 1;
        if area.height >= MIN_HEIGHT_FOR_COUNTS {
            let counts = Rect { y: row.y + head, ..row };
            status::draw_counts(buf, counts, theme, &self.items);
            head += 1;
            if let Some(columns) = columns {
                columns.draw_titles(buf, Rect { y: row.y + head, ..row }, theme);
                head += 1;
            }
        }

        let lines = self.lines();
        self.hold_shown_rows(&lines);
        let list_h = usize::from(area.height - head);
        self.follow |= list_h != self.list_h && !self.scrolled;
        self.list_h = list_h;
        if std::mem::take(&mut self.follow) {
            let at = lines
                .iter()
                .position(|line| {
                    if self.focused {
                        self.is_cursor_line(line)
                    } else {
                        self.is_open_line(line, open)
                    }
                })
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

        let mut stop = lines
            .iter()
            .take(self.scroll)
            .filter(|line| !matches!(line, Line::Header(_)))
            .count();
        for (offset, line) in lines.iter().skip(self.scroll).take(self.list_h).enumerate() {
            let row = Rect {
                y: area.y + head + offset as u16,
                ..row
            };
            if !matches!(line, Line::Header(_)) {
                stop += 1;
                self.hits.push((row.y, stop));
            }
            let is_cursor = self.is_cursor_line(line);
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
                    let is_open = self.is_open_line(line, open);
                    self.paint_item(buf, row, theme, item, is_open, columns);
                    self.paint_highlight(buf, row, theme, is_cursor, is_open);
                }
                Line::More { hidden, .. } => {
                    let text = match hidden {
                        0 => "show fewer".to_owned(),
                        hidden => format!("{hidden} more"),
                    };
                    buf.set_string(row.x + 3, row.y, text, theme.dim());
                    self.paint_highlight(buf, row, theme, is_cursor, false);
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
            None if self.selected().is_some() => "open",
            None => "new agent",
        };
        let mut hints = vec![
            HintItem::paired(key!(Up), key!(Down), "choose"),
            HintItem::new(key!(Enter), enter),
            HintItem::new(key!(Esc), "back"),
        ];
        if let Some(toggle) = registry.key_for(ActionId::ToggleSessionSidebar) {
            hints.push(HintItem::new(toggle, "close list"));
        }
        if self.selected().is_some() || self.more_hint().is_some() {
            hints.push(HintItem::paired(key!(Left), key!(Right), "newest/all"));
        }
        hints.push(HintItem::paired(key!(PageUp), key!(PageDown), "page"));
        hints.push(HintItem::paired(key!(Home), key!(End), "top/btm"));
        ShortcutsBar::new(&hints)
            .with_pending(pending)
            .render(row, buf);
    }

    /// ` ◆ name                    3h `, or with a Status column where the list has one.
    fn paint_item(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        item: &Item,
        is_open: bool,
        columns: Option<status::Columns>,
    ) {
        let mark = state_icon(item.state, self.spinner_frame * SPINNER_DIVISOR);
        // Ready sessions are open here; the others are only saved. Both have the same mark on the dashboard.
        let mark_color = match item.state {
            RowState::Idle => theme.accent_success,
            state => state_color(state, theme),
        };
        let mark_style = Style::new().fg(mark_color);
        buf.set_string(row.x + 1, row.y, mark, mark_style);
        let aside_style = match item.state {
            RowState::NeedsInput => Style::new().fg(theme.warning),
            _ => theme.dim(),
        };
        let name_end = if let Some(columns) = columns {
            buf.set_string(columns.status, row.y, status::status_word(item), aside_style);
            let age_x = columns.updated_end.saturating_sub(item.age.width() as u16);
            buf.set_string(age_x, row.y, &item.age, theme.dim());
            columns.status
        } else {
            let aside = status::short_status(item);
            let aside_x = row.right().saturating_sub(aside.width() as u16 + 1);
            buf.set_string(aside_x, row.y, &aside, aside_style);
            aside_x
        };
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
        let name_w = usize::from(name_end.saturating_sub(name_x + 1));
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
