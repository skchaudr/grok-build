//! Focused live view of a single PIW mirror run: header, progress, what the run
//! is doing or waiting on, the chronological step list and the selected step.
//!
//! Pure rendering. The caller owns scrolling, selection and I/O.

use std::collections::HashMap;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::acpx::bundle::{self, NodeState, Outcome, Run, RunStatus, Step, fmt_duration};
use crate::acpx::step_digest::{effective_outcome, step_failure_reason};
use crate::theme::Theme;

/// Rows of run-level status detail / error shown before the step list.
const MAX_NOTICE_ROWS: usize = 12;
/// Rows of failure text shown for the selected step.
const MAX_FAILURE_ROWS: usize = 24;
/// Rows of output shown for the selected step.
const MAX_OUTPUT_ROWS: usize = 200;
const MAX_BAR_WIDTH: usize = 24;
const DETAIL_INDENT: usize = 2;

/// Lines for the live view of `run`. `selected` indexes `run.steps` (clamped).
pub fn live_lines(run: &Run, selected: usize, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let selected = selected.min(run.steps.len().saturating_sub(1));
    let mut out = Vec::new();
    push_header(&mut out, run, width, theme);
    push_current(&mut out, run, width, theme);
    push_steps(&mut out, run, selected, width, theme);
    push_step_detail(&mut out, run, selected, width, theme);
    out
}

