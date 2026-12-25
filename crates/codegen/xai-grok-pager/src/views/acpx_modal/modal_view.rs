//! Pure view-model helpers for the `/acpx` single-run modal: pane zoom/layout,
//! branch-pruned graph views, spatial selection, waiting-gate
//! banners with preceding failure context, and per-step structural badges.

use std::collections::HashSet;

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::acpx::bundle::{FlowEdge, Run};
use crate::acpx::step_digest::{
    active_branch_nodes, digest_step_files, extract_step_validations, extract_step_verdict,
    latest_run_failure, non_zero_exit_code, parse_scoped_node_id, step_attempt_budget,
    step_time_budget, step_trace_link,
};
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;

/// Which pane of the `/acpx` single-run view is zoomed/maximized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModalZoom {
    #[default]
    Split,
    Graph,
    Detail,
}

impl ModalZoom {
    pub fn toggle_graph(self) -> Self {
        match self {
            Self::Graph => Self::Split,
            Self::Split | Self::Detail => Self::Graph,
        }
    }

    pub fn toggle_detail(self) -> Self {
        match self {
            Self::Detail => Self::Split,
            Self::Split | Self::Graph => Self::Detail,
        }
    }

    pub fn header_badge(self) -> Option<&'static str> {
        match self {
            Self::Split => None,
            Self::Graph => Some("GRAPH ZOOM (m/Esc)"),
            Self::Detail => Some("DETAIL ZOOM (z/Esc)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunBodyLayout {
    pub graph_rows: usize,
    pub show_separator: bool,
    pub stages_rect: Option<Rect>,
    pub detail_rect: Option<Rect>,
    pub vertical_sep_x: Option<u16>,
}

/// Compute the layout below the header and banner at row `y_after_banner` within `area`.
pub fn compute_run_body_layout(
    area: Rect,
    y_after_banner: u16,
    actual_graph_lines: usize,
    show_graph: bool,
    zoom: ModalZoom,
) -> RunBodyLayout {
    let remaining_h = area
        .y
        .saturating_add(area.height)
        .saturating_sub(y_after_banner);

    if remaining_h == 0 || area.width == 0 {
        return RunBodyLayout {
            graph_rows: 0,
            show_separator: false,
            stages_rect: None,
            detail_rect: None,
            vertical_sep_x: None,
        };
    }

    match zoom {
        ModalZoom::Graph => RunBodyLayout {
            graph_rows: remaining_h as usize,
            show_separator: false,
            stages_rect: None,
            detail_rect: None,
            vertical_sep_x: None,
        },
        ModalZoom::Detail => RunBodyLayout {
            graph_rows: 0,
            show_separator: false,
            stages_rect: None,
            detail_rect: Some(Rect::new(area.x, y_after_banner, area.width, remaining_h)),
            vertical_sep_x: None,
        },
        ModalZoom::Split => {
            let max_graph_budget = if show_graph && area.height >= 16 {
                ((area.height as usize) * 2 / 5)
                    .max(1)
                    .min((remaining_h as usize).saturating_sub(3))
            } else {
                0
            };

            let graph_rows = actual_graph_lines.min(max_graph_budget);
            let show_separator = (remaining_h as usize) > graph_rows;
            let body_y = y_after_banner
                .saturating_add(graph_rows as u16)
                .saturating_add(u16::from(show_separator));
            let body_h = area.y.saturating_add(area.height).saturating_sub(body_y);

            if body_h == 0 {
                return RunBodyLayout {
                    graph_rows,
                    show_separator,
                    stages_rect: None,
                    detail_rect: None,
                    vertical_sep_x: None,
                };
            }

            if area.width >= 110 {
                let left_w = ((area.width as u32 * 2 / 5) as u16).clamp(44, 72);
                let sep_x = area.x.saturating_add(left_w);
                let detail_x = sep_x.saturating_add(1);
                let detail_w = area.x.saturating_add(area.width).saturating_sub(detail_x);

                RunBodyLayout {
                    graph_rows,
                    show_separator,
                    stages_rect: Some(Rect::new(area.x, body_y, left_w, body_h)),
                    detail_rect: Some(Rect::new(detail_x, body_y, detail_w, body_h)),
                    vertical_sep_x: Some(sep_x),
                }
            } else if body_h >= 9 {
                // Too narrow for two columns: the steps above, one row for a rule, and the
                // step's text below.
                let steps_h = (body_h - 1) / 2;
                let text_y = body_y.saturating_add(steps_h).saturating_add(1);
                RunBodyLayout {
                    graph_rows,
                    show_separator,
                    stages_rect: Some(Rect::new(area.x, body_y, area.width, steps_h)),
                    detail_rect: Some(Rect::new(
                        area.x,
                        text_y,
                        area.width,
                        body_h - steps_h - 1,
                    )),
                    vertical_sep_x: None,
                }
            } else {
                RunBodyLayout {
                    graph_rows,
                    show_separator,
                    stages_rect: Some(Rect::new(area.x, body_y, area.width, body_h)),
                    detail_rect: None,
                    vertical_sep_x: None,
                }
            }
        }
    }
}

/// Return a cloned `Run` whose `flow` has untaken branches pruned by calling
/// `crate::acpx::step_digest::active_branch_nodes`.
pub fn prune_run_for_graph(run: &Run) -> Run {
    let mut pruned = run.clone();
    if pruned.flow.nodes.is_empty() {
        return pruned;
    }

    let node_ids: Vec<String> = pruned.flow.nodes.iter().map(|n| n.id.clone()).collect();
    let mut flat_edges: Vec<(String, String)> = Vec::new();
    for edge in &pruned.flow.edges {
        match edge {
            FlowEdge::Simple { from, to } => {
                flat_edges.push((from.clone(), to.clone()));
            }
            FlowEdge::Switch { from, cases, .. } => {
                for (_, to) in cases {
                    flat_edges.push((from.clone(), to.clone()));
                }
            }
        }
    }

    let mut visited: HashSet<String> = pruned.steps.iter().map(|s| s.node_id.clone()).collect();
    if let Some(current) = pruned.summary.current_node.as_ref() {
        visited.insert(current.clone());
    }
    if let Some(waiting) = pruned.summary.waiting_on.as_ref() {
        visited.insert(waiting.clone());
    }

    let keep = active_branch_nodes(&pruned.flow.start_at, &node_ids, &flat_edges, &visited);
    if keep.is_empty() {
        return pruned;
    }

    pruned.flow.nodes.retain(|node| keep.contains(&node.id));
    pruned.flow.edges = pruned
        .flow
        .edges
        .into_iter()
        .filter_map(|edge| match edge {
            FlowEdge::Simple { from, to } => {
                if keep.contains(&from) && keep.contains(&to) {
                    Some(FlowEdge::Simple { from, to })
                } else {
                    None
                }
            }
            FlowEdge::Switch { from, on, cases } => {
                if !keep.contains(&from) {
                    return None;
                }
                let kept_cases: Vec<(String, String)> = cases
                    .into_iter()
                    .filter(|(_, to)| keep.contains(to))
                    .collect();
                if kept_cases.is_empty() {
                    None
                } else {
                    Some(FlowEdge::Switch {
                        from,
                        on,
                        cases: kept_cases,
                    })
                }
            }
        })
        .collect();

    pruned
}

#[derive(Clone, Copy)]
pub(super) enum GraphDirection {
    Up,
    Down,
    Left,
    Right,
}

pub(super) fn graph_neighbour<'a>(
    nodes: &'a [(String, Rect)],
    current: Rect,
    direction: GraphDirection,
) -> Option<(&'a str, Rect)> {
    let cx = u32::from(current.x) * 2 + u32::from(current.width);
    let cy = u32::from(current.y) * 2 + u32::from(current.height);
    nodes
        .iter()
        .filter_map(|(id, rect)| {
            let nx = u32::from(rect.x) * 2 + u32::from(rect.width);
            let ny = u32::from(rect.y) * 2 + u32::from(rect.height);
            let (dx, dy) = (nx.abs_diff(cx), ny.abs_diff(cy));
            let same_row = rect.y < current.bottom() && current.y < rect.bottom();
            let (ahead, score) = match direction {
                GraphDirection::Up => (rect.bottom() <= current.y, dy * 2 + dx),
                GraphDirection::Down => (current.bottom() <= rect.y, dy * 2 + dx),
                GraphDirection::Left => (same_row && rect.right() <= current.x, dx + dy * 4),
                GraphDirection::Right => (same_row && current.right() <= rect.x, dx + dy * 4),
            };
            ahead.then_some((score, rect.y, rect.x, id.as_str(), *rect))
        })
        .min_by_key(|(score, y, x, id, _)| (*score, *y, *x, *id))
        .map(|(_, _, _, id, rect)| (id, rect))
}

/// Keep the selected node in view using the closest valid vertical offset.
pub(super) fn graph_scroll(
    total_rows: usize,
    viewport_rows: usize,
    previous: usize,
    selected: Option<Rect>,
) -> usize {
    if viewport_rows == 0 {
        return previous;
    }
    let offset = selected.map_or(previous, |rect| {
        let top = usize::from(rect.y);
        let bottom = usize::from(rect.bottom()).saturating_sub(viewport_rows);
        previous.clamp(top.min(bottom), top.max(bottom))
    });
    offset.min(total_rows.saturating_sub(viewport_rows))
}

/// Build the multi-line banner for a waiting gate in `/acpx`, automatically querying
/// `crate::acpx::step_digest::latest_run_failure(run)` for the preceding failure summary.
pub fn build_waiting_gate_banner(
    run: &Run,
    node: &str,
    question: Option<&str>,
    choices: &[(String, String)],
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }

