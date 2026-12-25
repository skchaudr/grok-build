//! The list behind Home's past runs panel: every run on one line, and the sessions in the same
//! look with the same keys. What narrows the list is in the `c` popup, not on the screen.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use super::{LedgerOutcome, LedgerState, LedgerTab, SessionOrder, render_empty_centered};
use crate::acpx::bundle::{RunStatus, RunSummary};
use crate::acpx::sessions::SessionSummary;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::action_menu::MenuItem;
use crate::views::panels::{self, Choices, ChoicesKey};
use crate::views::traces_modal::fmt_age;
use crate::views::workflow_library::LastResult;

const STATUS_W: usize = 10;
const AGE_W: usize = 5;
const GAP: usize = 2;
/// The sessions have a model column from this width; below it the model sits beside the agent.
const MODEL_FROM: usize = 90;

/// The `c` popup of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Filters {
    choices: Choices,
    theme: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterRow {
    Theme,
    Search,
    ActiveOnly,
    Order,
    Hidden,
}

#[derive(Debug, Clone, Copy)]
enum Step {
    By(isize),
    First,
    Last,
}

impl Step {
    fn land(self, at: usize, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        match self {
            Self::By(delta) => at.saturating_add_signed(delta).min(len - 1),
            Self::First => 0,
            Self::Last => len - 1,
        }
    }
}

/// Which columns a run's line has at this width; the title takes what is left.
struct RunColumns {
    name_w: usize,
    status_w: usize,
    what_w: usize,
    age_w: usize,
    /// The sessions' model column; 0 for the runs, and when the screen is narrow.
    model_w: usize,
}

impl RunColumns {
    fn new(width: usize, widest_name: usize) -> Self {
        let name_w = widest_name.clamp(8, 28).min(width / 3).max(1);
        let status_w = if width >= 48 { STATUS_W } else { 0 };
        let age_w = if width >= 36 { AGE_W } else { 0 };
        let mut fixed = 2 + name_w + GAP;
        if status_w > 0 {
            fixed += status_w + GAP;
        }
        if age_w > 0 {
            fixed += GAP + age_w;
        }
        Self { name_w, status_w, what_w: width.saturating_sub(fixed), age_w, model_w: 0 }
    }

    /// Give the sessions a model column when the screen is wide and a model is known. The
    /// title gives up the room.
    fn with_model(mut self, width: usize, widest_model: usize) -> Self {
        if width >= MODEL_FROM && widest_model > 0 {
            self.model_w = widest_model.clamp(5, 24);
            self.what_w = self.what_w.saturating_sub(self.model_w + GAP);
        }
        self
    }
}

/// What a session's first column says: the agent, and the model beside it when the model has
/// no column of its own.
fn session_who(sess: &SessionSummary, model_has_column: bool) -> String {
    if model_has_column || sess.model.is_empty() {
        sess.agent.clone()
    } else {
        format!("{} \u{00B7} {}", sess.agent, sess.model)
    }
}

impl RunColumns {
    /// The row of column names over the list.
    fn head(&self, name: &str, what: &str) -> String {
        let mut head = format!("  {}  ", fit(name, self.name_w));
        if self.status_w > 0 {
            head.push_str(&fit("STATUS", self.status_w));
            head.push_str("  ");
        }
        if self.model_w > 0 {
            head.push_str(&fit("MODEL", self.model_w));
            head.push_str("  ");
        }
        head.push_str(&fit(what, self.what_w));
        if self.age_w > 0 {
            head.push_str(&format!("  {:>w$}", "AGE", w = self.age_w));
        }
        head
    }
}

fn fit(text: &str, width: usize) -> String {
    let cut = truncate_str(text, width);
    let pad = width.saturating_sub(cut.width());
    format!("{cut}{}", " ".repeat(pad))
}