fn push_header(out: &mut Vec<Line<'static>>, run: &Run, width: usize, theme: &Theme) {
    let status = run.summary.status;
    let status_color = run_status_color(status, theme);
    let title = if run.summary.title.is_empty() {
        &run.summary.run_id
    } else {
        &run.summary.title
    };
    out.push(clip_line(
        Line::from(vec![
            Span::styled(
                format!("{} ", status.glyph()),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                sanitize(title),
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        width,
    ));

    let mut facts = vec![status.label().to_string()];
    if !run.summary.flow_name.is_empty() {
        facts.push(sanitize(&run.summary.flow_name));
    }
    // The caller has no clock here; the last update is the freshest known time.
    facts.push(fmt_duration(run.duration_ms(run.summary.updated_ms)));
    push_packed(out, &facts, width, Style::default().fg(theme.gray));

    let (done, total) = run.progress();
    let label = format!("{done}/{total} nodes");
    let label_w = UnicodeWidthStr::width(label.as_str());
    let bar_w = width.saturating_sub(label_w + 1).min(MAX_BAR_WIDTH);
    if total > 0 && bar_w >= 4 {
        let filled = done.min(total) * bar_w / total;
        out.push(Line::from(vec![
            Span::styled("█".repeat(filled), Style::default().fg(status_color)),
            Span::styled(
                "░".repeat(bar_w - filled),
                Style::default().fg(theme.gray_dim),
            ),
            Span::styled(format!(" {label}"), Style::default().fg(theme.gray)),
        ]));
    } else {
        out.push(Line::from(Span::styled(
            clip(&label, width),
            Style::default().fg(theme.gray),
        )));
    }
}

/// What the run is doing right now: the running node, the waiting choice, or the failure.
fn push_current(out: &mut Vec<Line<'static>>, run: &Run, width: usize, theme: &Theme) {
    let status = run.summary.status;
    match status {
        RunStatus::Running => {
            if let Some(node) = run.summary.current_node.as_deref() {
                let attempt = attempts_of(run, node) + 1;
                push_now_line(out, NodeState::Running, "now", node, attempt, width, theme);
            }
            push_status_detail(out, run, width, Style::default().fg(theme.gray));
        }
        RunStatus::Waiting => {
            if let Some(node) = run.summary.waiting_on.as_deref() {
                let attempt = attempts_of(run, node).max(1);
                push_now_line(
                    out,
                    NodeState::Waiting,
                    "waiting on",
                    node,
                    attempt,
                    width,
                    theme,
                );
            }
            push_status_detail(out, run, width, Style::default().fg(theme.warning));
            push_choices(out, run, width, theme);
        }
        RunStatus::Failed | RunStatus::TimedOut => {
            let error = run
                .summary
                .error
                .as_deref()
                .filter(|e| !e.trim().is_empty())
                .map(str::to_string)
                .or_else(|| run.steps.iter().rev().find_map(step_failure_reason));
            if let Some(error) = error {
                push_wrapped(
                    out,
                    &error,
                    width,
                    0,
                    Style::default().fg(theme.accent_error),
                    MAX_NOTICE_ROWS,
                    theme,
                );
            }
        }
        RunStatus::Completed | RunStatus::Unknown => {}
    }
}

fn push_now_line(
    out: &mut Vec<Line<'static>>,
    state: NodeState,
    verb: &str,
    node: &str,
    attempt: usize,
    width: usize,
    theme: &Theme,
) {
    let color = node_state_color(state, theme);
    out.push(clip_line(
        Line::from(vec![
            Span::styled(
                format!("{} {verb} ", state.glyph()),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                sanitize(node),
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" · attempt {attempt}"),
                Style::default().fg(theme.gray),
            ),
        ]),
        width,
    ));
}

fn push_status_detail(out: &mut Vec<Line<'static>>, run: &Run, width: usize, style: Style) {
    if let Some(detail) = &run.summary.status_detail {
        if !detail.trim().is_empty() {
            // Theme is only needed for the overflow note; reuse the detail style there.
            push_wrapped_styled(out, detail, width, 0, style, style, MAX_NOTICE_ROWS);
        }
    }
}

fn push_choices(out: &mut Vec<Line<'static>>, run: &Run, width: usize, theme: &Theme) {
    let choices = bundle::gate_choices(run);
    if choices.is_empty() {
        out.push(Line::from(Span::styled(
            clip("no declared choices", width),
            Style::default().fg(theme.gray),
        )));
        return;
    }
    for (i, (label, file)) in choices.iter().enumerate() {
        out.push(clip_line(
            Line::from(vec![
                Span::styled(
                    format!("  {}. ", i + 1),
                    Style::default().fg(theme.gray_dim),
                ),
                Span::styled(
                    sanitize(label),
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" → {}", sanitize(file)),
                    Style::default().fg(theme.gray),
                ),
            ]),
            width,
        ));
    }
}

fn push_steps(
    out: &mut Vec<Line<'static>>,
    run: &Run,
    selected: usize,
    width: usize,
    theme: &Theme,
) {
    push_rule(out, "Steps", width, theme);
    let in_flight = if run.summary.status == RunStatus::Running {
        run.summary.current_node.as_deref()
    } else {
        None
    };
    if run.steps.is_empty() && in_flight.is_none() {
        out.push(Line::from(Span::styled(
            clip("  no steps yet", width),
            Style::default().fg(theme.gray),
        )));
        return;
    }

    let idx_w = (run.steps.len() + 1).to_string().len();
    let mut ordinals: HashMap<&str, usize> = HashMap::new();
    for (i, step) in run.steps.iter().enumerate() {
        let ordinal = ordinals.entry(step.node_id.as_str()).or_insert(0);
        *ordinal += 1;
        let state = step_state(run, i, step);
        let is_selected = i == selected;

        let mut name_style = Style::default().fg(theme.text_primary);
        if is_selected {
            name_style = name_style.add_modifier(Modifier::BOLD);
        }
        let mut spans = vec![
            Span::styled(
                if is_selected { "› " } else { "  " },
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{} ", state.glyph()),
                Style::default().fg(node_state_color(state, theme)),
            ),
            Span::styled(
                format!("{:>idx_w$} ", i + 1),
                Style::default().fg(theme.gray_dim),
            ),
            Span::styled(sanitize(&step.node_id), name_style),
        ];
        if *ordinal > 1 {
            spans.push(Span::styled(
                format!(" #{ordinal}"),
                Style::default().fg(theme.gray),
            ));
        }
        spans.push(Span::styled(
            format!("  {}", fmt_duration(step.duration_ms())),
            Style::default().fg(theme.gray_dim),
        ));
        match state {
            NodeState::Waiting => spans.push(Span::styled(
                "  waiting",
                Style::default().fg(theme.warning),
            )),
            NodeState::Done(Outcome::Ok) => {}
            _ => {
                let reason = step_failure_reason(step)
                    .and_then(|r| {
                        r.lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty())
                            .map(sanitize)
                    })
                    .unwrap_or_else(|| state_label(state).to_string());
                spans.push(Span::styled(
                    format!("  {reason}"),
                    Style::default().fg(node_state_color(state, theme)),
                ));
            }
        }
        if is_selected {
            for span in &mut spans {
                span.style = span.style.bg(theme.bg_highlight);
            }
        }
        out.push(clip_line(Line::from(spans), width));
    }

    if let Some(node) = in_flight {
        let attempt = attempts_of(run, node) + 1;
        let mut spans = vec![
            Span::raw("  "),
            Span::styled(
                format!("{} ", NodeState::Running.glyph()),
                Style::default().fg(theme.accent_running),
            ),
            Span::styled(
                format!("{:>idx_w$} ", run.steps.len() + 1),
                Style::default().fg(theme.gray_dim),
            ),
            Span::styled(sanitize(node), Style::default().fg(theme.text_primary)),
        ];
        if attempt > 1 {
            spans.push(Span::styled(
                format!(" #{attempt}"),
                Style::default().fg(theme.gray),
            ));
        }
        spans.push(Span::styled(
            "  running",
            Style::default().fg(theme.accent_running),
        ));
        out.push(clip_line(Line::from(spans), width));
    }
}

