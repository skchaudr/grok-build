//! Screen for one ACPX flow run: header, status banner, flow graph, and a
//! split below with the foldable stage tree on the left and the reserved
//! detail panel `Rect` on the right.

use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use xai_grok_markdown::{MermaidStyles, RenderedFlowchart, render_flat_flowchart};

use crate::acpx::bundle::{
    self, AgentSettings, NodeKind, NodeState, Outcome, Run, RunStatus, Step, TraceEvent,
    fmt_duration, value_text,
};
use crate::acpx::graph::{Direction, mermaid_source};
use crate::render::line_utils::truncate_str;
use crate::theme::{Theme, md_style};
use crate::views::acpx_modal::detail::{DetailTarget, value_inline_summary};
use crate::views::acpx_modal::modal_view::{
    GraphDirection, ModalZoom, build_waiting_gate_banner, compute_run_body_layout,
    format_step_structure_annotation, graph_neighbour, graph_scroll, prune_run_for_graph,
};
use crate::views::traces_fold::{FoldNode, FoldState, FoldTree};
use crate::views::action_menu::MenuItem;
use crate::views::traces_modal::fmt_age;

/// Outcome of handling a key in the run screen.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    Unchanged,
    Changed,
    Back,
    OpenStep(usize),
    Replay(usize),
    Copy(String),
    ScrollDetail(isize),
    Gate { choice: String, flow_file: String },
}

#[derive(Debug, Clone)]
enum NodePayload {
    StepStage {
        step_idx: usize,
        stage_num: usize,
        state: NodeState,
    },
    LiveStage {
        node_id: String,
        stage_num: usize,
        state: NodeState,
    },
    SkippedHeader,
    SkippedNode {
        node_id: String,
        kind: NodeKind,
    },
    Event {
        owner: StageOwner,
        rel_ms: i64,
        kind: String,
        detail: String,
    },
    Result {
        step_idx: usize,
    },
    GateChoice {
        owner: StageOwner,
        choice_idx: usize,
        label: String,
        flow_file: String,
    },
    GateEmpty {
        owner: StageOwner,
    },
}

#[derive(Debug, Clone)]
enum StageOwner {
    Step(usize),
    Live(String),
}

struct GraphCache {
    width: u16,
    styles: MermaidStyles,
    node_ids: Vec<String>,
    lr_src: String,
    td_src: String,
    lr: Option<GraphArt>,
    td: Option<GraphArt>,
}

struct GraphArt {
    lines: Vec<Line<'static>>,
    width: u16,
    nodes: Vec<(String, Rect)>,
}

impl GraphArt {
    fn from_rendered(rendered: RenderedFlowchart, node_ids: &[String]) -> Self {
        let nodes = node_ids
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                rendered
                    .nodes
                    .get(&format!("n{index}"))
                    .map(|rect| (id.clone(), *rect))
            })
            .collect();
        Self {
            lines: rendered.lines,
            width: rendered.width as u16,
            nodes,
        }
    }

    fn bounds(&self, id: &str) -> Option<Rect> {
        self.nodes
            .iter()
            .find(|(node, _)| node == id)
            .map(|(_, rect)| *rect)
    }
}

#[derive(Debug, Clone)]
struct GateConfirm {
    choice: String,
    flow_file: String,
}

/// Interactive state for the single-run screen.
pub struct RunViewState {
    run: Run,
    node_settings: HashMap<String, AgentSettings>,
    step_settings: HashMap<String, AgentSettings>,
    /// Tool calls per finished attempt id, as shown on its row.
    step_calls: HashMap<String, String>,
    /// The running step and its tool calls so far.
    live_calls: Option<(String, String)>,
    tree: FoldTree<String>,
    payloads: Vec<NodePayload>,
    fold: FoldState<String>,
    seen_finished_attempts: HashSet<String>,
    /// Index into `visible` (the output of `tree.visible(&fold)`).
    selected: usize,
    scroll: usize,
    last_pane_height: usize,
    show_graph: bool,
    show_noise: bool,
    detail_rect: Option<Rect>,
    gate_confirm: Option<GateConfirm>,
    graph_cache: Option<GraphCache>,
    answered: Option<String>,
    zoom: ModalZoom,
    return_to_graph: bool,
    graph_rect: Rect,
    graph_scroll: [usize; 2],
    /// True once the user pressed `v`; until then a narrow run view hides the graph unless the run is waiting.
    graph_user_set: bool,
    /// Width of the last render, 0 before the first one.
    last_width: usize,
}

impl RunViewState {
    pub fn new(run: Run) -> Self {
        let mut st = Self {
            run,
            node_settings: HashMap::new(),
            step_settings: HashMap::new(),
            step_calls: HashMap::new(),
            live_calls: None,
            tree: FoldTree { nodes: Vec::new() },
            payloads: Vec::new(),
            fold: FoldState::new(),
            seen_finished_attempts: HashSet::new(),
            selected: 0,
            scroll: 0,
            last_pane_height: 20,
            show_graph: true,
            show_noise: false,
            detail_rect: None,
            gate_confirm: None,
            graph_cache: None,
            answered: None,
            zoom: ModalZoom::Split,
            return_to_graph: false,
            graph_rect: Rect::default(),
            graph_scroll: [0; 2],
            graph_user_set: false,
            last_width: 0,
        };
        st.rebuild_tree();
        st.select_initial_stage();
        st
    }

    pub fn set_settings(
        &mut self,
        nodes: HashMap<String, AgentSettings>,
        steps: HashMap<String, AgentSettings>,
    ) {
        self.node_settings = nodes;
        self.step_settings = steps;
        self.step_calls = self
            .run
            .steps
            .iter()
            .filter_map(|s| Some((s.attempt_id.clone(), super::detail::step_tool_calls(&self.run, s)?)))
            .collect();
        self.refresh_live_calls();
    }

    /// Count the running step's tool calls again; true when the number shown changes.
    pub fn refresh_live_calls(&mut self) -> bool {
        let calls = self.run.summary.current_node.as_ref().and_then(|node| {
            let handle = self
                .node_settings
                .get(node)
                .and_then(|s| s.handle.as_deref())
                .unwrap_or("main");
            Some((node.clone(), super::detail::live_tool_calls(&self.run, node, handle)?))
        });
        let changed = self.live_calls != calls;
        self.live_calls = calls;
        changed
    }

    pub fn set_answered(&mut self, choice: Option<String>) {
        // A confirm prompt opened before the answer arrived must not stay live.
        if choice.is_some() {
            self.gate_confirm = None;
        }
        let changed = self.answered != choice;
        self.answered = choice;
        if changed {
            // Stage glyphs and the graph are drawn from the answer.
            self.sync();
        }
    }

    pub fn answered(&self) -> Option<&str> {
        self.answered.as_deref()
    }

    /// Whether the graph is drawn: below 100 columns it starts hidden unless the run is waiting.
    fn graph_visible(&self) -> bool {
        self.show_graph
            && (self.graph_user_set
                || self.last_width == 0
                || self.last_width >= 100
                || self.run.summary.status == RunStatus::Waiting)
    }

    pub fn detail_target(&self) -> DetailTarget {
        let vis = self.visible();
        let Some(&node_idx) = vis.get(self.selected) else {
            return DetailTarget::Run;
        };
        let Some(payload) = self.payloads.get(node_idx) else {
            return DetailTarget::Run;
        };
        match payload {
            NodePayload::StepStage { step_idx, .. } | NodePayload::Result { step_idx } => {
                DetailTarget::Step(*step_idx)
            }
            NodePayload::LiveStage { node_id, .. } | NodePayload::SkippedNode { node_id, .. } => {
                DetailTarget::Node(node_id.clone())
            }
            NodePayload::Event { owner, .. }
            | NodePayload::GateChoice { owner, .. }
            | NodePayload::GateEmpty { owner } => match owner {
                StageOwner::Step(idx) => DetailTarget::Step(*idx),
                StageOwner::Live(id) => DetailTarget::Node(id.clone()),
            },
            NodePayload::SkippedHeader => DetailTarget::Run,
        }
    }

    pub fn detail_area(&self) -> Option<Rect> {
        self.detail_rect
    }

    pub fn detail_zoomed(&self) -> bool {
        self.zoom == ModalZoom::Detail
    }

    pub fn graph_zoomed(&self) -> bool {
        self.zoom == ModalZoom::Graph
    }

    pub fn captures_keys(&self) -> bool {
        self.gate_confirm.is_some()
    }