/// `TimedOut` reads as `timed out`.
fn words(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn changed(yes: bool) -> LedgerOutcome {
    if yes { LedgerOutcome::Changed } else { LedgerOutcome::Unchanged }
}

impl LedgerState {
    /// Show the runs or the sessions.
    pub fn lines_show(&mut self, tab: LedgerTab) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab;
        if tab == LedgerTab::Sessions {
            self.reconcile_session_selection();
        }
        true
    }

    pub fn lines_popup_open(&self) -> bool {
        self.filters.is_some()
    }

    /// Whether Esc has nothing left to close here.
    pub fn lines_esc_closes(&self) -> bool {
        !self.filter_open && self.filters.is_none() && self.active_filter().is_empty()
    }

    /// The runs the list shows, in its order.
    fn lines_runs(&self) -> Vec<usize> {
        let needle = self.flow_filter.to_lowercase();
        let mut ids: Vec<usize> = (0..self.runs.len())
            .filter(|&index| {
                let run = &self.runs[index];
                if self.hidden_runs.contains(&run.run_id) != self.show_hidden {
                    return false;
                }
                if self.flow_active_only && !self.show_hidden && !run.status.is_live() {
                    return false;
                }
                needle.is_empty()
                    || run.title.to_lowercase().contains(&needle)
                    || run.flow_name.to_lowercase().contains(&needle)
                    || run.run_id.to_lowercase().contains(&needle)
            })
            .collect();
        if self.line_order == SessionOrder::Name {
            ids.sort_by(|&a, &b| {
                self.runs[a].flow_name.cmp(&self.runs[b].flow_name).then(a.cmp(&b))
            });
        }
        ids
    }

    fn lines_at(&self, ids: &[usize]) -> usize {
        self.line_run
            .as_deref()
            .and_then(|id| ids.iter().position(|&index| self.runs[index].run_id == id))
            .unwrap_or(0)
    }

    fn lines_session_at(&self, ids: &[usize]) -> usize {
        self.session_selected_id
            .as_deref()
            .and_then(|id| {
                ids.iter().position(|&index| {
                    self.sessions.get(index).is_some_and(|sess| sess.record_id == id)
                })
            })
            .unwrap_or(0)
    }

    /// The run the list is on.
    pub fn lines_run(&self) -> Option<&RunSummary> {
        if self.tab != LedgerTab::Flows {
            return None;
        }
        let ids = self.lines_runs();
        ids.get(self.lines_at(&ids)).map(|&index| &self.runs[index])
    }

    fn lines_move(&mut self, step: Step) -> LedgerOutcome {
        let moved = match self.tab {
            LedgerTab::Flows => {
                let ids = self.lines_runs();
                let at = self.lines_at(&ids);
                let to = step.land(at, ids.len());
                self.line_run = ids.get(to).map(|&index| self.runs[index].run_id.clone());
                to != at
            }
            LedgerTab::Sessions => {
                let ids = self.filtered_session_indices();
                let at = self.lines_session_at(&ids);
                let to = step.land(at, ids.len());
                let id = ids
                    .get(to)
                    .and_then(|&index| self.sessions.get(index))
                    .map(|sess| sess.record_id.clone());
                if id.is_some() {
                    self.session_selected_id = id;
                }
                to != at
            }
        };
        changed(moved)
    }

    /// The keys of the list. Runs and sessions take the same ones; `x` is for runs only.
    pub fn lines_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
        if key.kind == KeyEventKind::Release {
            return LedgerOutcome::Unchanged;
        }
        if self.filter_open {
            return self.handle_filter_key(key);
        }
        if self.filters.is_some() {
            return self.lines_popup_key(key);
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return LedgerOutcome::Unchanged;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half = (self.last_render_height / 2).max(1) as isize;
        match key.code {
            KeyCode::Char('d') if ctrl => self.lines_move(Step::By(half)),
            KeyCode::Char('u') if ctrl => self.lines_move(Step::By(-half)),
            _ if ctrl => LedgerOutcome::Unchanged,
            KeyCode::Down | KeyCode::Char('j') => self.lines_move(Step::By(1)),
            KeyCode::Up | KeyCode::Char('k') => self.lines_move(Step::By(-1)),
            KeyCode::PageDown => self.lines_move(Step::By(half)),
            KeyCode::PageUp => self.lines_move(Step::By(-half)),
            KeyCode::Home => self.lines_move(Step::First),
            KeyCode::End | KeyCode::Char('G') => self.lines_move(Step::Last),
            KeyCode::Tab | KeyCode::BackTab => {
                let other = match self.tab {
                    LedgerTab::Flows => LedgerTab::Sessions,
                    LedgerTab::Sessions => LedgerTab::Flows,
                };
                changed(self.lines_show(other))
            }
            KeyCode::Char('a') => changed(self.lines_show(LedgerTab::Flows)),
            KeyCode::Char('s') => changed(self.lines_show(LedgerTab::Sessions)),
            KeyCode::Char('/') => {
                self.filter_open = true;
                LedgerOutcome::Changed
            }
            KeyCode::Char('c') => {
                self.filters = Some(Filters {
                    choices: Choices::default(),
                    theme: Theme::current_display_id(),
                });
                LedgerOutcome::Changed
            }
            KeyCode::Char('x') if self.tab == LedgerTab::Flows => self.lines_hide(),
            KeyCode::Enter => match self.tab {
                LedgerTab::Flows => self
                    .lines_run()
                    .map_or(LedgerOutcome::Unchanged, |run| LedgerOutcome::OpenRun(run.dir.clone())),
                LedgerTab::Sessions => self
                    .selected_session()
                    .map_or(LedgerOutcome::Unchanged, |sess| LedgerOutcome::OpenSession(sess.clone())),
            },
            KeyCode::Char('y') => match self.tab {
                LedgerTab::Flows => self.lines_run().map_or(LedgerOutcome::Unchanged, |run| {
                    LedgerOutcome::Copy(format!("/open {}", run.run_id))
                }),
                LedgerTab::Sessions => self
                    .selected_session()
                    .map_or(LedgerOutcome::Unchanged, |sess| LedgerOutcome::Copy(sess.record_id.clone())),
            },
            KeyCode::Char('r') => LedgerOutcome::Rescan,
            KeyCode::Esc => {
                if self.active_filter().is_empty() {
                    LedgerOutcome::Close
                } else {
                    self.active_filter_mut().clear();
                    if self.tab == LedgerTab::Sessions {
                        self.reconcile_session_selection();
                    }
                    LedgerOutcome::Changed
                }
            }
            _ => LedgerOutcome::Unchanged,
        }
    }

    /// Hide the run, or restore it while the hidden runs show.
    fn lines_hide(&mut self) -> LedgerOutcome {
        let ids = self.lines_runs();
        let at = self.lines_at(&ids);
        let Some(run) = ids.get(at).map(|&index| &self.runs[index]) else {
            return LedgerOutcome::Unchanged;
        };
        if !self.can_hide(run) {
            return LedgerOutcome::Unchanged;
        }
        let id = run.run_id.clone();
        // The row leaves the list; the highlight goes to the one that takes its place.
        let next = ids
            .get(at + 1)
            .or_else(|| at.checked_sub(1).and_then(|before| ids.get(before)))
            .map(|&index| self.runs[index].run_id.clone());
        self.line_run = next;
        LedgerOutcome::SetRunHidden { id, hidden: !self.show_hidden }
    }

    fn lines_filter_rows(&self) -> Vec<FilterRow> {
        let mut rows =
            vec![FilterRow::Theme, FilterRow::Search, FilterRow::ActiveOnly, FilterRow::Order];
        if self.tab == LedgerTab::Flows {
            rows.push(FilterRow::Hidden);
        }
        rows
    }

    fn lines_filter_items(&self, theme: &str) -> Vec<(String, String)> {
        let on_off = |on: bool| if on { "on" } else { "off" }.to_string();
        let (active, order) = match self.tab {
            LedgerTab::Flows => (self.flow_active_only, self.line_order),
            LedgerTab::Sessions => (self.session_active_only, self.session_order),
        };
        self.lines_filter_rows()
            .into_iter()
            .map(|row| match row {
                FilterRow::Theme => ("Theme".to_string(), theme.to_string()),
                FilterRow::Search => {
                    let text = self.active_filter();
                    let value = if text.is_empty() { "off".to_string() } else { text.to_string() };
                    ("Search".to_string(), value)
                }
                FilterRow::ActiveOnly => ("Only active".to_string(), on_off(active)),
                FilterRow::Order => ("Order".to_string(), order.label().to_string()),
                FilterRow::Hidden => ("Hidden runs".to_string(), on_off(self.show_hidden)),
            })
            .collect()
    }

    /// The popup is open and takes every key; it stays open until Esc.
    fn lines_popup_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
        let rows = self.lines_filter_rows();
        let Some(popup) = self.filters.as_mut() else {
            return LedgerOutcome::Unchanged;
        };
        let (row, back) = match popup.choices.handle_key(key, rows.len()) {
            ChoicesKey::Unhandled => return LedgerOutcome::Unchanged,
            ChoicesKey::Moved => return LedgerOutcome::Changed,
            ChoicesKey::Close => {
                self.filters = None;
                return LedgerOutcome::Changed;
            }
            ChoicesKey::Change { row, back } => (row, back),
        };
        match rows.get(row) {
            Some(FilterRow::Theme) => {
                let Some(popup) = self.filters.as_mut() else {
                    return LedgerOutcome::Unchanged;
                };
                let Some(name) = panels::next_theme(&popup.theme, back) else {
                    return LedgerOutcome::Unchanged;
                };
                popup.theme = name.clone();
                LedgerOutcome::Theme(name)
            }
            Some(FilterRow::Search) => {
                // Typing happens on the list, where the matches show as the text grows.
                self.filters = None;
                self.filter_open = true;
                LedgerOutcome::Changed
            }
            Some(FilterRow::ActiveOnly) => {
                match self.tab {
                    LedgerTab::Flows => self.flow_active_only = !self.flow_active_only,
                    LedgerTab::Sessions => {
                        self.session_active_only = !self.session_active_only;
                        self.reconcile_session_selection();
                    }
                }
                LedgerOutcome::Changed
            }
            Some(FilterRow::Order) => {
                match self.tab {
                    LedgerTab::Flows => self.line_order = self.line_order.next(),
                    LedgerTab::Sessions => {
                        self.session_order = self.session_order.next();
                        self.reconcile_session_selection();
                    }
                }
                LedgerOutcome::Changed
            }
            Some(FilterRow::Hidden) => {
                self.show_hidden = !self.show_hidden;
                self.line_scroll = 0;
                LedgerOutcome::Changed
            }
            None => LedgerOutcome::Unchanged,
        }
    }

    /// The list's actions for the `g` menu.
    pub fn lines_menu(&self) -> Vec<MenuItem> {
        let ch = KeyCode::Char;
        let mut items = vec![
            MenuItem::action("Open", KeyCode::Enter),
            MenuItem::action("Search the list", ch('/')),
            MenuItem::action("Filters and theme", ch('c')),
        ];
        if self.tab == LedgerTab::Flows {
            let label = if self.show_hidden { "Restore this run" } else { "Hide this run" };
            items.push(MenuItem::action(label, ch('x')));
            items.push(MenuItem::action("Copy the open command", ch('y')));
            items.push(MenuItem::action("Sessions", ch('s')));
        } else {
            items.push(MenuItem::action("Copy the id", ch('y')));
            items.push(MenuItem::action("All runs", ch('a')));
        }
        items.push(MenuItem::action("Refresh the list", ch('r')));
        items
    }

    pub fn lines_shortcuts(&self) -> Vec<&'static str> {
        if self.filter_open {
            vec!["Enter keep", "Esc clear"]
        } else if self.filters.is_some() {
            vec!["Space change", "Esc close"]
        } else if self.tab == LedgerTab::Flows {
            vec!["\u{21B5} open", "s sessions", "c filters, theme", "/ search", "Esc back"]
        } else {
            vec!["\u{21B5} open", "a all runs", "c filters, theme", "/ search", "Esc back"]
        }
    }

    pub fn lines_render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        self.last_render_width = area.width as usize;
        self.lines_head(buf, Rect::new(area.x, area.y, area.width, 1), theme);
        // A blank row under the head when there is room for one.
        let gap = if area.height >= 12 { 2 } else { 1 };
        let list =
            Rect::new(area.x, area.y + gap, area.width, area.height.saturating_sub(gap));
        if list.height > 0 {
            self.last_render_height = list.height.saturating_sub(1) as usize;
            match self.tab {
                LedgerTab::Flows => self.lines_render_runs(buf, list, theme, now_ms),
                LedgerTab::Sessions => self.lines_render_sessions(buf, list, theme, now_ms),
            }
        }
        if let Some(popup) = self.filters.as_ref() {
            let items = self.lines_filter_items(&popup.theme);
            popup.choices.render(buf, area, "Filters", &items, theme);
        }
    }

    /// How many rows show, and what narrows them, so a short list is never a puzzle.
    fn lines_head(&self, buf: &mut Buffer, row: Rect, theme: &Theme) {
        let (shown, total, noun, active, order) = match self.tab {
            LedgerTab::Flows => {
                let total = self
                    .runs
                    .iter()
                    .filter(|run| self.hidden_runs.contains(&run.run_id) == self.show_hidden)
                    .count();
                let noun = if self.show_hidden { "hidden run" } else { "run" };
                let active = self.flow_active_only && !self.show_hidden;
                (self.lines_runs().len(), total, noun, active, self.line_order)
            }
            LedgerTab::Sessions => (
                self.filtered_session_indices().len(),
                self.sessions.len(),
                "session",
                self.session_active_only,
                self.session_order,
            ),
        };
        let plural = if total == 1 { "" } else { "s" };
        let count = if shown == total {
            format!("{total} {noun}{plural}")
        } else {
            format!("{shown} of {total} {noun}{plural}")
        };
        let mut spans = vec![Span::styled(count, Style::default().fg(theme.gray))];
        let filter = self.active_filter();
        if self.filter_open || !filter.is_empty() {
            let cursor = if self.filter_open { "\u{258F}" } else { "" };
            spans.push(Span::raw("   "));
            spans.push(Span::styled(
                format!("/{filter}{cursor}"),
                Style::default().fg(theme.command),
            ));
        }
        if active {
            spans.push(Span::raw("   "));
            spans.push(Span::styled("active only", Style::default().fg(theme.accent_running)));
        }
        if order == SessionOrder::Name {
            spans.push(Span::raw("   "));
            spans.push(Span::styled("by name", Style::default().fg(theme.gray)));
        }
        buf.set_line(row.x, row.y, &Line::from(spans), row.width);
    }

    fn lines_render_runs(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let ids = self.lines_runs();
        if ids.is_empty() {
            let msg = if self.runs.is_empty() {
                "No runs yet"
            } else if self.show_hidden {
                "No hidden runs"
            } else {
                "No runs match the filters"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }
        let width = area.width as usize;
        let widest =
            ids.iter().map(|&index| self.runs[index].flow_name.width()).max().unwrap_or(0);
        let cols = RunColumns::new(width, widest);

        let head = cols.head("WORKFLOW", "RUN");
        buf.set_stringn(area.x, area.y, &head, width, Style::default().fg(theme.gray_dim));

        let rows_h = area.height.saturating_sub(1) as usize;
        if rows_h == 0 {
            return;
        }
        let at = self.lines_at(&ids);
        let mut scroll = self.line_scroll;
        if at < scroll {
            scroll = at;
        } else if at >= scroll + rows_h {
            scroll = at + 1 - rows_h;
        }
        scroll = scroll.min(ids.len().saturating_sub(rows_h));
        self.line_scroll = scroll;

        for (offset, &index) in ids.iter().skip(scroll).take(rows_h).enumerate() {
            let selected = scroll + offset == at;
            let row = Rect::new(area.x, area.y + 1 + offset as u16, area.width, 1);
            if selected {
                buf.set_style(row, Style::default().bg(theme.bg_highlight));
            }
            let spans = self.lines_run_spans(&self.runs[index], selected, &cols, theme, now_ms);
            buf.set_line(row.x, row.y, &Line::from(spans), row.width);
        }
    }

    /// The sessions, one line each, in the columns of the runs: agent, status, title, age.
    fn lines_render_sessions(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let ids = self.filtered_session_indices();
        if ids.is_empty() {
            let msg = if self.sessions.is_empty() {
                "No sessions yet"
            } else {
                "No sessions match the filters"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }
        let width = area.width as usize;
        let widest_model =
            ids.iter().map(|&index| self.sessions[index].model.width()).max().unwrap_or(0);
        let widest = ids
            .iter()
            .map(|&index| session_who(&self.sessions[index], width >= MODEL_FROM).width())
            .max()
            .unwrap_or(0);
        let cols = RunColumns::new(width, widest).with_model(width, widest_model);
        let head = cols.head("AGENT", "SESSION");
        buf.set_stringn(area.x, area.y, &head, width, Style::default().fg(theme.gray_dim));

        let rows_h = area.height.saturating_sub(1) as usize;
        if rows_h == 0 {
            return;
        }
        let at = self.lines_session_at(&ids);
        let mut scroll = self.session_scroll;
        if at < scroll {
            scroll = at;
        } else if at >= scroll + rows_h {
            scroll = at + 1 - rows_h;
        }
        scroll = scroll.min(ids.len().saturating_sub(rows_h));
        self.session_scroll = scroll;

        for (offset, &index) in ids.iter().skip(scroll).take(rows_h).enumerate() {
            let selected = scroll + offset == at;
            let row = Rect::new(area.x, area.y + 1 + offset as u16, area.width, 1);
            if selected {
                buf.set_style(row, Style::default().bg(theme.bg_highlight));
            }
            let spans =
                self.lines_session_spans(&self.sessions[index], selected, &cols, theme, now_ms);
            buf.set_line(row.x, row.y, &Line::from(spans), row.width);
        }
    }

    /// The workflow a session belongs to: the run that bound its record, or the run whose
    /// folder holds its event log.
    fn lines_session_flow(&self, sess: &SessionSummary) -> Option<&str> {
        self.workflow_for_session(&sess.record_id).or_else(|| {
            self.runs
                .iter()
                .find(|run| sess.stream_path.starts_with(&run.dir))
                .map(|run| run.flow_name.as_str())
        })
    }

    fn lines_session_spans(
        &self,
        sess: &SessionSummary,
        selected: bool,
        cols: &RunColumns,
        theme: &Theme,
        now_ms: i64,
    ) -> Vec<Span<'static>> {
        let bold = if selected { Modifier::BOLD } else { Modifier::empty() };
        // `closed` is set by the modal from what is alive now, not from the record alone.
        let live = !sess.closed;
        let (glyph, glyph_color, status, status_color) = if live {
            ("\u{25CF}", theme.accent_running, "live", theme.accent_running)
        } else {
            ("\u{25CB}", theme.gray_dim, "idle", theme.gray)
        };
        let agent_color = self
            .lines_session_flow(sess)
            .map_or(theme.text_secondary, |flow| Self::workflow_color(flow, theme));
        let mut spans = vec![
            Span::styled(format!("{glyph} "), Style::default().fg(glyph_color)),
            Span::styled(
                fit(&session_who(sess, cols.model_w > 0), cols.name_w),
                Style::default().fg(agent_color).add_modifier(bold),
            ),
            Span::raw("  "),
        ];
        if cols.status_w > 0 {
            spans.push(Span::styled(
                fit(status, cols.status_w),
                Style::default().fg(status_color),
            ));
            spans.push(Span::raw("  "));
        }
        if cols.model_w > 0 {
            spans.push(Span::styled(
                fit(&sess.model, cols.model_w),
                Style::default().fg(theme.text_secondary),
            ));
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            fit(&sess.title, cols.what_w),
            Style::default().fg(theme.text_primary).add_modifier(bold),
        ));
        if cols.age_w > 0 {
            let age = fmt_age(now_ms.saturating_sub(sess.last_used_ms));
            spans.push(Span::styled(
                format!("  {:>w$}", age, w = cols.age_w),
                Style::default().fg(theme.gray),
            ));
        }
        spans
    }

    /// The status word of a run, its colour, and whether the run is still going.
    fn lines_status(&self, run: &RunSummary, theme: &Theme) -> (String, Color, bool) {
        match run.status {
            RunStatus::Running if self.is_stalled(run) => ("stalled".to_string(), theme.gray, false),
            RunStatus::Running => ("running".to_string(), theme.accent_running, true),
            RunStatus::Waiting if self.is_answered(run) => ("answered".to_string(), theme.gray, true),
            RunStatus::Waiting => ("waiting".to_string(), theme.warning, true),
            _ => {
                // Home's words for a finished run: `passed`, `failed`, `stopped`.
                let word = LastResult::of(&run.status).map_or_else(
                    || words(&format!("{:?}", run.status)),
                    |result| result.label().to_string(),
                );
                let failed = ["fail", "error", "timed", "cancel", "abort", "stop"]
                    .iter()
                    .any(|bad| word.contains(bad));
                let color = if failed { theme.warning } else { theme.text_secondary };
                (word, color, false)
            }
        }
    }

    fn lines_run_spans(
        &self,
        run: &RunSummary,
        selected: bool,
        cols: &RunColumns,
        theme: &Theme,
        now_ms: i64,
    ) -> Vec<Span<'static>> {
        let bold = if selected { Modifier::BOLD } else { Modifier::empty() };
        let (status, status_color, live) = self.lines_status(run, theme);
        let (glyph, glyph_color) =
            if live { ("\u{25CF}", status_color) } else { ("\u{25CB}", theme.gray_dim) };
        // A run that waits on a question shows the question; any other shows its title.
        let question = self
            .extras
            .get(&run.run_id)
            .and_then(|extra| extra.question.as_deref())
            .filter(|_| run.status == RunStatus::Waiting && !self.is_answered(run));
        let what = match question {
            Some(question) => question.to_string(),
            None => run_what(
                &run.flow_name,
                &run.title,
                &run.run_id,
                run.current_node.as_deref().filter(|_| live),
            ),
        };
        let mut spans = vec![
            Span::styled(format!("{glyph} "), Style::default().fg(glyph_color)),
            Span::styled(
                fit(&run.flow_name, cols.name_w),
                Style::default()
                    .fg(Self::workflow_color(&run.flow_name, theme))
                    .add_modifier(bold),
            ),
            Span::raw("  "),
        ];
        if cols.status_w > 0 {
            spans.push(Span::styled(
                fit(&status, cols.status_w),
                Style::default().fg(status_color),
            ));
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            fit(&what, cols.what_w),
            Style::default().fg(theme.text_primary).add_modifier(bold),
        ));
        if cols.age_w > 0 {
            let age = fmt_age(now_ms.saturating_sub(run.updated_ms));
            spans.push(Span::styled(
                format!("  {:>w$}", age, w = cols.age_w),
                Style::default().fg(theme.gray),
            ));
        }
        spans
    }
}