    let label_style = Style::default().add_modifier(Modifier::BOLD);
    let mut out = Vec::new();
    let mut field = |label: &str, text: &str| {
        let prefix = format!("{label}  ");
        let prefix_width = prefix.width();
        if prefix_width >= width {
            out.push(Line::styled(truncate_str(label, width), label_style));
            out.extend(wrap_text(text, width).into_iter().map(Line::raw));
            return;
        }
        for (index, line) in wrap_text(text, width - prefix_width).into_iter().enumerate() {
            if index == 0 {
                out.push(Line::from(vec![Span::styled(prefix.clone(), label_style), Span::raw(line)]));
            } else {
                out.push(Line::raw(format!("{}{line}", " ".repeat(prefix_width))));
            }
        }
    };

    let status = if node == "?" {
        "This run is paused until you respond.".to_owned()
    } else {
        format!("This run is paused at {node} until you respond.")
    };
    field("Waiting for input", &status);
    if let Some(prompt) = question.map(str::trim).filter(|q| !q.is_empty() && *q != node) {
        field("Request", prompt);
    }
    if !choices.is_empty() {
        let names = choices.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>();
        field("Choices", &names.join(", "));
    }

    if let Some((failed_node, exit_code, summary)) = latest_run_failure(run) {
        let compact_summary = compact_inline_summary(&summary);
        let failure_msg = match (exit_code, compact_summary.is_empty()) {
            (Some(code), false) => {
                format!("✗ Preceding failure in {failed_node} (exit {code}): {compact_summary}")
            }
            (Some(code), true) => {
                format!("✗ Preceding failure in {failed_node} (exit {code})")
            }
            (None, false) => {
                format!("✗ Preceding failure in {failed_node}: {compact_summary}")
            }
            (None, true) => {
                format!("✗ Preceding failure in {failed_node}")
            }
        };

        let err_style = Style::default()
            .fg(theme.accent_error)
            .add_modifier(Modifier::BOLD);
        for segment in wrap_text(&failure_msg, width) {
            out.push(Line::from(Span::styled(segment, err_style)));
        }
    }