    /// The gate target a 1-9 or Enter press would select (what `handle_key` would put in the confirm step), so
    /// the modal can route a text choice to the reply editor first. None when the key selects nothing.
    pub fn pending_gate_target(&self, key: &KeyEvent) -> Option<String> {
        if key.kind == KeyEventKind::Release
            || self.gate_confirm.is_some()
            || self.answered.is_some()
            || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return None;
        }
        match key.code {
            KeyCode::Char(ch @ '1'..='9') => {
                if self.run.summary.status != RunStatus::Waiting {
                    return None;
                }
                let idx = (ch as usize) - ('1' as usize);
                bundle::gate_choices(&self.run)
                    .get(idx)
                    .map(|(_, flow_file)| flow_file.clone())
            }
            KeyCode::Enter => {
                let vis = self.visible();
                let node_idx = *vis.get(self.selected)?;
                match self.payloads.get(node_idx) {
                    Some(NodePayload::GateChoice { flow_file, .. }) => Some(flow_file.clone()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    pub fn run_mut(&mut self) -> &mut Run {
        &mut self.run
    }

    pub fn sync(&mut self) {
        let vis = self.visible();
        let prev_key = vis
            .get(self.selected)
            .and_then(|&i| self.tree.nodes.get(i))
            .map(|n| n.key.clone());

        let previous_stage = (self.graph_zoomed() || self.return_to_graph)
            .then(|| self.selected_graph_node())
            .flatten();

        // Find the nearest earlier root key as fallback.
        let prev_root_keys: Vec<String> = vis
            .iter()
            .take(self.selected + 1)
            .filter_map(|&i| {
                let n = self.tree.nodes.get(i)?;
                (n.depth == 0).then(|| n.key.clone())
            })
            .collect();

        self.rebuild_tree();
        self.fold.retain(&self.tree);

        let new_vis = self.visible();
        if new_vis.is_empty() {
            self.selected = 0;
            return;
        }

        if let Some(ref key) = prev_key
            && let Some(pos) = new_vis
                .iter()
                .position(|&i| self.tree.nodes.get(i).is_some_and(|n| &n.key == key))
        {
            self.selected = pos;
            return;
        }

        if previous_stage.is_some_and(|id| self.select_graph_node(&id)) {
            return;
        }

        for rkey in prev_root_keys.iter().rev() {
            if let Some(pos) = new_vis
                .iter()
                .position(|&i| self.tree.nodes.get(i).is_some_and(|n| &n.key == rkey))
            {
                self.selected = pos;
                return;
            }
        }

        self.selected = self.selected.min(new_vis.len().saturating_sub(1));
    }

    pub fn selected_step(&self) -> Option<usize> {
        match self.detail_target() {
            DetailTarget::Step(idx) => Some(idx),
            DetailTarget::Run | DetailTarget::Node(_) => None,
        }
    }

    pub fn select_step(&mut self, index: usize) {
        let Some(step) = self.run.steps.get(index) else {
            return;
        };
        let target_key = step.attempt_id.clone();
        let vis = self.visible();
        if let Some(pos) = vis
            .iter()
            .position(|&i| self.tree.nodes.get(i).is_some_and(|n| n.key == target_key))
        {
            self.selected = pos;
        }
    }

    /// The run's actions and settings for the `g` menu.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        let ch = KeyCode::Char;
        if self.graph_zoomed() {
            return vec![
                MenuItem::action("Open this step", KeyCode::Enter),
                MenuItem::action("Live text, full screen", ch('M')),
                MenuItem::action("Replay this step", ch('r')),
                MenuItem::action("Copy this step's output", ch('y')),
                MenuItem::action("Back to the step list", ch('m')),
            ];
        }
        let mut items = vec![
            MenuItem::action("Open this step", KeyCode::Enter),
            MenuItem::action("Live text, full screen", ch('M')),
            MenuItem::action("Graph, full screen", ch('m')),
            MenuItem::toggle("Graph beside the steps", ch('v'), self.graph_visible()),
            MenuItem::toggle("Heartbeat events", ch('n'), self.show_noise),
            MenuItem::action("Go to the current step", ch('c')),
            MenuItem::action("Go to the next failure", ch('!')),
        ];
        if self.run.summary.status == RunStatus::Waiting && self.answered.is_none() {
            items.push(MenuItem::action("Go to the question", KeyCode::F(5)));
        }
        items.extend([
            MenuItem::action("Replay this step", ch('r')),
            MenuItem::action("Copy this step's output", ch('y')),
            MenuItem::action("Fold this step", ch(' ')),
            MenuItem::action("Fold every step", ch('E')),
            MenuItem::action("Top", KeyCode::Home),
            MenuItem::action("Bottom", ch('G')),
        ]);
        items
    }

    pub fn shortcuts(&self) -> Vec<&'static str> {
        if self.graph_zoomed() {
            return vec![
                "↑↓/jk stages",
                "←→ branches",
                "Enter detail",
                "m/Esc split",
                "g menu",
            ];
        }
        let mut out = vec!["Enter step", "r replay"];
        if self.run.summary.status == RunStatus::Waiting
            && self.answered.is_none()
            && !bundle::gate_choices(&self.run).is_empty()
        {
            out.push("1-9 gate");
        }
        out.extend(["Esc back", "g menu"]);
        out
    }

    pub fn scroll(&mut self, delta: isize) -> bool {
        let vis = self.visible();
        if vis.is_empty() || delta == 0 {
            return false;
        }
        let max_idx = vis.len().saturating_sub(1);
        let next = if delta > 0 {
            self.selected.saturating_add(delta as usize).min(max_idx)
        } else {
            self.selected.saturating_sub(delta.unsigned_abs())
        };
        if next != self.selected {
            self.selected = next;
            true
        } else {
            false
        }
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> RunOutcome {
        if key.kind == KeyEventKind::Release {
            return RunOutcome::Unchanged;
        }

        if let Some(confirm) = self.gate_confirm.clone() {
            return match key.code {
                KeyCode::Enter => {
                    self.gate_confirm = None;
                    RunOutcome::Gate {
                        choice: confirm.choice,
                        flow_file: confirm.flow_file,
                    }
                }
                KeyCode::Esc => {
                    self.gate_confirm = None;
                    RunOutcome::Changed
                }
                _ => RunOutcome::Unchanged,
            };
        }

        if self.zoom != ModalZoom::Split && matches!(key.code, KeyCode::Esc) {
            self.zoom = if std::mem::take(&mut self.return_to_graph) {
                ModalZoom::Graph
            } else {
                ModalZoom::Split
            };
            return RunOutcome::Changed;
        }
        if matches!(key.code, KeyCode::Char('m') | KeyCode::Char('z')) {
            self.zoom = self.zoom.toggle_graph();
            self.return_to_graph = false;
            return RunOutcome::Changed;
        }
        if matches!(key.code, KeyCode::Char('M') | KeyCode::Char('Z')) {
            if self.detail_zoomed() && std::mem::take(&mut self.return_to_graph) {
                self.zoom = ModalZoom::Graph;
            } else {
                self.return_to_graph = self.graph_zoomed();
                self.zoom = self.zoom.toggle_detail();
            }
            return RunOutcome::Changed;
        }
        if self.graph_zoomed() && !matches!(key.code, KeyCode::Char('r' | 'y')) {
            return self.handle_graph_key(key);
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => RunOutcome::Back,
            KeyCode::Char('d') if ctrl => {
                let half = (self.last_pane_height / 2).max(1) as isize;
                if self.scroll(half) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('u') if ctrl => {
                let half = (self.last_pane_height / 2).max(1) as isize;
                if self.scroll(-half) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.scroll(1) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.scroll(-1) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::PageDown => {
                let half = (self.last_pane_height / 2).max(1) as isize;
                if self.scroll(half) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::PageUp => {
                let half = (self.last_pane_height / 2).max(1) as isize;
                if self.scroll(-half) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Home | KeyCode::Char('g') => {
                if self.selected != 0 {
                    self.selected = 0;
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::End | KeyCode::Char('G') => {
                let vis = self.visible();
                let last = vis.len().saturating_sub(1);
                if self.selected != last {
                    self.selected = last;
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                let vis = self.visible();
                let Some(&node_idx) = vis.get(self.selected) else {
                    return RunOutcome::Unchanged;
                };
                if let Some(parent_idx) = self.fold.collapse(&self.tree, node_idx) {
                    let new_vis = self.visible();
                    if let Some(pos) = new_vis.iter().position(|&i| i == parent_idx) {
                        self.selected = pos;
                    }
                } else {
                    self.clamp_selected();
                }
                RunOutcome::Changed
            }
            KeyCode::Right | KeyCode::Char('l') => {
                let vis = self.visible();
                let Some(&node_idx) = vis.get(self.selected) else {
                    return RunOutcome::Unchanged;
                };
                self.fold.expand(&self.tree, node_idx);
                RunOutcome::Changed
            }
            KeyCode::Char(' ') => {
                let vis = self.visible();
                let Some(&node_idx) = vis.get(self.selected) else {
                    return RunOutcome::Unchanged;
                };
                self.fold.toggle(&self.tree, node_idx);
                self.clamp_selected();
                RunOutcome::Changed
            }
            KeyCode::Char('E') => {
                let vis = self.visible();
                let cur_node = vis.get(self.selected).copied();
                let cur_root = cur_node.map(|i| self.root_of(i));
                self.fold.toggle_all(&self.tree);
                let new_vis = self.visible();
                if let Some(n) = cur_node
                    && let Some(pos) = new_vis.iter().position(|&i| i == n)
                {
                    self.selected = pos;
                } else if let Some(r) = cur_root
                    && let Some(pos) = new_vis.iter().position(|&i| i == r)
                {
                    self.selected = pos;
                } else {
                    self.clamp_selected();
                }
                RunOutcome::Changed
            }
            KeyCode::Char('n') => {
                self.show_noise = !self.show_noise;
                self.sync();
                RunOutcome::Changed
            }
            KeyCode::Char('v') => {
                self.show_graph = !self.graph_visible();
                self.graph_user_set = true;
                RunOutcome::Changed
            }
            KeyCode::Char('!') => {
                if self.jump_next_failed() {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('c') => {
                if self.jump_current_or_waiting() {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('[') => {
                if self.jump_stage(-1) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char(']') => {
                if self.jump_stage(1) {
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('J') => RunOutcome::ScrollDetail(3),
            KeyCode::Char('K') => RunOutcome::ScrollDetail(-3),
            KeyCode::Char('D') => RunOutcome::ScrollDetail(15),
            KeyCode::Char('U') => RunOutcome::ScrollDetail(-15),
            KeyCode::F(5) => {
                let vis = self.visible();
                if let Some(pos) = vis.iter().position(|&i| {
                    matches!(
                        self.payloads.get(i),
                        Some(NodePayload::GateChoice { .. } | NodePayload::GateEmpty { .. })
                    )
                }) {
                    self.selected = pos;
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char(ch @ '1'..='9') => {
                if self.run.summary.status != RunStatus::Waiting || self.answered.is_some() {
                    return RunOutcome::Unchanged;
                }
                let idx = (ch as usize) - ('1' as usize);
                let choices = bundle::gate_choices(&self.run);
                if let Some((label, flow_file)) = choices.get(idx) {
                    self.gate_confirm = Some(GateConfirm {
                        choice: label.clone(),
                        flow_file: flow_file.clone(),
                    });
                    RunOutcome::Changed
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Enter => {
                let vis = self.visible();
                let Some(&node_idx) = vis.get(self.selected) else {
                    return RunOutcome::Unchanged;
                };
                if let Some(NodePayload::GateChoice {
                    label, flow_file, ..
                }) = self.payloads.get(node_idx)
                {
                    if self.answered.is_some() {
                        return RunOutcome::Unchanged;
                    }
                    self.gate_confirm = Some(GateConfirm {
                        choice: label.clone(),
                        flow_file: flow_file.clone(),
                    });
                    return RunOutcome::Changed;
                }
                if let Some(step_idx) = self.selected_step() {
                    RunOutcome::OpenStep(step_idx)
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('r') => {
                if let Some(step_idx) = self.selected_step()
                    && let Some(step) = self.run.steps.get(step_idx)
                    && step.conversation.is_some()
                {
                    RunOutcome::Replay(step_idx)
                } else {
                    RunOutcome::Unchanged
                }
            }
            KeyCode::Char('y') => {
                if let Some(step_idx) = self.selected_step()
                    && let Some(step) = self.run.steps.get(step_idx)
                {
                    RunOutcome::Copy(value_text(&step.output))
                } else {
                    RunOutcome::Unchanged
                }
            }
            _ => RunOutcome::Unchanged,
        }
    }

    fn selected_graph_node(&self) -> Option<String> {
        match self.detail_target() {
            DetailTarget::Step(index) => self.run.steps.get(index).map(|step| step.node_id.clone()),
            DetailTarget::Node(id) => Some(id),
            DetailTarget::Run => None,
        }
    }

    fn select_graph_node(&mut self, id: &str) -> bool {
        // Later attempts and the live stage take precedence over earlier attempts.
        let Some(index) = self.payloads.iter().rposition(|payload| match payload {
            NodePayload::StepStage { step_idx, .. } => self
                .run
                .steps
                .get(*step_idx)
                .is_some_and(|step| step.node_id == id),
            NodePayload::LiveStage { node_id, .. } | NodePayload::SkippedNode { node_id, .. } => {
                node_id == id
            }
            _ => false,
        }) else {
            return false;
        };
        if let Some(parent) = self.tree.nodes.get(index).and_then(|node| node.parent) {
            self.fold.expand(&self.tree, parent);
        }
        let Some(pos) = self.visible().iter().position(|&node| node == index) else {
            return false;
        };
        self.selected = pos;
        true
    }

    fn move_graph(&mut self, direction: GraphDirection, page: bool) -> bool {
        let Some(graph) = self.graph_art() else {
            return false;
        };
        let Some(from) = self.selected_graph_node().and_then(|id| graph.bounds(&id)) else {
            return false;
        };
        let Some((mut id, mut rect)) = graph_neighbour(&graph.nodes, from, direction) else {
            return false;
        };
        if page {
            let rows = self.graph_rect.height.saturating_sub(1);
            while rect.y.abs_diff(from.y) < rows {
                let Some((next_id, next_rect)) = graph_neighbour(&graph.nodes, rect, direction)
                else {
                    break;
                };
                (id, rect) = (next_id, next_rect);
            }
        }
        let target = id.to_owned();
        self.select_graph_node(&target)
    }

    pub fn graph_wheel(&mut self, x: u16, y: u16, delta: isize) -> Option<bool> {
        let over_graph = x >= self.graph_rect.x
            && x < self.graph_rect.right()
            && y >= self.graph_rect.y
            && y < self.graph_rect.bottom();
        if !self.graph_zoomed() && !over_graph {
            return None;
        }
        let direction = if delta > 0 {
            GraphDirection::Down
        } else {
            GraphDirection::Up
        };
        Some(over_graph && !self.captures_keys() && self.move_graph(direction, false))
    }

    fn handle_graph_key(&mut self, key: &KeyEvent) -> RunOutcome {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT)
        {
            return RunOutcome::Unchanged;
        }
        let direction = match key.code {
            KeyCode::Up | KeyCode::Char('k') | KeyCode::PageUp => GraphDirection::Up,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::PageDown => GraphDirection::Down,
            KeyCode::Left | KeyCode::Char('h') => GraphDirection::Left,
            KeyCode::Right | KeyCode::Char('l') => GraphDirection::Right,
            KeyCode::Enter => {
                return match self.detail_target() {
                    DetailTarget::Step(index) => RunOutcome::OpenStep(index),
                    DetailTarget::Node(_) => {
                        self.return_to_graph = true;
                        self.zoom = ModalZoom::Detail;
                        RunOutcome::Changed
                    }
                    DetailTarget::Run => RunOutcome::Unchanged,
                };
            }
            _ => return RunOutcome::Unchanged,
        };
        if self.move_graph(
            direction,
            matches!(key.code, KeyCode::PageUp | KeyCode::PageDown),
        ) {
            RunOutcome::Changed
        } else {
            RunOutcome::Unchanged
        }
    }

    #[cfg(test)]
    fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let facts = self.header_facts(now_ms);
        self.render_body(buf, area, theme, now_ms, Some(&facts));
    }

    pub(super) fn render_body(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        theme: &Theme,
        now_ms: i64,
        overflow_facts: Option<&str>,
    ) {
        self.detail_rect = None;
        self.graph_rect = Rect::default();
        if area.width == 0 || area.height == 0 {
            return;
        }

        let mut y = area.y;
        let max_y = area.y.saturating_add(area.height);

        let width = area.width as usize;
        self.last_width = width;
        let banner = self.build_banner(width, theme, now_ms);
        // Under 100 columns the facts line shrinks to status · visited · elapsed on one row.
        let narrow_facts = overflow_facts.map(|facts| {
            if width < 100 {
                let mut kept: Vec<&str> = Vec::new();
                for part in facts.split(" · ") {
                    kept.push(part);
                    if part.starts_with("Elapsed") {
                        break;
                    }
                }
                truncate_str(&kept.join(" · "), width)
            } else {
                facts.to_string()
            }
        });
        let facts = narrow_facts.into_iter().flat_map(|facts| {
            wrap_banner(&facts, width)
                .into_iter()
                .map(|line| Line::styled(line, Style::default().fg(theme.gray)))
        });
        let max_header = (max_y.saturating_sub(y) as usize).saturating_sub(1);
        for line in facts.chain(banner).take(max_header) {
            buf.set_line(area.x, y, &line, area.width);
            y = y.saturating_add(1);
        }

        let show_graph = self.graph_visible();
        let want_graph = self.graph_zoomed() || (show_graph && self.zoom != ModalZoom::Detail);
        let graph_lines = if want_graph {
            self.prepare_graph(area.width);
            self.graph_art()
                .map_or(usize::from(!self.run.flow.nodes.is_empty()), |graph| {
                    graph.lines.len()
                })
        } else {
            0
        };
        let layout = compute_run_body_layout(area, y, graph_lines, show_graph, self.zoom);

        if layout.graph_rows > 0 {
            let rect = Rect::new(area.x, y, area.width, layout.graph_rows as u16);
            self.render_graph(buf, rect, theme);
        }

        if layout.show_separator {
            let sep_y = y.saturating_add(layout.graph_rows as u16);
            if sep_y < max_y {
                let rule: String = "─".repeat(area.width as usize);
                buf.set_stringn(
                    area.x,
                    sep_y,
                    &rule,
                    area.width as usize,
                    Style::default().fg(theme.gray_dim),
                );
            }
        }

        if let Some(sep_x) = layout.vertical_sep_x {
            let top = layout
                .stages_rect
                .or(layout.detail_rect)
                .map(|r| r.y)
                .unwrap_or(y);
            let sep_style = Style::default().fg(theme.gray_dim);
            for row_y in top..max_y {
                buf.set_stringn(sep_x, row_y, "│", 1, sep_style);
            }
        }

        self.detail_rect = layout.detail_rect;
        if let Some(stages) = layout.stages_rect {
            self.render_stages_pane(buf, stages, theme, now_ms);
            if self.gate_confirm.is_some() {
                self.render_gate_confirm(buf, stages, theme);
            }
        } else if self.gate_confirm.is_some() {
            if let Some(detail) = layout.detail_rect {
                self.render_gate_confirm(buf, detail, theme);
            }
        }
    }

    // ---- Internal tree construction ----

    fn is_live_step(step: &Step) -> bool {
        step.finished_ms <= 0 || step.finished_ms < step.started_ms
    }

    fn rebuild_tree(&mut self) {
        let mut nodes = Vec::new();
        let mut payloads = Vec::new();
        let mut newly_finished_roots = Vec::new();

        let is_waiting = self.run.summary.status == RunStatus::Waiting;
        let is_running = self.run.summary.status == RunStatus::Running;
        let waiting_node = self.run.summary.waiting_on.as_deref();
        let current_node = self.run.summary.current_node.as_deref();

        // Find if the waiting node already has a step in `run.steps` (pick the last one).
        let waiting_step_idx: Option<usize> = if is_waiting {
            waiting_node.and_then(|wn| self.run.steps.iter().rposition(|s| s.node_id == wn))
        } else {
            None
        };

        // Distinguish a live recorded step from earlier finished loop attempts by tail position
        // and unfinished timestamps.
        let running_step_idx: Option<usize> = if is_running {
            current_node.and_then(|cn| {
                let last_idx = self.run.steps.len().checked_sub(1)?;
                let last = &self.run.steps[last_idx];
                (last.node_id == cn && Self::is_live_step(last)).then_some(last_idx)
            })
        } else {
            None
        };

        // Determine if we need a live/<node> root:
        // - Running node that has no live step record at the tail of `run.steps`
        // - Waiting node that has no step record in `run.steps`
        let live_root_node: Option<(String, NodeState)> = if is_waiting {
            if waiting_step_idx.is_none() {
                waiting_node.map(|wn| (wn.to_string(), self.run.node_state(wn)))
            } else {
                None
            }
        } else if is_running {
            if running_step_idx.is_none() {
                current_node.map(|cn| (cn.to_string(), self.run.node_state(cn)))
            } else {
                None
            }
        } else {
            None
        };

        let mut stage_num = 0usize;

        // a. One root per step in `run.steps` order
        for (step_idx, step) in self.run.steps.iter().enumerate() {
            stage_num += 1;
            let is_waiting_stage = waiting_step_idx == Some(step_idx);
            let is_running_stage = running_step_idx == Some(step_idx);
            let state = if is_waiting_stage && self.answered.is_none() {
                NodeState::Waiting
            } else if is_waiting_stage {
                NodeState::Done(Outcome::Ok)
            } else if is_running_stage {
                NodeState::Running
            } else {
                NodeState::Done(step.outcome)
            };

            let root_idx = nodes.len();
            nodes.push(FoldNode {
                key: step.attempt_id.clone(),
                parent: None,
                depth: 0,
            });
            payloads.push(NodePayload::StepStage {
                step_idx,
                stage_num,
                state,
            });

            if !is_waiting_stage
                && !is_running_stage
                && self.seen_finished_attempts.insert(step.attempt_id.clone())
            {
                newly_finished_roots.push(root_idx);
            }

            // Trace event children
            let evs = self.run.step_events(&step.attempt_id);
            let start_ms = if step.started_ms > 0 {
                step.started_ms
            } else {
                evs.first().map_or(0, |e| e.at_ms)
            };
            for ev in evs {
                if !self.show_noise && matches!(ev.kind.as_str(), "node_heartbeat" | "artifact_written") {
                    continue;
                }
                let rel_ms = (ev.at_ms - start_ms).max(0);
                nodes.push(FoldNode {
                    key: format!("{}/{}", step.attempt_id, ev.seq),
                    parent: Some(root_idx),
                    depth: 1,
                });
                payloads.push(NodePayload::Event {
                    owner: StageOwner::Step(step_idx),
                    rel_ms,
                    kind: ev.kind.clone(),
                    detail: ev.detail.clone(),
                });
            }

            // Result row
            nodes.push(FoldNode {
                key: format!("{}/result", step.attempt_id),
                parent: Some(root_idx),
                depth: 1,
            });
            payloads.push(NodePayload::Result { step_idx });

            // Gate children if this step is the waiting stage
            if is_waiting_stage {
                Self::push_gate_children(
                    &self.run,
                    root_idx,
                    StageOwner::Step(step_idx),
                    &mut nodes,
                    &mut payloads,
                );
            }
        }

        // b. Live root (Running with no live step record, or Waiting with no step record)
        if let Some((live_node_id, state)) = live_root_node {
            stage_num += 1;
            let root_idx = nodes.len();
            nodes.push(FoldNode {
                key: format!("live/{live_node_id}"),
                parent: None,
                depth: 0,
            });
            payloads.push(NodePayload::LiveStage {
                node_id: live_node_id.clone(),
                stage_num,
                state: if state == NodeState::Waiting && self.answered.is_some() {
                    NodeState::Done(Outcome::Ok)
                } else {
                    state
                },
            });

            let step_attempts: HashSet<&str> = self
                .run
                .steps
                .iter()
                .map(|s| s.attempt_id.as_str())
                .collect();
            let live_evs: Vec<&TraceEvent> = self
                .run
                .events
                .iter()
                .filter(|ev| {
                    ev.node_id.as_deref() == Some(live_node_id.as_str())
                        && ev
                            .attempt_id
                            .as_deref()
                            .is_none_or(|a| !step_attempts.contains(a))
                })
                .collect();
            let start_ms = live_evs
                .iter()
                .find(|e| e.kind == "node_started")
                .or_else(|| live_evs.first())
                .map_or(self.run.summary.started_ms, |e| e.at_ms);

            for ev in live_evs {
                if !self.show_noise && matches!(ev.kind.as_str(), "node_heartbeat" | "artifact_written") {
                    continue;
                }
                let rel_ms = (ev.at_ms - start_ms).max(0);
                nodes.push(FoldNode {
                    key: format!("live/{live_node_id}/{}", ev.seq),
                    parent: Some(root_idx),
                    depth: 1,
                });
                payloads.push(NodePayload::Event {
                    owner: StageOwner::Live(live_node_id.clone()),
                    rel_ms,
                    kind: ev.kind.clone(),
                    detail: ev.detail.clone(),
                });
            }

            if state == NodeState::Waiting {
                Self::push_gate_children(
                    &self.run,
                    root_idx,
                    StageOwner::Live(live_node_id),
                    &mut nodes,
                    &mut payloads,
                );
            }
        }

        // c. Skipped / NotRun flow nodes (pruned to active branches)
        let pruned_run = prune_run_for_graph(&self.run);
        let skipped: Vec<(String, NodeKind)> = pruned_run
            .flow
            .nodes
            .into_iter()
            .filter(|n| self.run.node_state(&n.id) == NodeState::NotRun)
            .map(|n| (n.id, n.kind))
            .collect();
        if !skipped.is_empty() {
            let root_idx = nodes.len();
            nodes.push(FoldNode {
                key: "skipped".to_string(),
                parent: None,
                depth: 0,
            });
            payloads.push(NodePayload::SkippedHeader);
            for (nid, kind) in skipped {
                nodes.push(FoldNode {
                    key: format!("skip/{nid}"),
                    parent: Some(root_idx),
                    depth: 1,
                });
                payloads.push(NodePayload::SkippedNode { node_id: nid, kind });
            }
        }

        self.tree = FoldTree { nodes };
        self.payloads = payloads;
        for root_idx in newly_finished_roots {
            self.fold.collapse(&self.tree, root_idx);
        }
    }

    fn push_gate_children(
        run: &Run,
        root_idx: usize,
        owner: StageOwner,
        nodes: &mut Vec<FoldNode<String>>,
        payloads: &mut Vec<NodePayload>,
    ) {
        let choices = bundle::gate_choices(run);
        if choices.is_empty() {
            nodes.push(FoldNode {
                key: "gate/empty".to_string(),
                parent: Some(root_idx),
                depth: 1,
            });
            payloads.push(NodePayload::GateEmpty { owner });
        } else {
            for (idx, (label, flow_file)) in choices.into_iter().enumerate() {
                let choice_idx = idx + 1;
                nodes.push(FoldNode {
                    key: format!("gate/{choice_idx}"),
                    parent: Some(root_idx),
                    depth: 1,
                });
                payloads.push(NodePayload::GateChoice {
                    owner: owner.clone(),
                    choice_idx,
                    label,
                    flow_file,
                });
            }
        }
    }

    fn visible(&self) -> Vec<usize> {
        self.tree.visible(&self.fold)
    }

    fn clamp_selected(&mut self) {
        let vis = self.visible();
        if vis.is_empty() {
            self.selected = 0;
        } else if self.selected >= vis.len() {
            self.selected = vis.len() - 1;
        }
    }

    fn root_of(&self, mut idx: usize) -> usize {
        while let Some(node) = self.tree.nodes.get(idx) {
            if let Some(p) = node.parent {
                idx = p;
            } else {
                break;
            }
        }
        idx
    }

    fn select_initial_stage(&mut self) {
        if self.jump_current_or_waiting() {
            return;
        }
        // Fallback: last stage that ran (a + b roots)
        let vis = self.visible();
        if let Some(pos) = vis.iter().rposition(|&i| {
            matches!(
                self.payloads.get(i),
                Some(NodePayload::StepStage { .. } | NodePayload::LiveStage { .. })
            )
        }) {
            self.selected = pos;
        } else {
            self.selected = 0;
        }
    }

    fn jump_current_or_waiting(&mut self) -> bool {
        let vis = self.visible();
        // Waiting stage first
        if self.run.summary.status == RunStatus::Waiting {
            if let Some(pos) = vis.iter().rposition(|&i| {
                matches!(
                    self.payloads.get(i),
                    Some(
                        NodePayload::StepStage {
                            state: NodeState::Waiting,
                            ..
                        } | NodePayload::LiveStage {
                            state: NodeState::Waiting,
                            ..
                        }
                    )
                )
            }) {
                self.selected = pos;
                return true;
            }
        }
        // Running stage
        if let Some(pos) = vis.iter().rposition(|&i| {
            matches!(
                self.payloads.get(i),
                Some(
                    NodePayload::StepStage {
                        state: NodeState::Running,
                        ..
                    } | NodePayload::LiveStage {
                        state: NodeState::Running,
                        ..
                    }
                )
            )
        }) {
            self.selected = pos;
            return true;
        }
        // Otherwise match current_node or waiting_on against the last matching stage root
        let target_node = self
            .run
            .summary
            .waiting_on
            .as_deref()
            .or(self.run.summary.current_node.as_deref());
        if let Some(tn) = target_node
            && let Some(pos) = vis.iter().rposition(|&i| match self.payloads.get(i) {
                Some(NodePayload::StepStage { step_idx, .. }) => self
                    .run
                    .steps
                    .get(*step_idx)
                    .is_some_and(|s| s.node_id == tn),
                Some(NodePayload::LiveStage { node_id, .. }) => node_id == tn,
                _ => false,
            })
        {
            self.selected = pos;
            return true;
        }
        // Else last stage that ran
        if let Some(pos) = vis.iter().rposition(|&i| {
            matches!(
                self.payloads.get(i),
                Some(NodePayload::StepStage { .. } | NodePayload::LiveStage { .. })
            )
        }) {
            self.selected = pos;
            return true;
        }
        false
    }

    fn jump_next_failed(&mut self) -> bool {
        let vis = self.visible();
        let failed_positions: Vec<usize> = vis
            .iter()
            .enumerate()
            .filter_map(|(pos, &i)| match self.payloads.get(i) {
                Some(NodePayload::StepStage { step_idx, .. }) => {
                    let s = self.run.steps.get(*step_idx)?;
                    matches!(
                        s.outcome,
                        Outcome::Failed | Outcome::TimedOut | Outcome::Cancelled
                    )
                    .then_some(pos)
                }
                _ => None,
            })
            .collect();
        if failed_positions.is_empty() {
            return false;
        }
        let next = failed_positions
            .iter()
            .copied()
            .find(|&p| p > self.selected)
            .unwrap_or(failed_positions[0]);
        self.selected = next;
        true
    }

    fn jump_stage(&mut self, dir: isize) -> bool {
        let vis = self.visible();
        let stage_positions: Vec<usize> = vis
            .iter()
            .enumerate()
            .filter_map(|(pos, &i)| {
                matches!(
                    self.payloads.get(i),
                    Some(
                        NodePayload::StepStage { .. }
                            | NodePayload::LiveStage { .. }
                            | NodePayload::SkippedHeader
                    )
                )
                .then_some(pos)
            })
            .collect();
        if stage_positions.is_empty() {
            return false;
        }
        let target = if dir > 0 {
            stage_positions.iter().copied().find(|&p| p > self.selected)
        } else {
            stage_positions
                .iter()
                .rev()
                .copied()
                .find(|&p| p < self.selected)
        };
        if let Some(pos) = target
            && pos != self.selected
        {
            self.selected = pos;
            true
        } else {
            false
        }
    }

    // ---- Rendering helpers ----

    pub(super) fn header_facts(&self, now_ms: i64) -> String {
        let summary = &self.run.summary;
        let (visited, total) = self.run.progress();
        let mut facts = vec![
            format!("Steps visited {visited}/{total}"),
            format!("Elapsed {}", fmt_duration(self.run.duration_ms(now_ms))),
        ];
        if matches!(summary.status, RunStatus::Completed | RunStatus::Unknown) {
            facts.insert(0, summary.status.label().to_string());
        }
        if !summary.status.is_live() {
            let (label, at) = summary
                .finished_ms
                .map_or(("Updated", summary.updated_ms), |finished| ("Finished", finished));
            if at > 0 && now_ms >= at {
                let age = fmt_age(now_ms - at);
                facts.push(if age == "now" {
                    format!("{label} just now")
                } else {
                    format!("{label} {age} ago")
                });
            }
        }
        if let Some(badge) = self.zoom.header_badge() {
            facts.push(badge.to_string());
        }
        facts.join(" · ")
    }

    fn build_banner(&self, width: usize, theme: &Theme, now_ms: i64) -> Vec<Line<'static>> {
        let sum = &self.run.summary;
        let (text, style) = if bundle::is_stalled(sum, now_ms) {
            let node = sum.current_node.as_deref().unwrap_or("?");
            (
                format!("⊘ stalled at {node}: the acpx process is gone"),
                Style::default().fg(theme.gray).add_modifier(Modifier::BOLD),
            )
        } else {
            match sum.status {
                RunStatus::Waiting => {
                    let node = sum
                        .waiting_on
                        .as_deref()
                        .or(sum.current_node.as_deref())
                        .unwrap_or("?");
                    if let Some(ref choice) = self.answered {
                        let msg = if choice.is_empty() {
                            format!("✓ answered at {node}")
                        } else {
                            format!("✓ answered at {node}: {choice}")
                        };
                        (msg, Style::default().fg(theme.gray))
                    } else {
                        let question = sum.status_detail.as_deref().filter(|q| !q.is_empty() && *q != node);
                        let choices = bundle::gate_choices(&self.run);
                        return build_waiting_gate_banner(
                            &self.run,
                            node,
                            question,
                            &choices,
                            width,
                            theme,
                        );
                    }
                }
                RunStatus::Failed | RunStatus::TimedOut => {
                    let err = sum
                        .error
                        .as_deref()
                        .or(sum.status_detail.as_deref())
                        .unwrap_or(sum.status.label());
                    (
                        format!("✗ {err}"),
                        Style::default()
                            .fg(theme.accent_error)
                            .add_modifier(Modifier::BOLD),
                    )
                }
                RunStatus::Running => {
                    let node = sum.current_node.as_deref().unwrap_or("?");
                    let msg = match sum.status_detail.as_deref() {
                        Some(d) if !d.is_empty() => format!("● {node} · {d}"),
                        _ => format!("● {node}"),
                    };
                    (
                        msg,
                        Style::default()
                            .fg(theme.accent_running)
                            .add_modifier(Modifier::BOLD),
                    )
                }
                RunStatus::Completed | RunStatus::Unknown => return Vec::new(),
            }
        };

        wrap_banner(&text, width)
            .into_iter()
            .map(|line| Line::from(Span::styled(line, style)))
            .collect()
    }

    fn prepare_graph(&mut self, width: u16) {
        let run = prune_run_for_graph(&self.run);
        let lr_src = mermaid_source(&run, Direction::LeftRight, self.answered.is_some());
        let td_src = mermaid_source(&run, Direction::TopDown, self.answered.is_some());
        let node_ids: Vec<_> = run.flow.nodes.iter().map(|node| node.id.clone()).collect();
        let styles = MermaidStyles::from(&md_style::style());

        if self.graph_cache.as_ref().is_some_and(|cache| {
            cache.width == width
                && cache.styles == styles
                && cache.node_ids == node_ids
                && cache.lr_src == lr_src
                && cache.td_src == td_src
        }) {
            return;
        }

        let to_art = |src: &str| {
            render_flat_flowchart(src, &styles, usize::from(width))
                .map(|rendered| GraphArt::from_rendered(rendered, &node_ids))
        };
        let (lr, td) = (to_art(&lr_src), to_art(&td_src));
        self.graph_cache = Some(GraphCache {
            width,
            styles,
            node_ids,
            lr_src,
            td_src,
            lr,
            td,
        });
    }

    fn graph_art(&self) -> Option<&GraphArt> {
        let cache = self.graph_cache.as_ref()?;
        if self.graph_zoomed() {
            // In zoom, give the workflow a vertical reading order when it fits.
            cache.td.as_ref().or(cache.lr.as_ref())
        } else {
            cache.lr.as_ref().or(cache.td.as_ref())
        }
    }

    fn render_graph(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let Some(graph) = self.graph_art() else {
            if !self.run.flow.nodes.is_empty() {
                buf.set_stringn(
                    area.x,
                    area.y,
                    "Graph exceeds the width or renderer limits",
                    usize::from(area.width),
                    Style::default().fg(theme.gray_dim),
                );
            }
            return;
        };

        if self.graph_zoomed()
            && self
                .selected_graph_node()
                .and_then(|id| graph.bounds(&id))
                .is_none()
        {
            // If the list is on a group header, make a stage the shared selection.
            let first = graph
                .nodes
                .iter()
                .min_by_key(|(id, rect)| (id != &self.run.flow.start_at, rect.y, rect.x))
                .map(|(id, _)| id.clone());
            if let Some(id) = first {
                self.select_graph_node(&id);
            }
        }

        let zoom = self.graph_zoomed();
        let scroll_slot = usize::from(zoom);
        let Some(graph) = self.graph_art() else {
            return;
        };
        let selected = self.selected_graph_node().and_then(|id| graph.bounds(&id));
        let total = graph.lines.len();
        let clipped = total > usize::from(area.height);
        let content_rows = usize::from(area.height).saturating_sub(usize::from(clipped));
        let scroll = graph_scroll(
            total,
            content_rows,
            self.graph_scroll[scroll_slot],
            selected,
        );
        let x = if zoom {
            area.x + area.width.saturating_sub(graph.width) / 2
        } else {
            area.x
        };
        let y = if zoom && !clipped {
            area.y + (content_rows.saturating_sub(total) / 2) as u16
        } else {
            area.y
        };
        let drawn_rows = total.saturating_sub(scroll).min(content_rows) as u16;
        for (row, line) in graph
            .lines
            .iter()
            .skip(scroll)
            .take(content_rows)
            .enumerate()
        {
            buf.set_line(x, y + row as u16, line, graph.width);
        }
        if let Some(rect) = selected {
            let top = i32::from(y) + i32::from(rect.y) - scroll as i32;
            let bottom = top + i32::from(rect.height) - 1;
            let border = Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD);
            for row in top.max(i32::from(y))..=bottom.min(i32::from(y) + i32::from(drawn_rows) - 1)
            {
                let row = row as u16;
                if i32::from(row) == top || i32::from(row) == bottom {
                    buf.set_style(Rect::new(x + rect.x, row, rect.width, 1), border);
                } else {
                    buf.set_style(Rect::new(x + rect.x, row, 1, 1), border);
                    buf.set_style(Rect::new(x + rect.right() - 1, row, 1, 1), border);
                }
            }
        }
        if clipped {
            let hint = if content_rows == 0 {
                format!("Graph has {total} rows")
            } else if zoom {
                format!(
                    "↑↓ rows {}–{} of {total}",
                    scroll + 1,
                    (scroll + content_rows).min(total)
                )
            } else {
                "m/z maximizes graph".to_string()
            };
            buf.set_stringn(
                area.x,
                area.bottom() - 1,
                hint,
                usize::from(area.width),
                Style::default().fg(theme.gray_dim),
            );
        }
        self.graph_rect = Rect::new(x, y, graph.width, drawn_rows);
        self.graph_scroll[scroll_slot] = scroll;
    }

    fn render_stages_pane(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        theme: &Theme,
        now_ms: i64,
    ) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        let h = area.height as usize;
        let w = area.width as usize;
        self.last_pane_height = h;

        let vis = self.visible();
        if vis.is_empty() {
            let msg = truncate_str("no stages recorded", w);
            let msg_w = UnicodeWidthStr::width(msg.as_str()) as u16;
            let x = area.x + area.width.saturating_sub(msg_w) / 2;
            let y = area.y + area.height / 2;
            buf.set_stringn(x, y, &msg, w, Style::default().fg(theme.gray_dim));
            return;
        }

        self.clamp_selected();

        // Count root stage transitions to see if blank separator rows fit when pane is taller than content.
        let num_roots = vis
            .iter()
            .filter(|&&i| self.tree.nodes.get(i).is_some_and(|n| n.depth == 0))
            .count();
        let blank_gaps = num_roots.saturating_sub(1);
        let use_blank_separators = vis.len() + blank_gaps <= h;

        if use_blank_separators {
            self.scroll = 0;
        } else {
            if self.selected < self.scroll {
                self.scroll = self.selected;
            } else if self.selected >= self.scroll + h {
                self.scroll = self.selected + 1 - h;
            }
            let max_scroll = vis.len().saturating_sub(h);
            if self.scroll > max_scroll {
                self.scroll = max_scroll;
            }
        }

        let mut row_y = area.y;
        let max_y = area.y.saturating_add(area.height);

        for (vis_pos, &node_idx) in vis.iter().enumerate().skip(self.scroll) {
            if row_y >= max_y {
                break;
            }
            let is_root = self
                .tree
                .nodes
                .get(node_idx)
                .is_some_and(|n| n.depth == 0);
            if use_blank_separators && is_root && vis_pos > 0 {
                row_y = row_y.saturating_add(1);
                if row_y >= max_y {
                    break;
                }
            }

            let is_selected = vis_pos == self.selected;
            let is_last_child = !is_root && self.is_last_visible_child(&vis, vis_pos, node_idx);

            let row_rect = Rect::new(area.x, row_y, area.width, 1);
            if is_selected {
                buf.set_style(row_rect, Style::default().bg(theme.bg_highlight));
            }

            let line = self.render_tree_row(
                node_idx,
                is_selected,
                is_last_child,
                w,
                theme,
                now_ms,
            );
            buf.set_line(area.x, row_y, &line, area.width);
            row_y = row_y.saturating_add(1);
        }

        // Right-aligned position counter when rows overflow
        if vis.len() > h {
            let counter = format!(" {}/{} ", self.selected + 1, vis.len());
            let cw = UnicodeWidthStr::width(counter.as_str()) as u16;
            if cw <= area.width {
                let cx = area.x + area.width - cw;
                buf.set_stringn(
                    cx,
                    area.y,
                    &counter,
                    cw as usize,
                    Style::default().fg(theme.gray_dim),
                );
            }
        }
    }

    fn is_last_visible_child(&self, vis: &[usize], vis_pos: usize, node_idx: usize) -> bool {
        let Some(parent) = self.tree.nodes.get(node_idx).and_then(|n| n.parent) else {
            return false;
        };
        match vis.get(vis_pos + 1) {
            Some(&next_idx) => self
                .tree
                .nodes
                .get(next_idx)
                .is_none_or(|n| n.parent != Some(parent)),
            None => true,
        }
    }

    fn render_tree_row(
        &self,
        node_idx: usize,
        selected: bool,
        is_last_child: bool,
        width: usize,
        theme: &Theme,
        now_ms: i64,
    ) -> Line<'static> {
        let Some(node) = self.tree.nodes.get(node_idx) else {
            return Line::default();
        };
        let Some(payload) = self.payloads.get(node_idx) else {
            return Line::default();
        };

        let bg = selected.then_some(theme.bg_highlight);
        let style_with = |fg: Color, bold: bool| {
            let mut s = Style::default().fg(fg);
            if let Some(b) = bg {
                s = s.bg(b);
            }
            if bold || selected {
                s = s.add_modifier(Modifier::BOLD);
            }
            s
        };

        match payload {
            NodePayload::StepStage {
                step_idx,
                stage_num,
                state,
            } => {
                let Some(step) = self.run.steps.get(*step_idx) else {
                    return Line::default();
                };
                let arrow = self.fold_arrow(node_idx, &node.key);
                let mut label = self.stage_agent_or_kind_label(Some(step), &step.node_id, step.kind);
                if let Some(calls) = self.step_calls.get(&step.attempt_id) {
                    label = format!("{label} · {calls}");
                }
                // Badges live in the detail pane; a row shows them only when selected or failed.
                let annotation = if selected || node_state_color(*state, theme) == theme.accent_error {
                    format_step_structure_annotation(&self.run, *step_idx, now_ms)
                } else {
                    String::new()
                };
                if !annotation.is_empty() {
                    if label.is_empty() {
                        label = annotation;
                    } else {
                        label = format!("{label} · {annotation}");
                    }
                }
                let dur = fmt_duration(step.duration_ms());
                self.format_stage_header_line(
                    arrow,
                    *stage_num,
                    *state,
                    &step.node_id,
                    &label,
                    &dur,
                    selected,
                    width,
                    theme,
                )
            }
            NodePayload::LiveStage {
                node_id,
                stage_num,
                state,
            } => {
                let arrow = self.fold_arrow(node_idx, &node.key);
                let kind = self
                    .run
                    .flow
                    .nodes
                    .iter()
                    .find(|n| &n.id == node_id)
                    .map_or(NodeKind::Unknown, |n| n.kind);
                let mut label = self.stage_agent_or_kind_label(None, node_id, kind);
                if let Some((node, calls)) = &self.live_calls
                    && node == node_id
                {
                    label = format!("{label} · {calls}");
                }
                let dur_ms = self.live_stage_duration_ms(node_id, now_ms);
                let dur = if *state == NodeState::Running {
                    format!("running {}", fmt_duration(dur_ms))
                } else {
                    fmt_duration(dur_ms)
                };
                self.format_stage_header_line(
                    arrow,
                    *stage_num,
                    *state,
                    node_id,
                    &label,
                    &dur,
                    selected,
                    width,
                    theme,
                )
            }
            NodePayload::SkippedHeader => {
                let arrow = self.fold_arrow(node_idx, &node.key);
                let text = truncate_str(&format!("{arrow} ── not run ──"), width);
                Line::from(Span::styled(text, style_with(theme.gray_dim, false)))
            }
            NodePayload::SkippedNode { node_id, kind } => {
                let guide = if is_last_child { "  ╰ " } else { "  │ " };
                let rest = format!("○ {node_id}  {}", kind.label());
                let avail = width.saturating_sub(4);
                let cut = truncate_str(&rest, avail);
                Line::from(vec![
                    Span::styled(guide, style_with(theme.gray_dim, false)),
                    Span::styled(cut, style_with(theme.gray_dim, false)),
                ])
            }
            NodePayload::Event {
                rel_ms,
                kind,
                detail,
                ..
            } => {
                let guide = if is_last_child { "  ╰ " } else { "  │ " };
                let body = if detail.is_empty() {
                    format!("+{}  {}", fmt_duration(*rel_ms as u64), kind)
                } else {
                    format!("+{}  {}  {}", fmt_duration(*rel_ms as u64), kind, detail)
                };
                let avail = width.saturating_sub(4);
                let cut = truncate_str(&body, avail);
                Line::from(vec![
                    Span::styled(guide, style_with(theme.gray_dim, false)),
                    Span::styled(cut, style_with(theme.gray, false)),
                ])
            }
            NodePayload::Result { step_idx } => {
                let guide = if is_last_child { "  ╰ " } else { "  │ " };
                let avail = width.saturating_sub(4);
                let (text, fg) = self
                    .run
                    .steps
                    .get(*step_idx)
                    .map_or_else(|| (String::new(), theme.gray), |s| step_result_summary(s, theme));
                let cut = truncate_str(&text, avail);
                Line::from(vec![
                    Span::styled(guide, style_with(theme.gray_dim, false)),
                    Span::styled(cut, style_with(fg, false)),
                ])
            }
            NodePayload::GateChoice {
                choice_idx,
                label,
                flow_file,
                ..
            } => {
                let guide = if is_last_child { "  ╰ " } else { "  │ " };
                let avail = width.saturating_sub(4);
                // An answered gate has nothing left to pick: no key numbers, the picked one is ticked.
                let body = match self.answered.as_deref() {
                    Some(picked) if picked.eq_ignore_ascii_case(label) => {
                        format!("✓ {label} → {flow_file}")
                    }
                    Some(_) => format!("  {label} → {flow_file}"),
                    None => format!("[{choice_idx}] {label} → {flow_file}"),
                };
                let cut = truncate_str(&body, avail);
                Line::from(vec![
                    Span::styled(guide, style_with(theme.gray_dim, false)),
                    Span::styled(cut, style_with(theme.warning, true)),
                ])
            }
            NodePayload::GateEmpty { .. } => {
                let guide = if is_last_child { "  ╰ " } else { "  │ " };
                let avail = width.saturating_sub(4);
                let cut = truncate_str(
                    "no next step declared",
                    avail,
                );
                Line::from(vec![
                    Span::styled(guide, style_with(theme.gray_dim, false)),
                    Span::styled(cut, style_with(theme.gray_dim, false)),
                ])
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn format_stage_header_line(
        &self,
        arrow: &'static str,
        stage_num: usize,
        state: NodeState,
        node_id: &str,
        agent_label: &str,
        dur: &str,
        selected: bool,
        width: usize,
        theme: &Theme,
    ) -> Line<'static> {
        let bg = selected.then_some(theme.bg_highlight);
        let mk_style = |fg: Color, bold: bool| {
            let mut s = Style::default().fg(fg);
            if let Some(b) = bg {
                s = s.bg(b);
            }
            if bold || selected {
                s = s.add_modifier(Modifier::BOLD);
            }
            s
        };

        let glyph = state.glyph();
        let glyph_col = node_state_color(state, theme);

        let dur_part = format!(" {dur}");
        let dur_w = UnicodeWidthStr::width(dur_part.as_str());
        let left_budget = width.saturating_sub(dur_w);

        let prefix = format!("{arrow} {stage_num} ");
        let glyph_part = format!("{glyph} ");
        let id_part = node_id.to_string();
        let label_part = if agent_label.is_empty() {
            String::new()
        } else {
            format!("  {agent_label}")
        };

        let p_w = UnicodeWidthStr::width(prefix.as_str());
        let g_w = UnicodeWidthStr::width(glyph_part.as_str());
        let id_budget = left_budget.saturating_sub(p_w + g_w);
        let id_cut = truncate_str(&id_part, id_budget);
        let id_w = UnicodeWidthStr::width(id_cut.as_str());

        let lbl_budget = left_budget.saturating_sub(p_w + g_w + id_w);
        let lbl_cut = truncate_str(&label_part, lbl_budget);
        let lbl_w = UnicodeWidthStr::width(lbl_cut.as_str());

        let used_left = p_w + g_w + id_w + lbl_w;
        let pad = width.saturating_sub(used_left + dur_w);

        let mut spans = vec![
            Span::styled(prefix, mk_style(theme.gray, false)),
            Span::styled(glyph_part, mk_style(glyph_col, false)),
            Span::styled(id_cut, mk_style(theme.text_primary, false)),
        ];
        if !lbl_cut.is_empty() {
            spans.push(Span::styled(lbl_cut, mk_style(theme.gray, false)));
        }
        if pad > 0 {
            spans.push(Span::styled(" ".repeat(pad), mk_style(theme.gray, false)));
        }
        if dur_w <= width {
            spans.push(Span::styled(dur_part, mk_style(theme.gray, false)));
        }
        Line::from(spans)
    }

    fn fold_arrow(&self, node_idx: usize, key: &String) -> &'static str {
        if !self.tree.has_children(node_idx) {
            " "
        } else if self.fold.is_collapsed(key) {
            "▸"
        } else {
            "▾"
        }
    }

    fn stage_agent_or_kind_label(
        &self,
        step: Option<&Step>,
        node_id: &str,
        kind: NodeKind,
    ) -> String {
        if let Some(s) = step
            && let Some(st) = self.step_settings.get(&s.attempt_id)
        {
            let lbl = st.label();
            if !lbl.is_empty() {
                return lbl;
            }
        }
        if let Some(st) = self.node_settings.get(node_id) {
            let lbl = st.label();
            if !lbl.is_empty() {
                return lbl;
            }
        }
        if let Some(s) = step
            && let Some(ref agent_name) = s.agent_name
            && !agent_name.is_empty()
        {
            return agent_name.clone();
        }
        let is_shell_node = self
            .run
            .flow
            .nodes
            .iter()
            .find(|n| n.id == node_id)
            .is_some_and(|n| n.is_shell);
        let is_shell_step = step
            .and_then(|s| s.action.as_ref())
            .is_some_and(|a| a.action_type == "shell" || a.command.is_some());
        if kind == NodeKind::Action && (is_shell_node || is_shell_step) {
            return "shell".to_string();
        }
        kind.label().to_string()
    }

    fn live_stage_duration_ms(&self, node_id: &str, now_ms: i64) -> u64 {
        let step_attempts: HashSet<&str> = self
            .run
            .steps
            .iter()
            .map(|s| s.attempt_id.as_str())
            .collect();
        let started = self
            .run
            .events
            .iter()
            .rev()
            .find(|ev| {
                ev.node_id.as_deref() == Some(node_id)
                    && ev.kind == "node_started"
                    && ev
                        .attempt_id
                        .as_deref()
                        .is_none_or(|a| !step_attempts.contains(a))
            })
            .map_or(self.run.summary.started_ms, |ev| ev.at_ms);
        if started > 0 && now_ms > started {
            (now_ms - started) as u64
        } else {
            0
        }
    }

    fn render_gate_confirm(&self, buf: &mut Buffer, pane: Rect, theme: &Theme) {
        let Some(ref confirm) = self.gate_confirm else {
            return;
        };
        if pane.width < 12 || pane.height < 5 {
            return;
        }
        let line1 = format!("Start {}?", confirm.flow_file);
        let line2 = format!("choice \"{}\" · runs with approve-all", confirm.choice);
        let line3 = "Enter start · Esc cancel";

        let content_w = [
            UnicodeWidthStr::width(line1.as_str()),
            UnicodeWidthStr::width(line2.as_str()),
            UnicodeWidthStr::width(line3),
        ]
        .into_iter()
        .max()
        .unwrap_or(24);
        let box_w = ((content_w + 4) as u16).min(pane.width);
        let box_h = 5u16.min(pane.height);
        let bx = pane.x + (pane.width.saturating_sub(box_w)) / 2;
        let by = pane.y + (pane.height.saturating_sub(box_h)) / 2;
        let box_rect = Rect::new(bx, by, box_w, box_h);

        let bg_style = Style::default().bg(theme.bg_dark).fg(theme.text_primary);
        for ry in box_rect.y..box_rect.y + box_rect.height {
            for rx in box_rect.x..box_rect.x + box_rect.width {
                buf.set_stringn(rx, ry, " ", 1, bg_style);
            }
        }

        let border_style = Style::default().fg(theme.warning).bg(theme.bg_dark);
        let inner_w = box_w.saturating_sub(2) as usize;
        let top = format!("┌{}┐", "─".repeat(inner_w));
        let bot = format!("└{}┘", "─".repeat(inner_w));
        buf.set_stringn(bx, by, &top, box_w as usize, border_style);
        buf.set_stringn(
            bx,
            by + box_h - 1,
            &bot,
            box_w as usize,
            border_style,
        );
        for ry in (by + 1)..(by + box_h - 1) {
            buf.set_stringn(bx, ry, "│", 1, border_style);
            buf.set_stringn(bx + box_w - 1, ry, "│", 1, border_style);
        }

        let text_w = inner_w.saturating_sub(2);
        let tx = bx.saturating_add(2);
        if box_h >= 3 {
            buf.set_stringn(
                tx,
                by + 1,
                &truncate_str(&line1, text_w),
                text_w,
                Style::default()
                    .fg(theme.text_primary)
                    .bg(theme.bg_dark)
                    .add_modifier(Modifier::BOLD),
            );
        }
        if box_h >= 4 {
            buf.set_stringn(
                tx,
                by + 2,
                &truncate_str(&line2, text_w),
                text_w,
                Style::default().fg(theme.gray).bg(theme.bg_dark),
            );
        }
        if box_h >= 5 {
            buf.set_stringn(
                tx,
                by + 3,
                &truncate_str(line3, text_w),
                text_w,
                Style::default().fg(theme.warning).bg(theme.bg_dark),
            );
        }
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

fn step_result_summary(step: &Step, theme: &Theme) -> (String, Color) {
    if matches!(
        step.outcome,
        Outcome::Failed | Outcome::TimedOut | Outcome::Cancelled
    ) {
        let msg = step
            .error
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(match step.outcome {
                Outcome::TimedOut => "timed out",
                Outcome::Cancelled => "cancelled",
                _ => "failed",
            });
        return (first_line(msg), theme.accent_error);
    }
    if let Some( ref err) = step.error
        && !err.is_empty()
    {
        return (first_line(err), theme.accent_error);
    }
    if let Some(route) = step
        .output
        .as_object()
        .and_then(|o| o.get("route"))
        .and_then(Value::as_str)
    {
        return (format!("→ {route}"), theme.text_secondary);
    }
    if let Some(ref action) = step.action
        && (action.action_type == "shell" || action.command.is_some())
        && let Some(code) = action.exit_code
    {
        return (format!("exit {code}"), theme.gray);
    }
    let text = match &step.output {
        Value::Null => step
            .raw_text
            .as_deref()
            .map(first_line)
            .unwrap_or_else(|| "ok".to_string()),
        Value::String(s) => first_line(s),
        other => match value_inline_summary(other) {
            s if s.is_empty() => "ok".to_string(),
            s => s,
        },
    };
    (text, theme.gray)
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

fn wrap_banner(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;

    for word in text.split(' ') {
        let word_w = UnicodeWidthStr::width(word);
        if cur.is_empty() {
            if word_w <= width {
                cur.push_str(word);
                cur_w = word_w;
            } else {
                for ch in word.chars() {
                    let ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
                    if cur_w + ch_w > width && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += ch_w;
                }
            }
        } else if cur_w + 1 + word_w <= width {
            cur.push(' ');
            cur.push_str(word);
            cur_w += 1 + word_w;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0;
            if word_w <= width {
                cur.push_str(word);
                cur_w = word_w;
            } else {
                for ch in word.chars() {
                    let ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
                    if cur_w + ch_w > width && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += ch_w;
                }
            }
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acpx::bundle::{
        ActionReceipt, Conversation, FlowDef, FlowEdge, FlowNode, RunSummary,
    };
    use serde_json::json;
    use std::path::PathBuf;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn buf_text(buf: &Buffer) -> String {
        let mut out = String::new();
        for y in 0..buf.area.height {
            let mut row = String::new();
            for x in 0..buf.area.width {
                row.push_str(buf[(x, y)].symbol());
            }
            out.push_str(row.trim_end());
            out.push('\n');
        }
        out
    }

    fn make_step(
        attempt_id: &str,
        node_id: &str,
        kind: NodeKind,
        outcome: Outcome,
        output: Value,
    ) -> Step {
        Step {
            attempt_id: attempt_id.to_string(),
            node_id: node_id.to_string(),
            kind,
            outcome,
            started_ms: 1_000,
            finished_ms: 2_500,
            prompt_text: None,
            raw_text: None,
            output,
            error: (outcome == Outcome::Failed).then(|| "boom: command failed".to_string()),
            agent_name: (kind == NodeKind::Acp).then(|| "grok-build".to_string()),
            action: (kind == NodeKind::Action).then(|| ActionReceipt {
                action_type: "shell".to_string(),
                command: Some("cargo test".to_string()),
                args: vec![],
                cwd: None,
                exit_code: Some(0),
                duration_ms: Some(1500),
            }),
            conversation: (kind == NodeKind::Acp).then(|| Conversation {
                session_id: "sess-1".to_string(),
                event_start_seq: 1,
                event_end_seq: 5,
            }),
            stdout: None,
            stderr: None,
            output_artifact: None,
        }
    }

    fn sample_waiting_run(gate_output: Value) -> Run {
        let flow = FlowDef {
            name: "review-flow".to_string(),
            start_at: "plan".to_string(),
            nodes: vec![
                FlowNode {
                    id: "plan".to_string(),
                    kind: NodeKind::Acp,
                    summary: None,
                    is_shell: false,
                    ..Default::default()
                },
                FlowNode {
                    id: "test".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
                FlowNode {
                    id: "gate".to_string(),
                    kind: NodeKind::Checkpoint,
                    summary: None,
                    is_shell: false,
                    ..Default::default()
                },
                FlowNode {
                    id: "deploy".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
            ],
            edges: vec![
                FlowEdge::Simple {
                    from: "plan".to_string(),
                    to: "test".to_string(),
                },
                FlowEdge::Simple {
                    from: "test".to_string(),
                    to: "gate".to_string(),
                },
                FlowEdge::Simple {
                    from: "gate".to_string(),
                    to: "deploy".to_string(),
                },
            ],
            ..Default::default()
        };

        let steps = vec![
            make_step(
                "plan#1",
                "plan",
                NodeKind::Acp,
                Outcome::Ok,
                json!({"route": "ok"}),
            ),
            make_step(
                "test#1",
                "test",
                NodeKind::Action,
                Outcome::Failed,
                Value::Null,
            ),
            make_step(
                "gate#1",
                "gate",
                NodeKind::Checkpoint,
                Outcome::Ok,
                gate_output,
            ),
        ];

        let events = vec![
            TraceEvent {
                seq: 1,
                at_ms: 1_000,
                scope: "node".to_string(),
                kind: "node_started".to_string(),
                node_id: Some("plan".to_string()),
                attempt_id: Some("plan#1".to_string()),
                detail: "starting plan".to_string(),
            },
            TraceEvent {
                seq: 2,
                at_ms: 1_500,
                scope: "node".to_string(),
                kind: "node_heartbeat".to_string(),
                node_id: Some("plan".to_string()),
                attempt_id: Some("plan#1".to_string()),
                detail: "alive".to_string(),
            },
            TraceEvent {
                seq: 3,
                at_ms: 2_500,
                scope: "node".to_string(),
                kind: "node_completed".to_string(),
                node_id: Some("plan".to_string()),
                attempt_id: Some("plan#1".to_string()),
                detail: "ok".to_string(),
            },
        ];

        Run {
            summary: RunSummary {
                run_id: "run-001".to_string(),
                dir: PathBuf::from("/tmp/run-001"),
                flow_name: "review-flow".to_string(),
                title: "PR #42 Review".to_string(),
                status: RunStatus::Waiting,
                started_ms: 1_000,
                updated_ms: 5_000,
                finished_ms: None,
                current_node: Some("gate".to_string()),
                waiting_on: Some("gate".to_string()),
                status_detail: Some("awaiting human approval".to_string()),
                error: None,
            },
            flow,
            steps,
            events,
            input: json!({}),
            sessions: vec![],
        }
    }

    #[test]
    fn initial_selection_starts_on_waiting_stage() {
        let run = sample_waiting_run(json!({"next": {"approve": "land.flow.ts"}}));
        let st = RunViewState::new(run);
        assert_eq!(st.selected_step(), Some(2));
        assert_eq!(st.detail_target(), DetailTarget::Step(2));
    }

    #[test]
    fn graph_keeps_its_camera_and_opens_unexecuted_stage_details() {
        let mut view = RunViewState::new(sample_waiting_run(json!({})));
        let area = Rect::new(0, 0, 145, 40);
        let theme = Theme::default();
        let draw = |view: &mut RunViewState| {
            let mut buf = Buffer::empty(area);
            view.render(&mut buf, area, &theme, 10_000);
            buf
        };
        assert_eq!(
            view.handle_key(&key(KeyCode::Char('m'))),
            RunOutcome::Changed
        );
        let before = draw(&mut view);
        let graph_rect = view.graph_rect;
        let gate = view.graph_art().unwrap().bounds("gate").unwrap();
        assert!(
            before[(graph_rect.x + gate.x, graph_rect.y + gate.y)]
                .modifier
                .contains(Modifier::BOLD)
        );

        assert_eq!(view.handle_key(&key(KeyCode::Down)), RunOutcome::Changed);
        assert_eq!(view.detail_target(), DetailTarget::Node("deploy".into()));
        let after = draw(&mut view);
        assert_eq!(graph_rect, view.graph_rect);
        assert_eq!(view.graph_scroll[1], 0);
        assert_eq!(buf_text(&before), buf_text(&after));
        let deploy = view.graph_art().unwrap().bounds("deploy").unwrap();
        assert!(
            after[(graph_rect.x + deploy.x, graph_rect.y + deploy.y)]
                .modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            !after[(graph_rect.x + gate.x, graph_rect.y + gate.y)]
                .modifier
                .contains(Modifier::BOLD)
        );

        assert_eq!(view.handle_key(&key(KeyCode::Enter)), RunOutcome::Changed);
        assert!(view.detail_zoomed());
        assert_eq!(view.handle_key(&key(KeyCode::Esc)), RunOutcome::Changed);
        assert!(view.graph_zoomed());
        assert_eq!(view.detail_target(), DetailTarget::Node("deploy".into()));
    }

    #[test]
    fn graph_starts_on_live_stage_and_keeps_it_when_the_attempt_record_arrives() {
        let mut run = sample_waiting_run(json!({}));
        run.summary.status = RunStatus::Running;
        run.summary.waiting_on = None;
        run.summary.current_node = Some("deploy".into());
        let mut view = RunViewState::new(run);
        view.handle_key(&key(KeyCode::Char('m')));
        let area = Rect::new(0, 0, 120, 35);
        view.render(&mut Buffer::empty(area), area, &Theme::default(), 10_000);
        assert_eq!(view.detail_target(), DetailTarget::Node("deploy".into()));

        let mut attempt = make_step(
            "deploy#1",
            "deploy",
            NodeKind::Action,
            Outcome::Ok,
            Value::Null,
        );
        attempt.finished_ms = 0;
        view.run_mut().steps.push(attempt);
        view.sync();
        assert_eq!(view.detail_target(), DetailTarget::Step(3));
        assert_eq!(view.selected_graph_node().as_deref(), Some("deploy"));
    }

    #[test]
    fn finished_stages_start_collapsed_and_preserve_expansion_on_noise_toggle() {
        let run = sample_waiting_run(json!({"next": {"approve": "land.flow.ts"}}));
        let mut st = RunViewState::new(run);
        let vis_keys = |st: &RunViewState| -> Vec<String> {
            st.visible()
                .into_iter()
                .map(|i| st.tree.nodes[i].key.clone())
                .collect()
        };

        assert_eq!(st.selected_step(), Some(2));
        let keys_initial = vis_keys(&st);
        // Finished attempts start collapsed; the waiting stage and its pending choice stay visible.
        assert!(!keys_initial.contains(&"plan#1/1".to_string()));
        assert!(!keys_initial.contains(&"plan#1/result".to_string()));
        assert!(!keys_initial.contains(&"test#1/result".to_string()));
        assert!(keys_initial.contains(&"gate#1/result".to_string()));
        assert!(keys_initial.contains(&"gate/1".to_string()));

        // Expanding plan#1 with Space reveals non-noise evidence and result.
        st.select_step(0);
        assert_eq!(st.handle_key(&key(KeyCode::Char(' '))), RunOutcome::Changed);
        let keys_expanded = vis_keys(&st);
        assert!(keys_expanded.contains(&"plan#1/1".to_string()));
        assert!(!keys_expanded.contains(&"plan#1/2".to_string()));
        assert!(keys_expanded.contains(&"plan#1/3".to_string()));
        assert!(keys_expanded.contains(&"plan#1/result".to_string()));
        assert!(!keys_expanded.contains(&"test#1/result".to_string()));

        // Toggling noise keeps plan#1 expanded and leaves test#1 collapsed.
        assert_eq!(st.handle_key(&key(KeyCode::Char('n'))), RunOutcome::Changed);
        let keys_after_noise = vis_keys(&st);
        assert!(keys_after_noise.contains(&"plan#1/2".to_string()));
        assert!(keys_after_noise.contains(&"plan#1/result".to_string()));
        assert!(!keys_after_noise.contains(&"test#1/result".to_string()));

        // Right also expands a collapsed attempt.
        st.select_step(1);
        assert_eq!(st.handle_key(&key(KeyCode::Right)), RunOutcome::Changed);
        assert!(vis_keys(&st).contains(&"test#1/result".to_string()));
    }

    #[test]
    fn collapse_on_child_jumps_to_parent() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        st.select_step(0);
        assert_eq!(st.selected, 0);
        // Expand plan#1 explicitly before navigating into its children
        st.handle_key(&key(KeyCode::Right));
        // Move down onto the first child of plan#1
        st.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(st.selected, 1);
        assert_eq!(st.detail_target(), DetailTarget::Step(0));
        // Left on a leaf child jumps back to parent root (index 0)
        st.handle_key(&key(KeyCode::Left));
        assert_eq!(st.selected, 0);
        // Left again collapses the root
        st.handle_key(&key(KeyCode::Char('h')));
        assert!(st.fold.is_collapsed(&"plan#1".to_string()));
    }

    #[test]
    fn shift_e_toggles_all_folds() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        let initial_len = st.visible().len();
        // Finished attempts start collapsed, so the first E expands all.
        st.handle_key(&key(KeyCode::Char('E')));
        let expanded_len = st.visible().len();
        assert!(expanded_len > initial_len);
        // Second E collapses all foldable roots.
        st.handle_key(&key(KeyCode::Char('E')));
        let collapsed_len = st.visible().len();
        assert!(collapsed_len < expanded_len);
        // Only root headers remain visible (3 steps + 1 skipped root = 4)
        assert_eq!(collapsed_len, 4);
        st.handle_key(&key(KeyCode::Char('E')));
        assert_eq!(st.visible().len(), expanded_len);
    }

    #[test]
    fn bang_jumps_to_failed_step_and_wraps() {
        let mut run = sample_waiting_run(json!({}));
        run.steps[0].outcome = Outcome::Failed;
        run.steps[1].outcome = Outcome::Failed;
        let mut st = RunViewState::new(run);
        // Starts on step 2 (gate#1)
        assert_eq!(st.selected_step(), Some(2));
        // '!' wraps to step 0
        assert_eq!(st.handle_key(&key(KeyCode::Char('!'))), RunOutcome::Changed);
        assert_eq!(st.selected_step(), Some(0));
        // '!' advances to step 1
        assert_eq!(st.handle_key(&key(KeyCode::Char('!'))), RunOutcome::Changed);
        assert_eq!(st.selected_step(), Some(1));
        // '!' wraps back to step 0
        assert_eq!(st.handle_key(&key(KeyCode::Char('!'))), RunOutcome::Changed);
        assert_eq!(st.selected_step(), Some(0));
    }

    #[test]
    fn c_and_brackets_navigate_stage_headers() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        st.handle_key(&key(KeyCode::Home));
        assert_eq!(st.selected_step(), Some(0));

        st.handle_key(&key(KeyCode::Char(']')));
        assert_eq!(st.selected_step(), Some(1));

        st.handle_key(&key(KeyCode::Char('[')));
        assert_eq!(st.selected_step(), Some(0));

        st.handle_key(&key(KeyCode::Char('c')));
        assert_eq!(st.selected_step(), Some(2));
    }

    #[test]
    fn enter_and_r_outcomes_for_acp_and_non_acp_steps() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        st.select_step(0); // ACP step with conversation
        assert_eq!(
            st.handle_key(&key(KeyCode::Enter)),
            RunOutcome::OpenStep(0)
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('r'))),
            RunOutcome::Replay(0)
        );

        st.select_step(1); // Action step without conversation
        assert_eq!(
            st.handle_key(&key(KeyCode::Enter)),
            RunOutcome::OpenStep(1)
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('r'))),
            RunOutcome::Unchanged
        );
    }

    #[test]
    fn y_esc_and_detail_scroll_outcomes() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        st.select_step(0);
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('y'))),
            RunOutcome::Copy("{\n  \"route\": \"ok\"\n}".to_string())
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('J'))),
            RunOutcome::ScrollDetail(3)
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('K'))),
            RunOutcome::ScrollDetail(-3)
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('D'))),
            RunOutcome::ScrollDetail(15)
        );
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('U'))),
            RunOutcome::ScrollDetail(-15)
        );
        assert_eq!(st.handle_key(&key(KeyCode::Esc)), RunOutcome::Back);
    }

    #[test]
    fn detail_target_for_step_child_live_root_and_skipped_node() {
        let mut run = sample_waiting_run(json!({}));
        run.summary.status = RunStatus::Running;
        run.summary.waiting_on = None;
        run.summary.current_node = Some("deploy".to_string());
        run.events.push(TraceEvent {
            seq: 99,
            at_ms: 4_000,
            scope: "node".to_string(),
            kind: "node_started".to_string(),
            node_id: Some("deploy".to_string()),
            attempt_id: Some("deploy#1".to_string()),
            detail: "deploying".to_string(),
        });
        // Add an extra unreached node on the active branch so skipped section also exists
        run.flow.nodes.push(FlowNode {
            id: "cleanup".to_string(),
            kind: NodeKind::Action,
            summary: None,
            is_shell: true,
            ..Default::default()
        });
        run.flow.edges.push(FlowEdge::Simple {
            from: "deploy".to_string(),
            to: "cleanup".to_string(),
        });

        let mut st = RunViewState::new(run);
        // Initial selection on running live/deploy stage
        assert_eq!(st.detail_target(), DetailTarget::Node("deploy".to_string()));
        // Move to child event of live/deploy
        st.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(st.detail_target(), DetailTarget::Node("deploy".to_string()));
        // Move to skipped header
        st.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(st.detail_target(), DetailTarget::Run);
        // Move to skip/cleanup row
        st.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(
            st.detail_target(),
            DetailTarget::Node("cleanup".to_string())
        );
    }

    #[test]
    fn gate_choices_confirmation_flow() {
        let run = sample_waiting_run(json!({
            "next": {
                "approve": "land.flow.ts",
                "reject": "fix.flow.ts"
            }
        }));
        let mut st = RunViewState::new(run);
        let vis_keys: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert!(vis_keys.contains(&"gate/1".to_string()));
        assert!(vis_keys.contains(&"gate/2".to_string()));
        assert!(!st.captures_keys());

        // Press '2' to open confirmation for "reject"
        assert_eq!(st.handle_key(&key(KeyCode::Char('2'))), RunOutcome::Changed);
        assert!(st.captures_keys());

        // Esc closes confirmation box
        assert_eq!(st.handle_key(&key(KeyCode::Esc)), RunOutcome::Changed);
        assert!(!st.captures_keys());

        // Press '2' then Enter confirms the gate
        assert_eq!(st.handle_key(&key(KeyCode::Char('2'))), RunOutcome::Changed);
        assert!(st.captures_keys());
        assert_eq!(
            st.handle_key(&key(KeyCode::Enter)),
            RunOutcome::Gate {
                choice: "reject".to_string(),
                flow_file: "fix.flow.ts".to_string(),
            }
        );
        assert!(!st.captures_keys());
    }

    #[test]
    fn waiting_run_without_next_shows_empty_gate_row() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 35));
        let area_ = buf.area;
        st.render(&mut buf, area_, &theme, 10_000);
        let text = buf_text(&buf);
        assert!(text.contains("no next step declared"));
    }

    #[test]
    fn sync_keeps_selection_when_step_is_appended() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        st.select_step(1);
        assert_eq!(st.selected_step(), Some(1));

        st.run_mut().steps.push(make_step(
            "deploy#1",
            "deploy",
            NodeKind::Action,
            Outcome::Ok,
            Value::Null,
        ));
        st.sync();
        assert_eq!(st.selected_step(), Some(1));
    }