fn push_step_detail(
    out: &mut Vec<Line<'static>>,
    run: &Run,
    selected: usize,
    width: usize,
    theme: &Theme,
) {
    let Some(step) = run.steps.get(selected) else {
        return;
    };
    let total = run.steps.len();
    push_rule(
        out,
        &format!(
            "Step {}/{total} · {}",
            selected + 1,
            sanitize(&step.node_id)
        ),
        width,
        theme,
    );

    let state = step_state(run, selected, step);
    let state_color = node_state_color(state, theme);
    out.push(clip_line(
        Line::from(vec![
            Span::styled("status   ", Style::default().fg(theme.gray)),
            Span::styled(
                format!("{} {}", state.glyph(), state_label(state)),
                Style::default()
                    .fg(state_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" · {}", fmt_duration(step.duration_ms())),
                Style::default().fg(theme.gray),
            ),
        ]),
        width,
    ));

    let mut kind = step.kind.label().to_string();
    if let Some(agent) = step.agent_name.as_deref().filter(|a| !a.is_empty()) {
        kind.push_str(" · ");
        kind.push_str(&sanitize(agent));
    }
    push_field(out, "kind", &kind, width, theme);

    let ordinal = run.steps[..=selected]
        .iter()
        .filter(|s| s.node_id == step.node_id)
        .count();
    let attempts = attempts_of(run, &step.node_id);
    push_field(
        out,
        "attempt",
        &format!("{ordinal}/{attempts} · {}", sanitize(&step.attempt_id)),
        width,
        theme,
    );

    if let Some(reason) = step_failure_reason(step) {
        if !reason.trim().is_empty() {
            push_label(out, "failure", width, theme.accent_error);
            push_wrapped(
                out,
                &reason,
                width,
                DETAIL_INDENT,
                Style::default().fg(theme.accent_error),
                MAX_FAILURE_ROWS,
                theme,
            );
        }
    }

    let mut output = bundle::value_text(&step.output);
    if output.trim().is_empty() {
        output = step.raw_text.clone().unwrap_or_default();
    }
    if !output.trim().is_empty() {
        push_label(out, "output", width, theme.gray);
        push_wrapped(
            out,
            &output,
            width,
            DETAIL_INDENT,
            Style::default().fg(theme.text_secondary),
            MAX_OUTPUT_ROWS,
            theme,
        );
    }
}

fn push_field(out: &mut Vec<Line<'static>>, label: &str, value: &str, width: usize, theme: &Theme) {
    out.push(clip_line(
        Line::from(vec![
            Span::styled(format!("{label:<9}"), Style::default().fg(theme.gray)),
            Span::styled(value.to_string(), Style::default().fg(theme.text_primary)),
        ]),
        width,
    ));
}

fn push_label(out: &mut Vec<Line<'static>>, label: &str, width: usize, color: Color) {
    out.push(Line::from(Span::styled(
        clip(label, width),
        Style::default().fg(color),
    )));
}

fn push_rule(out: &mut Vec<Line<'static>>, title: &str, width: usize, theme: &Theme) {
    out.push(Line::default());
    let head = clip(&format!("── {title} "), width);
    let fill = width.saturating_sub(UnicodeWidthStr::width(head.as_str()));
    out.push(Line::from(vec![
        Span::styled(head, Style::default().fg(theme.gray)),
        Span::styled("─".repeat(fill), Style::default().fg(theme.gray_dim)),
    ]));
}

/// Joins `items` with " · ", breaking onto a new row when the next item does not fit.
fn push_packed(out: &mut Vec<Line<'static>>, items: &[String], width: usize, style: Style) {
    let mut cur = String::new();
    for item in items {
        let item = clip(item, width);
        if cur.is_empty() {
            cur = item;
        } else if UnicodeWidthStr::width(cur.as_str()) + 3 + UnicodeWidthStr::width(item.as_str())
            <= width
        {
            cur.push_str(" · ");
            cur.push_str(&item);
        } else {
            out.push(Line::from(Span::styled(
                std::mem::replace(&mut cur, item),
                style,
            )));
        }
    }
    if !cur.is_empty() {
        out.push(Line::from(Span::styled(cur, style)));
    }
}

fn push_wrapped(
    out: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    indent: usize,
    style: Style,
    max_rows: usize,
    theme: &Theme,
) {
    let note = Style::default().fg(theme.gray_dim);
    push_wrapped_styled(out, text, width, indent, style, note, max_rows);
}

