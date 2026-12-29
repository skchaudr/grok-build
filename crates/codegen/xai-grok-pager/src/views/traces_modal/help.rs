//! `?`: every key of the current traces screen, from the same list its hint bar is cut from.
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::*;
use crate::input::key::key;
use crate::views::shortcuts_bar::HintItem;

fn hint(key: crate::input::key::KeyShortcut, label: &'static str, help: &'static str) -> HintItem {
    HintItem { description: Some(help.into()), ..HintItem::new(key, label) }
}

fn shown(display: &'static str, label: &'static str, help: &'static str) -> HintItem {
    HintItem { custom_display: Some(display), ..hint(key!(Enter), label, help) }
}

/// The board's keys, most used first: its hint bar shows as many as fit.
pub(super) fn board_hints() -> Vec<HintItem> {
    vec![
        hint(key!('?'), "keys", "This list"),
        hint(key!('f'), "deck", "Open the deck for any session, live or ended: calls, timings, hooks, stats (Enter opens grok's view)"),
        hint(key!('J'), "jump", "Bring a running session's terminal pane to the front"),
        hint(key!('x'), "stop", "Stop a running session's turn (asks first; Ctrl+x too)"),
        hint(key!('s'), "steer", "Send a running session a message into its turn (asks first; acpx sessions: queued after it)"),
        hint(key!('e'), "subagents", "Show or fold the session's subagents"),
        hint(key!(Tab), "view", "Next view: Live, Longest, Failed (session / last call), Projects, Harness"),
        hint(key!('V'), "views", "Views and themes: panels on/off, rows, the Also live strip, cycle the theme (saved)"),
        hint(key!('i'), "inspector", "Show or hide the pane under the table"),
        hint(key!('t'), "timeline", "Inspector: per-call duration bars and the context curve"),
        hint(key!('m'), "chat", "Inspector: the last messages and the subagents"),
        hint(key!('a'), "files", "Inspector: files read and edited"),
        shown("[ ]", "scroll", "Scroll the inspector"),
        hint(key!('n'), "noise", "Show or hide helper sessions (title generators, empty runs)"),
        hint(key!('c'), "compact", "One line per session"),
        hint(key!('r'), "resume", "Resume an ended session (asks first): in grok, else in its harness or on its machine in a new Rex tab"),
        hint(key!('y'), "copy", "Copy the session: title, harness, model, project, id, state, path"),
        hint(key!('/'), "search", "Search titles; Enter searches events too"),
        hint(key!('S'), "cass search", "Search the cass index on another machine"),
        shown("Enter", "open", "Open the session"),
        shown("1-5", "views", "Jump to a view"),
        hint(key!('R'), "rescan", "Re-index the trace sources"),
        hint(key!(Esc), "close", "Clear the search, else close traces"),
        shown("j/k ↑/↓", "move", "Move the selection"),
        shown("PgUp/PgDn", "page", "Move a page"),
        shown("g/G", "ends", "First / last row"),
    ]
}

/// The board's footer: the few keys that matter. `?` lists every one.
pub(super) fn board_footer() -> Vec<HintItem> {
    vec![
        shown("Enter", "open", "Open the session"),
        hint(key!('f'), "deck", "Open the deck"),
        hint(key!('r'), "resume", "Resume the session"),
        hint(key!(Tab), "view", "Next view"),
        hint(key!('?'), "keys", "Every key"),
    ]
}

/// The follow deck's keys. `Esc:back` leads so the way out always shows.
pub(super) fn deck_hints() -> Vec<HintItem> {
    vec![
        hint(key!(Esc), "back", "Back to the board"),
        hint(key!('?'), "keys", "This list"),
        hint(key!(Tab), "next live", "Follow the next running session (Shift+Tab: previous)"),
        hint(key!('J'), "jump", "Bring the session's terminal pane to the front"),
        hint(key!('x'), "stop", "Stop its running turn (asks first; Ctrl+x too)"),
        hint(key!('s'), "steer", "Send it a message into its turn (asks first; acpx sessions: queued after it)"),
        hint(key!('y'), "copy", "Copy the highlighted row: a call's command and output, an edit's diff, a message"),
        hint(key!('v'), "grok view", "Open the session in grok's view (v there comes back to this deck)"),
        shown("←/→", "traces", "Follow the previous / next trace on the board, without going back to it"),
        hint(key!('H'), "hooks", "Show or hide the highlighted call's hooks, one row per run"),
        hint(key!('O'), "hook output", "Open the highlighted call's hooks with stdout and stderr (Esc comes back)"),
        hint(key!('b'), "tool", "Show only calls of one tool: cycles Bash, Edit… then all"),
        hint(key!('S'), "stats", "Show or hide the stats band: performance, system impact, project impact"),
        hint(key!('F'), "files", "Show or hide the files read and edited under the stats"),
        hint(key!('L'), "also live", "Focus the Also live panel: j/k move, Enter follows, Esc gives it back"),
        hint(key!('f'), "subagent", "Follow the selected subagent"),
        hint(key!('p'), "parent", "Follow the parent session"),
        hint(key!('l'), "open call", "Show the selected call's result, or an edit as a highlighted diff (h folds it)"),
        hint(key!('e'), "error", "Next failed call"),
        hint(key!('G'), "tail", "Back to the tail"),
        shown("Enter", "inspect", "Inspect the selected row"),
        hint(key!('o'), "events", "Open the session's events"),
        shown("j/k ↑/↓", "move", "Move the selection"),
        shown("PgUp/PgDn", "page", "Move a page"),
        shown("g/G", "ends", "First row / back to the tail"),
    ]
}

