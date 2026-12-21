//! Follow one agent without leaving the others.
//!
//! The stream is the in-process `Follower` (the same rows as `grok-traces follow`): the agent's text, calls
//! and its subagents, together. Under it, every other running session stays visible. Tab, or a click on that
//! strip, follows the next one on this machine. `v` opens grok's session view. A short screen keeps the stream
//! and folds the strip to one line.

use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;
use xai_grok_traces::follow::short_model;
use xai_grok_traces::{SessionRow, Status, source_label};

use super::board::{self, Board, LiveView};
use super::{TracesModalState, clean_name, fmt_age, now_ms};
use crate::app::app_view::InputOutcome;
use crate::input::key::key;
use crate::render::line_utils::{truncate_line, truncate_str};
use crate::theme::Theme;
use crate::views::shortcuts_bar::{HintItem, ShortcutsBar};

/// The stream keeps at least this many rows. Below that the strip gives its lines back.
const MIN_STREAM: u16 = 8;
/// Agents drawn in the "Also live" panel before it scrolls.
const STRIP_CAP: usize = 3;

/// `(stream rows, strip rows)` inside an area that also has a header line and a footer line.
pub(super) fn bands(height: u16, others: usize) -> (u16, u16) {
    let body = height.saturating_sub(2);
    if others == 0 || body <= MIN_STREAM {
        return (body, 0);
    }
    // A bordered panel: two border rows around the agents.
    let full = 2 + others.min(STRIP_CAP) as u16;
    if body >= MIN_STREAM + full {
        (body - full, full)
    } else if body > MIN_STREAM {
        (body - 1, 1)
    } else {
        (body, 0)
    }
}

/// Running sessions, each parent then its running subagents, in list order.
pub(super) fn roster(
    roots: &[SessionRow],
    kids: &HashMap<String, Vec<SessionRow>>,
    live: Option<&LiveView>,
) -> Vec<SessionRow> {
    let is_live = |r: &SessionRow| match live {
        Some(l) => l.live_state(r).is_some(),
        None => r.status == Status::Active,
    };
    let mut out = Vec::new();
    for r in roots {
        // A parent at its prompt still shows when a subagent of it works.
        let kids_live = kids.get(&r.id).into_iter().flatten().any(is_live);
        if !is_live(r) && !kids_live {
            continue;
        }
        out.push(r.clone());
        for c in kids.get(&r.id).into_iter().flatten() {
            if is_live(c) {
                out.push(c.clone());
            }
        }
    }
    out
}

/// Index into `agents` of the next running session on this machine. `None` when there is nowhere to go.
pub(super) fn next_local(agents: &[SessionRow], current: &str, back: bool) -> Option<usize> {
    let local: Vec<usize> = agents
        .iter()
        .enumerate()
        .filter(|(_, a)| a.host.is_none())
        .map(|(i, _)| i)
        .collect();
    let n = local.len();
    if n == 0 || (n == 1 && agents[local[0]].id == current) {
        return None;
    }
    let at = match local.iter().position(|&i| agents[i].id == current) {
        Some(p) if back => (p + n - 1) % n,
        Some(p) => (p + 1) % n,
        None if back => n - 1,
        None => 0,
    };
    Some(local[at])
}

/// The running sessions under the followed one: what the strip lists.
fn others_of(state: &TracesModalState) -> Vec<SessionRow> {
    let id = state.follow_view.as_ref().map(|f| f.root.id.clone()).unwrap_or_default();
    let on = state.board.as_ref().is_none_or(|b| b.prefs.strip);
    if !on {
        return Vec::new();
    }
    roster(&state.shown_roots, &state.shown_children, state.board.as_ref().map(|b| &b.live)).into_iter().filter(|r| r.id != id).collect()
}