/// Wraps `text` to `width`, stopping after `max_rows` rows with a note of what was left out.
fn push_wrapped_styled(
    out: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    indent: usize,
    style: Style,
    note_style: Style,
    max_rows: usize,
) {
    // Too narrow to afford an indent.
    let indent = if width <= indent + 4 { 0 } else { indent };
    let pad = " ".repeat(indent);
    let inner = width - indent;
    let mut rows = 0;
    let mut lines = text.trim_end().lines();
    while let Some(src) = lines.next() {
        let mut wrapped = Vec::new();
        wrap_line(&sanitize(src), inner, &mut wrapped);
        for row in wrapped {
            if rows == max_rows {
                let more = lines.by_ref().count() + 1;
                out.push(Line::from(Span::styled(
                    clip(&format!("{pad}… {more} more lines"), width),
                    note_style,
                )));
                return;
            }
            out.push(Line::from(Span::styled(format!("{pad}{row}"), style)));
            rows += 1;
        }
    }
}

/// Greedy wrap of one line, breaking at the last space when there is one.
fn wrap_line(src: &str, width: usize, out: &mut Vec<String>) {
    let width = width.max(1);
    let mut cur = String::new();
    let mut cur_w = 0;
    for ch in src.chars() {
        let w = ch.width().unwrap_or(0);
        if cur_w + w > width && !cur.is_empty() {
            match cur.rfind(' ') {
                Some(i) if i > 0 && ch != ' ' => {
                    let tail = cur[i + 1..].to_string();
                    cur.truncate(i);
                    out.push(cur.trim_end().to_string());
                    cur = tail;
                    cur_w = UnicodeWidthStr::width(cur.as_str());
                    if cur_w + w > width && !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                }
                _ => {
                    out.push(std::mem::take(&mut cur));
                    cur_w = 0;
                    if ch == ' ' {
                        continue;
                    }
                }
            }
        }
        cur.push(ch);
        cur_w += w;
    }
    out.push(cur);
}

/// Tabs become spaces and other control characters are dropped, so widths stay honest.
fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == '\t' {
            out.push_str("    ");
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn clip(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if UnicodeWidthStr::width(s) <= width {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > width - 1 {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
    let mut remaining = width;
    let mut spans = Vec::new();
    for span in line.spans {
        if remaining == 0 {
            break;
        }
        let w = UnicodeWidthStr::width(span.content.as_ref());
        if w <= remaining {
            remaining -= w;
            spans.push(span);
        } else {
            let cut = clip(span.content.as_ref(), remaining);
            spans.push(Span::styled(cut, span.style));
            break;
        }
    }
    Line::from(spans)
}

fn attempts_of(run: &Run, node_id: &str) -> usize {
    run.steps.iter().filter(|s| s.node_id == node_id).count()
}

/// A step's actual state: its effective outcome, except that the latest attempt
/// of the node the run is waiting on is still waiting.
fn step_state(run: &Run, idx: usize, step: &Step) -> NodeState {
    let is_latest = run.steps[idx + 1..]
        .iter()
        .all(|s| s.node_id != step.node_id);
    if is_latest
        && run.summary.status == RunStatus::Waiting
        && run.summary.waiting_on.as_deref() == Some(step.node_id.as_str())
    {
        return NodeState::Waiting;
    }
    NodeState::Done(effective_outcome(step))
}

fn state_label(state: NodeState) -> &'static str {
    match state {
        NodeState::NotRun => "not run",
        NodeState::Running => "running",
        NodeState::Waiting => "waiting",
        NodeState::Done(Outcome::Ok) => "ok",
        NodeState::Done(Outcome::Failed) => "failed",
        NodeState::Done(Outcome::TimedOut) => "timed out",
        NodeState::Done(Outcome::Cancelled) => "cancelled",
        NodeState::Done(Outcome::Unknown) => "unknown",
    }
}

fn run_status_color(status: RunStatus, theme: &Theme) -> Color {
    match status {
        RunStatus::Running => theme.accent_running,
        RunStatus::Waiting => theme.warning,
        RunStatus::Completed => theme.accent_success,
        RunStatus::Failed | RunStatus::TimedOut => theme.accent_error,
        RunStatus::Unknown => theme.gray,
    }
}

fn node_state_color(state: NodeState, theme: &Theme) -> Color {
    match state {
        NodeState::NotRun => theme.gray_dim,
        NodeState::Running => theme.accent_running,
        NodeState::Waiting => theme.warning,
        NodeState::Done(Outcome::Ok) => theme.accent_success,
        NodeState::Done(Outcome::Failed | Outcome::TimedOut) => theme.accent_error,
        NodeState::Done(Outcome::Cancelled | Outcome::Unknown) => theme.gray,
    }
}