/// What tells one run of a workflow from another: its title when that says more than the
/// workflow's name, else the step a live run is at, else its id without the workflow's name.
fn run_what(flow: &str, title: &str, run_id: &str, at: Option<&str>) -> String {
    let plain = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    if !title.is_empty() && title != run_id && plain(title) != plain(flow) {
        return title.to_string();
    }
    if let Some(step) = at.filter(|step| !step.is_empty()) {
        return format!("at {step}");
    }
    let edge = ['-', '_', '.', ':', ' '];
    let mut rest = run_id.strip_prefix(flow).unwrap_or(run_id).trim_start_matches(edge).to_string();
    // An id that starts with a timestamp holds the workflow's name after it.
    if !flow.is_empty() && rest.contains(flow) {
        rest = rest.replacen(&format!("-{flow}"), "", 1);
        if rest.contains(flow) {
            rest = rest.replacen(flow, "", 1);
        }
        rest = rest.trim_matches(edge).to_string();
    }
    if rest.is_empty() { run_id.to_string() } else { rest }
}

#[cfg(test)]
mod run_what_tests {
    use super::run_what;

    #[test]
    fn a_title_that_says_more_than_the_workflow_is_shown() {
        assert_eq!(
            run_what("deploy-flow", "Deploy Production", "run-1", Some("build")),
            "Deploy Production"
        );
    }

    #[test]
    fn a_title_that_repeats_the_workflow_gives_way_to_the_step_or_the_id() {
        assert_eq!(run_what("hub-tui", "hub-tui", "hub-tui-20261224-a1", None), "20261224-a1");
        assert_eq!(run_what("hub-tui", "Hub TUI", "r1", None), "r1");
        assert_eq!(run_what("hub-tui", "", "hub-tui-7", Some("build")), "at build");
        assert_eq!(run_what("hub-tui", "hub-tui-7", "hub-tui-7", None), "7");
        // An id that is only the workflow's name is still shown.
        assert_eq!(run_what("hub-tui", "hub-tui", "hub-tui", None), "hub-tui");
    }
}