    #[test]
    fn banner_shows_the_gate_question_and_falls_back_to_the_node_name() {
        let theme = Theme::default();
        let banner = |detail: Option<&str>| {
            let mut run = sample_waiting_run(json!({"next": {"approve": "land.flow.ts"}}));
            run.summary.status_detail = detail.map(str::to_string);
            let st = RunViewState::new(run);
            st.build_banner(120, &theme, 10_000)
                .iter()
                .map(|line| line.spans.iter().map(|span| span.content.as_ref()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = banner(Some("land it, or send it back?"));
        assert!(text.contains("Waiting for input  This run is paused at gate until you respond.\nRequest  land it, or send it back?"));
        assert!(text.contains("Choices  approve"));
        assert!(!banner(Some("gate")).contains("Request"));
        assert!(!banner(None).contains("Request"));
    }

    #[test]
    fn origin_session_running_step_has_a_row_and_names_the_banner() {
        // The server's real view of acpx-live-demo while its first Pi step ran in the origin session.
        let view: Value = serde_json::from_str(include_str!(
            "../../piw/fixtures/origin_turn_running_view.json"
        ))
        .expect("fixture is JSON");
        let rv = crate::piw::client::RunView { revision: 1, run_revision: 1, view };
        let text_of = |v: &Value, _: Option<&str>| v.as_str().map(str::to_string);
        let input = crate::piw::mirror::MirrorInput {
            summary: None,
            view: Some(&rv),
            activity: &[],
            gate: None,
            text_of: &text_of,
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = crate::piw::mirror::write_run(tmp.path(), &input).expect("mirror");
        let run = crate::acpx::bundle::load_run(&dir).expect("load");
        // currentNodeStartedAt 2026-12-10T23:16:29.070Z, seen 12 s later.
        let now_ms = 1_796_944_589_070 + 12_000;
        let mut st = RunViewState::new(run);
        let area = Rect::new(0, 0, 200, 40);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &Theme::default(), now_ms);
        let text = buf_text(&buf);

        assert!(
            text.contains("● warm_up · The agent is working on the workflow step."),
            "banner names the running step:\n{text}"
        );
        assert!(!text.contains("● ?"), "no unknown current step");
        let row = text
            .lines()
            .find(|l| l.contains("1 ● warm_up"))
            .unwrap_or_else(|| panic!("running step has its own row:\n{text}"));
        assert!(row.contains("running 12.0s"), "row says it is running: {row}");
        let row_at = text.find("1 ● warm_up").unwrap_or(usize::MAX);
        let not_run_at = text.find("── not run ──").unwrap_or(0);
        assert!(row_at < not_run_at, "the running row sits above the not-run group");
        assert!(text.contains("○ middle") && text.contains("○ cool_down"));

        // Its row counts tool calls while the live text grows.
        let events = tmp.path().join("events.ndjson");
        let call = |seq: u64| {
            serde_json::json!({"seq": seq, "direction": "inbound", "message": {"method": "session/update",
                "params": {"update": {"sessionUpdate": "tool_call", "toolCallId": format!("t{seq}"), "title": "Bash"}}}})
            .to_string()
        };
        std::fs::write(&events, call(1)).expect("write");
        for node in st.run.flow.nodes.iter_mut().filter(|n| n.id == "warm_up") {
            node.kind = NodeKind::Acp;
        }
        st.run.sessions = vec![crate::acpx::bundle::SessionRef {
            id: "s1".to_string(),
            handle: "main".to_string(),
            events_path: events.clone(),
            agent_name: None,
        }];
        assert!(st.refresh_live_calls());
        assert!(!st.refresh_live_calls(), "nothing new, nothing to redraw");
        std::fs::write(&events, [call(1), call(2)].join("\n")).expect("write");
        assert!(st.refresh_live_calls());
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &Theme::default(), now_ms);
        let text = buf_text(&buf);
        let row = text.lines().find(|l| l.contains("1 ● warm_up")).unwrap_or_default();
        assert!(row.contains("2 calls") || row.contains("2 of "), "{row}");
    }

    #[test]
    fn render_wide_160x40_shows_banner_stages_separator_and_clean_detail_area() {
        let run = sample_waiting_run(json!({
            "next": {
                "approve": "land.flow.ts",
                "reject": "fix.flow.ts"
            }
        }));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let area = Rect::new(0, 0, 160, 40);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);

        let text = buf_text(&buf);
        assert!(!text.contains("PR #42 Review"), "the frame owns the run title");
        assert!(text.contains("Elapsed"));
        assert!(text.contains("Updated"));
        assert!(text.contains("Waiting for input  This run is paused at gate until you respond."));
        assert!(text.contains("Request  awaiting human approval"));
        assert!(text.contains("✓ plan"));
        assert!(text.contains("✗ test"));
        assert!(text.contains("◐ gate"));
        assert!(text.contains("│"));
        // Skipped section lists NotRun node 'deploy'
        assert!(text.contains("── not run ──"));
        assert!(text.contains("○ deploy"));

        let detail = st.detail_area();
        assert!(detail.is_some());
        let drect = detail.unwrap_or_default();
        assert!(drect.x > 46);
        for y in drect.y..drect.y + drect.height {
            for x in drect.x..drect.x + drect.width {
                assert_eq!(buf[(x, y)].symbol(), " ");
            }
        }
    }

    #[test]
    fn step_tree_result_line_is_plain_text_not_raw_json() {
        let mut run = sample_waiting_run(json!({}));
        run.steps[0].output = json!({"verdict": "approve", "findings": []});
        let mut st = RunViewState::new(run);
        st.select_step(0);
        st.handle_key(&key(KeyCode::Right));
        let theme = Theme::default();
        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);

        let text = buf_text(&buf);
        let line = text
            .lines()
            .find(|l| l.contains("verdict approve"))
            .unwrap_or_else(|| panic!("no result line in:\n{text}"));
        assert!(line.contains("verdict approve, findings (empty)"), "{line}");
        assert!(!line.contains('{') && !line.contains('"'), "{line}");
    }