/// Keys while the Also live panel has the keyboard: j/k move its highlight, Enter follows it, Esc or L gives it back.
fn strip_key(state: &mut TracesModalState, key: &KeyEvent) -> InputOutcome {
    let others = others_of(state);
    let Some(b) = state.board.as_mut() else { return InputOutcome::Unchanged };
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => b.strip_sel = (b.strip_sel + 1).min(others.len().saturating_sub(1)),
        KeyCode::Char('k') | KeyCode::Up => b.strip_sel = b.strip_sel.saturating_sub(1),
        KeyCode::Esc | KeyCode::Char('L') | KeyCode::Char('q') => b.strip_focus = false,
        KeyCode::Enter => {
            let Some(row) = others.get(b.strip_sel).cloned() else { return InputOutcome::Unchanged };
            b.strip_focus = false;
            return open_strip_row(state, row);
        }
        _ => return InputOutcome::Unchanged,
    }
    InputOutcome::Changed
}

pub(super) fn handle_key(state: &mut TracesModalState, key: &KeyEvent) -> InputOutcome {
    if state.board.as_ref().is_some_and(|b| b.strip_focus) {
        return strip_key(state, key);
    }
    let root = state.follow_view.as_ref().map(|f| f.root.clone());
    if let Some(out) = state.control_key(root, key) {
        return out;
    }
    match key.code {
        KeyCode::Char('?') => {
            state.help = true;
            InputOutcome::Changed
        }
        KeyCode::Esc | KeyCode::Char('q') => {
            state.leave_follow();
            InputOutcome::Changed
        }
        KeyCode::Enter => {
            if state.follow_inspect() {
                InputOutcome::Changed
            } else {
                InputOutcome::Unchanged
            }
        }
        KeyCode::Char('o') => {
            state.follow_trajectory();
            InputOutcome::Changed
        }
        KeyCode::Char('v') => open_grok(state),
        KeyCode::Char('L') => {
            let n = others_of(state).len();
            match state.board.as_mut() {
                Some(b) if n > 0 => {
                    b.strip_focus = true;
                    b.strip_sel = b.strip_sel.min(n - 1);
                    InputOutcome::Changed
                }
                _ => InputOutcome::Unchanged,
            }
        }
        KeyCode::Left => walk(state, true),
        KeyCode::Right => walk(state, false),
        KeyCode::Char('y') => {
            let index = state.index.as_ref();
            match state.follow_view.as_mut().and_then(|f| f.copy_selected(index)) {
                Some(text) => InputOutcome::Action(crate::app::actions::Action::TracesCopy { text }),
                None => {
                    state.set_status("highlight a row to copy it (↑/↓)");
                    InputOutcome::Changed
                }
            }
        }
        KeyCode::Char('O') => changed(state.follow_hook_popup()),
        KeyCode::Char('f') => changed(state.follow_into()),
        KeyCode::Char('p') => changed(state.follow_parent()),
        KeyCode::Tab => jump(state, false),
        KeyCode::BackTab => jump(state, true),
        code => {
            if state.follow_view.as_mut().is_some_and(|f| f.key(code)) {
                InputOutcome::Changed
            } else {
                InputOutcome::Unchanged
            }
        }
    }
}

/// ←/→: the trace listed before/after the followed one on the board, followed in place (no trip back to the board).
fn walk(state: &mut TracesModalState, back: bool) -> InputOutcome {
    let Some(current) = state.follow_view.as_ref().map(|f| f.root.id.clone()) else { return InputOutcome::Unchanged };
    let Some(rows) = state.board.as_ref().map(|b| b.listed(&state.shown_roots, &state.shown_children)) else { return InputOutcome::Unchanged };
    let at = rows.iter().position(|r| r.id == current);
    let followable = |r: &&SessionRow| r.host.is_none();
    let to = match (at, back) {
        (Some(i), true) => rows[..i].iter().rposition(|r| followable(&r)),
        (Some(i), false) => rows[i + 1..].iter().position(|r| followable(&r)).map(|n| i + 1 + n),
        (None, true) => rows.iter().rposition(|r| followable(&r)),
        (None, false) => rows.iter().position(|r| followable(&r)),
    };
    let Some(row) = to.and_then(|i| rows.get(i)).cloned() else {
        state.set_status(if back { "first trace" } else { "last trace" });
        return InputOutcome::Changed;
    };
    changed(state.open_follow_row(row))
}