/// grok's trace view: keys traces adds over the scrollback's own (Ctrl+X lists those).
/// `lines`: the chat is navigated line by line (`[ui].transcript_navigation`).
pub(crate) fn trace_view_hints(lines: bool) -> Vec<HintItem> {
    let copy = if lines { "Copy the selected lines, else the block under the cursor" } else { "Copy the selected block" };
    let mut hints = vec![
        hint(key!(Esc), "back", "Back to traces"),
        hint(key!(Tab), "next live", "The next running session (Shift+Tab: previous)"),
        hint(key!('J'), "jump", "Bring the session's terminal pane to the front"),
        hint(key!('x'), "stop", "Stop its running turn (asks first)"),
        hint(key!('s'), "steer", "Send it a message into its turn (asks first; acpx sessions: queued after it)"),
        hint(key!('?'), "keys", "This list"),
        hint(key!('v'), "deck", "This session's deck: calls, timings, hooks, stats (replaces the editor key here)"),
        hint(key!(F(3)), "panel", "The side panel: this session's details, subagents and traces"),
        hint(key!('y'), "copy", copy),
        shown("Enter", "open", "Open the selected block"),
        shown("j/k", "nav", if lines { "Move one line" } else { "Move between blocks" }),
        shown("Shift+l/h", "turn", "Next or previous turn"),
        shown("Ctrl+x", "shortcuts", "Every scrollback shortcut"),
    ];
    if lines {
        let at = hints.len() - 2;
        hints.insert(at, shown("Shift+↑/↓", "select", "Select lines (o swaps the ends, Esc clears)"));
    }
    hints
}

/// The same view opened from the workflow hub: Esc and Tab stay with the step, `v` opens the agent's timings,
/// and `m` messages the running step.
pub(crate) fn hub_view_hints(lines: bool) -> Vec<HintItem> {
    let mut hints = trace_view_hints(lines);
    for h in &mut hints {
        match h.label.as_ref() {
            "back" => h.description = Some("Back to the workflow, on the same step".into()),
            "next live" => h.description = Some("The step's next running agent (Shift+Tab: previous)".into()),
            "deck" => h.description = Some("This agent's calls and timings (Esc: back here)".into()),
            _ => {}
        }
    }
    let mut message = HintItem::new(key!('m'), "message step");
    message.description = Some("Message the running step".into());
    if let Some(pos) = hints.iter().position(|h| h.label == "deck") {
        hints.insert(pos + 1, message);
    } else {
        hints.push(message);
    }
    hints
}

/// A box over `area` listing `hints`, one per line: key, then what it does. Any key closes it.
pub(crate) fn render_help(buf: &mut Buffer, area: Rect, title: &str, hints: &[HintItem], theme: &Theme) {
    let theme = &theme.solid();
    let keys: Vec<String> = hints.iter().map(|h| h.bar_key_display()).collect();
    let key_w = keys.iter().map(|k| k.width()).max().unwrap_or(0);
    let text_w = hints.iter().map(|h| h.description.as_deref().unwrap_or(&h.label).width()).max().unwrap_or(0);
    let w = ((key_w + text_w + 7) as u16).min(area.width.saturating_sub(2));
    let h = (hints.len() as u16 + 4).min(area.height.saturating_sub(1));
    if w < 20 || h < 5 {
        return;
    }
    let r = Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h);
    let bg = theme.bg_base;
    ratatui::widgets::Clear.render(r, buf);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.selection_border).bg(bg))
        .title(Span::styled(format!(" {title} "), Style::default().fg(theme.text_primary).bg(bg).add_modifier(Modifier::BOLD)))
        .title_bottom(Span::styled(" any key closes ", theme.dim().bg(bg)))
        .style(Style::default().bg(bg));
    let inner = block.inner(r);
    block.render(r, buf);
    let text_room = (inner.width as usize).saturating_sub(key_w + 4);
    for (i, (hint, key)) in hints.iter().zip(&keys).enumerate() {
        let y = inner.y + 1 + i as u16;
        if y >= inner.y + inner.height {
            break;
        }
        let what = hint.description.as_deref().unwrap_or(&hint.label);
        let line = Line::from(vec![
            Span::styled(format!(" {key:<key_w$}  "), Style::default().fg(theme.accent_user).bg(bg).add_modifier(Modifier::BOLD)),
            Span::styled(truncate_str(what, text_room), Style::default().fg(theme.text_primary).bg(bg)),
        ]);
        buf.set_line(inner.x, y, &line, inner.width);
    }
}