    #[test]
    fn step_result_summary_keeps_route_exit_and_error_forms() {
        let theme = Theme::default();
        let routed = make_step("a#1", "a", NodeKind::Acp, Outcome::Ok, json!({"route": "pass"}));
        assert_eq!(step_result_summary(&routed, &theme).0, "→ pass");
        let shell = make_step("b#1", "b", NodeKind::Action, Outcome::Ok, Value::Null);
        assert_eq!(step_result_summary(&shell, &theme).0, "exit 0");
        let failed = make_step("c#1", "c", NodeKind::Action, Outcome::Failed, Value::Null);
        assert_eq!(step_result_summary(&failed, &theme).0, "boom: command failed");
    }

    #[test]
    fn footer_hints_are_short_and_keep_the_core_keys() {
        let st = RunViewState::new(sample_waiting_run(json!({"next": {"approve": "land.flow.ts"}})));
        let hints = st.shortcuts();
        for want in ["Enter step", "r replay", "Esc back", "g menu"] {
            assert!(hints.contains(&want), "missing {want}");
        }
        assert!(!hints.contains(&"m/z zoom") && !hints.contains(&"J/K detail"));
    }

    #[test]
    fn narrow_header_facts_stay_on_one_row() {
        let mut st = RunViewState::new(sample_waiting_run(json!({})));
        let area = Rect::new(0, 0, 80, 30);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &Theme::default(), 10_000);
        let text = buf_text(&buf);
        assert!(!text.contains("Updated"), "{text}");
        assert!(text.contains("Elapsed"), "{text}");
    }

    #[test]
    fn render_narrow_100x30_has_no_detail_area() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);
        assert_eq!(st.detail_area(), None);
    }

    #[test]
    fn render_with_v_off_hides_graph_rows() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let area = Rect::new(0, 0, 140, 35);

        let mut buf_on = Buffer::empty(area);
        st.render(&mut buf_on, area, &theme, 10_000);
        let d_on = st.detail_area().unwrap_or_default();

        st.handle_key(&key(KeyCode::Char('v')));
        let mut buf_off = Buffer::empty(area);
        st.render(&mut buf_off, area, &theme, 10_000);
        let d_off = st.detail_area().unwrap_or_default();

        // Header + waiting banner (question and preceding failure) + separator.
        assert!(d_off.y >= 3);
        assert!(d_on.y > d_off.y);
    }

    #[test]
    fn render_tiny_40x8_and_0x0_does_not_panic() {
        let run = sample_waiting_run(json!({"next": {"approve": "land.flow.ts"}}));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();

        let mut buf_zero = Buffer::empty(Rect::new(0, 0, 0, 0));
        st.render(&mut buf_zero, Rect::new(0, 0, 0, 0), &theme, 10_000);

        let small = Rect::new(0, 0, 40, 8);
        let mut buf_small = Buffer::empty(small);
        st.render(&mut buf_small, small, &theme, 10_000);

        // Also open the confirmation box and render at small & zero sizes
        st.handle_key(&key(KeyCode::Char('1')));
        st.render(&mut buf_small, small, &theme, 10_000);
        st.render(&mut buf_zero, Rect::new(0, 0, 0, 0), &theme, 10_000);
    }

    #[test]
    fn waiting_long_question_wraps_at_80_columns_and_shows_every_word() {
        let mut run = sample_waiting_run(json!({}));
        let question = "Should we proceed with deploying the database migration to production now or wait until the maintenance window tonight?";
        assert_eq!(question.len(), 119);
        let question = format!("{question}!");
        assert_eq!(question.len(), 120);
        run.summary.status_detail = Some(question.clone());
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let area = Rect::new(0, 0, 80, 30);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);
        let text = buf_text(&buf);
        for word in question.split_whitespace() {
            assert!(text.contains(word), "missing word {word:?} in:\n{text}");
        }
    }

    #[test]
    fn waiting_short_question_takes_one_row() {
        let mut run = sample_waiting_run(json!({}));
        run.summary.status_detail = Some("ready?".to_string());
        let mut st = RunViewState::new(run);
        st.handle_key(&key(KeyCode::Char('v')));
        let theme = Theme::default();
        let area = Rect::new(0, 0, 120, 30);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);
        assert!(st.detail_area().is_some_and(|r| r.y >= 3));
    }

    #[test]
    fn answered_waiting_run_updates_banner_choices_shortcuts_and_keys() {
        let run = sample_waiting_run(json!({
            "next": {
                "approve": "land.flow.ts",
                "reject": "fix.flow.ts"
            }
        }));
        let mut st = RunViewState::new(run);
        assert!(st.shortcuts().contains(&"1-9 gate"));
        assert_eq!(st.handle_key(&key(KeyCode::Char('1'))), RunOutcome::Changed);
        assert_eq!(st.handle_key(&key(KeyCode::Esc)), RunOutcome::Changed);

        st.set_answered(Some("approve".to_string()));
        assert_eq!(st.answered(), Some("approve"));
        assert!(!st.shortcuts().contains(&"1-9 gate"));
        assert_eq!(
            st.handle_key(&key(KeyCode::Char('1'))),
            RunOutcome::Unchanged
        );

        let theme = Theme::default();
        let area = Rect::new(0, 0, 120, 35);
        let mut buf = Buffer::empty(area);
        st.render(&mut buf, area, &theme, 10_000);
        let text = buf_text(&buf);
        assert!(text.contains("answered at"));
        assert!(text.contains("approve"));
        assert!(!text.contains("NEEDS YOU"));
        assert!(text.contains("✓ approve → land.flow.ts"));
        assert!(text.contains("reject → fix.flow.ts"));
    }

    #[test]
    fn step_tree_gate_rows_drop_the_key_numbers_once_answered() {
        let run = sample_waiting_run(json!({
            "next": {"approve": "land.flow.ts", "reject": "fix.flow.ts"}
        }));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        // Wide enough for the detail pane to take the right side; look at the left (tree) half only.
        let area = Rect::new(0, 0, 160, 40);
        let tree_text = |st: &mut RunViewState| {
            let mut buf = Buffer::empty(area);
            st.render(&mut buf, area, &theme, 10_000);
            let tree_w = st.detail_area().map_or(area.width, |d| d.x);
            (0..area.height)
                .map(|y| {
                    (0..tree_w)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let open = tree_text(&mut st);
        assert!(open.contains("[1] approve → land.flow.ts"), "{open}");
        assert!(open.contains("[2] reject → fix.flow.ts"), "{open}");

        st.set_answered(Some("approve".to_string()));
        let done = tree_text(&mut st);
        assert!(done.contains("✓ approve → land.flow.ts"), "{done}");
        assert!(done.contains("  reject → fix.flow.ts"), "{done}");
        assert!(!done.contains("[1]") && !done.contains("[2]"), "{done}");
    }

    #[test]
    fn answered_gate_is_drawn_done_in_graph_stages_and_detail_pane() {
        let run = sample_waiting_run(json!({
            "next": {"approve": "land.flow.ts", "reject": "fix.flow.ts"}
        }));
        let mut st = RunViewState::new(run);
        let theme = Theme::default();
        let area = Rect::new(0, 0, 160, 40);
        let draw = |st: &mut RunViewState| {
            let mut buf = Buffer::empty(area);
            st.render(&mut buf, area, &theme, 10_000);
            buf_text(&buf)
        };
        assert!(draw(&mut st).contains("◐ gate"));

        st.set_answered(Some("approve".to_string()));
        let text = draw(&mut st);
        assert!(text.contains("✓ gate"), "{text}");
        assert!(!text.contains('◐'), "{text}");
    }

    #[test]
    fn answer_arriving_while_confirm_is_open_closes_the_confirm() {
        let run = sample_waiting_run(json!({
            "next": {
                "approve": "land.flow.ts",
                "reject": "fix.flow.ts"
            }
        }));
        let mut st = RunViewState::new(run);
        assert_eq!(st.handle_key(&key(KeyCode::Char('1'))), RunOutcome::Changed);
        assert!(st.gate_confirm.is_some());

        st.set_answered(Some("approve".to_string()));
        assert!(st.gate_confirm.is_none());
        assert!(!matches!(
            st.handle_key(&key(KeyCode::Enter)),
            RunOutcome::Gate { .. }
        ));
    }

    fn sample_loop_flow() -> FlowDef {
        FlowDef {
            name: "build-repair".to_string(),
            start_at: "build".to_string(),
            nodes: vec![
                FlowNode {
                    id: "build".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
                FlowNode {
                    id: "repair".to_string(),
                    kind: NodeKind::Acp,
                    summary: None,
                    is_shell: false,
                    ..Default::default()
                },
            ],
            edges: vec![
                FlowEdge::Simple {
                    from: "build".to_string(),
                    to: "repair".to_string(),
                },
                FlowEdge::Simple {
                    from: "repair".to_string(),
                    to: "build".to_string(),
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn distinct_attempts_of_one_node_stay_in_order_and_start_collapsed() {
        let run = Run {
            summary: RunSummary {
                run_id: "run-loop-done".to_string(),
                dir: PathBuf::from("/tmp/run-loop-done"),
                flow_name: "build-repair".to_string(),
                title: "Build Loop".to_string(),
                status: RunStatus::Completed,
                started_ms: 1_000,
                updated_ms: 6_000,
                finished_ms: Some(6_000),
                current_node: None,
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow: sample_loop_flow(),
            steps: vec![
                make_step("build#1", "build", NodeKind::Action, Outcome::Failed, Value::Null),
                make_step("repair#1", "repair", NodeKind::Acp, Outcome::Ok, json!({"route": "retry"})),
                make_step("build#2", "build", NodeKind::Action, Outcome::Ok, Value::Null),
            ],
            events: vec![],
            input: json!({}),
            sessions: vec![],
        };

        let mut st = RunViewState::new(run);
        let vis_keys: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert_eq!(vis_keys, vec!["build#1", "repair#1", "build#2"]);

        st.select_step(0);
        assert_eq!(st.detail_target(), DetailTarget::Step(0));
        st.select_step(1);
        assert_eq!(st.detail_target(), DetailTarget::Step(1));
        st.select_step(2);
        assert_eq!(st.detail_target(), DetailTarget::Step(2));
    }

    #[test]
    fn running_loop_without_recorded_step_shows_live_stage_after_repair() {
        let mut build_1 = make_step("build#1", "build", NodeKind::Action, Outcome::Failed, Value::Null);
        build_1.started_ms = 1_000;
        build_1.finished_ms = 2_000;
        let mut repair_1 = make_step("repair#1", "repair", NodeKind::Acp, Outcome::Ok, json!({}));
        repair_1.started_ms = 2_000;
        repair_1.finished_ms = 3_000;

        let run = Run {
            summary: RunSummary {
                run_id: "run-loop-live".to_string(),
                dir: PathBuf::from("/tmp/run-loop-live"),
                flow_name: "build-repair".to_string(),
                title: "Build Loop Live".to_string(),
                status: RunStatus::Running,
                started_ms: 1_000,
                updated_ms: 4_000,
                finished_ms: None,
                current_node: Some("build".to_string()),
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow: sample_loop_flow(),
            steps: vec![build_1, repair_1],
            events: vec![TraceEvent {
                seq: 10,
                at_ms: 3_500,
                scope: "node".to_string(),
                kind: "node_started".to_string(),
                node_id: Some("build".to_string()),
                attempt_id: Some("build#2".to_string()),
                detail: "rebuilding".to_string(),
            }],
            input: json!({}),
            sessions: vec![],
        };

        let st = RunViewState::new(run);
        let vis_keys: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert_eq!(vis_keys, vec!["build#1", "repair#1", "live/build", "live/build/10"]);
        assert_eq!(st.detail_target(), DetailTarget::Node("build".to_string()));
    }

    #[test]
    fn running_loop_with_recorded_live_step_keeps_live_attempt_expanded_after_repair() {
        let mut build_1 = make_step("build#1", "build", NodeKind::Action, Outcome::Failed, Value::Null);
        build_1.started_ms = 1_000;
        build_1.finished_ms = 2_000;
        let mut repair_1 = make_step("repair#1", "repair", NodeKind::Acp, Outcome::Ok, json!({}));
        repair_1.started_ms = 2_000;
        repair_1.finished_ms = 3_000;
        let mut build_2 = make_step("build#2", "build", NodeKind::Action, Outcome::Unknown, Value::Null);
        build_2.started_ms = 3_000;
        build_2.finished_ms = 0;

        let run = Run {
            summary: RunSummary {
                run_id: "run-loop-recorded".to_string(),
                dir: PathBuf::from("/tmp/run-loop-recorded"),
                flow_name: "build-repair".to_string(),
                title: "Build Loop Recorded".to_string(),
                status: RunStatus::Running,
                started_ms: 1_000,
                updated_ms: 4_000,
                finished_ms: None,
                current_node: Some("build".to_string()),
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow: sample_loop_flow(),
            steps: vec![build_1, repair_1, build_2],
            events: vec![],
            input: json!({}),
            sessions: vec![],
        };

        let st = RunViewState::new(run);
        let vis_keys: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert_eq!(vis_keys, vec!["build#1", "repair#1", "build#2", "build#2/result"]);
        assert_eq!(st.selected_step(), Some(2));
        assert_eq!(st.detail_target(), DetailTarget::Step(2));
    }

    #[test]
    fn switch_pruning_omits_untaken_branch_from_skipped_section() {
        let flow = FlowDef {
            name: "switch-flow".to_string(),
            start_at: "check".to_string(),
            nodes: vec![
                FlowNode {
                    id: "check".to_string(),
                    kind: NodeKind::Compute,
                    summary: None,
                    is_shell: false,
                    ..Default::default()
                },
                FlowNode {
                    id: "fast_path".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
                FlowNode {
                    id: "slow_path".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
                FlowNode {
                    id: "finish".to_string(),
                    kind: NodeKind::Action,
                    summary: None,
                    is_shell: true,
                    ..Default::default()
                },
            ],
            edges: vec![
                FlowEdge::Switch {
                    from: "check".to_string(),
                    on: "route".to_string(),
                    cases: vec![
                        ("fast".to_string(), "fast_path".to_string()),
                        ("slow".to_string(), "slow_path".to_string()),
                    ],
                },
                FlowEdge::Simple {
                    from: "fast_path".to_string(),
                    to: "finish".to_string(),
                },
                FlowEdge::Simple {
                    from: "slow_path".to_string(),
                    to: "finish".to_string(),
                },
            ],
            ..Default::default()
        };

        let run = Run {
            summary: RunSummary {
                run_id: "run-switch".to_string(),
                dir: PathBuf::from("/tmp/run-switch"),
                flow_name: "switch-flow".to_string(),
                title: "Switch Flow".to_string(),
                status: RunStatus::Completed,
                started_ms: 1_000,
                updated_ms: 4_000,
                finished_ms: Some(4_000),
                current_node: None,
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow,
            steps: vec![
                make_step("check#1", "check", NodeKind::Compute, Outcome::Ok, json!({"route": "fast"})),
                make_step("fast_path#1", "fast_path", NodeKind::Action, Outcome::Ok, Value::Null),
            ],
            events: vec![],
            input: json!({}),
            sessions: vec![],
        };

        let st = RunViewState::new(run);
        let vis_keys: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert!(vis_keys.contains(&"skip/finish".to_string()));
        assert!(!vis_keys.contains(&"skip/slow_path".to_string()));
    }

    #[test]
    fn manual_expansion_persists_across_sync_while_newly_finished_step_collapses() {
        let run = sample_waiting_run(json!({}));
        let mut st = RunViewState::new(run);
        let vis_keys = |st: &RunViewState| -> Vec<String> {
            st.visible()
                .into_iter()
                .map(|i| st.tree.nodes[i].key.clone())
                .collect()
        };

        st.select_step(0);
        assert_eq!(st.handle_key(&key(KeyCode::Char(' '))), RunOutcome::Changed);
        assert!(vis_keys(&st).contains(&"plan#1/result".to_string()));

        st.run_mut().steps.push(make_step(
            "deploy#1",
            "deploy",
            NodeKind::Action,
            Outcome::Ok,
            Value::Null,
        ));
        st.sync();

        let keys_after = vis_keys(&st);
        assert!(keys_after.contains(&"plan#1/result".to_string()));
        assert!(!keys_after.contains(&"test#1/result".to_string()));
        assert!(keys_after.contains(&"deploy#1".to_string()));
        assert!(!keys_after.contains(&"deploy#1/result".to_string()));
    }

    #[test]
    fn answered_gate_keeps_expanded_choices_across_set_answered_and_sync() {
        let run = sample_waiting_run(json!({
            "next": {
                "approve": "land.flow.ts",
                "reject": "fix.flow.ts"
            }
        }));
        let mut st = RunViewState::new(run);

        st.set_answered(Some("approve".to_string()));
        assert!(!st.fold.is_collapsed(&"gate#1".to_string()));
        let keys_after_answer: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert!(keys_after_answer.contains(&"gate/1".to_string()));
        assert!(keys_after_answer.contains(&"gate/2".to_string()));

        st.sync();
        assert!(!st.fold.is_collapsed(&"gate#1".to_string()));
        let keys_after_sync: Vec<String> = st
            .visible()
            .into_iter()
            .map(|i| st.tree.nodes[i].key.clone())
            .collect();
        assert!(keys_after_sync.contains(&"gate/1".to_string()));
        assert!(keys_after_sync.contains(&"gate/2".to_string()));
    }
}