fn changed(did: bool) -> InputOutcome {
    if did { InputOutcome::Changed } else { InputOutcome::Unchanged }
}

pub(super) fn handle_mouse(state: &mut TracesModalState, mouse: &MouseEvent) -> InputOutcome {
    match mouse.kind {
        MouseEventKind::ScrollDown => state.wheel(super::WHEEL),
        MouseEventKind::ScrollUp => state.wheel(-(super::WHEEL)),
        MouseEventKind::Down(MouseButton::Left) => click_strip(state, mouse.row),
        _ => InputOutcome::Unchanged,
    }
}

fn jump(state: &mut TracesModalState, back: bool) -> InputOutcome {
    let agents = roster(&state.shown_roots, &state.shown_children, state.board.as_ref().map(|b| &b.live));
    let current = state
        .follow_view
        .as_ref()
        .map(|f| f.root.id.clone())
        .unwrap_or_default();
    let Some(i) = next_local(&agents, &current, back) else {
        return InputOutcome::Unchanged;
    };
    let row = agents[i].clone();
    // A harness grok's view reads leaves the deck for that view, the one live view for it.
    if board::grok_action(row.clone()).is_some() {
        state.leave_follow();
        return board::open(state, row);
    }
    if state.open_follow_row(row) {
        InputOutcome::Changed
    } else {
        InputOutcome::Unchanged
    }
}

fn click_strip(state: &mut TracesModalState, y: u16) -> InputOutcome {
    let Some(id) = state.board.as_ref().and_then(|b| {
        b.strip_hits
            .iter()
            .find(|(row, _)| *row == y)
            .map(|(_, id)| id.clone())
    }) else {
        return InputOutcome::Unchanged;
    };
    let agents = roster(&state.shown_roots, &state.shown_children, state.board.as_ref().map(|b| &b.live));
    let Some(row) = agents.into_iter().find(|r| r.id == id) else {
        return InputOutcome::Unchanged;
    };
    open_strip_row(state, row)
}

fn open_strip_row(state: &mut TracesModalState, row: SessionRow) -> InputOutcome {
    if row.host.is_some() {
        return open_grok_row(state, row);
    }
    if board::grok_action(row.clone()).is_some() {
        state.leave_follow();
        return board::open(state, row);
    }
    if state.open_follow_row(row) {
        InputOutcome::Changed
    } else {
        InputOutcome::Unchanged
    }
}

fn open_grok(state: &mut TracesModalState) -> InputOutcome {
    let Some(row) = state.follow_view.as_ref().map(|f| f.root.clone()) else {
        return InputOutcome::Unchanged;
    };
    open_grok_row(state, row)
}

fn open_grok_row(state: &mut TracesModalState, row: SessionRow) -> InputOutcome {
    match board::grok_action(row) {
        Some(action) => InputOutcome::Action(action),
        None => {
            state.set_status("o opens its events");
            InputOutcome::Changed
        }
    }
}