    out
}

/// Build a compact structural + trace-link annotation string for `run.steps[step_index]` at `now_ms`.
pub fn format_step_structure_annotation(run: &Run, step_index: usize, now_ms: i64) -> String {
    let Some(step) = run.steps.get(step_index) else {
        return String::new();
    };

    let mut parts: Vec<String> = Vec::new();

    // (f) Named include exit badge
    let flow_node = run.flow.nodes.iter().find(|n| n.id == step.node_id);
    if flow_node.and_then(|n| n.include_transition.as_deref()) == Some("exit") {
        let exit_name = flow_node
            .and_then(|n| n.local_node_id.as_deref())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                parse_scoped_node_id(&step.node_id)
                    .2
                    .filter(|s| !s.is_empty())
            });
        if let Some(exit_name) = exit_name {
            parts.push(format!("exit:{exit_name}"));
        }
    }

    // (a) Loop attempt count badge
    if let Some(badge) = step_attempt_budget(run, step).badge_label()
        && !badge.is_empty()
    {
        parts.push(badge);
    }

    // (d) Time budget / timeout badge
    let time_budget = step_time_budget(run, step, now_ms);
    if time_budget.timeout_ms.is_some() || time_budget.timed_out {
        let badge = time_budget.badge_label();
        if !badge.is_empty() {
            parts.push(badge);
        }
    }

    // Non-zero exit code badge
    if let Some(code) = non_zero_exit_code(step) {
        parts.push(format!("exit {code}"));
    }

    // (b) Validator rejections badge
    if let Some(badge) = extract_step_validations(run, step, &[]).badge_label()
        && !badge.is_empty()
    {
        parts.push(badge);
    }

    // (c) Reviewer / router verdict summary
    if let Some(verdict) = extract_step_verdict(run, step_index) {
        let summary = verdict.summary_line();
        if !summary.is_empty() {
            parts.push(summary);
        }
    }

    // File progress / scope summary
    let file_summary = digest_step_files(run, step, &[]).summary_line();
    if !file_summary.is_empty() {
        parts.push(file_summary);
    }

    // Trace link badge
    if let Some(badge) = step_trace_link(run, step).badge_label()
        && !badge.is_empty()
    {
        parts.push(badge);
    }

    parts.join(" · ")
}

fn compact_inline_summary(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return Vec::new();
    }
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_w = 0usize;

    for word in text.split_whitespace() {
        let word_w = UnicodeWidthStr::width(word);
        if current.is_empty() {
            if word_w <= max_width {
                current.push_str(word);
                current_w = word_w;
            } else {
                push_broken_word(&mut lines, &mut current, &mut current_w, word, max_width);
            }
        } else if current_w.saturating_add(1).saturating_add(word_w) <= max_width {
            current.push(' ');
            current.push_str(word);
            current_w = current_w.saturating_add(1).saturating_add(word_w);
        } else {
            lines.push(std::mem::take(&mut current));
            current_w = 0;
            if word_w <= max_width {
                current.push_str(word);
                current_w = word_w;
            } else {
                push_broken_word(&mut lines, &mut current, &mut current_w, word, max_width);
            }
        }
    }

    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }

    lines
}

fn push_broken_word(
    lines: &mut Vec<String>,
    current: &mut String,
    current_w: &mut usize,
    word: &str,
    max_width: usize,
) {
    for ch in word.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if *current_w > 0 && current_w.saturating_add(cw) > max_width {
            lines.push(std::mem::take(current));
            *current_w = 0;
        }
        current.push(ch);
        *current_w = current_w.saturating_add(cw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Value, json};

    use crate::acpx::bundle::{
        ActionReceipt, Conversation, FlowDef, FlowMount, FlowNode, NodeKind, Outcome, RunStatus,
        RunSummary, SessionRef, Step,
    };

    fn make_node(id: &str, kind: NodeKind) -> FlowNode {
        FlowNode {
            id: id.to_string(),
            kind,
            summary: None,
            is_shell: false,
            timeout_ms: None,
            mount_path: Vec::new(),
            local_node_id: None,
            include_transition: None,
        }
    }

    fn make_step(attempt_id: &str, node_id: &str, kind: NodeKind, outcome: Outcome) -> Step {
        Step {
            attempt_id: attempt_id.to_string(),
            node_id: node_id.to_string(),
            kind,
            outcome,
            started_ms: 1_000,
            finished_ms: 2_000,
            prompt_text: None,
            raw_text: None,
            output: Value::Null,
            error: None,
            agent_name: None,
            action: None,
            conversation: None,
            stdout: None,
            stderr: None,
            output_artifact: None,
        }
    }

    fn make_run(nodes: Vec<FlowNode>, edges: Vec<FlowEdge>, steps: Vec<Step>) -> Run {
        let start_at = nodes.first().map(|n| n.id.clone()).unwrap_or_default();
        Run {
            summary: RunSummary {
                run_id: "run-1".to_string(),
                dir: PathBuf::from("/tmp/run-1"),
                flow_name: "test-flow".to_string(),
                title: "Test Flow".to_string(),
                status: RunStatus::Running,
                started_ms: 1_000,
                updated_ms: 5_000,
                finished_ms: None,
                current_node: None,
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow: FlowDef {
                name: "test-flow".to_string(),
                start_at,
                nodes,
                edges,
                max_steps: Some(100),
                mounts: Vec::<FlowMount>::new(),
            },
            steps,
            events: Vec::new(),
            input: Value::Null,
            sessions: Vec::new(),
        }
    }

    fn line_text(line: &Line<'_>) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn prune_run_for_graph_removes_untaken_switch_branch() {
        let nodes = vec![
            make_node("route_host", NodeKind::Compute),
            make_node("mini", NodeKind::Action),
            make_node("air", NodeKind::Action),
            make_node("finish", NodeKind::Acp),
        ];
        let edges = vec![
            FlowEdge::Switch {
                from: "route_host".to_string(),
                on: "host".to_string(),
                cases: vec![
                    ("mini".to_string(), "mini".to_string()),
                    ("air".to_string(), "air".to_string()),
                ],
            },
            FlowEdge::Simple {
                from: "mini".to_string(),
                to: "finish".to_string(),
            },
            FlowEdge::Simple {
                from: "air".to_string(),
                to: "finish".to_string(),
            },
        ];
        let steps = vec![
            make_step("a1", "route_host", NodeKind::Compute, Outcome::Ok),
            make_step("a2", "mini", NodeKind::Action, Outcome::Ok),
        ];

        let run = make_run(nodes, edges, steps);
        let pruned = prune_run_for_graph(&run);

        let kept_ids: Vec<&str> = pruned.flow.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(kept_ids.contains(&"route_host"));
        assert!(kept_ids.contains(&"mini"));
        assert!(kept_ids.contains(&"finish"));
        assert!(!kept_ids.contains(&"air"));

        let switch_cases: Vec<(&str, &str)> = pruned
            .flow
            .edges
            .iter()
            .filter_map(|e| match e {
                FlowEdge::Switch { from, cases, .. } if from == "route_host" => Some(
                    cases
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(switch_cases, vec![("mini", "mini")]);

        assert!(
            !pruned
                .flow
                .edges
                .iter()
                .any(|e| matches!(e, FlowEdge::Simple { from, .. } if from == "air"))
        );
    }

}