pub(super) fn render(buf: &mut Buffer, area: Rect, state: &mut TracesModalState) {
    let theme = Theme::current();
    let base = Style::default().bg(theme.bg_base);
    ratatui::widgets::Clear.render(area, buf);
    buf.set_style(area, base);
    if let Some(b) = state.board.as_mut() {
        b.strip_hits.clear();
    }
    if area.width < 30 || area.height < 6 {
        return;
    }
    let now = now_ms();
    let agents = roster(
        &state.shown_roots,
        &state.shown_children,
        state.board.as_ref().map(|b| &b.live),
    );
    let (title, live, source, cwd, id, model, model_history) = state
        .follow_view
        .as_ref()
        .map(|f| {
            let root = state.fresh(f.root.clone());
            let history = root
                .previous_model
                .as_ref()
                .and_then(|_| root.model_label());
            (
                clean_name(&root),
                f.is_live(),
                root.source,
                root.cwd,
                root.id,
                root.model,
                history,
            )
        })
        .unwrap_or_default();
    let others: Vec<SessionRow> = agents.into_iter().filter(|r| r.id != id).collect();
    let badge = state.follow_view.as_ref().and_then(|f| state.owner_badge(&state.fresh(f.root.clone())));
    // The status (or the steer line being typed) takes the row above the footer.
    let status = state.status_line();
    let status_h = u16::from(status.is_some());
    let (stream_h, strip_h) = bands(area.height - status_h, others.len());
    // The stats band sits under the header and takes only what the stream can spare.
    let stats = state.follow_view.as_ref().map(|f| f.stats_lines(area.width.saturating_sub(4) as usize, &theme)).unwrap_or_default();
    let stats_h = (stats.len() as u16).min(stream_h.saturating_sub(MIN_STREAM + 1));
    let stream_h = stream_h - stats_h;

    render_header(
        buf,
        Rect::new(area.x + 2, area.y, area.width.saturating_sub(4), 1),
        &title,
        live,
        &source,
        badge,
        model.as_deref(),
        model_history.as_deref(),
        cwd.as_deref(),
        others.len(),
        &theme,
    );
    let footer_y = area.y + area.height - 1;
    render_footer(buf, Rect::new(area.x, footer_y, area.width, 1));
    if let Some(msg) = status {
        let w = area.width.saturating_sub(4);
        if state.confirming() {
            buf.set_line(area.x + 2, footer_y - 1, &super::control::warning_line(&msg, w as usize, &theme), w);
        } else {
            let style = if state.steering() { Style::default().fg(theme.text_primary) } else { theme.dim() };
            buf.set_line(area.x + 2, footer_y - 1, &Line::from(Span::styled(truncate_str(&msg, w as usize), style.bg(theme.bg_base))), w);
        }
    }

    // One row of air under the header, as grok's view leaves under its title bar, when the stream can spare it.
    let air = u16::from(stream_h > MIN_STREAM);
    for (n, line) in stats.into_iter().take(stats_h as usize).enumerate() {
        buf.set_line(area.x + 2, area.y + 1 + n as u16, &line, area.width.saturating_sub(4));
    }
    let stream = Rect::new(
        area.x + 2,
        area.y + 1 + stats_h + air,
        area.width.saturating_sub(4),
        stream_h - air,
    );
    if let Some(f) = state.follow_view.as_mut() {
        f.render(buf, stream, state.index.as_ref(), &theme, now);
    }
    if strip_h > 0 {
        let strip = Rect::new(
            area.x + 2,
            stream.y + stream.height,
            area.width.saturating_sub(4),
            strip_h,
        );
        let waiting = waiting_ids(state);
        render_strip(buf, strip, state.board.as_mut(), &others, &waiting, &theme);
    }
    if state.help {
        super::help::render_help(buf, area, "Follow keys", &super::help::deck_hints(), &theme);
    }
}

fn render_header(
    buf: &mut Buffer,
    area: Rect,
    title: &str,
    live: bool,
    source: &str,
    badge: Option<&str>,
    model: Option<&str>,
    model_history: Option<&str>,
    cwd: Option<&str>,
    others: usize,
    theme: &Theme,
) {
    let bg = theme.bg_base;
    let (word, color) = if live {
        ("● live", theme.accent_success)
    } else {
        ("■ ended", theme.gray)
    };
    let lead = "traces  ";
    let title = truncate_str(title, (area.width as usize).saturating_sub(lead.width() + word.width() + 2));
    let meta_room = (area.width as usize).saturating_sub(lead.width() + title.width() + 2 + word.width());
    // The title gets the room first. The details then go in this order: the other-live count, the project, the
    // model; what is left shortens, and below six columns goes. The live word stays.
    let fixed: Vec<String> = std::iter::once(source_label(source).to_string()).chain(badge.map(str::to_string)).collect();
    let optional = [model.map(short_model), Some(board::project(cwd)), (others > 0).then(|| format!("{others} other live"))];
    let forms: Vec<String> = (0..=optional.len())
        .rev()
        .flat_map(|keep| {
            let form =
                |history| {
                    let parts: Vec<String> =
                        fixed
                            .iter()
                            .cloned()
                            .chain(optional[..keep].iter().enumerate().filter_map(
                                |(index, part)| {
                                    if index == 0 && history {
                                        model_history.map(str::to_owned)
                                    } else {
                                        part.clone()
                                    }
                                },
                            ))
                            .collect();
                    format!("  {}", parts.join(" · "))
                };
            (keep > 0 && model_history.is_some())
                .then(|| form(true))
                .into_iter()
                .chain(std::iter::once(form(false)))
        })
        .collect();
    let meta = match forms.iter().find(|m| m.width() <= meta_room) {
        _ if meta_room < 6 => String::new(),
        Some(m) => m.clone(),
        None => truncate_str(forms.last().expect("one form"), meta_room),
    };
    let rw = word.width() + meta.width();
    let left_w = (area.width as usize).saturating_sub(rw + 2);
    let line = Line::from(vec![
        Span::styled(lead, theme.dim().bg(bg)),
        Span::styled(
            title,
            Style::default()
                .fg(theme.text_primary)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    buf.set_line(area.x, area.y, &line, left_w as u16);
    if rw + 2 < area.width as usize {
        let right = Line::from(vec![
            Span::styled(word, Style::default().fg(color).bg(bg)),
            Span::styled(meta, theme.muted().bg(bg)),
        ]);
        buf.set_line(area.x + area.width - rw as u16, area.y, &right, rw as u16);
    }
}

fn render_footer(buf: &mut Buffer, area: Rect) {
    let hints = super::help::deck_hints();
    let inner = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(2),
        ..area
    };
    ShortcutsBar::new(&hints).render(inner, buf);
}

/// Ids of the other running sessions that are at their prompt, for the strip's `○`.
pub(super) fn waiting_ids(state: &TracesModalState) -> HashSet<String> {
    let Some(b) = state.board.as_ref() else { return HashSet::new() };
    state
        .shown_roots
        .iter()
        .chain(state.shown_children.values().flatten())
        .filter(|r| b.live.live_state(r) == Some(board::RowState::Wait))
        .map(|r| r.id.clone())
        .collect()
}

/// The "Also live" panel: a bordered box, at most three agents at a time, a scrollbar-less `↓ +K` in the title when
/// more wait below. Focused (`L` in the deck), j/k move a highlight and the list follows it. One line when short.
pub(super) fn render_strip(
    buf: &mut Buffer,
    area: Rect,
    board: Option<&mut Board>,
    others: &[SessionRow],
    waiting: &HashSet<String>,
    theme: &Theme,
) {
    let bg = theme.bg_base;
    if area.height < 3 {
        let names = others.iter().map(clean_name).collect::<Vec<_>>().join(" · ");
        let line = truncate_str(&format!("also live {}   {names}", others.len()), area.width as usize);
        buf.set_line(area.x, area.y, &Line::from(Span::styled(line, theme.dim().bg(bg))), area.width);
        return;
    }
    let (focus, sel) = board.as_ref().map_or((false, 0), |b| (b.strip_focus, b.strip_sel.min(others.len().saturating_sub(1))));
    let slots = (area.height as usize).saturating_sub(2);
    // The window scrolls just far enough to keep the highlight in view.
    let top = if focus { sel.saturating_sub(slots.saturating_sub(1)) } else { 0 };
    let hidden = others.len().saturating_sub(top + slots);
    let mut title = format!(" Also live {} ", others.len());
    if hidden > 0 {
        title.push_str(&format!("↓ +{hidden} "));
    }
    let border = if focus { theme.accent_user } else { theme.selection_border };
    let block = ratatui::widgets::Block::bordered()
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(Style::default().fg(border).bg(bg))
        .title(Span::styled(title, theme.muted().bg(bg).add_modifier(Modifier::BOLD)))
        .title_bottom(Span::styled(if focus { " j/k move · Enter follow · Esc back " } else { " L focus " }, theme.dim().bg(bg)))
        .style(Style::default().bg(bg));
    let inner = block.inner(area);
    block.render(area, buf);
    for (i, row) in others.iter().skip(top).take(slots).enumerate() {
        let y = inner.y + i as u16;
        agent_line(buf, inner.x, y, inner.width, row, waiting.contains(&row.id), focus && top + i == sel, theme);
    }
    if let Some(b) = board {
        for (i, row) in others.iter().skip(top).take(slots).enumerate() {
            b.strip_hits.push((inner.y + i as u16, row.id.clone()));
        }
    }
}

/// One agent: state badge, name, then harness · project · age. Static: nothing here moves between polls.
#[allow(clippy::too_many_arguments)]
fn agent_line(buf: &mut Buffer, x: u16, y: u16, w: u16, row: &SessionRow, waiting: bool, selected: bool, theme: &Theme) {
    let bg = if selected { theme.bg_highlight } else { theme.bg_base };
    buf.set_style(Rect::new(x, y, w, 1), Style::default().bg(bg));
    let (glyph, word, color) = if waiting { ("○", "Wait", theme.accent_tool) } else { ("●", "Run ", theme.accent_running) };
    let indent = if row.parent_id.is_some() { "  └ " } else { " " };
    let mut meta = Vec::new();
    if let Some(h) = &row.host {
        meta.push(h.clone());
    }
    if row.parent_id.is_none() {
        meta.push(source_label(&row.source).to_string());
        meta.push(board::project(row.cwd.as_deref()));
    } else {
        meta.push("subagent".into());
    }
    let right = meta.join(" · ");
    let room = (w as usize).saturating_sub(right.width() + 2);
    let left = truncate_line(
        Line::from(vec![
            Span::styled(format!("{indent}{glyph} {word} "), Style::default().fg(color).bg(bg)),
            Span::styled(clean_name(row), Style::default().fg(theme.text_primary).bg(bg)),
        ]),
        room,
    );
    let pad = (w as usize).saturating_sub(left.width() + right.width() + 1);
    let mut spans = left.spans;
    spans.push(Span::styled(" ".repeat(pad), Style::default().bg(bg)));
    spans.push(Span::styled(right, theme.dim().bg(bg)));
    buf.set_line(x, y, &Line::from(spans), w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, active: bool) -> SessionRow {
        SessionRow {
            id: id.into(),
            source: "claude".into(),
            title: id.into(),
            status: if active {
                Status::Active
            } else {
                Status::Completed
            },
            ..Default::default()
        }
    }

    fn header(title: &str, w: u16) -> String {
        let area = Rect::new(0, 0, w, 1);
        let mut buf = Buffer::empty(area);
        let theme = Theme::current();
        render_header(
            &mut buf,
            area,
            title,
            true,
            "claude",
            Some("rex"),
            Some("claude-opus-5-5"),
            None,
            Some("/Users/x/repos/grok-build"),
            2,
            &theme,
        );
        (0..w).map(|x| buf[(x, 0)].symbol().to_string()).collect()
    }

    #[test]
    fn the_footer_shows_the_way_back_and_the_keys_at_80_columns() {
        let area = Rect::new(0, 0, 80, 1);
        let mut buf = Buffer::empty(area);
        render_footer(&mut buf, area);
        let line: String = (0..80).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert!(line.trim_start().starts_with("Esc:back  │  ?:keys"), "{line}");
    }

    #[test]
    fn the_header_gives_the_title_room_before_the_details() {
        let title = "Grok traces observability: control and presentation";
        let line = header(title, 80);
        assert!(line.contains(title), "the whole title at 80 columns\n{line}");
        assert!(line.contains("● live"), "{line}");
        let wide = header(title, 160);
        assert!(wide.contains("2 other live"), "the details when there is room\n{wide}");
        let narrow = header(title, 40);
        assert!(narrow.contains("● live") && narrow.contains("Grok traces"), "{narrow}");
        // The details go whole, the other-live count first, then the project, then the model.
        let short = "fix it";
        let full = header(short, 100);
        assert!(full.contains("Claude · rex · opus-5-5 · grok-build · 2 other live"), "{full}");
        let less = header(short, 70);
        assert!(less.contains("Claude · rex · opus-5-5 · grok-build") && !less.contains("other live"), "{less}");
        let least = header(short, 48);
        assert!(least.contains("Claude · rex") && !least.contains("grok-build"), "the badge stays with the harness\n{least}");
    }

    #[test]
    fn roster_is_running_parents_then_their_running_subagents() {
        let roots = vec![row("a", false), row("b", true)];
        let mut done = row("b1", false);
        done.parent_id = Some("b".into());
        let mut live = row("b2", true);
        live.parent_id = Some("b".into());
        let kids = HashMap::from([("b".into(), vec![done, live])]);
        let ids: Vec<_> = roster(&roots, &kids, None).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["b", "b2"]);
    }

    #[test]
    fn tab_moves_across_local_live_agents_and_skips_other_machines() {
        let mut remote = row("air", true);
        remote.host = Some("sab-air".into());
        let agents = vec![row("a", true), remote, row("c", true)];
        assert_eq!(next_local(&agents, "a", false), Some(2));
        assert_eq!(next_local(&agents, "c", false), Some(0));
        assert_eq!(next_local(&agents, "c", true), Some(0));
        assert_eq!(
            next_local(&agents, "gone", false),
            Some(0),
            "a followed session that has ended jumps to a live one"
        );
        assert_eq!(next_local(&agents[..1], "a", false), None);
    }

    #[test]
    fn a_short_screen_keeps_the_stream_and_collapses_the_strip() {
        assert_eq!(bands(40, 3), (33, 5), "a bordered panel: two rules and three agents");
        assert_eq!(bands(40, 6), (33, 5), "never more than three rows");
        assert_eq!(bands(14, 6), (11, 1), "one line names the others");
        assert_eq!(bands(10, 4), (8, 0));
        assert_eq!(bands(40, 0), (38, 0));
    }

    fn strip_text(others: &[SessionRow], waiting: &HashSet<String>, h: u16) -> String {
        let area = Rect::new(0, 0, 80, h);
        let mut buf = Buffer::empty(area);
        render_strip(&mut buf, area, None, others, waiting, &Theme::current());
        (0..h).map(|y| (0..80).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn the_also_live_panel_is_a_bordered_box_of_three_rows_with_the_rest_counted() {
        let others: Vec<SessionRow> = (0..5).map(|i| row(&format!("s{i}"), true)).collect();
        let text = strip_text(&others, &HashSet::from(["s1".to_string()]), 5);
        assert!(text.contains("Also live 5") && text.contains("↓ +2"), "{text}");
        assert!(text.contains('╭') && text.contains('╰'), "a real frame: {text}");
        assert_eq!(text.matches("Run ").count() + text.matches("Wait").count(), 3, "{text}");
        assert!(text.contains("○ Wait"), "a session at its prompt is not shown as running: {text}");
        assert!(!text.contains('⠋') && !text.contains("▸"), "no spinner glyph that changes between polls: {text}");
    }

    #[test]
    fn a_focused_panel_scrolls_to_keep_its_highlight_in_view() {
        let others: Vec<SessionRow> = (0..5).map(|i| row(&format!("s{i}"), true)).collect();
        let mut board = Board::new();
        board.strip_focus = true;
        board.strip_sel = 4;
        let area = Rect::new(0, 0, 80, 5);
        let mut buf = Buffer::empty(area);
        render_strip(&mut buf, area, Some(&mut board), &others, &HashSet::new(), &Theme::current());
        let text: String = (0..5).map(|y| (0..80).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("s4") && !text.contains("s0"), "{text}");
        assert_eq!(board.strip_hits.len(), 3);
    }
}
